//! Which colors a theme is of, as somebody would say it who looks for a blue one.

use super::make::oklch::Oklch;
use super::{Color, Fill, Palette, ThemeFile, choice};
use crate::english;
use crate::store::Theme;
use serde::{Deserialize, Serialize};

choice! {
    /// A color that a theme is found by.
    Shade {
        /// Red.
        Red "red" english!("Red"),
        /// Orange, and brown, which is a dark one.
        Orange "orange" english!("Orange"),
        /// Yellow.
        Yellow "yellow" english!("Yellow"),
        /// Green.
        Green "green" english!("Green"),
        /// Teal.
        Teal "teal" english!("Teal"),
        /// Blue.
        Blue "blue" english!("Blue"),
        /// Purple.
        Purple "purple" english!("Purple"),
        /// Pink.
        Pink "pink" english!("Pink"),
        /// Black, white, gray and paper, with one color to mark things by at the most.
        Plain "plain" english!("Black and white"),
    } default Plain
}

/// Where one color ends and the next begins on the wheel, in degrees. What is left after the last is red again.
const ENDS: [(f64, Shade); 9] = [
    (10., Shade::Pink),
    (40., Shade::Red),
    (74., Shade::Orange),
    (112., Shade::Yellow),
    (163., Shade::Green),
    (232., Shade::Teal),
    (285., Shade::Blue),
    (322., Shade::Purple),
    (360., Shade::Pink),
];

/// How much of the window the grounds are, to a sign's one and a half.
const WINDOW: f64 = 2.;
const SHEET: f64 = 3.;
const BAR: f64 = 1.;
const SIGN: f64 = 1.5;
/// The least of the most plain color's share that another one has to have, to be one of the theme's too.
const BESIDE: f64 = 0.4;

impl Shade {
    /// The color that stands for it among the others, in the `dark` or in the light. None for black and white.
    #[must_use]
    pub fn color(self, dark: bool) -> Option<Color> {
        let hue = match self {
            Self::Red => 25.,
            Self::Orange => 55.,
            Self::Yellow => 92.,
            Self::Green => 148.,
            Self::Teal => 190.,
            Self::Blue => 256.,
            Self::Purple => 303.,
            Self::Pink => 352.,
            Self::Plain => return None,
        };
        // Yellow is only yellow where it is light.
        let light = if self == Self::Yellow { 0.84 } else { 0.68 };
        Some(Oklch::new(if dark { light } else { light - 0.04 }, 0.17, hue).color())
    }
}

impl ThemeFile {
    /// The colors it is of, the plainest first: at least one, and what the eye takes for gray counts for none.
    #[must_use]
    pub fn shades(&self) -> Vec<Shade> {
        let modes: &[bool] = match self.mode {
            Some(Theme::Light) => &[false],
            Some(Theme::Dark) => &[true],
            Some(Theme::System) | None => &[false, true],
        };
        let mut shares = [0.; ENDS.len()];
        for dark in modes {
            shares_of(self.style.palette(*dark), *dark, &mut shares);
        }
        // Pink is on both ends of the wheel.
        let mut found: Vec<(Shade, f64)> = Vec::new();
        for ((_, shade), share) in ENDS.iter().zip(shares) {
            match found.iter_mut().find(|(other, _)| other == shade) {
                Some((_, all)) => *all += share,
                None => found.push((*shade, share)),
            }
        }
        found.sort_by(|(_, one), (_, other)| other.total_cmp(one));
        let most = found.first().map_or(0., |(_, share)| *share);
        let beside = found
            .into_iter()
            .filter(|(_, share)| *share > 0.2 && *share >= most * BESIDE);
        let mut seen: Vec<Shade> = beside.map(|(shade, _)| shade).collect();
        if seen.len() < 2 && most <= SIGN {
            seen.push(Shade::Plain);
        }
        seen
    }
}

/// Adds to `shares` how much of each color of the wheel there is to see of `palette`.
fn shares_of(palette: &Palette, dark: bool, shares: &mut [f64; ENDS.len()]) {
    let mut add = |color: Color, much: f64, gray: f64, full: f64| {
        let color = Oklch::of(color);
        // Up to `gray` nobody would call it a color, and from `full` everybody does.
        let seen = ((color.chroma - gray) / (full - gray)).clamp(0., 1.);
        let at = ENDS.iter().position(|(end, _)| color.hue < *end).unwrap_or(0);
        shares[at] += much * seen;
    };
    // The dark shows its colors sooner than paper does.
    let (gray, full) = if dark { (0.015, 0.06) } else { (0.035, 0.085) };
    let mut ground = |fill: Fill, much: f64| {
        let (first, second) = fill.ends();
        add(first, much / 2., gray, full);
        add(second, much / 2., gray, full);
    };
    if let Some(window) = palette.window {
        ground(window, WINDOW);
    }
    if let Some(sheet) = palette.sheet {
        ground(sheet.into(), SHEET);
    }
    for bar in [palette.title, palette.sidebar, palette.head].into_iter().flatten() {
        ground(bar, BAR);
    }
    let mut sign = |color: Color, much: f64| add(color, much, 0.04, 0.12);
    if let Some(accent) = palette.accent {
        let (first, second) = accent.ends();
        sign(first, SIGN / 2.);
        sign(second, SIGN / 2.);
    }
    if let Some(folder) = palette.folder {
        sign(folder, SIGN);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::style::Style;

    fn shades(mode: Theme, window: &str, sheet: &str, accent: &str, folder: &str) -> Vec<Shade> {
        let palette = Palette {
            window: Fill::parse(window),
            sheet: Color::parse(sheet),
            accent: Fill::parse(accent),
            folder: Color::parse(folder),
            ..Palette::default()
        };
        let theme = ThemeFile {
            mode: Some(mode),
            style: Style {
                light: palette,
                dark: palette,
                ..Style::default()
            },
            ..ThemeFile::default()
        };
        theme.shades()
    }

    #[test]
    fn a_theme_is_of_the_colors_one_sees() {
        // White lines on a blue print, with a red pencil: the pencil doesn't make it a red one.
        let print = shades(Theme::Dark, "#173a63", "#173a63", "#ff8a6b", "#e6f0ff");
        assert_eq!(print, [Shade::Blue]);
        // Pink walls round yellow paper, with blue folders.
        let poster = shades(Theme::Light, "#ff8fc4", "#ffe500", "#3b28ff", "#2b6cff");
        assert_eq!(poster.len(), 3, "{poster:?}");
        assert!(
            [Shade::Pink, Shade::Yellow, Shade::Blue]
                .iter()
                .all(|shade| poster.contains(shade))
        );
        // Cream is paper, and not yellow.
        let paper = shades(Theme::Light, "#ece4d2", "#f6f0e0", "#b3261e", "#22201c");
        assert_eq!(paper, [Shade::Red, Shade::Plain]);
        assert_eq!(
            shades(Theme::Dark, "#18181b", "#1c1c1f", "#d4d4d8", "#a1a1aa"),
            [Shade::Plain]
        );
        assert_eq!(ThemeFile::default().shades(), [Shade::Plain]);
    }

    #[test]
    fn every_shade_has_a_color_of_its_own_family() {
        for shade in Shade::ALL {
            for dark in [false, true] {
                let Some(color) = shade.color(dark) else {
                    assert_eq!(*shade, Shade::Plain);
                    continue;
                };
                let hue = Oklch::of(color).hue;
                let at = ENDS.iter().find(|(end, _)| hue < *end).unwrap();
                assert_eq!(at.1, *shade, "{} is {hue}", color.hex());
            }
        }
    }
}
