//! The names that drawings of a theme have a use by, and what each of them is a picture of.

use crate::making::options::is_before;
use glint_model::style::Drawings;

/// What some folders are, by what stands behind `folder-`.
pub const FOLDERS: [(&str, &str); 7] = [
    ("home", "the person's own folder"),
    ("desktop", "Desktop"),
    ("documents", "Documents"),
    ("downloads", "Downloads"),
    ("pictures", "Pictures"),
    ("music", "Music"),
    ("videos", "Videos"),
];
/// What some files are, by what stands behind `file-`.
pub const FILES: [(&str, &str); 18] = [
    ("image", "pictures"),
    ("video", "videos"),
    ("audio", "music and sounds"),
    ("text", "documents and texts"),
    ("sheet", "tables"),
    ("slides", "slides"),
    ("book", "books"),
    ("archive", "archives"),
    ("code", "code"),
    ("data", "data"),
    ("script", "scripts"),
    ("settings", "settings"),
    ("font", "fonts"),
    ("database", "databases"),
    ("disc", "disc images"),
    ("key", "keys and certificates"),
    ("link", "shortcuts"),
    ("app", "programs"),
];
/// The two halves of a folder that stands open in large tiles, by what its name ends in: `folder-back` for all of them,
/// and `folder-music-back` for one alone.
pub const HALVES: [(&str, &str); 2] = [
    ("back", "the half of an open folder that is behind what is in it"),
    ("front", "the half that is before it"),
];
/// The parts of a window that can have a frame, by what stands behind `frame-`.
pub const FRAMES: [(&str, &str); 8] = [
    ("sheet", "the sheet that the files are on"),
    ("card", "a tile that is a card, and the parts of a window of islands"),
    ("panel", "menus and dialogs"),
    ("head", "the header"),
    ("bar", "the toolbar"),
    ("selected", "what is selected"),
    ("field", "a field to write in"),
    ("button", "a button"),
];
/// The window's own buttons, by what stands behind `btn-`.
pub const BUTTONS: [(&str, &str); 3] = [("min", "minimize"), ("max", "maximize"), ("close", "close")];
/// What some places are, by what stands behind `place-`.
pub const PLACES: [(&str, &str); 22] = [
    ("recent", "Recent"),
    ("gallery", "Gallery"),
    ("home", "Home"),
    ("desktop", "Desktop"),
    ("documents", "Documents"),
    ("downloads", "Downloads"),
    ("pictures", "Pictures"),
    ("music", "Music"),
    ("videos", "Videos"),
    ("drive", "a disk"),
    ("bin", "Recycle Bin"),
    ("pc", "This PC"),
    ("usb", "a USB stick"),
    ("network", "the network"),
    ("disc", "a disc"),
    ("cloud", "a cloud drive"),
    ("linux", "Linux"),
    ("search", "a search"),
    ("workspaces", "saved sets of tabs"),
    ("settings", "Settings"),
    ("plugins", "the plugins"),
    ("themes", "the gallery of themes"),
];
/// How many of these the studio's script had.
const FIRST_PLACES: usize = 20;

/// The drawings behind the parts of a window.
pub const GROUNDS: [&str; 3] = ["scene", "head", "pattern"];

/// What a drawing is for by its name alone. All others are for stickers and signs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Use {
    /// The picture behind the window.
    Scene,
    /// The picture behind a header.
    Head,
    /// What is laid all over the window.
    Pattern,
    /// A folder.
    Folder,
    /// A file.
    File,
    /// The files whose names end in something: `ext-rs`.
    Ending,
    /// A place in the sidebar.
    Place,
    /// What goes round a part of the window.
    Frame,
    /// A button of the window's own.
    Button,
    /// What is stuck somewhere, and signs.
    Sticker,
}

impl Use {
    /// What it is called in names and guides.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Scene => "scene",
            Self::Head => "head",
            Self::Pattern => "pattern",
            Self::Folder => "folder",
            Self::File => "file",
            Self::Ending => "ext",
            Self::Place => "place",
            Self::Frame => "frame",
            Self::Button => "btn",
            Self::Sticker => "sticker",
        }
    }

    /// The kinds of it, each with what it is.
    #[must_use]
    pub fn kinds(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Self::Folder => &FOLDERS,
            Self::File => &FILES,
            Self::Place if is_before() => PLACES.split_at(FIRST_PLACES).0,
            Self::Place => &PLACES,
            Self::Frame if !is_before() => &FRAMES,
            Self::Button if !is_before() => &BUTTONS,
            _ => &[],
        }
    }

    /// Whether one drawing can be for all kinds of it.
    #[must_use]
    pub const fn has_one_for_all(self) -> bool {
        matches!(self, Self::Folder | Self::File | Self::Place)
    }

    /// Whether there is one of it called `kind`. Nothing stands for all kinds of it.
    fn has(self, kind: &str) -> bool {
        let kind = if self == Self::Folder { without_half(kind) } else { kind };
        let is_all = kind.is_empty() && self.has_one_for_all();
        is_all || self.kinds().iter().any(|(one, _)| *one == kind)
    }
}

