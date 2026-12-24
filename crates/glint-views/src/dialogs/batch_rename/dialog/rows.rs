//! The preview list: its heading, its rows with the changed letters marked, and the badges on a row.

use super::shared::edit_text;
use super::{BatchRenameDialog, ROW};
use crate::dialogs::batch_rename::engine::{Conflict, Row, Simulation};
use crate::kit::label_and_value;
use crate::kit::prelude::*;
use crate::{t, theme};
use glint_model::chardiff::{CharDiff, Edit};
use glint_model::format::format_count;
use std::ops::Range;
use std::sync::Arc;

impl BatchRenameDialog {
    /// The preview's header.
    pub(super) fn list_header(t: &theme::Tokens) -> impl IntoElement {
        row_start()
            .h(ROW)
            .flex_none()
            .bg(t.muted.opacity(0.9))
            .border_b_1()
            .border_color(t.border)
            .text_size(theme::size::XS)
            .font_weight(FontWeight::SEMIBOLD)
            .child(
                div()
                    .w(space(10.))
                    .flex_none()
                    .px(space(3.))
                    .text_end()
                    .font_weight(FontWeight::NORMAL)
                    .text_color(t.muted_foreground)
                    .child("#"),
            )
            .child(
                div()
                    .w(relative(0.44))
                    .flex_none()
                    .px(space(3.))
                    .child(t!("Current name")),
            )
            .child(div().w(space(6.)).flex_none())
            .child(div().flex_1().min_w_0().px(space(3.)).child(t!("New name")))
    }

    /// One line of the preview. `diff` (By example) is what the rename deletes and inserts: deleted characters are
    /// struck through in the danger color in the old name and inserted ones are in the success color in the new one.
    /// `open` is a row the examples leave open: its badge asks for an edit.
    fn preview_row(
        ix: usize,
        row: &Row,
        diff: Option<&CharDiff>,
        open: bool,
        t: &theme::Tokens,
        mono: &SharedString,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + Styled {
        let fill = if row.conflict.is_some() {
            t.destructive.opacity(0.1)
        } else if row.changed {
            t.success.opacity(0.05)
        } else {
            t.background.opacity(0.)
        };
        // With the diff, only what is new is in the success color: the rest of the name stays plain.
        let new_color = if row.conflict.is_some() {
            t.destructive
        } else if diff.is_some() {
            t.foreground
        } else if row.changed {
            t.success
        } else {
            t.muted_foreground
        };
        let old_text = Self::old_name_text(row, diff, t);
        let new_text = Self::new_name_text(row, diff, t);
        row_start()
            .id(("batch-rename-row", ix))
            .role(Role::ListItem)
            .aria_label(Self::row_words(row))
            .test_support()
            .h(ROW)
            .w_full()
            .bg(fill)
            .border_b_1()
            .border_color(t.border)
            .text_size(theme::size::XS)
            .child(
                div()
                    .w(space(10.))
                    .flex_none()
                    .px(space(3.))
                    .text_end()
                    .font_family(mono.clone())
                    .text_size(theme::size::XXS)
                    .text_color(t.muted_foreground)
                    .child(format_count(ix + 1)),
            )
            .child(
                div()
                    .w(relative(0.44))
                    .flex_none()
                    .px(space(3.))
                    // A long name is cut in its middle: its number and its type stay.
                    .truncate()
                    .text_ellipsis_middle()
                    .font_family(mono.clone())
                    .text_color(t.muted_foreground)
                    .child(old_text),
            )
            .child(
                div()
                    .w(space(6.))
                    .flex_none()
                    .child(icon(forward_icon()).size_3p5().text_color(if row.changed {
                        t.primary
                    } else {
                        t.muted_foreground.opacity(0.3)
                    })),
            )
            .child(
                row_start()
                    .flex_1()
                    .min_w_0()
                    .gap(space(2.))
                    .px(space(3.))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_ellipsis_middle()
                            .font_family(mono.clone())
                            .when(row.changed || row.conflict.is_some(), |this| {
                                this.font_weight(FontWeight::SEMIBOLD)
                            })
                            .text_color(new_color)
                            .child(new_text),
                    )
                    .children(row.conflict.map(|conflict| Self::conflict_badge(conflict, t)))
                    .children(open.then(|| Self::doubt_badge(ix, t, cx))),
            )
    }

    /// What a preview row says to a screen reader: the rename, and why it can't be made.
    pub(super) fn row_words(row: &Row) -> SharedString {
        // For translators: a name or a folder before a change and after it, as "a.txt → b.txt".
        let renamed = t!("{old} → {new}", old = row.name, new = row.new_name);
        match row.conflict {
            Some(conflict) => label_and_value(&renamed, &conflict.message()),
            None => renamed,
        }
    }

