//! A theme that goes with the day: other colors at dawn than at noon, and the light of evening before the night.
//!
//! A [`DayCycle`] is a few times of day, each with the colors that the theme has then where they are not its own. In
//! between, the colors are on their way from one to the next. Nothing of it knows where anybody is: the time is the
//! one on the clock.

use super::{Color, ColorSpace, Fill, Hues, Palette, Style};
use crate::num::{nearest_f32, saturating_u8, saturating_u16};
use crate::store::lenient_deserialize;
use crate::wallpaper::Percent;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;

/// How many minutes a day has.
const DAY: u16 = 24 * 60;

/// What a theme is like at one time of day.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CycleStop {
    /// The time, in minutes after midnight.
    pub minute: u16,
    /// The colors it has in the light then, where they are not the theme's own.
    pub light: Palette,
    /// Those in the dark.
    pub dark: Palette,
    /// How strong the light behind the window is then.
    pub glow_strength: Option<Percent>,
    /// How plain the scene is.
    pub scene_strength: Option<Percent>,
    /// How plain the pattern is.
    pub pattern_strength: Option<Percent>,
    /// How much weather there is.
    pub weather_strength: Option<Percent>,
    /// How much of the window is seen through the files' sheet.
    pub see_through: Option<Percent>,
}

/// The minute of the day an hour is that a file says: `6.5` is half past six.
///
/// # Errors
/// Where it says no number.
fn minute_of(raw: Value) -> Result<u16, ()> {
    let hour: f64 = serde_json::from_value(raw).map_err(|_| ())?;
    if !hour.is_finite() {
        return Err(());
    }
    Ok(saturating_u16((hour.rem_euclid(24.) * 60.).round()) % DAY)
}

lenient_deserialize!(CycleStop {
    "hour" => minute with minute_of,
    "light" => light,
    "dark" => dark,
    "glowStrength" => glow_strength,
    "sceneStrength" => scene_strength,
    "patternStrength" => pattern_strength,
    "weatherStrength" => weather_strength,
    "seeThrough" => see_through,
});

impl Serialize for CycleStop {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap as _;
        let mut out = serializer.serialize_map(None)?;
        out.serialize_entry("hour", &(f64::from(self.minute) / 60.))?;
        for (key, colors) in [("light", &self.light), ("dark", &self.dark)] {
            if *colors != Palette::default() {
                out.serialize_entry(key, colors)?;
            }
        }
        let strengths = [
            ("glowStrength", self.glow_strength),
            ("sceneStrength", self.scene_strength),
            ("patternStrength", self.pattern_strength),
            ("weatherStrength", self.weather_strength),
            ("seeThrough", self.see_through),
        ];
        for (key, strength) in strengths {
            if let Some(strength) = strength {
                out.serialize_entry(key, &strength)?;
            }
        }
        out.end()
    }
}

impl CycleStop {
    /// The colors it has in the `dark`, or in the light.
    #[must_use]
    pub const fn palette(&self, dark: bool) -> &Palette {
        if dark { &self.dark } else { &self.light }
    }
}

/// The times of day a theme is another at, in their order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DayCycle {
    /// Two to six of them, the earliest first.
    stops: Vec<CycleStop>,
}

impl DayCycle {
    /// The fewest times of day one has, and the most.
    pub const STOPS: std::ops::RangeInclusive<usize> = 2..=6;

    /// The cycle through `stops`. `None` where fewer than two of them are at a time of their own.
    #[must_use]
    pub fn new(stops: impl IntoIterator<Item = CycleStop>) -> Option<Self> {
        let mut kept: Vec<CycleStop> = Vec::new();
        for stop in stops {
            let stop = CycleStop {
                minute: stop.minute % DAY,
                ..stop
            };
            if kept.len() < *Self::STOPS.end() && kept.iter().all(|other| other.minute != stop.minute) {
                kept.push(stop);
            }
        }
        kept.sort_by_key(|stop| stop.minute);
        (kept.len() >= *Self::STOPS.start()).then_some(Self { stops: kept })
    }

