//! A mosaic of panes: several folders tiled in one view, each pane where [`glint_model::mosaic`] lays it.
//!
//! [`mosaic`] draws the panes it is given, each in its place, with the seams between them, which a drag moves. A pane
//! is carried to another place by its grip ([`MosaicHand::grip`]). While it is, the others have its room, as in a
//! tiling window manager, and the place it would land in is lit. Whoever draws the mosaic keeps its [`MosaicHand`],
//! which holds what goes on between frames, and hears what a person did ([`MosaicEvent`]): the mosaic is theirs to
//! change.
//!
//! **How it moves.** A change glides: each pane goes from where it is drawn to where it is laid out, on the spring the
//! window's depth moves by. The panes are laid out where they are drawn in every frame, as when a seam is dragged, so
//! two panes never lie over each other and nothing is stretched. A pane that comes in opens from the line between the
//! panes it comes between ([`Mosaic::opens_from`]): it is drawn at its full size from the first frame, and uncovered
//! as they make room. When a pane is closed the others have its room at once: how it goes is its own to draw (the
//! kit's `leaves`). What a person moves by hand, a seam or the window's edge, doesn't glide: it is under the pointer.

use crate::kit::prelude::*;
use crate::{i18n, t, theme};
use glint_model::mosaic::{Axis, Carry, Mosaic, Rect, Room, Seam, SeamAt};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Instant;

#[cfg(test)]
mod tests;

/// The line between two panes, in pixels.
const GAP: f32 = 1.;
/// How far to each side of that line a press takes hold of it, in pixels.
const HOLD: f32 = 4.;
/// How narrow and how low a seam can make a pane, in rem.
const LEAST: f32 = 12.;
/// The pill in the middle of a seam that is under the pointer: how thick and how long it is, in pixels.
const PILL: (f32, f32) = (3., 28.);
/// How far inside the place a carried pane would land in its light is, in pixels.
const LIGHT_INSET: f32 = 8.;
/// How near where it belongs an edge is there, in pixels.
const THERE: f32 = 0.5;
/// The spring the panes move on: the one the window's depth moves by.
const SPRING: SpringConfig = theme::motion::DEPTH_SPRING;

/// What a person did to a mosaic, for whoever draws it to act on.
#[derive(Debug, Clone, PartialEq)]
pub enum MosaicEvent {
    /// A seam is dragged: the middle of its line is wanted at `to` along its split, in `room`
    /// ([`Mosaic::drag_seam`]).
    SeamDragged {
        /// The seam.
        seam: Seam,
        /// Where along the seam's axis the pointer is.
        to: f32,
        /// The room the mosaic is laid out in.
        room: Room,
    },
    /// The seam that was dragged was let go of.
    SeamReleased,
    /// A seam was pressed twice: the parts of its split are to have as much room as each other.
    SeamEvened(Seam),
    /// A pane was carried to another place: the mosaic as it is to be now.
    Rearranged(Mosaic<usize>),
}

/// A rectangle on its way to where it belongs: a spring each for its left, its top, its width and its height.
#[derive(Clone, Copy)]
struct Glide {
    at: [SpringState; 4],
    /// For a pane that is coming in, until it is there: the line it opens from.
    opens_from: Option<Rect>,
}

impl Glide {
    /// At `to`, or opening toward it from `line`.
    fn new(line: Option<Rect>, to: Rect) -> Self {
        let from = line.unwrap_or(to);
        let still = |position| SpringState { position, velocity: 0. };
        Self {
            at: [still(from.x), still(from.y), still(from.w), still(from.h)],
            opens_from: line,
        }
    }

    /// Goes on toward `to` for `seconds`, or is `there` at once. True while it is on its way.
    fn step(&mut self, to: Rect, seconds: f32, there: bool) -> bool {
        let mut moving = false;
        for (state, target) in self.at.iter_mut().zip([to.x, to.y, to.w, to.h]) {
            let next = SPRING.step(*state, target, seconds);
            if there || SPRING.is_settled(next, target, THERE) {
                *state = SpringState {
                    position: target,
                    velocity: 0.,
                };
            } else {
                *state = next;
                moving = true;
            }
        }
        if !moving {
            self.opens_from = None;
        }
        moving
    }

    /// Where it is now, to the pixel. Its far edges are rounded as edges, so two panes side by side on their way keep
    /// the line between them.
    fn rect(&self) -> Rect {
        let [x, y, w, h] = self.at.map(|state| state.position);
        let (left, top) = (x.round(), y.round());
        Rect::new(
            left,
            top,
            ((x + w).round() - left).max(0.),
            ((y + h).round() - top).max(0.),
        )
    }

