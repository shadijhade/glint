//! How things come and go: an arrival that plays once ([`arrives`]), a leaving that nobody has to keep
//! anything for ([`leaves`]), and the step to the next place in a row ([`settling`]).
//!
//! Something that closes is gone from its view at once: the view draws what is true now, and no view keeps a
//! menu alive to watch it go. What closed is instead what the last frame painted of it, kept and painted again
//! as it fades ([`Window::snapshot_painted`], as the stage keeps a pane's view that leaves). The window's root
//! holds the one layer that paints these ([`afterimages`]).

use super::{IconName, icon};
use crate::theme::motion;
use glint_model::num::nearest_f32;
use gpui_kit::base::{Transition, TransitionId, transition};
use gpui_kit::{
    Animation, AnimationExt as _, AnyElement, App, Bounds, ContentMask, Element, ElementId, Global, GlobalElementId,
    InspectorElementId, IntoElement, LayoutId, PaintPosition, PaintSnapshot, PaintTransform, Pixels, Point, Rems,
    RenderOnce, Styled, Window, WindowId, canvas, deferred, px, radians,
};
use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;
use std::time::{Duration, Instant};

/// How something arrives: see [`arrives`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Arrival {
    over: Duration,
    /// How much of it is there in the first frame.
    dim: f32,
    /// The point of its box (in units of the box) it grows about, when it grows.
    pop: Option<(f32, f32)>,
    /// Where it comes from, in pixels from its place.
    from: (f32, f32),
}

impl Arrival {
    /// It clears where it is: a button that comes into a bar, a line of facts under a name.
    #[must_use]
    pub const fn fade() -> Self {
        Self {
            over: motion::FAST,
            dim: motion::DIM,
            pop: None,
            from: (0., 0.),
        }
    }

    /// It clears and grows its last few percent about its middle: a menu, a panel, a card.
    #[must_use]
    pub const fn pop() -> Self {
        Self {
            pop: Some((0.5, 0.5)),
            ..Self::fade()
        }
    }

    /// It clears as it comes the last pixels to its place, from this far off (ten pixels at most reads as
    /// arriving; more reads as travelling).
    #[must_use]
    pub const fn from(x: f32, y: f32) -> Self {
        Self {
            from: (x, y),
            ..Self::fade()
        }
    }

    /// Growing about this point of its box: (0, 0) is its top left corner, (0.5, 0.5) its middle.
    #[must_use]
    pub const fn about(mut self, x: f32, y: f32) -> Self {
        self.pop = Some((x, y));
        self
    }

    /// Taking this long instead of [`motion::FAST`].
    #[must_use]
    pub const fn over(mut self, over: Duration) -> Self {
        self.over = over;
        self
    }

    /// Wholly there throughout: it only moves or grows. For what has an opacity of its own to keep.
    #[must_use]
    pub const fn solid(mut self) -> Self {
        self.dim = 1.;
        self
    }

    /// The point of its box it grows about: its middle, unless told otherwise.
    #[must_use]
    pub const fn origin(self) -> (f32, f32) {
        match self.pop {
            Some(about) => about,
            None => (0.5, 0.5),
        }
    }

    /// How it is drawn at `delta` (0 to 1, eased) of its way: its opacity, its scale and how far off it is.
    fn at(self, delta: f32) -> (f32, f32, (f32, f32)) {
        let left = 1. - delta;
        (
            self.dim + (1. - self.dim) * delta,
            motion::POP + (1. - motion::POP) * delta,
            (self.from.0 * left, self.from.1 * left),
        )
    }
}

/// `element` arriving as `how` says, once for each `id`: key it by what arrived, and it plays for that and not
/// again on a redraw. It is laid out, and takes the pointer, where it rests from its first frame, and with
/// motion reduced it is simply there.
#[must_use]
pub fn arrives<E>(id: impl Into<ElementId>, element: E, how: Arrival) -> AnyElement
where
    E: IntoElement + Styled + 'static,
{
    element
        .with_animation(
            id,
            Animation::new(how.over.mul_f32(motion::slowed())).with_easing(motion::enter),
            move |element, delta| {
                if delta >= 1. {
                    return element;
                }
                let (opacity, scale, (x, y)) = how.at(delta);
                let element = if how.dim < 1. {
                    element.opacity(opacity)
                } else {
                    element
                };
                let element = match how.pop {
                    Some((about_x, about_y)) => element.paint_origin(about_x, about_y).paint_scale(scale),
                    None => element,
                };
                if how.from == (0., 0.) {
                    element
                } else {
                    element.paint_offset(px(x), px(y))
                }
            },
        )
        .into_any_element()
}

