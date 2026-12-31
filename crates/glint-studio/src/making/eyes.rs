//! A theme as others see it: those who see fewer colors, and everybody whose screen stands in the sun.

use super::color::{Rgb, distance, each_of, hex_of, is_fill, light, middle, rgb_of};
use super::letters;
use super::math;
use super::modes::{has_at, is_word, of, says};
use super::theme::{SIGNS, Seen, Theme, side_of, style_of, with_colors, with_style};
use crate::english;
use glint_model::cut::Cut;
use serde_json::Value as Json;

/// Somebody who sees colors otherwise, or a place where everybody does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Eye {
    /// What it is told from the others by.
    pub id: &'static str,
    /// What it is called for the person.
    pub label: &'static str,
    /// What it is like to see so.
    pub detail: &'static str,
    /// The sign for it, by its name at lucide.dev.
    pub icon: &'static str,
}

/// All that a theme can be looked at with.
pub const EYES: [Eye; 6] = [
    Eye {
        id: "no-red",
        label: english!("Without red"),
        icon: "cherry",
        detail: english!("Red is dark, and hard to tell from green. About 1 in 100 men see it this way."),
    },
    Eye {
        id: "no-green",
        label: english!("Without green"),
        icon: "leaf",
        detail: english!("Green and red look much the same. About 1 in 100 men see it this way."),
    },
    Eye {
        id: "no-blue",
        label: english!("Without blue"),
        icon: "droplet",
        detail: english!("Blue looks like green, and yellow like pink. Very few people see it this way."),
    },
    Eye {
        id: "no-color",
        label: english!("Without color"),
        icon: "contrast",
        detail: english!("Only light and dark are left, as in a black and white photo."),
    },
    Eye {
        id: "sun",
        label: english!("In bright sun"),
        icon: "sun",
        detail: english!("All colors are pale, and the dark ones look much the same."),
    },
    Eye {
        id: "blur",
        label: english!("Blurred"),
        icon: "glasses",
        detail: english!("Nothing small is left. What stands out now is what everybody sees first."),
    },
];

/// How much of the red, the green and the blue light each part gets for an eye that lacks one kind of cones, by
/// Machado, Oliveira and Fernandes, "A Physiologically-based Model for Simulation of Color Vision Deficiency", 2009.
const CONES: [(&str, [Rgb; 3]); 3] = [
    (
        "no-red",
        [
            [0.152_286, 1.052_583, -0.204_868],
            [0.114_503, 0.786_281, 0.099_216],
            [-0.003_882, -0.048_116, 1.051_998],
        ],
    ),
    (
        "no-green",
        [
            [0.367_322, 0.860_646, -0.227_968],
            [0.280_085, 0.672_501, 0.047_413],
            [-0.011_82, 0.042_94, 0.968_881],
        ],
    ),
    (
        "no-blue",
        [
            [1.255_528, -0.076_749, -0.178_779],
            [-0.078_411, 0.930_809, 0.147_602],
            [0.004_733, 0.691_367, 0.303_9],
        ],
    ),
];

/// How much light of the sun comes back from a screen, where 1 is what its white gives.
const SUN: f64 = 0.07;

/// From how far apart on two colors are told apart by anybody, and up to where they hardly are.
const APART: f64 = 0.1;
const NEAR: f64 = 0.05;

fn linear(part: f64) -> f64 {
    if part <= 0.040_45 {
        part / 12.92
    } else {
        math::pow((part + 0.055) / 1.055, 2.4)
    }
}

fn curved(part: f64) -> f64 {
    if part <= 0.003_130_8 {
        part * 12.92
    } else {
        1.055 * math::pow(part, 1.0 / 2.4) - 0.055
    }
}

/// The color that `eye` sees where others see `color`.
#[must_use]
pub fn through(eye: &str, color: &str) -> String {
    let [red, green, blue] = rgb_of(color).map(linear);
    let shown = |parts: Rgb| hex_of(parts.map(|part| curved(part.clamp(0.0, 1.0))));
    if let Some((_, cones)) = CONES.iter().find(|(id, _)| *id == eye) {
        return shown(cones.map(|[r, g, b]| r * red + g * green + b * blue));
    }
    if eye == "no-color" {
        return shown([light(color); 3]);
    }
    if eye == "sun" {
        return shown([red, green, blue].map(|part| (part + SUN) / (1.0 + SUN)));
    }
    color.to_owned()
}

/// The parts of the window that show what is behind them as long as a theme gives them no ground of their own.
const PARTS_ON_THE_WINDOW: [&str; 5] = ["title", "sidebar", "head", "toolbar", "preview"];

/// What a shape in a drawing is painted in: the words that a color comes after.
const PAINT: [&str; 3] = ["fill", "stroke", "stop-color"];

