//! What is stuck on the head of a theme, on its cover, which is narrower than most heads and higher than all of them.
//!
//! What hangs from the top of the theme's drawing for a head is a part of that, and stays at its place. A figure, which is only
//! on a head that has room for it and goes on to where that ends, stands at the foot of the cover, as large as there is room
//! for. Everything else has its room under the name.

use super::super::NAMED;
use super::super::brush::Area;
use super::{PLAIN, fitted, measured, scaled};
use crate::kit::prelude::*;
use glint_model::num::saturating_i16;
use glint_model::style::{Moves, Spot, Sticker};
use std::mem;

/// How much larger than on a head a figure is at the most.
const LARGEST: f32 = 1.8;
/// How wide a figure is at the most for its height. What a drawing has beyond that goes out to the side: hair in the wind, a
/// trail.
const BROAD: f32 = 1.2;
/// How high a part of a figure is for its highest one, at the least, to say how much room all of it takes. And how far down a
/// head something goes that goes on to its end.
const TALL: f32 = 0.8;
const TO_THE_END: f32 = 0.8;

/// All that is stuck on a head.
pub(super) struct Stuck {
    all: Vec<Sticker>,
    figures: Vec<Figure>,
}

impl Stuck {
    /// `all` that is stuck on a head which is so `high`.
    pub(super) fn on_head(all: Vec<Sticker>, high: f32, cx: &App) -> Self {
        let figures = [Spot::TopStart, Spot::Top, Spot::TopEnd]
            .into_iter()
            .filter_map(|corner| Figure::of(corner, &all, high, cx))
            .collect();
        Self { all, figures }
    }

    /// What hangs from the top, which this is without then: all that keeps to the same place as something that begins there.
    pub(super) fn take_hung(&mut self) -> Vec<Sticker> {
        let hangs = |at: Spot| {
            at.at().1 == 0
                && self.figures.iter().all(|figure| figure.corner != at)
                && self.all.iter().any(|sticker| sticker.at == at && sticker.y <= 0)
        };
        let places: Vec<Spot> = Spot::ALL.iter().copied().filter(|at| hangs(*at)).collect();
        let (hung, others) = mem::take(&mut self.all)
            .into_iter()
            .partition(|sticker| places.contains(&sticker.at));
        self.all = others;
        hung
    }

    /// All of it as it is in the `room` under the name, in the order it is drawn in.
    pub(super) fn under(self, room: Area, cx: &App) -> Vec<Sticker> {
        let shown = Shown::of(&self.figures, room);
        let put = |sticker: &Sticker| match (self.figures.iter().find(|figure| figure.corner == sticker.at), &shown) {
            (Some(figure), Some(shown)) => shown.put(sticker, figure, cx),
            // What isn't on every head leaves the room to the figure.
            (None, Some(_)) if sticker.room > 0 => None,
            _ => Some(fitted(sticker, room, cx)),
        };
        self.all.iter().filter_map(put).collect()
    }

    pub(super) fn is_empty(&self) -> bool {
        self.all.is_empty()
    }

    /// Whether there is a figure, which has all the room there is.
    pub(super) fn has_figure(&self) -> bool {
        !self.figures.is_empty()
    }
}

/// Something in one of the top corners of a head that is only there with enough room and goes on to where the head ends, or is
/// cut off there: all that keeps to that corner.
struct Figure {
    corner: Spot,
    /// How wide a head has to be for it.
    asks: f32,
    /// How far from its side it stands there.
    aside: f32,
    /// How far it goes in from there.
    reach: f32,
    /// How high it is, and where it ends from the top of the head.
    high: f32,
    foot: f32,
    /// How far over the end of the head that is. What the head cuts off stands on the ground.
    over: f32,
}

