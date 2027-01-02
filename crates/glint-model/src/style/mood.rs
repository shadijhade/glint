//! A theme that is another in some places: warmer among the music, with another head over the pictures.
//!
//! A [`PlaceKind`] is what a place is for, and never where it is: a theme says nothing of anybody's folders, and is the
//! same on every computer.

use super::emitter::Emitters;
use super::shader::BackdropFx;
use super::sticker::{Motif, is_name};
use super::{Drawing, Drawings, Fill, GlowFrom, HeadCover, Scene, Style, Weather, choice};
use crate::english;
use crate::store::lenient_deserialize;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;
use std::borrow::Cow;
use std::sync::Arc;

choice! {
    /// What a place is for.
    PlaceKind {
        /// Home.
        Home "home" english!("Home"),
        /// The desktop.
        Desktop "desktop" english!("Desktop"),
        /// Documents.
        Documents "documents" english!("Documents"),
        /// Downloads.
        Downloads "downloads" english!("Downloads"),
        /// Pictures.
        Pictures "pictures" english!("Pictures"),
        /// Music.
        Music "music" english!("Music"),
        /// Videos.
        Videos "videos" english!("Videos"),
        /// The gallery.
        Gallery "gallery" english!("Gallery"),
        /// What was open of late.
        Recent "recent" english!("Recent"),
        /// A folder that somebody writes programs in: it has what such a folder has.
        Code "code" english!("Code projects"),
        /// The inside of an archive.
        Archive "archive" english!("Archives"),
        /// What was thrown away.
        Recycle "recycle" english!("Recycle Bin"),
        /// What a search has found.
        Search "search" english!("Search results"),
    } default Home
}

/// What a theme says for one kind of place. What it doesn't say is as it is everywhere.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MoodOverride {
    /// The accent there.
    pub accent: Option<Fill>,
    /// The light behind the window.
    pub glow: Option<Fill>,
    /// The color of the head over the files.
    pub head: Option<Fill>,
    /// The drawing behind that head: one of the theme's, by its name there.
    pub head_drawing: Option<Arc<str>>,
    /// The scene behind the window.
    pub scene: Option<Scene>,
    /// The weather.
    pub weather: Option<Weather>,
    /// What falls, rises or drifts there, in the place of what does everywhere.
    pub emitters: Option<Emitters>,
    /// The picture behind the window that is worked out.
    pub backdrop_fx: Option<BackdropFx>,
}

/// The name of a drawing that a file says: `own:head-music`, as a sticker says it, or the name alone.
///
/// # Errors
/// Where it says no text, or one that no drawing is called.
fn drawing_named(raw: Value) -> Result<Option<Arc<str>>, ()> {
    let Value::String(text) = raw else {
        return Err(());
    };
    let text = text.trim();
    let name = text.strip_prefix("own:").unwrap_or(text);
    is_name(name).then(|| Some(name.into())).ok_or(())
}

lenient_deserialize!(MoodOverride {
    "accent" => accent,
    "glow" => glow,
    "head" => head,
    "headDrawing" => head_drawing with drawing_named,
    "scene" => scene,
    "weather" => weather,
    "emitters" => emitters,
    "backdropFx" => backdrop_fx,
});

impl Serialize for MoodOverride {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap as _;
        let mut out = serializer.serialize_map(None)?;
        macro_rules! said {
            ($($json:literal => $field:ident),+ $(,)?) => {
                $(if let Some(said) = &self.$field {
                    out.serialize_entry($json, said)?;
                })+
            };
        }
        said!("accent" => accent, "glow" => glow, "head" => head);
        if let Some(name) = &self.head_drawing {
            out.serialize_entry("headDrawing", &format!("own:{name}"))?;
        }
        said!("scene" => scene, "weather" => weather, "emitters" => emitters, "backdropFx" => backdrop_fx);
        out.end()
    }
}

impl MoodOverride {
    /// Whether it says nothing.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// What a theme says for kinds of places, each kind once.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Moods(Vec<(PlaceKind, MoodOverride)>);

impl Moods {
    /// What is said for places of `kind`.
    #[must_use]
    pub fn of(&self, kind: PlaceKind) -> Option<&MoodOverride> {
        self.0.iter().find(|(of, _)| *of == kind).map(|(_, mood)| mood)
    }

    /// Whether nothing is said for any.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Each kind something is said for, with what that is, in the order of [`PlaceKind::ALL`].
    pub fn iter(&self) -> impl Iterator<Item = (PlaceKind, &MoodOverride)> {
        self.0.iter().map(|(kind, mood)| (*kind, mood))
    }

    /// These with `mood` for places of `kind`, or with nothing for them.
    #[must_use]
    pub fn with(&self, kind: PlaceKind, mood: Option<MoodOverride>) -> Self {
        let mood = mood.filter(|mood| !mood.is_empty());
        let others = self.0.iter().filter(|(of, _)| *of != kind).cloned();
        others.chain(mood.map(|mood| (kind, mood))).collect()
    }

