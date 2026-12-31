//! The colors by which the kinds of files and the places in a window are told apart: Glint's own, or the theme's for
//! each hue, and all of them as soft as the theme has them, or in one color.

use super::frame::Frame;
use super::tones::Tone;
use crate::making::color::{hex_of, rgb_of};
use crate::making::theme::palette_of;
use glint_model::file_types::Kind;

/// What is said about each hue of a theme: up to where on the wheel it goes, in degrees.
const HUES: [(f64, &str); 9] = [
    (12.0, "red"),
    (42.0, "orange"),
    (62.0, "yellow"),
    (165.0, "green"),
    (195.0, "teal"),
    (226.0, "blue"),
    (285.0, "purple"),
    (335.0, "pink"),
    (360.0, "red"),
];

/// The color of each kind of file in the light and in the dark. Text has the one of quiet words.
const KINDS: [(&str, [&str; 2]); 9] = [
    ("image", ["#0ea5e9", "#0ea5e9"]),
    ("video", ["#8b5cf6", "#8b5cf6"]),
    ("audio", ["#ec4899", "#ec4899"]),
    ("archive", ["#d97706", "#f59e0b"]),
    ("pdf", ["#ef4444", "#ef4444"]),
    ("document", ["#2563eb", "#60a5fa"]),
    ("sheet", ["#16a34a", "#22c55e"]),
    ("slides", ["#f97316", "#f97316"]),
    ("code", ["#10b981", "#10b981"]),
];
/// The colors that Glint has for the kinds of files, by the names that it calls them.
const NAMED: [(&str, &str); 25] = [
    ("amber-400", "#fbbf24"),
    ("amber-500", "#f59e0b"),
    ("amber-600", "#d97706"),
    ("amber-700", "#b45309"),
    ("blue-400", "#60a5fa"),
    ("blue-600", "#2563eb"),
    ("cyan-400", "#22d3ee"),
    ("cyan-600", "#0891b2"),
    ("emerald-400", "#34d399"),
    ("emerald-500", "#10b981"),
    ("emerald-600", "#059669"),
    ("green-500", "#22c55e"),
    ("green-600", "#16a34a"),
    ("indigo-500", "#6366f1"),
    ("orange-500", "#f97316"),
    ("pink-500", "#ec4899"),
    ("red-500", "#ef4444"),
    ("rose-500", "#f43f5e"),
    ("sky-500", "#0ea5e9"),
    ("slate-400", "#94a3b8"),
    ("slate-500", "#64748b"),
    ("teal-400", "#2dd4bf"),
    ("teal-600", "#0d9488"),
    ("violet-500", "#8b5cf6"),
    ("yellow-500", "#eab308"),
];
/// The two of these that are only for the light.
const DEEP: [(&str, &str); 2] = [("yellow-600", "#ca8a04"), ("yellow-700", "#a16207")];
/// The color of each place.
const PLACES: [(&str, &str); 11] = [
    ("home", "#e5a02c"),
    ("recent", "#8b5cf6"),
    ("gallery", "#d946ef"),
    ("desktop", "#0ea5e9"),
    ("documents", DOCUMENTS),
    ("downloads", "#10b981"),
    ("pictures", "#f43f5e"),
    ("music", "#f97316"),
    ("videos", "#6366f1"),
    ("drive", "#64748b"),
    ("bin", "#64748b"),
];
const DOCUMENTS: &str = "#3b82f6";

/// A color as its hue in degrees, how much of it there is, and how light it is, the two from 0 to 1.
type Hsl = [f64; 3];

#[expect(clippy::float_cmp, reason = "the largest of three is one of them")]
fn hsl_of(color: &str) -> Hsl {
    let [red, green, blue] = rgb_of(color);
    let (most, least) = (red.max(green).max(blue), red.min(green).min(blue));
    let (spread, light) = (most - least, f64::midpoint(most, least));
    if spread == 0.0 {
        return [0.0, 0.0, light];
    }
    let sixth = if most == red {
        (green - blue) / spread + 6.0
    } else if most == green {
        (blue - red) / spread + 2.0
    } else {
        (red - green) / spread + 4.0
    };
    [(sixth % 6.0) * 60.0, spread / (1.0 - (2.0 * light - 1.0).abs()), light]
}

/// The color that is so.
fn of_hsl([turn, much, light]: Hsl) -> String {
    let spread = much * light.min(1.0 - light);
    let part = |nth: f64| {
        let at = (nth + turn / 30.0) % 12.0;
        light - spread * (at - 3.0).min(9.0 - at).clamp(-1.0, 1.0)
    };
    hex_of([part(0.0), part(8.0), part(4.0)])
}

/// What a thing is told apart by on a part of the window whose color is `usual` as Glint comes.
#[must_use]
pub fn told_on(frame: &Frame, tone: &Tone, usual: &str) -> String {
    let look = &frame.look;
    let tones = look.chosen("tones");
    match tones {
        "two" => return tone.accent.clone(),
        "one" => return tone.folder.clone(),
        "ink" => return tone.text.clone(),
        _ => {}
    }
    // A light part of a dark window has the hues of the theme's light side.
    let is_as_files = tone.is_dark == frame.tones.files.is_dark;
    let palette = palette_of(&look.theme, look.is_dark == is_as_files);
    let [turn, much, _] = hsl_of(usual);
    let hue = HUES.iter().find(|(end, _)| turn < *end).filter(|_| much >= 0.4);
    let own = hue.and_then(|(_, key)| palette.get(key));
    softened(own.map_or(usual, String::as_str), tones, tone.is_dark)
}