/// Where the blanks end that begin at `at`.
fn after_blanks(text: &str, at: usize) -> usize {
    let rest = text.get(at..).unwrap_or_default();
    at + rest.len() - rest.trim_start_matches(letters::is_space).len()
}

/// Where the color ends that begins at `at`: "#" and six or three digits, "white" or "black", and no letter after
/// it.
fn color_end(text: &str, at: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    let ends_at = |end: usize| bytes.get(end).is_none_or(|next| !is_word(*next));
    let has_digits = |count: usize| {
        let digits = bytes.get(at + 1..at + 1 + count);
        bytes.get(at) == Some(&b'#') && digits.is_some_and(|digits| digits.iter().all(u8::is_ascii_hexdigit))
    };
    let lengths = [6, 3]
        .into_iter()
        .filter(|count| has_digits(*count))
        .map(|count| 1 + count);
    let names = ["white", "black"]
        .into_iter()
        .filter(|name| has_at(text, at, name))
        .map(str::len);
    lengths.chain(names).map(|length| at + length).find(|end| ends_at(*end))
}

/// Where the color begins and ends that a shape is painted in, if the word for that begins at `start`:
/// `fill="#rrggbb"`, `stroke: white`.
fn paint_at(text: &str, start: usize) -> Option<(usize, usize)> {
    let bytes = text.as_bytes();
    let before = start.checked_sub(1).and_then(|at| bytes.get(at));
    if before.is_some_and(|sign| is_word(*sign)) {
        return None;
    }
    let word = PAINT.iter().find(|word| has_at(text, start, word))?;
    let sign = after_blanks(text, start + word.len());
    if !matches!(bytes.get(sign), Some(b'=' | b':')) {
        return None;
    }
    let quote = after_blanks(text, sign + 1);
    let has_quote = matches!(bytes.get(quote), Some(b'"' | b'\''));
    let color = after_blanks(text, quote + usize::from(has_quote));
    Some((color, color_end(text, color)?))
}

/// `theme` in the colors that `eye` sees, with those of its drawings, to be shown beside the theme itself. The
/// colors of its sides are `light` and `dark`.
#[must_use]
pub fn seen_through(theme: &Theme, eye: &str, light: &Seen, dark: &Seen) -> Theme {
    let see = |color: &str| through(eye, color);
    let colors_on = |is_dark: bool| {
        let named = side_of(theme, is_dark);
        let all = if is_dark { dark } else { light };
        let shown = all
            .iter()
            .filter(|(key, _)| named.get(*key).is_some_and(says) || !PARTS_ON_THE_WINDOW.contains(key));
        shown
            .map(|(key, fill)| (key.to_owned(), Some(each_of(fill, see))))
            .collect::<Vec<_>>()
    };
    let mut painted = theme.clone();
    let style = Json::Object(style_of(theme).clone());
    painted.insert("style".into(), repainted(&style, &see));
    let made = with_colors(&with_colors(&painted, false, colors_on(false)), true, colors_on(true));
    // The colors of other times of day and of kinds of places are changed already, and don't go along once more.
    with_style(
        &made,
        ["cycle", "moods"].map(|key| (key, style_of(&painted).get(key).cloned())),
    )
}

/// `value` with each color in it changed: one that stands alone, and those that drawings are painted in.
fn repainted(value: &Json, change: &impl Fn(&str) -> String) -> Json {
    match value {
        Json::String(text) if is_fill(text) && !text.starts_with(' ') && !text.ends_with(' ') => {
            Json::from(each_of(text, change))
        }
        Json::String(text) => Json::from(repainted_text(text, change)),
        Json::Array(list) => list.iter().map(|one| repainted(one, change)).collect(),
        Json::Object(all) => {
            let changed = all.iter().map(|(key, one)| (key.clone(), repainted(one, change)));
            Json::Object(changed.collect())
        }
        other => other.clone(),
    }
}

/// A drawing with each color changed that a shape in it is painted in.
fn repainted_text(text: &str, change: &impl Fn(&str) -> String) -> String {
    let mut made = String::with_capacity(text.len());
    let (mut done, mut at) = (0, 0);
    while at < text.len() {
        if let Some((color, end)) = paint_at(text, at) {
            made.push_str(text.cut(done..color));
            made.push_str(&change(&long_of(text.cut(color..end))));
            (done, at) = (end, end);
        } else {
            at += 1;
        }
    }
    made.push_str(text.cut(done..));
    made
}

/// "#rrggbb" for a color as drawings have it: "#fff" and "white" too.
fn long_of(color: &str) -> String {
    if color.len() == 4 {
        let twice = |sign: char| std::iter::repeat_n(sign, if sign.is_ascii_hexdigit() { 2 } else { 1 });
        return color.chars().flat_map(twice).collect();
    }
    match color.to_ascii_lowercase().as_str() {
        "white" => "#ffffff".to_owned(),
        "black" => "#000000".to_owned(),
        _ => color.to_owned(),
    }
}