impl Figure {
    /// The one of `all` at `corner`, on a head that is so `high`.
    fn of(corner: Spot, all: &[Sticker], high: f32, cx: &App) -> Option<Self> {
        let parts: Vec<(&Sticker, (f32, f32))> = all
            .iter()
            .filter(|sticker| sticker.at == corner && sticker.room > 0)
            .map(|sticker| (sticker, measured(sticker, cx)))
            .collect();
        let foot = parts
            .iter()
            .map(|(sticker, own)| f32::from(sticker.y) + own.1)
            .fold(0., f32::max);
        if parts.is_empty() || foot < high * TO_THE_END {
            return None;
        }
        let top = parts
            .iter()
            .map(|(sticker, _)| f32::from(sticker.y))
            .fold(foot, f32::min);
        let highest = parts.iter().map(|(_, own)| own.1).fold(0., f32::max);
        let least = |of: &dyn Fn(&Sticker, (f32, f32)) -> f32| {
            let main = parts.iter().filter(|(_, own)| own.1 >= highest * TALL);
            main.map(|(sticker, own)| of(sticker, *own)).fold(f32::MAX, f32::min)
        };
        let aside = least(&|sticker, _| f32::from(sticker.x)).max(0.);
        Some(Self {
            corner,
            asks: least(&|sticker, _| f32::from(sticker.room)),
            aside,
            reach: least(&|sticker, own| f32::from(sticker.x) - aside + own.0.min(own.1 * BROAD)).max(1.),
            high: foot - top,
            foot,
            over: (high - foot).max(0.),
        })
    }
}

/// How much of the end of a stage so `wide` the figure of a theme takes, of all that is on its head (`all`). `None` where it
/// has none there: of what is on a head only that is on a stage which hangs from the top.
pub(super) fn taken_on_stage(all: &[Sticker], wide: f32, cx: &App) -> Option<f32> {
    let hangs = all.iter().any(|sticker| sticker.at == Spot::TopEnd && sticker.y <= 0);
    let figure = Figure::of(Spot::TopEnd, all, NAMED, cx).filter(|_| hangs)?;
    (figure.asks <= wide).then_some(figure.aside + figure.reach)
}

/// How the figures are shown that there are.
struct Shown {
    /// The only one that is. `None` where there is room for all of them.
    only: Option<Spot>,
    /// How much larger they are than on a head.
    times: f32,
    /// How wide the head would be that has them so.
    wide: f32,
    /// How far over the end of a head the lowest of them ends, which is the foot of the cover.
    ground: f32,
}

impl Shown {
    /// How `figures` are in `room`: all of them where a head as wide as that has them all, and else the largest.
    fn of(figures: &[Figure], room: Area) -> Option<Self> {
        let most = |of: fn(&Figure) -> f32| figures.iter().map(of).fold(0., f32::max);
        let main = figures
            .iter()
            .max_by(|one, other| (one.reach * one.high).total_cmp(&(other.reach * other.high)))?;
        let asked = most(|figure| figure.asks);
        if room.wide() >= asked {
            let ground = figures.iter().map(|figure| figure.over).fold(main.over, f32::min);
            let high = most(|figure| figure.high + figure.over) - ground;
            let times = (room.wide() / asked).min(room.high() / high).min(LARGEST);
            return Some(Self {
                only: None,
                times,
                wide: room.wide() / times,
                ground,
            });
        }
        let times = (room.wide() / main.reach).min(room.high() / main.high);
        Some(Self {
            only: Some(main.corner),
            times: times.min(LARGEST),
            wide: main.asks,
            ground: main.over,
        })
    }

    /// `sticker` as a part of `figure`, on the ground of the cover. `None` where it isn't there.
    fn put(&self, sticker: &Sticker, figure: &Figure, cx: &App) -> Option<Sticker> {
        let is_there = self.only.is_none_or(|only| only == figure.corner) && f32::from(sticker.room) <= self.wide;
        let far = |far: f32| saturating_i16((far * self.times).round());
        let (_, high) = measured(sticker, cx);
        let from = (
            far(f32::from(sticker.x) - figure.aside),
            far(figure.foot - f32::from(sticker.y) - high + figure.over - self.ground),
        );
        is_there.then(|| Sticker {
            at: Spot::of((sticker.at.at().0, 2)),
            ..scaled(sticker, self.times, from)
        })
    }
}

/// Where a name is clear of what hangs from the top.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Clear {
    /// Where it is.
    Is,
    /// Farther down, from there on.
    From(f32),
    /// There is no room for it.
    Nowhere,
}

