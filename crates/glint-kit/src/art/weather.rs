//! What moves in the air behind the window's parts ([`Weather`]): snow, rain, petals, sparks. The stickers that move go by the
//! same clock.
//!
//! Where each flake is follows from its number and the time alone, so nothing is kept of any, and the same weather goes on
//! under a part of the window that is seen through: whoever draws it there draws the same flakes, in the same places of the
//! window. It moves only while its window is in front and Windows' animations are on; else it stands still where it is. A
//! picture of a window has a [`Clock`](super::Clock) of its own.

use super::small;
use crate::theme;
use glint_model::num::{nearest_f32, saturating_u32};
use glint_model::style::{Color, Ink, Role, Sky, Weather};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, BorderStyle, Bounds, Hsla, PathBuilder, Pixels, Point, SharedString, Size, TextAlign, TextRun,
    TransformationMatrix, Window, WindowId, canvas, div, fill, font, point, px, quad, radians, size,
};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::f32::consts::TAU;
use std::time::{Duration, Instant};

/// A petal, notched where it was on its flower.
const PETAL: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M12 2C17 5 20 11 17 17C15.5 20.5 13.5 21 12 18.6C10.5 21 8.5 20.5 7 17C4 11 7 5 12 2Z"/></svg>"#;
/// A leaf on its stem.
const LEAF: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M12 1.5C17.8 6 19.6 12.4 15.2 18L12.6 19.4V23H11.4V19.4L8.8 18C4.4 12.4 6.2 6 12 1.5Z"/></svg>"#;
/// A star with four points.
pub(super) const STAR: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M12 1.5L13.7 10.3L22.5 12L13.7 13.7L12 22.5L10.3 13.7L1.5 12L10.3 10.3Z"/></svg>"#;
/// What falls as code.
const LETTERS: &[char] = &[
    '0', '1', '2', '3', '4', '5', '6', '7', '8', '9', 'A', 'B', 'C', 'D', 'E', 'F', '<', '>', '/', '{', '}', '=', '+',
    '*', ';', ':',
];
/// The room a letter has.
const LETTER: Size<f32> = Size {
    width: 15.,
    height: 17.,
};
/// How many flakes there are at the most, however large the window is.
const MOST: u32 = 900;
/// A pause longer than this between two frames wasn't spent moving: it doesn't leap.
const LONGEST_STEP: f32 = 0.2;

thread_local! {
    /// When the weather last moved, and for how long it has moved in all.
    static CLOCK: Cell<(Option<Instant>, f32)> = const { Cell::new((None, 0.)) };
    /// The windows that wait for its next step, and when that is.
    static WAITING: RefCell<HashMap<WindowId, Instant>> = RefCell::default();
}

/// The weather of `sky` over all of the box this is put in, `share` (0 to 1) as strong as it was chosen to be. `None` where
/// there is none.
pub fn weather(sky: Sky, share: f32, cx: &App) -> Option<AnyElement> {
    if sky.is_none() || share <= 0. {
        return None;
    }
    let tints = tints(sky.weather, cx);
    let paint = move |_: Bounds<Pixels>, (): (), window: &mut Window, cx: &mut App| {
        // Where a flake is is a place in the window, whatever part of it this is.
        let air = Air {
            room: window.viewport_size().map(f32::from),
            time: goes_on(pace(sky.weather), window, cx),
            amount: sky.strength.share(),
        };
        let drawn = Drawn { tints, share };
        match sky.weather {
            Weather::None => {}
            Weather::Rain => drawn.rain(&air, window),
            Weather::Code => drawn.code(&air, window, cx),
            kind => drawn.flakes(kind, &air, window, cx),
        }
    };
    let layer = div().absolute().inset_0();
    Some(layer.child(canvas(|_, _, _| (), paint).size_full()).into_any_element())
}

