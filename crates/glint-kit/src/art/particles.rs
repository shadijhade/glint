//! What a theme lets fall, rise or drift over a part of the window ([`Emitter`]): snow of its own, petals, sparks,
//! letters.
//!
//! Where a speck is follows from which one it is and from the time alone ([`fleck`]), so nothing is kept of any between
//! two frames, and a picture of a theme shows them where the window would. They go by the weather's clock: only while
//! their window is in front and Windows' animations are on. A window has at most
//! [`Emitters::MOST_SPECKS`](glint_model::style::Emitters::MOST_SPECKS) of them, and a part of it as many as its share of
//! a large window is.

use super::own::{self, Asked, Pose};
use super::{motif, weather};
use crate::theme;
use glint_model::num::{nearest_f32, saturating_u32, saturating_usize};
use glint_model::style::{Drawing, Emitter, Emitters, FadeCurve, Mote, Motif, SpawnEdge, Speck, StickOn, Weather};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, BorderStyle, Bounds, Corners, Hsla, PathBuilder, Pixels, Point, SharedString, Size, TextAlign,
    TextRun, TransformationMatrix, Window, canvas, div, font, point, px, quad, radians, size, transparent_black,
};
use std::f32::consts::TAU;
use std::time::Duration;

/// How many pixels a window has that shows all the specks an emitter asks for. A part of the window that is smaller has
/// as many fewer.
const WHOLE: f32 = 1_000_000.;

/// For how long a speck is there that is born in the room and goes nowhere, in seconds.
const STAYS: f32 = 8.;

/// How much of its life a speck that is born in the room takes to come, and how much to go.
const COMES: f32 = 0.1;
const GOES: f32 = 0.15;

/// How high the header is that specks come from, of the room they are in, and in pixels at the most.
const HEADER: (f32, f32) = (0.125, 140.);

/// One speck at one time.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Fleck {
    /// Where its middle is in its room.
    at: Point<f32>,
    /// How large it is, in pixels.
    size: f32,
    /// How much of its color it has, 0 to 1.
    strength: f32,
    /// How far it is turned, in radians, and how much of its width is seen (one that tumbles shows its edge).
    turn: f32,
    seen: f32,
    /// The way it goes: a pixel long, or nothing where it goes nowhere.
    way: Point<f32>,
    /// Which of its emitter's colors it has, and which of its letters it is: each 0 to 1.
    tint: f32,
    letter: f32,
}

/// From 0 at nothing to 1 at one, without a corner at either end.
fn eased(share: f32) -> f32 {
    let share = share.clamp(0., 1.);
    share * share * (3. - 2. * share)
}

/// How the specks of an emitter go: one of them, in its room.
struct Course {
    /// How fast it goes across and down, in pixels a second, and how fast that is in all.
    fast: (f32, f32),
    speed: f32,
    /// For how many seconds it is there before it is born again.
    life: f32,
    /// How far out of the room it is born where it comes into it, and how wide and high the room is with that round it.
    out: f32,
    wide: f32,
    high: f32,
}

impl Course {
    /// That of a speck of `emitter` that is `size` large and on a plane `far` away, in `room`. `of` gives it its
    /// numbers, each from 0 to 1.
    fn of(emitter: &Emitter, (size, far): (f32, f32), room: Size<f32>, of: impl Fn(u32) -> f32) -> Self {
        // Each a little faster or slower than the rest, and a little aside of their way.
        let spread = emitter.spread.share();
        let pace = (1. + spread * (of(1) - 0.5)) * far;
        let (up, along) = (spread * (of(2) - 0.5)).sin_cos();
        let turned = |x: f32, y: f32| ((x * along - y * up) * pace, (x * up + y * along) * pace);
        let (across, down) = (f32::from(emitter.velocity.0), f32::from(emitter.velocity.1));
        let out = size + f32::from(emitter.sway.0);
        let (wide, high) = (room.width + 2. * out, room.height + 2. * out);
        // It comes into the room from its side, whichever way it was said to go.
        let fast = match emitter.from {
            SpawnEdge::Top => turned(across, down.abs()),
            SpawnEdge::Bottom => turned(across, -down.abs()),
            SpawnEdge::Start => turned(across.abs(), down),
            SpawnEdge::End => turned(-across.abs(), down),
            SpawnEdge::Corners => turned(across.abs(), down.abs()),
            SpawnEdge::Anywhere | SpawnEdge::Header => turned(across, down),
        };
        let crossing = |long: f32, fast: f32| (fast.abs() > 1.).then(|| long / fast.abs());
        let speed = fast.0.hypot(fast.1);
        let life = match emitter.from {
            SpawnEdge::Top | SpawnEdge::Bottom => crossing(high, fast.1),
            SpawnEdge::Start | SpawnEdge::End => crossing(wide, fast.0),
            SpawnEdge::Corners => match (crossing(wide, fast.0), crossing(high, fast.1)) {
                (Some(one), Some(other)) => Some(one.min(other)),
                (one, other) => one.or(other),
            },
            // Until it has gone half of the room.
            SpawnEdge::Anywhere | SpawnEdge::Header => crossing(wide.hypot(high) / 2., speed),
        };
        Self {
            fast,
            speed,
            life: life.map_or_else(|| STAYS * (0.7 + 0.6 * of(3)), |life| life.clamp(1.5, 180.)),
            out,
            wide,
            high,
        }
    }