/// Which of the signs' colors, the accent and the folders `eye` hardly tells apart though others do, nearest first.
#[must_use]
pub fn alike(seen: &Seen, eye: &str) -> Vec<(&'static str, &'static str)> {
    let keys: Vec<&'static str> = SIGNS.into_iter().chain(["accent", "folder"]).collect();
    let plain = |key: &str| middle(of(seen, key));
    let other = |key: &str| through(eye, &middle(of(seen, key)));
    let mut pairs = Vec::new();
    for (at, one) in keys.iter().enumerate() {
        for two in keys.iter().skip(at + 1) {
            let far = distance(&other(one), &other(two));
            if distance(&plain(one), &plain(two)) >= APART && far < NEAR {
                pairs.push(((*one, *two), far));
            }
        }
    }
    pairs.sort_by(|one, two| one.1.total_cmp(&two.1));
    pairs.into_iter().map(|(pair, _)| pair).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::making::chance::hash_of;
    use crate::making::color::lch_of;
    use crate::making::js;
    use crate::making::modes::plainly;
    use crate::making::seen::seen_of;
    use crate::making::theme::{palette_of, plain, with_style};
    use serde_json::json;

    #[test]
    fn red_is_what_the_paper_has_it_as_and_what_is_gray_stays_gray() {
        assert_eq!(through("no-red", "#ff0000"), "#6d5f00");
        assert_eq!(through("no-green", "#ff0000"), "#a39000");
        assert_eq!(through("no-blue", "#ff0000"), "#ff000f");
        for Eye { id, .. } in EYES {
            assert_eq!(through(id, "#ffffff"), "#ffffff");
            assert!(lch_of(&through(id, "#777777")).c < 0.005, "{id}");
        }
        assert!(lch_of(&through("no-color", "#ff7700")).c < 0.005);
    }

    #[test]
    fn in_the_sun_dark_colors_are_nearer_to_each_other() {
        let far = |eye: &str| distance(&through(eye, "#101820"), &through(eye, "#302018"));
        assert!(far("sun") < far("") * 0.7);
    }

    const DRAWING: &str = concat!(
        "<svg viewBox='0 0 9 9'><g id='aabbcc' fill='#ff0000'><path stroke='white' d='M1 1h3'/>",
        "<use href='#aabbcc'/></g></svg>",
    );

    #[test]
    fn a_theme_goes_through_an_eye_with_all_its_colors_and_drawings() {
        let colors = [("window", "#ff0000 to #000000 at 45"), ("sheet", "#101010")];
        let lamp = with_colors(
            &plain("Lamp"),
            true,
            colors.map(|(key, color)| (key, Some(color.to_owned()))),
        );
        let theme = with_style(
            &lamp,
            [
                ("corners", Some(json!("round"))),
                ("stickers", Some(json!([{ "draw": "cat", "color": "#ff0000" }]))),
                ("drawings", Some(json!({ "a": DRAWING }))),
            ],
        );
        let before = theme.clone();
        let (light, dark) = (seen_of(&theme, false), seen_of(&theme, true));
        let result = seen_through(&theme, "no-red", &light, &dark);

        assert_eq!(theme, before);
        let palette = palette_of(&result, true);
        assert_eq!(
            palette.get("window").map(String::as_str),
            Some("#6d5f00 to #000000 at 45")
        );
        assert_eq!(palette.get("red"), Some(&through("no-red", of(&dark, "red"))));
        assert_eq!(palette.get("title"), None);
        let style = style_of(&result);
        assert_eq!(style["corners"], "round");
        assert_eq!(style["stickers"][0]["color"], "#6d5f00");
        let drawing = DRAWING
            .replacen("#ff0000", "#6d5f00", 1)
            .replacen("white", "#ffffff", 1);
        assert_eq!(style["drawings"]["a"], drawing);
    }

    #[test]
    fn blends_the_colors_of_code_and_other_times_of_day_go_through_an_eye_once() {
        let dusk = "oklch(#1b1030, #ff0000 45%, #ff4d8d) at 135";
        let lamp = with_colors(
            &plain("Lamp"),
            true,
            [
                ("window", Some(dusk.to_owned())),
                ("syntax.keyword", Some("#ff0000".to_owned())),
            ],
        );
        let day = json!({ "stops": [
            { "hour": 6, "dark": { "window": "#ff0000", "windowFill": dusk } },
            { "hour": 20, "light": { "accent": "#ff0000" } },
        ] });
        let theme = with_style(
            &lamp,
            [
                ("cycle", Some(day)),
                ("moods", Some(json!({ "music": { "accent": "#ff0000" } }))),
            ],
        );
        let (light, dark) = (seen_of(&theme, false), seen_of(&theme, true));
        let result = seen_through(&theme, "no-red", &light, &dark);
        let style = &result["style"];
        let seen = each_of(dusk, |color| through("no-red", color));
        assert_eq!(style["dark"]["windowFill"], json!(seen));
        assert_eq!(style["dark"]["syntax"], json!({ "keyword": "#6d5f00" }));
        assert_eq!(
            style["cycle"]["stops"],
            json!([
                { "hour": 6, "dark": { "window": "#6d5f00", "windowFill": seen } },
                { "hour": 20, "light": { "accent": "#6d5f00" } },
            ])
        );
        assert_eq!(style["moods"], json!({ "music": { "accent": "#6d5f00" } }));
    }

    #[test]
    fn colors_that_one_eye_mixes_up_are_found_and_none_for_one_that_sees_all() {
        let seen = seen_of(&plain(""), false)
            .with("red", "#c0392b".to_owned())
            .with("green", "#5d7a1f".to_owned())
            .with("folder", "#c0392b".to_owned());
        let pairs = alike(&seen, "no-green");
        assert!(pairs.contains(&("red", "green")));
        assert!(!pairs.contains(&("red", "folder")));
        for (one, other) in &pairs {
            assert!(distance(&middle(of(&seen, one)), &middle(of(&seen, other))) >= 0.1);
        }
        assert_eq!(alike(&seen, ""), Vec::new());
    }

    /// The eyes, and two that are none: one sees what is there.
    fn all_eyes() -> Vec<&'static str> {
        EYES.iter().map(|eye| eye.id).chain(["", "none"]).collect()
    }

    /// The colors among `seen` that each eye mixes up, as the script's list has them.
    fn mixed_up(seen: &Seen) -> String {
        let found = all_eyes().into_iter().map(|eye| {
            let pairs = alike(seen, eye)
                .into_iter()
                .map(|(one, other)| format!("{one}-{other}"));
            format!("{eye}:{}", pairs.collect::<Vec<_>>().join(","))
        });
        found.collect::<Vec<_>>().join(" | ")
    }

    /// What becomes of a text in a style for one who lacks red, and for one who sees every color.
    fn painted(text: &str) -> Json {
        let own = with_colors(&plain("Own"), false, [("accent", Some("#aa3300".to_owned()))]);
        let (light, dark) = (seen_of(&own, false), seen_of(&own, true));
        let noted = with_style(&own, [("note", Some(Json::from(text)))]);
        let made = ["no-red", "blur"].map(|eye| style_of(&seen_through(&noted, eye, &light, &dark))["note"].clone());
        json!(made)
    }

    #[test]
    fn the_eyes_see_what_the_script_has_them_see() {
        let gold = include_str!("gold/basex_eyes.txt").replace("\r\n", "\n");
        let mut theme = Theme::new();
        for (nth, line) in gold.trim_end_matches('\n').split('\n').enumerate() {
            let parts: Vec<&str> = line.split('\t').collect();
            let (tag, gold) = (parts[0], parts[parts.len() - 1]);
            let (what, asked) = tag.split_once(' ').unwrap_or((tag, ""));
            let at = format!("line {}: {tag}", nth + 1);
            match what {
                "eyes" => {
                    let one =
                        |eye: Eye| json!({ "id": eye.id, "label": eye.label, "icon": eye.icon, "detail": eye.detail });
                    assert_eq!(plainly(&js::stringify(&json!(EYES.map(one)))), gold, "{at}");
                }
                "through" => {
                    let made: Vec<String> = parts[1].split(' ').map(|color| through(asked, color)).collect();
                    assert_eq!(made.join(" "), gold, "{at}");
                }
                "theme" => theme = serde_json::from_str(gold).expect("a theme"),
                "seen" | "print" => {
                    let (light, dark) = (seen_of(&theme, false), seen_of(&theme, true));
                    let made = js::stringify(&Json::Object(seen_through(&theme, asked, &light, &dark)));
                    let print = format!("{} {}", hash_of(&made), js::length(&made));
                    assert_eq!(if what == "seen" { plainly(&made) } else { print }, gold, "{at}");
                }
                "alike" => assert_eq!(mixed_up(&seen_of(&theme, asked == "true")), gold, "{at}"),
                "mixed" => {
                    let keys = SIGNS.into_iter().chain(["accent", "folder"]);
                    let seen: Seen = keys
                        .zip(parts[1].split(','))
                        .map(|(key, color)| (key, color.to_owned()))
                        .collect();
                    assert_eq!(mixed_up(&seen), gold, "{at}");
                }
                "paint" => {
                    let asked: Vec<String> = serde_json::from_str(parts[1]).expect("a text");
                    let gold: Json = serde_json::from_str(gold).expect("texts");
                    assert_eq!(painted(&asked[0]), gold, "{at}: {}", parts[1]);
                }
                other => panic!("no such line: {other}"),
            }
        }
    }
}
