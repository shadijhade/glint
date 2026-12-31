//! Everything about Glint's look that can be chosen: each a [`Knob`], in [`Section`]s that Settings and the pages of plugins
//! draw.
//!
//! A knob says what it is called, what can be chosen and how it is read and written. Its row, its reset, whether it was
//! changed and its place in what a part of the window has all follow from that: a new choice of [`glint_model::style`] is one
//! entry here.

use super::paint::Paint;
use super::samples::Sample;
use crate::kit::parts::Part;
use crate::kit::prelude::*;
use crate::{i18n, t};
use glint_model::store::Settings;
use glint_model::style::{
    AccentFrom, Address, BackdropFx, BackdropPreset, BackdropSource, BarAlign, BarEdge, BarFill, BarShape, BarWords,
    BevelProfile, Bloom, Buttons, CardGap, CornerShape, Corners, Crt, CrumbStyle, Density, Depth, Dither, Emitter,
    Emitters, Film, Finish, GlassKind, GlassOn, GlowFrom, GlowShape, HeadAlign, HeadCase, HeadCover, HeadEffect,
    HeadSize, HeadTracking, HeadWeight, Icons, LightMode, LineStyle, LineWidth, Lines, Marks, MeterStyle, Mirrors,
    Mote, Motion, Names, Pattern, Print, RailStyle, Rows, Scene, SheetShape, SidebarAt, Speck, Strokes, TabShape,
    TabsAt, Tiles, Tones, TreeGuides, Wash, Weather,
};
use glint_model::wallpaper::Percent;

/// One thing that can be chosen.
pub(crate) struct Knob {
    /// Its elements' name.
    pub(crate) slot: &'static str,
    pub(super) name: fn() -> SharedString,
    hint: fn() -> Option<SharedString>,
    pub(crate) kind: Kind,
}

/// What can be chosen, and where it is kept. Each is read and written for the dark theme or for the light one, for what
/// each of them has apart.
pub(crate) enum Kind {
    /// One of a few.
    Pick(Pick),
    /// On or off.
    Flag {
        get: fn(&Settings) -> bool,
        set: fn(&mut Settings, bool),
    },
    /// From nothing to all of something.
    Level {
        get: fn(&Settings) -> Percent,
        set: fn(&mut Settings, Percent),
    },
    /// A color.
    Paint(Paint),
    /// Something with a row of its own.
    Own(Own),
}

/// One of a few, by its place among them.
pub(crate) struct Pick {
    pub(crate) names: fn() -> Vec<SharedString>,
    pub(crate) get: fn(&Settings, bool) -> usize,
    pub(crate) set: fn(&mut Settings, bool, usize),
    pub(crate) shown: Shown,
}

/// How the options are shown.
#[derive(Clone, Copy)]
pub(crate) enum Shown {
    /// By their names, side by side.
    Words,
    /// As pictures of what each looks like.
    Pictures(Sample),
}

/// What has a row of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Own {
    /// The buttons of the toolbar.
    BarParts,
    /// What stands in the title bar in place of Glint's mark.
    Emblem,
    /// What is on every folder.
    FolderSign,
    /// Whether the two modes have a scene, a pattern and weather each.
    TwoSkies,
}

/// Where in `all` is `one`.
fn place<T: PartialEq>(all: &[T], one: &T) -> usize {
    all.iter().position(|other| other == one).unwrap_or_default()
}

/// The names of `all`, translated.
fn names<T: Copy>(all: &[T], name: fn(T) -> &'static str) -> Vec<SharedString> {
    all.iter().map(|one| i18n::translate(name(*one))).collect()
}

/// The names of sides, in the order they are on the screen: where text runs from the right, the start is the right one.
fn sides<T: Copy>(all: &[T], name: fn(T) -> &'static str) -> Vec<SharedString> {
    let mut names = names(all, name);
    if i18n::is_rtl() {
        names.reverse();
    }
    names
}

/// One of the options of a `choice!`, kept at `$at` of the style.
macro_rules! pick {
    ($slot:literal, $name:expr, $hint:expr, $of:ident, $($at:ident).+, $shown:expr) => {
        pick!($slot, $name, $hint, $of, $($at).+, $shown, names)
    };
    ($slot:literal, $name:expr, $hint:expr, $of:ident, $($at:ident).+, $shown:expr, $names:ident) => {
        Knob {
            slot: $slot,
            name: || $name,
            hint: || $hint,
            kind: Kind::Pick(Pick {
                names: || $names($of::ALL, $of::name),
                get: |s, _| place($of::ALL, &s.style.$($at).+),
                set: |s, _, nth| {
                    if let Some(one) = $of::ALL.get(nth) {
                        s.style.$($at).+ = *one;
                    }
                },
                shown: $shown,
            }),
        }
    };
}

/// One of the options of a `choice!` that each mode can have apart, at `$own` of its palette, and both have at `$at`.
macro_rules! pick_by_mode {
    ($slot:literal, $name:expr, $hint:expr, $of:ident, $($at:ident).+, $own:ident, $shown:expr) => {
        Knob {
            slot: $slot,
            name: || $name,
            hint: || $hint,
            kind: Kind::Pick(Pick {
                names: || names($of::ALL, $of::name),
                get: |s, dark| place($of::ALL, &s.style.palette(dark).$own.unwrap_or(s.style.$($at).+)),
                set: |s, dark, nth| {
                    let Some(one) = $of::ALL.get(nth) else {
                        return;
                    };
                    match &mut s.style.palette_mut(dark).$own {
                        Some(own) => *own = *one,
                        None => s.style.$($at).+ = *one,
                    }
                },
                shown: $shown,
            }),
        }
    };
}

