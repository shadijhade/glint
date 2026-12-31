//! The day of a look as it is made by hand: what its times of day are to begin with, and one more, one less, or one at
//! another time.

use super::super::make::oklch::Oklch;
use super::super::{Color, CycleStop, DayCycle, Fill, Palette, Style};
use crate::wallpaper::Percent;
use serde_json::{Map, Value};

/// How many minutes a day has.
pub const DAY: u16 = 24 * 60;

/// How strong the color is that a time of day gives, where it is a color of its own.
const STRONG: f64 = 0.11;

/// The colors of a side of a look that a time of day changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shown {
    /// The window's color.
    pub window: Fill,
    /// Its accent.
    pub accent: Fill,
    /// The light behind it.
    pub glow: Fill,
}

/// What the light of a time of day does.
struct Light {
    /// When it is, in minutes after midnight.
    minute: u16,
    /// Its hue, in degrees round the wheel of the eye's colors.
    hue: f64,
    /// How far the window goes toward it, and how far the light behind the window does.
    window: f64,
    glow: f64,
    /// How much darker the window is then, in the dark.
    darker: f64,
    /// How strong the light behind the window is.
    strength: Percent,
}

/// Dawn, noon, the late sun, dusk and night.
const TIMES: [Light; 5] = [
    Light {
        minute: 6 * 60 + 30,
        hue: 25.,
        window: 0.22,
        glow: 0.6,
        darker: 0.,
        strength: Percent::new(60),
    },
    Light {
        minute: 12 * 60,
        hue: 90.,
        window: 0.,
        glow: 0.,
        darker: 0.,
        strength: Percent::new(45),
    },
    Light {
        minute: 17 * 60 + 30,
        hue: 65.,
        window: 0.2,
        glow: 0.7,
        darker: 0.,
        strength: Percent::new(75),
    },
    Light {
        minute: 20 * 60,
        hue: 330.,
        window: 0.26,
        glow: 0.65,
        darker: 0.1,
        strength: Percent::new(65),
    },
    Light {
        minute: 23 * 60,
        hue: 265.,
        window: 0.24,
        glow: 0.55,
        darker: 0.3,
        strength: Percent::new(35),
    },
];

/// `color` on its way to the hue of a light, as light as it is or `darker`.
fn lit(color: Color, hue: f64, share: f64, darker: f64) -> Color {
    let own = Oklch::of(color);
    let to = Oklch::new(own.light, STRONG, hue).lab();
    let mut parts = own.lab();
    for (part, to) in parts.iter_mut().zip(to) {
        *part += (to - *part) * share;
    }
    parts[0] = own.light * (1. - darker);
    Oklch::of_lab(parts).color()
}

/// A day for a look that has these colors in the light and in the dark, and is the same all day: rose at dawn, its own
/// at noon, gold and purple in the evening, and blue at night. Text is read as well on each, since none is lighter in the
/// dark or darker in the light than the look's own.
#[must_use]
pub fn begun(light: Shown, dark: Shown) -> DayCycle {
    let palette = |shown: Shown, at: &Light, darker: f64| {
        if at.window == 0. {
            return Palette::default();
        }
        Palette {
            window: Some(shown.window.map(|color| lit(color, at.hue, at.window, darker))),
            accent: Some(shown.accent.map(|color| lit(color, at.hue, at.window, 0.))),
            glow: Some(shown.glow.map(|color| lit(color, at.hue, at.glow, 0.))),
            ..Palette::default()
        }
    };
    let stops = TIMES.iter().map(|at| CycleStop {
        minute: at.minute,
        light: palette(light, at, 0.),
        dark: palette(dark, at, at.darker),
        glow_strength: Some(at.strength),
        ..CycleStop::default()
    });
    // Five of them, each at a time of its own.
    DayCycle::new(stops).unwrap_or_else(|| unreachable!("a day has two times of its own"))
}

/// Whether one more time of day has room in `cycle`.
#[must_use]
pub fn has_room(cycle: &DayCycle) -> bool {
    cycle.stops().len() < *DayCycle::STOPS.end()
}

