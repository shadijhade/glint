//! A theme for a moment of the day and of the year, by the light that there is then: the window is the sky, and one
//! looks at the same place while the hours go by.

use super::chance::dice_of;
use super::color::{Fill, Lch, changed, color_of, lch_of, mixed, readable, text_of, way_round};
use super::js;
use super::math;
use super::theme::{Palette, SIGNS, Theme, side_key};
use crate::english;
use glint_model::num::nearest_f64;
use serde_json::{Value as Json, json};
use std::f64::consts::PI;

/// A moment of a day in the middle of a month.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Moment {
    /// From 0 to 24, with parts of an hour.
    pub hour: f64,
    /// From 0 for January to 11 for December.
    pub month: usize,
}

/// The sky from the top to the horizon, and the color of what is in it: the sun, or the moon by night.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sky {
    /// The color at the top.
    pub from: String,
    /// The color at the horizon.
    pub to: String,
    /// The color of the sun, or of the moon.
    pub sun: String,
    /// Whether it is so dark that lamps are lit.
    pub is_dark: bool,
}

/// How far `value` is on the way from `from` to `to`: 0 before it, and 1 after it.
fn way(value: f64, from: f64, to: f64) -> f64 {
    ((value - from) / (to - from)).clamp(0.0, 1.0)
}

fn percent(share: f64) -> f64 {
    js::round(share * 100.0)
}

// ------------------------------------------------------------------------------------------------------- The light

/// The hour at which the sun is highest: the clocks have summer time from April to October.
const fn noon_of(month: usize) -> f64 {
    if month > 2 && month < 10 { 13.0 } else { 12.0 }
}

fn is_morning(moment: Moment) -> bool {
    moment.hour < noon_of(moment.month)
}

/// How high the sun is when the window gets light, when it gets dark, and when the stars come out.
const DAWN: f64 = -2.5;
const DUSK: f64 = 1.5;
const NIGHTFALL: f64 = -4.0;

/// How high the sun is over the horizon in degrees, seen from 45 degrees north.
fn height_of(moment: Moment) -> f64 {
    let Moment { hour, month } = moment;
    let degree = PI / 180.0;
    let tilt = -23.4 * degree * math::cos((nearest_f64(month) + 0.83) * 30.0 * degree);
    let turn = (hour - noon_of(month)) * 15.0 * degree;
    let north = 45.0 * degree;
    math::asin(math::sin(north) * math::sin(tilt) + math::cos(north) * math::cos(tilt) * math::cos(turn)) / degree
}

/// Whether it is so dark at a moment that lamps are lit.
fn is_dark_at(moment: Moment) -> bool {
    height_of(moment) < if is_morning(moment) { DAWN } else { DUSK }
}

/// The colors of a moment: the sky, and what is lit by it.
struct Light {
    from: String,
    to: String,
    sun: String,
    accent: String,
    folder: String,
    /// What the ground, the trees and the words are in.
    ink: String,
}

/// The light while the sun is so high.
struct Step {
    height: f64,
    from: &'static str,
    to: &'static str,
    sun: &'static str,
    accent: &'static str,
    folder: &'static str,
}

impl Step {
    fn light(&self) -> Light {
        Light {
            from: self.from.to_owned(),
            to: self.to.to_owned(),
            sun: self.sun.to_owned(),
            accent: self.accent.to_owned(),
            folder: self.folder.to_owned(),
            ink: mixed(self.from, self.accent, 0.5),
        }
    }
}

/// A high sun leaves the accent and the folders to the month, so they are only said for a low one.
const HIGH: [&str; 2] = ["#b8481c", "#f28c2c"];

const fn step(height: f64, from: &'static str, to: &'static str, sun: &'static str, lit: [&'static str; 2]) -> Step {
    let [accent, folder] = lit;
    Step {
        height,
        from,
        to,
        sun,
        accent,
        folder,
    }
}

/// As dark as it gets.
const NIGHT: Step = step(-18.0, "#070c1d", "#16213f", "#dfe6f7", ["#a9c1f0", "#e8c06a"]);
/// As high as the sun gets.
const NOON: Step = step(60.0, "#4a9ae8", "#bbe0f8", "#fff8dc", HIGH);

/// The evening, from the night up to noon.
const EVENING: [Step; 9] = [
    NIGHT,
    step(-12.0, "#0c1433", "#2b3666", "#dde2f5", ["#a9b8f2", "#f0bd62"]),
    step(-6.0, "#1f2a62", "#7a4f86", "#ffd9b0", ["#d0a8f0", "#f7b95c"]),
    step(-2.0, "#453a80", "#d85e62", "#ff9468", ["#ff9d86", "#ffb55e"]),
    step(1.0, "#7a68b2", "#f98d58", "#ff7f45", ["#ff9460", "#fb9a3e"]),
    step(6.0, "#bcacda", "#ffba62", "#ffab34", HIGH),
    step(15.0, "#b6c0ec", "#ffd88c", "#ffc24a", HIGH),
    step(35.0, "#76b4ea", "#f4eccc", "#ffe39a", HIGH),
    NOON,
];

