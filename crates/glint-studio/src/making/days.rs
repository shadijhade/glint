//! Ready days for a look: its own colors in another light at some times of the day.

use super::along::whole_key;
use super::color::{Lch, changed, color_of, lch_of, mixed};
use super::theme::{Seen, Sides, Theme, side_of, style_of, with_style};
use super::times::at_time;
use crate::english;
use crate::making::color::middle;
use crate::making::modes::of;
use glint_model::style::craft::day::{Shown, begun};
use glint_model::style::{Color, CycleStop, DayCycle, Fill, Palette};
use glint_model::wallpaper::Percent;
use serde_json::{Value as Json, json};
use std::fmt::Write as _;

/// What the light of one time does to a look.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Light {
    /// When it is: the hour and the minute.
    at: (u16, u16),
    /// Where its color is on the wheel.
    hue: f64,
    /// How far the window goes toward it, from 0 to 1, and how far the light behind the window does.
    window: f64,
    glow: f64,
    /// How much darker the window is then in the dark, from 0 to 1.
    darker: f64,
    /// How strong the light behind the window is, in percent.
    strength: u8,
}

/// A time at which a look has its own colors.
const fn own(hour: u16, minute: u16, strength: u8) -> Light {
    lit(hour, minute, 0.0, [0.0; 3], strength)
}

const fn lit(hour: u16, minute: u16, hue: f64, [window, glow, darker]: [f64; 3], strength: u8) -> Light {
    Light {
        at: (hour, minute),
        hue,
        window,
        glow,
        darker,
        strength,
    }
}

/// How a day goes by.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Goes {
    /// It doesn't.
    Never,
    /// As Glint begins one.
    AsGlint,
    /// Through these lights.
    Through(&'static [Light]),
    /// All that is behind the window gets fainter at night, and nothing changes its color.
    Fainter,
}

/// A day that is ready.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ready {
    /// What it is known by.
    pub id: &'static str,
    /// What it is called in English.
    pub label: &'static str,
    goes: Goes,
}

/// All of them. The first is no day at all.
pub static DAYS: [Ready; 8] = [
    Ready {
        id: "same",
        label: english!("The same all day"),
        goes: Goes::Never,
    },
    Ready {
        id: "glint",
        // For translators: a look whose colors change with the light of the day: rose, then gold, then blue.
        label: english!("As the light goes"),
        goes: Goes::AsGlint,
    },
    Ready {
        id: "rose",
        // For translators: a look that is rose in the morning and golden in the evening.
        label: english!("Rose and gold"),
        goes: Goes::Through(&[
            lit(5, 0, 290.0, [0.3, 0.5, 0.2], 35),
            lit(7, 0, 5.0, [0.4, 0.8, 0.0], 80),
            own(11, 30, 45),
            lit(18, 0, 75.0, [0.42, 0.9, 0.0], 90),
            lit(20, 30, 340.0, [0.38, 0.75, 0.1], 65),
            lit(23, 0, 290.0, [0.3, 0.5, 0.25], 35),
        ]),
    },
    Ready {
        id: "blue",
        // For translators: the time after sunset and before sunrise, when everything is blue. Photographers call it so.
        label: english!("Long blue hours"),
        goes: Goes::Through(&[
            lit(5, 30, 262.0, [0.42, 0.8, 0.1], 55),
            own(9, 0, 45),
            own(16, 0, 45),
            lit(18, 30, 250.0, [0.4, 0.8, 0.0], 70),
            lit(21, 30, 275.0, [0.5, 0.9, 0.25], 60),
        ]),
    },
    Ready {
        id: "candles",
        // For translators: a look that gets warmer in the evening, as candles do, so that one sleeps better.
        label: english!("By candlelight"),
        goes: Goes::Through(&[
            lit(5, 30, 45.0, [0.4, 0.8, 0.2], 55),
            own(8, 0, 45),
            own(17, 0, 45),
            lit(20, 0, 65.0, [0.35, 0.8, 0.05], 75),
            lit(22, 30, 48.0, [0.5, 0.9, 0.2], 70),
        ]),
    },
    Ready {
        id: "northern",
        // For translators: a look with green and purple light in the night sky.
        label: english!("Northern lights at night"),
        goes: Goes::Through(&[
            lit(3, 0, 305.0, [0.28, 0.95, 0.15], 95),
            lit(6, 0, 215.0, [0.18, 0.5, 0.0], 50),
            own(9, 0, 40),
            own(18, 0, 45),
            lit(21, 0, 165.0, [0.26, 0.95, 0.1], 90),
        ]),
    },
    Ready {
        id: "sea",
        // For translators: a look with the colors of a day at the sea: turquoise by day, coral in the evening.
        label: english!("A day at the sea"),
        goes: Goes::Through(&[
            lit(6, 30, 40.0, [0.25, 0.7, 0.0], 60),
            lit(12, 0, 205.0, [0.35, 0.6, 0.0], 45),
            lit(16, 0, 195.0, [0.3, 0.6, 0.0], 45),
            lit(19, 0, 32.0, [0.4, 0.9, 0.0], 85),
            lit(22, 30, 240.0, [0.4, 0.7, 0.2], 40),
        ]),
    },
    Ready {
        id: "quiet",
        // For translators: a look whose scene, weather and light are fainter at night.
        label: english!("Quiet nights"),
        goes: Goes::Fainter,
    },
];

