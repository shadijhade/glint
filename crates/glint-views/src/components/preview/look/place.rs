//! Where the box is in the window, and how large. It goes by the shape of what is in it, by where it was dragged to, and
//! by what is to stay under the pointer.

use super::shape::{Ground, Kept, Shape};
use super::{Home, Look};
use crate::components::preview::picture::ahead;
use crate::kit::prelude::*;
use crate::{core_bridge, theme};
use glint_win::window::Hwnd;
use gpui_kit::{EntityId, MouseMoveEvent, Size, canvas, size};
use std::cell::Cell;
use std::rc::Rc;

/// How much larger than its space the preview around a picture is while nothing else is known: its header, its tools and
/// its strip, each in a line, as [`space`] counts.
const AROUND: f32 = 28.;
/// How wide the line around the box is until one was drawn, both sides together.
const LINE: Pixels = px(2.);
/// How far the pointer goes in a press that drags nothing: a hand slips, and a pen more than a mouse.
const SLIP: f64 = 4.;

/// Whether the pointer that was pressed at `from` and is at `to` drags.
fn drags(from: Point<Pixels>, to: Point<Pixels>) -> bool {
    (to - from).magnitude() > SLIP
}

/// Whether `click` is the end of a drag: the button came up somewhere else.
pub(in crate::components::preview) fn ends_a_drag(click: &ClickEvent) -> bool {
    matches!(click, ClickEvent::Mouse(press) if drags(press.down.position, press.up.position))
}

/// The box while the pointer holds it.
#[derive(Clone, Copy, Debug)]
struct Held {
    /// Where the pointer was pressed, in the window.
    at: Point<Pixels>,
    /// Where the box was then.
    from: Bounds<Pixels>,
    /// It is dragged: the pointer went further than a hand slips.
    dragged: bool,
}

/// What is in the box, as it was drawn last.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Inside {
    height: Pixels,
    /// How much wider the box is than that: by the line around it.
    line: Pixels,
}

/// Where the box is, and what it goes by.
pub(super) struct Placement {
    /// Where it was laid out last. For a recording's card, which is as high as what is in it, this is about right.
    at: Bounds<Pixels>,
    inside: Rc<Cell<Inside>>,
    /// How much larger than its space the box around a picture or a video was, the last time one was drawn.
    around: Size<Pixels>,
    held: Option<Held>,
    /// Where it was dragged to.
    put: Option<Bounds<Pixels>>,
    /// What stays where it is while this item is shown, and what will once the next one comes.
    kept: Option<Kept>,
    next: Option<Kept>,
    /// The preview that was in it last, and how large by itself what that shows is.
    shown: Option<EntityId>,
    own: Option<Size<Pixels>>,
}

impl Placement {
    pub(super) fn new(cx: &App) -> Self {
        Placement {
            at: Bounds::default(),
            inside: Rc::new(Cell::new(Inside {
                height: px(0.),
                line: LINE,
            })),
            around: size(LINE, space(AROUND).to_pixels(theme::rem_size(cx)) + LINE),
            held: None,
            put: None,
            kept: None,
            next: None,
            shown: None,
            own: None,
        }
    }

    /// The next item's box is where this one is no longer, unless `under_pointer`: a button to it was pressed there, and
    /// may be again.
    pub(super) fn step(&mut self, under_pointer: bool) {
        self.next = under_pointer.then_some(Kept::Steps(self.at));
    }

    /// Something is done in the strip at the foot, which may be higher then.
    pub(super) fn keep_strip(&mut self) {
        self.kept = Some(Kept::Strip(self.at));
    }

    /// The box goes by nothing that was in it before: it is maximized or no longer, or the window has another size.
    pub(super) fn forget(&mut self) {
        self.kept = None;
        self.next = None;
    }

    /// It was dragged to `at`, as large as it is.
    fn put_to(&mut self, at: Bounds<Pixels>) {
        self.put = Some(at);
        self.kept = self.kept.map(|kept| kept.moved_to(at));
    }

    /// Whether the pointer drags it.
    pub(super) fn is_dragged(&self) -> bool {
        self.held.is_some_and(|held| held.dragged)
    }

    /// How much larger the box is than what is in it.
    fn line(&self) -> Size<Pixels> {
        let line = self.inside.get().line;
        size(line, line)
    }

    /// Measures what is in the box as it is drawn, for `look` to lay it out by.
    pub(super) fn measured(&self, look: EntityId) -> impl IntoElement + use<> {
        let (inside, across) = (self.inside.clone(), self.at.size.width);
        canvas(
            move |drawn, window, _| {
                let now = Inside {
                    height: drawn.size.height,
                    line: across - drawn.size.width,
                };
                if inside.replace(now) != now {
                    window.on_next_frame(move |_, cx| cx.notify(look));
                }
            },
            |_, (), _, _| {},
        )
        .absolute()
        .size_full()
    }

