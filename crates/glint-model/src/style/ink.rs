//! A color by what it is for in a window, so that a drawing in it goes with whatever theme it is in.

use super::Color;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Declares the colors a window has, by the names a file gives them.
macro_rules! roles {
    ($($(#[$doc:meta])* $value:ident $saved:literal $shown:expr,)+) => {
        /// A color of the window, by what it is for.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum Role {
            $($(#[$doc])* $value,)+
        }

        impl Role {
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
    };
}

roles! {
    /// The accent.
    Accent "accent" crate::english!("The accent color"),
    /// The color the accent, or the light, goes to.
    Second "second" crate::english!("The second color"),
    /// Text.
    Text "text" crate::english!("The text color"),
    /// Text that stands back.
    Quiet "quiet" crate::english!("Quiet text"),
    /// Folders.
    Folder "folder" crate::english!("Folders"),
    /// The window itself.
    Window "window" crate::english!("The window"),
    /// The sheet the files are on.
    Sheet "sheet" crate::english!("The files"),
    /// What floats.
    Panel "panel" crate::english!("Menus and dialogs"),
    /// Red, as the theme has it.
    Red "red" crate::english!("Red"),
    /// Orange.
    Orange "orange" crate::english!("Orange"),
    /// Yellow.
    Yellow "yellow" crate::english!("Yellow"),
    /// Green.
    Green "green" crate::english!("Green"),
    /// Teal.
    Teal "teal" crate::english!("Teal"),
    /// Blue.
    Blue "blue" crate::english!("Blue"),
    /// Purple.
    Purple "purple" crate::english!("Purple"),
    /// Pink.
    Pink "pink" crate::english!("Pink"),
}

impl Role {
    /// The one called `name` in a file.
    #[must_use]
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|role| role.slot() == name)
    }
}

/// A color of the window by what it is for, or one that stays what it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Ink {
    /// The window's own.
    Of(Role),
    /// This one.
    Is(Color),
}

impl Default for Ink {
    fn default() -> Self {
        Self::Of(Role::Accent)
    }
}

impl Ink {
    /// The ink `text` names: `accent`, or `#rrggbb`. `None` for anything else.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        if text.starts_with('#') {
            return Color::parse(text).map(Self::Is);
        }
        Role::named(text).map(Self::Of)
    }

    /// The ink as [`Self::parse`] reads it.
    #[must_use]
    pub fn text(self) -> String {
        match self {
            Self::Of(role) => role.slot().to_owned(),
            Self::Is(color) => color.hex(),
        }
    }
}

impl Serialize for Ink {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.text())
    }
}

impl<'de> Deserialize<'de> for Ink {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Self::parse(&text).ok_or_else(|| serde::de::Error::custom("not a color: accent, or #rrggbb"))
    }
}
