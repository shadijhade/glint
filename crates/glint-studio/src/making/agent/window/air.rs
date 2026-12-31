//! What moves in the air behind a window, as it is at one moment, and what lies over all of it as on a film.

use super::frame::Frame;
use super::tones::{BLACK, Tone, WHITE, toward};
use crate::making::chance::dice_of;
use crate::making::js;
use crate::making::poster::look::{disc, filled, lined, n, path, rect};
use crate::making::poster::words::{Words, say};
use crate::making::theme::side_of;
use glint_model::num::{nearest_f64, saturating_usize};
use serde_json::Value as Json;
use std::fmt::Write as _;

/// How many of each there are in a room of a million pixels.
fn many_in(weather: &str) -> f64 {
    match weather {
        "snow" => 110.0,
        "rain" => 150.0,
        "petals" | "leaves" => 34.0,
        "fireflies" => 30.0,
        "bubbles" => 32.0,
        "embers" => 80.0,
        "stars" => 120.0,
        _ => 0.0,
    }
}

/// What some of them are drawn as, on a ground of 24 by 24.
const PETAL: &str = "M12 2C17 5 20 11 17 17C15.5 20.5 13.5 21 12 18.6C10.5 21 8.5 20.5 7 17C4 11 7 5 12 2Z";
const LEAF: &str = "M12 1.5C17.8 6 19.6 12.4 15.2 18L12.6 19.4V23H11.4V19.4L8.8 18C4.4 12.4 6.2 6 12 1.5Z";
const STAR: &str = "M12 1.5L13.7 10.3L22.5 12L13.7 13.7L12 22.5L10.3 13.7L1.5 12L10.3 10.3Z";

/// The three colors that they have: the theme's own with two lighter ones, or what goes with each.
fn tints(frame: &Frame, weather: &str, tone: &Tone) -> [String; 3] {
    let look = &frame.look;
    let lighter = |color: &str, share: f64| toward(color, WHITE, share);
    let own = side_of(&look.theme, look.is_dark).get("weatherColor");
    if let Some(own) = own.and_then(Json::as_str).filter(|own| !own.is_empty()) {
        return [own.to_owned(), lighter(own, 0.3), lighter(own, 0.55)];
    }
    let [pink, orange, red, yellow] = ["pink", "orange", "red", "yellow"].map(|key| look.color(key));
    let accent = tone.accent.as_str();
    match weather {
        "petals" => [pink.to_owned(), lighter(pink, 0.35), lighter(pink, 0.6)],
        "leaves" => [orange, red, yellow].map(str::to_owned),
        "fireflies" => [yellow.to_owned(), lighter(yellow, 0.3), yellow.to_owned()],
        "bubbles" => [accent.to_owned(), lighter(accent, 0.3), look.color("folder").to_owned()],
        "embers" => [orange, yellow, red].map(str::to_owned),
        "code" => [accent.to_owned(), lighter(accent, 0.55), accent.to_owned()],
        // White is seen on what is dark. In the light it is a shade of the sky instead.
        _ if tone.is_dark => [(); 3].map(|()| tone.text.clone()),
        _ => [(); 3].map(|()| toward(&tone.round, accent, 0.62)),
    }
}

