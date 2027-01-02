//! What becomes of pictures: how large they are then, and what is done with them one step after another. Glint does it.

/// Makes what the person chooses one of, each with what that is called where it is kept.
macro_rules! one_of {
    ($(#[$about:meta])* $name:ident { $($(#[$of:meta])* $one:ident = $id:literal),+ $(,)? }) => {
        $(#[$about])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum $name {
            $($(#[$of])* $one),+
        }

        impl $name {
            /// The one that is kept so.
            #[must_use]
            pub fn of(id: &str) -> Option<Self> {
                match id {
                    $($id => Some(Self::$one),)+
                    _ => None,
                }
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(match self {
                    $(Self::$one => $id),+
                })
            }
        }
    };
}
pub(crate) use one_of;

pub mod below;
pub mod formats;
pub mod ico;
pub mod layout;
pub mod lettering;
pub mod make;
pub mod placing;
pub mod plain;
pub mod recipe;
pub mod stamps;
pub mod website;

use glint_plugin::js;

/// How wide and high something is, in pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Size {
    /// How wide it is.
    pub width: f64,
    /// How high it is.
    pub height: f64,
}

impl From<(f64, f64)> for Size {
    fn from((width, height): (f64, f64)) -> Self {
        Self { width, height }
    }
}

impl Size {
    /// The same with each side multiplied by `part`, in whole pixels.
    #[must_use]
    pub fn scaled(self, part: f64) -> Self {
        let side = |side: f64| js::larger(1.0, js::round(side * part));
        Self {
            width: side(self.width),
            height: side(self.height),
        }
    }

    /// The longer side.
    #[must_use]
    pub const fn longest(self) -> f64 {
        self.width.max(self.height)
    }

    /// The shorter side.
    #[must_use]
    pub const fn shortest(self) -> f64 {
        self.width.min(self.height)
    }
}
