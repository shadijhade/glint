//! The bytes view.

use super::analysis::{ByteRow, byte_row, differing};
use super::backend::{Backend, BytesWindow, Side, run};
use super::text::{TextPane, side_tone};
use super::{BYTES_ROW, KEPT_WINDOWS, LINE, PAGE_ROWS, WINDOW};
use crate::components::keyed::keyed;
use crate::i18n::Separator;
use crate::kit::prelude::*;
use crate::kit::{label_and_value, page_list};
use crate::{actions, t, theme};
use glint_model::format::{format_size, plural};
use glint_model::hex::{hex, parse_offset};
use glint_model::num::usize_from_u64;
use gpui_kit::{HighlightStyle, ScrollStrategy, StyledText, UniformListScrollHandle};
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

/// A window of bytes: being read, or here.
enum Slot {
    Loading,
    Ready(Arc<BytesWindow>),
}

/// Where the first difference between the files is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum First {
    /// Still looking.
    Looking,
    /// The files are the same.
    Same,
    /// At this offset.
    At(u64),
}

impl First {
    /// The offset, if there is a difference.
    fn at(self) -> Option<u64> {
        match self {
            Self::At(at) => Some(at),
            Self::Looking | Self::Same => None,
        }
    }
}

/// Both files' bytes side by side in hex, 16 to a row, with the next and previous place they
/// differ. The bytes are read 64 KB at a time as rows are drawn.
pub(super) struct BytesPane {
    backend: Arc<dyn Backend>,
    left: String,
    right: String,
    windows: HashMap<u64, Slot>,
    /// Both files' sizes, once the first window is in.
    sizes: Option<(u64, u64)>,
    error: Option<SharedString>,
    /// The difference the list is at (`shown`).
    shown: Option<u64>,
    first: First,
    busy: bool,
    /// Which page of rows the list holds (a page is [`PAGE_ROWS`] rows).
    page: u64,
    pub(super) offset: Entity<InputState>,
    scroll: UniformListScrollHandle,
    focus: FocusHandle,
    _typing: Subscription,
}

/// What a frame of the bytes list needs.
struct BytesFrame {
    t: theme::Tokens,
    shown: Option<u64>,
    mono: SharedString,
}