    /// Goes on from what was drawn last: `shown` is the preview in the box, and `shape` the one the box takes from it.
    fn follow(&mut self, shown: EntityId, shape: Option<Shape>) {
        if let Some(around) = shape.and_then(|shape| shape.around) {
            self.around = around + self.line();
        }
        let own = shape.map(|shape| shape.own);
        if self.shown.replace(shown) != Some(shown) {
            self.kept = self.next.take();
        } else if self.own != own && matches!(self.kept, Some(Kept::Strip(_))) {
            // It was turned, or it is shown in another view.
            self.kept = None;
        }
        self.own = own;
    }

    /// How large the box is around something of this `shape` while `kept` stays where it is.
    fn size_for(&self, shape: Option<Shape>, kept: Option<Kept>, ground: Ground) -> Size<Pixels> {
        let shape = shape.map(|Shape { own, around }| {
            let around = around.map_or(self.around, |around| around + self.line());
            (own, around)
        });
        ground.size_for(shape, kept)
    }
}

/// How the dialog is to lay the box out.
pub(super) struct Laid {
    pub size: Size<Pixels>,
    /// Where its foot is, for a card, which is as high as what is in it.
    pub foot: Option<Pixels>,
    /// How far it is from where the dialog layer has one of its own.
    pub by: Point<Pixels>,
}

impl Look {
    /// Lays the box out in `window` for what is in it now, and for what is on its way.
    pub(super) fn lay_out(&mut self, window: &Window, cx: &mut Context<Self>) -> Laid {
        let ground = Ground::of(window, self.maximized, cx);
        let card = self.is_card(cx);
        let shown = self.view(cx).clone();
        let shape = shown.read(cx).shape(window, cx);
        let place = &mut self.place;
        place.follow(shown.entity_id(), shape);
        let kept = place.kept.filter(|_| !card && !self.maximized);
        // The items beside this one are read as large as they will be here.
        let steps = kept.filter(|kept| matches!(kept, Kept::Steps(_)));
        ahead::measured((ground.room(steps) - place.around).max(&Size::default()));
        let by_itself = if card {
            ground.card()
        } else {
            ground.middle(place.size_for(shape, kept, ground))
        };
        let size = by_itself.size;
        shown.update(cx, |view, _| view.set_across(size.width - place.line().width));
        if let Some(next) = self.preview.read(cx).unseen(cx).cloned() {
            let shape = next.read(cx).shape(window, cx);
            let inside = place.size_for(shape, place.next, ground) - place.line();
            next.update(cx, |view, _| view.set_across(inside.width));
            self.preview.update(cx, |preview, _| preview.size_unseen(inside));
        }
        let mut at = match (kept, place.put.filter(|_| !self.maximized)) {
            (Some(kept), _) => ground.from(kept, size),
            (None, Some(put)) => ground.at(put, size),
            (None, None) => by_itself,
        };
        if card && at != by_itself {
            // Its details open upwards, and the header stays in the window.
            let height = place.inside.get().height + place.line().height;
            at.origin.y += (height - at.bottom()).max(px(0.));
        }
        place.at = at;
        Laid {
            size,
            foot: card.then(|| by_itself.bottom()),
            by: at.origin - by_itself.origin,
        }
    }

    /// Fills `window`, which it has to itself.
    pub(super) fn fill(&mut self, window: &Window, cx: &mut Context<Self>) {
        let whole = window.viewport_size();
        let shown = self.view(cx).clone();
        if let Some(around) = shown.read(cx).shape(window, cx).and_then(|shape| shape.around) {
            self.place.around = around;
        }
        ahead::measured((whole - self.place.around).max(&Size::default()));
        shown.update(cx, |view, _| view.set_across(whole.width));
        if let Some(next) = self.preview.read(cx).unseen(cx).cloned() {
            next.update(cx, |view, _| view.set_across(whole.width));
            self.preview.update(cx, |preview, _| preview.size_unseen(whole));
        }
    }

    /// The pointer was pressed at `at` on what the box is dragged by. A maximized one has nowhere to go, but in a window of
    /// its own, which Windows takes off the edges then.
    pub(super) fn hold(&mut self, at: Point<Pixels>) {
        self.place.held = (!self.maximized || self.is_alone()).then_some(Held {
            at,
            from: self.place.at,
            dragged: false,
        });
    }

    /// The pointer moved: the box goes with it while it is held.
    pub(super) fn drag(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        // The button came up where the window didn't hear it.
        if !event.dragging() {
            return self.let_go(cx);
        }
        let Some(held) = &mut self.place.held else { return };
        held.dragged |= drags(held.at, event.position);
        let dragged = held.dragged;
        if let Home::Own(window) = self.home {
            if dragged {
                // Windows has the pointer from here on, until the button comes up.
                self.place.held = None;
                core_bridge::post_to_ui(move || window.into_iter().for_each(Hwnd::move_with_pointer));
            }
            return;
        }
        if dragged {
            let at = held.from + (event.position - held.at);
            self.place.put_to(at);
            cx.notify();
        }
    }

    /// The button came up: the box stays where it is by then.
    pub(super) fn let_go(&mut self, cx: &mut Context<Self>) {
        if self.place.held.take().is_some_and(|held| held.dragged) {
            self.place.put_to(self.place.at);
            cx.notify();
        }
    }
}