/// One of the options of a `choice!` that a part of the window can have apart, at `$at` of the style, or what the rest has.
macro_rules! pick_or_rest {
    ($slot:literal, $name:expr, $of:ident, $($at:ident).+, $shown:expr) => {
        Knob {
            slot: $slot,
            name: || $name,
            hint: || None,
            kind: Kind::Pick(Pick {
                names: || {
                    let like_the_rest = std::iter::once(t!("Like the rest"));
                    like_the_rest.chain(names($of::ALL, $of::name)).collect()
                },
                get: |s, _| s.style.$($at).+.map_or(0, |one| place($of::ALL, &one) + 1),
                set: |s, _, nth| {
                    if nth <= $of::ALL.len() {
                        s.style.$($at).+ = nth.checked_sub(1).and_then(|nth| $of::ALL.get(nth).copied());
                    }
                },
                shown: $shown,
            }),
        }
    };
}

/// How round some corners are, or as round as all of them.
macro_rules! round {
    ($slot:literal, $name:expr, $at:ident) => {
        pick_or_rest!($slot, $name, Corners, round.$at, Shown::Pictures(Sample::CornersOrRest))
    };
}

/// What some corners are cut as, or as all of them are.
macro_rules! cut {
    ($slot:literal, $name:expr, $at:ident) => {
        pick_or_rest!($slot, $name, CornerShape, shapes.$at, Shown::Words)
    };
}

/// One of the options of a `choice!` that a theme says or leaves as it comes, at `$at` of the style. `$unsaid` is what
/// leaving it is called.
macro_rules! pick_or {
    ($slot:literal, $name:expr, $unsaid:expr, $of:ident, $($at:ident).+) => {
        Knob {
            slot: $slot,
            name: || $name,
            hint: || None,
            kind: Kind::Pick(Pick {
                names: || std::iter::once($unsaid).chain(names($of::ALL, $of::name)).collect(),
                get: |s, _| s.style.$($at).+.map_or(0, |one| place($of::ALL, &one) + 1),
                set: |s, _, nth| {
                    if nth <= $of::ALL.len() {
                        s.style.$($at).+ = nth.checked_sub(1).and_then(|nth| $of::ALL.get(nth).copied());
                    }
                },
                shown: Shown::Words,
            }),
        }
    };
}

/// Something that is done to the picture of the whole window, at `$at` of what is done: as it comes, or not at all.
/// One that is there keeps what the theme says of it.
macro_rules! effect {
    ($slot:literal, $name:expr, $at:ident, $of:ident) => {
        Knob {
            slot: $slot,
            name: || $name,
            hint: || None,
            kind: Kind::Flag {
                get: |s| s.style.post.$at.is_some(),
                set: |s, on| {
                    if on != s.style.post.$at.is_some() {
                        s.style.post.$at = on.then($of::default);
                    }
                },
            },
        }
    };
}

/// How plain, how fast or how large the backdrop is, at `$at` of it. There is nothing to choose while there is none.
macro_rules! backdrop_level {
    ($slot:literal, $name:expr, $hint:expr, $at:ident) => {
        Knob {
            slot: $slot,
            name: || $name,
            hint: || $hint,
            kind: Kind::Level {
                get: |s| s.style.backdrop.as_ref().map_or(BackdropFx::USUAL, |fx| fx.$at),
                set: |s, to| {
                    if let Some(fx) = &mut s.style.backdrop {
                        fx.$at = to;
                    }
                },
            },
        }
    };
}

macro_rules! level {
    ($slot:literal, $name:expr, $hint:expr, $($at:ident).+) => {
        Knob {
            slot: $slot,
            name: || $name,
            hint: || $hint,
            kind: Kind::Level {
                get: |s| s.style.$($at).+,
                set: |s, to| s.style.$($at).+ = to,
            },
        }
    };
}

macro_rules! flag {
    ($slot:literal, $name:expr, $hint:expr, $($at:ident).+) => {
        Knob {
            slot: $slot,
            name: || $name,
            hint: || $hint,
            kind: Kind::Flag {
                get: |s| s.$($at).+,
                set: |s, on| s.$($at).+ = on,
            },
        }
    };
}

macro_rules! own {
    ($slot:literal, $name:expr, $hint:expr, $own:ident) => {
        Knob {
            slot: $slot,
            name: || $name,
            hint: || $hint,
            kind: Kind::Own(Own::$own),
        }
    };
}

/// The color `$paint`.
macro_rules! paint {
    ($paint:ident) => {
        Knob {
            slot: Paint::$paint.slot(),
            name: || Paint::$paint.label(),
            hint: || Paint::$paint.hint(),
            kind: Kind::Paint(Paint::$paint),
        }
    };
}

/// The colors `$paint`, each a knob.
macro_rules! paints {
    ($($paint:ident),+ $(,)?) => {
        &[$(paint!($paint)),+]
    };
}

impl Knob {
    pub(crate) fn name(&self) -> SharedString {
        (self.name)()
    }

