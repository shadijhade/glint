//! What drifts over a window as it is made by hand: a few kinds to begin with, and the arrow that says which way the
//! specks go and how fast.

use super::super::{Emitter, FadeCurve, Ink, Mote, Motif, Role, SpawnEdge, Speck, choice};
use crate::english;
use crate::num::{nearest_f32, nearest_f64, saturating_i16};
use crate::wallpaper::Percent;
use serde::{Deserialize, Serialize};

choice! {
    /// Specks to begin with.
    Start {
        /// Flakes that sink and sway.
        Snow "snow" english!("Snow"),
        /// Fine streaks, at a slant.
        // For translators: something that falls over the window: fine streaks of rain.
        Rain "rain" english!("Rain"),
        /// Petals that turn over as they fall.
        // For translators: something that falls over the window: the petals of a tree in blossom.
        Petals "petals" english!("Petals"),
        /// Sparks of a fire.
        // For translators: something that rises over the window: sparks of a fire.
        Embers "embers" english!("Embers"),
        /// Lights that come and go.
        // For translators: something that drifts over the window: fireflies in the night.
        Fireflies "fireflies" english!("Fireflies"),
        /// Rings that rise.
        // For translators: something that rises over the window: bubbles in water.
        Bubbles "bubbles" english!("Bubbles"),
        /// Fine dust in the light.
        // For translators: something that drifts over the window: fine dust in a beam of light.
        Dust "dust" english!("Dust in the light"),
        /// Stars that twinkle where they are.
        // For translators: something that is seen over the window: stars that twinkle.
        Twinkles "twinkles" english!("Twinkling stars"),
    } default Snow
}

impl Start {
    /// The specks.
    #[must_use]
    pub fn emitter(self) -> Emitter {
        let of = |speck: Speck| Emitter::new(Mote::Speck(speck));
        let role = |role: Role| std::iter::once(Ink::Of(role)).collect();
        let percent = Percent::new;
        match self {
            Self::Snow => Emitter {
                amount: percent(40),
                size: (2, 7),
                planes: 3,
                velocity: (6, 38),
                sway: (16, percent(30)),
                inks: role(Role::Text),
                ..of(Speck::Disk)
            },
            Self::Rain => Emitter {
                amount: percent(45),
                size: (10, 22),
                planes: 3,
                velocity: (-120, 900),
                spread: percent(12),
                inks: role(Role::Accent),
                ..of(Speck::Streak)
            },
            Self::Petals => Emitter {
                amount: percent(9),
                size: (12, 20),
                velocity: (26, 34),
                spread: percent(50),
                sway: (34, percent(25)),
                tumble: true,
                spin: 40,
                ..Emitter::new(Mote::Motif(Motif::Emoji("🌸".into())))
            },
            Self::Embers => Emitter {
                from: SpawnEdge::Bottom,
                amount: percent(22),
                size: (2, 5),
                velocity: (8, -70),
                spread: percent(60),
                sway: (18, percent(45)),
                life: FadeCurve::EmberRise,
                halo: true,
                inks: role(Role::Second),
                ..of(Speck::Disk)
            },
            Self::Fireflies => Emitter {
                from: SpawnEdge::Anywhere,
                amount: percent(10),
                size: (3, 6),
                velocity: (10, -6),
                spread: percent(100),
                sway: (40, percent(18)),
                life: FadeCurve::Pulse,
                halo: true,
                inks: role(Role::Accent),
                ..of(Speck::Disk)
            },
            Self::Bubbles => Emitter {
                from: SpawnEdge::Bottom,
                amount: percent(12),
                size: (6, 22),
                planes: 3,
                velocity: (0, -48),
                spread: percent(45),
                sway: (14, percent(35)),
                inks: role(Role::Accent),
                ..of(Speck::Ring)
            },
            Self::Dust => Emitter {
                from: SpawnEdge::Anywhere,
                amount: percent(30),
                size: (1, 3),
                planes: 4,
                velocity: (7, 3),
                spread: percent(90),
                sway: (22, percent(12)),
                inks: role(Role::Quiet),
                ..of(Speck::Disk)
            },
            Self::Twinkles => Emitter {
                from: SpawnEdge::Anywhere,
                amount: percent(18),
                size: (4, 10),
                planes: 1,
                velocity: (0, 0),
                life: FadeCurve::Twinkle,
                inks: role(Role::Text),
                ..of(Speck::Spark)
            },
        }
    }
}