    /// The box a pane's content is laid out in while the pane is drawn in `cut` on its way to `to`. That is `cut`, but
    /// for a pane that is opening: it has its full size, and comes with the edge that moves.
    fn laid(&self, cut: Rect, to: Rect) -> Rect {
        let Some(line) = self.opens_from else {
            return cut;
        };
        // Where along the pane the line is: 0 at its start, 1 at its end.
        let along = |from: f32, extent: f32, at: f32| {
            if extent > 0. {
                ((at - from) / extent).clamp(0., 1.)
            } else {
                0.
            }
        };
        let across = along(to.x, to.w, line.x + line.w / 2.);
        let down = along(to.y, to.h, line.y + line.h / 2.);
        Rect::new(
            (cut.x + (cut.w - to.w) * (1. - across)).round(),
            (cut.y + (cut.h - to.h) * (1. - down)).round(),
            to.w,
            to.h,
        )
    }
}

/// What goes on in a mosaic between frames.
#[derive(Default)]
struct Held {
    /// The mosaic as it was last drawn, and the room it was laid out in.
    last: Option<(Mosaic<usize>, Room)>,
    /// Where each pane is drawn.
    drawn: HashMap<usize, Glide>,
    /// When they last went on their way.
    stepped: Option<Instant>,
    /// The pane that is carried over the others.
    carry: Option<Carry<usize>>,
    /// The light of the place it would land in.
    light: Option<Glide>,
    /// The seam that is held.
    seam: Option<Seam>,
    /// The pane that had the whole room last, until it is back in its place: the others clear as it comes and goes.
    over: Option<usize>,
}

/// One pane in a frame.
struct Place {
    pane: usize,
    /// The box its content is laid out in.
    laid: Rect,
    /// What is seen of it.
    cut: Rect,
    /// How clear it is: 1 for wholly there.
    clear: f32,
}

/// Where everything of a mosaic is in a frame.
struct Plan {
    /// The panes that are drawn, in the order they are painted.
    panes: Vec<Place>,
    /// The seams that can be taken hold of.
    seams: Vec<SeamAt>,
    /// The seam that is held.
    held: Option<Seam>,
    /// The light of the place a carried pane would land in.
    light: Option<Rect>,
    /// Something is still on its way.
    moving: bool,
}

/// A mosaic's state between frames, kept by whoever draws it.
#[derive(Clone, Default)]
pub struct MosaicHand(Rc<RefCell<Held>>);

/// A pane that is carried, as GPUI's drag has it.
struct Carried {
    pane: usize,
    name: SharedString,
}

/// What follows the pointer while a pane is carried: its name on a chip.
struct CarriedChip {
    name: SharedString,
}

impl Render for CarriedChip {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        row_start()
            .gap(space(1.5))
            .h(space(8.))
            .px(space(2.5))
            .max_w(space(52.))
            .rounded(theme::size::RADIUS_LG)
            .border_1()
            .border_color(t.stroke)
            .bg(t.popover)
            .text_color(t.foreground)
            .text_size(theme::size::SM)
            .shadow(theme::elevation::floating(cx))
            .child(icon(IconName::Columns2).size_4().text_color(t.muted_foreground))
            .child(div().min_w_0().truncate().child(isolate(self.name.clone())))
    }
}

impl MosaicHand {
    /// The pane that is carried now.
    #[must_use]
    pub fn carried(&self) -> Option<usize> {
        self.0.borrow().carry.as_ref().map(Carry::pane)
    }

    /// Makes `grip` what pane `pane` is carried by: a drag that begins on it takes the pane along, with `name` on the
    /// chip under the pointer.
    #[must_use]
    pub fn grip(&self, pane: usize, name: impl Into<SharedString>, grip: Stateful<Div>) -> Stateful<Div> {
        let hand = self.clone();
        let carried = Carried {
            pane,
            name: name.into(),
        };
        grip.on_drag(carried, move |carried, _, window, cx| {
            hand.take_hold(carried.pane);
            window.refresh();
            let name = carried.name.clone();
            cx.new(|_| CarriedChip { name })
        })
    }

    /// Takes hold of `pane` of the mosaic that was drawn last.
    fn take_hold(&self, pane: usize) {
        let mut held = self.0.borrow_mut();
        held.carry = held.last.as_ref().and_then(|(mosaic, _)| Carry::of(mosaic, pane));
        held.light = None;
    }

