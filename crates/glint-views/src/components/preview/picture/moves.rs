//! Zooming a picture and moving it about: with the wheel, the fingers, the pointer and the keys.

use super::viewport::{Step, Viewport, Zoom};
use super::{Load, PictureView};
use crate::components::preview::previewer::{Copyable, Framed, Previewer, copy_color};
use crate::components::preview::toolbar::{ZoomCommand, pinch_zoom, wheel_zoom};
use crate::kit::prelude::*;
use gpui_kit::{Keystroke, MouseMoveEvent, PinchEvent, ScrollEvent};

/// How far an arrow key, or a line of the wheel, moves it.
const LINE: Pixels = px(48.);
/// How much of its space a page is.
const PAGE: f32 = 0.85;

/// What the pointer does while its button is held.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Drag {
    /// It moves the picture: where it was last.
    Picture(Point<Pixels>),
    /// It selects text.
    Text,
}

impl Previewer for PictureView {
    fn is_ready(&self, _: &App) -> bool {
        !matches!(self.load, Load::Loading)
    }

    fn framed(&self, window: &Window, _: &App) -> Option<Framed> {
        let own = match &self.load {
            Load::Loading => None,
            Load::Ready(ready) => Some(ready.own.on_screen(window.scale_factor())),
            Load::Failed(_) => return None,
        };
        let space = self.space.get().size;
        Some(Framed {
            own,
            stand_in: None,
            space,
        })
    }

    /// All of it shows, so a press moves nothing in it, and there is no color to copy and no word to select there.
    fn holds_box(&self, at: Point<Pixels>, _: &App) -> bool {
        self.room.is_quick_looks()
            && self.space.get().contains(&at)
            && !self.colors
            && !self.is_over_text(at)
            && self.shows_all()
    }

    fn page(&mut self, page: Page, cx: &mut Context<Self>) -> bool {
        let step = self.space.get().size.height * PAGE;
        self.move_by(point(px(0.), page.moved(px(0.), step)), cx)
    }

    fn zoom_with(&mut self, command: ZoomCommand, cx: &mut Context<Self>) -> bool {
        self.zoom_to(
            |viewport, zoom| match command {
                ZoomCommand::In => viewport.stepped(zoom, Step::In),
                ZoomCommand::Out => viewport.stepped(zoom, Step::Out),
                ZoomCommand::Fit => Zoom::Fit,
                ZoomCommand::Actual => viewport.actual(),
            },
            None,
            cx,
        )
    }

    fn copyable(&self, _: &Window, _: &App) -> Option<Copyable> {
        let color = self.pointer.and_then(|at| self.color_at(at)).map(Copyable::Color);
        color.or_else(|| self.selected().map(Copyable::Text))
    }

    fn select_all(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.select_everything(cx);
    }

    /// All of it shows, so that no arrow moves it: a press on a word gave it the keyboard for Ctrl+C.
    fn leaves_keys(&self, window: &Window, _: &App) -> bool {
        self.focus.is_focused(window) && self.shows_all()
    }
}

impl PictureView {
    /// The picture in its space; None until it was read.
    fn viewport(&self) -> Option<Viewport> {
        match &self.load {
            Load::Ready(ready) => Some(ready.viewport),
            Load::Loading | Load::Failed(_) => None,
        }
    }

    /// Whether there is a picture and all of it shows: there is nothing to move then.
    fn shows_all(&self) -> bool {
        let shows = |viewport: Viewport| !viewport.can_pan(viewport.times(self.zoom));
        self.viewport().is_some_and(shows)
    }

    /// Zooms to what `next` makes of the zoom there is. What is at `at` in the window stays there, or what is in the
    /// middle of the space when that isn't said. Returns whether there is a picture to zoom.
    pub(super) fn zoom_to(
        &mut self,
        next: impl FnOnce(Viewport, Zoom) -> Zoom,
        at: Option<Point<Pixels>>,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(viewport) = self.viewport() else {
            return false;
        };
        let next = next(viewport, self.zoom);
        let middle = self.space.get().center();
        let at = at.unwrap_or(middle) - middle;
        self.pan = viewport.about(at, self.pan, viewport.times(self.zoom), viewport.times(next));
        self.zoom = next;
        cx.notify();
        true
    }

    /// Moves the picture by `by`, as far as its edges go. Returns whether it moved.
    pub(super) fn move_by(&mut self, by: Point<Pixels>, cx: &mut Context<Self>) -> bool {
        let Some(viewport) = self.viewport() else {
            return false;
        };
        let pan = viewport.held(self.pan + by, viewport.times(self.zoom));
        if pan == self.pan {
            return false;
        }
        self.pan = pan;
        cx.notify();
        true
    }

