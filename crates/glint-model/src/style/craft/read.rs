//! How well what is read in a look can be read on what it stands on, by whoever looks at it.

use super::super::{Color, Fill};
use super::Sight;

/// What is read, by how well it has to be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Need {
    /// Words.
    Words,
    /// What is told by its shape, as the accent on a button is.
    Shapes,
    /// Signs that are told apart by their colors. They have to be seen as well as yellow is on white.
    Hues,
    /// Folders, which are large.
    Folders,
}

impl Need {
    /// How well it has to be read at the least, by WCAG's measure, which goes from 1 to 21.
    #[must_use]
    pub const fn least(self) -> f64 {
        match self {
            Self::Words => 4.5,
            Self::Shapes => 3.,
            Self::Hues => 1.9,
            Self::Folders => 1.5,
        }
    }

    /// Whether what is read so well is read well enough.
    #[must_use]
    pub fn is_met(self, ratio: f64) -> bool {
        ratio >= self.least()
    }
}

/// How well `ink` is read on `ground` where that is hardest, as `eye` sees both: WCAG's contrast, from 1 to 21. Of an
/// ink that goes from one color to others it is the one that is read worst, and of a ground every color that it has on
/// its way.
#[must_use]
pub fn ratio(ink: Fill, ground: Fill, eye: Sight) -> f64 {
    let ground = ground.map(|color| eye.sees(color));
    let each = ink.colors().into_iter().map(|color| ground.contrast(eye.sees(color)));
    each.fold(f64::INFINITY, f64::min)
}

/// The one of `inks` that is read worst on `ground` by `eye`, and how well that is. `None` of no inks.
#[must_use]
pub fn faintest(inks: &[Color], ground: Fill, eye: Sight) -> Option<(Color, f64)> {
    let each = inks.iter().map(|ink| (*ink, ratio(Fill::plain(*ink), ground, eye)));
    each.min_by(|one, other| one.1.total_cmp(&other.1))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fill(text: &str) -> Fill {
        Fill::parse(text).expect(text)
    }

    #[test]
    fn what_is_read_is_measured_where_it_is_read_worst() {
        let (black, white) = (fill("#000000"), fill("#ffffff"));
        assert!((ratio(black, white, Sight::Usual) - 21.).abs() < 1e-9);
        assert!((ratio(white, white, Sight::Usual) - 1.).abs() < 1e-9);
        // On the way from white to black there is a gray, and one end that nothing is read on.
        let ground = fill("#ffffff to #000000");
        assert!((ratio(black, ground, Sight::Usual) - 1.).abs() < 1e-9);
        let gray = fill("#777777");
        let on_both = ratio(gray, fill("oklab(#ffffff, #000000, #ffffff)"), Sight::Usual);
        assert!(on_both < ratio(gray, white, Sight::Usual) && on_both < ratio(gray, black, Sight::Usual));
        // An ink of two colors is as readable as the worse of them.
        let ink = fill("#000000 to #777777");
        assert!((ratio(ink, white, Sight::Usual) - ratio(gray, white, Sight::Usual)).abs() < 1e-9);
    }

    #[test]
    fn another_eye_reads_it_otherwise() {
        let (red, green) = (fill("#d03030"), fill("#2f8f2f"));
        let usual = ratio(red, fill("#ffffff"), Sight::Usual);
        assert!(
            ratio(red, fill("#ffffff"), Sight::Sun) < usual,
            "the sun makes all of it pale"
        );
        // Red on green is told by its color, which this eye has none of.
        let (seen, unseen) = (ratio(red, green, Sight::Usual), ratio(red, green, Sight::NoColor));
        assert!(seen < 1.6 && unseen < 1.6, "{seen} {unseen}");
        let inks = [Color([208, 48, 48]), Color([250, 250, 250]), Color([0, 0, 0])];
        let (faint, how) = faintest(&inks, fill("#ffffff"), Sight::Usual).expect("three inks");
        assert!(faint == inks[1] && how < 1.1);
        assert_eq!(faintest(&[], fill("#ffffff"), Sight::Usual), None);
    }

    #[test]
    fn each_thing_has_to_be_read_as_well_as_it_is_large() {
        let needs = [Need::Words, Need::Shapes, Need::Hues, Need::Folders];
        assert_eq!(needs.map(Need::least), [4.5, 3., 1.9, 1.5]);
        assert!(Need::Words.is_met(4.5) && !Need::Words.is_met(4.49) && Need::Folders.is_met(1.6));
    }
}
