//! What goes with a look when it becomes a theme of its own: the tags that others find it by, and the side it is
//! made for.

use super::check::{ready, text_of};
use super::color::{Lch, lch_of, middle};
use super::js;
use super::modes::of;
use super::options::{Usual, option};
use super::theme::{Seen, Theme, side_of, style_of};
use crate::english;
use serde_json::{Map, Value as Json};

/// The most tags that a theme can have.
pub const MOST_TAGS: usize = 5;

/// What a side of `theme` says of how it looks: what its style says, and over that what the side itself says.
pub(super) fn style_on(theme: &Theme, is_dark: bool) -> Map<String, Json> {
    let mut style = style_of(theme).clone();
    for (key, value) in side_of(theme, is_dark) {
        style.insert(key.clone(), value.clone());
    }
    style
}

/// What `style` has chosen for `key`, or what is usual where it says nothing. That can be something that is no
/// word.
pub(super) fn chosen<'style>(style: &'style Map<String, Json>, key: &str) -> Option<&'style str> {
    match style.get(key) {
        None | Some(Json::Null) => match option(key)?.usual {
            Usual::Text(usual) => Some(usual),
            _ => None,
        },
        Some(Json::String(text)) => Some(text),
        Some(_) => None,
    }
}

/// What there is to know of a look for its tags.
struct Look {
    is_dark: bool,
    window: Lch,
    sheet: Lch,
    accent: Lch,
    /// Its fonts, by their names.
    fonts: String,
    has_stickers: bool,
    /// What it says of how it looks.
    style: Map<String, Json>,
}

impl Look {
    /// Whether its option `key` is one of `values`, which have a space between them.
    fn is(&self, key: &str, values: &str) -> bool {
        let said = chosen(&self.style, key);
        values.split(' ').any(|value| Some(value) == said)
    }
}

/// What speaks for a tag, and how much.
type Signs = Vec<(bool, f64)>;

/// What finds in a look all that speaks for a tag.
type SignsOf = fn(&Look) -> Signs;

/// From how strong on a color is one, and not a gray that leans to it.
const COLORED: f64 = 0.02;

fn is_warm(Lch { c, h, .. }: Lch) -> bool {
    c >= COLORED && (h < 115.0 || h > 340.0)
}

fn is_cold(Lch { c, h, .. }: Lch) -> bool {
    c >= COLORED && h > 170.0 && h < 295.0
}

fn is_pink(Lch { l, c, h }: Lch) -> bool {
    l > 0.6 && c > 0.08 && (h > 320.0 || h < 25.0)
}

/// What is in the name of a font that is of an old kind, in small letters.
const OLD_FONTS: [&str; 8] = [
    "georgia",
    "cambria",
    "palatino",
    "sitka",
    "constantia",
    "antiqua",
    "garamond",
    "times",
];

/// Whether one of the fonts that `fonts` names is of an old kind, however its name is written.
fn has_old_font(fonts: &str) -> bool {
    let small = fonts.to_ascii_lowercase();
    OLD_FONTS.iter().any(|name| small.contains(name))
}

