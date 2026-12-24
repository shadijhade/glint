//! How much room a previewer has. There is little at the foot of the sidebar: there what is shown has all of it, and the
//! tools lie over it while the pointer is on the preview, or the keyboard on one of them.

use super::Place;
use crate::kit::prelude::*;
use crate::theme::glass::{OnPane as _, Pane};
use crate::theme::{self, Ground};

/// The previewer around tools that come with the pointer.
const AROUND: &str = "preview-with-little-room";

/// A previewer's room, which says where its tools go.
pub(super) struct Room {
    /// None until it is told: there is all the room it wants then.
    place: Option<Place>,
    /// Around the tools, which stay while one of them has the keyboard.
    tools: FocusHandle,
}

impl Room {
    pub(super) fn new(cx: &App) -> Self {
        Room {
            place: None,
            tools: cx.focus_handle(),
        }
    }

    /// The previewer is drawn at `place`.
    pub(super) fn is_at(&mut self, place: Place) {
        self.place = Some(place);
    }

    /// Whether it is Quick Look's.
    pub(super) fn is_quick_looks(&self) -> bool {
        self.place == Some(Place::QuickLook)
    }

    /// Whether there is little of it.
    pub(super) fn is_little(&self, cx: &App) -> bool {
        self.place.is_some_and(|place| place.has_little_room(cx))
    }

    /// `preview`, whose tools come as the pointer does ([`Room::with_the_pointer`]).
    pub(super) fn around<E: InteractiveElement + Styled>(preview: E) -> E {
        preview.relative().group(AROUND)
    }

    /// `tools`, there while the pointer is on the preview around them or the keyboard on one of them.
    pub(super) fn with_the_pointer(&self, tools: Div, window: &Window, cx: &App) -> Stateful<Div> {
        let stay = self.tools.contains_focused(window, cx);
        tools
            .id("preview-tools-with-the-pointer")
            .track_focus(&self.tools)
            .when(!stay, |tools| {
                tools.opacity(0.).group_hover(AROUND, |style| style.opacity(1.))
            })
    }

    /// `tools` on a small plate over the foot of the preview, there with the pointer.
    pub(super) fn over_the_foot(&self, tools: impl IntoElement, window: &Window, cx: &App) -> Stateful<Div> {
        let t = theme::tokens(cx);
        let plate = div()
            .occlude()
            .max_w_full()
            .px(space(1.5))
            .py(space(1.))
            .rounded(theme::size::RADIUS)
            .border_1()
            .border_color(t.border)
            .shadow(theme::elevation::raised(cx))
            .pane(Pane::Floating, Ground::plain(t.card.alpha(1.)), cx)
            .child(tools);
        let foot = div()
            .absolute()
            .bottom(space(1.5))
            .left(space(1.5))
            .right(space(1.5))
            .flex()
            .justify_center();
        self.with_the_pointer(foot.child(plate), window, cx)
    }
}