    /// The old name of a preview row, with the characters the rename deletes struck through when `diff` is given.
    fn old_name_text(row: &Row, diff: Option<&CharDiff>, t: &theme::Tokens) -> AnyElement {
        match diff {
            Some(diff) => edit_text(&diff.old, |edit| match edit {
                Edit::Deleted => Some(HighlightStyle {
                    color: Some(t.destructive),
                    strikethrough: Some(StrikethroughStyle {
                        thickness: px(1.),
                        color: Some(t.destructive),
                    }),
                    ..Default::default()
                }),
                _ => None,
            })
            .into_any_element(),
            None => isolate(row.name.clone()).into_any_element(),
        }
    }

    /// The new name of a preview row, with the characters the rename inserts in the success color when `diff` is
    /// given and the row has no conflict.
    fn new_name_text(row: &Row, diff: Option<&CharDiff>, t: &theme::Tokens) -> AnyElement {
        match diff {
            Some(diff) if row.conflict.is_none() => edit_text(&diff.new, |edit| match edit {
                Edit::Inserted => Some(HighlightStyle {
                    color: Some(t.success),
                    font_weight: Some(FontWeight::SEMIBOLD),
                    ..Default::default()
                }),
                _ => None,
            })
            .into_any_element(),
            _ => isolate(row.new_name.clone()).into_any_element(),
        }
    }

    /// The badge that names why a row cannot be renamed.
    fn conflict_badge(conflict: Conflict, t: &theme::Tokens) -> impl IntoElement {
        align_row(1.)
            .flex_none()
            .ms(2.)
            .px(space(1.5))
            .py(space(0.5))
            .rounded(theme::size::RADIUS_SM)
            .bg(t.destructive.opacity(0.15))
            .text_size(theme::size::XXS)
            .font_weight(FontWeight::MEDIUM)
            .text_color(t.destructive)
            .child(icon(IconName::TriangleAlert).size_3())
            .child(conflict.message())
    }

    /// The badge on a row the examples leave open: clicking it edits that row.
    fn doubt_badge(ix: usize, t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let label = t!("Edit this row to disambiguate");
        align_row(1.)
            .id(("batch-rename-doubt", ix))
            .role(Role::Button)
            .aria_label(label.clone())
            .test_support()
            .flex_none()
            .ms(2.)
            .px(space(1.5))
            .py(space(0.5))
            .rounded(theme::size::RADIUS_SM)
            .bg(t.warning.opacity(0.15))
            .text_size(theme::size::XXS)
            .font_weight(FontWeight::MEDIUM)
            .text_color(theme::Tone::Amber.bar_text(t.dark))
            .cursor_pointer()
            .child(icon(IconName::TriangleAlert).size_3())
            .child(label)
            .on_click(cx.listener(move |this, _, window, cx| this.edit_row(ix, window, cx)))
    }

    /// The list of previewed rows. The rows are shared with the list, which draws only those on screen. The row of the
    /// conflict shown last stands out, or, as text, the row of the line that the caret is on.
    pub(super) fn preview_list(
        &self,
        sim: &Arc<Simulation>,
        by_example: bool,
        doubt: &Arc<[bool]>,
        t: &theme::Tokens,
        mono: &SharedString,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let sim = Arc::clone(sim);
        let mono = mono.clone();
        let colors = t.clone();
        let doubt = doubt.clone();
        let diffs = self.diffs.clone();
        let marked = self.shown_conflict().map(|(ix, _)| ix).or_else(|| self.row_of_line());
        uniform_list(
            "batch-rename-list",
            sim.rows.len(),
            cx.processor(move |_, range: Range<usize>, _, cx| {
                range
                    .filter_map(|ix| {
                        let row = sim.rows.get(ix)?;
                        // By example: what the rename deletes and inserts, and whether the examples leave
                        // the row open.
                        let diff = (by_example && row.changed && row.name != row.new_name)
                            .then(|| diffs.borrow_mut().get(&row.name, &row.new_name));
                        let open = by_example && doubt.get(ix).copied().unwrap_or(false);
                        let row = Self::preview_row(ix, row, diff.as_deref(), open, &colors, &mono, cx);
                        let here = marked == Some(ix);
                        Some(
                            row.when(here, |row| row.bg(colors.primary.opacity(0.14)))
                                .into_any_element(),
                        )
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.scroll)
        .size_full()
    }
}