/// The morning, which is paler and has more pink.
const MORNING: [Step; 9] = [
    NIGHT,
    step(-12.0, "#0d1638", "#33406f", "#e4e2f2", ["#b0b8f0", "#e6bb7a"]),
    step(-6.0, "#223468", "#8c7398", "#ffd6cc", ["#d4b2ee", "#f0b48c"]),
    step(-2.0, "#5068a8", "#e8a09c", "#ffb39c", ["#f6a8ae", "#f7b98e"]),
    step(1.0, "#a2a2d8", "#fcbcac", "#ffa878", ["#c0465c", "#f09a70"]),
    step(6.0, "#b0bce8", "#fed8c0", "#ffc67a", ["#b8523c", "#f0a45c"]),
    step(15.0, "#9cc6ee", "#f8f0e4", "#ffe08e", HIGH),
    step(35.0, "#62aeec", "#dcf0f6", "#fff0b8", HIGH),
    NOON,
];

/// `one` and `other` mixed on the way round the wheel: between blue and gold it is pink then, and not gray.
fn across(one: &str, other: &str, far: f64) -> String {
    let (from, to) = (lch_of(one), lch_of(other));
    color_of(Lch {
        l: from.l + (to.l - from.l) * far,
        c: from.c + (to.c - from.c) * far,
        h: from.h + way_round(from.h, to.h) * far,
    })
}

fn between(one: &Light, other: &Light, far: f64) -> Light {
    Light {
        from: mixed(&one.from, &other.from, far),
        to: mixed(&one.to, &other.to, far),
        sun: mixed(&one.sun, &other.sun, far),
        accent: across(&one.accent, &other.accent, far),
        folder: across(&one.folder, &other.folder, far),
        ink: across(&one.ink, &other.ink, far),
    }
}

/// The light of one half of the day while the sun is so high.
fn light_of(steps: &[Step; 9], height: f64) -> Light {
    let next = steps.iter().position(|step| step.height > height);
    let at = next.map_or(steps.len() - 1, |next| next.max(1));
    let (low, high) = (&steps[at - 1], &steps[at]);
    between(&low.light(), &high.light(), way(height, low.height, high.height))
}

// -------------------------------------------------------------------------------------------------------- The year

/// What a month does to the light, and what there is to see in it.
struct Month {
    /// What the top and the foot of the sky are tinted with by day, and both by night.
    sky: &'static str,
    haze: &'static str,
    night: &'static str,
    /// What the accent, the folders and the ground are by day, and the accent by night.
    accent: &'static str,
    folder: &'static str,
    ink: &'static str,
    moon: &'static str,
    /// The scenes that one can look at.
    places: &'static [&'static str],
    /// The weather by day and by night.
    days: &'static [&'static str],
    nights: &'static [&'static str],
}

