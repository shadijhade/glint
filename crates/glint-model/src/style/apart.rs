//! What a theme says for the dark alone, or for the light alone, of what it otherwise says once for both.
//!
//! It is written among the colors of that mode, under the names the options have for both. Where the window's parts
//! are is not among it: nothing moves under the pointer when the light is switched.

use super::material::MaterialSpec;
use super::postfx::PostFx;
use super::sculpt::{CornerShape, LineStyle, LineWidth};
use super::shader::BackdropFx;
use super::{
    Corners, Depth, Film, GlassKind, GlassOn, GlowFrom, GlowShape, HeadCover, HeadWeight, Icons, Lines, Marks, Motif,
    Names, Part, Parts, Rows, Strokes, Style, Tiles, Tones,
};
use crate::store::lenient_deserialize;
use crate::wallpaper::Percent;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;
use std::borrow::Cow;

/// Declares what can be said for one mode alone: its name in a file, what it is, the option of [`Style`] it is in the
/// place of, and the part of a look it belongs to.
macro_rules! apart {
    ($($(#[$doc:meta])* $json:literal $field:ident: $kind:ty => $($to:ident).+ in $part:ident,)+) => {
        /// What a theme says for one mode alone. What it doesn't say is as the theme says it for both.
        #[derive(Debug, Clone, Default, PartialEq, Eq)]
        pub struct Apart {
            $($(#[$doc])* pub $field: Option<$kind>,)+
        }

        lenient_deserialize!(Apart { $($json => $field,)+ });

        impl Serialize for Apart {
            fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                use serde::ser::SerializeMap as _;
                let mut out = serializer.serialize_map(None)?;
                $(if let Some(said) = &self.$field {
                    out.serialize_entry($json, said)?;
                })+
                out.end()
            }
        }

        impl Apart {
            /// Puts what it says in the place of what `style` says for both modes.
            fn put_on(&self, style: &mut Style) {
                $(if let Some(said) = &self.$field {
                    style.$($to).+ = said.clone().into();
                })+
            }

            /// `parts` of it, and the rest as `base` has it.
            fn over(&self, base: &Self, parts: Parts) -> Self {
                Self {
                    $($field: if parts.has(Part::$part) { self.$field.clone() } else { base.$field.clone() },)+
                }
            }
        }
    };
}

apart! {
    /// How plain the scene is.
    "sceneStrength" scene_strength: Percent => scene.strength in Background,
    /// How plain the pattern is.
    "patternStrength" pattern_strength: Percent => texture.strength in Background,
    /// How much weather there is.
    "weatherStrength" weather_strength: Percent => sky.strength in Background,
    /// What the light behind the window takes its color from.
    "glowFrom" glow_from: GlowFrom => glow.from in Background,
    /// Where that light comes from.
    "glowShape" glow_shape: GlowShape => glow.shape in Background,
    /// How strong it is.
    "glowStrength" glow_strength: Percent => glow.strength in Background,
    /// How much of the window is seen through the files' sheet.
    "seeThrough" see_through: Percent => glow.through in Background,
    /// How much of the desktop is seen through the window.
    "desktop" desktop: Percent => glow.desktop in Background,
    /// What lies over the window.
    "film" film: Film => film in Background,
    /// What is done to the picture of the whole window.
    "postFx" post_fx: PostFx => post in Background,
    /// The picture behind the window that is worked out.
    "backdropFx" backdrop_fx: BackdropFx => backdrop in Background,
    /// What of the window is glass.
    "glass" glass: GlassOn => glass.on in Shapes,
    /// What kind of glass.
    "glassKind" glass_kind: GlassKind => glass.kind in Shapes,
    /// How much color it has.
    "glassTint" glass_tint: Percent => glass.tint in Shapes,
    /// What that glass is like.
    "material" material: MaterialSpec => material in Shapes,
    /// How plain lines are.
    "lines" lines: Lines => lines in Shapes,
    /// What they are drawn as.
    "lineStyle" line_style: LineStyle => line_style in Shapes,
    /// How wide they are.
    "lineWidth" line_width: LineWidth => line_width in Shapes,
    /// How far what floats stands off the window.
    "depth" depth: Depth => depth in Shapes,
    /// How round corners are.
    "corners" corners: Corners => corners in Shapes,
    /// What they are cut as.
    "cornerShape" corner_shape: CornerShape => shape in Shapes,
    /// What marks what is selected.
    "marks" marks: Marks => marks in Files,
    /// What marks the tab that is shown.
    "tabMarks" tab_marks: Marks => tab_marks in Bars,
    /// What rows are.
    "rows" rows: Rows => rows in Files,
    /// What the tiles of the grid are.
    "tiles" tiles: Tiles => tiles in Files,
    /// How pictures are drawn.
    "icons" icons: Icons => drawn.icons in Files,
    /// What colors they have.
    "tones" tones: Tones => drawn.tones in Files,
    /// What color names have.
    "names" names: Names => drawn.names in Files,
    /// How signs are drawn.
    "strokes" strokes: Strokes => drawn.strokes in Files,
    /// What is behind the head.
    "headCover" head_cover: HeadCover => head.cover in Bars,
    /// How heavy the folder's name is there.
    "headWeight" head_weight: HeadWeight => head.weight in Bars,
    /// What is in the place of Glint's own mark.
    "emblem" emblem: Motif => emblem in Bars,
    /// The sign on every folder.
    "folderSign" folder_sign: Motif => folder_sign in Files,
}

impl Apart {
    /// Whether it says nothing.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// What a theme says for each mode alone.
#[derive(Debug, Clone, Default)]
pub struct Aparts {
    /// For the light.
    pub light: Option<Box<Apart>>,
    /// For the dark.
    pub dark: Option<Box<Apart>>,
}

impl PartialEq for Aparts {
    /// Whether they say the same: one that says nothing is as good as none.
    fn eq(&self, other: &Self) -> bool {
        self.of(false) == other.of(false) && self.of(true) == other.of(true)
    }
}

impl Eq for Aparts {}

impl Aparts {
    /// What is said for the `dark` alone, or for the light.
    #[must_use]
    pub fn of(&self, dark: bool) -> Option<&Apart> {
        let own = if dark { &self.dark } else { &self.light };
        own.as_deref().filter(|apart| !apart.is_empty())
    }

    /// [`Self::of`], to change it. What says nothing afterwards is as good as not there ([`Self::of`]).
    pub fn of_mut(&mut self, dark: bool) -> &mut Apart {
        let own = if dark { &mut self.dark } else { &mut self.light };
        own.get_or_insert_default()
    }

    /// Whether nothing is said for either.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.of(false).is_none() && self.of(true).is_none()
    }

    /// These without one that says nothing.
    #[must_use]
    pub fn tidy(&self) -> Self {
        Self {
            light: self.of(false).cloned().map(Box::new),
            dark: self.of(true).cloned().map(Box::new),
        }
    }

    /// `parts` of these, and the rest as `base` has them.
    pub(super) fn over(&self, base: &Self, parts: Parts) -> Self {
        let none = Apart::default();
        let mixed = |dark: bool| {
            let (own, under) = (self.of(dark).unwrap_or(&none), base.of(dark).unwrap_or(&none));
            Some(Box::new(own.over(under, parts))).filter(|apart| !apart.is_empty())
        };
        Self {
            light: mixed(false),
            dark: mixed(true),
        }
    }

    /// These with each sign in them as `change` has it.
    pub(super) fn with_signs(&self, mut change: impl FnMut(&Motif, Part) -> Motif) -> Self {
        let mut all = self.tidy();
        for apart in [&mut all.light, &mut all.dark].into_iter().flatten() {
            apart.emblem = apart.emblem.as_ref().map(|sign| change(sign, Part::Bars));
            apart.folder_sign = apart.folder_sign.as_ref().map(|sign| change(sign, Part::Files));
        }
        all
    }
}

/// What the colors of a mode say for that mode alone, among them. `None` where they say nothing of it.
///
/// # Errors
/// Never: what doesn't read of it is left out.
pub(super) fn among_colors(raw: &Value) -> Result<Option<Box<Apart>>, serde_json::Error> {
    let apart = Apart::deserialize(raw)?;
    Ok(Some(Box::new(apart)).filter(|apart| !apart.is_empty()))
}

/// The colors of a mode with what is said for it alone, as one object.
pub(super) struct Mode<'a>(pub(super) &'a super::Palette, pub(super) Option<&'a Apart>);

impl Serialize for Mode<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let Some(apart) = self.1 else {
            return self.0.serialize(serializer);
        };
        let fields = |value: Result<Value, serde_json::Error>| match value {
            Ok(Value::Object(fields)) => fields,
            _ => serde_json::Map::new(),
        };
        let mut all = fields(serde_json::to_value(self.0));
        all.extend(fields(serde_json::to_value(apart)));
        all.serialize(serializer)
    }
}

impl Style {
    /// This as it is in the `dark` or in the light: with what it says for that mode alone in the place of what it says
    /// for both. Everything that draws the window asks for this once, and then for nothing of the mode again.
    #[must_use]
    pub fn resolved_for(&self, dark: bool) -> Cow<'_, Self> {
        let Some(apart) = self.apart.of(dark) else {
            return Cow::Borrowed(self);
        };
        let mut style = self.clone();
        apart.put_on(&mut style);
        style.apart = Aparts::default();
        Cow::Owned(style)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::style::{Backcloth, Glow, Palette};
    use serde_json::json;

    fn style(said: Value) -> Style {
        serde_json::from_value(said).unwrap()
    }

    #[test]
    fn a_mode_says_what_is_its_own_among_its_colors() {
        let said = json!({
            "glass": "floats",
            "glowStrength": 20,
            "light": {"window": "#f4f1ea"},
            "dark": {
                "window": "#101418", "glass": "all", "glowStrength": 90, "sceneStrength": 35, "film": "grain",
                "cornerShape": "chamfer", "marks": "outline", "icons": "neon", "headCover": "block",
                "emblem": "cat", "backdropFx": "nebula", "postFx": {"bloom": {}}, "tabs": "top", "density": "roomy"
            }
        });
        let theme = style(said.clone());
        assert_eq!(theme.apart.of(false), None);
        let night = theme.apart.of(true).unwrap();
        assert_eq!(night.glass, Some(GlassOn::All));
        assert_eq!(night.emblem, Motif::parse("cat"));
        // In the light it is as it says for both, and that is the theme itself.
        assert!(matches!(theme.resolved_for(false), Cow::Borrowed(_)));
        let dark = theme.resolved_for(true);
        assert_eq!(
            (dark.glass.on, dark.glow.strength.get(), dark.film),
            (GlassOn::All, 90, Film::Grain)
        );
        assert_eq!(dark.scene.strength.get(), 35);
        assert_eq!(
            (dark.shape, dark.marks, dark.drawn.icons),
            (CornerShape::Chamfer, Marks::Outline, Icons::Neon)
        );
        assert_eq!(dark.head.cover, HeadCover::Block);
        assert!(dark.backdrop.is_some() && dark.post.bloom.is_some() && dark.emblem.is_some());
        assert!(dark.apart.is_empty(), "it is said once");
        assert_eq!(*dark.resolved_for(true), *dark);
        // Where the window's parts are is said for both, or not at all.
        assert_eq!(
            (dark.tabs, dark.density),
            (Style::default().tabs, Style::default().density)
        );
        // What was read is written as it was, without what says nothing.
        let written = serde_json::to_value(&theme).unwrap();
        assert_eq!(written["dark"]["glass"], "all");
        assert_eq!(written["dark"]["window"], "#101418");
        assert_eq!(written["dark"].get("tabs"), None);
        assert_eq!(written["light"], json!({"window": "#f4f1ea"}));
        assert_eq!(style(written), theme);
    }

    #[test]
    fn a_mode_can_say_something_without_a_color() {
        let theme = style(json!({"light": {"glowStrength": 10, "rows": "cards", "icons": "from-mars"}}));
        assert_eq!(theme.light, Palette::default());
        assert_eq!(theme.resolved_for(false).glow.strength.get(), 10);
        assert_eq!(theme.resolved_for(false).rows, Rows::Cards);
        assert_eq!(
            theme.apart.of(false).unwrap().icons,
            None,
            "what does not read is not said"
        );
        assert_eq!(theme.resolved_for(true).glow, Glow::default());
        let written = serde_json::to_value(&theme).unwrap();
        assert_eq!(written, json!({"light": {"glowStrength": 10, "rows": "cards"}}));
        // One that says nothing is not there.
        let none = style(json!({"dark": {"marks": 7}}));
        assert_eq!(none, Style::default());
        assert_eq!(serde_json::to_string(&none).unwrap(), "{}");
    }

    #[test]
    fn a_part_of_a_theme_takes_what_its_mode_says_of_that_part_along() {
        let one = style(json!({"dark": {"glass": "all", "sceneStrength": 35, "marks": "line", "emblem": "cat"}}));
        let other = style(json!({"dark": {"glass": "floats", "tiles": "card"}, "light": {"depth": "hard"}}));
        let mixed = one.apart.over(&other.apart, Parts::only(Part::Shapes));
        let night = mixed.of(true).unwrap();
        assert_eq!((night.glass, night.tiles), (Some(GlassOn::All), Some(Tiles::Card)));
        assert_eq!(
            (night.scene_strength, night.marks, night.emblem.clone()),
            (None, None, None)
        );
        assert_eq!(mixed.of(false), None, "the shapes of the one say nothing for the light");
        let all = one.apart.over(&other.apart, Parts::ALL);
        assert_eq!(all, one.apart.tidy());
        assert_eq!(Backcloth::default().strength.get(), 70);
    }
}