/// Where something with a place in a row of equal slots was told it is, and its way there. See [`settling`].
struct Settling {
    slot: usize,
    /// How far from its slot it was drawn when the slot last changed, in slots.
    from: f32,
    began: Instant,
}

impl Settling {
    /// Told its slot at `now`: how far from it it is drawn, in slots, and whether it is still on its way.
    fn told(&mut self, slot: usize, now: Instant, still: bool) -> (f32, bool) {
        let over = motion::BASE.mul_f32(motion::slowed());
        if slot != self.slot {
            // It goes on from where it is drawn. Further than a step at once is no glide: it is there.
            let step = nearest_f32(self.slot) - nearest_f32(slot);
            self.from = if slot.abs_diff(self.slot) > 1 {
                0.
            } else {
                self.off(now, over) + step
            };
            self.slot = slot;
            self.began = now.checked_sub(motion::HEAD_START).unwrap_or(now);
        }
        if still {
            self.from = 0.;
        }
        let off = self.off(now, over);
        (off, off != 0.)
    }

    /// How far from its slot it is drawn at `now`, of a way that takes `over`.
    fn off(&self, now: Instant, over: Duration) -> f32 {
        let t = now.saturating_duration_since(self.began).as_secs_f32() / over.as_secs_f32();
        if t >= 1. {
            0.
        } else {
            self.from * (1. - motion::glide(t))
        }
    }
}

/// How far something with a place in a row of equal slots (a tab in its list) is drawn from `slot`, in slots,
/// now that its slot has changed: paint it that far off (`.paint_offset`) and it glides the step to its place,
/// while the layout, and what the pointer hits, are there already. A step is all it glides: moved further at
/// once it is simply there, as it is in its first frame, with motion reduced, and without `glides`: that is
/// for a frame in which the row itself is moved under it (a scroller at its end giving up the room), which
/// no glide of its own would follow. Key it by what it is (a tab's id, not its place), in the view that draws
/// it.
pub fn settling(id: impl Into<ElementId>, slot: usize, glides: bool, window: &mut Window, cx: &mut App) -> f32 {
    let now = cx.background_executor().now();
    let still = !glides || cx.reduce_motion();
    let state = window.use_keyed_state(id.into(), cx, |_, _| Settling {
        slot,
        from: 0.,
        began: now,
    });
    let (off, moving) = state.update(cx, |state, _| state.told(slot, now, still));
    if moving {
        window.request_animation_frame();
    }
    off
}

/// The arrow of something that folds. See [`fold_arrow`].
#[derive(IntoElement)]
pub struct FoldArrow {
    id: ElementId,
    open: bool,
    across: Rems,
}

/// The arrow of something that folds, `across` wide and high: along the line while it is folded, down once it
/// is open, turning from the one to the other. At rest it is the icon itself; a turned one is drawn only on
/// the way. Key it by what it folds, not by its place in a list: an arrow first drawn is as it is.
#[must_use]
pub fn fold_arrow(id: impl Into<ElementId>, open: bool, across: Rems) -> FoldArrow {
    FoldArrow {
        id: id.into(),
        open,
        across,
    }
}

impl RenderOnce for FoldArrow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let rtl = crate::i18n::is_rtl();
        let folded = if rtl {
            IconName::ChevronLeft
        } else {
            IconName::ChevronRight
        };
        let turn = transition(
            TransitionId::from(self.id),
            if self.open { 1. } else { 0. },
            Transition::new(motion::FAST.mul_f32(motion::slowed())).ease(motion::enter),
            window,
            cx,
        );
        let arrow = if turn <= 0. {
            icon(folded)
        } else if turn >= 1. {
            icon(IconName::ChevronDown)
        } else {
            icon(folded).rotate(radians(quarter_turn(rtl) * turn))
        };
        arrow.size(self.across)
    }
}