    /// The carried pane is held here. True when that changes where it would land.
    fn carried_to(&self, at: Point<Pixels>) -> bool {
        let mut held = self.0.borrow_mut();
        let Held {
            carry: Some(carry),
            last: Some((_, room)),
            ..
        } = &mut *held
        else {
            return false;
        };
        carry.over(f32::from(at.x), f32::from(at.y), room)
    }

    /// Lets go of the carried pane: the mosaic with it where it landed, if that is another place.
    fn let_go(&self) -> Option<Mosaic<usize>> {
        let mut held = self.0.borrow_mut();
        held.light = None;
        let carry = held.carry.take()?;
        carry.spot().is_some().then(|| carry.would().clone())
    }

    /// Where everything of `mosaic` is in `room` at `now`. `still` is for no motion at all, and `dragging` says that
    /// GPUI has something dragged: a pane is carried only as long as that.
    fn plan(&self, mosaic: &Mosaic<usize>, room: Room, now: Instant, still: bool, dragging: bool) -> Plan {
        let mut held = self.0.borrow_mut();
        let held = &mut *held;
        if !dragging {
            held.carry = None;
        }
        let shown = held.carry.as_ref().map_or(mosaic, Carry::rest).clone();
        let laid = shown.laid(&room);
        // Nothing glides in the first frame, nor while the room itself changes or a seam is under the pointer. Nor when
        // a pane is closed: the others have its room at once, and what is left of it slides out under its edge, which
        // is its own to do (the kit's `leaves`).
        let resized = held.last.as_ref().is_none_or(|(_, before)| *before != room);
        let closed = held
            .last
            .as_ref()
            .is_some_and(|(before, _)| before.panes().into_iter().any(|pane| !mosaic.has(pane)));
        let there = still || resized || closed || held.seam.is_some();
        let seconds = held
            .stepped
            .map_or(0., |at| now.saturating_duration_since(at).as_secs_f32())
            / theme::motion::slowed().max(0.001);
        let zoomed = shown.zoomed();
        held.over = zoomed.or(held.over);

        let mut moving = false;
        let mut panes = Vec::with_capacity(laid.panes.len());
        for &(pane, tile) in &laid.panes {
            let to = if zoomed == Some(pane) { room.rect } else { tile };
            let glide = held.drawn.entry(pane).or_insert_with(|| {
                let line = if there { None } else { shown.opens_from(pane, &room) };
                Glide::new(line, to)
            });
            moving |= glide.step(to, seconds, there);
            let cut = glide.rect();
            let laid = glide.laid(cut, to);
            panes.push(Place {
                pane,
                laid,
                cut,
                clear: 1.,
            });
        }
        held.drawn.retain(|pane, _| laid.rect_of(*pane).is_some());

        // The others clear as one pane takes the whole room, and come back as it gives it up.
        if let Some(over) = held.over {
            let grown = panes
                .iter()
                .find(|place| place.pane == over)
                .zip(laid.rect_of(over))
                .map_or(0., |(place, tile)| grown(tile, place.cut, room.rect));
            if zoomed.is_none() && grown <= 0. {
                held.over = None;
            }
            for place in &mut panes {
                if place.pane != over {
                    place.clear = 1. - grown;
                }
            }
            panes.sort_by_key(|place| place.pane == over);
        }

        let landing = held.carry.as_ref().and_then(|carry| carry.landing(&room));
        let light = landing.map(|to| {
            let glide = held.light.get_or_insert_with(|| Glide::new(None, to));
            moving |= glide.step(to, seconds, there);
            glide.rect()
        });
        if light.is_none() {
            held.light = None;
        }

        held.stepped = Some(now);
        held.last = Some((mosaic.clone(), room));
        // A seam is where two panes meet once they are there: on their way, the line would stand in one of them.
        let at_rest = held.carry.is_none() && zoomed.is_none() && !moving;
        Plan {
            panes,
            seams: if at_rest { laid.seams } else { Vec::new() },
            held: held.seam.clone(),
            light,
            moving,
        }
    }
}

/// How far a pane drawn in `cut` is on its way from its `tile` to the whole `room`: 0 in its tile, 1 with the room.
fn grown(tile: Rect, cut: Rect, room: Rect) -> f32 {
    let area = |rect: Rect| rect.w * rect.h;
    let all = area(room) - area(tile);
    if all > 0. {
        ((area(cut) - area(tile)) / all).clamp(0., 1.)
    } else {
        0.
    }
}

