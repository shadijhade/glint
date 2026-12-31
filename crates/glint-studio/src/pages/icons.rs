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
    icon("file-text", english!("Texts"), "file-text"),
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
