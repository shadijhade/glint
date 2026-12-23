//! What a part of the window is filled with: a color, or one that goes to another.

use super::Color;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// A color, or one that goes to another across what it fills. `#1b1030`, `#1b1030 to #ff4d8d` or
/// `#1b1030 to #ff4d8d at 90` in a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Fill {
    /// The color, or the one it begins with.
    pub first: Color,
    /// The one it goes to.
    pub second: Option<Color>,
    /// The way it goes there, in degrees round the clock: 0 is up, 90 to the right and [`Self::DOWN`] down.
    pub angle: u16,
}

impl Fill {
    /// The way a fill goes that doesn't say.
    pub const DOWN: u16 = 180;

    /// One color.
    #[must_use]
    pub const fn plain(color: Color) -> Self {
        Self {
            first: color,
            second: None,
            angle: Self::DOWN,
        }
    }

    /// The fill `text` writes. `None` for anything else.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let (colors, angle) = match text.split_once(" at ") {
            Some((colors, angle)) => (colors, angle.trim().trim_end_matches("deg").parse::<u16>().ok()? % 360),
            None => (text, Self::DOWN),
        };
        Some(match colors.split_once(" to ") {
            Some((first, second)) => Self {
                first: Color::parse(first)?,
                second: Some(Color::parse(second)?),
                angle,
            },
            None => Self::plain(Color::parse(colors)?),
        })
    }

    /// The fill as [`Self::parse`] reads it.
    #[must_use]
    pub fn text(self) -> String {
        let first = self.first.hex();
        match self.second {
            None => first,
            Some(second) if self.angle == Self::DOWN => format!("{first} to {}", second.hex()),
            Some(second) => format!("{first} to {} at {}", second.hex(), self.angle),
        }
    }

    /// The color it begins with and the one it ends with: the same, where it is one color.
    #[must_use]
    pub fn ends(self) -> (Color, Color) {
        (self.first, self.second.unwrap_or(self.first))
    }

    /// The color half way. A window is told by it.
    #[must_use]
    pub fn middle(self) -> Color {
        let (first, second) = self.ends();
        first.toward(second, 0.5)
    }

    /// Both its colors as `change` makes them.
    #[must_use]
    pub fn map(self, change: impl Fn(Color) -> Color) -> Self {
        Self {
            first: change(self.first),
            second: self.second.map(change),
            ..self
        }
    }

    /// How badly `color` reads on it at the worst (WCAG's contrast).
    #[must_use]
    pub fn contrast(self, color: Color) -> f64 {
        let (first, second) = self.ends();
        color.contrast(first).min(color.contrast(second))
    }

    /// Whether what is on it has to be light.
    #[must_use]
    pub fn is_dark(self) -> bool {
        self.contrast(Color::WHITE) >= self.contrast(Color::BLACK)
    }

    /// `color` where it reads on all of it at least as well as `least` asks, and else the nearest to it that does.
    /// Where none does, the better of white and black.
    #[must_use]
    pub fn readable(self, color: Color, least: f64) -> Color {
        if self.contrast(color) >= least {
            return color;
        }
        let end = if self.is_dark() { Color::WHITE } else { Color::BLACK };
        (1..=20_u8)
            .map(|step| color.toward(end, f64::from(step) / 20.))
            .find(|color| self.contrast(*color) >= least)
            .unwrap_or(end)
    }
}

impl From<Color> for Fill {
    fn from(color: Color) -> Self {
        Self::plain(color)
    }
}

impl Serialize for Fill {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.text())
    }
}

impl<'de> Deserialize<'de> for Fill {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Self::parse(&text).ok_or_else(|| serde::de::Error::custom("not a fill: #rrggbb, or #rrggbb to #rrggbb"))
    }
}
