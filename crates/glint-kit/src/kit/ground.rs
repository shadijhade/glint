//! What is under something else, and goes by where the parts of that are.

use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, LayoutId, Pixels, Style, Window,
    relative, size,
};

/// Something on a ground of its own. See [`on_ground`].
pub struct OnGround {
    ground: Option<AnyElement>,
    content: AnyElement,
}

/// `content`, which has all of the box this is put in, over a `ground` that has it too. The ground is painted first and gets
/// its place last: in each frame it can go by where the parts of the content have come to be.
#[must_use]
pub fn on_ground(ground: Option<AnyElement>, content: impl IntoElement) -> OnGround {
    OnGround {
        ground,
        content: content.into_any_element(),
    }
}

impl IntoElement for OnGround {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for OnGround {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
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
        let style = Style {
            size: size(relative(1.).into(), relative(1.).into()),
            ..Style::default()
        };
        let ground = self.ground.as_mut().map(|ground| ground.request_layout(window, cx));
        let content = self.content.request_layout(window, cx);
        (
            window.request_layout(style, ground.into_iter().chain([content]), cx),
            (),
        )
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        (): &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        self.content.prepaint(window, cx);
        if let Some(ground) = &mut self.ground {
            ground.prepaint(window, cx);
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
        if let Some(ground) = &mut self.ground {
            ground.paint(window, cx);
        }
        self.content.paint(window, cx);
    }
}