    /// Where a speck of `emitter` is in `room` once it has lived for `lived` seconds, and the way it goes: a pixel long,
    /// or nothing where it goes nowhere. `anew` gives it the numbers of this life.
    fn at(
        &self,
        emitter: &Emitter,
        room: Size<f32>,
        lived: f32,
        anew: impl Fn(u32) -> f32,
    ) -> (Point<f32>, Point<f32>) {
        let Self { out, wide, high, .. } = *self;
        let (place, other) = (anew(5), anew(6));
        let (at_start, at_top) = (anew(8) < 0.5, anew(9) < 0.5);
        let header = (room.height * HEADER.0).max(HEADER.1.min(room.height));
        let from = match emitter.from {
            SpawnEdge::Top => (place * wide - out, -out),
            SpawnEdge::Bottom => (place * wide - out, room.height + out),
            SpawnEdge::Start => (-out, other * high - out),
            SpawnEdge::End => (room.width + out, other * high - out),
            SpawnEdge::Corners => (
                if at_start { -out } else { room.width + out },
                if at_top { -out } else { room.height + out },
            ),
            SpawnEdge::Anywhere => (place * room.width, other * room.height),
            SpawnEdge::Header => (place * room.width, other * header),
        };
        // From a corner it goes into the room, whichever corner that is.
        let fast = match emitter.from {
            SpawnEdge::Corners => (
                if at_start { self.fast.0 } else { -self.fast.0 },
                if at_top { self.fast.1 } else { -self.fast.1 },
            ),
            _ => self.fast,
        };
        let (x, y) = (from.0 + fast.0 * lived, from.1 + fast.1 * lived);
        // What the wind takes out at one side comes in again at the other: no part of the room is left without any.
        let comes_in = |at: f32, long: f32| (at + out).rem_euclid(long) - out;
        let at = match emitter.from {
            SpawnEdge::Top | SpawnEdge::Bottom => point(comes_in(x, wide), y),
            SpawnEdge::Start | SpawnEdge::End => point(x, comes_in(y, high)),
            SpawnEdge::Anywhere | SpawnEdge::Header => point(comes_in(x, wide), comes_in(y, high)),
            SpawnEdge::Corners => point(x, y),
        };
        let way = if self.speed > 1. {
            point(fast.0 / self.speed, fast.1 / self.speed)
        } else {
            point(0., 0.)
        };
        (at, way)
    }
}