/// Where `name` is clear of what is `hung` from the top of a cover, which is `all` of it: under that, if most of it is on
/// something there.
pub(super) fn clear_of(hung: &[Sticker], name: Area, all: Area, cx: &App) -> Clear {
    /// How much of it has to be on something, and how far down it can end, as a share of the cover.
    const MOST: f32 = 0.5;
    const LOWEST: f32 = 0.8;
    /// The room between that and the name.
    const APART: f32 = 4.;
    let room = (all.wide(), all.high());
    let both = |(from, to): (f32, f32), (begins, ends): (f32, f32)| (to.min(ends) - from.max(begins)).max(0.);
    let behind: Vec<(f32, f32)> = hung
        .iter()
        .filter(|sticker| sticker.strength.get() >= PLAIN && sticker.moves != Moves::Passes)
        .filter_map(|sticker| {
            let own = measured(sticker, cx);
            let (x, y) = sticker.place(room, own);
            let across = both((name.x, name.right), (x, x + own.0));
            let over = across * both((name.y, name.bottom), (y, y + own.1));
            (over > 0. && sticker.has_room(room, own.1)).then_some((over, y + own.1))
        })
        .collect();
    let covered: f32 = behind.iter().map(|(over, _)| over).sum();
    let foot = behind.iter().map(|(_, foot)| *foot).fold(0., f32::max) + APART;
    if covered < (name.wide() * name.high() * MOST).max(1.) {
        Clear::Is
    } else if foot + name.high() <= all.high() * LOWEST {
        Clear::From(foot)
    } else {
        Clear::Nowhere
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing;
    use glint_model::style::{Motif, StickOn};
    use glint_model::wallpaper::Percent;
    use gpui_kit::TestAppContext;

    /// How high the heads are that these stand on.
    const HEAD: f32 = 180.;

    /// A cat at `at` on a head, so far in and down and so `high`, where the head has so much `room`.
    fn cat(at: Spot, (x, y): (i16, i16), high: u16, room: u16) -> Sticker {
        Sticker {
            on: StickOn::Head,
            at,
            x,
            y,
            size: high,
            room,
            ..Sticker::new(Motif::parse("art:cat-sitting").expect("a drawing"))
        }
    }

    /// The room under a name, `wide` and `high`.
    fn under(wide: f32, high: f32) -> Area {
        Area::new(0., 60., wide, 60. + high)
    }

    #[gpui_kit::test]
    fn a_figure_stands_at_the_foot_with_all_of_its_parts(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        cx.update(testing::init);
        cx.update(|cx| {
            let (body, head) = (
                cat(Spot::TopEnd, (-40, 32), 340, 400),
                cat(Spot::TopEnd, (0, -46), 170, 400),
            );
            let all = vec![body, head];
            for (wide, high) in [(200., 200.), (240., 500.), (850., 430.)] {
                let mut stuck = Stuck::on_head(all.clone(), HEAD, cx);
                assert!(stuck.has_figure() && stuck.take_hung().is_empty(), "it doesn't hang");
                let shown = stuck.under(under(wide, high), cx);
                let [body, head] = shown.as_slice() else {
                    panic!("both of them are there: {shown:?}");
                };
                assert_eq!((body.at, body.y, head.at), (Spot::BottomEnd, 0, Spot::BottomEnd));
                let times = f32::from(body.size) / 340.;
                assert!(
                    (f32::from(head.size) / 170. - times).abs() < 0.02,
                    "one is as large as the other"
                );
                // It is over the body as far as on the head, and there is room for all of it.
                let over = 340. + 32. - (170. - 46.);
                assert!((f32::from(head.y) - over * times).abs() <= 1.5, "{} at {times}", head.y);
                let top = f32::from(head.y) + measured(head, cx).1;
                assert!(top <= high + 1.5, "{top} in {high}");
                assert!(top > high - 4. || times > 0.5, "{times} in {wide} by {high}");
                assert!(shown.iter().all(|sticker| sticker.room == 0));
            }
        });
    }

    #[gpui_kit::test]
    fn a_narrow_cover_has_the_largest_figure_alone(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        cx.update(testing::init);
        cx.update(|cx| {
            let gate = cat(Spot::TopStart, (0, 0), 200, 490);
            let girl = cat(Spot::TopEnd, (120, -20), 280, 490);
            let wings = cat(Spot::Top, (0, 30), 84, 300);
            let flowers = cat(Spot::BottomStart, (0, 0), 60, 0);
            let shown = |all: &[&Sticker], wide: f32| {
                let all = all.iter().map(|sticker| (*sticker).clone()).collect();
                Stuck::on_head(all, HEAD, cx).under(under(wide, 400.), cx)
            };
            let all = [&gate, &wings, &girl, &flowers];
            let narrow = shown(&all, 220.);
            let [alone, at_foot] = narrow.as_slice() else {
                panic!("the girl and the flowers: {narrow:?}");
            };
            assert_eq!((alone.at, alone.x, alone.y), (Spot::BottomEnd, 0, 0), "at its side");
            assert_eq!((at_foot.at, at_foot.size), (Spot::BottomStart, 60), "as on every head");
            // Where a head has both, both are there, and as much larger as each other.
            let wide = shown(&all, 600.);
            let [first, second, _] = wide.as_slice() else {
                panic!("the gate, the girl and the flowers: {wide:?}");
            };
            assert_eq!((first.at, second.at), (Spot::BottomStart, Spot::BottomEnd));
            let times = [f32::from(first.size) / 200., f32::from(second.size) / 280.];
            assert!(times[0] > 1. && (times[0] - times[1]).abs() < 0.02, "{times:?}");
            assert_eq!((first.y, second.y), (0, 0), "what a head cuts off is on the ground");
            // What ends over the end of a head does so here.
            let lamp = Sticker {
                size: 150,
                ..gate.clone()
            };
            let with_lamp = shown(&[&lamp, &girl], 600.);
            let [lamp, girl] = with_lamp.as_slice() else {
                panic!("the lamp and the girl: {with_lamp:?}");
            };
            let over = f32::from(lamp.y) / (f32::from(lamp.size) / 150.);
            assert!((over - (HEAD - 150.)).abs() < 1.5 && girl.y == 0, "{over}");
            // With no figure there is room for the wings, however narrow it is.
            assert_eq!(shown(&[&wings, &flowers], 220.).len(), 2);
        });
    }

    #[gpui_kit::test]
    fn all_that_keeps_to_the_place_of_something_that_hangs_stays_with_it(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        cx.update(testing::init);
        cx.update(|cx| {
            let moon = cat(Spot::TopStart, (-20, -20), 220, 0);
            let friend = cat(Spot::TopStart, (110, 104), 46, 0);
            let low = cat(Spot::TopEnd, (20, 8), 60, 0);
            let figure = cat(Spot::Top, (0, -10), 240, 500);
            let all = vec![moon.clone(), low.clone(), friend.clone(), figure.clone()];
            let mut stuck = Stuck::on_head(all.clone(), HEAD, cx);
            assert_eq!(stuck.take_hung(), [moon.clone(), friend.clone()]);
            assert_eq!(stuck.all, [low.clone(), figure.clone()]);
            // On a stage nothing stands at the foot.
            let mut stuck = Stuck::on_head(all, f32::INFINITY, cx);
            assert_eq!(stuck.take_hung(), [moon, friend, figure]);
            assert_eq!(stuck.all, [low]);
        });
    }

    #[gpui_kit::test]
    fn a_name_is_under_what_hangs_where_it_would_be_on_that(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        cx.update(testing::init);
        cx.update(|cx| {
            let dial = cat(Spot::TopStart, (0, 0), 200, 0);
            let (across, _) = measured(&dial, cx);
            let name = |wide: f32| Area::new(10., 16., 10. + wide, 60.);
            let clear = |hung: &Sticker, wide: f32, high: f32| {
                let all = Area::new(0., 0., 400., high);
                clear_of(std::slice::from_ref(hung), name(wide), all, cx)
            };
            let Clear::From(top) = clear(&dial, across - 20., 400.) else {
                panic!("there is room under it");
            };
            assert!((200. ..=210.).contains(&top), "{top}");
            assert_eq!(clear(&dial, across - 20., 260.), Clear::Nowhere);
            assert_eq!(clear(&dial, across * 2.4, 400.), Clear::Is, "most of it is beside that");
            let faint = Sticker {
                strength: Percent::new(20),
                ..dial.clone()
            };
            let passing = Sticker {
                moves: Moves::Passes,
                ..dial
            };
            for one in [faint, passing] {
                assert_eq!(clear(&one, across - 20., 400.), Clear::Is);
            }
            assert_eq!(clear_of(&[], name(80.), Area::new(0., 0., 200., 300.), cx), Clear::Is);
        });
    }

    #[gpui_kit::test]
    fn a_figure_has_the_end_of_a_stage_that_has_room_for_it(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        cx.update(testing::init);
        cx.update(|cx| {
            let girl = cat(Spot::TopEnd, (100, 0), 240, 400);
            let (across, _) = measured(&girl, cx);
            let taken = taken_on_stage(std::slice::from_ref(&girl), 800., cx).expect("she is there");
            assert!((taken - 100. - across.min(240. * BROAD)).abs() < 0.5, "{taken}");
            assert_eq!(
                taken_on_stage(std::slice::from_ref(&girl), 380., cx),
                None,
                "she isn't on a narrow one"
            );
            let lamp = Sticker { size: 60, ..girl };
            assert_eq!(taken_on_stage(&[lamp], 800., cx), None);
        });
    }
}
