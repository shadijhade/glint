//! A box over the window that is dragged by its top: Quick Look, and Settings.
//!
//! It goes where the pointer takes it, over the window's edges too, as far as the pointer still gets hold of its top there,
//! and stays where it was put until it closes. Quick Look goes by what is in it besides (`preview/look/place.rs`); a view
//! that has one place alone [`Moves`], and is pulled larger and smaller by its edges and corners too.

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
pub(crate) const LINE: Pixels = px(1.);
/// What the dialog layer keeps free beside a dialog, and over and under it, with the dialog's line.
const AIR: Pixels = px(17.);
/// How small a dialog can be pulled, in rems: as small as Settings are in the smallest window.
const LEAST: Size<f32> = size(30., 20.);
/// How far outside of a dialog's line its edges are taken hold of, where a press closes the dialog else, and how far inside
/// of it: the scroll bar is there. At a corner it is further inside.
const OUTSIDE: Pixels = px(6.);
const INSIDE: Pixels = px(3.);
const CORNER: Pixels = px(8.);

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

/// Which of two edges that face each other is pulled: the left or the upper one, the right or the lower one, or neither.
#[derive(Clone, Copy, Debug)]
enum Side {
    First,
    Last,
    Neither,
}

impl Side {
    /// Where a box begins that began at `start` and was so `long`, and how long it is, now that this side of it is `by`
    /// further on: not shorter than `least`, nor longer than a window of the length `room` has place for. The side that
    /// faces it stays where it is.
    fn pulled(self, (start, long): (Pixels, Pixels), by: Pixels, least: Pixels, room: Pixels) -> (Pixels, Pixels) {
        let fits = |long: Pixels, there: Pixels| long.max(least).min(there.min(room - AIR * 2.));
        match self {
            Self::First => {
                let end = start + long;
                let long = fits(long - by, end);
                (end - long, long)
            }
            Self::Last => (start, fits(long + by, room - start)),
            Self::Neither => (start, long),
        }
    }
}

/// An edge or a corner that a dialog is pulled by.
#[derive(Clone, Copy, Debug)]
struct Edge {
    id: &'static str,
    across: Side,
    down: Side,
    cursor: CursorStyle,
}

/// All of them. The corners lie over the edges.
const EDGES: [Edge; 8] = {
    use CursorStyle::{ResizeLeftRight, ResizeUpDown, ResizeUpLeftDownRight, ResizeUpRightDownLeft};
    use Side::{First, Last, Neither};
    const fn edge(id: &'static str, across: Side, down: Side, cursor: CursorStyle) -> Edge {
        Edge {
            id,
            across,
            down,
            cursor,
        }
    }
    [
        edge("dialog-left", First, Neither, ResizeLeftRight),
        edge("dialog-right", Last, Neither, ResizeLeftRight),
        edge("dialog-top", Neither, First, ResizeUpDown),
        edge("dialog-bottom", Neither, Last, ResizeUpDown),
        edge("dialog-top-left", First, First, ResizeUpLeftDownRight),
        edge("dialog-top-right", Last, First, ResizeUpRightDownLeft),
        edge("dialog-bottom-left", First, Last, ResizeUpRightDownLeft),
        edge("dialog-bottom-right", Last, Last, ResizeUpLeftDownRight),
    ]
};

/// What the pointer holds of a dialog.
#[derive(Clone, Copy, Debug)]
enum Grip {
    /// Its top: all of it goes along.
    Top,
    /// An edge, in a window that is as large as `room` and has such a `rem`.
    Edge {
        edge: Edge,
        room: Size<Pixels>,
        rem: Pixels,
    },
}

/// The box while the pointer holds it.
#[derive(Clone, Copy, Debug)]
struct Held {
    /// Where the pointer was pressed, in the window.
    at: Point<Pixels>,
    /// Where the box was then.
    from: Bounds<Pixels>,
    grip: Grip,
    /// It is dragged: the pointer went further than a hand slips.
    dragged: bool,
}

/// Where somebody has put a dialog of one view, and how large they pulled it ([`crate::dialogs::show_moving`]).
#[derive(Default)]
pub(crate) struct Moved {
    /// Where the view was drawn last.
    drawn: Rc<Cell<Bounds<Pixels>>>,
    held: Option<Held>,
    /// Where it was dragged to, or its edges were pulled to. None while the dialog is where the dialog layer has it.
    put: Option<Point<Pixels>>,
    /// How large it was pulled. None while it is as large as the view has it.
    size: Option<Size<Pixels>>,
}

impl Moved {
    /// The pointer was pressed at `at` on the `grip`.
    fn hold(&mut self, at: Point<Pixels>, grip: Grip) {
        self.held = Some(Held {
            at,
            from: self.drawn.get(),
            grip,
            dragged: false,
        });
    }

    /// The pointer moved. Whether the box goes with it.
    fn drag(&mut self, event: &MouseMoveEvent) -> bool {
        // Where the button came up the window may not have heard it.
        self.held = self.held.filter(|_| event.dragging());
        let Some(held) = &mut self.held else { return false };
        held.dragged |= drags(held.at, event.position);
        if !held.dragged {
            return false;
        }
        let (from, by) = (held.from, event.position - held.at);
        match held.grip {
            Grip::Top => self.put = Some(from.origin + by),
            Grip::Edge { edge, room, rem } => {
                let least = LEAST.map(|rems| rem * rems);
                let across = (from.left(), from.size.width);
                let down = (from.top(), from.size.height);
                let (left, wide) = edge.across.pulled(across, by.x, least.width, room.width);
                let (top, high) = edge.down.pulled(down, by.y, least.height, room.height);
                self.put = Some(point(left, top));
                self.size = Some(size(wide, high));
            }
        }
        true
    }