/// The tags that themes are looked for with, in the words that all themes have, and what speaks for each.
const SIGNS_OF: [(&str, SignsOf); 14] = [
    (english!("light"), |look| vec![(!look.is_dark, 2.0)]),
    (english!("dark"), |look| vec![(look.is_dark, 2.0)]),
    (english!("calm"), |look| {
        vec![
            (look.window.c < 0.05 && look.accent.c < 0.13, 0.7),
            (look.is("motion", "slow"), 0.3),
        ]
    }),
    (english!("colorful"), |look| {
        vec![
            (look.window.c > 0.06, 0.6),
            (look.accent.c > 0.17, 0.3),
            (look.is("names", "kinds"), 0.2),
        ]
    }),
    (english!("cute"), |look| {
        vec![
            (look.is("corners", "round full"), 0.3),
            (is_pink(look.accent), 0.3),
            (look.is("tones", "pastel"), 0.3),
            (look.has_stickers, 0.3),
        ]
    }),
    (english!("minimal"), |look| {
        vec![
            (
                ["scene", "pattern", "weather"].iter().all(|key| look.is(key, "none")),
                0.4,
            ),
            (look.window.c < COLORED, 0.1),
            (look.is("lines", "none"), 0.2),
            (look.is("icons", "line"), 0.3),
        ]
    }),
    (english!("retro"), |look| {
        vec![
            (look.is("icons", "pixel block"), 0.7),
            (look.is("film", "scan"), 0.5),
            (look.is("scene", "sunset rays shapes"), 0.3),
            (look.is("weather", "code"), 0.3),
        ]
    }),
    (english!("nature"), |look| {
        vec![
            (
                look.is("scene", "peaks dunes forest meadow sea reef clouds blossom"),
                1.0,
            ),
            (look.is("weather", "snow rain petals leaves fireflies"), 0.6),
        ]
    }),
    (english!("night"), |look| {
        vec![
            (look.is_dark, 0.2),
            (
                look.is_dark && look.is("scene", "city rooftops planets peaks sunset"),
                0.6,
            ),
            (look.is_dark && look.is("weather", "stars fireflies"), 0.5),
            (look.is_dark && is_cold(look.window), 0.4),
        ]
    }),
    (english!("neon"), |look| {
        vec![
            (look.is("icons", "neon"), 1.0),
            (look.is_dark && look.accent.c > 0.19, 0.6),
        ]
    }),
    (english!("paper"), |look| {
        let Lch { l, c, h } = look.sheet;
        vec![
            (look.is("icons", "sketch"), 0.4),
            (l > 0.9 && c >= 0.008 && h > 50.0 && h < 115.0, 0.5),
            (look.is("film", "grain"), 0.3),
            (look.is("pattern", "lines grid"), 0.2),
            (has_old_font(&look.fonts), 0.4),
        ]
    }),
    (english!("space"), |look| {
        vec![(look.is("scene", "planets"), 1.2), (look.is("weather", "stars"), 0.6)]
    }),
    (english!("warm"), |look| {
        vec![(is_warm(look.window), 0.5), (is_warm(look.accent), 0.4)]
    }),
    (english!("cold"), |look| {
        vec![(is_cold(look.window), 0.5), (is_cold(look.accent), 0.4)]
    }),
];

/// All of these tags.
pub const TAGS: [&str; 14] = {
    let mut tags = [""; 14];
    let mut at = 0;
    while at < tags.len() {
        tags[at] = SIGNS_OF[at].0;
        at += 1;
    }
    tags
};

/// From how many points on a tag goes with a look.
const FITS: f64 = 0.6;

/// A tag, how much speaks for it, and whether it goes with a look.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tag {
    /// The word that themes are looked for with.
    pub tag: &'static str,
    /// How much speaks for it.
    pub points: f64,
    /// Whether it goes with the look.
    pub fits: bool,
}

/// What `value` counts as where it is compared with a number.
fn number_of(value: &Json) -> f64 {
    match value {
        Json::Null => 0.0,
        Json::Bool(flag) => f64::from(u8::from(*flag)),
        Json::Number(number) => number.as_f64().unwrap_or(f64::NAN),
        other => js::number(&text_of(other)),
    }
}

/// Whether `value` is something that has a length, and more than none: a list with something in it.
fn has_some(value: Option<&Json>) -> bool {
    match value {
        Some(Json::Array(list)) => !list.is_empty(),
        Some(Json::String(text)) => !text.is_empty(),
        Some(Json::Object(all)) => all.get("length").is_some_and(|length| number_of(length) > 0.0),
        _ => false,
    }
}