/// A quarter turn to pointing down: clockwise from the right, the other way from the left.
fn quarter_turn(rtl: bool) -> f32 {
    if rtl {
        -std::f32::consts::FRAC_PI_2
    } else {
        std::f32::consts::FRAC_PI_2
    }
}

/// Over every menu, pop-up and tooltip: what has left is painted last.
const Z_LEFT: usize = 1000;

/// What a window's [`leaves`] elements painted, and what of it is on its way out.
#[derive(Default)]
struct Images {
    /// Counts the frames the layer has painted: what was seen in this one is there, what was last seen in the
    /// one before has just left.
    frame: u64,
    seen: HashMap<ElementId, Seen>,
    going: Vec<Ghost>,
    /// The time of the frame `.0`, for all who ask while it is painted.
    clock: Option<(u64, Instant)>,
}

impl Images {
    /// The time of the frame being painted, the same for everyone who asks during it: a pane that shuts and
    /// what it uncovers are cut along one line, not along two a millisecond apart.
    fn now(&mut self, cx: &App) -> Instant {
        match self.clock {
            Some((frame, at)) if frame == self.frame => at,
            _ => {
                let at = cx.background_executor().now();
                self.clock = Some((self.frame, at));
                at
            }
        }
    }
}

struct Seen {
    frame: u64,
    painted: Range<PaintPosition>,
    way: Way,
}

/// Something that has left, as its last frame painted it.
struct Ghost {
    id: ElementId,
    snapshot: PaintSnapshot,
    way: Way,
    left_at: Instant,
}

/// How something goes once it is no longer drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Way {
    /// It fades, drawing back toward this point of the window.
    Fades(Point<Pixels>),
    /// It is a pane that closed, and had this box ([`Leaves::shuts`]): it slides out under its end edge, the
    /// left one when `true`.
    Shuts(Bounds<Pixels>, bool),
}

/// What still shows of a pane that had the box `was`, at `t` (0 to 1) of its way out, and how far it has gone:
/// it slides out under its end edge, most of the way at once ([`motion::going`]).
fn shut_at(was: Bounds<Pixels>, to_the_left: bool, t: f32) -> (Bounds<Pixels>, Pixels) {
    let gone = was.size.width * (1. - motion::going(t));
    let mut still = was;
    still.size.width -= gone;
    if to_the_left {
        return (still, -gone);
    }
    still.origin.x += gone;
    (still, gone)
}

/// What of the box `all` is beside `still`, the part of a pane that still shows at its left end
/// (`at_the_left`) or its right one: all of it once nothing does.
fn beside(all: Bounds<Pixels>, still: Bounds<Pixels>, at_the_left: bool) -> Bounds<Pixels> {
    let mut rest = all;
    if still.size.width <= px(0.) {
        return rest;
    }
    if at_the_left {
        let from = still.right().clamp(all.left(), all.right());
        rest.size.width = all.right() - from;
        rest.origin.x = from;
    } else {
        rest.size.width = still.left().clamp(all.left(), all.right()) - all.left();
    }
    rest
}

/// Every window's [`Images`]. Only a window whose root holds the [`afterimages`] layer has any. Shared, not
/// changed through the app, so that painting notifies nobody.
#[derive(Default)]
struct Afterimages(Rc<RefCell<HashMap<WindowId, Images>>>);

impl Global for Afterimages {}

/// `child`, which fades out where it was once it is no longer drawn. See [`leaves`].
pub struct Leaves {
    id: ElementId,
    child: AnyElement,
    toward: (f32, f32),
    shuts: Option<bool>,
}

impl Leaves {
    /// Drawing back toward this point of its box as it goes, instead of its middle: the one it grew from
    /// ([`Arrival::origin`]), so that it leaves the way it came.
    #[must_use]
    pub fn toward(mut self, (x, y): (f32, f32)) -> Self {
        self.toward = (x, y);
        self
    }

