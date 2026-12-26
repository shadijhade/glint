//! The drawings that come with a theme, by their names.

use super::drawing::Drawing;
use super::sticker::is_name;
use crate::file_types::Icon;
use crate::paths::KnownId;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::collections::BTreeMap;
use std::ops::Bound;
use std::sync::Arc;

/// The places whose folders can have a drawing of their own.
const PLACES: [KnownId; 7] = [
    KnownId::Home,
    KnownId::Desktop,
    KnownId::Documents,
    KnownId::Downloads,
    KnownId::Pictures,
    KnownId::Music,
    KnownId::Videos,
];

/// The kinds of files that can, by their signs.
const KINDS: [Icon; 18] = [
    Icon::FileImage,
    Icon::FileVideo,
    Icon::FileAudio,
    Icon::FileText,
    Icon::FileSpreadsheet,
    Icon::Presentation,
    Icon::BookOpen,
    Icon::FileArchive,
    Icon::FileCode,
    Icon::FileJson,
    Icon::SquareTerminal,
    Icon::FileCog,
    Icon::FileType,
    Icon::Database,
    Icon::Disc,
    Icon::FileLock,
    Icon::Link,
    Icon::AppWindow,
];

/// The signs of places that can.
const SIGNS: [&str; 22] = [
    "place-home",
    "place-pc",
    "place-desktop",
    "place-documents",
    "place-downloads",
    "place-pictures",
    "place-music",
    "place-videos",
    "place-recent",
    "place-gallery",
    "place-search",
    "place-workspaces",
    "place-drive",
    "place-usb",
    "place-network",
    "place-disc",
    "place-cloud",
    "place-linux",
    "place-bin",
    "place-plugins",
    "place-themes",
    "place-settings",
];

/// What the name of a drawing ends in that is for the dark alone, or for the light.
const DARK: &str = "-dark";
const LIGHT: &str = "-light";

/// The drawings of a theme. Some names have a use of their own ([`Self::SCENE`] and the others); the rest are for stickers. With
/// `-dark` or `-light` after its name one is for that mode alone ([`Self::in_mode`]).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Drawings(Arc<BTreeMap<Arc<str>, Drawing>>);

impl Drawings {
    /// The most of them there are: a picture for each kind of file and place, and a few more.
    pub const MOST: usize = 64;
    /// The one that is the scene behind the window.
    pub const SCENE: &'static str = "scene";
    /// The tile that is the pattern on the window.
    pub const PATTERN: &'static str = "pattern";
    /// What is behind the head over the files where its cover is the scene. It is as high as the head and ends where that
    /// ends, so a wide one is cut at its start.
    pub const HEAD: &'static str = "head";
    /// Folders. `folder-music` is one for the folder of music alone.
    pub const FOLDER: &'static str = "folder";
    /// Files. `file-image` is one for pictures alone.
    pub const FILE: &'static str = "file";
    /// The signs of places: in the sidebar, on tabs, in This PC. `place-home` is one for Home alone.
    pub const PLACE: &'static str = "place";

