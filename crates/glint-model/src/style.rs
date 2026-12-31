//! How Glint is dressed: its colors, its corners, and where the window's parts stand and how large they are.
//!
//! [`Style`] is saved as one object of the settings, `style`, and only what was changed in it. It holds nothing but looks:
//! no path, no command and no shortcut. That is what lets a stranger's [`ThemeFile`] be tried without a second thought.
//!
//! A [`Palette`] names a few colors and the theme works out the rest from them (`glint_kit::theme`). Text that could not
//! be read on the colors chosen is brought to where it can ([`Color::readable_on`]), so no palette hides the files.

use crate::english;
use crate::num::saturating_u8;
use crate::store::lenient_deserialize;
use crate::wallpaper::Percent;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::borrow::Cow;

use apart::among_colors;

mod apart;
mod borrowed;
mod colors;
pub mod craft;
mod cycle;
mod drawing;
mod drawings;
mod emitter;
mod file;
mod fill;
mod hang;
mod hsv;
mod ink;
pub mod make;
mod material;
mod mood;
mod parts;
mod postfx;
mod sculpt;
mod shade;
mod shader;
mod shelf;
mod space;
mod sticker;
mod syntax;
#[cfg(test)]
mod tests;
mod treemap;

pub use apart::{Apart, Aparts};
pub use colors::{Colors, Usual, Written};
pub use cycle::{CycleStop, DayCycle};
pub use drawing::{Drawing, DrawingError, Slice};
pub use drawings::Drawings;
pub use emitter::{Emitter, Emitters, FadeCurve, Inks, Mote, SpawnEdge, Speck};
pub use file::{Listed, MOST_BYTES, ThemeFile, ThemeFileError};
pub use fill::{ColorStop, DOTS, Fill, Mesh, RadialShape, Sampler, Spread, Stops};
pub use hang::{Hung, Opened, Place, Toward, Wall};
pub use hsv::Hsv;
pub use ink::{Ink, Role};
pub use material::{BevelProfile, Finish, LightMode, MaterialSpec, Materials, Pane};
pub use mood::{MoodOverride, Moods, PlaceKind};
pub use parts::{Part, Parts};
pub use postfx::{Bloom, Crt, Dither, DitherKind, PostFx, Print, PrintKind, Wash};
pub use sculpt::{
    CardGap, CornerShape, CornerShapes, CrumbStyle, HeadEffect, HeadTracking, LineStyle, LineWidth, MeterStyle,
    RailStyle, TabShape, TreeGuides,
};
pub use shade::Shade;
pub use shader::{
    BackdropFx, BackdropPreset, BackdropSource, Inputs, Op, OpCode, Packed, ShaderError, ShaderProgram, Source,
};
pub use shelf::{Facts, Found, Offers, Order, Shelf, Sought};
pub use space::ColorSpace;
pub use sticker::{Frames, ModeFilter, Motif, Moved, Moves, Parallax, Spot, StickOn, Sticker, Stickers, kept_clear};
pub use syntax::SyntaxColors;
pub use treemap::{MapTones, Rank, TreemapTone};

/// A color, as `#rrggbb` in a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Color(pub [u8; 3]);

impl Color {
    /// White.
    pub const WHITE: Self = Self([255, 255, 255]);
    /// Black.
    pub const BLACK: Self = Self([0, 0, 0]);

    /// The color `text` writes: `#rrggbb` or `#rgb`, the `#` left out or not. `None` for anything else.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let digits = text.trim();
        let digits = digits.strip_prefix('#').unwrap_or(digits);
        let digits: Option<Vec<u32>> = digits.chars().map(|c| c.to_digit(16)).collect();
        let byte = |high: u32, low: u32| u8::try_from(high * 16 + low).ok();
        match *digits?.as_slice() {
            [r, g, b] => Some(Self([byte(r, r)?, byte(g, g)?, byte(b, b)?])),
            [r, r2, g, g2, b, b2] => Some(Self([byte(r, r2)?, byte(g, g2)?, byte(b, b2)?])),
            _ => None,
        }
    }

    /// The color as `#rrggbb`.
    #[must_use]
    pub fn hex(self) -> String {
        let [r, g, b] = self.0;
        format!("#{r:02x}{g:02x}{b:02x}")
    }

    /// How light it is to the eye, from 0 to 1 (WCAG's relative luminance).
    #[must_use]
    pub fn luminance(self) -> f64 {
        let [r, g, b] = self.0.map(|channel| {
            let c = f64::from(channel) / 255.;
            if c <= 0.03928 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        });
        0.2126 * r + 0.7152 * g + 0.0722 * b
    }

    /// How well one reads on the other, from 1 (not at all) to 21 (WCAG's contrast).
    #[must_use]
    pub fn contrast(self, other: Self) -> f64 {
        let (a, b) = (self.luminance(), other.luminance());
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    /// The color at `share` (0 to 1) of the way to `other`.
    #[must_use]
    pub fn toward(self, other: Self, share: f64) -> Self {
        let share = share.clamp(0., 1.);
        let [r, g, b] = self.0;
        let [r2, g2, b2] = other.0;
        let part =
            |from: u8, to: u8| saturating_u8((f64::from(from) + (f64::from(to) - f64::from(from)) * share).round());
        Self([part(r, r2), part(g, g2), part(b, b2)])
    }

    /// The color of a veil that makes a sheet of this color of a window of the color `ground`, where it covers `cover` of what
    /// is under it. Where no veil that thin can, it is the nearest that one gets, which is between the two.
    #[must_use]
    pub fn veil_over(self, ground: Self, cover: f64) -> Self {
        if cover <= 0. {
            return self;
        }
        let [r, g, b] = self.0;
        let [r2, g2, b2] = ground.0;
        let part = |sheet: u8, under: u8| {
            saturating_u8(((f64::from(sheet) - (1. - cover) * f64::from(under)) / cover).round())
        };
        Self([part(r, r2), part(g, g2), part(b, b2)])
    }

    /// The most of `light` that can be over this ground, of `most`, with `text` still at `least` on it (WCAG's contrast).
    #[must_use]
    pub fn most_light(self, light: Self, text: Self, least: f64, most: f64) -> f64 {
        const STEPS: u8 = 24;
        let shares = (0..=STEPS).map(|step| most * f64::from(step) / f64::from(STEPS));
        let reads = |share: &f64| text.contrast(self.toward(light, *share)) >= least;
        shares.take_while(reads).last().unwrap_or(0.)
    }

    /// Whether what is on it has to be light: white reads better on it than black.
    #[must_use]
    pub fn is_dark(self) -> bool {
        self.contrast(Self::WHITE) >= self.contrast(Self::BLACK)
    }

    /// This color where it reads on `ground` at least as well as `least` asks, and else the nearest to it that does, on
    /// its way to white or to black. On a ground where neither gets there, the better of the two.
    #[must_use]
    pub fn readable_on(self, ground: Self, least: f64) -> Self {
        self.readable_on_each(&[ground], least)
    }

    /// [`Self::readable_on`] for several `grounds`: one color that reads on each of them.
    #[must_use]
    pub fn readable_on_each(self, grounds: &[Self], least: f64) -> Self {
        let reads = |color: Self| {
            let each = grounds.iter().map(|ground| color.contrast(*ground));
            each.fold(f64::INFINITY, f64::min)
        };
        if reads(self) >= least {
            return self;
        }
        let end = if reads(Self::WHITE) >= reads(Self::BLACK) {
            Self::WHITE
        } else {
            Self::BLACK
        };
        (1..=20_u8)
            .map(|step| self.toward(end, f64::from(step) / 20.))
            .find(|color| reads(*color) >= least)
            .unwrap_or(end)
    }
}

