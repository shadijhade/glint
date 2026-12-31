//! What there is to take hold of in the window: the outlines of the stickers, to be dragged, sized and turned, alone or a
//! few together. One that is dragged keeps to the edges and the middle of what it is on, and to those of the others,
//! and the line that it is on is drawn meanwhile.

use super::{Stick, all, change};
use crate::components::style::point::begins_at;
use crate::kit::prelude::*;
use crate::{art, i18n, state, t, theme};
use glint_model::num::{nearest_f64, saturating_i16, saturating_u16};
use glint_model::style::craft::snap::{self, Frame, Snap};
use glint_model::style::{Moves, Spot, Sticker};

/// How large the dot is that a sticker is sized or turned by.
const DOT: f32 = 14.;
/// How far over its outline the dot is that a sticker is turned by.
const TURN_AT: f32 = 26.;

/// What the pointer holds stickers by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Hold {
    /// Themselves.
    Whole,
    /// The dot that sizes them.
    Size,
    /// The dot that turns them.
    Turn,
    /// The point that one swings round.
    Pivot,
}

/// A sticker as it was when the pointer took hold of it.
#[derive(Clone, Copy, Debug)]
struct Was {
    nth: usize,
    /// Its box in the window.
    place: Bounds<Pixels>,
    size: u16,
    turn: i16,
}

/// What the pointer holds.
#[derive(Debug)]
pub(super) struct Held {
    by: Hold,
    /// Where the pointer took hold of it.
    from: Point<Pixels>,
    /// The stickers, the chosen one first.
    all: Vec<Was>,
    /// The middle of all of them.
    middle: Point<Pixels>,
    /// What they keep to: the room that the chosen one is in, and the others that are there.
    others: Vec<Frame>,
    /// The lines that they are on now.
    snap: Snap,
    has_moved: bool,
}

/// `place` in numbers.
pub(super) fn frame_of(place: Bounds<Pixels>) -> Frame {
    Frame {
        left: place.left().into(),
        top: place.top().into(),
        wide: place.size.width.into(),
        high: place.size.height.into(),
    }
}

/// The box round all of `places`.
fn round(places: impl IntoIterator<Item = Bounds<Pixels>>) -> Option<Bounds<Pixels>> {
    let round = Frame::round(places.into_iter().map(frame_of))?;
    Some(Bounds::new(
        point(px(round.left), px(round.top)),
        size(px(round.wide), px(round.high)),
    ))
}

impl Stick {
    /// The stickers' outlines over the window.
    pub(crate) fn handles(&self, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let from = self.from.get();
        let boxes: Vec<_> = all(cx)
            .iter()
            .enumerate()
            .filter_map(|(nth, sticker)| Some((nth, art::sticker_box(sticker, cx)?)))
            .map(|(nth, place)| (nth, Bounds::new(place.origin - from, place.size)))
            .collect();
        let chosen: Vec<usize> = self.held_ones().collect();
        let round = round(
            boxes
                .iter()
                .filter(|(nth, _)| chosen.contains(nth))
                .map(|(_, place)| *place),
        );
        let outlines: Vec<AnyElement> = boxes
            .into_iter()
            .map(|(nth, place)| Self::outline(nth, place, chosen.contains(&nth), t, cx))
            .collect();
        let dots = round.map(|round| self.dots(round, t, cx));
        div()
            .absolute()
            .inset_0()
            .child(begins_at(&self.from))
            .child(self.follows(cx))
            .children(self.lines(t))
            .children(outlines)
            .children(dots)
            .into_any_element()
    }

    /// The lines that what is held is on.
    fn lines(&self, t: &theme::Tokens) -> Vec<AnyElement> {
        let Some(held) = &self.held else {
            return Vec::new();
        };
        let from = self.from.get();
        let line = |id: &'static str| div().id(id).test_support().absolute().bg(t.primary.opacity(0.8));
        let across = held.snap.across.map(|across| {
            let line = line("sticker-line-down").top_0().bottom_0().w(px(1.));
            line.left(px(across) - from.x).into_any_element()
        });
        let down = held.snap.down.map(|down| {
            let line = line("sticker-line-across").left_0().right_0().h(px(1.));
            line.top(px(down) - from.y).into_any_element()
        });
        across.into_iter().chain(down).collect()
    }