    /// These with each sign in them, and each drawing behind a head, as `change` has it.
    pub(super) fn with_signs(&self, mut change: impl FnMut(&Motif) -> Motif) -> Self {
        let changed = self.0.iter().map(|(kind, mood)| {
            let head_drawing = mood.head_drawing.clone();
            let head_drawing = head_drawing.map(|name| match change(&Motif::Own(name.clone())) {
                Motif::Own(name) => name,
                _ => name,
            });
            let emitters = mood.emitters.as_ref();
            let mood = MoodOverride {
                head_drawing,
                emitters: emitters.map(|emitters| emitters.with_signs(&mut change)),
                ..mood.clone()
            };
            (*kind, mood)
        });
        changed.collect()
    }
}

impl FromIterator<(PlaceKind, MoodOverride)> for Moods {
    /// One for each kind, the last that is said for it, in the order of [`PlaceKind::ALL`].
    fn from_iter<I: IntoIterator<Item = (PlaceKind, MoodOverride)>>(all: I) -> Self {
        let all: Vec<(PlaceKind, MoodOverride)> = all.into_iter().collect();
        let of = |kind: &PlaceKind| {
            let said = all.iter().rfind(|(of, mood)| of == kind && !mood.is_empty());
            said.cloned()
        };
        Self(PlaceKind::ALL.iter().filter_map(of).collect())
    }
}

impl Serialize for Moods {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_map(self.iter().map(|(kind, mood)| (kind.slot(), mood)))
    }
}

impl<'de> Deserialize<'de> for Moods {
    /// Those for the kinds of places this Glint knows.
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let said = Value::deserialize(deserializer)?;
        let of = |kind: &PlaceKind| {
            let mood = MoodOverride::deserialize(said.get(kind.slot())?).ok()?;
            Some((*kind, mood))
        };
        Ok(PlaceKind::ALL.iter().filter_map(of).collect())
    }
}

impl Style {
    /// This as it is in a place of `kind`, in the `dark` or in the light: with what it says for such places in the place
    /// of what it says for all.
    #[must_use]
    pub fn in_place(&self, kind: PlaceKind, dark: bool) -> Cow<'_, Self> {
        let Some(mood) = self.moods.of(kind) else {
            return Cow::Borrowed(self);
        };
        let mut style = self.clone();
        style.moods = Moods::default();
        for dark in [false, true] {
            let colors = style.palette_mut(dark);
            colors.accent = mood.accent.or(colors.accent);
            colors.glow = mood.glow.or(colors.glow);
            colors.head = mood.head.or(colors.head);
            // What a mode has of its own counts more than what both have, and a place counts more than a mode.
            colors.scene = mood.scene.or(colors.scene);
            colors.weather = mood.weather.or(colors.weather);
        }
        if mood.glow.is_some() {
            style.glow.from = GlowFrom::Own;
        }
        if let Some(emitters) = &mood.emitters {
            style.emitters = emitters.clone();
        }
        if let Some(backdrop) = &mood.backdrop_fx {
            style.backdrop = Some(backdrop.clone());
        }
        // Where there is none for this mode, the head is all that it is everywhere else, its cover too.
        let drawing = mood.head_drawing.as_ref();
        if let Some(drawing) = drawing.and_then(|name| style.drawings.in_mode(name, dark)) {
            style.drawings = style.drawings.with_head(drawing.clone());
            style.head.cover = HeadCover::Scene;
        }
        Cow::Owned(style)
    }
}

impl Drawings {
    /// These with `drawing` behind the head in both modes, whatever is there in one of them.
    #[must_use]
    fn with_head(&self, drawing: Drawing) -> Self {
        let without = |all: Self, dark| all.with(Self::of_mode(Self::HEAD, dark), None);
        let others = [true, false].into_iter().fold(self.clone(), without);
        others.with(Self::HEAD, Some(drawing))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn style(said: Value) -> Style {
        serde_json::from_value(said).unwrap()
    }

    /// A square of this `color`.
    fn drawing(color: &str) -> Drawing {
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 8 8"><rect width="8" height="8" fill="{color}"/></svg>"#
        );
        Drawing::read(&svg).unwrap()
    }