impl Serialize for Color {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.hex())
    }
}

impl<'de> Deserialize<'de> for Color {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Self::parse(&text).ok_or_else(|| serde::de::Error::custom("not a color: #rrggbb"))
    }
}

/// The eight hues that kinds of files, places, labels and code are told apart by. One that isn't chosen is as Glint has it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize)]
pub struct Hues {
    /// Pictures, and what is wrong.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub red: Option<Color>,
    /// Music and archives.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub orange: Option<Color>,
    /// Shortcuts and keys.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub yellow: Option<Color>,
    /// Spreadsheets, downloads, and what went well.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub green: Option<Color>,
    /// Programs' own files.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub teal: Option<Color>,
    /// Documents.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blue: Option<Color>,
    /// Videos and code.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub purple: Option<Color>,
    /// The gallery.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pink: Option<Color>,
}

impl Hues {
    /// Whether none is chosen.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// The one chosen for what has the hue of `color` in Glint. None where that is a gray, or none is chosen for it.
    #[must_use]
    pub fn of(&self, color: Color) -> Option<Color> {
        // Where one hue ends and the next begins, in degrees round the wheel.
        const ENDS: [f64; 8] = [12., 42., 62., 165., 195., 226., 285., 335.];
        let Hsv { hue, saturation, .. } = Hsv::of(color, Hsv::default());
        if saturation < 0.4 {
            return None;
        }
        let hues = [
            self.red,
            self.orange,
            self.yellow,
            self.green,
            self.teal,
            self.blue,
            self.purple,
            self.pink,
        ];
        let at = ENDS.iter().position(|end| hue < *end).unwrap_or(0);
        hues[at]
    }
}

/// The colors chosen for the dark or for the light. One that isn't chosen is Glint's own, or comes from those that are.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Palette {
    /// The window itself: the title bar and the sidebar. It can be dark round light files, or the other way round.
    pub window: Option<Fill>,
    /// The title bar, where it isn't the window's color.
    pub title: Option<Fill>,
    /// The sidebar, where it isn't.
    pub sidebar: Option<Fill>,
    /// The sheet the files are on.
    pub sheet: Option<Fill>,
    /// The head over the files, where it has a color of its own.
    pub head: Option<Fill>,
    /// The toolbar, where it has.
    pub toolbar: Option<Fill>,
    /// The preview pane, where it has.
    pub preview: Option<Fill>,
    /// What floats: menus, dialogs and the toolbar.
    pub panel: Option<Fill>,
    /// What a row or a tile lies on where each is a card, and the shelf that tiles stand on.
    pub card: Option<Fill>,
    /// Text.
    pub text: Option<Color>,
    /// Text that stands back: details, captions and hints.
    pub quiet: Option<Color>,
    /// The accent: what is chosen or on.
    pub accent: Option<Fill>,
    /// What marks what is selected, where the accent doesn't.
    pub selection: Option<Fill>,
    /// The lines that parts of the window are told apart by.
    pub line: Option<Fill>,
    /// The bars that show how full a drive is. Each as it suits the place it is in, while none is chosen.
    pub drive_bar: Option<Color>,
    /// Folders.
    pub folder: Option<Color>,
    /// What kinds of files and places are told apart by.
    pub hues: Hues,
    /// The light behind the window, with [`GlowFrom::Own`]. The accent while none is chosen.
    pub glow: Option<Fill>,
    /// The pattern on the window. The color of text while none is chosen.
    pub pattern_color: Option<Color>,
    /// The weather. Of the window's own colors, each kind in those that suit it, while none is chosen.
    pub weather_color: Option<Color>,
    /// The scene behind the window in this mode alone: a meadow by day can be a town by night.
    pub scene: Option<Scene>,
    /// The pattern in this mode alone.
    pub pattern: Option<Pattern>,
    /// The weather in this mode alone.
    pub weather: Option<Weather>,
    /// The colors of code, where they aren't the eight hues'.
    pub syntax: Option<SyntaxColors>,
    /// What colors a map of the disk has.
    pub treemap: Option<TreemapTone>,
}

impl Serialize for Palette {
    /// What is chosen, and nothing of the rest. A fill that a Glint from before it doesn't draw is written twice: under
    /// its name as the nearest that one draws, so that an old Glint has the theme's colors, and as it is under the name
    /// with `Fill` after it.
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap as _;
        let mut out = serializer.serialize_map(None)?;
        // What was a fill from the first: an old Glint reads one of two colors there.
        macro_rules! ground {
            ($json:literal, $whole:literal, $field:ident) => {
                if let Some(fill) = &self.$field {
                    out.serialize_entry($json, &fill.fallback())?;
                    if fill.is_rich() {
                        out.serialize_entry($whole, fill)?;
                    }
                }
            };
        }
        // What was one color until fills could be more: an old Glint reads a color there, and nothing else.
        macro_rules! paper {
            ($json:literal, $whole:literal, $field:ident) => {
                if let Some(fill) = &self.$field {
                    out.serialize_entry($json, &fill.middle())?;
                    if !fill.is_plain() {
                        out.serialize_entry($whole, fill)?;
                    }
                }
            };
        }
        macro_rules! chosen {
            ($($json:literal => $($field:ident).+),+ $(,)?) => {
                $(if let Some(chosen) = &self.$($field).+ {
                    out.serialize_entry($json, chosen)?;
                })+
            };
        }
        ground!("window", "windowFill", window);
        ground!("title", "titleFill", title);
        ground!("sidebar", "sidebarFill", sidebar);
        paper!("sheet", "sheetFill", sheet);
        ground!("head", "headFill", head);
        ground!("toolbar", "toolbarFill", toolbar);
        ground!("preview", "previewFill", preview);
        paper!("panel", "panelFill", panel);
        paper!("card", "cardFill", card);
        chosen!("text" => text, "quiet" => quiet);
        ground!("accent", "accentFill", accent);
        ground!("selection", "selectionFill", selection);
        paper!("line", "lineFill", line);
        chosen! {
            "driveBar" => drive_bar,
            "folder" => folder,
            "red" => hues.red,
            "orange" => hues.orange,
            "yellow" => hues.yellow,
            "green" => hues.green,
            "teal" => hues.teal,
            "blue" => hues.blue,
            "purple" => hues.purple,
            "pink" => hues.pink,
        }
        ground!("glow", "glowFill", glow);
        chosen! {
            "patternColor" => pattern_color,
            "weatherColor" => weather_color,
            "scene" => scene,
            "pattern" => pattern,
            "weather" => weather,
            "syntax" => syntax,
            "treemap" => treemap,
        }
        out.end()
    }
}