/// A color as soft as a theme has those that things are told apart by.
fn softened(color: &str, tones: &str, is_dark: bool) -> String {
    let [turn, much, _] = hsl_of(color);
    match tones {
        _ if much <= 0.18 => color.to_owned(),
        "pastel" => of_hsl([turn, 0.62, if is_dark { 0.76 } else { 0.68 }]),
        "muted" => of_hsl([turn, 0.22, if is_dark { 0.62 } else { 0.52 }]),
        _ => color.to_owned(),
    }
}

/// The color of a kind of file, or of a folder.
#[must_use]
pub fn kind_on(frame: &Frame, tone: &Tone, kind: &str) -> String {
    if kind == "folder" {
        return tone.folder.clone();
    }
    let usual = KINDS.iter().find(|(name, _)| *name == kind);
    let usual = usual.map(|(_, [light, dark])| if tone.is_dark { *dark } else { *light });
    told_on(frame, tone, usual.unwrap_or(&tone.quiet))
}

/// The color that Glint has for this kind of files, in the light or in the dark. `None` for one in the color of quiet
/// words.
fn usual_of(kind: &Kind, is_dark: bool) -> Option<&'static str> {
    let said = |first: &str| kind.tone.split(' ').find_map(|said| said.strip_prefix(first));
    let dark = said("dark:text-").filter(|_| is_dark);
    let name = dark.or_else(|| said("text-"))?;
    let known = NAMED.iter().chain(&DEEP).find(|(one, _)| *one == name);
    known.map(|(_, color)| *color)
}

/// The color of files of one of all kinds that Glint knows.
#[must_use]
pub fn files_on(frame: &Frame, tone: &Tone, kind: &Kind) -> String {
    told_on(frame, tone, usual_of(kind, tone.is_dark).unwrap_or(&tone.quiet))
}

/// The color of a place.
#[must_use]
pub fn place_on(frame: &Frame, tone: &Tone, place: &str) -> String {
    let usual = PLACES.iter().find(|(name, _)| *name == place);
    told_on(frame, tone, usual.map_or(DOCUMENTS, |(_, color)| color))
}

/// A color as the one part of a place's picture has it that isn't gray: bright, and still seen on that.
#[must_use]
pub fn jewel_of(color: &str, is_dark: bool) -> String {
    let [turn, much, _] = hsl_of(color);
    let by_side = |dark: f64, light: f64| if is_dark { dark } else { light };
    if much < 0.18 {
        return of_hsl([turn, much.min(0.14), by_side(0.72, 0.44)]);
    }
    let light = if (40.0..187.0).contains(&turn) {
        by_side(0.65, 0.41)
    } else if (202.0..281.0).contains(&turn) {
        by_side(0.72, 0.5)
    } else {
        by_side(0.68, 0.46)
    };
    let much = much.max(by_side(0.6, 0.62)).min(by_side(0.86, 0.88));
    of_hsl([turn, much, light])
}

/// A color as a file in Glint's own look has it: never pale, so that its white sign is seen.
#[must_use]
pub fn body_of(color: &str) -> String {
    let [turn, much, light] = hsl_of(color);
    if much < 0.18 {
        return of_hsl([turn, much.min(0.14), 0.5]);
    }
    let most = if (36.0..=72.0).contains(&turn) { 0.47 } else { 0.56 };
    of_hsl([turn, much.clamp(0.62, 0.92), light.max(0.46).min(most)])
}

#[cfg(test)]
mod tests {
    use super::*;
    use glint_model::file_types::kind_of_name;

    #[test]
    fn the_files_of_each_kind_have_the_color_that_glint_has_for_them() {
        let of = |name: &str| {
            let kind = kind_of_name(name);
            [false, true].map(|is_dark| usual_of(kind, is_dark))
        };
        for (kind, name) in [
            ("image", "a.png"),
            ("video", "a.mp4"),
            ("audio", "a.mp3"),
            ("archive", "a.zip"),
            ("pdf", "a.pdf"),
            ("document", "a.docx"),
            ("sheet", "a.xlsx"),
            ("slides", "a.pptx"),
        ] {
            let known = KINDS.iter().find(|(one, _)| *one == kind);
            let known = known.map(|(_, colors)| colors.map(Some));
            assert_eq!(Some(of(name)), known, "{name}");
        }
        assert_eq!(of("a.txt"), [None, None]);
        // Each one has a color that is known here, or that of quiet words.
        for ending in
            "rs ts js py json toml html css md log svg psd ttf db iso pem lnk exe dll bat epub csv sql c go".split(' ')
        {
            let kind = kind_of_name(&format!("a.{ending}"));
            let is_quiet = kind.tone.contains("muted");
            assert_eq!(usual_of(kind, true).is_none(), is_quiet, "{ending}: {}", kind.tone);
            assert_eq!(usual_of(kind, false).is_none(), is_quiet, "{ending}: {}", kind.tone);
        }
    }
}
