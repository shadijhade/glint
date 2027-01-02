//! The drawings that come with a theme, by their names.

use super::drawing::Drawing;
use super::sticker::is_name;
use crate::file_types::Icon;
use crate::paths::KnownId;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::collections::{BTreeMap, BTreeSet};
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

/// The frames that parts of the window can have: drawings that are drawn out to the size of what they are round, their
/// corners as they are ([`Drawing::slice`]).
const FRAMES: [&str; 8] = [
    "frame-sheet",
    "frame-card",
    "frame-panel",
    "frame-head",
    "frame-bar",
    "frame-selected",
    "frame-field",
    "frame-button",
];

/// The window's own buttons, where they are the theme's ([`super::Buttons::Own`]).
const BUTTONS: [&str; 3] = ["btn-min", "btn-max", "btn-close"];

/// The two halves of a folder that stands open in the grid, with what is in it between them.
const POCKETS: [&str; 2] = ["folder-back", "folder-front"];

/// The most characters of what a file's name ends in, for a drawing to be for it.
const LONGEST_ENDING: usize = 16;

/// What the name of a drawing ends in that is for the dark alone, or for the light.
const DARK: &str = "-dark";
const LIGHT: &str = "-light";

/// The drawings of a theme. Some names have a use of their own ([`Self::SCENE`] and the others); the rest are for stickers. With
/// `-dark` or `-light` after its name one is for that mode alone ([`Self::in_mode`]).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Drawings(Arc<BTreeMap<Arc<str>, Drawing>>);

impl Drawings {
    /// The most of them there are: a picture for each kind of file and place, and a few more.
    pub const MOST: usize = 192;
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
    /// What the name of one begins with that is for the files whose names end in something: `ext-rs`.
    pub const ENDING: &'static str = "ext-";
    /// The half of an open folder that is behind what is in it.
    pub const FOLDER_BACK: &'static str = "folder-back";
    /// The half that is in front of it.
    pub const FOLDER_FRONT: &'static str = "folder-front";
    /// The frame round what is selected.
    pub const FRAME_SELECTED: &'static str = "frame-selected";
    /// The frame round what is a card: a tile, and each part of a window of islands.
    pub const FRAME_CARD: &'static str = "frame-card";
    /// The frame round the toolbar.
    pub const FRAME_BAR: &'static str = "frame-bar";
    /// The frame round a field to write in, as the address is where it is a box.
    pub const FRAME_FIELD: &'static str = "frame-field";