// A fill's name with `Fill` after it is read after the name itself, so that what it says is what is left.
lenient_deserialize!(Palette {
    "window" => window,
    "windowFill" => window,
    "title" => title,
    "titleFill" => title,
    "sidebar" => sidebar,
    "sidebarFill" => sidebar,
    "sheet" => sheet,
    "sheetFill" => sheet,
    "head" => head,
    "headFill" => head,
    "toolbar" => toolbar,
    "toolbarFill" => toolbar,
    "preview" => preview,
    "previewFill" => preview,
    "panel" => panel,
    "panelFill" => panel,
    "card" => card,
    "cardFill" => card,
    "text" => text,
    "quiet" => quiet,
    "accent" => accent,
    "accentFill" => accent,
    "selection" => selection,
    "selectionFill" => selection,
    "line" => line,
    "lineFill" => line,
    "driveBar" => drive_bar,
    "folder" => folder,
    "red" => hues.red,
    "orange" => hues.orange,
    "yellow" => hues.yellow,
    "green" => hues.green,
    "teal" => hues.teal,
    "blue" => hues.blue,
    "purple" => hues.purple,
    "pink" => hues.pink,
    "glow" => glow,
    "glowFill" => glow,
    "patternColor" => pattern_color,
    "weatherColor" => weather_color,
    "scene" => scene,
    "pattern" => pattern,
    "weather" => weather,
    "syntax" => syntax,
    "treemap" => treemap,
});

