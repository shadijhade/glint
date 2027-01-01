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

const CORNERS: &str = "square slight soft round full";
const CUTS: &str = "round squircle chamfer notch step";

/// What some that could be chosen from the beginning can be since the engine that draws all of it.
const MORE: [(&str, &str); 3] = [
    ("buttons", "geometric own"),
    ("marks", "brackets glow frame"),
    ("tabMarks", "brackets glow frame"),
];

/// What the light or the dark can have for itself alone, beside its colors. Where the parts of the window are is the
/// same on both sides: nothing is to move when the light is switched.
const OF_SIDES: [&str; 33] = [
    "pattern",
    "scene",
    "weather",
    "sceneStrength",
    "patternStrength",
    "weatherStrength",
    "glowFrom",
    "glowShape",
    "glowStrength",
    "seeThrough",
    "desktop",
    "film",
    "glass",
    "glassKind",
    "glassTint",
    "lines",
    "lineStyle",
    "lineWidth",
    "depth",
    "corners",
    "cornerShape",
    "marks",
    "tabMarks",
    "rows",
    "tiles",
    "icons",
    "tones",
    "names",
    "strokes",
    "headCover",
    "headWeight",
    "emblem",
    "folderSign",
];

/// What a theme can say that is more than one choice, the part that it is in, and whether the light or the dark can
/// have it for itself alone. What is of colors alone is said for a side only.
const WHOLES: [(&str, Part, bool); 9] = [
    ("material", Part::Shapes, true),
    ("materials", Part::Shapes, false),
    ("backdropFx", Part::Background, true),
    ("postFx", Part::Background, true),
    ("emitters", Part::Background, false),
    ("moods", Part::Background, false),
    ("cycle", Part::Colors, false),
    ("syntax", Part::Colors, true),
    ("treemap", Part::Colors, true),
];

/// All that can be chosen, by its key in a theme's style.
pub type Options = Vec<(&'static str, Setting)>;

/// Everything that can be chosen.
#[must_use]
pub fn options() -> &'static Options {
    static ALL: LazyLock<Options> = LazyLock::new(|| {
        let all = first().into_iter().map(grown).chain(later());
        with_sides(all, &OF_SIDES)
    });
    #[cfg(test)]
    if is_before() {
        return before::options();
    }
    &ALL
}

/// Whether there is only what the studio's script knew. That is so for a test that compares with it.
#[cfg(not(test))]
#[must_use]
pub const fn is_before() -> bool {
    false
}

/// Whether there is only what the studio's script knew. That is so for a test that compares with it.
#[cfg(test)]
#[must_use]
pub fn is_before() -> bool {
    before::is_on()
}

/// `all` where the light and the dark can each have these for itself.
fn with_sides(all: impl Iterator<Item = (&'static str, Setting)>, of_sides: &[&str]) -> Options {
    let sided = |(key, setting): (&'static str, Setting)| {
        let has_sides = of_sides.contains(&key);
        (key, Setting { has_sides, ..setting })
    };
    all.map(sided).collect()
}

/// What could be chosen from the beginning.
fn first() -> Options {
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
            choice(
                Background,
                "none dots grid lines hatch crosses checks waves honeycomb hills stars leaves confetti own",
            ),
        ),
        ("patternStrength", level(Background, 50.0)),
        (
            "scene",
            choice(
                Background,
                "none peaks dunes forest meadow sea reef clouds blossom city rooftops planets sunset rays shapes ribbons \
                 circuit own",
            ),
        ),
        ("sceneStrength", level(Background, 70.0)),
        (
            "weather",
            choice(
                Background,
                "none snow rain petals leaves fireflies bubbles embers stars code",
            ),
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
}

/// One of those with all that it can be now.
fn grown((key, mut setting): (&'static str, Setting)) -> (&'static str, Setting) {
    let more = MORE.iter().find(|(name, _)| *name == key);
    if let (Some(of), Some((_, more))) = (&mut setting.of, more) {
        of.extend(more.split(' '));
    }
    (key, setting)
}

/// How parts are cut and lined, and what the bars look like: what came with the engine that draws all of it.
fn later() -> Options {
    use Part::{Bars, Shapes};
    vec![
        ("cornerShape", choice(Shapes, CUTS)),
        ("cornerShapeRows", choice_as(Shapes, CUTS, "")),
        ("cornerShapeTabs", choice_as(Shapes, CUTS, "")),
        ("cornerShapeControls", choice_as(Shapes, CUTS, "")),
        ("cornerShapePanels", choice_as(Shapes, CUTS, "")),
        ("cornerShapeSheet", choice_as(Shapes, CUTS, "")),
        ("cornerShapeBar", choice_as(Shapes, CUTS, "")),
        (
            "lineStyle",
            choice(Shapes, "solid double dashed dotted bevelRaised bevelSunken ridge glow"),
        ),
        ("lineWidth", choice(Shapes, "hairline medium thick bold")),
        ("cardGap", choice_as(Shapes, "compact regular wide airy", "regular")),
        ("meterStyle", choice(Shapes, "smooth segmented striped thin")),
        ("railStyle", choice(Bars, "flush floating ruled")),
        ("treeGuides", choice(Bars, "none hairline dotted curved")),
        ("tabShape", choice(Bars, "plain pills angled ribbons editorial")),
        ("crumbStyle", choice(Bars, "chevrons slashes pills ribbons")),
        ("headTracking", choice_as(Bars, "tight normal wide editorial", "normal")),
        ("headEffect", choice(Bars, "none gradient shadow glow outline")),
    ]
}

/// What a theme can say that is more than one choice, with the part that it is in, and whether the light or the dark can
/// have it for itself alone.
#[must_use]
pub fn wholes() -> &'static [(&'static str, Part, bool)] {
    if is_before() { &[] } else { &WHOLES }
}

