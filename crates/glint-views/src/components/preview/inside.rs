//! What is in a folder, listed under its card: a look into it without going there. The list of an archive's preview has
//! the same rows ([`item_row`]) in the same frame ([`list_of`]).

use super::quick_look;
use crate::components::file_grid::thumbnail::picture_of;
use crate::components::file_list::name_line::name_line;
use crate::explorer::{self, NavOptions};
use crate::kit::prelude::*;
use crate::{i18n, state, t, theme};
use glint_model::entries::{FileEntry, is_hidden};
use glint_model::file_types::kind_of;
use glint_model::format::{format_date_shared, format_size, now_ms};
use glint_model::location::Location;
use gpui_kit::Stateful;
use std::ops::Range;
use std::path::PathBuf;
use std::sync::{Arc, Weak};

/// The most items listed. To find one among more, a person goes into the folder.
const MOST: usize = 1_000;
/// From how wide on the list has room for the items' dates, in rem.
const WITH_DATES: f32 = 28.;

/// The items of a folder, as the read ahead of it found them.
pub(super) struct Inside {
    folder: PathBuf,
    /// The listing that `items` are from, and whether the hidden ones are among them. None until the folder was read.
    from: Option<(Weak<[FileEntry]>, bool)>,
    items: Vec<FileEntry>,
    /// How many more there are than are listed.
    more: usize,
    /// The row the keys are on.
    at: usize,
    scroll: UniformListScrollHandle,
    focus: FocusHandle,
}

impl Inside {
    pub(super) fn new(folder: PathBuf, cx: &mut Context<Self>) -> Self {
        Inside {
            folder,
            from: None,
            items: Vec::new(),
            more: 0,
            at: 0,
            scroll: UniformListScrollHandle::new(),
            focus: cx.focus_handle().tab_stop(true),
        }
    }

    /// Lists `items`, all there are in the folder. The hidden ones are left out as they are in the folder itself.
    pub(super) fn list(&mut self, items: &Arc<[FileEntry]>, cx: &mut Context<Self>) {
        let hidden = state::settings(cx).show_hidden;
        let from = (Arc::downgrade(items), hidden);
        let known = self.from.as_ref();
        if known.is_some_and(|known| known.0.ptr_eq(&from.0) && known.1 == hidden) {
            return;
        }
        self.from = Some(from);
        let mut shown = items.iter().filter(|item| hidden || !is_hidden(item));
        self.items = shown.by_ref().take(MOST).cloned().collect();
        self.more = shown.count();
        self.at = self.at.min(self.items.len().saturating_sub(1));
        cx.notify();
    }

    /// Whether the folder was read.
    pub(super) fn is_read(&self) -> bool {
        self.from.is_some()
    }

    /// Whether it was read, and there is nothing to list.
    pub(super) fn is_empty(&self) -> bool {
        self.is_read() && self.items.is_empty()
    }

    /// How far the list is scrolled.
    #[cfg(test)]
    pub(super) fn top(&self) -> Pixels {
        self.scroll.0.borrow().base_handle.offset().y
    }

    /// How many items aren't listed.
    #[cfg(test)]
    pub(super) fn more(&self) -> usize {
        self.more
    }

    /// Scrolls a page. Returns whether it moved.
    pub(super) fn page(&mut self, page: Page, cx: &mut Context<Self>) -> bool {
        crate::kit::page_view(&self.scroll, page, cx)
    }

    /// Goes into the folder, with the item on row `row` selected.
    fn open(&self, row: usize, window: &mut Window, cx: &mut App) {
        let Some(item) = self.items.get(row) else {
            return;
        };
        let (folder, there) = (
            Location::from_path(self.folder.clone()),
            NavOptions::default().selecting(&item.path),
        );
        quick_look::close(window, cx);
        explorer::explorer(cx).update(cx, |explorer, cx| explorer.navigate(folder, there, cx));
    }