/// Declares a choice of a few: its saved name, and its name in English, translated where it is shown.
macro_rules! choice {
    ($(#[$about:meta])* $name:ident { $($(#[$doc:meta])* $value:ident $saved:literal $shown:expr,)+ } default $default:ident) => {
        $(#[$about])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
        pub enum $name {
            $($(#[$doc])* #[serde(rename = $saved)] $value,)+
        }

        impl $name {
            /// Every one, in the order Settings offers them.
            pub const ALL: &[Self] = &[$(Self::$value,)+];

            /// Its name in a file.
            #[must_use]
            pub const fn slot(self) -> &'static str {
                match self {
                    $(Self::$value => $saved,)+
                }
            }

            /// Its name in English, translated where it is shown.
            #[must_use]
            pub const fn name(self) -> &'static str {
                match self {
                    $(Self::$value => $shown,)+
                }
            }
        }

        impl Default for $name {
            fn default() -> Self {
                Self::$default
            }
        }
    };
}
use choice;

choice! {
    /// How round corners are.
    Corners {
        /// Not at all.
        Square "square" english!("Square"),
        /// A little.
        Slight "slight" english!("Slight"),
        /// As Glint has them.
        Soft "soft" english!("Soft"),
        /// Rounder.
        Round "round" english!("Round"),
        /// As round as they get.
        Full "full" english!("Very round"),
    } default Soft
}

impl Corners {
    /// How many times Glint's own radius a corner has.
    #[must_use]
    pub const fn times(self) -> f32 {
        match self {
            Self::Square => 0.,
            Self::Slight => 0.5,
            Self::Soft => 1.,
            Self::Round => 1.5,
            Self::Full => 2.,
        }
    }
}

/// How round the corners of some things are, where that isn't how round all of them are.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Rounds {
    /// The highlight of a row and of a tile.
    pub rows: Option<Corners>,
    /// The tabs.
    pub tabs: Option<Corners>,
    /// Buttons and fields.
    pub controls: Option<Corners>,
    /// Menus, dialogs and cards.
    pub panels: Option<Corners>,
    /// The sheet the files are on.
    pub sheet: Option<Corners>,
    /// The toolbar.
    pub bar: Option<Corners>,
}

choice! {
    /// How much air rows have: the files', the tabs' and the sidebar's.
    Density {
        /// More of them in a window.
        Compact "compact" english!("Compact"),
        /// As Glint has them.
        Regular "regular" english!("Regular"),
        /// Fewer, with more air.
        Roomy "roomy" english!("Roomy"),
    } default Regular
}

impl Density {
    /// How high a row is, in rems, where Glint's own is `usual`.
    #[must_use]
    pub const fn row(self, usual: f32) -> f32 {
        match self {
            Self::Compact => usual - 0.25,
            Self::Regular => usual,
            Self::Roomy => usual + 0.375,
        }
    }
}

choice! {
    /// How large the head over the files is: the folder's picture and its name.
    HeadSize {
        /// No head.
        Hidden "hidden" english!("Hidden"),
        /// One line.
        Small "small" english!("Small"),
        /// As Glint has it.
        Regular "regular" english!("Regular"),
        /// Larger.
        Large "large" english!("Large"),
        /// A title page.
        Huge "huge" english!("Huge"),
        /// A poster: the name is as large as it can be.
        Poster "poster" english!("As on a poster"),
    } default Regular
}

choice! {
    /// Where the open tabs are.
    TabsAt {
        /// A list at the top of the sidebar.
        Sidebar "sidebar" english!("In the sidebar"),
        /// A row over the files.
        Top "top" english!("On top"),
        /// A row over the files, the one shown a part of their sheet, as the tabs of paper folders are.
        Folder "folder" english!("Folder tabs"),
        /// The title bar, with the address in a row of its own under it, as the windows of Windows 11 have them.
        Title "title" english!("In the title bar"),
    } default Sidebar
}

impl TabsAt {
    /// Whether they are in a row, and in no list in the sidebar.
    #[must_use]
    pub const fn are_in_a_row(self) -> bool {
        !matches!(self, Self::Sidebar)
    }

    /// Whether they are in a row over the files.
    #[must_use]
    pub const fn are_over_files(self) -> bool {
        matches!(self, Self::Top | Self::Folder)
    }
}

choice! {
    /// The side of the window the sidebar is at. In a language read from the right, the start is the right, and the names
    /// are the other way round.
    SidebarAt {
        /// Where reading starts.
        Start "start" english!("Left"),
        /// Where it ends.
        End "end" english!("Right"),
    } default Start
}

choice! {
    /// The edge of the files the toolbar is at.
    BarEdge {
        /// Under the title bar.
        Top "top" english!("Top"),
        /// At the foot.
        Bottom "bottom" english!("Bottom"),
    } default Bottom
}

choice! {
    /// Where along its edge the toolbar is. The names are [`SidebarAt`]'s.
    BarAlign {
        /// Where reading starts.
        Start "start" english!("Left"),
        /// In the middle.
        Center "center" english!("Middle"),
        /// Where it ends.
        End "end" english!("Right"),
    } default Center
}

choice! {
    /// What the toolbar's buttons say.
    BarWords {
        /// Their words while there is room.
        Auto "auto" english!("Icons and words"),
        /// Their pictures alone.
        Icons "icons" english!("Icons only"),
    } default Auto
}

choice! {
    /// What the toolbar is drawn as.
    BarShape {
        /// An island that floats.
        Floating "floating" english!("Floating"),
        /// A part of the window: no fill, no outline and no shadow.
        Flat "flat" english!("Flat"),
        /// A strip from one side of the files to the other.
        Strip "strip" english!("Full width"),
    } default Floating
}

choice! {
    /// What the toolbar is filled with.
    BarFill {
        /// What everything that floats is.
        Panel "panel" english!("Like menus"),
        /// The color of text, with the color of the files for its words.
        Ink "ink" english!("The text color"),
        /// The accent.
        Accent "accent" english!("The accent color"),
    } default Panel
}

choice! {
    /// What the light behind the window takes its color from.
    GlowFrom {
        /// The place shown: Pictures, Music and the others each have a color.
        Place "place" english!("The folder"),
        /// The accent, everywhere.
        Accent "accent" english!("The accent color"),
        /// Colors chosen for it.
        Own "own" english!("My own"),
    } default Place
}

choice! {
    /// Where the light behind the window comes from.
    GlowShape {
        /// The corner over the sidebar, and thinner along the top.
        Corner "corner" english!("From the sidebar"),
        /// The middle of the top edge.
        Lamp "lamp" english!("From above"),
        /// The foot of the window, as a horizon has it.
        Horizon "horizon" english!("From below"),
        /// Two corners that face each other, each with a color of its own.
        Corners "corners" english!("From two corners"),
        /// Everywhere, from one color to the other.
        Whole "whole" english!("All over"),
    } default Corner
}

choice! {
    /// What is drawn on the window, under everything that is on it.
    Pattern {
        /// Nothing.
        None "none" english!("None"),
        /// Rows of dots.
        Dots "dots" english!("Dots"),
        /// Squared paper.
        Grid "grid" english!("Grid"),
        /// Fine lines across, as an old screen has them.
        Lines "lines" english!("Scan lines"),
        /// Fine lines on the slant.
        Hatch "hatch" english!("Hatching"),
        /// Small crosses, far apart.
        Crosses "crosses" english!("Crosses"),
        /// A chessboard.
        Checks "checks" english!("Checks"),
        /// Waves, as they are drawn in Japan.
        Waves "waves" english!("Waves"),
        /// Cells of six sides.
        Honeycomb "honeycomb" english!("Honeycomb"),
        /// The lines of a map of hills.
        Hills "hills" english!("Map of hills"),
        /// The night sky.
        Stars "stars" english!("Stars"),
        /// Leaves.
        Leaves "leaves" english!("Leaves"),
        /// Bits of paper in the window's colors.
        Confetti "confetti" english!("Confetti"),
        /// The tile that comes with the theme ([`Drawings::PATTERN`]).
        Own "own" english!("Your own"),
    } default None
}

choice! {
    /// A scene drawn behind everything, in the window's own colors: a wallpaper that needs no picture.
    Scene {
        /// None.
        None "none" english!("None"),
        /// Ranges of mountains, one behind the other.
        Peaks "peaks" english!("Mountains"),
        /// A desert under a low sun.
        Dunes "dunes" english!("Dunes"),
        /// Pines in the fog.
        Forest "forest" english!("Forest"),
        /// Grass, flowers and fireflies.
        Meadow "meadow" english!("Meadow"),
        /// Waves and a lighthouse.
        Sea "sea" english!("Sea"),
        /// Fish and corals.
        Reef "reef" english!("Reef"),
        /// Round clouds.
        Clouds "clouds" english!("Clouds"),
        /// A branch in flower.
        Blossom "blossom" english!("Blossom"),
        /// A town by night.
        City "city" english!("City"),
        /// A cat on the roofs.
        Rooftops "rooftops" english!("Rooftops"),
        /// Planets and their paths.
        Planets "planets" english!("Planets"),
        /// A sun going down over a grid.
        Sunset "sunset" english!("Retro sunset"),
        /// Rays from a corner.
        Rays "rays" english!("Rays"),
        /// Circles, arcs and zigzags.
        Shapes "shapes" english!("Shapes"),
        /// Bands that flow.
        Ribbons "ribbons" english!("Ribbons"),
        /// The paths of a circuit board.
        Circuit "circuit" english!("Circuit board"),
        /// The scene that comes with the theme ([`Drawings::SCENE`]).
        Own "own" english!("Your own"),
    } default None
}

choice! {
    /// What moves behind the window's parts, while the window is in front.
    Weather {
        /// Nothing.
        None "none" english!("None"),
        /// Snow.
        Snow "snow" english!("Snow"),
        /// Rain.
        Rain "rain" english!("Rain"),
        /// Petals in the wind.
        Petals "petals" english!("Petals"),
        /// Leaves in the wind.
        Leaves "leaves" english!("Falling leaves"),
        /// Fireflies.
        Fireflies "fireflies" english!("Fireflies"),
        /// Bubbles that rise.
        Bubbles "bubbles" english!("Bubbles"),
        /// Sparks of a fire.
        Embers "embers" english!("Embers"),
        /// Stars that twinkle.
        Stars "stars" english!("Twinkling stars"),
        /// Letters that fall, as an old terminal dreams.
        Code "code" english!("Falling code"),
    } default None
}

choice! {
    /// What lies over the whole window, as a screen or a film has it.
    Film {
        /// Nothing.
        None "none" english!("None"),
        /// The lines of an old screen.
        Scan "scan" english!("Old screen"),
        /// The grain of paper and film.
        Grain "grain" english!("Grain"),
        /// Darker toward the edges.
        Vignette "vignette" english!("Dark edges"),
    } default None
}

choice! {
    /// How plain the lines are that parts of the window are told apart by.
    Lines {
        /// There are none.
        None "none" english!("None"),
        /// As Glint has them.
        Soft "soft" english!("Soft"),
        /// Plain to see.
        // For translators: how plain the lines between the window's parts are: these are easy to see.
        Clear "clear" english!("Distinct"),
        /// In the color of text.
        // For translators: how plain the lines between the window's parts are: these are as dark as text.
        Bold "bold" english!("Strong"),
    } default Soft
}

choice! {
    /// What the sheet the files are on is, to the window.
    SheetShape {
        /// A part of it, up to its edges.
        Joined "joined" english!("Part of the window"),
        /// A card that lies on it, with the window round it.
        Card "card" english!("Card"),
        /// The files, the sidebar and the preview each on a card of its own.
        Islands "islands" english!("Islands"),
        /// Nothing of its own: the files are on the window.
        Open "open" english!("None"),
    } default Joined
}

choice! {
    /// What of the window is made of glass, which bends and blurs what is behind it.
    GlassOn {
        /// Nothing.
        None "none" english!("None"),
        /// What floats: menus, dialogs, notices and the toolbar.
        Floats "floats" english!("Menus and the toolbar"),
        /// That, the sidebar and the preview where they are cards of their own, and the fields in the title bar.
        Panels "panels" english!("The panels too"),
        /// All of that, and what the files are on.
        All "all" english!("The files' sheet too"),
    } default None
}

choice! {
    /// What kind of glass that is.
    GlassKind {
        /// As clear as water.
        // For translators: a kind of glass.
        Clear "clear" english!("Clear as water"),
        /// Frosted a little, so that all is read on it.
        // For translators: a kind of glass, a little blurred.
        Soft "soft" english!("Frosted"),
        /// Thick, with what is behind it far away.
        // For translators: a kind of glass, very blurred.
        Thick "thick" english!("Milky"),
        /// Flat, and blurred alone, as Windows' own menus are.
        // For translators: what Microsoft calls the blurred material of Windows' menus. Keep it as Windows has it in your language.
        Acrylic "acrylic" english!("Acrylic"),
    } default Soft
}

choice! {
    /// How far what floats stands off the window.
    Depth {
        /// It has no shadow.
        None "none" english!("No shadows"),
        /// As Glint has it.
        Soft "soft" english!("Soft"),
        /// Wide shadows.
        Deep "deep" english!("Deep"),
        /// Shadows with an edge, as a print's that is stuck on.
        Hard "hard" english!("Hard"),
    } default Soft
}

choice! {
    /// What the rows of the files are.
    Rows {
        /// Rows.
        Plain "plain" english!("Plain"),
        /// Rows with a line under each.
        Ruled "ruled" english!("Lines between"),
        /// Each a card of its own.
        Cards "cards" english!("Cards"),
    } default Plain
}

choice! {
    /// What the tiles of the grid are.
    Tiles {
        /// Pictures with their names under them.
        Plain "plain" english!("Plain"),
        /// Each on a card.
        Card "card" english!("Cards"),
        /// Each a print with a white edge.
        Polaroid "polaroid" english!("Prints"),
        /// In rows on shelves.
        Shelf "shelf" english!("Shelves"),
    } default Plain
}

choice! {
    /// What the address field is.
    Address {
        /// A box.
        Box "box" english!("Box"),
        /// A pill.
        Pill "pill" english!("Pill"),
        /// Words over a line.
        Line "line" english!("Line"),
        /// Words on the window.
        Plain "plain" english!("Plain"),
    } default Box
}

choice! {
    /// How things come, go and turn.
    Motion {
        /// In half the time.
        Quick "quick" english!("Quick"),
        /// As Glint has it.
        Usual "usual" english!("Usual"),
        /// With more time.
        Slow "slow" english!("Slow"),
        /// Past where they go and back.
        Springy "springy" english!("Springy"),
    } default Usual
}

choice! {
    /// Whose the accent color is.
    AccentFrom {
        /// The theme's, and what is chosen in Settings where it has none.
        Own "own" english!("The theme"),
        /// The one chosen in Windows. The theme's is there until Glint knows that, and where it can't.
        Windows "windows" english!("Windows"),
    } default Own
}

choice! {
    /// What marks an item that is selected, and the tab and the folder shown.
    Marks {
        /// One even fill.
        Fill "fill" english!("Fill"),
        /// The whole color, with what is written on it in one that reads there.
        Solid "solid" english!("Full color"),
        /// An outline.
        // For translators: how something is drawn: only a line round it, or as pictures of lines.
        Outline "outline" english!("Outlined"),
        /// A line at its edge.
        Line "line" english!("Line at the edge"),
        /// Ticks at its corners, as a camera has them round what it looks at.
        Brackets "brackets" english!("Corner ticks"),
        /// A soft light under it.
        Glow "glow" english!("Glow"),
        /// The frame that comes with the theme for it ([`Drawings::FRAME_SELECTED`]), and an outline where it has none.
        Frame "frame" english!("Your own frame"),
    } default Fill
}

choice! {
    /// How folders, files and places are drawn.
    Icons {
        /// As Glint draws them.
        Glint "glint" english!("Glint"),
        /// Plain shapes.
        Flat "flat" english!("Flat"),
        /// Outlines.
        Line "line" english!("Outlined"),
        /// Bright glass.
        Glass "glass" english!("Glass"),
        /// Thick lines and hard shadows.
        Block "block" english!("Block"),
        /// Large pixels.
        Pixel "pixel" english!("Pixels"),
        /// By hand.
        Sketch "sketch" english!("Sketch"),
        /// Glowing tubes.
        Neon "neon" english!("Neon"),
    } default Glint
}

choice! {
    /// What colors the pictures of files and places have.
    Tones {
        /// Each kind its own.
        Kinds "kinds" english!("Each kind its own"),
        /// Each kind its own, light and soft.
        Pastel "pastel" english!("Pastel"),
        /// Each kind its own, nearly gray.
        Muted "muted" english!("Muted"),
        /// Folders in their color, and all else in the accent.
        Two "two" english!("Two colors"),
        /// All the color of folders.
        One "one" english!("One color"),
        /// All the color of text.
        Ink "ink" english!("The text color"),
    } default Kinds
}

choice! {
    /// What color the names of files are written in.
    Names {
        /// That of text.
        Plain "plain" english!("The text color"),
        /// Folders' in the color of folders.
        Folders "folders" english!("Folders in color"),
        /// Each in the color of its kind.
        Kinds "kinds" english!("All in color"),
    } default Plain
}

choice! {
    /// How the small signs on buttons and in menus are drawn.
    Strokes {
        /// With thin lines.
        Thin "thin" english!("Thin"),
        /// As Glint has them.
        Regular "regular" english!("Regular"),
        /// With thick lines.
        Thick "thick" english!("Thick"),
        /// With corners instead of round ends.
        Sharp "sharp" english!("Sharp"),
        /// Those that Windows has in a font of its own, and Glint's with thin lines where it has none.
        Windows "windows" english!("Like Windows"),
    } default Regular
}

choice! {
    /// What the window's own buttons are, which put it away, make it large and close it.
    Buttons {
        /// Those of Windows.
        Windows "windows" english!("Like Windows"),
        /// Three dots, each with its sign under the pointer.
        Dots "dots" english!("Dots"),
        /// A line, a square and a diamond.
        Geometric "geometric" english!("Shapes"),
        /// The three that come with the theme ([`Drawings::buttons`]), and Windows' own for one that it has not.
        Own "own" english!("Your own"),
    } default Windows
}

choice! {
    /// Where the folder's name is in the head.
    HeadAlign {
        /// Where the rows under it begin.
        Start "start" english!("In line with the files"),
        /// In the middle, as a title page has it.
        Center "center" english!("In the middle"),
    } default Start
}

choice! {
    /// What is behind the head.
    HeadCover {
        /// Nothing.
        None "none" english!("None"),
        /// The color of the place, gone before the files begin.
        Wash "wash" english!("A wash of color"),
        /// A block of the accent, from one side of the sheet to the other.
        Block "block" english!("A block of color"),
        /// A card of the accent that lies on the sheet.
        Card "card" english!("A card of color"),
        /// The drawing that comes with the theme for it ([`Drawings::HEAD`]), or else the scene, here and not behind the
        /// window.
        Scene "scene" english!("The scene"),
    } default None
}

choice! {
    /// How the folder's name is written in the head.
    HeadCase {
        /// As it is.
        Plain "plain" english!("As it is"),
        /// In capitals.
        Upper "upper" english!("Capitals"),
        /// In small letters.
        Lower "lower" english!("Small letters"),
    } default Plain
}

choice! {
    /// What looks the other way where the window itself is mirrored, in a language that is read from the right. Everything
    /// that has a place is on the other side there in any case.
    Mirrors {
        /// The scene, and what is behind the head.
        Scenes "scenes" english!("Scenes"),
        /// Those, and what is stuck on the window.
        All "all" english!("Scenes and stickers"),
        /// Nothing: words in a drawing can be read only as they were drawn.
        Nothing "none" english!("Nothing"),
    } default Scenes
}

choice! {
    /// How heavy the folder's name is in the head.
    HeadWeight {
        /// Thin, in a font that has it.
        Thin "thin" english!("Thin"),
        /// As text is.
        Regular "regular" english!("Regular"),
        /// As titles are.
        Semibold "semibold" english!("Semibold"),
        /// As heavy as the font gets.
        Heavy "heavy" english!("Heavy"),
    } default Semibold
}

/// The head over the files.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Head {
    /// How large it is.
    pub size: HeadSize,
    /// Where the folder's name is.
    pub align: HeadAlign,
    /// How it is written.
    pub case: HeadCase,
    /// How heavy it is.
    pub weight: HeadWeight,
    /// What is behind it.
    pub cover: HeadCover,
    /// Whether the folder's picture is beside its name, on by default.
    pub picture: bool,
    /// Whether each kind of file has a chip, on by default.
    pub chips: bool,
    /// Whether the band with the folder's make-up is under it, on by default.
    pub band: bool,
    /// How far the letters of the folder's name are apart.
    pub tracking: HeadTracking,
    /// What is done to that name.
    pub effect: HeadEffect,
}