    /// The names there can be a drawing by for the window itself, for folders, for files and for places, in the order they are
    /// offered in.
    #[must_use]
    pub fn uses() -> Vec<&'static str> {
        let window = [Self::SCENE, Self::HEAD, Self::PATTERN];
        let modes = window.map(|name| [true, false].map(|dark| Self::of_mode(name, dark)));
        let window = window.into_iter().chain(modes.into_iter().flatten());
        let folders = [Self::FOLDER].into_iter().chain(PLACES.map(Self::of_place));
        let files = [Self::FILE]
            .into_iter()
            .chain(KINDS.into_iter().filter_map(Self::of_kind));
        let places = [Self::PLACE].into_iter().chain(SIGNS);
        window.chain(folders).chain(files).chain(places).collect()
    }

    /// What the one for the window in the `dark` or in the light alone is called, of the one called `name`.
    #[must_use]
    pub fn of_mode(name: &str, dark: bool) -> &'static str {
        match (name, dark) {
            (Self::PATTERN, true) => "pattern-dark",
            (Self::PATTERN, false) => "pattern-light",
            (Self::HEAD, true) => "head-dark",
            (Self::HEAD, false) => "head-light",
            (_, true) => "scene-dark",
            (_, false) => "scene-light",
        }
    }

    /// What a drawing is called that is for both modes, where `name` is what it is called, or its version for one of them.
    #[must_use]
    pub fn of_both(name: &str) -> &str {
        let version = [DARK, LIGHT].iter().find_map(|end| name.strip_suffix(end));
        version.unwrap_or(name)
    }

    /// What the one for the folder of `place` alone is called.
    #[must_use]
    pub const fn of_place(place: KnownId) -> &'static str {
        match place {
            KnownId::Home => "folder-home",
            KnownId::Desktop => "folder-desktop",
            KnownId::Documents => "folder-documents",
            KnownId::Downloads => "folder-downloads",
            KnownId::Pictures => "folder-pictures",
            KnownId::Music => "folder-music",
            KnownId::Videos => "folder-videos",
        }
    }

    /// What the one for the files of the kind with the sign `kind` alone is called. `None` for a file of no kind, and for a
    /// folder.
    #[must_use]
    pub const fn of_kind(kind: Icon) -> Option<&'static str> {
        Some(match kind {
            Icon::File | Icon::Folder => return None,
            Icon::AppWindow => "file-app",
            Icon::BookOpen => "file-book",
            Icon::Database => "file-database",
            Icon::Disc => "file-disc",
            Icon::FileArchive => "file-archive",
            Icon::FileAudio => "file-audio",
            Icon::FileCode => "file-code",
            Icon::FileCog => "file-settings",
            Icon::FileImage => "file-image",
            Icon::FileJson => "file-data",
            Icon::FileLock => "file-key",
            Icon::FileSpreadsheet => "file-sheet",
            Icon::FileText => "file-text",
            Icon::FileType => "file-font",
            Icon::FileVideo => "file-video",
            Icon::Link => "file-link",
            Icon::Presentation => "file-slides",
            Icon::SquareTerminal => "file-script",
        })
    }

    /// The drawing called `name`.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&Drawing> {
        self.0.get(name)
    }

    /// The drawing `name` as it is in the `dark` or in the light: the version for that mode alone, or else the one for both.
    #[must_use]
    pub fn in_mode(&self, name: &str, dark: bool) -> Option<&Drawing> {
        let end = if dark { DARK } else { LIGHT };
        // By their names all that begin with this one follow it. This is asked for each picture on the window.
        let after = self.0.range::<str, _>((Bound::Excluded(name), Bound::Unbounded));
        let version = after
            .map_while(|(other, drawing)| Some((other.strip_prefix(name)?, drawing)))
            .find_map(|(rest, drawing)| (rest == end).then_some(drawing));
        version.or_else(|| self.get(name))
    }

    /// Whether there is none.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Every one with its name, by the names.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &Drawing)> {
        self.0.iter().map(|(name, drawing)| (&**name, drawing))
    }

    /// These with `drawing` called `name`, or without one called that. A name none can have, and one more than there may be,
    /// change nothing.
    #[must_use]
    pub fn with(&self, name: &str, drawing: Option<Drawing>) -> Self {
        let mut all = (*self.0).clone();
        match drawing {
            Some(drawing) if is_name(name) && (all.len() < Self::MOST || all.contains_key(name)) => {
                all.insert(name.into(), drawing);
            }
            Some(_) => {}
            None => {
                all.remove(name);
            }
        }
        Self(Arc::new(all))
    }
}

impl FromIterator<(Arc<str>, Drawing)> for Drawings {
    /// The first [`Self::MOST`] of them.
    fn from_iter<I: IntoIterator<Item = (Arc<str>, Drawing)>>(all: I) -> Self {
        Self(Arc::new(all.into_iter().take(Self::MOST).collect()))
    }
}

impl Serialize for Drawings {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_map(self.iter().map(|(name, drawing)| (name, &**drawing.text())))
    }
}

impl<'de> Deserialize<'de> for Drawings {
    /// Those that read as drawings.
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let all = BTreeMap::<String, serde_json::Value>::deserialize(deserializer)?;
        let read = |(name, text): (String, serde_json::Value)| {
            let drawing = Drawing::read(text.as_str()?).ok()?;
            is_name(&name).then(|| (Arc::from(name), drawing))
        };
        Ok(all.into_iter().filter_map(read).collect())
    }
}