    /// The outline of sticker `nth`, which is at `place`.
    fn outline(nth: usize, place: Bounds<Pixels>, on: bool, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let over = t.primary;
        let grab = cx.listener(move |this, event: &MouseDownEvent, window, cx| {
            this.focus.focus(window, cx);
            if event.modifiers.shift || event.modifiers.control {
                this.choose_too(nth, cx);
            } else {
                this.lead(nth, cx);
                this.hold(Hold::Whole, event.position, cx);
            }
            cx.stop_propagation();
        });
        div()
            .id(("sticker-handle", nth))
            .role(Role::Group)
            .aria_label(t!("Drag the sticker"))
            .test_support()
            .absolute()
            .left(place.left())
            .top(place.top())
            .w(place.size.width.max(px(DOT)))
            .h(place.size.height.max(px(DOT)))
            .rounded(theme::size::RADIUS)
            .border_1()
            .border_dashed()
            .border_color(if on { over } else { transparent_black() })
            .hover(move |style| style.border_color(over))
            .occlude()
            .cursor(CursorStyle::OpenHand)
            .on_mouse_down(MouseButton::Left, grab)
            .into_any_element()
    }

    /// What a press on a dot does: it takes hold of the chosen ones `by` it.
    fn grab(by: Hold, cx: &Context<Self>) -> impl Fn(&MouseDownEvent, &mut Window, &mut App) + use<> {
        let this = cx.weak_entity();
        move |event, _, cx| {
            this.update(cx, |this, cx| this.hold(by, event.position, cx)).ok();
            cx.stop_propagation();
        }
    }