/// How strong the color is that a light gives, where it is a color of its own.
const STRONG: f64 = 0.11;

/// `color` on its way to the hue of a light, as light as it is, or so much darker.
fn toward(color: Color, hue: f64, share: f64, darker: f64) -> Color {
    let own = color.hex();
    let l = lch_of(&own).l;
    let other = color_of(Lch { l, c: STRONG, h: hue });
    let made = changed(&mixed(&own, &other, share), |lch| Lch {
        l: l * (1.0 - darker),
        ..lch
    });
    Color::parse(&made).unwrap_or(color)
}

/// What a side of a look says for `key`, or is seen in: all of it, where that goes over into other colors.
fn whole(theme: &Theme, seen: &Seen, is_dark: bool, key: &str) -> Fill {
    let side = side_of(theme, is_dark);
    let mut names = whole_key(key).into_iter().chain([key]);
    let own = names.find_map(|name| Fill::parse(side.get(name)?.as_str()?));
    let shown = || Fill::parse(of(seen, key));
    own.or_else(shown).unwrap_or_else(|| Fill::plain(Color::BLACK))
}

/// The colors of one side in this light. A part of the window that has a color of its own goes along, and one that
/// follows from the window's doesn't have to say anything.
fn side_in(theme: &Theme, seen: &Seen, is_dark: bool, light: &Light) -> Palette {
    if light.window == 0.0 {
        return Palette::default();
    }
    let darker = if is_dark { light.darker } else { 0.0 };
    let said = side_of(theme, is_dark);
    let in_light = |key: &str, share: f64, darker: f64| {
        whole(theme, seen, is_dark, key).map(|color| toward(color, light.hue, share, darker))
    };
    let named = |key: &str, share: f64| {
        said.contains_key(key)
            .then(|| in_light(key, light.window * share, darker))
    };
    Palette {
        window: Some(in_light("window", light.window, darker)),
        title: named("title", 1.0),
        sidebar: named("sidebar", 1.0),
        head: named("head", 1.0),
        toolbar: named("toolbar", 1.0),
        // One reads for hours on it, so it stays more like it was.
        sheet: named("sheet", 0.6),
        preview: named("preview", 0.6),
        accent: Some(in_light("accent", light.window * 0.8, 0.0)),
        glow: Some(in_light("glow", light.glow, 0.0)),
        ..Palette::default()
    }
}

/// How strong something of a look is, of which its style says no more than this.
fn strength_of(theme: &Theme, key: &str, usual: f64) -> f64 {
    style_of(theme).get(key).and_then(Json::as_f64).unwrap_or(usual)
}

impl Ready {
    /// The day that it is for a look with these colors.
    fn cycle(&self, theme: &Theme, sides: &Sides) -> Option<DayCycle> {
        match self.goes {
            Goes::Never => None,
            Goes::AsGlint => {
                let shown = |is_dark: bool| {
                    let fill = |key: &str| whole(theme, sides.of(is_dark), is_dark, key);
                    Shown {
                        window: fill("window"),
                        accent: fill("accent"),
                        glow: fill("glow"),
                    }
                };
                Some(begun(shown(false), shown(true)))
            }
            Goes::Through(lights) => DayCycle::new(lights.iter().map(|light| CycleStop {
                minute: light.at.0 * 60 + light.at.1,
                light: side_in(theme, &sides.light, false, light),
                dark: side_in(theme, &sides.dark, true, light),
                glow_strength: Some(Percent::new(light.strength)),
                ..CycleStop::default()
            })),
            Goes::Fainter => {
                let at = |hour: u16, share: f64| {
                    let much = |key: &str| {
                        let own = strength_of(theme, key, 50.0);
                        Some(Percent::new(glint_model::num::saturating_u8((own * share).round())))
                    };
                    CycleStop {
                        minute: hour * 60,
                        glow_strength: much("glowStrength"),
                        scene_strength: much("sceneStrength"),
                        pattern_strength: much("patternStrength"),
                        weather_strength: much("weatherStrength"),
                        ..CycleStop::default()
                    }
                };
                DayCycle::new([at(5, 0.3), at(8, 1.0), at(19, 1.0), at(22, 0.3)])
            }
        }
    }

    /// `theme` with this day. `sides` are the colors that are seen.
    #[must_use]
    pub fn on(&self, theme: &Theme, sides: &Sides) -> Theme {
        let cycle = self.cycle(theme, sides).map(|cycle| json!(cycle));
        with_style(theme, [("cycle", cycle)])
    }

    /// Whether `theme` goes with this day.
    #[must_use]
    pub fn is_on(&self, theme: &Theme, sides: &Sides) -> bool {
        let read = |cycle: &Json| serde_json::from_value::<DayCycle>(cycle.clone()).ok();
        style_of(theme).get("cycle").and_then(read) == self.cycle(theme, sides)
    }
}

