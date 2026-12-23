//! A list that goes along with the keyboard.

use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Bounds, Element, ElementId, EntityId, GlobalElementId, InspectorElementId, LayoutId, Pixels,
    ScrollHandle, WeakFocusHandle, Window, point, px,
};

/// How much is to be seen over and under what the keyboard is on.
const AROUND: Pixels = px(8.);

/// A list that goes along with the keyboard. See [`follows_keyboard`].
pub struct FollowsKeyboard {
    list: AnyElement,
    scroll: ScrollHandle,
    view: EntityId,
}

/// `list`, which scrolls by `scroll`, and does so by itself once the keyboard comes to something in it that is out of
/// sight, as it does with Tab. What is pressed stays where it is. `view` is the view the list is in.
#[must_use]
pub fn follows_keyboard(scroll: &ScrollHandle, view: EntityId, list: impl IntoElement) -> FollowsKeyboard {
    FollowsKeyboard {
        list: list.into_any_element(),
        scroll: scroll.clone(),
        view,
    }
}

impl FollowsKeyboard {
    /// Scrolls until all of `item` shows, or its top and as much as fits.
    fn go_to(&self, item: Bounds<Pixels>, window: &Window) {
        let list = self.scroll.bounds();
        // The list can have the keyboard itself.
        let around = ((list.size.height - item.size.height) / 2.).max(px(0.)).min(AROUND);
        let (top, bottom) = (item.top() - around, item.bottom() + around);
        let by = (bottom - list.bottom()).max(px(0.)).min(top - list.top());
        if by != px(0.) {
            self.scroll.set_offset(self.scroll.offset() - point(px(0.), by));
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