    /// Its times of day, the earliest first.
    #[must_use]
    pub fn stops(&self) -> &[CycleStop] {
        &self.stops
    }

    /// The two times of day that `minute` after midnight is between, and how far from the first to the second it is:
    /// 0 to 1.
    #[must_use]
    pub fn around(&self, minute: u16) -> (&CycleStop, &CycleStop, f32) {
        let minute = minute % DAY;
        let after = self.stops.iter().position(|stop| stop.minute > minute);
        let later = after.unwrap_or(0);
        let earlier = later.checked_sub(1).unwrap_or(self.stops.len() - 1);
        let (from, to) = (&self.stops[earlier], &self.stops[later]);
        let since = |start: u16, end: u16| (end + DAY - start) % DAY;
        let whole = match since(from.minute, to.minute) {
            0 => DAY,
            whole => whole,
        };
        (from, to, nearest_f32(since(from.minute, minute)) / nearest_f32(whole))
    }

    /// `style` as it is `minute` after midnight: its colors and its strengths on their way from what the time before
    /// says to what the next one says.
    #[must_use]
    pub fn at(&self, style: &Style, minute: u16) -> Style {
        let (from, to, share) = self.around(minute);
        let strength = |own: Percent, from: Option<Percent>, to: Option<Percent>| {
            let (from, to) = (from.unwrap_or(own).share(), to.unwrap_or(own).share());
            Percent::new(saturating_u8(((from + (to - from) * share) * 100.).round()))
        };
        let mut now = style.clone();
        now.light = between(&style.light, &from.light, &to.light, f64::from(share));
        now.dark = between(&style.dark, &from.dark, &to.dark, f64::from(share));
        now.glow.strength = strength(style.glow.strength, from.glow_strength, to.glow_strength);
        now.glow.through = strength(style.glow.through, from.see_through, to.see_through);
        now.scene.strength = strength(style.scene.strength, from.scene_strength, to.scene_strength);
        now.texture.strength = strength(style.texture.strength, from.pattern_strength, to.pattern_strength);
        now.sky.strength = strength(style.sky.strength, from.weather_strength, to.weather_strength);
        now.cycle = None;
        now
    }

    /// How long the colors stay what they are before they are worked out again, in seconds: nobody sees a minute of
    /// an hour's way.
    pub const STEP: u64 = 60;

    /// The minute of the day it is on this PC's clock: 0 at midnight.
    #[must_use]
    pub fn minute_now() -> u16 {
        use chrono::Timelike as _;
        let now = chrono::Local::now();
        u16::try_from(now.hour() * 60 + now.minute()).unwrap_or_default() % DAY
    }
}

impl Serialize for DayCycle {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap as _;
        let mut out = serializer.serialize_map(Some(1))?;
        out.serialize_entry("stops", &self.stops)?;
        out.end()
    }
}

impl<'de> Deserialize<'de> for DayCycle {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let said = Value::deserialize(deserializer)?;
        let stops = said.get("stops").and_then(Value::as_array);
        // A time of day is at an hour: one that says none, or none that is a number, is no time.
        let has_hour = |stop: &&Value| stop.get("hour").and_then(Value::as_f64).is_some_and(f64::is_finite);
        let stops = stops.into_iter().flatten().filter(has_hour);
        let stops = stops.filter_map(|stop| CycleStop::deserialize(stop).ok());
        Self::new(stops).ok_or_else(|| serde::de::Error::custom("a day has two to six times of its own"))
    }
}

/// The fill `share` of the way from `from` to `to`, as the eye mixes colors. One of more than two colors can't be
/// mixed with another stop by stop: there it is the nearer of the two.
fn mixed(from: Fill, to: Fill, share: f64) -> Fill {
    if from.is_rich() || to.is_rich() {
        return if share < 0.5 { from } else { to };
    }
    let mix = |from: Color, to: Color| ColorSpace::Oklab.mix(from, to, share);
    let first = mix(from.first(), to.first());
    let angle = match (from.second(), to.second()) {
        (None, None) => return Fill::plain(first),
        (Some(_), None) => from.angle(),
        (None, Some(_)) => to.angle(),
        // The short way round.
        (Some(_), Some(_)) => {
            let turn = (f64::from(to.angle()) - f64::from(from.angle()) + 180.).rem_euclid(360.) - 180.;
            saturating_u16((f64::from(from.angle()) + turn * share).rem_euclid(360.).round()) % 360
        }
    };
    Fill::two(first, mix(from.ends().1, to.ends().1), angle)
}

