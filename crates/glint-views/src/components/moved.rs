//! A box over the window that is dragged by its top: Quick Look, and Settings.
//!
//! It goes where the pointer takes it, over the window's edges too, as far as the pointer still gets hold of its top there,
//! and stays where it was put until it closes. Quick Look goes by what is in it besides (`preview/look/place.rs`); a view
//! that has one place alone [`Moves`].

use crate::kit::prelude::*;
use crate::theme;
use gpui_kit::{CursorStyle, DispatchPhase, MouseMoveEvent, MouseUpEvent, Size, canvas};
use std::cell::Cell;
use std::rc::Rc;

/// How far the pointer goes in a press that drags nothing: a hand slips, and a pen more than a mouse.
const SLIP: f64 = 4.;
/// How much of its width stays in the window wherever such a box is dragged to, in rems.
const LEAST_SEEN: f32 = 6.;
/// How much of its height does where its top is the head of a page, in rems.
const HEAD: f32 = 3.;
/// The line that a dialog has around what is in it.
const LINE: Pixels = px(1.);

/// Whether the pointer that was pressed at `from` and is at `to` drags.
pub(crate) fn drags(from: Point<Pixels>, to: Point<Pixels>) -> bool {
    (to - from).magnitude() > SLIP
}

/// Whether `click` is the end of a drag: the button came up somewhere else.
pub(crate) fn ends_a_drag(click: &ClickEvent) -> bool {
    matches!(click, ClickEvent::Mouse(press) if drags(press.down.position, press.up.position))
}

/// The box at `at` in a window that is as large as `room`, or as near to it as the pointer still gets hold of its top,
/// of which `top` stays in the window.
pub(crate) fn within_reach(at: Bounds<Pixels>, room: Size<Pixels>, top: Pixels, rem: Pixels) -> Bounds<Pixels> {
    let seen = rem * LEAST_SEEN;
    let origin = point(
        at.left().min(room.width - seen).max(seen - at.size.width),
        at.top().min(room.height - top).max(px(0.)),
    );
    Bounds::new(origin, at.size)
}

/// Tells the view where the pointer goes in the window (`moved`) and that its button came up (`let_go`), also outside
/// of what was pressed. While it is `held`, it shows as that cursor.
pub(crate) fn following<V: 'static>(
    held: Option<CursorStyle>,
    moved: fn(&mut V, &MouseMoveEvent, &mut Context<V>),
    let_go: fn(&mut V, &mut Context<V>),
    cx: &Context<V>,
) -> impl IntoElement + use<V> {
    let view = cx.weak_entity();
    canvas(
        |_, _, _| {},
        move |_, (), window, _| {
            if let Some(cursor) = held {
                window.set_window_cursor_style(cursor);
            }
            window.on_mouse_event({
                let view = view.clone();
                move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture {
                        view.update(cx, |view, cx| moved(view, event, cx)).ok();
                    }
                }
            });
            window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
                    view.update(cx, let_go).ok();
                }
            });
        },
    )
    .absolute()
    .inset_0()
}

/// The box while the pointer holds it.
#[derive(Clone, Copy, Debug)]
struct Held {
    /// Where the pointer was pressed, in the window.
    at: Point<Pixels>,
    /// Where the box was then.
    from: Point<Pixels>,
    /// It is dragged: the pointer went further than a hand slips.
    dragged: bool,
}

/// Where somebody has put a dialog of one view ([`crate::dialogs::show_moving`]).
#[derive(Default)]
pub(crate) struct Moved {
    /// Where the view was drawn last.
    drawn: Rc<Cell<Bounds<Pixels>>>,
    held: Option<Held>,
    /// Where it was dragged to. None while the dialog is where the dialog layer has it.
    put: Option<Point<Pixels>>,
}

impl Moved {
    /// The pointer was pressed at `at` on what the box is dragged by.
    fn hold(&mut self, at: Point<Pixels>) {
        self.held = Some(Held {
            at,
            from: self.drawn.get().origin,
            dragged: false,
        });
    }

    /// The pointer moved. Whether the box goes with it.
    fn drag(&mut self, event: &MouseMoveEvent) -> bool {
        // Where the button came up the window may not have heard it.
        self.held = self.held.filter(|_| event.dragging());
        let Some(held) = &mut self.held else { return false };
        held.dragged |= drags(held.at, event.position);
        if held.dragged {
            self.put = Some(held.from + (event.position - held.at));
        }
        held.dragged
    }

    /// Whether the pointer drags it.
    fn is_dragged(&self) -> bool {
        self.held.is_some_and(|held| held.dragged)
    }

    /// How far the dialog is from where the dialog layer has it: in the middle of the window, a tenth of its height from the
    /// top. None while it is there.
    pub(crate) fn by(&self, window: &Window, cx: &App) -> Option<Point<Pixels>> {
        let (room, rem) = (window.viewport_size(), theme::rem_size(cx));
        let size = self.drawn.get().size;
        let at = within_reach(Bounds::new(self.put?, size), room, rem * HEAD, rem).origin;
        let by_itself = point((room.width - size.width) / 2., room.height / 10. + LINE);
        Some(at - by_itself)
    }
}

/// A view whose dialog is dragged by its top ([`crate::dialogs::show_moving`]).
pub(crate) trait Moves: Render {
    fn moved(&mut self) -> &mut Moved;
}

/// `top`, the element `id`, as what the dialog of its view is dragged by. A double click on it puts the dialog back.
pub(crate) fn drags_by<V: Moves>(top: Div, id: &'static str, cx: &Context<V>) -> impl IntoElement + use<V> {
    top.id(id)
        .test_support()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|view, event: &MouseDownEvent, window, _| {
                // A press in a box for text, or on a button, is theirs.
                if !window.default_prevented() {
                    view.moved().hold(event.position);
                }
            }),
        )
        .on_click(cx.listener(move |view, event: &ClickEvent, window, cx| {
            if window.clicks_on(id, event.click_count()) == 2 && view.moved().put.take().is_some() {
                cx.notify();
            }
        }))
}

/// What a view that is dragged draws over all of itself: it hears where the view is, and where the pointer goes.
pub(crate) fn moving<V: Moves>(view: &mut V, cx: &Context<V>) -> impl IntoElement + use<V> {
    let (drawn, dragged) = (view.moved().drawn.clone(), view.moved().is_dragged());
    let measured = canvas(move |at, _, _| drawn.set(at), |_, (), _, _| {});
    div()
        .absolute()
        .inset_0()
        .child(measured.absolute().inset_0())
        .child(following(
            dragged.then_some(CursorStyle::Arrow),
            |view: &mut V, event, cx| {
                if view.moved().drag(event) {
                    cx.notify();
                }
            },
            |view, cx| {
                if view.moved().held.take().is_some_and(|held| held.dragged) {
                    cx.notify();
                }
            },
            cx,
        ))
}