fn rect_of(bounds: Bounds<Pixels>) -> Rect {
    Rect::new(
        f32::from(bounds.origin.x),
        f32::from(bounds.origin.y),
        f32::from(bounds.size.width),
        f32::from(bounds.size.height),
    )
}

fn bounds_of(rect: Rect) -> Bounds<Pixels> {
    Bounds {
        origin: point(px(rect.x), px(rect.y)),
        size: size(px(rect.w), px(rect.h)),
    }
}

/// What a mosaic tells whoever draws it.
type Tell = Rc<dyn Fn(MosaicEvent, &mut Window, &mut App)>;

/// A mosaic of panes. See the module.
pub struct MosaicEl {
    hand: MosaicHand,
    mosaic: Mosaic<usize>,
    tell: Tell,
    /// The panes it was given, by their numbers in the mosaic.
    panes: Vec<(usize, AnyElement)>,
    /// The panes that are drawn in this frame, in the order they are painted, with what is seen of each and how clear
    /// it is.
    placed: Vec<(AnyElement, Bounds<Pixels>, f32)>,
    /// Over them: the seams, the light of a landing place, and what keeps the pointer while a seam is held.
    over: Vec<AnyElement>,
    /// The room and the seam that is held, for what the pointer does.
    room: Option<(Room, Option<SeamAt>)>,
}

/// `laid_out` drawn in the room this element gets, which it fills. `hand` is the mosaic's own, kept by whoever draws
/// it, and `tell` hears what a person did. Give it each pane of the mosaic with [`MosaicEl::pane`].
pub fn mosaic(
    hand: &MosaicHand,
    laid_out: &Mosaic<usize>,
    tell: impl Fn(MosaicEvent, &mut Window, &mut App) + 'static,
) -> MosaicEl {
    MosaicEl {
        hand: hand.clone(),
        mosaic: laid_out.clone(),
        tell: Rc::new(tell),
        panes: Vec::new(),
        placed: Vec::new(),
        over: Vec::new(),
        room: None,
    }
}

impl MosaicEl {
    /// What pane `pane` of the mosaic shows: it fills the pane's place.
    #[must_use]
    pub fn pane(mut self, pane: usize, shows: impl IntoElement) -> Self {
        self.panes.push((pane, shows.into_any_element()));
        self
    }

    /// The handle of a seam: the hairline between two panes, with a pill in its middle while the pointer is on it.
    fn seam(&self, index: usize, at: &SeamAt, held: bool, cx: &App) -> AnyElement {
        let t = theme::tokens(cx).clone();
        let upright = at.axis == Axis::Row;
        let (hand, tell, seam) = (self.hand.clone(), self.tell.clone(), at.seam.clone());
        let group = SharedString::from(format!("mosaic-seam-{index}"));
        let line = div().flex_none().bg(t.stroke);
        let pill = div()
            .absolute()
            .rounded_full()
            .when(held, |pill| pill.bg(t.primary))
            .when(!held, |pill| {
                pill.bg(t.muted_foreground.opacity(0.))
                    .group_hover(group.clone(), |pill| pill.bg(t.muted_foreground.opacity(0.35)))
            });
        div()
            .id(("mosaic-seam", index))
            .group(group)
            .role(Role::Splitter)
            .aria_label(t!("Resize the panes"))
            .test_support()
            .relative()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .map(|handle| {
                if upright {
                    handle
                        .cursor_col_resize()
                        .child(line.w(px(GAP)).h_full())
                        .child(pill.w(px(PILL.0)).h(px(PILL.1)))
                } else {
                    handle
                        .cursor_row_resize()
                        .child(line.h(px(GAP)).w_full())
                        .child(pill.h(px(PILL.0)).w(px(PILL.1)))
                }
            })
            .on_mouse_down(MouseButton::Left, move |event: &MouseDownEvent, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
                if event.click_count >= 2 {
                    hand.0.borrow_mut().seam = None;
                    tell(MosaicEvent::SeamEvened(seam.clone()), window, cx);
                } else {
                    hand.0.borrow_mut().seam = Some(seam.clone());
                }
                window.refresh();
            })
            .into_any_element()
    }

    /// The light of the place a carried pane would land in.
    fn light(cx: &App) -> AnyElement {
        let t = theme::tokens(cx);
        div()
            .id("mosaic-landing")
            .test_support()
            .size_full()
            .rounded(theme::size::RADIUS_SHEET)
            .border_1()
            .border_color(t.stroke)
            .bg(t.primary.opacity(0.08))
            .into_any_element()
    }
}