    /// The wheel over the picture: with Ctrl it zooms about the pointer. Without, it moves a picture there is more of
    /// than its space shows, with Shift sideways. When that moves nothing the wheel is for what the picture is in.
    pub(super) fn on_wheel(&mut self, event: &ScrollEvent, cx: &mut Context<Self>) {
        if event.modifiers.control {
            let factor = wheel_zoom(&event.delta);
            self.zoom_to(|viewport, zoom| viewport.scaled(zoom, factor), Some(event.position), cx);
            cx.stop_propagation();
            return;
        }
        let delta = event.delta.pixel_delta(LINE);
        let by = if event.modifiers.shift {
            point(delta.x + delta.y, px(0.))
        } else {
            delta
        };
        if self.move_by(by, cx) {
            cx.stop_propagation();
        }
    }

    /// Two fingers on a touchpad going apart or together.
    pub(super) fn on_pinch(&mut self, event: &PinchEvent, cx: &mut Context<Self>) {
        let factor = pinch_zoom(event);
        self.zoom_to(|viewport, zoom| viewport.scaled(zoom, factor), Some(event.position), cx);
        cx.stop_propagation();
    }

    /// A press on the picture. With the colors lens it copies the color under it, and on a word it selects. Else it takes
    /// hold of the picture, and a second press goes between all of the picture and its own size.
    pub(super) fn on_pointer_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // Unless a word is pressed, the keyboard stays where it is: in the files, whose arrow keys go on to the next
        // picture.
        window.prevent_default();
        if self.colors {
            if let Some(hex) = self.color_at(event.position) {
                copy_color(&hex, window, cx);
            }
        } else if self.is_over_text(event.position) {
            self.press_on_text(event, window, cx);
        } else if window.clicks_on("preview-picture", event.click_count) == 2 {
            self.zoom_to(Viewport::toggled, Some(event.position), cx);
        } else {
            self.drag = Some(Drag::Picture(event.position));
            cx.notify();
        }
    }

    /// The pointer moved over the picture's space.
    pub(super) fn on_pointer_over(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        if self.colors {
            self.pointer = Some(event.position);
        }
        if self.colors || self.is_over_text(event.position) != self.over_text {
            cx.notify();
        }
    }

    /// The pointer moved somewhere in the window: it moves the picture or selects text while the button is held.
    pub(super) fn on_pointer_move(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        match self.drag {
            None => {}
            // The button came up where the window didn't hear it.
            Some(_) if !event.dragging() => self.let_go(cx),
            Some(Drag::Text) => self.select_to(event.position, cx),
            Some(Drag::Picture(from)) => {
                self.drag = Some(Drag::Picture(event.position));
                self.move_by(event.position - from, cx);
            }
        }
    }

    /// The button came up.
    pub(super) fn let_go(&mut self, cx: &mut Context<Self>) {
        if self.drag.take().is_some() {
            cx.notify();
        }
    }

    /// The pointer left the picture's space, or came into it.
    pub(super) fn on_hover(&mut self, over: bool, cx: &mut Context<Self>) {
        if !over && self.pointer.take().is_some() {
            cx.notify();
        }
    }

    /// The color at `at` in the window, if that is on the picture.
    fn color_at(&self, at: Point<Pixels>) -> Option<SharedString> {
        self.loupe(at).map(|loupe| loupe.name())
    }

    /// The keys, while the picture or a tool under it has the keyboard.
    pub(super) fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let taken = self.text_key(&event.keystroke, window, cx)
            || match ZoomCommand::of(&event.keystroke) {
                Some(command) => self.zoom_with(command, cx),
                None => self.arrow(&event.keystroke).is_some_and(|by| self.move_by(by, cx)),
            };
        if taken {
            cx.stop_propagation();
        }
    }

    /// How an arrow key moves the picture: a line, with Shift a page. The picture goes the other way than one looks.
    fn arrow(&self, keystroke: &Keystroke) -> Option<Point<Pixels>> {
        let modifiers = keystroke.modifiers;
        if modifiers.control || modifiers.alt || modifiers.platform {
            return None;
        }
        let space = self.space.get().size;
        let step = |side: Pixels| if modifiers.shift { side * PAGE } else { LINE };
        let (across, down) = (step(space.width), step(space.height));
        Some(match keystroke.key.as_str() {
            "left" => point(across, px(0.)),
            "right" => point(-across, px(0.)),
            "up" => point(px(0.), down),
            "down" => point(px(0.), -down),
            _ => return None,
        })
    }
}
