//! The label beside a list's scroll bar while its thumb is held. A long folder goes by too fast to read then, and this
//! says what it has come to ([`whereabouts`]). The list and the grid share it.

use crate::explorer::Rows;
use crate::kit::prelude::*;
use crate::theme;
use glint_model::entries::SortKey;
use glint_model::format::now_ms;
use glint_model::whereabouts::whereabouts;
use gpui_kit::base::ScrollbarHandle;
use std::cell::Cell;
use std::rc::Rc;

/// The label's height.
const TALL: Rems = Rems(1.75);

/// Something said over the files for a moment, on a card of one line.
pub(super) fn remark(id: &'static str, said: SharedString, cx: &App) -> Stateful<Div> {
    let t = theme::tokens(cx);
    row_start()
        .id(id)
        .role(Role::Status)
        .aria_label(said)
        .h(TALL)
        .px(space(2.5))
        .rounded(theme::size::RADIUS_SM)
        .bg(t.popover)
        .border_1()
        .border_color(t.border)
        .shadow(theme::elevation::floating(cx))
        .text_size(theme::size::SM)
        .text_color(t.popover_foreground)
}

/// A list's scroll handle as its bar has it, which also tells whether the bar's thumb is held.
#[derive(Clone)]
pub struct Thumb {
    scroll: UniformListScrollHandle,
    held: Rc<Cell<bool>>,
}

impl ScrollbarHandle for Thumb {
    fn viewport_bounds(&self) -> Bounds<Pixels> {
        self.scroll.viewport_bounds()
    }

    fn offset(&self) -> Point<Pixels> {
        self.scroll.offset()
    }

    fn set_offset(&self, offset: Point<Pixels>) {
        self.scroll.set_offset(offset);
    }

    fn content_size(&self) -> Size<Pixels> {
        self.scroll.content_size()
    }

    fn start_drag(&self) {
        self.held.set(true);
    }

    fn end_drag(&self) {
        self.held.set(false);
    }
}

impl Thumb {
    /// The thumb of the bar that scrolls with `scroll`. A bar that wasn't drawn for a frame isn't held any more.
    pub fn of(scroll: &UniformListScrollHandle, window: &mut Window, cx: &mut App) -> Self {
        let held = window.use_keyed_state("thumb-held", cx, |_, _| Rc::<Cell<bool>>::default());
        Self {
            scroll: scroll.clone(),
            held: held.read(cx).clone(),
        }
    }

    /// The label, at the height of the pointer that holds the thumb, over the view that the bar is on: what `rows`,
    /// sorted `by` something, have come to with row `first` at the top of a view of `page` rows.
    pub fn label(
        &self,
        rows: &Rows,
        first: usize,
        page: usize,
        by: SortKey,
        cx: &App,
    ) -> Option<impl IntoElement + use<>> {
        let here = rows.get(first).filter(|_| self.held.get())?;
        let there = rows
            .get(first.saturating_add(page))
            .or_else(|| first.checked_sub(page).and_then(|before| rows.get(before)));
        let said = SharedString::from(whereabouts(here, there, by, now_ms())?);
        let label = remark("whereabouts", said.clone(), cx)
            .absolute()
            // The bar is on the right in either direction.
            .right(space(6.))
            .font_weight(FontWeight::SEMIBOLD)
            .child(isolate(said))
            .test_support();
        let layer = fitted(move |view, window, _| {
            let tall = TALL.to_pixels(window.rem_size());
            let at = window.mouse_position().y - view.top() - tall / 2.;
            let at = at.min(view.size.height - tall).max(px(0.));
            div().size_full().relative().child(label.top(at)).into_any_element()
        });
        Some(layer.absolute().inset_0())
    }
}