    /// The arrows, Home, End and Enter.
    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.modifiers.modified() {
            return;
        }
        let last = self.items.len().saturating_sub(1);
        self.at = match event.keystroke.key.as_str() {
            "up" => self.at.saturating_sub(1),
            "down" => (self.at + 1).min(last),
            "home" => 0,
            "end" => last,
            "enter" => {
                self.open(self.at, window, cx);
                cx.stop_propagation();
                return;
            }
            _ => return,
        };
        // The line that counts the rest is the end of the list.
        let end = self.at == last && self.more > 0;
        let row = if end { self.items.len() } else { self.at };
        self.scroll.scroll_to_item(row, ScrollStrategy::Nearest);
        cx.stop_propagation();
        cx.notify();
    }

    /// The rows in view.
    fn rows(&mut self, range: Range<usize>, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let on = self.focus.is_focused(window).then_some(self.at);
        let dated = dated(&self.scroll, window);
        range
            .map(|row| self.row(row, on == Some(row), dated, window, cx))
            .collect()
    }

    /// One item. The last row counts the ones that aren't listed.
    fn row(&self, row: usize, on: bool, dated: Option<i64>, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(item) = self.items.get(row) else {
            return line(row)
                .text_color(theme::tokens(cx).muted_foreground)
                .child(t!("and {n} more", n = self.more))
                .test_support()
                .into_any_element();
        };
        let view = cx.entity();
        let line = item_row(
            item,
            row,
            on,
            dated,
            move |cx, away| {
                let items = &view.read(cx).items;
                Some(items.get(row.checked_add_signed(away)?)?.name.as_str())
            },
            window,
            cx,
        );
        line.on_click(cx.listener(move |this, _, window, cx| this.open(row, window, cx)))
            .test_support()
            .into_any_element()
    }
}

/// When it is now, for a list whose items show their dates: one that has room for them.
pub(super) fn dated(scroll: &UniformListScrollHandle, window: &Window) -> Option<i64> {
    let width = scroll.0.borrow().base_handle.bounds().size.width;
    (width >= rems(WITH_DATES).to_pixels(window.rem_size())).then(now_ms)
}

/// The row `row`, with nothing in it.
fn line(row: usize) -> Stateful<Div> {
    row_start()
        .id(("preview-inside-row", row))
        .h(space(7.))
        .w_full()
        .flex_none()
        .gap(space(2.))
        .px(space(3.))
        .text_size(theme::size::SM)
}

/// The row `row`, with `item`: its picture, its name and its size, and where there is room for it its date, as it is
/// said at `dated`. The keys are `on` it, or not, which shows once one was pressed. `beside` gives the name that many
/// rows further down, which a name that is cut is told apart from.
pub(super) fn item_row(
    item: &FileEntry,
    row: usize,
    on: bool,
    dated: Option<i64>,
    beside: impl for<'a> Fn(&'a App, isize) -> Option<&'a str> + 'static,
    window: &Window,
    cx: &App,
) -> Stateful<Div> {
    let t = theme::tokens(cx);
    let ringed = on && window.last_input_was_keyboard();
    let (kind, over) = (kind_of(item), t.accent);
    let picture = picture_of(item, (theme::rem_size(cx) * 1.125).round(), cx);
    let small = |text: SharedString, wide: f32| {
        div()
            .w(rems(wide))
            .flex_none()
            .truncate()
            .text_end()
            .text_size(theme::size::XS)
            .text_color(t.muted_foreground)
            .child(isolate(text))
    };
    let date = dated.map(|now| format_date_shared(item.modified, now, i18n::language()));
    let size = (!item.dir).then(|| format_size(item.size));
    let (name, tip) = name_line(item.name.clone().into(), beside);
    line(row)
        .role(Role::ListBoxOption)
        .aria_label(item.name.clone())
        .when(on, StatefulInteractiveElement::aria_active_descendant)
        .tooltip(tip)
        .rounded(theme::size::RADIUS_SM)
        .border_1()
        .border_color(if ringed { t.ring } else { transparent_black() })
        .hover(move |line| line.bg(over))
        .child(picture)
        .child(name.flex_1().when_some(theme::name_tone(kind, cx), Styled::text_color))
        .children(date.map(|date| small(date.into(), 9.)))
        .child(small(size.unwrap_or_default().into(), 4.5))
}

/// What is around such a list, whose `count` rows `rows` draws: it takes the keyboard with `focus`, and `on_key_down`
/// is what its keys do.
pub(super) fn list_of<R: Fn(Range<usize>, &mut Window, &mut App) -> Vec<AnyElement> + 'static>(
    (count, rows): (usize, R),
    on_key_down: impl Fn(&KeyDownEvent, &mut Window, &mut App) + 'static,
    focus: &FocusHandle,
    scroll: &UniformListScrollHandle,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let rows = uniform_list("preview-inside-rows", count, rows)
        .track_scroll(scroll)
        .size_full();
    div()
        .id("preview-inside")
        .role(Role::ListBox)
        .aria_label(t!("Files"))
        .test_support()
        .track_focus(focus)
        .on_key_down(on_key_down)
        .relative()
        .size_full()
        .child(keeps_wheel(scroll))
        .child(rows)
        .children(focus_ring(focus, window, cx))
        .vertical_scrollbar(scroll)
        .into_any_element()
}

impl Focusable for Inside {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Inside {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let count = self.items.len() + usize::from(self.more > 0);
        let rows = cx.processor(Self::rows);
        list_of(
            (count, rows),
            cx.listener(Self::on_key_down),
            &self.focus,
            &self.scroll,
            window,
            cx,
        )
    }
}