/// The folder whose half is called `kind`, or `kind` where that is no half of one.
fn without_half(kind: &str) -> &str {
    if is_before() {
        return kind;
    }
    let whole = HALVES.iter().find_map(|(half, _)| {
        let rest = kind.strip_suffix(half)?;
        if rest.is_empty() {
            Some(rest)
        } else {
            rest.strip_suffix('-')
        }
    });
    whole.unwrap_or(kind)
}

/// What a drawing is for, and for which side alone or which kind, if it is for one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Named {
    /// What it is for.
    pub used: Use,
    /// Its name without the side.
    pub base: String,
    /// The side that it is for alone, "light" or "dark".
    pub side: Option<&'static str>,
    /// Which folder, file or place it is.
    pub kind: Option<String>,
}

/// What the drawing `name` is for.
#[must_use]
pub fn named_by(name: &str) -> Named {
    let ends = ["light", "dark"].into_iter().find_map(|side| {
        let base = name.strip_suffix(side)?.strip_suffix('-')?;
        Some((base, side))
    });
    let (base, side) = ends.map_or((name, None), |(base, side)| (base, Some(side)));
    let (first, more) = base.split_once('-').unwrap_or((base, ""));
    let ground = [Use::Scene, Use::Head, Use::Pattern]
        .into_iter()
        .find(|one| one.name() == first);
    let kinds = [Use::Folder, Use::File, Use::Place, Use::Frame, Use::Button];
    let kinds = kinds.into_iter().find(|one| one.name() == first && one.has(more));
    let named = |used, kind: Option<&str>| Named {
        used,
        base: base.to_owned(),
        side,
        kind: kind.map(str::to_owned),
    };
    match (ground, kinds) {
        (Some(ground), _) if more.is_empty() => named(ground, None),
        (_, Some(used)) => named(used, Some(more).filter(|more| !more.is_empty())),
        _ if !is_before() && Drawings::is_of_ending(base) => named(Use::Ending, Some(more)),
        _ => named(Use::Sticker, None),
    }
}

/// Whether a drawing can be called so.
#[must_use]
pub fn is_name(name: &str) -> bool {
    let is_first = name.starts_with(|sign: char| sign.is_ascii_lowercase());
    let all = |sign: u8| sign.is_ascii_lowercase() || sign.is_ascii_digit() || sign == b'-';
    is_first && name.len() <= 40 && name.bytes().all(all)
}

/// All names that have a use of their own, but those by the endings of files, of which there is no end. With "-light" or
/// "-dark" after it each is for that side alone.
#[must_use]
pub fn names() -> Vec<String> {
    let mut all: Vec<String> = GROUNDS.map(str::to_owned).into();
    for used in [Use::Folder, Use::File, Use::Place, Use::Frame, Use::Button] {
        let name = used.name();
        all.extend(used.has_one_for_all().then(|| name.to_owned()));
        all.extend(used.kinds().iter().map(|(kind, _)| format!("{name}-{kind}")));
    }
    if !is_before() {
        let folders = std::iter::once("folder".to_owned()).chain(FOLDERS.map(|(kind, _)| format!("folder-{kind}")));
        all.extend(folders.flat_map(|folder| HALVES.map(|(half, _)| format!("{folder}-{half}"))));
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn all_drawings_that_glint_has_a_use_for_are_known_by_their_names() {
        let of_both = Drawings::uses().into_iter().map(Drawings::of_both);
        let glints: BTreeSet<String> = of_both.map(str::to_owned).collect();
        let all = names();
        assert_eq!(all.iter().cloned().collect::<BTreeSet<_>>(), glints);
        assert_eq!(all.len(), glints.len());
        for name in &all {
            for (end, side) in [("", None), ("-dark", Some("dark")), ("-light", Some("light"))] {
                let named = named_by(&format!("{name}{end}"));
                assert_ne!(named.used, Use::Sticker, "{name}");
                assert_eq!((named.base.as_str(), named.side), (name.as_str(), side));
            }
        }
    }

    #[test]
    fn a_name_says_what_a_drawing_is_for() {
        let of = |name: &str| {
            let named = named_by(name);
            (named.used, named.kind)
        };
        let kind = |kind: &str| Some(kind.to_owned());
        assert_eq!(of("ext-rs-dark"), (Use::Ending, kind("rs")));
        assert_eq!(of("frame-card"), (Use::Frame, kind("card")));
        assert_eq!(of("btn-close"), (Use::Button, kind("close")));
        assert_eq!(of("folder-back"), (Use::Folder, kind("back")));
        assert_eq!(of("folder-music-front"), (Use::Folder, kind("music-front")));
        // None of these is one: they are drawings for stickers.
        for name in [
            "frame",
            "btn",
            "ext",
            "ext-tar-gz",
            "frame-window",
            "folder-sea-back",
            "back",
            "moon",
        ] {
            assert_eq!(of(name), (Use::Sticker, None), "{name}");
        }
    }
}