    /// Going as a pane that closes at the window's end edge (`to_the_left`: in a mirrored window): it doesn't
    /// fade, it slides out under that edge. What is beside it has its room at once: wrap that in [`uncovered`],
    /// which is painted up to the pane's own edge for the moment the pane still shows. Where both would be
    /// drawn, on top of each other, there is one of them.
    #[must_use]
    pub fn shuts(mut self, to_the_left: bool) -> Self {
        self.shuts = Some(to_the_left);
        self
    }
}

/// `element`, which fades out where it was when a frame comes that no longer draws it: a menu that closed, a
/// card whose pointer went away. Nothing has to be kept for it: what leaves is what the last frame painted.
/// Something drawn under the same `id` in that frame has taken its place, and then it is simply gone (a flyout
/// that gives way to the next one). It must be the thing itself, inside any `deferred` or `anchored` that puts
/// it over the window: those paint later and elsewhere than whatever holds them. Nothing in a view that is
/// drawn from a cache may be wrapped: it isn't painted in every frame, and would be taken to have left. In a
/// window without the [`afterimages`] layer, and with motion reduced, it is `element` and nothing more.
#[must_use]
pub fn leaves(id: impl Into<ElementId>, element: impl IntoElement) -> Leaves {
    Leaves {
        id: id.into(),
        child: element.into_any_element(),
        toward: (0.5, 0.5),
        shuts: None,
    }
}

impl IntoElement for Leaves {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for Leaves {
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
        (self.child.request_layout(window, cx), ())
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
        self.child.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        (): &mut Self::RequestLayoutState,
        (): &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let from = window.paint_position();
        self.child.paint(window, cx);
        let painted = from..window.paint_position();
        if cx.reduce_motion() {
            return;
        }
        let Some(all) = cx.try_global::<Afterimages>() else {
            return;
        };
        if let Some(images) = all.0.borrow_mut().get_mut(&window.window_handle().window_id()) {
            let frame = images.frame;
            let (x, y) = self.toward;
            let way = match self.shuts {
                Some(to_the_left) => Way::Shuts(bounds, to_the_left),
                None => Way::Fades(bounds.origin + gpui_kit::point(bounds.size.width * x, bounds.size.height * y)),
            };
            images.seen.insert(self.id.clone(), Seen { frame, painted, way });
        }
    }
}

/// `child`, cut where a pane that closed beside it still shows. See [`uncovered`].
pub struct Uncovered {
    beside: ElementId,
    child: AnyElement,
}

/// `element`, which has the room of the pane drawn as `beside` now that the pane closed ([`Leaves::shuts`]).
/// For the moment the pane still shows, this is cut where it does. Wrap it only in a frame that doesn't draw
/// the pane.
#[must_use]
pub fn uncovered(beside: impl Into<ElementId>, element: impl IntoElement) -> Uncovered {
    Uncovered {
        beside: beside.into(),
        child: element.into_any_element(),
    }
}

impl IntoElement for Uncovered {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for Uncovered {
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
        (self.child.request_layout(window, cx), ())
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
        self.child.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        (): &mut Self::RequestLayoutState,
        (): &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        match still_shown(&self.beside, window, cx) {
            Some((still, at_the_left)) => {
                let mask = ContentMask {
                    bounds: beside(bounds, still, at_the_left),
                };
                window.with_content_mask(Some(mask), |window| self.child.paint(window, cx));
            }
            None => self.child.paint(window, cx),
        }
    }
}

/// What a pane that closed ([`Leaves::shuts`]) still shows in the frame being painted, which hasn't drawn it,
/// and whether that is its left end: None once it is gone, and for anything that doesn't go that way.
fn still_shown(id: &ElementId, window: &Window, cx: &App) -> Option<(Bounds<Pixels>, bool)> {
    if cx.reduce_motion() {
        return None;
    }
    let all = cx.try_global::<Afterimages>()?.0.clone();
    let mut all = all.borrow_mut();
    let images = all.get_mut(&window.window_handle().window_id())?;
    let leave = motion::LEAVE.mul_f32(motion::slowed()).as_secs_f32();
    let now = images.now(cx);
    if let Some(ghost) = images.going.iter().find(|ghost| ghost.id == *id) {
        let Way::Shuts(was, to_the_left) = ghost.way else {
            return None;
        };
        let t = now.saturating_duration_since(ghost.left_at).as_secs_f32() / leave;
        return (t < 1.).then(|| (shut_at(was, to_the_left, t).0, to_the_left));
    }
    // Drawn in the frame on screen: it is on its way out from this frame on, a frame in already.
    let seen = images.seen.get(id).filter(|seen| seen.frame + 1 == images.frame)?;
    let Way::Shuts(was, to_the_left) = seen.way else {
        return None;
    };
    let first = motion::HEAD_START.as_secs_f32() / leave;
    Some((shut_at(was, to_the_left, first).0, to_the_left))
}

