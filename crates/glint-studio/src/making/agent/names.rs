//! The names that drawings of a theme have a use by, and what each of them is a picture of.

use std::sync::LazyLock;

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
/// What some places are, by what stands behind `place-`.
pub const PLACES: [(&str, &str); 20] = [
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
];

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
    /// A place in the sidebar.
    Place,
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
            Self::Place => "place",
            Self::Sticker => "sticker",
        }
    }

    /// The kinds of it, each with what it is.
    #[must_use]
    pub const fn kinds(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Self::Folder => &FOLDERS,
            Self::File => &FILES,
            Self::Place => &PLACES,
            _ => &[],
        }
    }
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
    let kinds = [Use::Folder, Use::File, Use::Place]
        .into_iter()
        .find(|one| one.name() == first);
    let named = |used, kind: Option<&str>| Named {
        used,
        base: base.to_owned(),
        side,
        kind: kind.map(str::to_owned),
    };
    match (ground, kinds) {
        (Some(ground), _) if more.is_empty() => named(ground, None),
        (_, Some(used)) if more.is_empty() || used.kinds().iter().any(|(kind, _)| *kind == more) => {
            named(used, Some(more).filter(|more| !more.is_empty()))
        }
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

/// All names that have a use of their own. With "-light" or "-dark" after it each is for that side alone.
pub static NAMES: LazyLock<Vec<String>> = LazyLock::new(|| {
    let grounds = GROUNDS.into_iter().map(str::to_owned);
    let kinds = [Use::Folder, Use::File, Use::Place].into_iter().flat_map(|used| {
        let each = used
            .kinds()
            .iter()
            .map(move |(kind, _)| format!("{}-{kind}", used.name()));
        std::iter::once(used.name().to_owned()).chain(each)
    });
    grounds.chain(kinds).collect()
});