/// The minute nearest to `minute` at which `cycle` has no time of its own but that of the number `but`.
fn free(cycle: &DayCycle, minute: u16, but: Option<usize>) -> u16 {
    let taken = |minute: u16| {
        let mut stops = cycle.stops().iter().enumerate();
        stops.any(|(nth, stop)| Some(nth) != but && stop.minute == minute)
    };
    let beside = |far: u16| [(minute + far) % DAY, (minute + DAY - far) % DAY];
    let mut near = (0..DAY).flat_map(beside);
    near.find(|minute| !taken(*minute)).unwrap_or(minute)
}

/// The number of the time that is at `minute` in `cycle`.
fn at(cycle: &DayCycle, minute: u16) -> usize {
    let found = cycle.stops().iter().position(|stop| stop.minute == minute);
    found.unwrap_or_default()
}

/// `cycle` with one more time at `minute`, at which `style` is what it was there without it: only what its neighbors
/// change is said by it. With it the number it has. `None` where there is no more room.
#[must_use]
pub fn added(cycle: &DayCycle, style: &Style, minute: u16) -> Option<(DayCycle, usize)> {
    if !has_room(cycle) {
        return None;
    }
    let minute = free(cycle, minute % DAY, None);
    let (from, to, _) = cycle.around(minute);
    let there = cycle.at(style, minute);
    let palette = |from: &Palette, to: &Palette, there: &Palette| {
        let said = |palette: &Palette| match serde_json::to_value(palette) {
            Ok(Value::Object(said)) => said,
            _ => Map::new(),
        };
        let (from, to) = (said(from), said(to));
        let there = said(there).into_iter();
        let there = there.filter(|(key, _)| from.contains_key(key) || to.contains_key(key));
        serde_json::from_value(Value::Object(there.collect())).unwrap_or_default()
    };
    let strength = |from: Option<Percent>, to: Option<Percent>, there: Percent| from.or(to).map(|_| there);
    let stop = CycleStop {
        minute,
        light: palette(&from.light, &to.light, &there.light),
        dark: palette(&from.dark, &to.dark, &there.dark),
        glow_strength: strength(from.glow_strength, to.glow_strength, there.glow.strength),
        scene_strength: strength(from.scene_strength, to.scene_strength, there.scene.strength),
        pattern_strength: strength(from.pattern_strength, to.pattern_strength, there.texture.strength),
        weather_strength: strength(from.weather_strength, to.weather_strength, there.sky.strength),
        see_through: strength(from.see_through, to.see_through, there.glow.through),
    };
    let more = DayCycle::new(cycle.stops().iter().copied().chain([stop]))?;
    let nth = at(&more, minute);
    Some((more, nth))
}

/// `cycle` without the time of the number `nth`. `None` where that leaves fewer than a day has.
#[must_use]
pub fn removed(cycle: &DayCycle, nth: usize) -> Option<DayCycle> {
    let stops = cycle.stops().iter().enumerate();
    DayCycle::new(stops.filter(|(at, _)| *at != nth).map(|(_, stop)| *stop))
}

/// `cycle` with the time of the number `nth` at `minute`, or as near to it as there is no other, and the number it has
/// then.
#[must_use]
pub fn moved(cycle: &DayCycle, nth: usize, minute: u16) -> (DayCycle, usize) {
    let minute = free(cycle, minute % DAY, Some(nth));
    let moved = with(cycle, nth, |stop| stop.minute = minute);
    let nth = at(&moved, minute);
    (moved, nth)
}

