//! A list that goes along with the keyboard.

use gpui_kit::prelude::*;
use gpui_kit::{
    Along as _, AnyElement, App, Axis, Bounds, Element, ElementId, EntityId, GlobalElementId, InspectorElementId,
    LayoutId, Pixels, ScrollHandle, WeakFocusHandle, Window, px,
};

/// How much is to be seen on both sides of what the keyboard is on, the way the list goes.
const AROUND: Pixels = px(8.);

/// A list that goes along with the keyboard. See [`follows_keyboard`].
pub struct FollowsKeyboard {
    list: AnyElement,
    scroll: ScrollHandle,
    view: EntityId,
    goes: Axis,
}

/// `list`, which scrolls by `scroll`, and does so by itself once the keyboard comes to something in it that is out of
/// sight, as it does with Tab. What is pressed stays where it is. `view` is the view the list is in.
#[must_use]
pub fn follows_keyboard(scroll: &ScrollHandle, view: EntityId, list: impl IntoElement) -> FollowsKeyboard {
    FollowsKeyboard {
        list: list.into_any_element(),
        scroll: scroll.clone(),
        view,
        goes: Axis::Vertical,
    }
}

impl FollowsKeyboard {
    /// The list scrolls from side to side.
    #[must_use]
    pub fn sideways(mut self) -> Self {
        self.goes = Axis::Horizontal;
        self
    }

    /// Scrolls until all of `item` shows, or where it begins and as much as fits.
    fn go_to(&self, item: Bounds<Pixels>, window: &Window) {
        let ends = |bounds: Bounds<Pixels>| {
            let from = bounds.origin.along(self.goes);
            (from, from + bounds.size.along(self.goes))
        };
        let ((first, last), (from, to)) = (ends(self.scroll.bounds()), ends(item));
        // The list can have the keyboard itself.
        let around = ((last - first - (to - from)) / 2.).max(px(0.)).min(AROUND);
        let by = (to + around - last).max(px(0.)).min(from - around - first);
        if by != px(0.) {
            let offset = self.scroll.offset();
            self.scroll.set_offset(offset.apply_along(self.goes, |at| at - by));
            let view = self.view;
            // GPUI drops a redraw that is asked for during a draw.
            window.on_next_frame(move |_, cx| cx.notify(view));
        }
    }
}

impl IntoElement for FollowsKeyboard {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for FollowsKeyboard {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        Some("follows-keyboard".into())
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        (self.list.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        (): &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let is_before = window.focused_bounds().is_some();
        self.list.prepaint(window, cx);
        let found = window.focused_bounds().filter(|_| !is_before);
        let on = found
            .and_then(|_| window.focused(cx))
            .map(|focused| focused.downgrade());
        let Some(id) = id else {
            return;
        };
        let has_come = window.with_element_state(id, |had: Option<Option<WeakFocusHandle>>, _| {
            let has_come = on.is_some() && had.flatten() != on;
            (has_come, on)
        });
        if let Some(item) = found.filter(|_| has_come && window.last_input_was_keyboard()) {
            self.go_to(item, window);
        }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        (): &mut Self::RequestLayoutState,
        (): &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.list.paint(window, cx);
    }
}
