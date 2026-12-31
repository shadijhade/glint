//! What a theme can say beside its colors: each key of its `style`, what can stand there, and which part of a theme
//! it is in. The first of a choice is how Glint comes unless `usual` says another.

use super::js;
use super::theme::Part;
use serde_json::Value as Json;
use std::sync::LazyLock;

/// What something is when a theme says nothing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Usual {
    /// One of a choice.
    Text(&'static str),
    /// A number.
    Level(f64),
    /// Yes or no.
    Flag(bool),
}

impl Usual {
    /// As a theme would say it.
    #[must_use]
    pub fn said(self) -> Json {
        match self {
            Self::Text(text) => Json::from(text),
            Self::Level(level) => js::num(level),
            Self::Flag(flag) => Json::from(flag),
        }
    }
}

/// One thing that can be chosen.
#[derive(Debug, Clone, PartialEq)]
pub struct Setting {
    /// The part of a theme that it is in.
    pub part: Part,
    /// What it can be, for a choice.
    pub of: Option<Vec<&'static str>>,
    /// What it is when a theme says nothing.
    pub usual: Usual,
    /// Whether it is a number from 0 to 100.
    pub is_level: bool,
    /// Whether the light and the dark side can each have their own.
    pub has_sides: bool,
}

/// A choice, which is the first of them when a theme says nothing.
fn choice(part: Part, of: &'static str) -> Setting {
    choice_as(part, of, of.split(' ').next().unwrap_or_default())
}

/// A choice that is `usual` when a theme says nothing.
fn choice_as(part: Part, of: &'static str, usual: &'static str) -> Setting {
    Setting {
        part,
        of: Some(of.split(' ').collect()),
        usual: Usual::Text(usual),
        is_level: false,
        has_sides: false,
    }
}

fn level(part: Part, usual: f64) -> Setting {
    Setting {
        part,
        of: None,
        usual: Usual::Level(usual),
        is_level: true,
        has_sides: false,
    }
}

fn flag(part: Part, usual: bool) -> Setting {
    Setting {
        part,
        of: None,
        usual: Usual::Flag(usual),
        is_level: false,
        has_sides: false,
    }
}

fn sided(setting: Setting) -> Setting {
    Setting {
        has_sides: true,
        ..setting
    }
}

const CORNERS: &str = "square slight soft round full";