    pub(crate) fn hint(&self) -> Option<SharedString> {
        (self.hint)()
    }

    /// Whether `s` has something else than Glint's own for it.
    pub(crate) fn is_changed(&self, s: &Settings, dark: bool) -> bool {
        let usual = Settings::default();
        match &self.kind {
            Kind::Pick(pick) => (pick.get)(s, dark) != (pick.get)(&usual, dark),
            Kind::Flag { get, .. } => get(s) != get(&usual),
            Kind::Level { get, .. } => get(s) != get(&usual),
            Kind::Paint(paint) => paint.chosen(s.style.palette(dark)).is_some(),
            Kind::Own(own) => own.is_changed(s),
        }
    }

    /// Puts Glint's own back.
    pub(crate) fn reset(&self, s: &mut Settings, dark: bool) {
        let usual = Settings::default();
        match &self.kind {
            Kind::Pick(pick) => (pick.set)(s, dark, (pick.get)(&usual, dark)),
            Kind::Flag { get, set } => set(s, get(&usual)),
            Kind::Level { get, set } => set(s, get(&usual)),
            Kind::Paint(paint) => paint.choose(s.style.palette_mut(dark), None),
            Kind::Own(own) => own.reset(s),
        }
    }
}

impl Own {
    fn is_changed(self, s: &Settings) -> bool {
        let style = &s.style;
        match self {
            Self::BarParts => style.bar.hides != Settings::default().style.bar.hides,
            Self::Emblem => style.emblem.is_some(),
            Self::FolderSign => style.folder_sign.is_some(),
            Self::TwoSkies => has_two_skies(s),
        }
    }

    fn reset(self, s: &mut Settings) {
        match self {
            Self::BarParts => s.style.bar.hides = Settings::default().style.bar.hides,
            Self::Emblem => s.style.emblem = None,
            Self::FolderSign => s.style.folder_sign = None,
            Self::TwoSkies => set_two_skies(s, false, true),
        }
    }
}

/// Whether one of the modes has a scene, a pattern or weather apart from the other.
pub(crate) fn has_two_skies(s: &Settings) -> bool {
    let apart = |dark| {
        let palette = s.style.palette(dark);
        palette.scene.is_some() || palette.pattern.is_some() || palette.weather.is_some()
    };
    apart(false) || apart(true)
}

/// Gives each mode a scene, a pattern and weather of its own, or both the ones that the `dark` one or the light one has.
/// Nothing looks otherwise before something is chosen.
pub(crate) fn set_two_skies(s: &mut Settings, two: bool, dark: bool) {
    if two {
        for dark in [false, true] {
            let (scene, texture, sky) = (s.style.scene_in(dark), s.style.texture_in(dark), s.style.sky_in(dark));
            let palette = s.style.palette_mut(dark);
            palette.scene = Some(scene.scene);
            palette.pattern = Some(texture.pattern);
            palette.weather = Some(sky.weather);
        }
        return;
    }
    let (scene, texture, sky) = (s.style.scene_in(dark), s.style.texture_in(dark), s.style.sky_in(dark));
    s.style.scene.scene = scene.scene;
    s.style.texture.pattern = texture.pattern;
    s.style.sky.weather = sky.weather;
    for dark in [false, true] {
        let palette = s.style.palette_mut(dark);
        (palette.scene, palette.pattern, palette.weather) = (None, None, None);
    }
}

/// Knobs that go together, on a card of their own with a title.
pub(crate) struct Section {
    /// Its elements' name, `settings-<slot>`.
    pub(crate) slot: &'static str,
    title: fn() -> SharedString,
    pub(crate) knobs: &'static [Knob],
}

impl Section {
    /// Every one.
    pub(crate) const ALL: &[&Self] = &[
        &PARTS_COLORS,
        &TEXT_COLORS,
        &SIGN_COLORS,
        &LIGHT,
        &PATTERN,
        &SCENE,
        &WEATHER,
        &BACKDROP,
        &EFFECTS,
        &CORNERS,
        &SURFACES,
        &FILES,
        &ICONS,
        &HEADER,
        &TOOLBAR,
        &LAYOUT,
    ];

    /// The one called `slot`.
    pub(crate) fn called(slot: &str) -> Option<&'static Self> {
        Self::ALL.iter().find(|section| section.slot == slot).copied()
    }

    pub(crate) fn title(&self) -> SharedString {
        (self.title)()
    }

    /// The knob called `slot`, and the section it is in.
    pub(crate) fn of(slot: &str) -> Option<(&'static Self, &'static Knob)> {
        Self::ALL
            .iter()
            .find_map(|section| Some((*section, section.knobs.iter().find(|knob| knob.slot == slot)?)))
    }
}

/// Knobs that are shown together: a section, or what there is to choose about one part of the window.
#[derive(Clone)]
pub(crate) struct Group {
    /// Its elements' name, `settings-<slot>`.
    pub(crate) slot: &'static str,
    title: fn() -> SharedString,
    pub(crate) knobs: Vec<&'static Knob>,
}

impl From<&'static Section> for Group {
    fn from(section: &'static Section) -> Self {
        Self {
            slot: section.slot,
            title: section.title,
            knobs: section.knobs.iter().collect(),
        }
    }
}