/// What time it is for all that moves in the window that is being drawn, in seconds, and has that window drawn again after a
/// `pause`: while it is in front and Windows' animations are on.
pub(super) fn goes_on(pause: Duration, window: &Window, cx: &App) -> f32 {
    let clock = small::clock();
    let runs = clock.map_or_else(|| window.is_window_active(), |clock| clock.runs);
    let still = cx.reduce_motion() || !runs;
    let time = clock.map_or_else(|| passed(Instant::now(), still), |clock| clock.passed);
    if !still {
        step_after(pause, window, cx);
    }
    time
}

/// What time it was when something in the window that is being drawn moved last.
pub(super) fn time() -> f32 {
    small::clock().map_or_else(|| CLOCK.get().1, |clock| clock.passed)
}

/// For how long the weather has moved, in seconds, at `now`. `still`: it doesn't since it was last asked.
fn passed(now: Instant, still: bool) -> f32 {
    let (last, time) = CLOCK.get();
    if still {
        CLOCK.set((None, time));
        return time;
    }
    let step = last.map_or(0., |last| now.saturating_duration_since(last).as_secs_f32());
    let time = time + if step > LONGEST_STEP { 0. } else { step };
    CLOCK.set((Some(now), time));
    time
}

/// How long one step of it is: what goes faster has more of them.
const fn pace(weather: Weather) -> Duration {
    Duration::from_millis(match weather {
        Weather::Rain => 33,
        Weather::Code => 66,
        Weather::Stars => 90,
        Weather::Fireflies => 50,
        _ => 40,
    })
}

/// Has `window` drawn again after a `pause`. All that moves in it waits for the same step: the one that is soonest.
fn step_after(pause: Duration, window: &Window, cx: &App) {
    let handle = window.window_handle();
    let id = handle.window_id();
    let due = Instant::now() + pause;
    let is_soonest = WAITING.with_borrow_mut(|waiting| {
        let is_soonest = waiting.get(&id).is_none_or(|other| due < *other);
        if is_soonest {
            waiting.insert(id, due);
        }
        is_soonest
    });
    if !is_soonest {
        return;
    }
    cx.spawn(async move |cx| {
        cx.background_executor().timer(pause).await;
        let is_next = WAITING.with_borrow_mut(|waiting| {
            let is_next = waiting.get(&id) == Some(&due);
            if is_next {
                waiting.remove(&id);
            }
            is_next
        });
        // A window that was closed since has nothing that moves.
        if is_next {
            let _closed = handle.update(cx, |_, window, _| window.refresh());
        }
    })
    .detach();
}

/// The colors its flakes have, on the part of the window that is being drawn.
pub fn tints(weather: Weather, cx: &App) -> [Hsla; 3] {
    let t = theme::tokens(cx);
    let of = |role: Role| theme::ink(Ink::Of(role), cx);
    let lighter = |color: Hsla, share: f64| theme::of_color(theme::as_color(color).toward(Color::WHITE, share));
    if let Some(chosen) = theme::sky_color(cx).map(theme::of_color) {
        return [chosen, lighter(chosen, 0.3), lighter(chosen, 0.55)];
    }
    match weather {
        // White is seen on what is dark. In the light it is a shade of the sky instead.
        Weather::Snow | Weather::Rain | Weather::Stars if t.dark => [t.foreground; 3],
        Weather::None | Weather::Snow | Weather::Rain | Weather::Stars => {
            [theme::of_color(theme::as_color(t.chrome).toward(theme::as_color(t.primary), 0.62)); 3]
        }
        Weather::Petals => [
            of(Role::Pink),
            lighter(of(Role::Pink), 0.35),
            lighter(of(Role::Pink), 0.6),
        ],
        Weather::Leaves => [of(Role::Orange), of(Role::Red), of(Role::Yellow)],
        Weather::Fireflies => [of(Role::Yellow), lighter(of(Role::Yellow), 0.3), of(Role::Yellow)],
        Weather::Bubbles => [t.primary, lighter(t.primary, 0.3), of(Role::Second)],
        Weather::Embers => [of(Role::Orange), of(Role::Yellow), of(Role::Red)],
        Weather::Code => [t.primary, lighter(t.primary, 0.55), t.primary],
    }
}