impl BytesPane {
    /// The bytes of `left` and `right`; the first window and the first difference are asked for at once.
    pub(super) fn new(
        backend: Arc<dyn Backend>,
        left: &Side,
        right: &Side,
        focus: FocusHandle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let offset = cx.new(|cx| InputState::new(window, cx).placeholder(t!("Go to 0x…")));
        let typing = cx.subscribe_in(&offset, window, Self::on_offset_input);
        let mut pane = Self {
            backend,
            left: left.path.clone(),
            right: right.path.clone(),
            windows: HashMap::new(),
            sizes: None,
            error: None,
            shown: None,
            first: First::Looking,
            busy: false,
            page: 0,
            offset,
            scroll: UniformListScrollHandle::new(),
            focus,
            _typing: typing,
        };
        pane.load(0, cx);
        let looking = pane.backend.next_difference(&pane.left, &pane.right, 0);
        cx.spawn(async move |this, cx| {
            let found = run(looking).await;
            this.update(cx, |this, cx| {
                match found {
                    Ok(at) => {
                        this.first = at.map_or(First::Same, First::At);
                        if let Some(at) = at {
                            this.show(at, cx);
                        }
                    }
                    Err(reason) => this.error = Some(reason.to_string().into()),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        pane
    }

    /// The difference the list is at.
    #[cfg(test)]
    pub(super) fn shown_offset(&self) -> Option<u64> {
        self.shown
    }

    /// Where the first difference is.
    #[cfg(test)]
    pub(super) fn first_difference(&self) -> First {
        self.first
    }

    fn rows_total(&self) -> u64 {
        let size = self.sizes.map_or(0, |(a, b)| a.max(b));
        size.div_ceil(BYTES_ROW)
    }

    fn pages(&self) -> u64 {
        self.rows_total().div_ceil(PAGE_ROWS).max(1)
    }

    /// Reads window `n` unless it is here or on its way.
    fn load(&mut self, n: u64, cx: &mut Context<Self>) {
        if self.windows.contains_key(&n) {
            return;
        }
        self.windows.insert(n, Slot::Loading);
        let asked = self.backend.bytes(
            &self.left,
            &self.right,
            n * WINDOW,
            u32::try_from(WINDOW).unwrap_or(u32::MAX),
        );
        cx.spawn(async move |this, cx| {
            let got = run(asked).await;
            this.update(cx, |this, cx| {
                match got {
                    Ok(window) => {
                        this.sizes = Some((window.left_size, window.right_size));
                        this.windows.insert(n, Slot::Ready(Arc::new(window)));
                        this.forget_far(n);
                    }
                    Err(reason) => this.error = Some(reason.to_string().into()),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Lets go of the windows farthest from `near` beyond the ones kept.
    fn forget_far(&mut self, near: u64) {
        while self.windows.len() > KEPT_WINDOWS {
            let farthest = self.windows.keys().copied().max_by_key(|n| n.abs_diff(near));
            match farthest {
                Some(n) if n != near => {
                    self.windows.remove(&n);
                }
                _ => break,
            }
        }
    }

    /// Shows the difference at `offset`: the page it is on, scrolled to its row.
    pub(super) fn show(&mut self, offset: u64, cx: &mut Context<Self>) {
        self.shown = Some(offset);
        let row = offset / BYTES_ROW;
        self.page = row / PAGE_ROWS;
        self.scroll
            .scroll_to_item_strict(usize::try_from(row % PAGE_ROWS).unwrap_or(0), ScrollStrategy::Center);
        cx.notify();
    }

    /// The next difference after the row the list is at (`next`).
    pub(super) fn next(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        cx.notify();
        let from = (self.shown.unwrap_or(0) / BYTES_ROW + 1) * BYTES_ROW;
        let asked = self.backend.next_difference(&self.left, &self.right, from);
        cx.spawn_in(window, async move |this, cx| {
            let found = run(asked).await;
            this.update_in(cx, |this, window, cx| {
                this.busy = false;
                match found {
                    Ok(Some(at)) => this.show(at, cx),
                    Ok(None) => window.push_notification(
                        Notification::info(t!("No more differences after this one")).id::<BytesToast>(),
                        cx,
                    ),
                    Err(reason) => this.error = Some(reason.to_string().into()),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The last difference before the row the list is at (`prev`).
    pub(super) fn prev(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let shown = self.shown.unwrap_or(0);
        if self.busy || shown == 0 {
            return;
        }
        self.busy = true;
        cx.notify();
        let before = shown / BYTES_ROW * BYTES_ROW;
        let asked = self.backend.prev_difference(&self.left, &self.right, before);
        cx.spawn_in(window, async move |this, cx| {
            let found = run(asked).await;
            this.update_in(cx, |this, window, cx| {
                this.busy = false;
                match found {
                    Ok(Some(at)) => this.show(at, cx),
                    Ok(None) => window.push_notification(
                        Notification::info(t!("No earlier differences before this one")).id::<BytesToast>(),
                        cx,
                    ),
                    Err(reason) => this.error = Some(reason.to_string().into()),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Enter in the offset box: go to 0x1F00, or 8192.
    fn on_offset_input(
        &mut self,
        input: &Entity<InputState>,
        event: &InputEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !matches!(event, InputEvent::PressEnter { .. }) {
            return;
        }
        let max = self.sizes.map_or(0, |(a, b)| a.max(b));
        if let Some(offset) = parse_offset(&input.read(cx).value()).filter(|&o| o < max) {
            self.show(offset, cx);
        }
    }

    /// Moves a page of rows (the buttons for files too long for one).
    fn go_page(&mut self, page: u64, cx: &mut Context<Self>) {
        self.page = page.min(self.pages() - 1);
        self.scroll.scroll_to_item_strict(0, ScrollStrategy::Top);
        cx.notify();
    }

    /// Page Up and Page Down on the list.
    pub(super) fn page(&mut self, page: Page) -> bool {
        page_list(&self.scroll, page)
    }

    /// One side of a row: its hex and its characters, differing bytes marked and the one shown stronger.
    fn byte_side(side: usize, mine: &ByteRow, diff: &[bool], offset: u64, frame: &BytesFrame) -> impl IntoElement {
        let t = &frame.t;
        let tone = side_tone(side);
        let mut cell_marks: Vec<(Range<usize>, HighlightStyle)> = Vec::new();
        let mut char_marks: Vec<(Range<usize>, HighlightStyle)> = Vec::new();
        for (k, (cell, ch)) in mine.cell_ranges.iter().zip(&mine.char_ranges).enumerate() {
            let here = frame.shown == Some(offset + k as u64);
            if !(here || diff.get(k).copied().unwrap_or(false)) {
                continue;
            }
            let color = if here {
                t.primary.opacity(0.5)
            } else {
                tone.opacity(0.3)
            };
            let style = HighlightStyle {
                background_color: Some(color),
                ..Default::default()
            };
            cell_marks.push((cell.clone(), style));
            char_marks.push((ch.clone(), style));
        }
        row()
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .whitespace_nowrap()
            .gap(space(3.))
            .when(side == 1, |this| this.border_l_1().border_color(t.border).pl(space(3.)))
            .child(StyledText::new(mine.cells.clone()).with_highlights(cell_marks))
            .child(
                div()
                    .text_color(t.muted_foreground)
                    .child(StyledText::new(mine.chars.clone()).with_highlights(char_marks)),
            )
    }

    /// The list's row `ix` of the page.
    fn row(&mut self, ix: usize, frame: &BytesFrame, cx: &mut Context<Self>) -> AnyElement {
        let t = &frame.t;
        let offset = (self.page * PAGE_ROWS + ix as u64) * BYTES_ROW;
        let n = offset / WINDOW;
        let ready = match self.windows.get(&n) {
            Some(Slot::Ready(window)) => Some(window.clone()),
            Some(Slot::Loading) => None,
            None => {
                self.load(n, cx);
                None
            }
        };
        let label = hex(offset, 8);
        let offset_cell = div()
            .w(space(20.))
            .flex_none()
            .text_color(t.muted_foreground.opacity(0.7))
            .child(label.clone());
        let Some(window) = ready else {
            return row()
                .id(("compare-bytes-row", ix))
                .role(Role::Row)
                .aria_label(label)
                .test_support()
                .h(LINE)
                .child(offset_cell.text_color(t.muted_foreground.opacity(0.5)))
                .into_any_element();
        };
        let local = usize::try_from(offset - n * WINDOW).unwrap_or(usize::MAX);
        let slice = |bytes: &[u8]| -> Vec<u8> {
            bytes
                .get(local..)
                .map(|rest| rest[..rest.len().min(usize_from_u64(BYTES_ROW))].to_vec())
                .unwrap_or_default()
        };
        let (l, r) = (slice(&window.left), slice(&window.right));
        let (left, right) = (byte_row(&l), byte_row(&r));
        let sides = t!("{left} | {right}", left = left.cells.trim(), right = right.cells.trim());
        let aria = label_and_value(&label, &sides);
        row()
            .id(("compare-bytes-row", ix))
            .role(Role::Row)
            .aria_label(aria)
            .test_support()
            .h(LINE)
            .w_full()
            .gap(space(3.))
            .child(offset_cell)
            .child(Self::byte_side(0, &left, &differing(&l, &r), offset, frame))
            .child(Self::byte_side(1, &right, &differing(&r, &l), offset, frame))
            .into_any_element()
    }
}

/// Marks the bytes view's "no more differences" notification, so a second replaces the first.
struct BytesToast;

impl BytesPane {
    /// The verdict at the toolbar's start: still looking, the same, or where the first difference is.
    fn verdict(&self, t: &theme::Tokens) -> AnyElement {
        match (self.first, self.shown) {
            (First::Looking, _) => row()
                .id("compare-bytes-verdict")
                .role(Role::Status)
                .aria_label(t!("Looking for where they differ…"))
                .test_support()
                .gap(space(1.5))
                .child(Spinner::new().xsmall())
                .child(t!("Looking for where they differ…"))
                .into_any_element(),
            (First::Same, _) => {
                let text = t!("The same, byte for byte");
                row()
                    .id("compare-bytes-verdict")
                    .role(Role::Status)
                    .aria_label(text.clone())
                    .test_support()
                    .gap(space(1.5))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(t.foreground)
                    .child(icon(IconName::CircleCheck).size_3p5().text_color(t.success))
                    .child(text)
                    .into_any_element()
            }
            (First::At(first), shown) => {
                let text = match shown {
                    Some(at) => t!("At 0x{offset}", offset = hex(at, 8)),
                    None => t!("First difference at 0x{offset}", offset = hex(first, 8)),
                };
                div()
                    .id("compare-bytes-verdict")
                    .role(Role::Status)
                    .aria_label(text.clone())
                    .test_support()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(t.foreground)
                    .child(text)
                    .into_any_element()
            }
        }
    }

    /// The buttons that turn the page of a file longer than one page, or none for a short one.
    fn page_buttons(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let pages = self.pages();
        (pages > 1).then(|| {
            row_start()
                .gap(space(1.))
                .child(
                    Button::new("compare-bytes-part-before")
                        .ghost()
                        .xsmall()
                        .icon(IconName::ChevronLeft)
                        .disabled(self.page == 0)
                        .tooltip(t!("The part before"))
                        .accessibility_label(t!("The part before"))
                        .on_click(cx.listener(|this, _, _, cx| this.go_page(this.page.saturating_sub(1), cx))),
                )
                .child(
                    Button::new("compare-bytes-part-after")
                        .ghost()
                        .xsmall()
                        .icon(IconName::ChevronRight)
                        .disabled(self.page + 1 >= pages)
                        .tooltip(t!("The part after"))
                        .accessibility_label(t!("The part after"))
                        .on_click(cx.listener(|this, _, _, cx| this.go_page(this.page + 1, cx))),
                )
        })
    }

    /// The toolbar: the verdict, the sizes, paging, the offset box and the previous and next difference.
    fn toolbar(
        &self,
        left_size: u64,
        right_size: u64,
        t: &theme::Tokens,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let can_move = matches!(self.first, First::At(_)) && !self.busy;
        let at_first = self
            .shown
            .zip(self.first.at())
            .is_some_and(|(shown, first)| shown <= first);
        let previous = keyed("Previous difference ({0})", &[&actions::ComparePreviousChange]);
        let next = keyed("Next difference ({0})", &[&actions::CompareNextChange]);
        row_start()
            .id("compare-bytes-toolbar")
            .role(Role::Toolbar)
            .aria_label(t!("Comparison"))
            .test_support()
            .w_full()
            .h(space(9.))
            .flex_none()
            .gap(space(2.))
            .px(space(3.5))
            .border_b_1()
            .border_color(t.border)
            .text_size(theme::size::XS)
            .text_color(t.muted_foreground)
            .children(crate::kit::set_apart(
                [
                    self.verdict(t),
                    div()
                        .truncate()
                        .min_w_0()
                        .child(sizes_text(left_size, right_size))
                        .into_any_element(),
                ],
                Separator::Dot,
            ))
            .child(div().flex_1())
            .children(self.page_buttons(cx))
            .child(
                Input::new(&self.offset)
                    .small()
                    .w(space(28.))
                    .aria_label(t!("Go to byte offset")),
            )
            .child(
                Button::new("compare-bytes-previous")
                    .ghost()
                    .xsmall()
                    .loading(self.busy)
                    .icon(IconName::ChevronUp)
                    .disabled(!can_move || at_first || self.shown.is_none_or(|s| s == 0))
                    .tooltip(previous.clone())
                    .accessibility_label(previous)
                    .on_click(cx.listener(|this, _, window, cx| {
                        window.focus(&this.focus, cx);
                        this.prev(window, cx);
                    })),
            )
            .child(
                Button::new("compare-bytes-next")
                    .ghost()
                    .xsmall()
                    .icon(IconName::ChevronDown)
                    .disabled(!can_move)
                    .tooltip(next.clone())
                    .accessibility_label(next)
                    .on_click(cx.listener(|this, _, window, cx| {
                        window.focus(&this.focus, cx);
                        this.next(window, cx);
                    })),
            )
    }
}

impl Render for BytesPane {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        if let Some(reason) = self.error.clone() {
            return TextPane::centered("compare-bytes-error", Role::Alert, &reason, &t)
                .child(icon(IconName::TriangleAlert).size_6().text_color(t.destructive))
                .child(reason)
                .into_any_element();
        }
        let Some((left_size, right_size)) = self.sizes else {
            return TextPane::centered("compare-bytes-loading", Role::Status, &t!("Reading the files…"), &t)
                .child(Spinner::new().color(t.primary))
                .into_any_element();
        };

        let toolbar = self.toolbar(left_size, right_size, &t, cx);

        let rows_in_page =
            usize::try_from(self.rows_total().saturating_sub(self.page * PAGE_ROWS).min(PAGE_ROWS)).unwrap_or(0);
        let frame = Rc::new(BytesFrame {
            t: t.clone(),
            shown: self.shown,
            mono: theme::mono_font(cx),
        });
        let mono = frame.mono.clone();
        let list = uniform_list(
            "compare-bytes-rows",
            rows_in_page,
            cx.processor(move |this, range: Range<usize>, _, cx| {
                range.map(|ix| this.row(ix, &frame, cx)).collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.scroll)
        .size_full();
        col()
            .id("compare-bytes")
            .size_full()
            .min_h_0()
            .child(toolbar)
            .child(
                div()
                    .id("compare-bytes-table")
                    .role(Role::Table)
                    .aria_label(t!("Bytes side by side"))
                    .test_support()
                    .relative()
                    .text_left()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .px(space(3.5))
                    .font_family(mono)
                    .text_size(theme::size::XS)
                    .child(keeps_wheel(&self.scroll))
                    .child(list)
                    .vertical_scrollbar(&self.scroll),
            )
            .into_any_element()
    }
}

/// The two files' sizes, and how far apart they are when they differ: "1.2 KB and 1.3 KB (3 bytes apart)".
pub(super) fn sizes_text(left: u64, right: u64) -> SharedString {
    let sizes = t!(
        "{left} and {right}",
        left = format_size(left),
        right = format_size(right)
    );
    if left == right {
        sizes
    } else {
        t!(
            "{sizes} ({bytes} apart)",
            sizes = sizes,
            bytes = plural(usize_from_u64(left.abs_diff(right)), "byte")
        )
    }
}