impl Default for Head {
    fn default() -> Self {
        Self {
            size: HeadSize::default(),
            align: HeadAlign::default(),
            case: HeadCase::default(),
            weight: HeadWeight::default(),
            cover: HeadCover::default(),
            picture: true,
            chips: true,
            band: true,
            tracking: HeadTracking::default(),
            effect: HeadEffect::default(),
        }
    }
}

choice! {
    /// A part of the toolbar that can be left out. What is left out is in the toolbar's menus, or has its key.
    BarPart {
        /// New folder and the New menu.
        New "new" english!("New folder"),
        /// Paste.
        Paste "paste" english!("Paste"),
        /// The Tools menu.
        Tools "tools" english!("Tools"),
        /// List, grid and columns.
        Views "views" english!("List and grid"),
        /// Disk usage and Folder sizes.
        Disk "disk" english!("Disk usage"),
        /// The command palette.
        Palette "palette" english!("Command palette"),
        /// Hidden items, the preview pane, two panes and the others.
        Switches "switches" english!("Switches"),
    } default New
}

/// The parts the toolbar is without: none, to begin with.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct BarParts(u8);

impl BarParts {
    /// Whether `part` is among them.
    #[must_use]
    pub const fn has(self, part: BarPart) -> bool {
        self.0 & (1 << part as u8) != 0
    }