/// `cycle` with `change` made to the time of the number `nth`.
#[must_use]
pub fn with(cycle: &DayCycle, nth: usize, change: impl FnOnce(&mut CycleStop)) -> DayCycle {
    let mut stops = cycle.stops().to_vec();
    if let Some(stop) = stops.get_mut(nth) {
        change(stop);
    }
    DayCycle::new(stops).unwrap_or_else(|| cycle.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(window: &str) -> Shown {
        let fill = |color: &str| Fill::parse(color).unwrap();
        Shown {
            window: fill(window),
            accent: fill("#4c8dff"),
            glow: fill("#4c8dff to #a04cff at 90"),
        }
    }

    fn day() -> DayCycle {
        begun(shown("#f4f5f8"), shown("#1c2030"))
    }

    fn minutes(cycle: &DayCycle) -> Vec<u16> {
        cycle.stops().iter().map(|stop| stop.minute).collect()
    }

    #[test]
    fn a_day_begins_with_the_looks_own_colors_at_noon_and_others_around_it() {
        let day = day();
        assert_eq!(minutes(&day), [390, 720, 1050, 1200, 1380]);
        let noon = &day.stops()[1];
        assert_eq!((noon.light, noon.dark), (Palette::default(), Palette::default()));
        for stop in day.stops().iter().filter(|stop| stop.minute != 720) {
            for (own, then, is_dark) in [
                (shown("#f4f5f8"), &stop.light, false),
                (shown("#1c2030"), &stop.dark, true),
            ] {
                let (own, then) = (own.window.first(), then.window.unwrap().first());
                assert_ne!(own, then, "{}", stop.minute);
                // What is written on it is read as well as before, or nearly.
                let text = if is_dark { Color::WHITE } else { Color::BLACK };
                let (before, after) = (own.contrast(text), then.contrast(text));
                assert!(after > before * 0.94, "{}: {after:.1} of {before:.1}", stop.minute);
            }
            assert!(
                stop.dark.glow.unwrap().second().is_some(),
                "a light of two colors stays one"
            );
        }
        let written = serde_json::to_value(&day).unwrap();
        assert_eq!(serde_json::from_value::<DayCycle>(written).unwrap(), day);
    }

    #[test]
    fn a_time_that_is_added_changes_nothing_until_it_is_changed() {
        let (day, style) = (day(), Style::default());
        let (more, nth) = added(&day, &style, 900).expect("there is room");
        assert_eq!((minutes(&more), nth), (vec![390, 720, 900, 1050, 1200, 1380], 2));
        for minute in [720, 800, 900, 980, 1050] {
            let (before, after) = (day.at(&style, minute), more.at(&style, minute));
            let alike = |one: &Palette, other: &Palette| {
                one.window.zip(other.window).is_none_or(|(one, other)| {
                    let (one, other) = (one.first(), other.first());
                    (0..3).all(|part| one.0[part].abs_diff(other.0[part]) <= 6)
                })
            };
            assert!(
                alike(&before.dark, &after.dark) && alike(&before.light, &after.light),
                "{minute}"
            );
            let far = before.glow.strength.get().abs_diff(after.glow.strength.get());
            assert!(far <= 2, "{minute}: {far}");
        }
        assert!(
            !has_room(&more) && added(&more, &style, 5).is_none(),
            "six are all there are"
        );
        assert_eq!(removed(&more, nth), Some(day));
    }

    #[test]
    fn a_time_goes_past_the_others_and_never_onto_one() {
        let day = day();
        let (moved_on, nth) = moved(&day, 0, 1100);
        assert_eq!((minutes(&moved_on), nth), (vec![720, 1050, 1100, 1200, 1380], 2));
        assert_eq!(moved_on.stops()[nth].dark, day.stops()[0].dark);
        let (beside, nth) = moved(&day, 0, 720);
        assert_eq!((minutes(&beside)[..2].to_vec(), nth), (vec![720, 721], 1));
        let (same, nth) = moved(&day, 2, 1050);
        assert_eq!((same, nth), (day.clone(), 2));
        assert_eq!(moved(&day, 1, DAY + 5).0.stops()[0].minute, 5);
        // Two are left at the least.
        let two = [0, 0, 0]
            .iter()
            .fold(day, |day, nth| removed(&day, *nth).expect("more than two"));
        assert_eq!((minutes(&two), removed(&two, 0)), (vec![1200, 1380], None));
        let changed = with(&two, 1, |stop| stop.see_through = Some(Percent::new(5)));
        assert_eq!(changed.stops()[1].see_through, Some(Percent::new(5)));
        assert_eq!(with(&two, 7, |stop| stop.minute = 3), two);
    }
}