impl IntoElement for MosaicEl {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for MosaicEl {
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
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        (): &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let room = Room {
            rect: rect_of(bounds),
            gap: GAP,
            least: LEAST * f32::from(window.rem_size()),
            rtl: i18n::is_rtl(),
        };
        let now = cx.background_executor().now();
        let plan = self
            .hand
            .plan(&self.mosaic, room, now, cx.reduce_motion(), cx.has_active_drag());
        if plan.moving {
            window.request_animation_frame();
        }

        let mut panes: HashMap<usize, AnyElement> = self.panes.drain(..).collect();
        for place in &plan.panes {
            // A pane wholly cleared is not there to be pressed either.
            let Some(mut pane) = panes.remove(&place.pane).filter(|_| place.clear > 0.01) else {
                continue;
            };
            let (cut, laid) = (bounds_of(place.cut), bounds_of(place.laid));
            window.with_content_mask(Some(ContentMask { bounds: cut }), |window| {
                pane.prepaint_as_root(laid.origin, laid.size.map(AvailableSpace::Definite), window, cx);
            });
            self.placed.push((pane, cut, place.clear));
        }

        let mut over = Vec::new();
        let mut held = None;
        for (index, at) in plan.seams.iter().enumerate() {
            let is_held = plan.held.as_ref() == Some(&at.seam);
            if is_held {
                held = Some(at.clone());
            }
            // A little more than the line itself takes a press.
            let pressed = match at.axis {
                Axis::Row => Rect::new(at.rect.x - HOLD, at.rect.y, at.rect.w + HOLD * 2., at.rect.h),
                Axis::Column => Rect::new(at.rect.x, at.rect.y - HOLD, at.rect.w, at.rect.h + HOLD * 2.),
            };
            over.push((self.seam(index, at, is_held, cx), pressed));
        }
        if let Some(light) = plan.light {
            let inset = LIGHT_INSET.min(light.w / 2.).min(light.h / 2.);
            let lit = Rect::new(
                light.x + inset,
                light.y + inset,
                light.w - inset * 2.,
                light.h - inset * 2.,
            );
            over.push((Self::light(cx), lit));
        }
        if let Some(at) = &held {
            // While a seam is held, the pointer is the seam's wherever it is over the mosaic.
            let keeps = div().id("mosaic-resizing").size_full().occlude();
            let keeps = match at.axis {
                Axis::Row => keeps.cursor_col_resize(),
                Axis::Column => keeps.cursor_row_resize(),
            };
            over.push((keeps.into_any_element(), room.rect));
        }
        for (mut element, rect) in over {
            let bounds = bounds_of(rect);
            element.prepaint_as_root(bounds.origin, bounds.size.map(AvailableSpace::Definite), window, cx);
            self.over.push(element);
        }
        self.room = Some((room, held));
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
        for (pane, cut, clear) in &mut self.placed {
            window.with_content_mask(Some(ContentMask { bounds: *cut }), |window| {
                if *clear < 1. {
                    window.with_element_opacity(Some(*clear), |window| pane.paint(window, cx));
                } else {
                    pane.paint(window, cx);
                }
            });
        }
        for element in &mut self.over {
            element.paint(window, cx);
        }

        let Some((room, held)) = self.room.take() else {
            return;
        };
        // A seam that is held follows the pointer wherever it goes, until the button is let go of.
        if let Some(at) = held {
            let (tell, seam, axis) = (self.tell.clone(), at.seam, at.axis);
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                if phase == DispatchPhase::Capture {
                    let to = match axis {
                        Axis::Row => event.position.x,
                        Axis::Column => event.position.y,
                    };
                    let (seam, to) = (seam.clone(), f32::from(to));
                    tell(MosaicEvent::SeamDragged { seam, to, room }, window, cx);
                }
            });
            let (hand, tell) = (self.hand.clone(), self.tell.clone());
            window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
                    hand.0.borrow_mut().seam = None;
                    tell(MosaicEvent::SeamReleased, window, cx);
                    window.refresh();
                }
            });
        }
        // So does a pane that is carried, which lands where the button is let go of.
        if self.hand.carried().is_some() {
            let hand = self.hand.clone();
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, _| {
                if phase == DispatchPhase::Capture && hand.carried_to(event.position) {
                    window.refresh();
                }
            });
            let (hand, tell) = (self.hand.clone(), self.tell.clone());
            window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
                    hand.carried_to(event.position);
                    if let Some(landed) = hand.let_go() {
                        tell(MosaicEvent::Rearranged(landed), window, cx);
                    }
                    window.refresh();
                }
            });
        }
    }
}