/// Speck `i` of `emitter`, which is the `nth` of its window, at `time` in a room of `room`. `mirrored`: in a window that
/// is read from the right, where everything goes the other way across.
fn fleck(emitter: &Emitter, nth: u32, i: u32, time: f32, room: Size<f32>, mirrored: bool) -> Fleck {
    let key = nth.wrapping_mul(7919).wrapping_add(i);
    let of = |thing: u32| weather::chance(key, thing);
    // What is farther away is smaller, slower and paler.
    let plane = u8::try_from(i % u32::from(emitter.planes.clamp(1, Emitter::PLANES))).unwrap_or(0);
    let far = emitter.far(plane);
    let (least, most) = (f32::from(emitter.size.0), f32::from(emitter.size.1));
    let size = (least + (most - least) * of(0)).max(1.) * far;
    let course = Course::of(emitter, (size, far), room, of);
    // It is born again and again, each time somewhere else.
    let lives = time.max(0.) / course.life + of(4);
    let (born, age) = (lives.floor(), lives.fract());
    let life = key.wrapping_add(saturating_u32(f64::from(born)).wrapping_mul(977));
    let (mut at, way) = course.at(emitter, room, age * course.life, |thing| weather::chance(life, thing));
    let reach = f32::from(emitter.sway.0);
    if reach > 0. {
        // To either side of its way, and across where it has none.
        let seconds = 9. - 7.5 * emitter.sway.1.share();
        let swing = reach * ((time / seconds + of(7)) * TAU).sin();
        let aside = if course.speed > 1. {
            point(-way.y, way.x)
        } else {
            point(1., 0.)
        };
        at = point(at.x + aside.x * swing, at.y + aside.y * swing);
    }
    let beat = |seconds: f32, from: f32| ((time / seconds + from) * TAU).sin();
    let curve = match emitter.life {
        FadeCurve::Endless => 1.,
        FadeCurve::FadeOut => 1. - age,
        FadeCurve::Twinkle => 0.5 + 0.5 * beat(1.2 + 2.4 * of(10), of(11)),
        FadeCurve::Pulse => 0.35 + 0.65 * beat(6. + 6. * of(10), of(11)).powi(2),
        FadeCurve::EmberRise => (1. - age) * (0.6 + 0.4 * beat(0.5 + of(10), of(11))),
    };
    // One that is born where it is seen comes and goes, and is not there all at once.
    let ends = if matches!(emitter.from, SpawnEdge::Anywhere | SpawnEdge::Header) {
        eased(age / COMES).min(eased((1. - age) / GOES))
    } else {
        1.
    };
    let turn = if emitter.spin == 0 {
        0.
    } else {
        f32::from(emitter.spin).to_radians() * time * (0.6 + 0.8 * of(12)) + of(13) * TAU
    };
    let seen = if emitter.tumble {
        0.2 + 0.8 * beat(2. + 2. * of(14), of(15)).abs()
    } else {
        1.
    };
    let flipped = if mirrored { -1. } else { 1. };
    Fleck {
        at: point(if mirrored { room.width - at.x } else { at.x }, at.y),
        size,
        strength: (curve * ends * far).clamp(0., 1.),
        turn: turn * flipped,
        seen,
        way: point(way.x * flipped, way.y),
        tint: of(16),
        letter: of(17),
    }
}

/// What the specks of an emitter are drawn as.
enum Drawn {
    /// A shape that needs no drawing.
    Speck(Speck),
    /// A sign, by the path of its file.
    Sign(SharedString),
    /// Something written: an emoji, or the letters of a few words, of which each speck is one.
    Written(Vec<SharedString>, bool),
    /// A drawing, which is as many times as wide as it is high as the number says: once in each of the emitter's colors.
    Picture(Drawing, f32, Vec<Asked>),
}

/// An emitter as it is drawn in the part of the window that is being made.
struct Shown {
    emitter: Emitter,
    /// Which of its window's it is, and how many specks it has in a large window.
    nth: u32,
    count: u16,
    tints: Vec<Hsla>,
    drawn: Drawn,
}

/// Which of `many` things the one is that `pick` (0 to 1) falls on.
fn picked(pick: f32, many: usize) -> usize {
    saturating_usize(f64::from(pick * nearest_f32(many))).min(many.saturating_sub(1))
}

impl Shown {
    /// `emitter`, the `nth` of its window, with `count` specks. `None` where it shows something that there is not.
    fn of(emitter: &Emitter, nth: u32, count: u16, cx: &App) -> Option<Self> {
        let tints: Vec<Hsla> = emitter.inks.iter().map(|ink| theme::ink(ink, cx)).collect();
        // What suits what they are on: white in the dark, and a shade of the window in the light.
        let tints = if tints.is_empty() {
            vec![weather::tints(Weather::Snow, cx)[0]]
        } else {
            tints
        };
        let high = px(f32::from(emitter.size.1));
        let drawn = match &emitter.draw {
            Mote::Speck(speck) => Drawn::Speck(*speck),
            Mote::Motif(Motif::Sign(name)) => {
                let sign = motif::sign_named(name)?;
                Drawn::Sign(super::path_for(&sign.path(), cx).unwrap_or_else(|| sign.path()))
            }
            Mote::Motif(Motif::Emoji(text)) => Drawn::Written(vec![text.to_string().into()], false),
            Mote::Motif(Motif::Words(words)) => {
                let letters = words.chars().filter(|letter| !letter.is_whitespace());
                let letters: Vec<SharedString> = letters.map(|letter| letter.to_string().into()).collect();
                if letters.is_empty() {
                    return None;
                }
                Drawn::Written(letters, true)
            }
            Mote::Motif(drawn @ (Motif::Art(_) | Motif::Own(_))) => {
                let drawing = motif::drawing(drawn, cx)?;
                let (wide, tall) = drawing.sides();
                let shape = f32::from(wide) / f32::from(tall.max(1));
                // Made once, as large as the largest of them is.
                let sides = (high * shape, high);
                let asked = |own: &Hsla| Asked::of(&drawing, sides, *own, None, Pose::UPRIGHT, cx);
                let pictures = tints.iter().map(asked).collect();
                Drawn::Picture(drawing, shape, pictures)
            }
        };
        Some(Self {
            emitter: emitter.clone(),
            nth,
            count,
            tints,
            drawn,
        })
    }