impl Group {
    /// The knobs called `slots`, in that order and without a title. `None` where there are none of them.
    pub(crate) fn of_slots(slots: &[String]) -> Option<Self> {
        let knobs: Vec<&'static Knob> = slots
            .iter()
            .filter_map(|slot| Section::of(slot))
            .map(|(_, knob)| knob)
            .collect();
        (!knobs.is_empty()).then_some(Self {
            slot: "",
            title: SharedString::default,
            knobs,
        })
    }

    /// Whether it says what it is about.
    pub(crate) const fn has_title(&self) -> bool {
        !self.slot.is_empty()
    }

    pub(crate) fn title(&self) -> SharedString {
        (self.title)()
    }

    /// Whether anything of it was changed.
    pub(crate) fn is_changed(&self, s: &Settings, dark: bool) -> bool {
        self.knobs.iter().any(|knob| knob.is_changed(s, dark))
    }

    /// Puts Glint's own back for all of it.
    pub(crate) fn reset(&self, s: &mut Settings, dark: bool) {
        for knob in &self.knobs {
            knob.reset(s, dark);
        }
    }

    /// What there is to choose about `part`.
    pub(crate) fn of_part(part: Part) -> Self {
        let (slot, title, knobs) = about(part);
        Self {
            slot,
            title,
            knobs: knobs
                .iter()
                .filter_map(|slot| Section::of(slot))
                .map(|(_, knob)| knob)
                .collect(),
        }
    }
}