/// The room there is and the time that has passed: what a flake's place follows from.
struct Air {
    room: Size<f32>,
    time: f32,
    /// How much weather there is, 0 to 1.
    amount: f32,
}

/// One of the many.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Flake {
    at: Point<f32>,
    size: f32,
    /// How much of its color it has.
    strength: f32,
    /// How far it is turned, in radians, and how much of its width is seen (a petal tumbles).
    turn: f32,
    seen: f32,
    tint: usize,
}

/// A number from 0 to 1 that belongs to the `of`th thing about flake `i`: always the same one.
pub(super) fn chance(i: u32, of: u32) -> f32 {
    let mut mixed = i.wrapping_mul(0x9E37_79B9) ^ of.wrapping_add(1).wrapping_mul(0x85EB_CA6B);
    mixed ^= mixed >> 16;
    mixed = mixed.wrapping_mul(0x7FEB_352D);
    mixed ^= mixed >> 15;
    mixed = mixed.wrapping_mul(0x846C_A68B);
    mixed ^= mixed >> 16;
    nearest_f32(mixed >> 8) / nearest_f32(1_u32 << 24)
}

impl Air {
    /// How many there are, where a room of a million pixels has `usual` of them.
    fn many(&self, usual: f32) -> u32 {
        let area = self.room.width * self.room.height / 1_000_000.;
        saturating_u32(f64::from((area * usual * (0.3 + 1.4 * self.amount)).round())).min(MOST)
    }

    /// How far down something is that falls `speed` pixels a second, over and over from above the room to under it, `over`
    /// pixels further than it is high. `from` (0 to 1) is where it began.
    fn fallen(&self, from: f32, speed: f32, over: f32) -> f32 {
        let way = self.room.height + 2. * over;
        (from * way + self.time * speed).rem_euclid(way) - over
    }

    /// Goes from -1 to 1 and back, once in `seconds`, beginning at `from` (0 to 1).
    fn sway(&self, from: f32, seconds: f32) -> f32 {
        ((self.time / seconds + from) * TAU).sin()
    }