    /// The dots that the chosen ones are sized and turned by, on the box `round` all of them, and the point that one alone
    /// swings round.
    fn dots(&self, round: Bounds<Pixels>, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let (color, ground) = (t.primary, t.background);
        let shadow = theme::elevation::raised(cx);
        let is_one = self.along.is_empty();
        let chosen = self.chosen.and_then(|nth| all(cx).get(nth)).cloned();
        let turns = !is_one || chosen.as_ref().is_some_and(|sticker| art::turns(&sticker.draw));
        let dot = |id: &'static str, name: SharedString, cursor: CursorStyle| {
            div()
                .id(id)
                .role(Role::Button)
                .aria_label(name)
                .test_support()
                .absolute()
                .size(px(DOT))
                .rounded_full()
                .bg(ground)
                .border_2()
                .border_color(color)
                .shadow(shadow.clone())
                .occlude()
                .cursor(cursor)
        };
        let sizes = dot("sticker-sizes", t!("Size"), CursorStyle::ResizeUpLeftDownRight)
            .right(px(-DOT / 2.))
            .bottom(px(-DOT / 2.))
            .on_mouse_down(MouseButton::Left, Self::grab(Hold::Size, cx));
        let turning = turns.then(|| {
            dot("sticker-turns", t!("Turn"), CursorStyle::ClosedHand)
                .left(round.size.width / 2. - px(DOT / 2.))
                .top(px(-TURN_AT))
                .on_mouse_down(MouseButton::Left, Self::grab(Hold::Turn, cx))
        });
        let swings = chosen.filter(|sticker| is_one && sticker.moves == Moves::Swings);
        let pivot = swings.map(|sticker| {
            let (across, down) = seen_at(sticker.pivot);
            // For translators: the name of a point on a sticker that swings: the point that it hangs from.
            dot("sticker-pivot", t!("Hangs from"), CursorStyle::Crosshair)
                .left(round.size.width * across - px(DOT / 2.))
                .top(round.size.height * down - px(DOT / 2.))
                .flex()
                .items_center()
                .justify_center()
                .child(div().size(px(4.)).rounded_full().bg(color))
                .on_mouse_down(MouseButton::Left, Self::grab(Hold::Pivot, cx))
        });
        div()
            .absolute()
            .left(round.left())
            .top(round.top())
            .w(round.size.width.max(px(DOT)))
            .h(round.size.height.max(px(DOT)))
            // One alone has its own outline.
            .when(!is_one, |round| round.border_1().border_color(color.opacity(0.5)))
            .child(sizes)
            .children(turning)
            .children(pivot)
            .into_any_element()
    }

    /// The pointer, which is at `from`, holds the chosen ones by this. Meanwhile no sticker moves by itself.
    fn hold(&mut self, by: Hold, from: Point<Pixels>, cx: &mut Context<Self>) {
        let stickers = all(cx);
        let was = |nth: usize| {
            let sticker = stickers.get(nth)?;
            Some(Was {
                nth,
                place: art::sticker_box(sticker, cx)?,
                size: sticker.size,
                turn: sticker.turn,
            })
        };
        let held: Vec<Was> = self.held_ones().filter_map(was).collect();
        let Some(round) = round(held.iter().map(|was| was.place)) else {
            return;
        };
        let layer = self.chosen.and_then(|nth| stickers.get(nth)).map(|sticker| sticker.on);
        let room = layer.and_then(art::sticker_room).map(frame_of);
        let others = stickers.iter().enumerate().filter(|(nth, sticker)| {
            // One that is there in the other mode alone isn't seen.
            held.iter().all(|was| was.nth != *nth) && sticker.is_in(theme::is_dark(cx))
        });
        let others = others.filter_map(|(_, sticker)| art::sticker_box(sticker, cx).map(frame_of));
        self.held = Some(Held {
            by,
            from,
            middle: round.center(),
            others: room.into_iter().chain(others).collect(),
            all: held,
            snap: Snap::default(),
            has_moved: false,
        });
        art::hold_stickers(true);
        cx.notify();
    }

    /// The pointer has let go of them.
    fn lets_go_of(&mut self, cx: &mut Context<Self>) {
        let Some(held) = self.held.take() else {
            return;
        };
        art::hold_stickers(false);
        if held.by == Hold::Whole && !held.has_moved {
            // A press on one of several, and no drag: it alone is the chosen one.
            self.choose(self.chosen, cx);
        }
        cx.notify();
    }

    /// Follows the pointer wherever it is while it holds a sticker.
    fn follows(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (held, this) = (self.held.is_some(), cx.weak_entity());
        canvas(
            |_, _, _| {},
            move |_, (), window, _| {
                if !held {
                    return;
                }
                let up = this.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture {
                        this.update(cx, |this, cx| this.dragged(event, cx)).ok();
                        cx.stop_propagation();
                    }
                });
                window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture {
                        up.update(cx, Self::lets_go_of).ok();
                    }
                });
            },
        )
        .absolute()
        .size_full()
    }

    fn dragged(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        if event.pressed_button != Some(MouseButton::Left) {
            // A button let go outside the window never said so.
            self.lets_go_of(cx);
            return;
        }
        let Some(held) = &mut self.held else {
            return;
        };
        let way = event.position - held.from;
        held.has_moved |= far(way) >= 1.;
        let keys = event.modifiers;
        let there = |nth: usize| all(cx).get(nth).cloned();
        let one_by_one = held.all.iter().filter_map(|was| Some((was, there(was.nth)?)));
        let changed: Vec<(usize, Sticker)> = match held.by {
            Hold::Whole => {
                held.snap = if keys.alt {
                    Snap::default()
                } else {
                    let round = Frame::round(held.all.iter().map(|was| frame_of(was.place + way)));
                    round.map_or_else(Snap::default, |round| snap::to_lines(round, &held.others))
                };
                let way = way + point(px(held.snap.by.0), px(held.snap.by.1));
                let moved = one_by_one.map(|(was, mut sticker)| {
                    art::put_sticker(&mut sticker, was.place.origin + way, cx);
                    (was.nth, sticker)
                });
                moved.collect()
            }
            Hold::Size => {
                let by = far(event.position - held.middle) / far(held.from - held.middle).max(1.);
                let sized = one_by_one.map(|(was, mut sticker)| {
                    sticker.size = sized(was.size, by);
                    // They grow about the middle of all of them.
                    keep_middle(&mut sticker, held.middle + (was.place.center() - held.middle) * by, cx);
                    (was.nth, sticker)
                });
                sized.collect()
            }
            Hold::Turn => {
                let by = (angle(event.position - held.middle) - angle(held.from - held.middle)).to_degrees();
                let is_one = held.all.len() == 1;
                // Together they turn by whole steps where one alone would come to stand on one.
                let together = turned(0, by, keys.shift);
                let turned = one_by_one.map(|(was, mut sticker)| {
                    let turn = if is_one {
                        turned(was.turn, by, keys.shift)
                    } else {
                        whole_turn(was.turn.saturating_add(together))
                    };
                    if art::turns(&sticker.draw) {
                        sticker.turn = turn;
                    }
                    let aside = was.place.center() - held.middle;
                    let middle = if is_one {
                        aside
                    } else {
                        swung(aside, f32::from(together).to_radians())
                    };
                    keep_middle(&mut sticker, held.middle + middle, cx);
                    (was.nth, sticker)
                });
                turned.collect()
            }
            Hold::Pivot => {
                let pivoted = one_by_one.take(1).map(|(was, mut sticker)| {
                    sticker.pivot = spot_at(event.position, was.place);
                    (was.nth, sticker)
                });
                pivoted.collect()
            }
        };
        state::update(cx, |s| {
            for (nth, sticker) in changed {
                change(s, nth, |held| *held = sticker);
            }
        });
        cx.notify();
    }
}

