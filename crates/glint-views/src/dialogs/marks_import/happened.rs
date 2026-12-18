//! What happened: every item of an import with what became of it, in a list that draws what is on screen.

use super::words::became_words;
use super::{ROW_HEIGHT, WIDTH};
use crate::kit::label_and_value;
use crate::kit::prelude::*;
use crate::{clipboard, t, theme};
use glint_core::marks::import::Became;
use gpui_kit::UniformListScrollHandle;
use std::ops::Range;
use std::sync::Arc;

/// Every item of an import with what happened to it, in a list that draws only the rows on screen.
pub(super) struct WhatHappened {
    items: Arc<Vec<(String, Became)>>,
    scroll: UniformListScrollHandle,
}

impl WhatHappened {
    /// The list for `items` (path, what became of it).
    pub(super) fn new(items: Arc<Vec<(String, Became)>>) -> Self {
        Self {
            items,
            scroll: UniformListScrollHandle::new(),
        }
    }

    /// The lines Copy puts on the clipboard: path, a tab, the outcome.
    pub(super) fn lines(&self) -> String {
        self.items
            .iter()
            .map(|(path, became)| format!("{path}\t{}", became_words(became)))
            .collect::<Vec<_>>()
            .join("\n")
    }
}

impl Render for WhatHappened {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        super::main_action(cx, true, |_, window, cx| window.close_dialog(cx));
        let items = self.items.clone();
        let total = items.len();
        let colors = t;
        let list = uniform_list(
            "marks-happened-rows",
            total,
            cx.processor(move |_, range: Range<usize>, _, _| {
                range
                    .filter_map(|ix| {
                        let (path, became) = items.get(ix)?;
                        let outcome = became_words(became);
                        Some(
                            row_start()
                                .id(("marks-happened-row", ix))
                                .role(Role::ListItem)
                                .aria_label(label_and_value(path, &outcome))
                                .test_support()
                                .w_full()
                                .h(rems(ROW_HEIGHT))
                                .items_center()
                                .gap(space(2.))
                                .px(space(2.))
                                .text_size(theme::size::XS)
                                .child(div().flex_1().min_w_0().truncate().child(isolate(path.clone())))
                                .child(
                                    div()
                                        .flex_none()
                                        .max_w(rems(20.))
                                        .truncate()
                                        .text_color(colors.muted_foreground)
                                        .child(isolate(outcome)),
                                )
                                .into_any_element(),
                        )
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.scroll)
        .size_full();
        col()
            .id("marks-happened")
            .role(Role::Group)
            .aria_label(t!("What happened"))
            .test_support()
            .gap(space(3.))
            .text_size(theme::size::SM)
            .text_start()
            .pt(space(1.))
            .child(
                div()
                    .relative()
                    .h(rems(ROW_HEIGHT * glint_model::num::nearest_f32(total.clamp(3, 12))))
                    .child(keeps_wheel(&self.scroll))
                    .child(
                        div()
                            .id("marks-happened-list")
                            .role(Role::List)
                            .aria_label(t!("Items"))
                            .test_support()
                            .size_full()
                            .child(list),
                    ),
            )
            .child(
                row_start()
                    .justify_end()
                    .gap(space(2.))
                    .child(
                        Button::new("marks-happened-copy")
                            .ghost()
                            .label(t!("Copy"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                if clipboard::copy_text(cx, this.lines()).is_err() {
                                    window.push_notification(clipboard::not_copied(t!("Couldn't copy the list")), cx);
                                }
                            })),
                    )
                    .child(
                        Button::new("marks-happened-close")
                            .primary()
                            .label(t!("Close"))
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    ),
            )
    }
}

/// Opens What happened for `items`.
pub(super) fn open_what_happened(window: &mut Window, cx: &mut App, items: Arc<Vec<(String, Became)>>) {
    let view = cx.new(|_| WhatHappened::new(items));
    super::show(window, cx, t!("What happened"), px(WIDTH), view);
}