    /// How long it is until its specks are drawn again: what goes fast is drawn more often.
    fn pace(&self) -> Duration {
        let (across, down) = self.emitter.velocity;
        let fast = f32::from(across).hypot(f32::from(down)) + f32::from(self.emitter.spin.unsigned_abs()) / 4.;
        Duration::from_millis(if fast > 200. {
            33
        } else if fast > 30. {
            40
        } else {
            66
        })
    }

    /// How many specks it has in a room of `room`.
    fn many(&self, room: Size<f32>) -> u32 {
        let share = (room.width * room.height / WHOLE).min(1.);
        saturating_u32(f64::from((f32::from(self.count) * share).ceil()))
    }

    /// The color of `fleck`.
    fn color(&self, fleck: &Fleck) -> Hsla {
        let tint = self.tints[picked(fleck.tint, self.tints.len())];
        tint.opacity(fleck.strength)
    }

    /// Draws its specks at `time` in the room `bounds`. `mirrored`: for a window that is read from the right.
    fn paint(&self, bounds: Bounds<Pixels>, time: f32, mirrored: bool, window: &mut Window, cx: &mut App) {
        let room = bounds.size.map(f32::from);
        let origin = point(f32::from(bounds.origin.x), f32::from(bounds.origin.y));
        let flecks = (0..self.many(room)).map(|i| {
            let fleck = fleck(&self.emitter, self.nth, i, time, room, mirrored);
            Fleck {
                at: point(origin.x + fleck.at.x, origin.y + fleck.at.y),
                ..fleck
            }
        });
        let seen = flecks.filter(|fleck| fleck.strength >= 0.01);
        if matches!(self.drawn, Drawn::Speck(Speck::Streak)) {
            self.streaks(seen, window);
            return;
        }
        let face = font(theme::head_font(cx));
        for fleck in seen {
            let color = self.color(&fleck);
            if self.emitter.halo {
                weather::disk(fleck.at, fleck.size * 5., color.opacity(0.1), window);
                weather::disk(fleck.at, fleck.size * 2.6, color.opacity(0.2), window);
            }
            let drawn = match &self.drawn {
                Drawn::Speck(Speck::Disk | Speck::Streak) => {
                    weather::disk(fleck.at, fleck.size, color, window);
                    true
                }
                Drawn::Speck(Speck::Ring) => {
                    let wide = fleck.size;
                    let line = px((wide * 0.14).max(1.));
                    let none = transparent_black();
                    let ring = quad(
                        weather::round(fleck.at, wide),
                        px(wide / 2.),
                        none,
                        line,
                        color,
                        BorderStyle::Solid,
                    );
                    window.paint_quad(ring);
                    true
                }
                Drawn::Speck(Speck::Spark) => svg(&fleck, "glint/star".into(), Some(weather::STAR), color, window, cx),
                Drawn::Sign(path) => svg(&fleck, path.clone(), None, color, window, cx),
                Drawn::Written(letters, tinted) => {
                    let text = letters[picked(fleck.letter, letters.len())].clone();
                    let run = TextRun {
                        len: text.len(),
                        font: face.clone(),
                        // An emoji has its own colors, and as much of them as the speck has of its.
                        color: if *tinted { color } else { color.alpha(fleck.strength) },
                        background_color: None,
                        underline: None,
                        strikethrough: None,
                    };
                    let tall = px(fleck.size);
                    let shaped = window.text_system().shape_line(text, tall * 0.8, &[run], None);
                    let at = point(px(fleck.at.x) - shaped.width / 2., px(fleck.at.y) - tall / 2.);
                    window.with_element_opacity(Some(fleck.strength), |window| {
                        shaped.paint(at, tall, TextAlign::Left, None, window, cx).is_ok()
                    })
                }
                Drawn::Picture(drawing, shape, pictures) => {
                    let asked = pictures[picked(fleck.tint, pictures.len())];
                    let Some((picture, _)) = own::picture_soon(drawing, asked, cx) else {
                        return;
                    };
                    let sides = size(px(fleck.size * shape * fleck.seen), px(fleck.size));
                    let place = Bounds::centered_at(point(px(fleck.at.x), px(fleck.at.y)), sides);
                    window.with_element_opacity(Some(fleck.strength), |window| {
                        window
                            .paint_image_turned(bounds, place, Corners::default(), radians(fleck.turn), &picture)
                            .is_ok()
                    })
                }
            };
            // One that can't be drawn is as good as all of them.
            if !drawn {
                return;
            }
        }
    }