    #[test]
    fn a_kind_of_place_says_what_is_other_there() {
        let said = json!({
            "accent": "#4cc2a0",
            "moods": {
                "music": {
                    "accent": "#ff4d8d", "glow": "#ff4d8d to #7c5cff", "scene": "city", "weather": "stars",
                    "backdropFx": "aurora", "emitters": [{"draw": "spark"}], "headDrawing": "own:head-music"
                },
                "pictures": {"head": "#203040", "headDrawing": "Not A Name"},
                "attic": {"accent": "#000000"},
                "code": {},
                "search": "everything"
            }
        });
        let theme = style(said);
        let kinds: Vec<PlaceKind> = theme.moods.iter().map(|(kind, _)| kind).collect();
        assert_eq!(kinds, [PlaceKind::Pictures, PlaceKind::Music]);
        let music = theme.moods.of(PlaceKind::Music).unwrap();
        assert_eq!(music.head_drawing.as_deref(), Some("head-music"));
        assert_eq!(theme.moods.of(PlaceKind::Pictures).unwrap().head_drawing, None);
        let written = serde_json::to_value(&theme).unwrap();
        assert_eq!(written["moods"]["music"]["headDrawing"], "own:head-music");
        assert_eq!(written["moods"]["pictures"], json!({"head": "#203040"}));
        assert_eq!(style(written), theme);
        assert_eq!(serde_json::to_string(&Style::default()).unwrap(), "{}");
    }

    #[test]
    fn a_theme_is_another_in_such_a_place_and_itself_everywhere_else() {
        let mut theme = style(json!({
            "scene": "peaks",
            "dark": {"accent": "#4cc2a0", "scene": "forest"},
            "moods": {"music": {
                "accent": "#ff4d8d", "glow": "#ff4d8d", "scene": "city", "emitters": [{"draw": "spark"}],
                "backdropFx": "nebula", "headDrawing": "head-music"
            }}
        }));
        theme.drawings = theme.drawings.with("head", Some(drawing("#111111")));
        theme.drawings = theme.drawings.with("head-music", Some(drawing("#222222")));
        theme.drawings = theme.drawings.with("head-music-dark", Some(drawing("#333333")));
        assert!(matches!(theme.in_place(PlaceKind::Documents, true), Cow::Borrowed(_)));
        let music = theme.in_place(PlaceKind::Music, false);
        let accent = Fill::parse("#ff4d8d");
        assert_eq!((music.dark.accent, music.light.accent), (accent, accent));
        assert_eq!(music.glow.from, GlowFrom::Own);
        assert_eq!(
            music.scene_in(true).scene,
            Scene::City,
            "a place counts more than a mode"
        );
        assert_eq!((music.emitters.len(), music.backdrop.is_some()), (1, true));
        assert_eq!(music.head.cover, HeadCover::Scene);
        assert_eq!(music.drawings.in_mode("head", false), Some(&drawing("#222222")));
        assert!(music.moods.is_empty(), "it is said once");
        let music = theme.in_place(PlaceKind::Music, true);
        assert_eq!(music.drawings.in_mode("head", true), Some(&drawing("#333333")));
        // A drawing that isn't there leaves the head as it is.
        let other = Moods::default().with(
            PlaceKind::Home,
            Some(MoodOverride {
                head_drawing: Some("nowhere".into()),
                ..MoodOverride::default()
            }),
        );
        theme.moods = other;
        assert_eq!(theme.in_place(PlaceKind::Home, true).drawings, theme.drawings);
        assert!(theme.moods.with(PlaceKind::Home, None).is_empty());
    }

    #[test]
    fn a_drawing_behind_a_head_is_for_both_modes_or_for_each_alone() {
        let (night, day) = ("h-music-dark", "h-music-light");
        let all = [
            ("head", "#111111"),
            ("head-dark", "#222222"),
            ("h-music", "#333333"),
            (night, "#444444"),
            (day, "#555555"),
        ];
        // What is behind the head among the music and how it is covered, in the dark and in the light, where the theme has
        // `own` for it.
        let heads = |own: &[&str]| {
            let kept = all
                .iter()
                .filter(|(name, _)| name.starts_with("head") || own.contains(name));
            let theme = Style {
                drawings: kept.map(|(name, color)| ((*name).into(), drawing(color))).collect(),
                ..style(json!({"headCover": "wash", "moods": {"music": {"headDrawing": "own:h-music"}}}))
            };
            [true, false].map(|dark| {
                let music = theme.in_place(PlaceKind::Music, dark);
                let shown = music.drawings.in_mode("head", dark);
                let of_shown = all.iter().find(|(_, color)| shown == Some(&drawing(color)));
                (of_shown.map(|(name, _)| *name), music.head.cover)
            })
        };
        let other = |name| (Some(name), HeadCover::Scene);
        let usual = |name| (Some(name), HeadCover::Wash);
        assert_eq!(heads(&[night, day]), [other(night), other(day)]);
        // Only one of the modes has another head there: the other keeps the one of everywhere, as that is covered.
        assert_eq!(heads(&[night]), [other(night), usual("head")]);
        assert_eq!(heads(&[day]), [usual("head-dark"), other(day)]);
        // One for both is there in the dark too, where the head has a version of its own everywhere else.
        assert_eq!(heads(&["h-music"]), [other("h-music"), other("h-music")]);
        assert_eq!(heads(&["h-music", day]), [other("h-music"), other(day)]);
        assert_eq!(heads(&[]), [usual("head-dark"), usual("head")]);
    }
}