const YEAR: [Month; 12] = [
    Month {
        sky: "#8fb6e8",
        haze: "#f3f7ff",
        night: "#123c6e",
        accent: "#2b64a8",
        folder: "#86aeea",
        ink: "#1f4278",
        moon: "#a8ccff",
        places: &["rooftops", "forest"],
        days: &["snow"],
        nights: &["snow", "stars"],
    },
    Month {
        sky: "#a9abee",
        haze: "#fbeef8",
        night: "#2b2c74",
        accent: "#5a4fb8",
        folder: "#a19fe6",
        ink: "#37307a",
        moon: "#c0b8ff",
        places: &["city", "rooftops"],
        days: &["snow", "none"],
        nights: &["stars"],
    },
    Month {
        sky: "#88c6de",
        haze: "#e6f7dc",
        night: "#0f4656",
        accent: "#1f7a62",
        folder: "#7cc49a",
        ink: "#14504e",
        moon: "#9fd8d0",
        places: &["forest", "clouds", "sea"],
        days: &["rain", "none"],
        nights: &["stars", "rain"],
    },
    Month {
        sky: "#aab6f2",
        haze: "#ffe0ec",
        night: "#4a2a66",
        accent: "#c2186b",
        folder: "#f58fb0",
        ink: "#5c2a5e",
        moon: "#f4b0d4",
        places: &["blossom", "meadow"],
        days: &["petals"],
        nights: &["petals", "stars"],
    },
    Month {
        sky: "#84ceee",
        haze: "#e6f8c0",
        night: "#0f4e46",
        accent: "#2f7d3a",
        folder: "#96ca54",
        ink: "#1c4e34",
        moon: "#b8e08c",
        places: &["meadow", "clouds"],
        days: &["none", "petals"],
        nights: &["stars", "fireflies"],
    },
    Month {
        sky: "#78c8f0",
        haze: "#f8f49c",
        night: "#0b5250",
        accent: "#4a7d10",
        folder: "#f6a21e",
        ink: "#37501a",
        moon: "#d4ec74",
        places: &["meadow", "forest"],
        days: &["none"],
        nights: &["fireflies"],
    },
    Month {
        sky: "#5cb8f6",
        haze: "#e2f6fa",
        night: "#0e4a7c",
        accent: "#0a6cba",
        folder: "#ffae2c",
        ink: "#0f4478",
        moon: "#84d2f4",
        places: &["sea", "reef", "clouds"],
        days: &["none"],
        nights: &["stars"],
    },
    Month {
        sky: "#cfe4e4",
        haze: "#ffd684",
        night: "#22348a",
        accent: "#c04a0a",
        folder: "#f2a02c",
        ink: "#6a3a1a",
        moon: "#ffc878",
        places: &["dunes", "peaks", "meadow"],
        days: &["none"],
        nights: &["stars"],
    },
    Month {
        sky: "#dcd8f0",
        haze: "#ffdc9c",
        night: "#44305e",
        accent: "#9d3b4e",
        folder: "#eaa03a",
        ink: "#5a2c44",
        moon: "#f0b0b8",
        places: &["clouds", "peaks", "rooftops"],
        days: &["none", "leaves"],
        nights: &["stars", "embers"],
    },
    Month {
        sky: "#ecd9d2",
        haze: "#ffc46e",
        night: "#552840",
        accent: "#b4480e",
        folder: "#ee8630",
        ink: "#643214",
        moon: "#ffa766",
        places: &["forest", "peaks", "rooftops"],
        days: &["leaves"],
        nights: &["leaves", "stars"],
    },
    Month {
        sky: "#b9bfd8",
        haze: "#f0dce4",
        night: "#363050",
        accent: "#7a4468",
        folder: "#c08c84",
        ink: "#40304e",
        moon: "#cdb4e8",
        places: &["city", "forest", "rooftops"],
        days: &["rain", "leaves"],
        nights: &["rain", "stars"],
    },
    Month {
        sky: "#a6c6e4",
        haze: "#f6f8f4",
        night: "#123a64",
        accent: "#1c6b58",
        folder: "#dc6a5e",
        ink: "#16463e",
        moon: "#8fe8cc",
        places: &["forest", "rooftops"],
        days: &["snow"],
        nights: &["snow", "stars"],
    },
];

/// What a month of the year does to the light. A month after December is the one that it is a year later.
const fn month_of(month: usize) -> &'static Month {
    &YEAR[month % 12]
}

/// The light of a moment in its own month.
fn light_in(moment: Moment) -> Light {
    let Moment { hour, month } = moment;
    let Month {
        sky,
        haze,
        night,
        accent,
        folder,
        ink,
        moon,
        ..
    } = month_of(month);
    let (height, noon) = (height_of(moment), noon_of(month));
    // About noon, the light of the morning becomes that of the evening.
    let light = between(
        &light_of(&MORNING, height),
        &light_of(&EVENING, height),
        way(hour - noon, -2.0, 2.0),
    );
    // A month is seen best at its noon and in the middle of the night: a low sun colors everything.
    let top = height_of(Moment { hour: noon, month });
    let day = way(height, NIGHTFALL, top);
    let high = way(height, 7.0, 7.0 + 0.3 * (top - 7.0));
    let dark = way(height, NIGHTFALL, -16.0);
    Light {
        from: mixed(&mixed(&light.from, sky, 0.8 * day), night, 0.3 * dark),
        to: mixed(&mixed(&light.to, haze, 0.9 * day), night, 0.75 * dark),
        accent: across(&across(&light.accent, accent, high), moon, 0.8 * dark),
        folder: across(&light.folder, folder, high),
        ink: across(&light.ink, ink, high),
        sun: light.sun,
    }
}

/// The colors of the sky at a moment. In summer the days are longer.
#[must_use]
pub fn sky_at(moment: Moment) -> Sky {
    let Light { from, to, sun, .. } = light_in(moment);
    Sky {
        from,
        to,
        sun,
        is_dark: is_dark_at(moment),
    }
}

// ------------------------------------------------------------------------------------------------------- The names

/// What the seasons call their nights, their mornings and their days.
const SEASONS: [[&str; 3]; 4] = [
    [
        english!("Winter night"),
        english!("Frosty morning"),
        english!("Short winter day"),
    ],
    [
        english!("Spring night"),
        english!("Spring morning"),
        english!("Spring afternoon"),
    ],
    [
        english!("Summer night"),
        english!("Summer morning"),
        english!("Long summer day"),
    ],
    [
        english!("Autumn night"),
        english!("Misty autumn morning"),
        english!("Golden autumn day"),
    ],
];