/// All usual tags for a side of `theme`, of which all colors are `seen`: those that go with it best are the first.
#[must_use]
pub fn tags_for(theme: &Theme, is_dark: bool, seen: &Seen) -> Vec<Tag> {
    let style = style_on(theme, is_dark);
    let [window, sheet, accent] = ["window", "sheet", "accent"].map(|key| lch_of(&middle(of(seen, key))));
    let font = |key: &str| theme.get(key).map(text_of).unwrap_or_default();
    let look = Look {
        is_dark,
        window,
        sheet,
        accent,
        fonts: format!("{} {}", font("font"), font("headFont")),
        has_stickers: has_some(style.get("stickers")),
        style,
    };
    let points = |signs: Signs| {
        let counted = signs
            .into_iter()
            .map(|(is_there, points)| if is_there { points } else { 0.0 });
        counted.fold(0.0, |sum, points| sum + points)
    };
    let mut tags: Vec<(&str, f64)> = SIGNS_OF
        .iter()
        .map(|(tag, signs_of)| (*tag, points(signs_of(&look))))
        .collect();
    tags.sort_by(|one, other| other.1.total_cmp(&one.1));
    let tagged = tags.into_iter().map(|(tag, points)| Tag {
        tag,
        points,
        fits: points >= FITS,
    });
    tagged.collect()
}

/// What a side has to be for the theme to be made for it: it has its own colors, and what is on it can be seen.
const GOOD: [&[&str]; 2] = [&["sides", "reads", "folders"], &["sides"]];

/// The side that `theme` is made for, or `None` when it is as good on both.
#[must_use]
pub fn made_for(theme: &Theme, light: &Seen, dark: &Seen) -> Option<&'static str> {
    let missing_on = |mode: Option<&str>| {
        let mut theme = theme.clone();
        match mode {
            Some(mode) => {
                theme.insert("mode".into(), Json::from(mode));
            }
            None => {
                theme.shift_remove("mode");
            }
        }
        let all = ready(&theme, light, dark, &[]);
        let missing = all.into_iter().filter(|point| !point.is_done).map(|point| point.id);
        missing.collect::<Vec<_>>()
    };
    let [both, on_light, on_dark] = [missing_on(None), missing_on(Some("light")), missing_on(Some("dark"))];
    for asked in GOOD {
        let is_good = |missing: &[&str]| !missing.iter().any(|id| asked.contains(id));
        if is_good(&both) {
            return None;
        }
        if is_good(&on_light) != is_good(&on_dark) {
            return Some(if is_good(&on_light) { "light" } else { "dark" });
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::making::seen::seen_of;

    /// The tags of a side of `theme` as the script's list has them: each with its points, and a mark where it fits.
    /// Where the list isn't whole, it has only those that something speaks for.
    fn tagged(theme: &Theme, is_dark: bool, is_whole: bool) -> String {
        let tags = tags_for(theme, is_dark, &seen_of(theme, is_dark));
        let told = tags.iter().filter(|tag| is_whole || tag.points > 0.0).map(|tag| {
            let mark = if tag.fits { "!" } else { "" };
            format!("{}={}{mark}", tag.tag, js::text(tag.points))
        });
        told.collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn a_look_gets_the_tags_and_the_side_that_the_script_gives_it() {
        let gold = include_str!("gold/basex_fits.txt").replace("\r\n", "\n");
        let mut count = 0;
        for (nth, line) in gold.trim_end_matches('\n').split('\n').enumerate() {
            let parts: Vec<&str> = line.split('\t').collect();
            let at = format!("line {}: {}", nth + 1, parts[1]);
            if parts[0] == "all" {
                assert_eq!(format!("{MOST_TAGS} {}", TAGS.join(" ")), parts[1], "{at}");
                continue;
            }
            let theme: Theme = serde_json::from_str(parts[1]).expect("a theme");
            let found: Vec<&str> = parts[2].split(" ## ").collect();
            let is_whole = parts[0] == "whole";
            assert_eq!(tagged(&theme, false, is_whole), found[0], "{at}");
            assert_eq!(tagged(&theme, true, is_whole), found[2], "{at}");
            // The script takes stickers that are no list for one, and stops at them.
            if found[4] != "throws" {
                let made = made_for(&theme, &seen_of(&theme, false), &seen_of(&theme, true));
                assert_eq!(made.unwrap_or("undefined"), found[4], "{at}");
                count += 1;
            }
        }
        assert!(count > 140, "{count}");
    }
}