/// How far down the window the arrows begin, over it, that say how each kind of specks goes: from 0 at its top to 1 at its
/// foot.
const BEGINS: f32 = 0.62;

/// Where the arrow of the kind `nth` of `count` begins, over the window: from 0 at the start and the top of it to 1 at its
/// end and its foot. They stand side by side.
#[must_use]
pub fn begins(nth: usize, count: usize) -> (f32, f32) {
    (nearest_f32((nearest_f64(nth) + 1.) / (nearest_f64(count) + 1.)), BEGINS)
}

/// Where the end of the arrow is that says how specks go: how far across and down, each from -1 to 1. Slow ones have
/// the more of the way for themselves, since that is what most are.
#[must_use]
pub fn tip((across, down): (i16, i16)) -> (f64, f64) {
    let (across, down) = (f64::from(across), f64::from(down));
    let fast = across.hypot(down);
    if fast < 1. {
        return (0., 0.);
    }
    let long = (fast / f64::from(Emitter::FASTEST)).sqrt().min(1.);
    (across / fast * long, down / fast * long)
}

/// How specks go where the end of the arrow is at `tip`: the way back from [`tip`]. Outside of the circle it is as fast
/// as they get.
#[must_use]
pub fn velocity((across, down): (f64, f64)) -> (i16, i16) {
    let long = across.hypot(down);
    if long < 0.005 {
        return (0, 0);
    }
    let fast = long.min(1.).powi(2) * f64::from(Emitter::FASTEST);
    let part = |part: f64| saturating_i16((part / long * fast).round());
    (part(across), part(down))
}

#[cfg(test)]
mod tests {
    use super::super::super::Emitters;
    use super::*;

    #[test]
    fn specks_to_begin_with_are_each_another_and_are_read_again_as_they_are_written() {
        let all: Vec<Emitter> = Start::ALL.iter().map(|start| start.emitter()).collect();
        for (nth, emitter) in all.iter().enumerate() {
            assert!(!all[..nth].contains(emitter), "{:?}", Start::ALL[nth]);
            assert!(
                emitter.asks() >= 20 && emitter.asks() <= 150,
                "{:?}: {}",
                Start::ALL[nth],
                emitter.asks()
            );
        }
        let written = serde_json::to_value(&all).unwrap();
        let read: Emitters = serde_json::from_value(written).unwrap();
        assert_eq!(read.to_vec(), all);
    }

    #[test]
    fn the_arrows_of_all_kinds_stand_side_by_side() {
        let across: Vec<f32> = (0..3).map(|nth| begins(nth, 3).0).collect();
        assert_eq!((across, begins(0, 1).0), (vec![0.25, 0.5, 0.75], 0.5));
    }

    #[test]
    fn the_arrow_says_how_specks_go_and_is_where_they_say() {
        assert_eq!((tip((0, 0)), velocity((0., 0.))), ((0., 0.), (0, 0)));
        for way in [
            (0, 40),
            (-120, 900),
            (6, -38),
            (2000, 0),
            (0, -2000),
            (1400, 1400),
            (1, 1),
        ] {
            let (across, down) = velocity(tip(way));
            assert!(
                (across - way.0).abs() <= 1 && (down - way.1).abs() <= 1,
                "{way:?}: {across}, {down}"
            );
        }
        // Farther out than the circle is as fast as they get, that way.
        assert_eq!(velocity((3., 0.)), (Emitter::FASTEST, 0));
        let (across, down) = tip((30, 40));
        assert!(
            across > 0. && down > across && across.hypot(down) < 0.2,
            "{across} {down}"
        );
    }
}