/// All names that a moment can have.
pub const NAMES: [&str; 19] = [
    english!("First light"),
    english!("Sunrise"),
    SEASONS[0][0],
    SEASONS[0][1],
    SEASONS[0][2],
    SEASONS[1][0],
    SEASONS[1][1],
    SEASONS[1][2],
    SEASONS[2][0],
    SEASONS[2][1],
    SEASONS[2][2],
    SEASONS[3][0],
    SEASONS[3][1],
    SEASONS[3][2],
    english!("Late summer afternoon"),
    english!("Late autumn day"),
    english!("Golden hour"),
    english!("Sunset"),
    english!("Blue hour"),
];

/// What a moment is called: one of [`NAMES`].
#[must_use]
pub fn name_of(moment: Moment) -> &'static str {
    let Moment { hour, month } = moment;
    let height = height_of(moment);
    let [night, morning, day] = SEASONS[(month % 12 + 1) % 12 / 3];
    if height < -11.0 {
        return night;
    }
    if is_morning(moment) {
        if height < DAWN {
            return english!("First light");
        }
        if height < 5.0 {
            return english!("Sunrise");
        }
        return if hour < 12.0 { morning } else { day };
    }
    if height < -5.0 {
        return english!("Blue hour");
    }
    if height < DUSK {
        return english!("Sunset");
    }
    if height < 9.0 {
        return english!("Golden hour");
    }
    if month == 10 {
        return english!("Late autumn day");
    }
    if (month == 7 || month == 8) && hour > 14.5 {
        english!("Late summer afternoon")
    } else {
        day
    }
}

// ------------------------------------------------------------------------------------------------------- The theme

/// Where each sign's color is on the wheel.
const HUES: [(&str, f64); 8] = [
    ("red", 25.0),
    ("orange", 52.0),
    ("yellow", 88.0),
    ("green", 150.0),
    ("teal", 190.0),
    ("blue", 258.0),
    ("purple", 300.0),
    ("pink", 350.0),
];

/// How the name of the folder can be written: in which font, if it is not the window's, and how heavy.
const HEADS: [(Option<&str>, &str); 4] = [
    (None, "thin"),
    (Some("Candara"), "thin"),
    (Some("Georgia"), "regular"),
    (Some("Sitka Heading"), "regular"),
];