    /// Flake `i` of a `weather`.
    fn flake(&self, weather: Weather, i: u32) -> Flake {
        let of = |thing| chance(i, thing);
        // Three depths: what is further back is smaller, slower and paler.
        let near = nearest_f32(i % 3) / 2.;
        let (across, down) = (of(0) * self.room.width, of(1) * self.room.height);
        let plain = Flake {
            at: point(across, down),
            size: 3.,
            strength: 1.,
            turn: 0.,
            seen: 1.,
            tint: usize::from(of(5) > 0.45) + usize::from(of(5) > 0.8),
        };
        match weather {
            Weather::Snow => Flake {
                at: point(
                    across + 16. * self.sway(of(2), 6. + 5. * of(3)),
                    self.fallen(of(1), 20. + 30. * near + 10. * of(4), 20.),
                ),
                size: 2.2 + 3. * near + of(6),
                strength: 0.35 + 0.45 * near,
                ..plain
            },
            Weather::Petals | Weather::Leaves => {
                // The wind takes them along, and they come in again on the other side.
                let blown = across + 34. * self.sway(of(2), 5. + 4. * of(3)) + self.time * (9. + 14. * near);
                Flake {
                    at: point(
                        blown.rem_euclid(self.room.width + 60.) - 30.,
                        self.fallen(of(1), 26. + 26. * near + 12. * of(4), 30.),
                    ),
                    size: if weather == Weather::Leaves { 13. } else { 9. } + 5. * near,
                    strength: 0.45 + 0.4 * near,
                    turn: self.time * (0.5 + of(4)) + of(2) * TAU + 0.7 * self.sway(of(6), 4.),
                    seen: 0.25 + 0.75 * self.sway(of(7), 2.6 + 2. * of(3)).abs(),
                    ..plain
                }
            }
            Weather::Fireflies => Flake {
                at: point(
                    across + 60. * self.sway(of(2), 13. + 9. * of(3)),
                    down + 44. * self.sway(of(4), 9. + 8. * of(6)),
                ),
                size: 3. + 1.4 * near,
                // Each glows up and goes out in its own time.
                strength: self.sway(of(7), 3. + 4. * of(3)).max(0.).powi(2),
                ..plain
            },
            Weather::Bubbles => Flake {
                at: point(
                    across + 12. * self.sway(of(2), 4. + 3. * of(3)),
                    self.room.height - self.fallen(of(1), 22. + 26. * near + 14. * of(4), 40.),
                ),
                size: 5. + 11. * near + 9. * of(6),
                strength: 0.3 + 0.3 * near,
                ..plain
            },
            Weather::Embers => {
                let rising = self.room.height - self.fallen(of(1), 34. + 46. * near + 26. * of(4), 20.);
                // They go out on their way up.
                let left = (rising / self.room.height.max(1.)).clamp(0., 1.);
                let flicker = 0.55 + 0.35 * self.sway(of(7), 0.7 + of(6));
                Flake {
                    at: point(across + 18. * self.sway(of(2), 3. + 3. * of(3)), rising),
                    size: 1.8 + 1.8 * near,
                    strength: left * flicker,
                    ..plain
                }
            }
            Weather::Stars => Flake {
                // Every ninth is a large one.
                size: if i.is_multiple_of(9) {
                    9. + 5. * of(6)
                } else {
                    1.4 + 1.4 * of(6)
                },
                strength: 0.5 + 0.35 * self.sway(of(7), 3. + 6. * of(3)),
                ..plain
            },
            Weather::None | Weather::Rain | Weather::Code => plain,
        }
    }
}

/// How the weather is drawn.
#[derive(Clone, Copy)]
struct Drawn {
    tints: [Hsla; 3],
    share: f32,
}

impl Drawn {
    fn color(self, tint: usize, strength: f32) -> Hsla {
        self.tints[tint.min(2)].opacity((strength * self.share).clamp(0., 1.))
    }

    /// What is a picture or a disk each.
    fn flakes(self, weather: Weather, air: &Air, window: &mut Window, cx: &App) {
        let usual = match weather {
            Weather::Snow => 110.,
            Weather::Petals | Weather::Leaves => 34.,
            Weather::Fireflies => 30.,
            Weather::Bubbles => 32.,
            Weather::Embers => 80.,
            _ => 120.,
        };
        for i in 0..air.many(usual) {
            let flake = air.flake(weather, i);
            let color = self.color(flake.tint, flake.strength);
            if color.a < 0.01 {
                continue;
            }
            let shape = match weather {
                Weather::Petals => Some(("glint/petal", PETAL)),
                Weather::Leaves => Some(("glint/leaf", LEAF)),
                Weather::Stars if flake.size > 5. => Some(("glint/star", STAR)),
                _ => None,
            };
            match shape {
                // One that can't be drawn is as good as all of them.
                Some((name, svg)) => {
                    if !picture(&flake, (name, svg), color, window, cx) {
                        return;
                    }
                }
                None if weather == Weather::Bubbles => bubble(&flake, color, window),
                None => {
                    // What glows has light round it.
                    if matches!(weather, Weather::Fireflies | Weather::Embers) {
                        disk(flake.at, flake.size * 5., color.opacity(0.1), window);
                        disk(flake.at, flake.size * 2.6, color.opacity(0.2), window);
                    }
                    disk(flake.at, flake.size, color, window);
                }
            }
        }
        if weather == Weather::Stars {
            self.shooting_star(air, window);
        }
    }