    /// These with `part` among them, or without it.
    #[must_use]
    pub const fn with(self, part: BarPart, there: bool) -> Self {
        let bit = 1 << part as u8;
        Self(if there { self.0 | bit } else { self.0 & !bit })
    }
}

impl Serialize for BarParts {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(BarPart::ALL.iter().filter(|part| self.has(**part)))
    }
}

impl<'de> Deserialize<'de> for BarParts {
    /// The names that are a part's. One that a newer Glint has is passed over.
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let names = Vec::<serde_json::Value>::deserialize(deserializer)?;
        let parts = names.into_iter().filter_map(|name| serde_json::from_value(name).ok());
        Ok(parts.fold(Self::default(), |parts, part| parts.with(part, true)))
    }
}

/// Where the toolbar is in the window, as its edge, its shape and the place of the tabs have it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BarAt {
    /// In the rows over all of the window, under the address.
    Rows,
    /// Over the files.
    OverFiles,
    /// Under them, at the window's foot.
    UnderFiles,
    /// In one row with the address. No style puts it there: whoever wants a low row does, in a window that is wide enough
    /// ([`crate::store::TitleBarSettings::one_row`]).
    BesideAddress,
}

/// The toolbar.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Bar {
    /// The edge of the files it is at.
    pub edge: BarEdge,
    /// Where along that edge.
    pub align: BarAlign,
    /// What its buttons say.
    pub words: BarWords,
    /// What it is drawn as.
    pub shape: BarShape,
    /// What it is filled with.
    pub fill: BarFill,
    /// The parts it is without.
    pub hides: BarParts,
}

/// The light behind the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Glow {
    /// What it takes its color from.
    pub from: GlowFrom,
    /// How strong it is. [`Glow::USUAL`] is Glint's own, and 0 is none.
    pub strength: Percent,
    /// Where it comes from.
    pub shape: GlowShape,
    /// How much of the window, with its light and its pattern, is seen through the sheet the files are on.
    /// [`Glow::USUAL`] is what Glint lets through, and 0 is nothing.
    pub through: Percent,
    /// How much of the desktop is seen through the window's own color, where Windows draws its material behind the window.
    pub desktop: Percent,
}

impl Glow {
    /// How strong Glint's own light is.
    pub const USUAL: Percent = Percent::new(50);
    /// How much of the desktop is seen until something else is chosen: a breath of its color.
    pub const DESKTOP: Percent = Percent::new(18);
    /// The least the sheet covers of what is under it, where as much is let through as can be.
    const LEAST_COVER: f32 = 0.35;

    /// How much of what is under it a sheet covers that covers `usual` of it where the choice is Glint's own.
    #[must_use]
    pub fn cover(self, usual: f32) -> f32 {
        let more = self.through.share() / Self::USUAL.share();
        if more <= 1. {
            1. - (1. - usual) * more
        } else {
            usual + (Self::LEAST_COVER.min(usual) - usual) * (more - 1.)
        }
    }

    /// How many times as strong as Glint's own it is: 2 at the most.
    #[must_use]
    pub fn times(self) -> f32 {
        self.strength.share() / Self::USUAL.share()
    }
}

impl Default for Glow {
    fn default() -> Self {
        Self {
            from: GlowFrom::default(),
            strength: Self::USUAL,
            shape: GlowShape::default(),
            through: Self::USUAL,
            desktop: Self::DESKTOP,
        }
    }
}

/// What is drawn on the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Texture {
    /// What it is.
    pub pattern: Pattern,
    /// How plain it is, [`Texture::USUAL`] to begin with.
    pub strength: Percent,
}

impl Texture {
    /// How plain a pattern is until something else is chosen.
    pub const USUAL: Percent = Percent::new(50);

    /// Whether there is anything to see of it.
    #[must_use]
    pub fn is_none(self) -> bool {
        self.pattern == Pattern::None || self.strength.is_none()
    }
}

impl Default for Texture {
    fn default() -> Self {
        Self {
            pattern: Pattern::default(),
            strength: Self::USUAL,
        }
    }
}

/// The scene behind the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Backcloth {
    /// What it shows.
    pub scene: Scene,
    /// How plain it is, [`Backcloth::USUAL`] to begin with.
    pub strength: Percent,
}

impl Backcloth {
    /// How plain a scene is until something else is chosen.
    pub const USUAL: Percent = Percent::new(70);

    /// Whether there is anything to see of it.
    #[must_use]
    pub fn is_none(self) -> bool {
        self.scene == Scene::None || self.strength.is_none()
    }
}

impl Default for Backcloth {
    fn default() -> Self {
        Self {
            scene: Scene::default(),
            strength: Self::USUAL,
        }
    }
}

/// What moves behind the window's parts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sky {
    /// What it is.
    pub weather: Weather,
    /// How much of it there is, [`Sky::USUAL`] to begin with.
    pub strength: Percent,
}

impl Sky {
    /// How much of a weather there is until something else is chosen.
    pub const USUAL: Percent = Percent::new(50);

    /// Whether there is anything to see of it.
    #[must_use]
    pub fn is_none(self) -> bool {
        self.weather == Weather::None || self.strength.is_none()
    }
}

impl Default for Sky {
    fn default() -> Self {
        Self {
            weather: Weather::default(),
            strength: Self::USUAL,
        }
    }
}

/// The glass that parts of the window are made of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Glass {
    /// Which parts are.
    pub on: GlassOn,
    /// What kind it is.
    pub kind: GlassKind,
    /// How much of the part's own color it has, [`Glass::USUAL`] to begin with.
    pub tint: Percent,
}

impl Glass {
    /// How much color glass has until something else is chosen.
    pub const USUAL: Percent = Percent::new(30);
}

impl Default for Glass {
    fn default() -> Self {
        Self {
            on: GlassOn::default(),
            kind: GlassKind::default(),
            tint: Self::USUAL,
        }
    }
}

/// How the pictures of files, folders and places are drawn, and the signs on buttons.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Drawn {
    /// What the pictures look like.
    pub icons: Icons,
    /// What colors they have.
    pub tones: Tones,
    /// What color the names beside them have.
    pub names: Names,
    /// How the signs on buttons are drawn.
    pub strokes: Strokes,
}

