//! The colors of a theme as Glint shows them, near enough for a test: those it names, and for the others what they
//! follow from. In the studio they come from Glint.

use super::check::{pairs, ready};
use super::color::{grounds_in, middle, mixed, readable};
use super::theme::{Seen, Theme, palette_of};

const LIGHT: [(&str, &str); 13] = [
    ("window", "#f1eef4"),
    ("sheet", "#ffffff"),
    ("text", "#1f1b24"),
    ("accent", "#db2777"),
    ("folder", "#f4b429"),
    ("red", "#dc2626"),
    ("orange", "#d9730d"),
    ("yellow", "#b98900"),
    ("green", "#16a34a"),
    ("teal", "#0d9488"),
    ("blue", "#2563eb"),
    ("purple", "#7c3aed"),
    ("pink", "#db2777"),
];

const DARK: [(&str, &str); 13] = [
    ("window", "#1a181d"),
    ("sheet", "#232127"),
    ("text", "#f3f1f5"),
    ("accent", "#f472b6"),
    ("folder", "#f7c04a"),
    ("red", "#f87171"),
    ("orange", "#fb923c"),
    ("yellow", "#facc15"),
    ("green", "#4ade80"),
    ("teal", "#2dd4bf"),
    ("blue", "#60a5fa"),
    ("purple", "#a78bfa"),
    ("pink", "#f472b6"),
];

/// What can't be read in `theme` on these of its sides, of which `true` is the dark one, with its files lying on
/// `under`. And then what it lacks before it can be given to others, but for what its maker has to say of it.
pub(crate) fn faults_of(theme: &Theme, sides: &[bool], under: &'static str) -> Vec<&'static str> {
    let (light, dark) = (seen_of(theme, false), seen_of(theme, true));
    let shown = sides.iter().map(|is_dark| if *is_dark { &dark } else { &light });
    let unread = shown
        .flat_map(|seen| pairs(seen, under))
        .filter(|pair| pair.ratio < pair.least);
    let lacking = ready(theme, &light, &dark, &[])
        .into_iter()
        .filter(|point| !point.is_done);
    let all = unread.map(|pair| pair.id).chain(lacking.map(|point| point.id));
    all.filter(|id| !["author", "about", "tags"].contains(id)).collect()
}

/// All colors of one side of `theme`.
pub(crate) fn seen_of(theme: &Theme, is_dark_side: bool) -> Seen {
    let palette = palette_of(theme, is_dark_side);
    let mut all = Seen::new();
    for (key, color) in if is_dark_side { DARK } else { LIGHT } {
        all.set(key, color.to_owned());
    }
    for (key, color) in palette.iter() {
        all.set(key, color.clone());
    }
    let of = |all: &Seen, key: &str| all.get(key).cloned().unwrap_or_default();
    let names = |key: &str| palette.get(key).is_some_and(|color| !color.is_empty());
    let ground = middle(&of(&all, "window"));
    if !names("sheet") && names("window") {
        all.set("sheet", mixed(&ground, "#ffffff", 0.06));
    }
    let sheet = of(&all, "sheet");
    all.set("text", readable(&of(&all, "text"), &grounds_in(&sheet), 4.5));
    let (window, text, accent) = (of(&all, "window"), of(&all, "text"), of(&all, "accent"));
    let rest: Seen = [
        ("title", window.clone()),
        ("sidebar", window),
        ("head", sheet.clone()),
        ("toolbar", sheet.clone()),
        ("preview", sheet.clone()),
        ("panel", sheet.clone()),
        ("card", mixed(&sheet, &text, 0.05)),
        ("quiet", readable(&mixed(&text, &sheet, 0.35), &[sheet.as_str()], 4.5)),
        ("line", mixed(&sheet, &text, 0.14)),
        ("selection", mixed(&sheet, &middle(&accent), 0.22)),
        ("glow", accent),
        ("patternColor", text.clone()),
        ("weatherColor", text),
    ]
    .into_iter()
    .collect();
    rest.merged(&all)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::making::js;
    use crate::making::theme::{plain, theme_of};
    use serde_json::json;

    #[test]
    fn a_theme_is_seen_as_the_script_sees_it() {
        let harbor = theme_of(&json!({
            "glint": "theme", "version": 1, "name": "Harbor",
            "style": {
                "light": { "window": "#dbe7f1 to #f7e6d6 at 120", "sidebar": "#12283a to #1d1a33", "text": "#14202c",
                    "accent": "#0b6aa8 to #8a3f9c at 90", "selection": "#cfe3f3" },
                "dark": { "window": "#0d1822 to #2a1c2e at 120", "sheet": "#121e2a", "text": "#9aa3ad", "toolbar": "#1f6f9f" },
            },
        }))
        .expect("a theme");
        let mut lines = Vec::new();
        for theme in [plain("Plain"), harbor] {
            for is_dark in [false, true] {
                lines.push(js::stringify(&seen_of(&theme, is_dark).to_json().into()));
            }
        }
        assert_eq!(
            lines.join("\n"),
            include_str!("gold/seen.txt").trim().replace("\r\n", "\n")
        );
    }
}
