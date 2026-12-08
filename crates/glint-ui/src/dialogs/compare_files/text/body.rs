//! The pane's body once the files are compared: the notice for files that aren't text, and the two files side by
//! side with their toolbar, find bar and minimap.

use super::{Frame, PaneEvent, TextPane};
use crate::dialogs::compare_files::analysis::Analysis;
use crate::kit::prelude::*;
use crate::{t, theme};
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

impl TextPane {
    /// The notice for files that aren't text, or are too big to be compared as text, with the way to their bytes.
    pub(super) fn binary_notice(analysis: &Analysis, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let text = if analysis.compare.binary {
            t!("They aren't text: their bytes can be compared.")
        } else {
            t!("Too big to compare as text here (over 8 MB).")
        };
        Self::centered("compare-binary", Role::Status, &text, t)
            .child(icon(IconName::Binary).size_10())
            .child(text)
            .child(
                Button::new("compare-their-bytes")
                    .outline()
                    .small()
                    .icon(IconName::Binary)
                    .label(t!("Compare their bytes"))
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(PaneEvent::ShowBytes))),
            )
            .into_any_element()
    }

    /// The headers, the toolbar, the find bar when it is open, and the list with the minimap beside it.
    pub(super) fn side_by_side(
        &self,
        analysis: &Arc<Analysis>,
        t: &theme::Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        col()
            .size_full()
            .min_h_0()
            .child(self.side_headers(t, cx))
            .child(self.toolbar(analysis, t, cx))
            .when(self.find.open, |this| this.child(self.find_bar(t, cx)))
            .child(
                row()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .child(self.rows_area(analysis, t, cx))
                    .when(!analysis.compare.rows.is_empty(), |this| {
                        this.child(self.minimap_strip(analysis, t, cx))
                    }),
            )
            .into_any_element()
    }

    /// The virtualized list of the two files' lines.
    fn rows_area(&self, analysis: &Arc<Analysis>, t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let frame = Rc::new(Frame {
            analysis: analysis.clone(),
            items: self.items.clone(),
            t: t.clone(),
            mono: theme::mono_font(cx),
            at: self.at,
            query: SharedString::from(self.find.query.clone()),
        });
        let list_frame = frame.clone();
        let list = uniform_list(
            "compare-rows",
            frame.items.len(),
            cx.processor(move |_, range: Range<usize>, _, cx| {
                range.map(|vix| Self::row(vix, &list_frame, cx)).collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.scroll)
        .size_full();
        div()
            .id("compare-table")
            .role(Role::Table)
            .aria_label(t!("Side by side"))
            .test_support()
            .relative()
            // Code and bytes read left to right even in the Arabic interface.
            .text_left()
            .flex_1()
            .min_w_0()
            .h_full()
            .font_family(frame.mono.clone())
            .text_size(theme::size::XS)
            .child(keeps_wheel(&self.scroll))
            .child(list)
            .vertical_scrollbar(&self.scroll)
    }
}