/// How many things are being painted on their way out ([`leaves`]), in every window: for tests.
#[cfg(any(test, feature = "test-support"))]
#[must_use]
pub fn leaving(cx: &App) -> usize {
    cx.try_global::<Afterimages>()
        .map_or(0, |all| all.0.borrow().values().map(|images| images.going.len()).sum())
}

/// The layer that paints what has left ([`leaves`]), for a window's root: one, anywhere in it. It is drawn over
/// everything and takes no room and no pointer.
#[must_use]
pub fn afterimages() -> impl IntoElement {
    deferred(
        canvas(|_, _, _| (), |_, (), window, cx| paint_what_left(window, cx))
            .absolute()
            .size_0(),
    )
    .with_priority(Z_LEFT)
}

/// Finds what the last frame drew that this one didn't, and paints all that is on its way out.
fn paint_what_left(window: &mut Window, cx: &mut App) {
    let still = cx.reduce_motion();
    let window_id = window.window_handle().window_id();
    if !cx.has_global::<Afterimages>() {
        cx.set_global(Afterimages::default());
    }
    let all = cx.global::<Afterimages>().0.clone();
    let mut all = all.borrow_mut();
    // A window that closed takes nothing with it by itself: looked for when a window is new here, and now and
    // then.
    if all.get(&window_id).is_none_or(|images| images.frame % 512 == 0) {
        let open: Vec<WindowId> = cx.windows().iter().map(gpui_kit::AnyWindowHandle::window_id).collect();
        all.retain(|id, _| open.contains(id));
    }
    let images = all.entry(window_id).or_default();
    let now = images.now(cx);
    let frame = images.frame;
    images.frame += 1;
    let Images { seen, going, .. } = images;
    let leave = motion::LEAVE.mul_f32(motion::slowed());
    seen.retain(|id, seen| {
        if seen.frame == frame {
            return true;
        }
        // Drawn in the frame on screen and not in this one: it leaves as that frame painted it. (A snapshot of
        // anything older can't be had, and is refused.)
        if !still
            && seen.frame + 1 == frame
            && let Some(snapshot) = window
                .snapshot_painted(seen.painted.clone())
                .filter(|snapshot| !snapshot.is_empty())
        {
            crate::perf::say(|| format!("leaving {id:?}"));
            going.push(Ghost {
                id: id.clone(),
                snapshot,
                way: seen.way,
                left_at: now.checked_sub(motion::HEAD_START).unwrap_or(now),
            });
        }
        false
    });
    going.retain(|ghost| {
        // A pane that is open again is there, whole: nothing of the one that shut is cut into it.
        let back = matches!(ghost.way, Way::Shuts(..)) && seen.contains_key(&ghost.id);
        !still && !back && now.saturating_duration_since(ghost.left_at) < leave
    });
    for ghost in going.iter() {
        let t = now.saturating_duration_since(ghost.left_at).as_secs_f32() / leave.as_secs_f32();
        match ghost.way {
            Way::Fades(about) => {
                let (scale, opacity) = leaving_at(t);
                window.with_paint_transform(Some(PaintTransform::scale_about(scale, about)), |window| {
                    window.paint_snapshot(&ghost.snapshot, opacity);
                });
            }
            Way::Shuts(was, to_the_left) => {
                // What has gone past its edge is cut by the transform's clip: a snapshot is painted with the
                // masks it was painted with.
                let (shown, gone) = shut_at(was, to_the_left, t);
                let moved = PaintTransform::moved(gpui_kit::point(gone, px(0.)));
                window.with_content_mask(Some(ContentMask { bounds: shown }), |window| {
                    window.with_paint_transform(Some(moved), |window| window.paint_snapshot(&ghost.snapshot, 1.));
                });
            }
        }
    }
    if !going.is_empty() {
        window.request_animation_frame();
    }
}

