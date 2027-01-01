//! The icons of folders and files that a drawing can take the place of.

use crate::english;

/// One of them: what a look calls the drawing for it, what the person calls it, and a sign that stands for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Icon {
    /// What a look calls the drawing for it.
    pub name: &'static str,
    /// What the person calls it, in English.
    pub label: &'static str,
    /// The name of a sign that stands for it.
    pub sign: &'static str,
}

const fn icon(name: &'static str, label: &'static str, sign: &'static str) -> Icon {
    Icon { name, label, sign }
}

/// That of all folders, and those of some alone.
pub static FOLDERS: [Icon; 8] = [
    icon("folder", english!("All folders"), "folder"),
    icon("folder-home", english!("Home"), "house"),
    icon("folder-desktop", english!("Desktop"), "monitor"),
    icon("folder-documents", english!("Documents"), "file-text"),
    icon("folder-downloads", english!("Downloads"), "download"),
    icon("folder-pictures", english!("Pictures"), "image"),
    icon("folder-music", english!("Music"), "music"),
    icon("folder-videos", english!("Videos"), "film"),
];

/// That of all files, and those of one kind alone.
pub static FILES: [Icon; 19] = [
    icon("file", english!("All files"), "file"),
    icon("file-image", english!("Pictures"), "file-image"),
    icon("file-video", english!("Videos"), "file-play"),
    icon("file-audio", english!("Music"), "file-headphone"),
    icon("file-text", english!("Text files"), "file-text"),
    icon("file-sheet", english!("Tables"), "file-spreadsheet"),
    icon("file-slides", english!("Slides"), "presentation"),
    icon("file-book", english!("Books"), "book-open"),
    icon("file-archive", english!("Archives"), "file-archive"),
    icon("file-code", english!("Code"), "file-code"),
    icon("file-data", english!("Data"), "file-braces"),
    icon("file-script", english!("Scripts"), "square-terminal"),
    icon("file-settings", english!("Settings"), "file-cog"),
    icon("file-font", english!("Fonts"), "file-type"),
    icon("file-database", english!("Databases"), "database"),
    icon("file-disc", english!("Disc images"), "disc"),
    icon("file-key", english!("Keys"), "file-lock"),
    icon("file-link", english!("Shortcuts"), "link"),
    icon("file-app", english!("Apps"), "app-window"),
];

/// That of all places, and those of one alone, as they are in the sidebar and on tabs.
pub static PLACES: [Icon; 23] = [
    // For translators: a picture for all places in the sidebar that have none of their own.
    icon("place", english!("All places"), "map-pin"),
    icon("place-home", english!("Home"), "house"),
    icon("place-pc", english!("This PC"), "monitor"),
    icon("place-desktop", english!("Desktop"), "monitor"),
    icon("place-documents", english!("Documents"), "file-text"),
    icon("place-downloads", english!("Downloads"), "download"),
    icon("place-pictures", english!("Pictures"), "image"),
    icon("place-music", english!("Music"), "music"),
    icon("place-videos", english!("Videos"), "film"),
    icon("place-recent", english!("Recent"), "clock"),
    icon("place-gallery", english!("Gallery"), "images"),
    icon("place-search", english!("Search"), "search"),
    icon("place-workspaces", english!("Workspaces"), "layout-grid"),
    icon("place-drive", english!("Drive"), "hard-drive"),
    icon("place-usb", english!("USB Drive"), "usb"),
    icon("place-network", english!("Network"), "network"),
    icon("place-disc", english!("Disc images"), "disc"),
    icon("place-cloud", english!("Cloud drives"), "cloud"),
    icon("place-linux", english!("Linux"), "terminal"),
    icon("place-bin", english!("Recycle Bin"), "trash-2"),
    icon("place-plugins", english!("Plugins"), "puzzle"),
    icon("place-themes", english!("Themes"), "palette"),
    icon("place-settings", english!("Settings"), "settings"),
];