    /// Now and then one falls.
    fn shooting_star(self, air: &Air, window: &mut Window) {
        const EVERY: f32 = 11.;
        const FALLS_FOR: f32 = 0.9;
        const PARTS: u32 = 14;
        let turn = saturating_u32(f64::from((air.time / EVERY).floor()));
        let along = air.time.rem_euclid(EVERY) / FALLS_FOR;
        if along >= 1. {
            return;
        }
        let from = point(
            chance(turn, 0) * air.room.width * 0.8,
            chance(turn, 1) * air.room.height * 0.4,
        );
        for part in 0..PARTS {
            let behind = nearest_f32(part) / nearest_f32(PARTS);
            let way = (along - 0.22 * behind).max(0.);
            let color = self.color(0, (1. - behind) * (1. - along));
            let at = point(from.x + 320. * way, from.y + 130. * way);
            disk(at, 2.8 - 2.2 * behind, color, window);
        }
    }

    /// Lines, a little aslant.
    fn rain(self, air: &Air, window: &mut Window) {
        const SLANT: f32 = 0.16;
        let wide = air.room.width + SLANT * air.room.height;
        for depth in 0..3_u32 {
            let near = nearest_f32(depth) / 2.;
            let mut lines = PathBuilder::stroke(px(0.8 + 0.5 * near));
            for i in (depth..air.many(150.)).step_by(3) {
                let long = 9. + 11. * near + 5. * chance(i, 2);
                let down = air.fallen(chance(i, 1), 420. + 420. * near + 90. * chance(i, 3), 30.);
                let across = chance(i, 0) * wide - SLANT * down;
                lines.move_to(point(px(across), px(down)));
                lines.line_to(point(px(across - long * SLANT), px(down + long)));
            }
            if let Ok(lines) = lines.build() {
                window.paint_path(lines, self.color(0, 0.16 + 0.24 * near));
            }
        }
    }

    /// Letters that fall in columns, the lowest of each the brightest.
    fn code(self, air: &Air, window: &mut Window, cx: &mut App) {
        let count = |room: f32, letter: f32| saturating_u32(f64::from((room / letter).ceil()));
        let columns = count(air.room.width, LETTER.width);
        let lines = count(air.room.height, LETTER.height);
        let face = font(theme::mono_font(cx));
        for column in (0..columns).filter(|column| chance(*column, 0) < 0.95 * air.amount) {
            let long = 7. + 12. * chance(column, 1);
            let speed = 60. + 110. * chance(column, 3);
            let head = air.fallen(chance(column, 2), speed, long * LETTER.height) / LETTER.height;
            for line in 0..lines {
                let behind = head - nearest_f32(line);
                if behind < 0. || behind > long {
                    continue;
                }
                // Each letter turns to another now and then.
                let beat = saturating_u32(f64::from(air.time * 0.7 + 5. * chance(column, line + 9)));
                let color = if behind < 1. {
                    self.color(1, 0.8)
                } else {
                    self.color(0, 0.5 * (1. - behind / long))
                };
                let at = point(
                    px(nearest_f32(column) * LETTER.width),
                    px(nearest_f32(line) * LETTER.height),
                );
                let text = letter(chance(column.wrapping_mul(61) ^ line, beat.wrapping_add(40)));
                let run = TextRun {
                    len: text.len(),
                    font: face.clone(),
                    color,
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };
                let shaped = window.text_system().shape_line(text, px(13.), &[run], None);
                if shaped
                    .paint(at, px(LETTER.height), TextAlign::Left, None, window, cx)
                    .is_err()
                {
                    return;
                }
            }
        }
    }
}

/// The letter that `pick` (0 to 1) falls on.
fn letter(pick: f32) -> SharedString {
    let at = saturating_u32(f64::from((pick * nearest_f32(LETTERS.len())).floor()));
    let letter = usize::try_from(at).ok().and_then(|at| LETTERS.get(at));
    SharedString::from(letter.copied().unwrap_or('0').to_string())
}