/// The weather all over the window, with `share` of its strength. On each part of it the same is in the same places.
#[must_use]
pub fn weather_in(frame: &Frame, tone: &Tone, share: f64) -> String {
    let look = &frame.look;
    let weather = look.chosen("weather");
    let amount = look.level("weatherStrength") / 100.0;
    if weather == "none" || amount == 0.0 || share <= 0.0 {
        return String::new();
    }
    let id = format!("air-{}", tone.id);
    let colors = tints(frame, weather, tone);
    let drawn = match weather {
        "rain" => rain(frame, amount, &colors[0]),
        "code" => code(frame, amount, &colors),
        _ => flakes(frame, weather, amount, &colors),
    };
    look.defs.set(id.as_str(), format!(r#"<g id="{id}">{drawn}</g>"#));
    let pale = if share < 1.0 {
        format!(r#" opacity="{}""#, n(share))
    } else {
        String::new()
    };
    format!(r##"<use href="#{id}"{pale}/>"##)
}

fn many_of(frame: &Frame, usual: f64, amount: f64) -> f64 {
    js::round(((frame.wide * frame.high) / 1e6) * usual * (0.3 + 1.4 * amount)).min(900.0)
}

/// One of those that are in the air: where it is, how near from 0 to 1, how it is turned, its color, and something about
/// it that is otherwise for each.
struct Flake<'colors> {
    x: f64,
    y: f64,
    near: f64,
    some: f64,
    turn: f64,
    color: &'colors str,
}

impl Flake<'_> {
    fn disk(&self, size: f64, much: f64) -> String {
        disc(self.x, self.y, size / 2.0, &filled(self.color, much))
    }

    fn shape(&self, way: &str, size: f64, much: f64, narrow: f64) -> String {
        let at = format!(
            "translate({} {}) rotate({}) scale({} {}) translate(-12 -12)",
            n(self.x),
            n(self.y),
            js::text(self.turn),
            n((size / 24.0) * narrow),
            n(size / 24.0)
        );
        path(way, &format!(r#"transform="{at}" {}"#, filled(self.color, much)))
    }

    /// A small one is a point, and each ninth is a star. `nth` is which one it is.
    fn star(&self, nth: usize) -> String {
        let much = 0.25 + 0.6 * self.some;
        if !nth.is_multiple_of(9) {
            return self.disk(1.4 + 1.4 * self.some, much);
        }
        let large = n((9.0 + 5.0 * self.some) / 24.0);
        let there = format!(
            "translate({} {}) scale({large}) translate(-12 -12)",
            n(self.x),
            n(self.y)
        );
        path(STAR, &format!(r#"transform="{there}" {}"#, filled(self.color, much)))
    }

    fn bubble(&self) -> String {
        let Self {
            x,
            y,
            near,
            some,
            color,
            ..
        } = *self;
        let size = 5.0 + 11.0 * near + 9.0 * some;
        let much = 0.3 + 0.3 * near;
        let skin = format!(
            r#"{} stroke="{color}" stroke-opacity="{}""#,
            filled(color, much * 0.16),
            n(much)
        );
        [
            disc(x, y, size / 2.0, &skin),
            disc(x - size * 0.2, y - size * 0.2, size * 0.1, &filled(color, much)),
        ]
        .concat()
    }

    /// What glows, with less and less light round it.
    fn glow(&self, size: f64, much: f64) -> String {
        [
            self.disk(size * 5.0, much * 0.1),
            self.disk(size * 2.6, much * 0.2),
            self.disk(size, much),
        ]
        .concat()
    }
}

/// Those that are a picture or a disk each. What is further back is smaller and paler.
fn flakes(frame: &Frame, weather: &str, amount: f64, colors: &[String; 3]) -> String {
    let mut throws = dice_of(&format!("{weather} in the air"));
    let many = saturating_usize(many_of(frame, many_in(weather), amount));
    let mut drawn = String::new();
    for nth in 0..many {
        let near = nearest_f64(nth % 3) / 2.0;
        let x = throws.next() * frame.wide;
        let y = throws.next() * frame.high;
        let (some, tinted, turn) = (throws.next(), throws.next(), throws.whole(0.0, 359.0));
        let color = &colors[usize::from(tinted > 0.45) + usize::from(tinted > 0.8)];
        let flake = Flake {
            x,
            y,
            near,
            some,
            turn,
            color,
        };
        drawn += &match weather {
            "petals" => flake.shape(PETAL, 9.0 + 5.0 * near, 0.45 + 0.4 * near, 0.35 + 0.65 * some),
            "leaves" => flake.shape(LEAF, 13.0 + 5.0 * near, 0.45 + 0.4 * near, 0.35 + 0.65 * some),
            "stars" => flake.star(nth),
            "bubbles" => flake.bubble(),
            "fireflies" => flake.glow(3.0 + 1.4 * near, some * some),
            // An ember goes out on its way up.
            "embers" => flake.glow(1.8 + 1.8 * near, (y / frame.high) * (0.4 + 0.5 * some)),
            _ => flake.disk(2.2 + 3.0 * near + some, 0.35 + 0.45 * near),
        };
    }
    drawn
}

/// Lines, a little aslant.
fn rain(frame: &Frame, amount: f64, color: &str) -> String {
    let mut throws = dice_of("rain in the air");
    let slant = 0.16;
    let each = saturating_usize((many_of(frame, many_in("rain"), amount) / 3.0).ceil());
    let mut drawn = String::new();
    for near in [0.0, 0.5, 1.0] {
        let mut lines = String::new();
        for _ in 0..each {
            let long = 9.0 + 11.0 * near + 5.0 * throws.next();
            let y = throws.next() * (frame.high + 60.0) - 30.0;
            let x = throws.next() * (frame.wide + slant * frame.high) - slant * y;
            let _ = write!(lines, "M{} {}l{} {}", n(x), n(y), n(-long * slant), n(long));
        }
        drawn += &path(&lines, &lined(color, 0.8 + 0.5 * near, 0.16 + 0.24 * near));
    }
    drawn
}

/// The letters that fall.
const LETTERS: [&str; 26] = [
    "0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "A", "B", "C", "D", "E", "F", "<", ">", "/", "{", "}", "=", "+",
    "*", ";", ":",
];

/// Letters that fall in columns, the lowest of each the brightest.
fn code(frame: &Frame, amount: f64, colors: &[String; 3]) -> String {
    let mut throws = dice_of("code in the air");
    let (across, down) = (15.0, 17.0);
    let mut drawn = String::new();
    for column in 0..saturating_usize((frame.wide / across).ceil()) {
        let is_there = throws.does(0.25 + 0.7 * amount);
        let long = throws.whole(7.0, 19.0);
        let foot = throws.whole(0.0, (frame.high / down).ceil() + long);
        for nth in 0..saturating_usize(long) {
            let letter = throws.one(&LETTERS);
            let far = nearest_f64(nth);
            let y = (foot - far) * down;
            if !is_there || y < 0.0 || y > frame.high + down {
                continue;
            }
            let (much, color) = if nth == 0 {
                (0.8, &colors[1])
            } else {
                (0.5 * (1.0 - far / long), &colors[0])
            };
            let paint = filled(color, js::round(much * 20.0) / 20.0);
            let words = Words {
                paint: Some(&paint),
                font: Some("Cascadia Mono"),
                ..Words::sized(13.0)
            };
            drawn += &say(letter, nearest_f64(column) * across, y, words);
        }
    }
    drawn
}

// ----------------------------------------------------------------------------------------------------------- Film

/// What is painted all over the window with what is called `id`, of which so `much` is seen.
fn over(frame: &Frame, id: &str, much: f64) -> String {
    let all = rect(0.0, 0.0, frame.wide, frame.high, 0.0, &format!(r#"fill="url(#{id})""#));
    format!(r#"<g opacity="{}">{all}</g>"#, js::text(much))
}

/// What is `inside` as a tile of this size, by the name `id`.
fn tiled(frame: &Frame, id: &str, [across, down]: [f64; 2], inside: &str) {
    let size = format!(r#"width="{}" height="{}""#, js::text(across), js::text(down));
    let tile = format!(r#"<pattern id="{id}" {size} patternUnits="userSpaceOnUse">{inside}</pattern>"#);
    frame.look.defs.set(id, tile);
}

/// The edges of the window in the dark.
fn edges(frame: &Frame, much: f64) -> String {
    let stops = (0..=12_u32).map(|step| {
        let at = f64::from(step) / 12.0;
        format!(
            r#"<stop offset="{}" stop-opacity="{}"/>"#,
            n(0.438 + at * 0.562),
            n(at * at * (3.0 - 2.0 * at))
        )
    });
    let stops: String = stops.collect();
    let way = format!(r#"<radialGradient id="edges" r=".707">{stops}</radialGradient>"#);
    frame.look.defs.set("edges", way);
    over(frame, "edges", much)
}

/// What lies over all of the window.
#[must_use]
pub fn film_in(frame: &Frame) -> String {
    let by_side = |dark: f64, light: f64| if frame.look.is_dark { dark } else { light };
    match frame.look.chosen("film") {
        "vignette" => edges(frame, by_side(0.55, 0.2)),
        "scan" => {
            let line = rect(0.0, 0.0, 40.0, 0.83, 0.0, "");
            let paler = rect(0.0, 0.83, 40.0, 0.83, 0.0, &filled(BLACK, 0.35));
            tiled(frame, "scan", [40.0, 2.5], &[line, paler].concat());
            [
                over(frame, "scan", by_side(0.2, 0.055)),
                edges(frame, by_side(0.32, 0.08)),
            ]
            .concat()
        }
        "grain" => {
            let mut throws = dice_of("grain");
            let (side, dots) = (180.0, 7000);
            let mut ways = String::new();
            for color in [BLACK, WHITE] {
                let mut some = String::new();
                for _ in 0..dots {
                    let (x, y) = (throws.whole(0.0, side - 1.0), throws.whole(0.0, side - 1.0));
                    let _ = write!(some, "M{} {}h1v1h-1z", js::text(x), js::text(y));
                }
                ways += &path(&some, &filled(color, 1.0));
            }
            tiled(frame, "grain", [side, side], &ways);
            over(frame, "grain", by_side(0.09, 0.07))
        }
        _ => String::new(),
    }
}