    /// How the pointer looks while it drags or pulls the box.
    fn cursor(&self) -> Option<CursorStyle> {
        self.held.filter(|held| held.dragged).map(|held| match held.grip {
            Grip::Top => CursorStyle::Arrow,
            Grip::Edge { edge, .. } => edge.cursor,
        })
    }

    /// Has it where it is by itself, and as large. Whether it wasn't.
    fn put_back(&mut self) -> bool {
        self.size = None;
        self.put.take().is_some()
    }
}

/// A view whose dialog is dragged by its top and pulled by its edges ([`crate::dialogs::show_moving`]).
pub(crate) trait Moves: Render {
    fn moved(&self) -> &Moved;
    fn moved_mut(&mut self) -> &mut Moved;

    /// How large it is by itself, in the window as it is now.
    fn usual_size(window: &Window, cx: &App) -> Size<Pixels>;

    /// How large it is now.
    fn size(&self, window: &Window, cx: &App) -> Size<Pixels> {
        let Some(pulled) = self.moved().size else {
            return Self::usual_size(window, cx);
        };
        // The window can have become smaller since.
        pulled.min(&window.viewport_size().map(|room| room - AIR * 2.))
    }

    /// How far the dialog is from where the dialog layer has it: in the middle of the window, a tenth of its height from the
    /// top. None while it is there.
    fn moved_by(&self, window: &Window, cx: &App) -> Option<Point<Pixels>> {
        let put = self.moved().put?;
        let (room, rem) = (window.viewport_size(), theme::rem_size(cx));
        let size = self.size(window, cx);
        let at = within_reach(Bounds::new(put, size), room, rem * HEAD, rem).origin;
        let by_itself = point((room.width - size.width) / 2., room.height / 10. + LINE);
        Some(at - by_itself)
    }
}

/// The edges and corners that the dialog of a view is pulled by, over all of the dialog and a little past its line.
pub(crate) fn edges<V: Moves>(cx: &Context<V>) -> Vec<AnyElement> {
    let drawn = EDGES.into_iter().map(|edge| {
        let is_corner = !matches!((edge.across, edge.down), (Side::Neither, _) | (_, Side::Neither));
        let thick = OUTSIDE + LINE + if is_corner { CORNER } else { INSIDE };
        let past = -(OUTSIDE + LINE);
        let strip = div()
            .id(edge.id)
            .test_support()
            .absolute()
            // What is under it isn't pressed: the page, and what closes the dialog outside of it. The page still scrolls.
            .block_mouse_except_scroll()
            .cursor(edge.cursor)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |view, event: &MouseDownEvent, window, cx| {
                    // The keyboard stays where it is.
                    window.prevent_default();
                    cx.stop_propagation();
                    let (room, rem) = (window.viewport_size(), theme::rem_size(cx));
                    view.moved_mut().hold(event.position, Grip::Edge { edge, room, rem });
                }),
            );
        let strip = match edge.across {
            Side::First => strip.left(past).w(thick),
            Side::Last => strip.right(past).w(thick),
            Side::Neither => strip.left_0().right_0(),
        };
        let strip = match edge.down {
            Side::First => strip.top(past).h(thick),
            Side::Last => strip.bottom(past).h(thick),
            Side::Neither => strip.top_0().bottom_0(),
        };
        strip.into_any_element()
    });
    drawn.collect()
}

/// `top`, the element `id`, as what the dialog of its view is dragged by. A double click on it puts the dialog back, as
/// large as it is by itself.
pub(crate) fn drags_by<V: Moves>(top: Div, id: &'static str, cx: &Context<V>) -> impl IntoElement + use<V> {
    top.id(id)
        .test_support()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|view, event: &MouseDownEvent, window, _| {
                // A press in a box for text, or on a button, is theirs.
                if !window.default_prevented() {
                    view.moved_mut().hold(event.position, Grip::Top);
                }
            }),
        )
        .on_click(cx.listener(move |view, event: &ClickEvent, window, cx| {
            if window.clicks_on(id, event.click_count()) == 2 && view.moved_mut().put_back() {
                cx.notify();
            }
        }))
}

/// What a view that is dragged draws over all of itself: it hears where the view is, and where the pointer goes.
pub(crate) fn moving<V: Moves>(view: &V, cx: &Context<V>) -> impl IntoElement + use<V> {
    let (drawn, cursor) = (view.moved().drawn.clone(), view.moved().cursor());
    let measured = canvas(move |at, _, _| drawn.set(at), |_, (), _, _| {});
    div()
        .absolute()
        .inset_0()
        .child(measured.absolute().inset_0())
        .child(following(
            cursor,
            |view: &mut V, event, cx| {
                if view.moved_mut().drag(event) {
                    cx.notify();
                }
            },
            |view, cx| {
                if view.moved_mut().held.take().is_some_and(|held| held.dragged) {
                    cx.notify();
                }
            },
            cx,
        ))
}