    /// What the half of an open folder is called: the one in `front` of what is in it, or the one behind it. It is the
    /// one of every folder, or of the folder of `place` alone.
    #[must_use]
    pub const fn of_pocket(place: Option<KnownId>, front: bool) -> &'static str {
        match (place, front) {
            (None, false) => Self::FOLDER_BACK,
            (None, true) => Self::FOLDER_FRONT,
            (Some(KnownId::Home), false) => "folder-home-back",
            (Some(KnownId::Home), true) => "folder-home-front",
            (Some(KnownId::Desktop), false) => "folder-desktop-back",
            (Some(KnownId::Desktop), true) => "folder-desktop-front",
            (Some(KnownId::Documents), false) => "folder-documents-back",
            (Some(KnownId::Documents), true) => "folder-documents-front",
            (Some(KnownId::Downloads), false) => "folder-downloads-back",
            (Some(KnownId::Downloads), true) => "folder-downloads-front",
            (Some(KnownId::Pictures), false) => "folder-pictures-back",
            (Some(KnownId::Pictures), true) => "folder-pictures-front",
            (Some(KnownId::Music), false) => "folder-music-back",
            (Some(KnownId::Music), true) => "folder-music-front",
            (Some(KnownId::Videos), false) => "folder-videos-back",
            (Some(KnownId::Videos), true) => "folder-videos-front",
        }
    }

    /// The half of the open folder of `place` in the `dark` or in the light: its own, or else the one of every folder.
    #[must_use]
    pub fn pocket(&self, place: Option<KnownId>, front: bool, dark: bool) -> Option<&Drawing> {
        if self.is_empty() {
            return None;
        }
        let own = place.and_then(|place| self.in_mode(Self::of_pocket(Some(place), front), dark));
        own.or_else(|| self.in_mode(Self::of_pocket(None, front), dark))
    }

    /// Whether a drawing can be called `name`: small letters of English, digits and lines between them, beginning with a letter.
    #[must_use]
    pub fn can_have(name: &str) -> bool {
        is_name(name)
    }

    /// The frames that parts of the window can have, by their names.
    #[must_use]
    pub const fn frames() -> [&'static str; 8] {
        FRAMES
    }

    /// Whether `name` is that of a frame, in either mode or in both.
    #[must_use]
    pub fn is_frame(name: &str) -> bool {
        FRAMES.contains(&Self::of_both(name))
    }

    /// Whether the sign of a folder or of a kind of files is drawn on the one called `name`, where that has a place for it:
    /// it is that of all folders, or of all files, or of one kind of them.
    #[must_use]
    pub fn takes_sign(name: &str) -> bool {
        let name = Self::of_both(name);
        let of = |all: &str| {
            name.strip_prefix(all)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('-'))
        };
        of(Self::FOLDER) || of(Self::FILE) || Self::is_of_ending(name)
    }

    /// The window's own buttons: the one that puts it away, the one that makes it large, and the one that closes it.
    #[must_use]
    pub const fn buttons() -> [&'static str; 3] {
        BUTTONS
    }

    /// What the one for files whose names end in `ending` is called: `ext-rs` for `rs`, in any case. `None` for an
    /// ending that no drawing can be named by.
    #[must_use]
    pub fn of_ending(ending: &str) -> Option<String> {
        let ending = ending.trim_start_matches('.').to_ascii_lowercase();
        let plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit();
        let fits = !ending.is_empty() && ending.len() <= LONGEST_ENDING && ending.chars().all(plain);
        fits.then(|| format!("{}{ending}", Self::ENDING))
    }

    /// Whether `name` is one for the files whose names end in something.
    #[must_use]
    pub fn is_of_ending(name: &str) -> bool {
        let ending = Self::of_both(name).strip_prefix(Self::ENDING);
        ending.is_some_and(|ending| Self::of_ending(ending).is_some())
    }

    /// The drawing for a file whose name ends in `ending` and whose kind has the sign `kind`, in the `dark` or in the
    /// light: the one for the ending, or else the one for the kind, or else the one for all files.
    #[must_use]
    pub fn of_file(&self, ending: &str, kind: Icon, dark: bool) -> Option<&Drawing> {
        if self.is_empty() {
            return None;
        }
        let own = Self::of_ending(ending).and_then(|name| self.in_mode(&name, dark));
        let of_kind = || Self::of_kind(kind).and_then(|name| self.in_mode(name, dark));
        own.or_else(of_kind).or_else(|| self.in_mode(Self::FILE, dark))
    }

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
        let halves = |place: KnownId| [false, true].map(|front| Self::of_pocket(Some(place), front));
        let folders = folders.chain(POCKETS).chain(PLACES.into_iter().flat_map(halves));
        let shapes = FRAMES.into_iter().chain(BUTTONS);
        window.chain(folders).chain(files).chain(places).chain(shapes).collect()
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

    /// Whether a drawing that is called `name` is for the window in the `dark`, or in the light, alone.
    #[must_use]
    pub fn is_of_mode(name: &str, dark: bool) -> bool {
        name.ends_with(if dark { DARK } else { LIGHT })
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

    /// What can be asked for of them with [`Self::in_mode`]: each name once, also where there are only versions for one mode.
    #[must_use]
    pub fn names(&self) -> BTreeSet<&str> {
        self.iter().map(|(name, _)| Self::of_both(name)).collect()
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