/// How large a day is drawn, and its shape.
const WIDE: f64 = 240.0;
const HIGH: f64 = 150.0;
/// How much wider its picture is than high.
pub const SHAPE: f64 = WIDE / HIGH;
/// How many times of it are drawn, from midnight to midnight. Between them it is on its way.
const TIMES: u16 = 48;

/// The day of `theme` on one side, from midnight at the left to midnight at the right: the window at each time, and in it
/// the accent, the light behind it and the way of the sun. The colors that nothing changes are `seen`.
#[must_use]
pub fn day_drawn(theme: &Theme, is_dark: bool, seen: &Seen, is_from_right: bool) -> String {
    let [mut windows, mut glows, mut accents] = [const { String::new() }; 3];
    for nth in 0..=TIMES {
        let then = at_time(theme, is_dark, nth * (24 * 60 / TIMES) % (24 * 60));
        let color = |key: &str| middle(&whole(&then, seen, is_dark, key).text());
        let strength = strength_of(&then, "glowStrength", 50.0) / 100.0;
        let at = super::js::fixed(f64::from(nth) / f64::from(TIMES), 4);
        for (all, key, much) in [
            (&mut windows, "window", 1.0),
            (&mut glows, "glow", strength * 0.6),
            (&mut accents, "accent", 1.0),
        ] {
            let (color, much) = (color(key), super::js::text(much));
            let _ = write!(
                all,
                "<stop offset=\"{at}\" stop-color=\"{color}\" stop-opacity=\"{much}\"/>"
            );
        }
    }
    let turned = if is_from_right {
        format!(" transform=\"translate({WIDE}) scale(-1 1)\"")
    } else {
        String::new()
    };
    let text = of(seen, "text");
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {WIDE} {HIGH}\" width=\"{WIDE}\" height=\"{HIGH}\">\
         <defs><linearGradient id=\"window\">{windows}</linearGradient><linearGradient id=\"glow\">{glows}</linearGradient>\
         <linearGradient id=\"accent\">{accents}</linearGradient><linearGradient id=\"down\" x2=\"0\" y2=\"1\">\
         <stop/><stop offset=\"1\" stop-color=\"#fff\"/></linearGradient><mask id=\"low\">\
         <path d=\"M0 0h{WIDE}v{HIGH}H0z\" fill=\"url(#down)\"/></mask></defs><g{turned}>\
         <path d=\"M0 0h{WIDE}v{HIGH}H0z\" fill=\"url(#window)\"/>\
         <path d=\"M0 0h{WIDE}v{HIGH}H0z\" fill=\"url(#glow)\" mask=\"url(#low)\"/>\
         <path d=\"M0 116C50 116 70 34 120 34S190 116 240 116\" fill=\"none\" stroke=\"{text}\" stroke-opacity=\".35\" \
         stroke-width=\"1.6\" stroke-dasharray=\".1 5\" stroke-linecap=\"round\"/>\
         <path d=\"M0 132h{WIDE}v6H0z\" fill=\"url(#accent)\"/></g></svg>"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::making::check::{pairs, unknown};
    use crate::making::famous::{FAMOUS, in_famous};
    use crate::making::seen::seen_of;
    use crate::making::theme::{is_same, plain};

    fn sides_of(theme: &Theme) -> Sides {
        Sides {
            light: seen_of(theme, false),
            dark: seen_of(theme, true),
        }
    }

    #[test]
    fn each_day_is_another_and_goes_again_without_a_trace() {
        let theme = plain("Mine");
        let sides = sides_of(&theme);
        for ready in &DAYS {
            let made = ready.on(&theme, &sides);
            assert_eq!(unknown(&made), [""; 0], "{}", ready.id);
            let on = DAYS.iter().filter(|other| other.is_on(&made, &sides));
            assert_eq!(on.map(|on| on.id).collect::<Vec<_>>(), [ready.id]);
            let [same, ..] = &DAYS;
            assert!(is_same(&same.on(&made, &sides), &theme));
        }
    }

    #[test]
    fn what_is_read_in_a_look_is_read_at_every_time_of_its_day() {
        let known = FAMOUS.iter().map(|colors| in_famous(&plain("Mine"), colors));
        for theme in known.chain([plain("Mine")]) {
            let sides = sides_of(&theme);
            for ready in &DAYS {
                let made = ready.on(&theme, &sides);
                for (hour, is_dark) in (0..24).flat_map(|hour| [(hour, false), (hour, true)]) {
                    let then = seen_of(&at_time(&made, is_dark, hour * 60), is_dark);
                    let (was, now) = (pairs(sides.of(is_dark), "sheet"), pairs(&then, "sheet"));
                    for (was, now) in was.iter().zip(&now) {
                        let is_worse = was.ratio >= was.least && now.ratio < now.least * 0.9;
                        assert!(!is_worse, "{} at {hour}, {is_dark}: {was:?} {now:?}", ready.id);
                    }
                }
            }
        }
    }
}