/// What one sees of a place by night or by day: there are no kites by night, but planets.
fn scene_of(place: &'static str, is_night: bool) -> &'static str {
    if place == "clouds" && is_night {
        "planets"
    } else {
        place
    }
}

/// The weather that a place can have: a reef has only bubbles, and fireflies are over the grass.
fn weather_of(place: &str, weather: &'static str) -> &'static str {
    if place == "reef" {
        return "bubbles";
    }
    if weather == "fireflies" && !["meadow", "forest"].contains(&place) {
        "stars"
    } else {
        weather
    }
}

/// The weather in a theme, and how much there is of it. The stars and the fireflies come out as it gets dark.
fn weather_in(weather: &'static str, height: f64) -> Option<(&'static str, f64)> {
    if weather == "none" {
        return None;
    }
    let share = if height < NIGHTFALL {
        0.15 + 0.4 * way(height, NIGHTFALL, -14.0)
    } else {
        0.5
    };
    Some((weather, percent(share)))
}

/// A color of the sky as a ground that words can be read on. An orange that gets dark goes to red and not to brown.
fn ground_of(color: &str, is_dark: bool) -> String {
    changed(color, |Lch { l, c, h }| {
        if !is_dark {
            let l = (0.84 + (l - 0.75) * 0.6).clamp(0.82, 0.965);
            return Lch { l, c, h };
        }
        let ember = if h > 25.0 && h < 80.0 {
            0.6 * way(l, 0.4, 0.75)
        } else {
            0.0
        };
        Lch {
            l: (0.15 + (l - 0.15) * 0.42).clamp(0.15, 0.39),
            c: c * 1.05,
            h: h + (20.0 - h) * ember,
        }
    })
}

/// The light behind the window. A scene has its lamps and its moon from the second color.
fn glow_of(light: &Light, is_dark: bool) -> String {
    let Light {
        to,
        sun,
        accent,
        folder,
        ..
    } = light;
    if is_dark {
        return text_of(&Fill {
            from: accent.clone(),
            to: Some(mixed(sun, folder, 0.4)),
            at: Some(90.0),
        });
    }
    text_of(&Fill {
        from: mixed(sun, to, 0.5),
        to: Some(sun.clone()),
        at: None,
    })
}

/// Where the light behind the window is, and how much of it: along the horizon while the sun is near it, and over
/// the window later.
fn shine_of(height: f64) -> (&'static str, f64) {
    let low = way(height, 14.0, 7.0) * way(height, -9.0, -5.0);
    if low > 0.0 {
        return ("horizon", percent(low));
    }
    let far = way(height, 14.0, 22.0).max(way(height, -9.0, -18.0));
    ("lamp", percent(0.5 * far))
}

/// The light behind a window that has all hours of a day: it is always along the horizon, as it can't be at two places,
/// and there is a little of it by day and by night.
fn shine_all_day(height: f64) -> f64 {
    match shine_of(height) {
        ("horizon", strength) => js::larger(strength, 20.0),
        (_, strength) => js::larger(js::round(strength * 0.6), 20.0),
    }
}

/// The colors of the window under this sky.
fn palette_of(light: &Light, is_dark: bool) -> Palette {
    let (from, to) = (ground_of(&light.from, is_dark), ground_of(&light.to, is_dark));
    let sheet = mixed(&from, &to, 0.5);
    let panel = changed(&sheet, |lch| {
        if is_dark {
            Lch {
                l: (lch.l + 0.05).min(0.38),
                ..lch
            }
        } else {
            Lch {
                l: 0.982,
                c: lch.c * 0.3,
                ..lch
            }
        }
    });
    let place = lch_of(if is_dark { &from } else { &light.ink }).h;
    let ink = if is_dark { (0.965, 0.014) } else { (0.26, 0.08) };
    let ink = color_of(Lch {
        l: ink.0,
        c: ink.1,
        h: place,
    });
    let window = text_of(&Fill {
        from: from.clone(),
        to: Some(to.clone()),
        at: None,
    });
    let grounds = [from, to, sheet.clone(), panel.clone()];
    let text = readable(&ink, &grounds, 7.0);
    let quiet = readable(&mixed(&text, &sheet, 0.32), &grounds, 4.6);
    let accent = readable(&light.accent, &grounds, 4.5);
    let folder = readable(&light.folder, &[sheet.as_str()], if is_dark { 3.0 } else { 1.55 });
    let mut palette = Palette::new()
        .with("window", window)
        .with("sheet", sheet)
        .with("panel", panel)
        .with("text", text)
        .with("quiet", quiet)
        .with("accent", accent)
        .with("folder", folder);
    for name in SIGNS {
        let place = HUES
            .iter()
            .find(|(sign, _)| *sign == name)
            .map_or(f64::NAN, |(_, place)| *place);
        let usual = if is_dark { 0.78 } else { 0.56 };
        let more = if name == "yellow" { 0.04 } else { 0.0 };
        let own = color_of(Lch {
            l: usual + more,
            c: 0.13,
            h: place,
        });
        let lit = mixed(&own, &light.sun, if is_dark { 0.2 } else { 0.1 });
        palette.set(name, readable(&lit, &grounds, 3.1));
    }
    palette.with("glow", glow_of(light, is_dark))
}

/// What a seed has in a month, the whole day.
struct Thrown {
    head_font: Option<&'static str>,
    head_weight: &'static str,
    place: &'static str,
    weather_by_day: &'static str,
    weather_by_night: &'static str,
}

/// What `seed` has in this month.
fn thrown(month: usize, seed: f64) -> Thrown {
    let throws = |what: &str| dice_of(&format!("{} {what} {month}", js::text(seed)));
    let Month {
        places, days, nights, ..
    } = month_of(month);
    let (head_font, head_weight) = throws("head").one(&HEADS);
    let place = throws("place").one_of(places).copied().unwrap_or_default();
    let weather = |all: &[&'static str]| weather_of(place, throws("weather").one_of(all).copied().unwrap_or_default());
    Thrown {
        head_font,
        head_weight,
        place,
        weather_by_day: weather(days),
        weather_by_night: weather(nights),
    }
}

impl Thrown {
    fn weather(&self, is_night: bool) -> &'static str {
        if is_night {
            self.weather_by_night
        } else {
            self.weather_by_day
        }
    }
}

/// The colors of the window in this light, with those of the `weather`.
fn side_in(light: &Light, is_dark: bool, weather: &str) -> Palette {
    let mut side = palette_of(light, is_dark);
    // Snow in the light is a shade of the accent if nothing is said, but this sky is deep enough for white.
    if weather == "snow" && !is_dark {
        side.set("weatherColor", "#ffffff".to_owned());
    }
    side
}

/// A theme in the light of a moment. A seed has its own place for each month, and the same one the whole day.
#[must_use]
pub fn theme_at(moment: Moment, seed: f64) -> Theme {
    let light = light_in(moment);
    let height = height_of(moment);
    let is_night = height < NIGHTFALL;
    let is_dark = is_dark_at(moment);
    let own = thrown(moment.month, seed);
    let Thrown {
        head_font,
        head_weight,
        place,
        ..
    } = own;
    let weather = own.weather(is_night);
    let side = side_in(&light, is_dark, weather);
    let weather = weather_in(weather, height);
    let (glow_shape, glow_strength) = shine_of(height);
    let style = js::object([
        (side_key(is_dark), Some(Json::Object(side.to_json()))),
        ("sheet", Some(json!("open"))),
        ("seeThrough", Some(json!(100))),
        ("scene", Some(json!(scene_of(place, is_night)))),
        ("sceneStrength", Some(json!(90))),
        ("weather", weather.map(|(weather, _)| json!(weather))),
        ("weatherStrength", weather.map(|(_, strength)| js::num(strength))),
        ("glowFrom", Some(json!("own"))),
        ("glowShape", Some(json!(glow_shape))),
        ("glowStrength", Some(js::num(glow_strength))),
        ("corners", Some(json!("round"))),
        ("lines", Some(json!("none"))),
        ("motion", Some(json!(if is_night { "slow" } else { "usual" }))),
        ("head", Some(json!("huge"))),
        ("headWeight", Some(json!(head_weight))),
        ("headChips", Some(json!(false))),
        ("headBand", Some(json!(false))),
        ("address", Some(json!("pill"))),
    ]);
    js::object([
        ("glint", Some(json!("theme"))),
        ("version", Some(json!(1))),
        ("name", Some(json!(name_of(moment)))),
        ("mode", Some(json!(side_key(is_dark)))),
        ("headFont", head_font.map(Json::from)),
        ("style", Some(Json::Object(style))),
    ])
}

/// What the seasons call their days.
const DAYS: [&str; 4] = [
    // For translators: the name of a look whose colors follow the light of a whole day.
    english!("A winter day"),
    english!("A spring day"),
    english!("A summer day"),
    english!("An autumn day"),
];

/// A theme that goes with a whole day in the middle of a month: at each of `hours` its window is the sky of then, in
/// the light and in the dark, and it is on its way from one to the next between them. A seed has the place that it has
/// in [`theme_at`].
#[must_use]
pub fn day_in(month: usize, hours: &[f64], seed: f64) -> Theme {
    let own = thrown(month, seed);
    let side_at = |hour: f64, is_dark: bool| {
        let moment = Moment { hour, month };
        let is_night = height_of(moment) < NIGHTFALL;
        let weather = own.weather(is_night);
        let mut light = light_in(moment);
        if is_dark {
            // In a dark window the haze of a day would be olive: it is nearer to the blue over it.
            let day = way(height_of(moment), 4.0, 20.0);
            light.to = mixed(&light.to, &light.from, 0.7 * day);
        }
        let mut side = side_in(&light, is_dark, weather);
        // On the way to another color, one is seen a little worse than at both ends of it.
        if let (Some(folder), Some(sheet), false) = (side.get("folder"), side.get("sheet"), is_dark) {
            let folder = readable(folder, &[sheet], 1.8);
            side.set("folder", folder);
        }
        let mut side = side.to_json();
        side.insert("scene".to_owned(), json!(scene_of(own.place, is_night)));
        side.insert("weather".to_owned(), json!(weather));
        Json::Object(side)
    };
    let stop_at = |hour: &f64| {
        let height = height_of(Moment { hour: *hour, month });
        let weather = weather_in(own.weather(height < NIGHTFALL), height);
        // Glint counts the minutes of a day.
        let hour = js::round(hour * 60.0) / 60.0;
        json!({
            "hour": js::num(hour),
            "light": side_at(hour, false),
            "dark": side_at(hour, true),
            "glowStrength": js::num(shine_all_day(height)),
            "weatherStrength": js::num(weather.map_or(0.0, |(_, strength)| strength)),
        })
    };
    let noon = noon_of(month);
    let mut theme = theme_at(Moment { hour: noon, month }, seed);
    let mut style = super::theme::style_of(&theme).clone();
    style.shift_remove("scene");
    style.shift_remove("weather");
    let changes = [
        ("light", side_at(noon, false)),
        ("dark", side_at(noon - 12.0 + 24.0, true)),
        ("glowShape", json!("horizon")),
        (
            "cycle",
            json!({ "stops": hours.iter().map(stop_at).collect::<Vec<_>>() }),
        ),
    ];
    for (key, value) in changes {
        style.insert(key.to_owned(), value);
    }
    theme.insert("name".to_owned(), json!(DAYS[(month % 12 + 1) % 12 / 3]));
    theme.insert("style".to_owned(), Json::Object(style));
    // It is light or dark as the person has it, whatever time it is.
    theme.shift_remove("mode");
    theme
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::making::chance::hash_of;
    use crate::making::check::{pairs, unknown};
    use crate::making::color::{colors_of, contrast, distance};
    use crate::making::seen::{faults_of, seen_of};
    use crate::making::theme::palette_of as palette_of_side;
    use crate::making::times::{at_time, minute_at, times_of};

    const SEEDS: std::ops::Range<u32> = 0..40;

    /// The moments of a day, so many in an hour.
    fn day_of(month: usize, often: u32) -> impl Iterator<Item = Moment> {
        (0..24 * often).map(move |at| Moment {
            hour: f64::from(at) / f64::from(often),
            month,
        })
    }

    fn text_of_theme(moment: Moment, seed: f64) -> String {
        js::stringify(&Json::Object(theme_at(moment, seed)))
    }

    #[test]
    fn each_half_hour_of_the_year_gives_a_theme_that_can_be_read_for_the_side_that_the_sky_is() {
        let moments = (0..12).flat_map(|month| day_of(month, 2));
        for (seed, moment) in moments.enumerate() {
            let seed = nearest_f64(seed);
            let theme = theme_at(moment, seed);
            let said = format!("{moment:?} {}", js::stringify(&Json::Object(theme.clone())));
            assert_eq!(
                faults_of(&theme, &[theme["mode"] != "light"], "sheet"),
                [""; 0],
                "{said}"
            );
            // The files lie on the sky itself, and with them what is written in the accent.
            let look = seen_of(&theme, theme["mode"] == "dark");
            let (window, accent) = (
                look.get("window").expect("a window"),
                look.get("accent").expect("an accent"),
            );
            let grounds = colors_of(window);
            let least = grounds
                .iter()
                .map(|ground| contrast(accent, ground))
                .fold(f64::INFINITY, f64::min);
            assert!(least >= 4.5, "{said}");
            assert_eq!(theme["mode"], if sky_at(moment).is_dark { "dark" } else { "light" });
            assert_eq!(theme_at(moment, seed), theme);
        }
    }

    #[test]
    fn it_gets_light_once_a_day_and_dark_once_summer_has_the_longer_days_and_the_sky_never_jumps() {
        let hours = (0..12).map(|month| {
            let skies: Vec<Sky> = day_of(month, 10).map(sky_at).collect();
            let before = |at: usize| &skies[(at + skies.len() - 1) % skies.len()];
            let turns = (0..skies.len()).filter(|at| skies[*at].is_dark != before(*at).is_dark);
            assert_eq!(turns.count(), 2, "month {month}");
            for (at, sky) in skies.iter().enumerate() {
                let before = before(at);
                let is_near = distance(&before.from, &sky.from) < 0.09 && distance(&before.to, &sky.to) < 0.09;
                assert!(is_near, "{month} {at}");
            }
            nearest_f64(skies.iter().filter(|sky| !sky.is_dark).count()) / 10.0
        });
        let hours: Vec<f64> = hours.collect();
        assert!(hours[5] > 15.0 && hours[5] < 16.5, "June has {} hours", hours[5]);
        assert!(hours[11] > 8.0 && hours[11] < 9.5, "December has {} hours", hours[11]);
        let most = hours.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        assert_eq!(most.to_bits(), hours[5].to_bits());
    }

    #[test]
    fn each_name_is_one_of_the_list_and_each_of_the_list_is_the_name_of_a_moment() {
        let mut names: Vec<&str> = (0..12).flat_map(|month| day_of(month, 4)).map(name_of).collect();
        names.sort_unstable();
        names.dedup();
        let mut all = NAMES.to_vec();
        all.sort_unstable();
        assert_eq!(names, all);
        let night = Moment { hour: 23.5, month: 0 };
        assert_eq!(name_of(night), "Winter night");
        let afternoon = Moment { hour: 17.0, month: 7 };
        assert_eq!(name_of(afternoon), "Late summer afternoon");
    }

    /// What the themes of all seeds have for `key` in their style at a moment, each once.
    fn seen_at(hour: f64, month: usize, key: &str) -> Vec<Json> {
        let mut seen = Vec::new();
        for seed in SEEDS {
            let theme = theme_at(Moment { hour, month }, f64::from(seed));
            let one = theme["style"].get(key).cloned().unwrap_or(Json::Null);
            if !seen.contains(&one) {
                seen.push(one);
            }
        }
        seen
    }

    #[test]
    fn a_month_has_its_own_weather_and_a_seed_looks_at_the_same_place_the_whole_day() {
        let mut scenes = seen_at(13.0, 3, "scene");
        scenes.sort_by_key(Json::to_string);
        assert_eq!(scenes, ["blossom", "meadow"]);
        assert_eq!(seen_at(13.0, 3, "weather"), ["petals"]);
        assert_eq!(seen_at(13.0, 0, "weather"), ["snow"]);
        assert_eq!(seen_at(23.5, 5, "weather"), ["fireflies"]);
        assert_eq!(seen_at(23.5, 7, "weather"), ["stars"]);
        for month in 0..12 {
            let places_at = |hour: f64| -> Vec<Json> {
                let all = SEEDS.map(|seed| theme_at(Moment { hour, month }, f64::from(seed)));
                all.map(|theme| theme["style"]["scene"].clone()).collect()
            };
            assert_eq!(places_at(10.0), places_at(15.0));
            assert!(month == 3 || seen_at(13.0, month, "scene").len() > 1, "month {month}");
        }
    }

    #[test]
    fn a_whole_day_can_be_read_at_any_time_on_both_sides_and_is_the_sky_of_its_hours() {
        for (seed, month) in (0..12).enumerate() {
            let hours = [5.0, 7.5, 10.0, 15.0, 19.0, 22.0];
            let theme = day_in(month, &hours, nearest_f64(seed));
            assert_eq!(unknown(&theme), [""; 0], "{month}");
            assert_eq!(times_of(&theme), hours.map(minute_at));
            for (minute, is_dark) in (0..48).flat_map(|half| [(half * 30, false), (half * 30, true)]) {
                let then = at_time(&theme, is_dark, minute);
                let seen = seen_of(&then, is_dark);
                let unread: Vec<&str> = pairs(&seen, "sheet")
                    .into_iter()
                    .filter(|pair| pair.ratio < pair.least)
                    .map(|pair| pair.id)
                    .collect();
                assert_eq!(unread, [""; 0], "month {month}, minute {minute}, {is_dark}");
            }
            for hour in hours {
                let sky = theme_at(Moment { hour, month }, nearest_f64(seed));
                let is_dark = sky["mode"] == "dark";
                let then = at_time(&theme, is_dark, minute_at(hour));
                let window = |theme: &Theme| palette_of_side(theme, is_dark).get("window").cloned();
                assert_eq!(window(&then), window(&sky), "{month} at {hour}");
            }
        }
    }

    #[test]
    fn a_month_after_december_is_one_of_the_next_year() {
        let (june, next) = (Moment { hour: 9.5, month: 5 }, Moment { hour: 9.5, month: 17 });
        assert_eq!(month_of(17).sky, month_of(5).sky);
        assert_eq!(
            theme_at(next, 3.0)["style"]["sheet"],
            theme_at(june, 3.0)["style"]["sheet"]
        );
    }

    fn sky_text(moment: Moment) -> String {
        let Sky { from, to, sun, is_dark } = sky_at(moment);
        format!("{from} {to} {sun} {is_dark} {}", name_of(moment))
    }

    #[test]
    fn the_sky_and_the_themes_of_the_hours_are_as_the_script_has_them() {
        let gold = include_str!("gold/basey_hour.txt").trim().replace("\r\n", "\n");
        let mut lines = vec![js::stringify(&json!(NAMES))];
        // Each quarter of an hour of the year.
        for month in 0..12 {
            for moment in day_of(month, 4) {
                lines.push(format!("{month} {} {}", js::text(moment.hour), sky_text(moment)));
            }
        }
        // And what stands for the hours between them, with those before and after a day.
        for month in 0..12 {
            let hours = (-32..16 * 26).map(|at| f64::from(at) / 16.0 + 0.0123);
            let all: Vec<String> = hours.map(|hour| sky_text(Moment { hour, month })).collect();
            lines.push(format!("{month} {}", hash_of(&all.join("\n"))));
        }
        // The names of the hours of months that no year has.
        for month in 12..=40 {
            let names: Vec<&str> = day_of(month, 2).map(name_of).collect();
            lines.push(format!("{month} {}", hash_of(&names.join("\n"))));
        }
        // The theme of each half hour, each with a seed of its own.
        let moments = (0..12).flat_map(|month| day_of(month, 2));
        for (seed, moment) in moments.enumerate() {
            let text = text_of_theme(moment, nearest_f64(seed));
            lines.push(format!("{seed} {} {}", js::length(&text), hash_of(&text)));
            if seed % 29 == 0 {
                lines.push(text);
            }
        }
        // Many seeds at one moment, and seeds that are no small whole numbers.
        let odd = [0.5, -1.0, 1e21, 123_456_789_012.0, -0.0];
        for (hour, month) in [
            (13.0, 3),
            (13.0, 0),
            (23.5, 5),
            (23.5, 7),
            (6.25, 9),
            (18.75, 6),
            (3.0, 11),
            (20.9, 2),
        ] {
            let seeds = SEEDS.map(f64::from).chain(odd);
            let all: Vec<String> = seeds.map(|seed| text_of_theme(Moment { hour, month }, seed)).collect();
            lines.push(format!("{} {month} {}", js::text(hour), hash_of(&all.join("\n"))));
            lines.extend(all.into_iter().take(2));
        }
        let wanted: Vec<&str> = gold.lines().collect();
        for (at, line) in lines.iter().enumerate() {
            assert_eq!(Some(line.as_str()), wanted.get(at).copied(), "line {}", at + 1);
        }
        assert_eq!(lines.len(), wanted.len());
    }
}