/// How something that left is drawn at `t` (0 to 1) of its way out: how large, and how much of it is there.
/// It draws back the few percent an arrival grows by.
fn leaving_at(t: f32) -> (f32, f32) {
    let t = t.clamp(0., 1.);
    (1. - (1. - motion::POP) * t, motion::going(t))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing;
    use glint_model::num::nearest_f32;
    use gpui_kit::prelude::*;
    use gpui_kit::test::TestWindowExt;
    use gpui_kit::{Context, Entity, Render, TestAppContext, VisualTestContext, div};

    /// A page with a card that can go (drawn under the name it has), and the layer that shows it going.
    struct Page {
        card: Option<&'static str>,
    }

    impl Render for Page {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let card = self
                .card
                .map(|name| leaves(name, div().size(px(40.)).bg(gpui_kit::red())));
            div().size_full().children(card).child(afterimages())
        }
    }

    fn frame(cx: &mut VisualTestContext) {
        cx.run_until_parked();
        cx.update(TestWindowExt::render_frame);
    }

    /// The page with its card drawn, with motion reduced (`still`) or not.
    fn open(cx: &mut TestAppContext, still: bool) -> (VisualTestContext, Entity<Page>) {
        cx.update(testing::init);
        let (mut visual, page) = testing::open_window(cx, |_, cx| cx.new(|_| Page { card: Some("card") }));
        visual.update(|_, cx| cx.set_reduce_motion(still));
        frame(&mut visual);
        frame(&mut visual);
        (visual, page)
    }

    /// The card under another name, or none.
    fn show(cx: &mut VisualTestContext, page: &Entity<Page>, card: Option<&'static str>) {
        page.update(cx, |page, cx| {
            page.card = card;
            cx.notify();
        });
        frame(cx);
    }

    /// How many things are being painted on their way out.
    fn going(cx: &mut VisualTestContext) -> usize {
        cx.update(|_, cx| leaving(cx))
    }

    #[gpui_kit::test]
    fn what_is_no_longer_drawn_is_painted_on_its_way_out_and_then_let_go(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (mut visual, page) = open(cx, false);
        // While it is drawn nothing of it is kept.
        assert_eq!(going(&mut visual), 0);
        show(&mut visual, &page, None);
        assert_eq!(going(&mut visual), 1);
        // It is the same one in the frames after, not one more each frame.
        frame(&mut visual);
        assert_eq!(going(&mut visual), 1);
        visual.executor().advance_clock(motion::LEAVE);
        frame(&mut visual);
        assert_eq!(going(&mut visual), 0);
    }

    #[gpui_kit::test]
    fn what_is_drawn_again_under_its_name_has_not_left(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (mut visual, page) = open(cx, false);
        // The same name in the next frame, whatever is drawn under it: it has only changed.
        show(&mut visual, &page, Some("card"));
        assert_eq!(going(&mut visual), 0);
        // Another name is another thing: the first one leaves as the second comes.
        show(&mut visual, &page, Some("another"));
        assert_eq!(going(&mut visual), 1);
    }

    #[gpui_kit::test]
    fn with_motion_reduced_what_goes_is_gone(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (mut visual, page) = open(cx, true);
        show(&mut visual, &page, None);
        assert_eq!(going(&mut visual), 0);
    }

    #[test]
    fn an_arrival_starts_readable_near_its_place_and_ends_as_it_is() {
        for how in [Arrival::fade(), Arrival::pop(), Arrival::from(-10., 4.)] {
            let (opacity, _, off) = how.at(0.);
            // Readable in its first frame, and no further off than it was told.
            assert!((opacity - motion::DIM).abs() < 1e-6, "{how:?}");
            assert_eq!(off, how.from);
            let (opacity, scale, off) = how.at(1.);
            assert!((opacity - 1.).abs() < 1e-6 && (scale - 1.).abs() < 1e-6 && off == (0., 0.));
        }
        // What only moves is wholly there throughout.
        assert!((Arrival::pop().solid().at(0.).0 - 1.).abs() < 1e-6);
        assert!((Arrival::pop().at(0.).1 - motion::POP).abs() < 1e-6);
        assert_eq!(Arrival::fade().over(motion::SLOW).over, motion::SLOW);
        assert_eq!(Arrival::pop().about(0., 1.).origin(), (0., 1.));
        assert_eq!(Arrival::fade().origin(), (0.5, 0.5));
    }

    #[test]
    fn a_step_to_the_next_slot_is_a_glide_and_a_longer_one_is_not() {
        let start = Instant::now();
        let mut tab = Settling {
            slot: 3,
            from: 0.,
            began: start,
        };
        // Where it is, it is.
        assert_eq!(tab.told(3, start, false), (0., false));
        // The tab above it closed: it is drawn most of a slot below its new place, and on its way.
        let (off, moving) = tab.told(2, start, false);
        assert!(moving && (0.5..1.).contains(&off), "{off}");
        // Half way through, the one above that closed too: it goes on from where it is, not from a slot off.
        let half = start + motion::BASE / 2;
        let (before, _) = tab.told(2, half, false);
        let (after, moving) = tab.told(1, half, false);
        assert!(
            moving && before < 0.5 && (after - before - 1.).abs() < 0.2,
            "{before} {after}"
        );
        // And then it is there.
        assert_eq!(tab.told(1, half + motion::BASE, false), (0., false));
        // The other way is the same glide.
        let (off, moving) = tab.told(2, half + motion::BASE, false);
        assert!(moving && (-1. ..-0.5).contains(&off), "{off}");
        // Further than a step at once, and with motion reduced, it is there.
        assert_eq!(tab.told(7, half + motion::BASE * 2, false), (0., false));
        assert_eq!(tab.told(6, half + motion::BASE * 2, true), (0., false));
        // The arrow turns a quarter either way, to pointing down.
        assert!((quarter_turn(false) + quarter_turn(true)).abs() < 1e-6 && quarter_turn(false) > 1.5);
    }

    /// Files beside a pane that can close: where the files were painted is kept.
    struct Split {
        pane: bool,
        painted: Rc<std::cell::Cell<Bounds<Pixels>>>,
    }

    const PANE: f32 = 200.;

    impl Render for Split {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let painted = self.painted.clone();
            let files = canvas(
                |_, _, _| (),
                move |_, (), window, _| painted.set(window.content_mask().bounds),
            )
            .size_full();
            let row = div().flex().size_full();
            let row = if self.pane {
                let pane = div().flex_none().w(px(PANE)).h_full().bg(gpui_kit::red());
                row.child(div().flex_1().h_full().child(files))
                    .child(leaves("pane", pane).shuts(false))
            } else {
                row.child(uncovered("pane", files))
            };
            div().size_full().child(row).child(afterimages())
        }
    }

    #[gpui_kit::test]
    fn what_has_the_room_of_a_pane_that_shut_is_cut_where_the_pane_still_shows(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        cx.update(testing::init);
        let painted = Rc::new(std::cell::Cell::new(Bounds::default()));
        let kept = painted.clone();
        let (mut visual, page) = testing::open_window(cx, move |_, cx| {
            cx.new(|_| Split {
                pane: true,
                painted: kept,
            })
        });
        let shut = |visual: &mut VisualTestContext, pane: bool| {
            page.update(visual, |page, cx| {
                page.pane = pane;
                cx.notify();
            });
            frame(visual);
        };
        visual.update(|_, cx| cx.set_reduce_motion(false));
        frame(&mut visual);
        frame(&mut visual);
        let wide = visual.update(|window, _| window.viewport_size().width);
        shut(&mut visual, false);
        assert_eq!(going(&mut visual), 1);
        // The files have the pane's room, and in the first frame are painted up to what still shows of it.
        let first = painted.get().right();
        assert!(first > wide - px(PANE) && first < wide, "{first:?} of {wide:?}");
        visual.executor().advance_clock(motion::LEAVE / 2);
        frame(&mut visual);
        let then = painted.get().right();
        assert!(then > first && then < wide, "{then:?} after {first:?}");
        // The pane is open again before it has gone: it is drawn whole, and nothing of the old one over it.
        shut(&mut visual, true);
        assert_eq!(going(&mut visual), 0);
        // Shut, and left to go: the files are painted whole.
        shut(&mut visual, false);
        assert_eq!(going(&mut visual), 1);
        visual.executor().advance_clock(motion::LEAVE);
        frame(&mut visual);
        assert_eq!((going(&mut visual), painted.get().right()), (0, wide));
        // With motion reduced it is gone at once, and nothing is cut.
        shut(&mut visual, true);
        visual.update(|_, cx| cx.set_reduce_motion(true));
        shut(&mut visual, false);
        assert_eq!((going(&mut visual), painted.get().right()), (0, wide));
    }

    #[test]
    fn a_pane_that_shuts_slides_out_under_its_edge_and_what_is_beside_it_has_the_rest() {
        let at = |x: f32, wide: f32| Bounds::new(gpui_kit::point(px(x), px(40.)), gpui_kit::size(px(wide), px(500.)));
        let near = |a: Pixels, b: Pixels| (f32::from(a) - f32::from(b)).abs() < 0.01;
        // The files' box, and a pane that was at its right end, or at its left one in a mirrored window: a
        // little inside it either way.
        let (all, right, left) = (at(100., 900.), at(596., 400.), at(104., 400.));
        assert_eq!(shut_at(right, false, 0.), (right, px(0.)));
        let mut last = right.size.width;
        for step in 1..=9 {
            let t = nearest_f32(step) / 10.;
            // Less of it shows every time, up to the edge it goes under: it has gone as far as it gave up.
            let (still, gone) = shut_at(right, false, t);
            assert!(near(still.right(), right.right()) && still.size.width < last, "{t}");
            assert!(near(gone, right.size.width - still.size.width), "{t}: {gone:?}");
            last = still.size.width;
            // What is beside it is painted up to it.
            let rest = beside(all, still, false);
            assert!(near(rest.left(), all.left()) && near(rest.right(), still.left()), "{t}");
            // Mirrored, it is the same from the other side.
            let (mirrored, other) = shut_at(left, true, t);
            assert!(near(mirrored.left(), left.left()) && near(mirrored.size.width, still.size.width));
            assert!(near(other, -gone));
            let rest = beside(all, mirrored, true);
            assert!(
                near(rest.left(), mirrored.right()) && near(rest.right(), all.right()),
                "{t}"
            );
        }
        // It is well on its way in the first frame, and at the end all of its room is given up.
        let first = motion::HEAD_START.as_secs_f32() / motion::LEAVE.as_secs_f32();
        assert!(shut_at(right, false, first).0.size.width < right.size.width * 0.75);
        let (still, _) = shut_at(right, false, 1.);
        assert!(still.size.width < px(0.5));
        assert_eq!(beside(all, at(996., 0.), false), all);
    }

    #[test]
    fn what_leaves_is_going_from_its_first_frame_and_only_ever_goes() {
        let (scale, opacity) = leaving_at(0.);
        assert!((scale - 1.).abs() < 1e-6 && (opacity - 1.).abs() < 1e-6);
        // The first frame that shows it going still shows what it was.
        let first = motion::HEAD_START.as_secs_f32() / motion::LEAVE.as_secs_f32();
        let (scale, opacity) = leaving_at(first);
        assert!(scale < 1. && (0.5..0.9).contains(&opacity), "{scale} {opacity}");
        let (scale, opacity) = leaving_at(1.);
        assert!((scale - motion::POP).abs() < 1e-6 && opacity.abs() < 1e-6);
        // Never back toward the eye, never more there than before.
        let mut last = leaving_at(0.);
        for step in 1..=10 {
            let now = leaving_at(nearest_f32(step) / 10.);
            assert!(now.0 <= last.0 && now.1 <= last.1, "{now:?} after {last:?}");
            last = now;
        }
    }
}
