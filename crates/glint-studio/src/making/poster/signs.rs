//! The small signs in a window of Glint, drawn in lines.

use super::look::{lined, n};

/// What a sign is called.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Sign {
    /// To look at the folder again.
    Again,
    /// To the folder before.
    Back,
    /// To throw away.
    Bin,
    /// What was there lately.
    Clock,
    /// To close.
    Close,
    /// A file of code.
    Code,
    /// To copy.
    Copy,
    /// To cut out.
    Cut,
    /// What was downloaded.
    Down,
    /// A video.
    Film,
    /// To search.
    Find,
    /// To the folder after.
    Forth,
    /// Settings.
    Gear,
    /// A sheet of numbers.
    Grid,
    /// Home.
    Home,
    /// A picture.
    Image,
    /// To make the window as small as can be.
    Least,
    /// There is more in it.
    More,
    /// To make the window as large as can be.
    Most,
    /// To give a name.
    Name,
    /// To make something new.
    New,
    /// Music.
    Note,
    /// A file with files in it.
    Pack,
    /// To put in.
    Paste,
    /// A disk, or the desktop.
    Screen,
    /// A file of words.
    Text,
    /// To the folder that this one is in.
    Up,
    /// How things are shown.
    View,
}

/// All signs, in the order of their names.
pub const ALL: [Sign; 28] = [
    Sign::Again,
    Sign::Back,
    Sign::Bin,
    Sign::Clock,
    Sign::Close,
    Sign::Code,
    Sign::Copy,
    Sign::Cut,
    Sign::Down,
    Sign::Film,
    Sign::Find,
    Sign::Forth,
    Sign::Gear,
    Sign::Grid,
    Sign::Home,
    Sign::Image,
    Sign::Least,
    Sign::More,
    Sign::Most,
    Sign::Name,
    Sign::New,
    Sign::Note,
    Sign::Pack,
    Sign::Paste,
    Sign::Screen,
    Sign::Text,
    Sign::Up,
    Sign::View,
];

impl Sign {
    /// As a script names it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Again => "again",
            Self::Back => "back",
            Self::Bin => "bin",
            Self::Clock => "clock",
            Self::Close => "close",
            Self::Code => "code",
            Self::Copy => "copy",
            Self::Cut => "cut",
            Self::Down => "down",
            Self::Film => "film",
            Self::Find => "find",
            Self::Forth => "forth",
            Self::Gear => "gear",
            Self::Grid => "grid",
            Self::Home => "home",
            Self::Image => "image",
            Self::Least => "least",
            Self::More => "more",
            Self::Most => "most",
            Self::Name => "name",
            Self::New => "new",
            Self::Note => "note",
            Self::Pack => "pack",
            Self::Paste => "paste",
            Self::Screen => "screen",
            Self::Text => "text",
            Self::Up => "up",
            Self::View => "view",
        }
    }

    /// The sign that has this name.
    #[must_use]
    pub fn of(name: &str) -> Option<Self> {
        ALL.into_iter().find(|sign| sign.name() == name)
    }

    /// Its strokes, on a ground of 24 by 24.
    #[must_use]
    pub const fn strokes(self) -> &'static str {
        match self {
            Self::Again => "M20 11a8 8 0 1 0-.7 4.5M20 4.5V11h-6.5",
            Self::Back => "M19 12H5M11 6l-6 6 6 6",
            Self::Bin => "M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13M10 11v5M14 11v5",
            Self::Clock => "M12 3.5a8.5 8.5 0 1 0 0 17 8.5 8.5 0 1 0 0-17zM12 7.5V12l3 2",
            Self::Close => "M6 6l12 12M18 6L6 18",
            Self::Code => "M9 7l-5 5 5 5M15 7l5 5-5 5",
            Self::Copy => "M9 9h11v11H9zM5.5 15H4V4h11v1.5",
            Self::Cut => {
                "M8 8L20 19M8 16L20 5M6 3.5a2.5 2.5 0 1 0 0 5 2.5 2.5 0 1 0 0-5z\
                 M6 15.5a2.5 2.5 0 1 0 0 5 2.5 2.5 0 1 0 0-5z"
            }
            Self::Down => "M12 4v11M7 10.5l5 5 5-5M5 20h14",
            Self::Film => "M8 5l11 7-11 7z",
            Self::Find => "M10.5 4a6.5 6.5 0 1 0 0 13 6.5 6.5 0 1 0 0-13zM15.5 15.5l5 5",
            Self::Forth => "M5 12h14M13 6l6 6-6 6",
            Self::Gear => {
                "M10.2 5L10.6 2.6h2.8L13.8 5l2 .8 2-1.4 2 2-1.4 2 .8 2 2.4.4v2.4l-2.4.4-.8 2 1.4 2-2 2-2-1.4-2 .8-.4 \
                 2.4h-2.8L10.2 19l-2-.8-2 1.4-2-2 1.4-2-.8-2-2.4-.4v-2.4l2.4-.4.8-2-1.4-2 2-2 2 1.4z\
                 M12 9a3 3 0 1 0 0 6 3 3 0 1 0 0-6z"
            }
            Self::Grid => "M4 5h16v14H4zM4 11.5h16M10.5 5v14",
            Self::Home => "M4 11l8-7 8 7v9H4zM10 20v-6h4v6",
            Self::Image => "M3.5 5h17v14h-17zM4 17l5-5 4 4 3-3 4 4M15.5 8.5h.1",
            Self::Least => "M6 12h12",
            Self::More => "M9.5 6l6 6-6 6",
            Self::Most => "M6 6h12v12H6z",
            Self::Name => "M4 20l1.2-4.8L16.5 4 20 7.5 8.8 18.8z",
            Self::New => "M3 6.5h6L11.5 9H21v10H3zM12 11.5v5M9.5 14h5",
            Self::Note => {
                "M9 17.5V6l10-2v11.5M6.5 15a2.5 2.5 0 1 0 0 5 2.5 2.5 0 1 0 0-5z\
                 M16.5 13a2.5 2.5 0 1 0 0 5 2.5 2.5 0 1 0 0-5z"
            }
            Self::Pack => "M4 5h16v14H4zM12 5v4M12 11v2M10.5 14h3v2.5h-3z",
            Self::Paste => "M8 5H5v15h14V5h-3M9 3h6v4H9zM9 14h6",
            Self::Screen => "M3 4.5h18V16H3zM8.5 20h7M12 16v4",
            Self::Text => "M5 6.5h14M5 12h14M5 17.5h9",
            Self::Up => "M12 19V5M6 11l6-6 6 6",
            Self::View => {
                "M4 7.5h9M18 7.5h2M4 16.5h2M11 16.5h9M15.5 5a2.5 2.5 0 1 0 0 5 2.5 2.5 0 1 0 0-5z\
                 M8.5 14a2.5 2.5 0 1 0 0 5 2.5 2.5 0 1 0 0-5z"
            }
        }
    }
}

/// How thick the lines of a sign are when nobody says another.
pub const THICK: f64 = 1.9;

/// A sign with its middle at (x, y). `much` is how plain it is, `wide` how thick its lines are where it is 24 wide.
#[must_use]
pub fn sign(name: Sign, x: f64, y: f64, size: f64, color: &str, much: f64, wide: f64) -> String {
    format!(
        r#"<path d="{}" transform="translate({} {}) scale({})" {} stroke-linecap="round" stroke-linejoin="round"/>"#,
        name.strokes(),
        n(x - size / 2.0),
        n(y - size / 2.0),
        n(size / 24.0),
        lined(color, wide, much)
    )
}