/// How Glint is dressed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Style {
    /// The colors in the light.
    pub light: Palette,
    /// The colors in the dark.
    pub dark: Palette,
    /// Whose their accent is.
    pub accent: AccentFrom,
    /// How round corners are.
    pub corners: Corners,
    /// How round some of them are instead.
    pub round: Rounds,
    /// How much air rows have.
    pub density: Density,
    /// The light behind the window.
    pub glow: Glow,
    /// What is drawn on the window.
    pub texture: Texture,
    /// The scene behind it.
    pub scene: Backcloth,
    /// What moves there.
    pub sky: Sky,
    /// What lies over it.
    pub film: Film,
    /// How plain its lines are.
    pub lines: Lines,
    /// How far what floats stands off it.
    pub depth: Depth,
    /// What of it is made of glass.
    pub glass: Glass,
    /// What marks what is selected.
    pub marks: Marks,
    /// What rows are.
    pub rows: Rows,
    /// What the tiles of the grid are.
    pub tiles: Tiles,
    /// How things move.
    pub motion: Motion,
    /// How pictures and signs are drawn.
    pub drawn: Drawn,
    /// What the files are on.
    pub sheet: SheetShape,
    /// The window's own buttons.
    pub buttons: Buttons,
    /// The head over the files.
    pub head: Head,
    /// Where the open tabs are.
    pub tabs: TabsAt,
    /// What marks the one that is shown, where that is something else than on the rest.
    pub tab_marks: Option<Marks>,
    /// The side the sidebar is at.
    pub sidebar: SidebarAt,
    /// The toolbar.
    pub bar: Bar,
    /// The address field.
    pub address: Address,
    /// What is in the place of Glint's own mark in the title bar.
    pub emblem: Option<Motif>,
    /// The sign on every folder that has none of its own.
    pub folder_sign: Option<Motif>,
    /// What looks the other way where the window itself is mirrored.
    pub mirrors: Mirrors,
    /// What is stuck on the window.
    pub stickers: Stickers,
    /// The drawings of the person's own.
    pub drawings: Drawings,
    /// What corners are cut as.
    pub shape: CornerShape,
    /// What some of them are cut as instead.
    pub shapes: CornerShapes,
    /// What lines are drawn as.
    pub line_style: LineStyle,
    /// How wide they are.
    pub line_width: LineWidth,
    /// How far the cards of the window are apart.
    pub card_gap: CardGap,
    /// What the sidebar is, to the window.
    pub rail: RailStyle,
    /// The lines that show how deep a folder is in the sidebar's tree.
    pub guides: TreeGuides,
    /// What tabs are cut as.
    pub tab_shape: TabShape,
    /// What the bars are that fill up.
    pub meter: MeterStyle,
    /// What is between the parts of the address.
    pub crumbs: CrumbStyle,
    /// What glass is like, where that is something else than its kind says.
    pub material: MaterialSpec,
    /// What it is like on some parts of the window instead.
    pub materials: Materials,
    /// The picture behind the window that is worked out.
    pub backdrop: Option<BackdropFx>,
    /// What is done to the picture of the whole window.
    pub post: PostFx,
    /// What falls, rises or drifts over the window.
    pub emitters: Emitters,
    /// The times of day it is another at.
    pub cycle: Option<Box<DayCycle>>,
    /// What it says for kinds of places.
    pub moods: Moods,
    /// What it says for one mode alone ([`Self::resolved_for`]).
    pub apart: Aparts,
}

impl Style {
    /// Where the open tabs are in the window. A piece of glass has an edge all round it, so on a sheet that is one no tab
    /// goes on into it: a folder tab is over the files there, as the others are.
    #[must_use]
    pub const fn tabs_at(&self) -> TabsAt {
        match self.tabs {
            TabsAt::Folder if self.sheet_is_glass() => TabsAt::Top,
            tabs => tabs,
        }
    }

    /// Whether there is a sheet and it is a piece of glass.
    const fn sheet_is_glass(&self) -> bool {
        matches!(self.glass.on, GlassOn::All) && !matches!(self.sheet, SheetShape::Open)
    }

    /// Whether the tab that is shown is a part of what is under it: of the files' sheet, or of the row with the address.
    /// Tabs of a shape of their own stand by themselves.
    #[must_use]
    pub const fn tabs_are_joined(&self) -> bool {
        matches!(self.tabs, TabsAt::Folder | TabsAt::Title)
            && !self.sheet_is_glass()
            && matches!(self.tab_shape, TabShape::Plain)
    }

    /// Whether the toolbar is in the rows over all of the window, under the address: it is where the tabs are in the title bar,
    /// unless it floats. Where these rows are no part of anything, as in a window of glass, it stays with the files.
    #[must_use]
    pub const fn bar_is_under_address(&self) -> bool {
        matches!(self.tabs, TabsAt::Title)
            && matches!(self.bar.edge, BarEdge::Top)
            && !matches!(self.bar.shape, BarShape::Floating)
            && !self.sheet_is_glass()
    }

    /// Where the toolbar is in the window.
    #[must_use]
    pub const fn bar_at(&self) -> BarAt {
        match self.bar.edge {
            BarEdge::Top if self.bar_is_under_address() => BarAt::Rows,
            BarEdge::Top => BarAt::OverFiles,
            BarEdge::Bottom => BarAt::UnderFiles,
        }
    }

    /// The colors in the `dark` or in the light beside Windows' accent, once that is known: without one of their own where it
    /// is to be that.
    #[must_use]
    pub fn palette_in_windows(&self, dark: bool) -> Palette {
        let palette = *self.palette(dark);
        Palette {
            accent: palette.accent.filter(|_| self.accent == AccentFrom::Own),
            ..palette
        }
    }

    /// This beside Windows' accent ([`Self::palette_in_windows`]).
    #[must_use]
    pub fn in_windows(&self) -> Cow<'_, Self> {
        if self.accent == AccentFrom::Own {
            return Cow::Borrowed(self);
        }
        Cow::Owned(Self {
            light: self.palette_in_windows(false),
            dark: self.palette_in_windows(true),
            ..self.clone()
        })
    }

    /// What marks the tab that is shown.
    #[must_use]
    pub fn mark_of_tabs(&self) -> Marks {
        self.tab_marks.unwrap_or(self.marks)
    }

    /// The colors in the `dark` or in the light.
    #[must_use]
    pub const fn palette(&self, dark: bool) -> &Palette {
        if dark { &self.dark } else { &self.light }
    }

    /// This with its parts where Glint has them: what the theme is made from. Moving a part changes nothing of it.
    #[must_use]
    pub fn dress(&self) -> Self {
        let usual = Self::default();
        Self {
            tabs: usual.tabs,
            sidebar: usual.sidebar,
            bar: Bar {
                fill: self.bar.fill,
                ..usual.bar
            },
            ..self.clone()
        }
    }

    /// The scene in the `dark` or in the light: that mode's own, or the one of both.
    #[must_use]
    pub fn scene_in(&self, dark: bool) -> Backcloth {
        Backcloth {
            scene: self.palette(dark).scene.unwrap_or(self.scene.scene),
            ..self.scene
        }
    }

    /// The pattern in the `dark` or in the light.
    #[must_use]
    pub fn texture_in(&self, dark: bool) -> Texture {
        Texture {
            pattern: self.palette(dark).pattern.unwrap_or(self.texture.pattern),
            ..self.texture
        }
    }

    /// The weather in the `dark` or in the light.
    #[must_use]
    pub fn sky_in(&self, dark: bool) -> Sky {
        Sky {
            weather: self.palette(dark).weather.unwrap_or(self.sky.weather),
            ..self.sky
        }
    }

    /// [`Self::palette`], to change it.
    pub const fn palette_mut(&mut self, dark: bool) -> &mut Palette {
        if dark { &mut self.dark } else { &mut self.light }
    }
}