/// The colors `share` of the way from what `from` says to what `to` says, each of the two with the colors of `own`
/// where it says none. What is no color, as the scene, is what `from` says until the time of `to` has come.
fn between(own: &Palette, from: &Palette, to: &Palette, share: f64) -> Palette {
    // What only one of the two says is there from the nearer one on.
    let is_early = share < 0.5;
    let fill = |of: fn(&Palette) -> Option<Fill>| {
        let (from, to) = (of(from).or_else(|| of(own)), of(to).or_else(|| of(own)));
        match (from, to) {
            (Some(from), Some(to)) => Some(mixed(from, to, share)),
            (from, to) => {
                if is_early {
                    from
                } else {
                    to
                }
            }
        }
    };
    let color = |of: fn(&Palette) -> Option<Color>| {
        let (from, to) = (of(from).or_else(|| of(own)), of(to).or_else(|| of(own)));
        match (from, to) {
            (Some(from), Some(to)) => Some(ColorSpace::Oklab.mix(from, to, share)),
            (from, to) => {
                if is_early {
                    from
                } else {
                    to
                }
            }
        }
    };
    Palette {
        window: fill(|colors| colors.window),
        title: fill(|colors| colors.title),
        sidebar: fill(|colors| colors.sidebar),
        sheet: fill(|colors| colors.sheet),
        head: fill(|colors| colors.head),
        toolbar: fill(|colors| colors.toolbar),
        preview: fill(|colors| colors.preview),
        panel: fill(|colors| colors.panel),
        card: fill(|colors| colors.card),
        text: color(|colors| colors.text),
        quiet: color(|colors| colors.quiet),
        accent: fill(|colors| colors.accent),
        selection: fill(|colors| colors.selection),
        line: fill(|colors| colors.line),
        drive_bar: color(|colors| colors.drive_bar),
        folder: color(|colors| colors.folder),
        hues: Hues {
            red: color(|colors| colors.hues.red),
            orange: color(|colors| colors.hues.orange),
            yellow: color(|colors| colors.hues.yellow),
            green: color(|colors| colors.hues.green),
            teal: color(|colors| colors.hues.teal),
            blue: color(|colors| colors.hues.blue),
            purple: color(|colors| colors.hues.purple),
            pink: color(|colors| colors.hues.pink),
        },
        glow: fill(|colors| colors.glow),
        pattern_color: color(|colors| colors.pattern_color),
        weather_color: color(|colors| colors.weather_color),
        scene: from.scene.or(own.scene),
        pattern: from.pattern.or(own.pattern),
        weather: from.weather.or(own.weather),
        syntax: from.syntax.or(own.syntax),
        treemap: from.treemap.or(own.treemap),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::style::Scene;
    use serde_json::json;

    fn cycle(said: Value) -> Option<DayCycle> {
        serde_json::from_value(said).ok()
    }

    fn day() -> DayCycle {
        cycle(json!({"stops": [
            {"hour": 18.5, "dark": {"window": "#402010", "scene": "sunset"}, "glowStrength": 90},
            {"hour": 6, "dark": {"window": "#102040", "accent": "#ff8800 to #ffcc00 at 90"}, "glowStrength": 30},
            {"hour": 12, "light": {"window": "#ffffff"}},
        ]}))
        .unwrap()
    }

    #[test]
    fn a_day_is_two_to_six_times_each_at_its_own_hour() {
        let day = day();
        let minutes: Vec<u16> = day.stops().iter().map(|stop| stop.minute).collect();
        assert_eq!(minutes, [360, 720, 1110], "the earliest first");
        assert_eq!(cycle(json!({"stops": [{"hour": 6}]})), None);
        assert_eq!(
            cycle(json!({"stops": [{"hour": 6}, {"hour": 30}]})),
            None,
            "30 is 6 again"
        );
        assert_eq!(
            cycle(json!({"stops": [{"hour": 6}, {"dark": {}}, {"hour": "noon"}]})),
            None
        );
        assert_eq!(cycle(json!("always")), None);
        let many: Vec<Value> = (0..9).map(|hour| json!({"hour": hour})).collect();
        assert_eq!(cycle(json!({"stops": many})).unwrap().stops().len(), 6);
        let written = serde_json::to_value(&day).unwrap();
        assert_eq!(written["stops"][2]["hour"], 18.5);
        assert_eq!(
            written["stops"][1],
            json!({"hour": 12.0, "light": {"window": "#ffffff"}})
        );
        assert_eq!(cycle(written), Some(day));
    }

    #[test]
    fn the_time_is_between_two_of_them_and_goes_round_at_midnight() {
        let day = day();
        let around = |minute: u16| {
            let (from, to, share) = day.around(minute);
            (from.minute, to.minute, (share * 100.).round())
        };
        assert_eq!(around(360), (360, 720, 0.));
        assert_eq!(around(540), (360, 720, 50.));
        assert_eq!(around(1110), (1110, 360, 0.));
        // From half past six in the evening to six in the morning is eleven and a half hours.
        assert_eq!(around(0), (1110, 360, 48.));
        assert_eq!(around(1440 + 359), (1110, 360, 100.));
    }

    #[test]
    fn the_colors_are_on_their_way_from_one_time_to_the_next() {
        let day = day();
        let theme: Style = serde_json::from_value(json!({"dark": {"window": "#000000"}, "glowStrength": 50})).unwrap();
        let window = |minute: u16| day.at(&theme, minute).dark.window.unwrap().first();
        assert_eq!(window(360), Color::parse("#102040").unwrap());
        // At noon it says nothing of the dark: that is the theme's own.
        assert_eq!(window(720), Color::BLACK);
        assert_eq!(window(1110), Color::parse("#402010").unwrap());
        let between = window(540);
        assert!(between != Color::BLACK && between.luminance() < Color::parse("#102040").unwrap().luminance());
        // What only one of the two says is there from the nearer one on.
        let accent = |minute: u16| day.at(&theme, minute).dark.accent;
        assert!(accent(400).is_some() && accent(700).is_none());
        // Strengths go with it, and what is no color waits for its time.
        let evening = day.at(&theme, 1110);
        assert_eq!(
            (evening.glow.strength.get(), evening.dark.scene),
            (90, Some(Scene::Sunset))
        );
        assert_eq!(day.at(&theme, 540).glow.strength.get(), 40);
        assert_eq!(day.at(&theme, 900).dark.scene, None);
        assert_eq!(
            day.at(&theme, 900).light.window.map(Fill::first),
            Some(Color::WHITE),
            "it is said by one alone"
        );
        assert_eq!(evening.cycle, None, "it is worked out once");
    }

    #[test]
    fn two_fills_are_mixed_where_they_can_be() {
        let fill = |text: &str| Fill::parse(text).unwrap();
        let half = mixed(fill("#000000 to #ff0000 at 350"), fill("#ffffff to #0000ff at 10"), 0.5);
        assert_eq!(half.angle(), 0, "the short way round");
        assert!(half.second().is_some());
        assert_eq!(mixed(fill("#000000"), fill("#ffffff"), 0.).first(), Color::BLACK);
        assert_eq!(mixed(fill("#000000"), fill("#ffffff"), 1.), fill("#ffffff"));
        let rich = fill("oklch(#ff0000, #00ff00, #0000ff) at 90");
        assert_eq!(mixed(fill("#000000"), rich, 0.4), fill("#000000"));
        assert_eq!(mixed(fill("#000000"), rich, 0.6), rich);
    }
}