/// What can be chosen as `key`, if that is something.
#[must_use]
pub fn option(key: &str) -> Option<&'static Setting> {
    options()
        .iter()
        .find(|(name, _)| *name == key)
        .map(|(_, setting)| setting)
}

/// The part that what is said as `key` is in, and whether the light or the dark can have it for itself alone. It can
/// be one choice, or more than that.
#[must_use]
pub fn place_of(key: &str) -> Option<(Part, bool)> {
    let whole = || wholes().iter().find(|(name, ..)| *name == key);
    let one = option(key).map(|setting| (setting.part, setting.has_sides));
    one.or_else(|| whole().map(|(_, part, has_sides)| (*part, *has_sides)))
}

/// For a test that compares with what the script made: there is only what that knew.
#[cfg(test)]
pub(crate) mod before {
    use super::{Options, first, with_sides};
    use std::cell::Cell;
    use std::sync::LazyLock;

    thread_local! {
        static IS_ON: Cell<bool> = const { Cell::new(false) };
    }

    /// What the light and the dark could each have for itself.
    pub(super) const OF_SIDES: [&str; 3] = ["pattern", "scene", "weather"];

    pub(super) fn options() -> &'static Options {
        static ALL: LazyLock<Options> = LazyLock::new(|| with_sides(first().into_iter(), &OF_SIDES));
        &ALL
    }

    /// Whether there is only what the script knew.
    pub(crate) fn is_on() -> bool {
        IS_ON.get()
    }

    /// What the studio says otherwise than its script did, and what that said. Those words had another meaning elsewhere in
    /// Glint, whose catalogs have one translation for each.
    const SAID: [(&str, &str); 18] = [
        ("Lighting", "Light"),
        ("Light", "The light"),
        ("Dark", "The dark"),
        ("Both modes", "Both"),
        ("Borderless", "Open"),
        ("Landscape", "Wide"),
        ("Portrait", "Tall"),
        ("Orientation", "Shape"),
        ("Vivid", "Bold"),
        ("Your icons", "Your own"),
        ("A mixture", "Mixed"),
        ("Four corners", "Square"),
        ("Sheets of paper", "Sheets"),
        ("Colored stripes", "Stripes"),
        ("Art gallery", "Gallery"),
        ("Text files", "Texts"),
        ("Search again", "Look again"),
        ("Straight line", "Line"),
    ];

    /// `text` in the script's own words.
    pub(crate) fn in_its_words(text: &str) -> &str {
        let said = SAID.iter().find(|(now, _)| *now == text);
        said.map_or(text, |(_, then)| then)
    }

    /// The same where there is only what the script knew, and else `text` itself.
    pub(crate) fn as_it_was(text: &str) -> &str {
        if is_on() { in_its_words(text) } else { text }
    }

    /// As long as it is kept, there is only what the script knew.
    #[must_use]
    pub(crate) struct Before(bool);

    /// Goes back to what the script knew, until what it gives is dropped.
    pub(crate) fn go_back() -> Before {
        Before(IS_ON.replace(true))
    }

    impl Drop for Before {
        fn drop(&mut self) {
            IS_ON.set(self.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glint_model::style::{
        AccentFrom, Address, BarAlign, BarEdge, BarFill, BarShape, BarWords, Buttons, CardGap, CornerShape, Corners,
        CrumbStyle, Density, Depth, Film, GlassKind, GlassOn, GlowFrom, GlowShape, HeadAlign, HeadCase, HeadCover,
        HeadEffect, HeadSize, HeadTracking, HeadWeight, Icons, LineStyle, LineWidth, Lines, Marks, MeterStyle, Mirrors,
        Motion, Names, Pattern, RailStyle, Rows, Scene, SheetShape, SidebarAt, Strokes, Style, TabShape, TabsAt, Tiles,
        Tones, TreeGuides, Weather,
    };
    use serde_json::json;

    fn style(said: Json) -> Style {
        serde_json::from_value(said).expect("a style")
    }

    #[test]
    fn each_thing_to_choose_is_as_the_script_has_it() {
        // What the script's table says: `scratchpad/gold/options.ts` under Deno.
        let _before = before::go_back();
        let written: Vec<String> = options()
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

    #[test]
    fn what_can_be_chosen_is_all_that_glint_reads() {
        for (key, setting) in options() {
            for value in setting.of.iter().flatten().filter(|value| !value.is_empty()) {
                let said = json!({ (*key): value });
                let read = style(said.clone());
                let is_usual = Usual::Text(value) == setting.usual;
                assert_eq!(read == Style::default(), is_usual, "{key}: {value}");
                let written = serde_json::to_value(&read).expect("a text");
                assert!(is_usual || written == said, "{key}: {value} is written as {written}");
            }
            if let Usual::Level(level) = setting.usual {
                let at = |level: f64| style(json!({ (*key): js::num(level) }));
                assert_eq!(at(level), Style::default(), "{key}");
                assert_ne!(at(level + 1.0), Style::default(), "{key}");
            }
        }
    }

    /// All words that something in a style can be.
    fn words() -> Vec<&'static str> {
        macro_rules! all {
            ($($of:ty)+) => {
                [$(<$of>::ALL.iter().map(|one| one.slot()).collect::<Vec<_>>(),)+].concat()
            };
        }
        all!(
            AccentFrom Address BarAlign BarEdge BarFill BarShape BarWords Buttons CardGap CornerShape Corners CrumbStyle
            Density Depth Film GlassKind GlassOn GlowFrom GlowShape HeadAlign HeadCase HeadCover HeadEffect HeadSize
            HeadTracking HeadWeight Icons LineStyle LineWidth Lines Marks MeterStyle Mirrors Motion Names Pattern
            RailStyle Rows Scene SheetShape SidebarAt Strokes TabShape TabsAt Tiles Tones TreeGuides Weather
        )
    }

    #[test]
    fn all_that_glint_reads_can_be_chosen() {
        let words = words();
        // A sign and the parts of a toolbar are no choice of a few words.
        let is_choice = |setting: &Setting| setting.of.as_ref().is_some_and(|of| of.len() > 1);
        for (key, setting) in options().iter().filter(|(_, setting)| is_choice(setting)) {
            for word in &words {
                let said = json!({ (*key): word });
                let is_read = serde_json::to_value(style(said.clone())).expect("a text") == said;
                let is_there = setting.of.iter().flatten().any(|one| one == word);
                assert!(is_there || !is_read, "{key} can be {word} too");
            }
        }
    }

    #[test]
    fn a_side_has_for_itself_what_glint_reads_there() {
        for (key, setting) in options() {
            let value = match (&setting.of, setting.usual) {
                (Some(of), usual) => of.iter().find(|one| Usual::Text(one) != usual).map(|one| json!(one)),
                (None, Usual::Level(level)) => Some(js::num(level + 1.0)),
                (None, usual) => Some(json!(usual != Usual::Flag(true))),
            };
            let value = value.unwrap_or_else(|| json!("own:leaf"));
            let read = style(json!({ "dark": { (*key): value.clone() } }));
            // The head, the sheet and the sidebar have a color there, which those words are not.
            assert_eq!(read != Style::default(), setting.has_sides, "{key}: {value}");
        }
    }
}