/// Everything that can be chosen, by its key in a theme's style and in the order of the script's table.
pub static OPTIONS: LazyLock<Vec<(&'static str, Setting)>> = LazyLock::new(|| {
    use Part::{Background, Bars, Colors, Files, Shapes};
    vec![
        ("accentFrom", choice(Colors, "own windows")),
        ("glowFrom", choice(Background, "place accent own")),
        ("glowShape", choice(Background, "corner lamp horizon corners whole")),
        ("glowStrength", level(Background, 50.0)),
        ("seeThrough", level(Background, 50.0)),
        ("desktop", level(Background, 18.0)),
        (
            "pattern",
            sided(choice(
                Background,
                "none dots grid lines hatch crosses checks waves honeycomb hills stars leaves confetti own",
            )),
        ),
        ("patternStrength", level(Background, 50.0)),
        (
            "scene",
            sided(choice(
                Background,
                "none peaks dunes forest meadow sea reef clouds blossom city rooftops planets sunset rays shapes ribbons \
                 circuit own",
            )),
        ),
        ("sceneStrength", level(Background, 70.0)),
        (
            "weather",
            sided(choice(
                Background,
                "none snow rain petals leaves fireflies bubbles embers stars code",
            )),
        ),
        ("weatherStrength", level(Background, 50.0)),
        ("film", choice(Background, "none scan grain vignette")),
        ("mirrors", choice(Background, "scenes all none")),
        ("corners", choice_as(Shapes, CORNERS, "soft")),
        ("cornerRows", choice_as(Shapes, CORNERS, "")),
        ("cornerTabs", choice_as(Shapes, CORNERS, "")),
        ("cornerControls", choice_as(Shapes, CORNERS, "")),
        ("cornerPanels", choice_as(Shapes, CORNERS, "")),
        ("cornerSheet", choice_as(Shapes, CORNERS, "")),
        ("cornerBar", choice_as(Shapes, CORNERS, "")),
        ("lines", choice_as(Shapes, "none soft clear bold", "soft")),
        ("depth", choice_as(Shapes, "none soft deep hard", "soft")),
        ("glass", choice(Shapes, "none floats panels all")),
        ("glassKind", choice_as(Shapes, "clear soft thick acrylic", "soft")),
        ("glassTint", level(Shapes, 30.0)),
        ("sheet", choice(Shapes, "joined card islands open")),
        ("motion", choice_as(Shapes, "quick usual slow springy", "usual")),
        ("buttons", choice(Shapes, "windows dots")),
        ("marks", choice(Files, "fill solid outline line")),
        ("rows", choice(Files, "plain ruled cards")),
        ("tiles", choice(Files, "plain card polaroid shelf")),
        ("icons", choice(Files, "glint flat line glass block pixel sketch neon")),
        ("tones", choice(Files, "kinds pastel muted two one ink")),
        ("names", choice(Files, "plain folders kinds")),
        (
            "strokes",
            choice_as(Files, "thin regular thick sharp windows", "regular"),
        ),
        ("folderSign", choice_as(Files, "", "")),
        (
            "head",
            choice_as(Bars, "hidden small regular large huge poster", "regular"),
        ),
        ("headAlign", choice(Bars, "start center")),
        ("headCase", choice(Bars, "plain upper lower")),
        ("headWeight", choice_as(Bars, "thin regular semibold heavy", "semibold")),
        ("headCover", choice(Bars, "none wash block card scene")),
        ("headPicture", flag(Bars, true)),
        ("headChips", flag(Bars, true)),
        ("headBand", flag(Bars, true)),
        ("tabs", choice(Bars, "sidebar top folder title")),
        ("tabMarks", choice_as(Bars, "fill solid outline line", "")),
        ("sidebar", choice(Bars, "start end")),
        ("bar", choice_as(Bars, "top bottom", "bottom")),
        ("barAlign", choice_as(Bars, "start center end", "center")),
        ("barWords", choice(Bars, "auto icons")),
        ("barShape", choice(Bars, "floating flat strip")),
        ("barFill", choice(Bars, "panel ink accent")),
        ("barHides", choice_as(Bars, "", "")),
        ("address", choice(Bars, "box pill line plain")),
        ("density", choice_as(Bars, "compact regular roomy", "regular")),
        ("emblem", choice_as(Bars, "", "")),
    ]
});

/// What can be chosen as `key`, if that is something.
#[must_use]
pub fn option(key: &str) -> Option<&'static Setting> {
    OPTIONS
        .iter()
        .find(|(name, _)| *name == key)
        .map(|(_, setting)| setting)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_thing_to_choose_is_as_the_script_has_it() {
        // What the script's table says: `scratchpad/gold/options.ts` under Deno.
        let written: Vec<String> = OPTIONS
            .iter()
            .map(|(key, option)| {
                let usual = match option.usual {
                    Usual::Text(text) => text.to_owned(),
                    Usual::Level(level) => js::text(level),
                    Usual::Flag(flag) => flag.to_string(),
                };
                let of = option.of.as_ref().map(|of| of.join(" ")).unwrap_or_default();
                format!(
                    "{key}|{}|{of}|{usual}|{}|{}",
                    option.part.name(),
                    option.is_level,
                    option.has_sides
                )
            })
            .collect();
        assert_eq!(
            written.join("\n"),
            include_str!("gold/options.txt").trim().replace("\r\n", "\n")
        );
        let corners = option("corners").expect("corners");
        assert_eq!(
            (corners.part, corners.usual, corners.of.as_ref().map(Vec::len)),
            (Part::Shapes, Usual::Text("soft"), Some(5))
        );
        let scene = option("scene").expect("scene");
        assert_eq!(
            (
                scene.has_sides,
                scene.usual,
                scene.of.as_ref().and_then(|of| of.last().copied())
            ),
            (true, Usual::Text("none"), Some("own"))
        );
        assert_eq!(scene.of.as_ref().map(Vec::len), Some(18));
        assert_eq!(
            option("glassTint").map(|level| (level.is_level, level.usual)),
            Some((true, Usual::Level(30.0)))
        );
        assert_eq!(option("emblem").and_then(|emblem| emblem.of.clone()), Some(vec![""]));
        assert_eq!(option("headBand").map(|flag| flag.usual), Some(Usual::Flag(true)));
        assert_eq!(option("nothing"), None);
    }
}