impl Serialize for Style {
    /// Flat, and only what differs from Glint's own: a theme file then says what it is about and nothing else, and what
    /// it doesn't say follows Glint.
    #[expect(clippy::too_many_lines, reason = "one line for each option")]
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap as _;
        let usual = Self::default();
        let mut out = serializer.serialize_map(None)?;
        macro_rules! chosen {
            ($($json:literal => $($field:ident).+),+ $(,)?) => {
                $(if self.$($field).+ != usual.$($field).+ {
                    out.serialize_entry($json, &self.$($field).+)?;
                })+
            };
        }
        // What a mode says for itself alone is written among its colors.
        for (key, dark) in [("light", false), ("dark", true)] {
            let (colors, own) = (self.palette(dark), self.apart.of(dark));
            if *colors != Palette::default() || own.is_some() {
                out.serialize_entry(key, &apart::Mode(colors, own))?;
            }
        }
        chosen! {
            "accentFrom" => accent,
            "corners" => corners,
            "cornerRows" => round.rows,
            "cornerTabs" => round.tabs,
            "cornerControls" => round.controls,
            "cornerPanels" => round.panels,
            "cornerSheet" => round.sheet,
            "cornerBar" => round.bar,
            "density" => density,
            "glowFrom" => glow.from,
            "glowShape" => glow.shape,
            "glowStrength" => glow.strength,
            "seeThrough" => glow.through,
            "desktop" => glow.desktop,
            "pattern" => texture.pattern,
            "patternStrength" => texture.strength,
            "scene" => scene.scene,
            "sceneStrength" => scene.strength,
            "weather" => sky.weather,
            "weatherStrength" => sky.strength,
            "film" => film,
            "lines" => lines,
            "depth" => depth,
            "glass" => glass.on,
            "glassKind" => glass.kind,
            "glassTint" => glass.tint,
            "marks" => marks,
            "rows" => rows,
            "tiles" => tiles,
            "motion" => motion,
            "icons" => drawn.icons,
            "tones" => drawn.tones,
            "names" => drawn.names,
            "strokes" => drawn.strokes,
            "sheet" => sheet,
            "buttons" => buttons,
            "head" => head.size,
            "headAlign" => head.align,
            "headCase" => head.case,
            "headWeight" => head.weight,
            "headCover" => head.cover,
            "headPicture" => head.picture,
            "headChips" => head.chips,
            "headBand" => head.band,
            "tabs" => tabs,
            "tabMarks" => tab_marks,
            "sidebar" => sidebar,
            "bar" => bar.edge,
            "barAlign" => bar.align,
            "barWords" => bar.words,
            "barShape" => bar.shape,
            "barFill" => bar.fill,
            "barHides" => bar.hides,
            "address" => address,
            "emblem" => emblem,
            "folderSign" => folder_sign,
            "mirrors" => mirrors,
            "stickers" => stickers,
            "drawings" => drawings,
            "cornerShape" => shape,
            "cornerShapeRows" => shapes.rows,
            "cornerShapeTabs" => shapes.tabs,
            "cornerShapeControls" => shapes.controls,
            "cornerShapePanels" => shapes.panels,
            "cornerShapeSheet" => shapes.sheet,
            "cornerShapeBar" => shapes.bar,
            "lineStyle" => line_style,
            "lineWidth" => line_width,
            "cardGap" => card_gap,
            "railStyle" => rail,
            "treeGuides" => guides,
            "tabShape" => tab_shape,
            "meterStyle" => meter,
            "crumbStyle" => crumbs,
            "headTracking" => head.tracking,
            "headEffect" => head.effect,
            "material" => material,
            "materials" => materials,
            "backdropFx" => backdrop,
            "postFx" => post,
            "emitters" => emitters,
            "cycle" => cycle,
            "moods" => moods,
        }
        out.end()
    }
}

lenient_deserialize!(Style {
    "light" => light also apart.light by among_colors,
    "dark" => dark also apart.dark by among_colors,
    "accentFrom" => accent,
    "corners" => corners,
    "cornerRows" => round.rows,
    "cornerTabs" => round.tabs,
    "cornerControls" => round.controls,
    "cornerPanels" => round.panels,
    "cornerSheet" => round.sheet,
    "cornerBar" => round.bar,
    "density" => density,
    "glowFrom" => glow.from,
    "glowShape" => glow.shape,
    "glowStrength" => glow.strength,
    "seeThrough" => glow.through,
    "desktop" => glow.desktop,
    "pattern" => texture.pattern,
    "patternStrength" => texture.strength,
    "scene" => scene.scene,
    "sceneStrength" => scene.strength,
    "weather" => sky.weather,
    "weatherStrength" => sky.strength,
    "film" => film,
    "lines" => lines,
    "depth" => depth,
    "glass" => glass.on,
    "glassKind" => glass.kind,
    "glassTint" => glass.tint,
    "marks" => marks,
    "rows" => rows,
    "tiles" => tiles,
    "motion" => motion,
    "icons" => drawn.icons,
    "tones" => drawn.tones,
    "names" => drawn.names,
    "strokes" => drawn.strokes,
    "sheet" => sheet,
    "buttons" => buttons,
    "head" => head.size,
    "headAlign" => head.align,
    "headCase" => head.case,
    "headWeight" => head.weight,
    "headCover" => head.cover,
    "headPicture" => head.picture,
    "headChips" => head.chips,
    "headBand" => head.band,
    "tabs" => tabs,
    "tabMarks" => tab_marks,
    "sidebar" => sidebar,
    "bar" => bar.edge,
    "barAlign" => bar.align,
    "barWords" => bar.words,
    "barShape" => bar.shape,
    "barFill" => bar.fill,
    "barHides" => bar.hides,
    "address" => address,
    "emblem" => emblem,
    "folderSign" => folder_sign,
    "mirrors" => mirrors,
    "stickers" => stickers,
    "drawings" => drawings,
    "cornerShape" => shape,
    "cornerShapeRows" => shapes.rows,
    "cornerShapeTabs" => shapes.tabs,
    "cornerShapeControls" => shapes.controls,
    "cornerShapePanels" => shapes.panels,
    "cornerShapeSheet" => shapes.sheet,
    "cornerShapeBar" => shapes.bar,
    "lineStyle" => line_style,
    "lineWidth" => line_width,
    "cardGap" => card_gap,
    "railStyle" => rail,
    "treeGuides" => guides,
    "tabShape" => tab_shape,
    "meterStyle" => meter,
    "crumbStyle" => crumbs,
    "headTracking" => head.tracking,
    "headEffect" => head.effect,
    "material" => material,
    "materials" => materials,
    "backdropFx" => backdrop,
    "postFx" => post,
    "emitters" => emitters,
    "cycle" => cycle,
    "moods" => moods,
});