impl Drop for Stick {
    fn drop(&mut self) {
        if self.held.is_some() {
            art::hold_stickers(false);
        }
    }
}

/// How much of the way `spot` is from the left to the right of a box and from its top to its foot, as the window is read.
fn seen_at(spot: Spot) -> (f32, f32) {
    let (along, down) = spot.at();
    let along = if i18n::is_rtl() { 2 - along.min(2) } else { along };
    (f32::from(along) / 2., f32::from(down) / 2.)
}

/// The one of the nine points of a box at `place` that `at` is nearest to.
fn spot_at(at: Point<Pixels>, place: Bounds<Pixels>) -> Spot {
    let near = |spot: &Spot| {
        let (across, down) = seen_at(*spot);
        let there = place.origin + point(place.size.width * across, place.size.height * down);
        far(at - there)
    };
    let spots = Spot::ALL.iter().copied();
    spots
        .min_by(|one, other| near(one).total_cmp(&near(other)))
        .unwrap_or_default()
}

/// Puts `sticker` where its middle is at `middle` in the window.
fn keep_middle(sticker: &mut Sticker, middle: Point<Pixels>, cx: &App) {
    if let Some(place) = art::sticker_box(sticker, cx) {
        let corner = point(middle.x - place.size.width / 2., middle.y - place.size.height / 2.);
        art::put_sticker(sticker, corner, cx);
    }
}

/// How far `way` goes.
fn far(way: Point<Pixels>) -> f32 {
    f32::from(way.x).hypot(f32::from(way.y))
}

/// The angle `way` goes at.
fn angle(way: Point<Pixels>) -> f32 {
    f32::from(way.y).atan2(f32::from(way.x))
}

/// `way` turned by so much round the clock.
fn swung(way: Point<Pixels>, by: f32) -> Point<Pixels> {
    let (rise, run) = by.sin_cos();
    point(way.x * run - way.y * rise, way.x * rise + way.y * run)
}

/// `size` made `by` times as large, as far as stickers go.
fn sized(size: u16, by: f32) -> u16 {
    saturating_u16((nearest_f64(size) * f64::from(by)).round()).clamp(*Sticker::SIZES.start(), *Sticker::SIZES.end())
}

/// `turn` from half a turn back to half a turn on.
const fn whole_turn(turn: i16) -> i16 {
    (turn % 360 + 540) % 360 - 180
}

/// `turn` and `by` degrees more, from half a turn back to half a turn on. Near a quarter turn it is one, and `stepped` it goes
/// by fifteen degrees.
fn turned(turn: i16, by: f32, stepped: bool) -> i16 {
    /// How near.
    const NEAR: i16 = 4;
    let turned = whole_turn(saturating_i16((f64::from(turn) + f64::from(by)).round()));
    let nearest = |step: i16| saturating_i16((f64::from(turned) / f64::from(step)).round() * f64::from(step));
    if stepped {
        nearest(15)
    } else if (turned - nearest(90)).abs() <= NEAR {
        nearest(90)
    } else {
        turned
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quarter_of_a_turn_holds() {
        assert_eq!(turned(0, 87., false), 90);
        assert_eq!(turned(0, 80., false), 80);
        assert_eq!(turned(0, 80., true), 75);
        assert_eq!(turned(170, 30., false), -160);
        assert_eq!([540, -180, 180, 361].map(whole_turn), [-180, -180, -180, 1]);
    }

    #[test]
    fn a_point_of_a_box_is_found_where_it_is() {
        let place = Bounds::new(point(px(100.), px(50.)), size(px(80.), px(40.)));
        for spot in Spot::ALL {
            let (across, down) = seen_at(*spot);
            let there = place.origin + point(px(80. * across + 5.), px(40. * down - 4.));
            assert_eq!(spot_at(there, place), *spot);
        }
    }

    #[test]
    fn what_goes_a_quarter_of_a_turn_round_is_under_it() {
        let to = swung(point(px(10.), px(0.)), 90_f32.to_radians());
        assert!(to.x.abs() < px(0.001) && (to.y - px(10.)).abs() < px(0.001), "{to:?}");
    }
}