    /// Short lines along the way each goes: those that are about as plain are drawn together.
    fn streaks(&self, flecks: impl Iterator<Item = Fleck>, window: &mut Window) {
        /// How many steps of plainness there are.
        const STEPS: usize = 4;
        let groups = self.tints.len() * STEPS;
        let mut lines: Vec<Option<PathBuilder>> = (0..groups).map(|_| None).collect();
        let thick = px((f32::from(self.emitter.size.0) * 0.18).clamp(0.8, 3.));
        for fleck in flecks {
            let (tint, step) = (picked(fleck.tint, self.tints.len()), picked(fleck.strength, STEPS));
            let line = lines[tint * STEPS + step].get_or_insert_with(|| PathBuilder::stroke(thick));
            // One that goes nowhere stands on its end.
            let way = if fleck.way == point(0., 0.) {
                point(0., 1.)
            } else {
                fleck.way
            };
            let half = fleck.size / 2.;
            line.move_to(point(px(fleck.at.x - way.x * half), px(fleck.at.y - way.y * half)));
            line.line_to(point(px(fleck.at.x + way.x * half), px(fleck.at.y + way.y * half)));
        }
        for (group, line) in lines.into_iter().enumerate() {
            let Some(Ok(line)) = line.map(PathBuilder::build) else {
                continue;
            };
            let strength = (nearest_f32(group % STEPS) + 0.5) / nearest_f32(STEPS);
            window.paint_path(line, self.tints[group / STEPS].opacity(strength));
        }
    }
}

/// Draws `fleck` as the picture at `path`, or as `data` that is kept by that name, in `color`. Says whether it could.
fn svg(fleck: &Fleck, path: SharedString, data: Option<&[u8]>, color: Hsla, window: &mut Window, cx: &App) -> bool {
    // In whole sizes alone: each is a picture of its own on the graphics card.
    let bounds = weather::round(fleck.at, fleck.size.round().max(1.));
    let (there, back) = (
        bounds.center().scale(window.scale_factor()),
        bounds.center().scale(-window.scale_factor()),
    );
    let turned = TransformationMatrix::unit()
        .translate(there)
        .rotate(radians(fleck.turn))
        .scale(size(fleck.seen, 1.))
        .translate(back);
    window.paint_svg(bounds, path, data, turned, color, cx).is_ok()
}

/// Whether an emitter that is on `on` is drawn with what is on `layer`. One that goes out of a head is on that as well.
fn is_on(on: StickOn, layer: StickOn) -> bool {
    on == layer || on == StickOn::Breakout && layer == StickOn::Head
}

/// The specks of those of `all` that are on `layer`, over all of the box this is put in, in the colors of the part of the
/// window that is being made. They let the pointer through. `None` where there are none in the mode the window is in:
/// then nothing is made, and nothing is drawn again and again.
#[must_use]
pub fn emitters(all: &Emitters, layer: StickOn, cx: &App) -> Option<AnyElement> {
    if all.is_empty() {
        return None;
    }
    let counts = all.counts(theme::mode_is_dark(cx));
    let numbered = (0_u32..).zip(all.iter().zip(counts));
    let on = numbered.filter(|(_, (emitter, count))| *count > 0 && is_on(emitter.on, layer));
    let shown: Vec<Shown> = on
        .filter_map(|(nth, (emitter, count))| Shown::of(emitter, nth, count, cx))
        .collect();
    let pace = shown.iter().map(Shown::pace).min()?;
    let mirrored = crate::i18n::is_rtl();
    let paint = move |bounds: Bounds<Pixels>, (): (), window: &mut Window, cx: &mut App| {
        let time = weather::goes_on(pace, window, cx);
        for one in &shown {
            one.paint(bounds, time, mirrored, window, cx);
        }
    };
    let layer = div().absolute().inset_0();
    Some(layer.child(canvas(|_, _, _| (), paint).size_full()).into_any_element())
}