/// The name of the group about `part`, its title, and its knobs by name.
const fn about(part: Part) -> (&'static str, fn() -> SharedString, &'static [&'static str]) {
    match part {
        Part::Window => ("part-window", || t!("Behind everything"), OF_WINDOW),
        Part::Title => (
            "part-title",
            || t!("Title bar"),
            &["color-title", "address", "window-buttons", "emblem"],
        ),
        Part::Address => (
            "part-address",
            || t!("Address bar"),
            &["address", "crumbs", "corners-controls", "cut-controls"],
        ),
        Part::Mark => ("part-mark", || t!("Emblem"), &["emblem"]),
        Part::Sidebar => ("part-sidebar", || t!("Sidebar"), OF_SIDEBAR),
        Part::Tabs => (
            "part-tabs",
            || t!("Tabs"),
            &[
                "tabs",
                "tab-shape",
                "tab-marks",
                "corners-tabs",
                "cut-tabs",
                "accent-from",
                "color-accent",
                "density",
            ],
        ),
        Part::Header => ("part-header", || t!("Folder header"), OF_HEADER),
        Part::Files => ("part-files", || t!("Files"), OF_FILES),
        Part::Toolbar => ("part-toolbar", || t!("Toolbar"), OF_TOOLBAR),
        Part::Preview => (
            "part-preview",
            || t!("Preview"),
            &[
                "color-preview",
                "sheet",
                "corners-sheet",
                "cut-panels",
                "lines",
                "line-style",
                "depth",
                "glass",
            ],
        ),
    }
}

/// The knobs about what is behind everything in the window.
const OF_WINDOW: &[&str] = &[
    "color-window",
    "scene-kind",
    "scene-strength",
    "two-skies",
    "pattern-kind",
    "pattern-strength",
    "color-pattern",
    "weather-kind",
    "weather-strength",
    "color-weather",
    "film",
    "glow-from",
    "color-glow",
    "glow-shape",
    "glow",
    "see-through",
    "desktop",
    "backdrop-kind",
    "backdrop-strength",
    "backdrop-speed",
    "backdrop-scale",
    "specks",
    "card-gap",
];

/// Those about the sidebar.
const OF_SIDEBAR: &[&str] = &[
    "color-sidebar",
    "sidebar-side",
    "rail",
    "tree-guides",
    "marks",
    "accent-from",
    "color-accent",
    "color-drive-bar",
    "corners-rows",
    "cut-rows",
    "density",
    "tabs",
    "strokes",
];

/// Those about the head over the files.
const OF_HEADER: &[&str] = &[
    "head-size",
    "head-cover",
    "color-head",
    "head-align",
    "head-case",
    "head-weight",
    "head-tracking",
    "head-effect",
    "head-picture",
    "head-chips",
    "head-band",
];

/// Those about the files and what they are on.
const OF_FILES: &[&str] = &[
    "color-sheet",
    "sheet",
    "see-through",
    "glass",
    "rows",
    "stripes",
    "tiles",
    "color-card",
    "marks",
    "color-selection",
    "names",
    "icon-look",
    "icon-tones",
    "folder-sign",
    "color-folder",
    "color-text",
    "density",
    "corners-rows",
    "corners-sheet",
    "cut-rows",
    "cut-sheet",
    "line-style",
];

/// Those about the toolbar.
const OF_TOOLBAR: &[&str] = &[
    "bar-edge",
    "bar-align",
    "bar-shape",
    "bar-fill",
    "glass",
    "color-toolbar",
    "bar-words",
    "corners-bar",
    "cut-bar",
    "bar-parts",
];

/// The parts of the window.
pub(crate) static PARTS_COLORS: Section = Section {
    slot: "colors",
    title: || t!("Colors of the window"),
    knobs: paints![Window, Title, Sidebar, Sheet, Head, Toolbar, Preview, Panel],
};

/// What is written and marked.
pub(crate) static TEXT_COLORS: Section = Section {
    slot: "text-colors",
    title: || t!("Text and marks"),
    knobs: &[
        paint!(Text),
        paint!(Quiet),
        pick!(
            "accent-from",
            t!("Highlight color from"),
            Some(t!("The theme's own, or the accent color chosen in Windows")),
            AccentFrom,
            accent,
            Shown::Words
        ),
        paint!(Accent),
        paint!(Selection),
        paint!(Line),
        paint!(DriveBar),
    ],
};

/// What Glint tells apart by color.
pub(crate) static SIGN_COLORS: Section = Section {
    slot: "sign-colors",
    title: || t!("Folders and kinds of files"),
    knobs: paints![Folder, Red, Orange, Yellow, Green, Teal, Blue, Purple, Pink],
};

/// The light behind the window.
pub(crate) static LIGHT: Section = Section {
    slot: "glow",
    title: || t!("Light behind the window"),
    knobs: &[
        pick!(
            "glow-from",
            t!("Color of the light"),
            Some(t!("Pictures, Music and other folders each have a color")),
            GlowFrom,
            glow.from,
            Shown::Words
        ),
        paint!(Glow),
        pick!(
            "glow-shape",
            t!("Shape of the light"),
            None,
            GlowShape,
            glow.shape,
            Shown::Words
        ),
        level!(
            "glow",
            t!("Strength of the light"),
            Some(t!("At nothing the window is one even color")),
            glow.strength
        ),
        level!(
            "see-through",
            t!("See through the files"),
            Some(t!("How much of what is behind shows under the files")),
            glow.through
        ),
        level!(
            "desktop",
            t!("See the desktop"),
            Some(t!("How much of its color shows through the window's own")),
            glow.desktop
        ),
    ],
};

/// The pattern.
pub(crate) static PATTERN: Section = Section {
    slot: "pattern",
    title: || t!("Pattern"),
    knobs: &[
        pick_by_mode!(
            "pattern-kind",
            t!("Pattern"),
            None,
            Pattern,
            texture.pattern,
            pattern,
            Shown::Pictures(Sample::Pattern)
        ),
        level!(
            "pattern-strength",
            t!("Strength of the pattern"),
            None,
            texture.strength
        ),
        paint!(Pattern),
    ],
};

/// The scene.
pub(crate) static SCENE: Section = Section {
    slot: "scene",
    title: || t!("Scene"),
    knobs: &[
        pick_by_mode!(
            "scene-kind",
            t!("Scene"),
            Some(t!("A picture behind the window, in the theme's colors")),
            Scene,
            scene.scene,
            scene,
            Shown::Pictures(Sample::Scene)
        ),
        level!("scene-strength", t!("Strength of the scene"), None, scene.strength),
        own!(
            "two-skies",
            t!("Day and night"),
            Some(t!(
                "Another scene, pattern and weather for the dark theme than for the light one"
            )),
            TwoSkies
        ),
        pick!(
            "mirrors",
            t!("Mirrored in Arabic"),
            Some(t!("What is turned round where text is read from the right")),
            Mirrors,
            mirrors,
            Shown::Words
        ),
    ],
};

/// What moves, and what the window is seen through.
pub(crate) static WEATHER: Section = Section {
    slot: "weather",
    title: || t!("Weather"),
    knobs: &[
        pick_by_mode!(
            "weather-kind",
            t!("Weather"),
            Some(t!("It stands still while another window is in front")),
            Weather,
            sky.weather,
            weather,
            Shown::Pictures(Sample::Weather)
        ),
        level!("weather-strength", t!("How much of it"), None, sky.strength),
        paint!(Weather),
        pick!(
            "film",
            t!("Over everything"),
            Some(t!("What the whole window is seen through")),
            Film,
            film,
            Shown::Words
        ),
    ],
};

/// The picture behind the window that is worked out, and what drifts over it.
pub(crate) static BACKDROP: Section = Section {
    slot: "backdrop",
    title: || t!("Living backdrop"),
    knobs: &[
        Knob {
            slot: "backdrop-kind",
            name: || t!("Living backdrop"),
            hint: || Some(t!("A picture behind the window that is worked out, and can move")),
            kind: Kind::Pick(Pick {
                names: || {
                    let none = std::iter::once(t!("None"));
                    none.chain(names(BackdropPreset::ALL, BackdropPreset::name)).collect()
                },
                get: |s, _| match s.style.backdrop.as_ref().map(|fx| &fx.what) {
                    None => 0,
                    Some(BackdropSource::Preset(preset)) => place(BackdropPreset::ALL, preset) + 1,
                    // The theme's own steps are none of these.
                    Some(BackdropSource::Custom(_)) => BackdropPreset::ALL.len() + 1,
                },
                set: |s, _, nth| {
                    let Some(nth) = nth.checked_sub(1) else {
                        s.style.backdrop = None;
                        return;
                    };
                    let Some(preset) = BackdropPreset::ALL.get(nth) else {
                        return;
                    };
                    // As plain, as fast and as large as the one before.
                    let what = BackdropSource::Preset(*preset);
                    match &mut s.style.backdrop {
                        Some(fx) => fx.what = what,
                        None => s.style.backdrop = Some(BackdropFx::new(what)),
                    }
                },
                shown: Shown::Words,
            }),
        },
        backdrop_level!("backdrop-strength", t!("Strength of the backdrop"), None, strength),
        backdrop_level!(
            "backdrop-speed",
            t!("Speed of the backdrop"),
            Some(t!("At nothing it stands still")),
            speed
        ),
        backdrop_level!("backdrop-scale", t!("Size of its shapes"), None, scale),
        Knob {
            slot: "specks",
            name: || t!("Drifting over the window"),
            hint: || Some(t!("Specks that fall, rise or drift over everything")),
            kind: Kind::Pick(Pick {
                names: || {
                    let none = std::iter::once(t!("None"));
                    none.chain(names(Speck::ALL, Speck::name)).collect()
                },
                get: |s, _| match &*s.style.emitters {
                    [] => 0,
                    [
                        Emitter {
                            draw: Mote::Speck(speck),
                            ..
                        },
                    ] => place(Speck::ALL, speck) + 1,
                    // What a theme has of its own is none of these.
                    _ => Speck::ALL.len() + 1,
                },
                set: |s, _, nth| {
                    let Some(nth) = nth.checked_sub(1) else {
                        s.style.emitters = Emitters::default();
                        return;
                    };
                    if let Some(speck) = Speck::ALL.get(nth) {
                        s.style.emitters = std::iter::once(Emitter::new(Mote::Speck(*speck))).collect();
                    }
                },
                shown: Shown::Words,
            }),
        },
    ],
};

/// What is done to the picture of the whole window.
pub(crate) static EFFECTS: Section = Section {
    slot: "effects",
    title: || t!("Effects over the whole window"),
    knobs: &[
        effect!("effect-crt", t!("Old screen"), crt, Crt),
        effect!("effect-print", t!("Printed"), print, Print),
        effect!("effect-dither", t!("Few colors"), dither, Dither),
        effect!("effect-bloom", t!("Light round what is bright"), bloom, Bloom),
        effect!("effect-grain", t!("Film grain"), grain, Wash),
        effect!("effect-vignette", t!("Shaded corners"), vignette, Wash),
    ],
};

/// How round things are.
pub(crate) static CORNERS: Section = Section {
    slot: "corners",
    title: || t!("Corners"),
    knobs: &[
        pick!(
            "corners",
            t!("Corners"),
            None,
            Corners,
            corners,
            Shown::Pictures(Sample::Corners)
        ),
        round!("corners-sheet", t!("Corners of the window's parts"), sheet),
        round!("corners-rows", t!("Corners of files and rows"), rows),
        round!("corners-tabs", t!("Corners of tabs"), tabs),
        round!("corners-controls", t!("Corners of buttons and boxes"), controls),
        round!("corners-panels", t!("Corners of menus and dialogs"), panels),
        round!("corners-bar", t!("Corners of the toolbar"), bar),
        pick!(
            "corner-cut",
            t!("Cut of the corners"),
            Some(t!("What a corner is where it isn't square")),
            CornerShape,
            shape,
            Shown::Words
        ),
        cut!("cut-sheet", t!("Cut of the window's parts"), sheet),
        cut!("cut-rows", t!("Cut of files and rows"), rows),
        cut!("cut-tabs", t!("Cut of tabs"), tabs),
        cut!("cut-controls", t!("Cut of buttons and boxes"), controls),
        cut!("cut-panels", t!("Cut of menus and dialogs"), panels),
        cut!("cut-bar", t!("Cut of the toolbar"), bar),
    ],
};

/// What the parts are made of, and how they move.
pub(crate) static SURFACES: Section = Section {
    slot: "surfaces",
    title: || t!("Surfaces"),
    knobs: &[
        pick!(
            "sheet",
            t!("What the files lie on"),
            None,
            SheetShape,
            sheet,
            Shown::Pictures(Sample::Sheet)
        ),
        pick!(
            "lines",
            t!("Lines"),
            Some(t!("Round the parts and between them")),
            Lines,
            lines,
            Shown::Words
        ),
        pick!(
            "line-style",
            t!("How lines are drawn"),
            None,
            LineStyle,
            line_style,
            Shown::Words
        ),
        pick!(
            "line-width",
            t!("Width of lines"),
            None,
            LineWidth,
            line_width,
            Shown::Words
        ),
        pick!("depth", t!("Shadows"), None, Depth, depth, Shown::Words),
        pick!(
            "glass",
            t!("Made of glass"),
            Some(t!("It shows what is behind it, blurred and bent at its edges")),
            GlassOn,
            glass.on,
            Shown::Words
        ),
        pick!(
            "glass-kind",
            t!("Kind of glass"),
            None,
            GlassKind,
            glass.kind,
            Shown::Words
        ),
        level!(
            "glass-tint",
            t!("Color in the glass"),
            Some(t!("How much of its own color it has")),
            glass.tint
        ),
        pick_or!(
            "glass-edge",
            t!("Edge of the glass"),
            t!("As its kind has it"),
            BevelProfile,
            material.bevel_profile
        ),
        pick_or!(
            "glass-finish",
            t!("Surface of the glass"),
            t!("As its kind has it"),
            Finish,
            material.finish
        ),
        pick_or!(
            "glass-light",
            t!("Light on the glass"),
            t!("As its kind has it"),
            LightMode,
            material.light_mode
        ),
        pick!(
            "meters",
            t!("Bars that fill up"),
            Some(t!("How full a drive is, and how far a copy has come")),
            MeterStyle,
            meter,
            Shown::Words
        ),
        pick!("motion", t!("Motion"), None, Motion, motion, Shown::Words),
        pick!(
            "window-buttons",
            t!("The window's buttons"),
            None,
            Buttons,
            buttons,
            Shown::Words
        ),
    ],
};

/// The files.
pub(crate) static FILES: Section = Section {
    slot: "file-look",
    title: || t!("Files"),
    knobs: &[
        pick!("rows", t!("Rows of the list"), None, Rows, rows, Shown::Words),
        flag!(
            "stripes",
            t!("Stripes"),
            Some(t!("Every other row a little darker")),
            list.stripes
        ),
        pick!("tiles", t!("Tiles of the grid"), None, Tiles, tiles, Shown::Words),
        paint!(Card),
        pick!(
            "marks",
            t!("Mark on what is selected"),
            None,
            Marks,
            marks,
            Shown::Words
        ),
        pick!("names", t!("Names of files"), None, Names, drawn.names, Shown::Words),
    ],
};

/// The pictures of files and folders.
pub(crate) static ICONS: Section = Section {
    slot: "icons",
    title: || t!("Icons"),
    knobs: &[
        pick!(
            "icon-look",
            t!("How icons are drawn"),
            None,
            Icons,
            drawn.icons,
            Shown::Pictures(Sample::Icons)
        ),
        pick!(
            "icon-tones",
            t!("Colors of the icons"),
            None,
            Tones,
            drawn.tones,
            Shown::Pictures(Sample::Tones)
        ),
        own!(
            "folder-sign",
            t!("Sign on folders"),
            Some(t!("On every folder that has none of its own")),
            FolderSign
        ),
        pick!(
            "strokes",
            t!("Lines of the signs"),
            Some(t!("On buttons and in menus")),
            Strokes,
            drawn.strokes,
            Shown::Words
        ),
    ],
};

/// The head over the files.
pub(crate) static HEADER: Section = Section {
    slot: "folder-header",
    title: || t!("Folder header"),
    knobs: &[
        pick!(
            "head-size",
            t!("Header size"),
            Some(t!("The folder's name over its files")),
            HeadSize,
            head.size,
            Shown::Words
        ),
        pick!(
            "head-cover",
            t!("Behind the header"),
            None,
            HeadCover,
            head.cover,
            Shown::Words
        ),
        pick!(
            "head-align",
            t!("Place of the header"),
            None,
            HeadAlign,
            head.align,
            Shown::Words
        ),
        pick!(
            "head-case",
            t!("Letters of the name"),
            None,
            HeadCase,
            head.case,
            Shown::Words
        ),
        pick!(
            "head-weight",
            t!("Weight of the name"),
            None,
            HeadWeight,
            head.weight,
            Shown::Words
        ),
        pick!(
            "head-tracking",
            t!("Room between the name's letters"),
            None,
            HeadTracking,
            head.tracking,
            Shown::Words
        ),
        pick!(
            "head-effect",
            t!("Round the name's letters"),
            None,
            HeadEffect,
            head.effect,
            Shown::Words
        ),
        flag!(
            "head-picture",
            t!("Folder picture"),
            Some(t!("The folder's picture beside its name")),
            style.head.picture
        ),
        flag!(
            "head-chips",
            t!("Folder facts"),
            Some(t!("How many items there are, and what kinds")),
            style.head.chips
        ),
        flag!(
            "head-band",
            t!("Band of color"),
            Some(t!(
                "What kinds of files are in the folder, as a thin line of their colors"
            )),
            style.head.band
        ),
    ],
};

/// The toolbar.
pub(crate) static TOOLBAR: Section = Section {
    slot: "toolbar",
    title: || t!("Toolbar"),
    knobs: &[
        pick!(
            "bar-edge",
            t!("Toolbar position"),
            Some(t!(
                "Over the files or under them. The toolbar can be dragged there too."
            )),
            BarEdge,
            bar.edge,
            Shown::Words
        ),
        pick!(
            "bar-align",
            t!("Toolbar alignment"),
            None,
            BarAlign,
            bar.align,
            Shown::Words,
            sides
        ),
        pick!(
            "bar-shape",
            t!("Toolbar shape"),
            None,
            BarShape,
            bar.shape,
            Shown::Words
        ),
        pick!("bar-fill", t!("Toolbar fill"), None, BarFill, bar.fill, Shown::Words),
        pick!(
            "bar-words",
            t!("Toolbar words"),
            None,
            BarWords,
            bar.words,
            Shown::Words
        ),
        own!(
            "bar-parts",
            t!("Toolbar buttons"),
            Some(t!(
                "What is turned off here stays in the toolbar's menus and on its key"
            )),
            BarParts
        ),
    ],
};

/// Where the window's parts stand.
pub(crate) static LAYOUT: Section = Section {
    slot: "layout",
    title: || t!("Layout"),
    knobs: &[
        pick!(
            "tabs",
            t!("Tabs"),
            Some(t!("A list in the sidebar, or a row over the files or in the title bar")),
            TabsAt,
            tabs,
            Shown::Words
        ),
        pick!(
            "tab-shape",
            t!("Shape of tabs"),
            None,
            TabShape,
            tab_shape,
            Shown::Words
        ),
        pick_or_rest!("tab-marks", t!("Mark on the open tab"), Marks, tab_marks, Shown::Words),
        pick!(
            "sidebar-side",
            t!("Side of the sidebar"),
            None,
            SidebarAt,
            sidebar,
            Shown::Words,
            sides
        ),
        pick!(
            "rail",
            t!("How the sidebar stands"),
            None,
            RailStyle,
            rail,
            Shown::Words
        ),
        pick!(
            "tree-guides",
            t!("Lines of the folder tree"),
            Some(t!("From a folder of the sidebar to what is in it")),
            TreeGuides,
            guides,
            Shown::Words
        ),
        pick!(
            "card-gap",
            t!("Room between the window's parts"),
            None,
            CardGap,
            card_gap,
            Shown::Words
        ),
        pick!("address", t!("Address bar"), None, Address, address, Shown::Words),
        pick!(
            "crumbs",
            t!("Between the folders of the address"),
            None,
            CrumbStyle,
            crumbs,
            Shown::Words
        ),
        pick!(
            "density",
            t!("Row height"),
            Some(t!("Files, tabs and the sidebar's places")),
            Density,
            density,
            Shown::Words
        ),
        own!(
            "emblem",
            t!("Emblem"),
            Some(t!("In the corner of the window, in place of Glint's mark")),
            Emblem
        ),
    ],
};

/// The angle a color goes over to another at, from the eighth `nth` of the clock.
pub(crate) fn eighth(nth: usize) -> u16 {
    u16::try_from(nth % 8).unwrap_or_default() * 45
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn every_knob_has_a_name_of_its_own_and_goes_back_to_glints() {
        let mut slots = HashSet::new();
        for section in Section::ALL {
            for knob in section.knobs {
                assert!(slots.insert(knob.slot), "{} is there twice", knob.slot);
                assert!(!knob.name().is_empty());
                let mut s = Settings::default();
                assert!(!knob.is_changed(&s, true), "{} is Glint's own at first", knob.slot);
                match &knob.kind {
                    Kind::Pick(pick) => {
                        let count = (pick.names)().len();
                        for nth in 0..count {
                            (pick.set)(&mut s, true, nth);
                            assert_eq!((pick.get)(&s, true), nth, "{}", knob.slot);
                        }
                        (pick.set)(&mut s, true, count);
                        assert_eq!(
                            (pick.get)(&s, true),
                            count - 1,
                            "{}: there is no such option",
                            knob.slot
                        );
                        let usual = (pick.get)(&Settings::default(), true);
                        (pick.set)(&mut s, true, usize::from(usual == 0));
                    }
                    Kind::Flag { get, set } => set(&mut s, !get(&Settings::default())),
                    Kind::Level { set, .. } => {
                        // There is nothing to choose about a backdrop while there is none.
                        if knob.slot.starts_with("backdrop-") {
                            let what = BackdropSource::Preset(BackdropPreset::Aurora);
                            s.style.backdrop = Some(BackdropFx::new(what));
                        }
                        set(&mut s, Percent::new(3));
                    }
                    Kind::Paint(paint) => {
                        paint.choose(s.style.palette_mut(true), Some(paint_of(9)));
                    }
                    Kind::Own(_) => continue,
                }
                assert!(knob.is_changed(&s, true), "{}", knob.slot);
                knob.reset(&mut s, true);
                assert!(!knob.is_changed(&s, true), "{}", knob.slot);
                if matches!(knob.kind, Kind::Level { .. }) {
                    s.style.backdrop = None;
                }
                assert_eq!(s, Settings::default(), "{}", knob.slot);
            }
        }
    }

    fn paint_of(red: u8) -> glint_model::style::Fill {
        glint_model::style::Fill::plain(glint_model::style::Color([red, 0, 0]))
    }

    #[test]
    fn a_part_has_every_knob_that_is_named_for_it() {
        let counts = [
            (Part::Window, 23),
            (Part::Title, 4),
            (Part::Address, 4),
            (Part::Mark, 1),
            (Part::Sidebar, 13),
            (Part::Tabs, 8),
            (Part::Header, 11),
            (Part::Files, 22),
            (Part::Toolbar, 10),
            (Part::Preview, 8),
        ];
        for (part, count) in counts {
            let group = Group::of_part(part);
            assert_eq!(group.knobs.len(), count, "{part:?} has a knob that isn't there");
            assert!(!group.title().is_empty());
        }
    }

    #[test]
    fn day_and_night_begin_as_they_were_and_come_together_as_the_one_shown() {
        let mut s = Settings::default();
        s.style.scene.scene = Scene::Peaks;
        set_two_skies(&mut s, true, true);
        assert!(has_two_skies(&s));
        assert_eq!(
            (s.style.scene_in(false).scene, s.style.scene_in(true).scene),
            (Scene::Peaks, Scene::Peaks)
        );
        let Some((_, knob)) = Section::of("scene-kind") else {
            panic!("the scene is a knob");
        };
        let Kind::Pick(pick) = &knob.kind else {
            panic!("one of a few");
        };
        (pick.set)(&mut s, true, place(Scene::ALL, &Scene::Planets));
        assert_eq!(
            (s.style.scene_in(false).scene, s.style.scene_in(true).scene),
            (Scene::Peaks, Scene::Planets)
        );
        set_two_skies(&mut s, false, true);
        assert_eq!(s.style.scene.scene, Scene::Planets);
        assert!(!has_two_skies(&s));
    }
}