/// The square `side` pixels wide round `at`.
pub(super) fn round(at: Point<f32>, side: f32) -> Bounds<Pixels> {
    let half = side / 2.;
    Bounds::new(point(px(at.x - half), px(at.y - half)), size(px(side), px(side)))
}

/// A disk `wide` pixels across.
pub(super) fn disk(at: Point<f32>, wide: f32, color: Hsla, window: &mut Window) {
    window.paint_quad(fill(round(at, wide), color).corner_radii(px(wide / 2.)));
}

/// A ring with a glint on it.
fn bubble(flake: &Flake, color: Hsla, window: &mut Window) {
    let wide = flake.size;
    let ring = quad(
        round(flake.at, wide),
        px(wide / 2.),
        color.opacity(0.16),
        px(1.),
        color,
        BorderStyle::Solid,
    );
    window.paint_quad(ring);
    let glint = point(flake.at.x - wide * 0.2, flake.at.y - wide * 0.2);
    disk(glint, wide * 0.2, color, window);
}

/// Draws `flake` as the picture `svg`, which is kept by its name. Says whether it could.
fn picture(flake: &Flake, (name, svg): (&'static str, &[u8]), color: Hsla, window: &mut Window, cx: &App) -> bool {
    // In a few sizes alone: each is a picture of its own on the graphics card.
    let bounds = round(flake.at, flake.size.round());
    let (there, back) = (
        bounds.center().scale(window.scale_factor()),
        bounds.center().scale(-window.scale_factor()),
    );
    let turned = TransformationMatrix::unit()
        .translate(there)
        .rotate(radians(flake.turn))
        .scale(size(flake.seen, 1.))
        .translate(back);
    window
        .paint_svg(bounds, name.into(), Some(svg), turned, color, cx)
        .is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    const AIR: Air = Air {
        room: Size {
            width: 1200.,
            height: 800.,
        },
        time: 0.,
        amount: 0.5,
    };

    #[test]
    fn every_flake_is_somewhere_in_the_room_or_just_out_of_it() {
        for weather in Weather::ALL {
            for time in [0., 3.7, 1000.] {
                let air = Air { time, ..AIR };
                for i in 0..200 {
                    let flake = air.flake(*weather, i);
                    let (across, down) = (flake.at.x, flake.at.y);
                    assert!((-70. ..=1270.).contains(&across), "{weather:?} {i}: {across}");
                    assert!((-50. ..=850.).contains(&down), "{weather:?} {i}: {down}");
                    assert!(
                        (0. ..=1.).contains(&flake.strength),
                        "{weather:?} {i}: {}",
                        flake.strength
                    );
                    assert!((0. ..=1.).contains(&flake.seen) && flake.size > 0. && flake.tint < 3);
                    assert_eq!(flake, air.flake(*weather, i), "the same at the same time");
                }
            }
        }
    }

    #[test]
    fn there_is_more_of_it_the_stronger_it_is_and_never_too_much() {
        let many = |amount, wide| {
            let room = size(wide, 800.);
            Air { room, amount, ..AIR }.many(110.)
        };
        assert!(many(0.1, 1200.) < many(0.5, 1200.) && many(0.5, 1200.) < many(1., 1200.));
        assert_eq!(many(1., 90_000.), MOST);
        assert_eq!(many(1., 0.), 0);
    }

    #[test]
    fn it_stands_still_while_nobody_looks_and_goes_on_from_there() {
        CLOCK.set((None, 0.));
        let start = Instant::now();
        let at = |millis| start + Duration::from_millis(millis);
        assert!(passed(at(0), false).abs() < 1e-6);
        assert!((passed(at(100), false) - 0.1).abs() < 1e-4);
        assert!((passed(at(150), true) - 0.1).abs() < 1e-4);
        assert!((passed(at(90_000), false) - 0.1).abs() < 1e-4, "it doesn't leap");
        assert!((passed(at(90_100), false) - 0.2).abs() < 1e-4);
    }
}