#[cfg(test)]
mod tests {
    use super::*;
    use glint_model::wallpaper::Percent;

    const ROOM: Size<f32> = Size {
        width: 1200.,
        height: 800.,
    };

    fn emitter(change: impl FnOnce(&mut Emitter)) -> Emitter {
        let mut emitter = Emitter::new(Mote::Speck(Speck::Disk));
        change(&mut emitter);
        emitter
    }

    #[test]
    fn every_speck_is_in_its_room_or_just_out_of_it_whatever_it_comes_from() {
        for from in SpawnEdge::ALL {
            let emitter = emitter(|emitter| {
                emitter.from = *from;
                emitter.velocity = (30, 80);
                emitter.sway = (20, Percent::new(50));
                emitter.spin = 90;
                emitter.tumble = true;
            });
            for time in [0., 3.7, 60.3, 5000.] {
                for i in 0..200 {
                    let one = fleck(&emitter, 2, i, time, ROOM, false);
                    assert!(
                        (-60. ..=1260.).contains(&one.at.x),
                        "{from:?} {i} at {time}: {}",
                        one.at.x
                    );
                    assert!(
                        (-60. ..=860.).contains(&one.at.y),
                        "{from:?} {i} at {time}: {}",
                        one.at.y
                    );
                    assert!((0. ..=1.).contains(&one.strength) && (0. ..=1.).contains(&one.seen));
                    assert!(one.size >= 1. && one.size <= 6.);
                    assert_eq!(
                        one,
                        fleck(&emitter, 2, i, time, ROOM, false),
                        "the same at the same time"
                    );
                }
            }
        }
    }

    #[test]
    fn a_speck_comes_from_its_side_and_goes_the_way_it_is_said_to() {
        let falling = emitter(|emitter| emitter.velocity = (0, 100));
        let (first, later) = (
            fleck(&falling, 0, 7, 10., ROOM, false),
            fleck(&falling, 0, 7, 10.1, ROOM, false),
        );
        assert!(
            later.at.y > first.at.y || later.at.y < 0.,
            "it falls: {first:?} then {later:?}"
        );
        // From the foot it rises, though it was said to go down.
        let rising = emitter(|emitter| {
            emitter.from = SpawnEdge::Bottom;
            emitter.velocity = (0, 100);
            emitter.spread = Percent::NONE;
        });
        assert!(fleck(&rising, 0, 3, 5., ROOM, false).way.y < 0.);
        // Where reading goes from the right, what goes across goes the other way.
        let across = emitter(|emitter| {
            emitter.from = SpawnEdge::Start;
            emitter.velocity = (100, 0);
            emitter.spread = Percent::NONE;
        });
        let (here, there) = (
            fleck(&across, 0, 3, 5., ROOM, false),
            fleck(&across, 0, 3, 5., ROOM, true),
        );
        assert!(here.way.x > 0. && there.way.x < 0.);
        assert!((here.at.x + there.at.x - ROOM.width).abs() < 0.01);
        // One that burns out is paler the longer it has been there, and one that is born in the room comes into it.
        let embers = emitter(|emitter| {
            emitter.from = SpawnEdge::Anywhere;
            emitter.life = FadeCurve::FadeOut;
            emitter.velocity = (0, 0);
            emitter.planes = 1;
        });
        let strengths: Vec<f32> = (0..400)
            .map(|i| fleck(&embers, 0, i, 20., ROOM, false).strength)
            .collect();
        assert!(strengths.iter().any(|strength| *strength < 0.2) && strengths.iter().any(|strength| *strength > 0.6));
    }

    #[test]
    fn a_part_of_the_window_has_its_share_of_the_specks() {
        let shown = |count| Shown {
            emitter: emitter(|_| {}),
            nth: 0,
            count,
            tints: vec![gpui_kit::white()],
            drawn: Drawn::Speck(Speck::Disk),
        };
        assert_eq!(shown(150).many(ROOM), 144);
        assert_eq!(shown(150).many(size(2000., 1500.)), 150, "never more than it asks for");
        assert_eq!(shown(150).many(size(1200., 100.)), 18);
        assert_eq!(shown(150).many(size(0., 100.)), 0);
        assert_eq!(
            (picked(0., 4), picked(0.99, 4), picked(1., 4), picked(0.5, 1)),
            (0, 3, 3, 0)
        );
        assert!(is_on(StickOn::Breakout, StickOn::Head) && !is_on(StickOn::Head, StickOn::Breakout));
    }
}
