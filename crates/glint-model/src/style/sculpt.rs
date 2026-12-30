//! How the window's parts are cut: the shape of corners, what lines are drawn as, and what tabs, meters and the parts of
//! an address look like.

use super::choice;
use crate::english;
use serde::{Deserialize, Serialize};

choice! {
    /// What a corner is cut as. How large the cut is, is how round corners are ([`super::Corners`]).
    CornerShape {
        /// A quarter of a circle, as Glint has them.
        Round "round" english!("Round"),
        /// A curve that begins sooner and turns later, as on a phone.
        Squircle "squircle" english!("Squircle"),
        /// Cut off straight.
        Chamfer "chamfer" english!("Cut off"),
        /// A quarter of a circle taken out of it, as of a ticket.
        Notch "notch" english!("Scooped"),
        /// Two steps, as large pixels make them.
        Step "step" english!("Stepped"),
    } default Round
}

impl CornerShape {
    /// Its number where the window is drawn: 0 for Glint's own.
    #[must_use]
    pub const fn number(self) -> u8 {
        self as u8
    }
}

/// What the corners of some things are cut as, where that isn't what all of them are.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct CornerShapes {
    /// The highlight of a row and of a tile.
    pub rows: Option<CornerShape>,
    /// The tabs.
    pub tabs: Option<CornerShape>,
    /// Buttons and fields.
    pub controls: Option<CornerShape>,
    /// Menus, dialogs and cards.
    pub panels: Option<CornerShape>,
    /// The sheet the files are on.
    pub sheet: Option<CornerShape>,
    /// The toolbar.
    pub bar: Option<CornerShape>,
}

choice! {
    /// What the lines are drawn as that parts of the window are told apart by.
    LineStyle {
        /// One line.
        Solid "solid" english!("Continuous"),
        /// Two, a little apart.
        Double "double" english!("Double"),
        /// Dashes.
        Dashed "dashed" english!("Dashed"),
        /// Dots.
        Dotted "dotted" english!("Dotted"),
        /// Light at the top and where reading starts, dark at the foot and where it ends: something that stands out.
        BevelRaised "bevelRaised" english!("Raised"),
        /// The other way round: something pressed in.
        BevelSunken "bevelSunken" english!("Sunken"),
        /// A line that stands out of what it is on, light on one side of it and dark on the other.
        Ridge "ridge" english!("Ridge"),
        /// A line with light round it, in the accent.
        Glow "glow" english!("Glowing"),
    } default Solid
}

choice! {
    /// How thick those lines are.
    LineWidth {
        /// One pixel.
        Hairline "hairline" english!("Hairline"),
        /// One and a half.
        Medium "medium" english!("Medium"),
        /// Two.
        Thick "thick" english!("Thick"),
        /// Three.
        Bold "bold" english!("Very thick"),
    } default Hairline
}

impl LineWidth {
    /// How thick it is, in pixels.
    #[must_use]
    pub const fn px(self) -> f32 {
        match self {
            Self::Hairline => 1.,
            Self::Medium => 1.5,
            Self::Thick => 2.,
            Self::Bold => 3.,
        }
    }
}

choice! {
    /// How much of the window is seen round a sheet that is a card, and between sheets that are islands.
    CardGap {
        /// Little.
        Compact "compact" english!("Compact"),
        /// As Glint has it.
        Regular "regular" english!("Regular"),
        /// More.
        Wide "wide" english!("Wide"),
        /// Much.
        Airy "airy" english!("Airy"),
    } default Regular
}

impl CardGap {
    /// How wide it is, in pixels.
    #[must_use]
    pub const fn px(self) -> f32 {
        match self {
            Self::Compact => 4.,
            Self::Regular => 8.,
            Self::Wide => 14.,
            Self::Airy => 20.,
        }
    }
}

choice! {
    /// What the sidebar is.
    RailStyle {
        /// A part of the window, from its top to its foot.
        Flush "flush" english!("Part of the window"),
        /// A card of its own that stands off the window's edges.
        Floating "floating" english!("Floating"),
        /// A column as of a newspaper, with a line under the name of each of its parts.
        Ruled "ruled" english!("Ruled"),
    } default Flush
}

choice! {
    /// What shows how deep a folder is in the sidebar's tree.
    TreeGuides {
        /// Nothing but how far in it is.
        None "none" english!("None"),
        /// A thin line down from each folder that is open.
        Hairline "hairline" english!("Lines"),
        /// A line of dots.
        Dotted "dotted" english!("Dotted lines"),
        /// A line that turns to each folder in a curve.
        Curved "curved" english!("Curved lines"),
    } default None
}

choice! {
    /// What a tab is drawn as.
    TabShape {
        /// As the place of the tabs has them.
        Plain "plain" english!("Plain"),
        /// Each a pill.
        Pills "pills" english!("Pills"),
        /// With slanted sides, as the tabs of paper folders.
        Angled "angled" english!("Slanted"),
        /// Hanging from the top with a notch at its foot, as a bookmark.
        Ribbons "ribbons" english!("Ribbons"),
        /// Words alone, each with its number in front: `01`, `02`.
        Editorial "editorial" english!("Numbered"),
    } default Plain
}

choice! {
    /// What a bar is drawn as that shows how full a drive is, or how far a copy has come.
    MeterStyle {
        /// One even bar.
        Smooth "smooth" english!("Smooth"),
        /// Blocks, as the lights of a machine.
        Segmented "segmented" english!("Blocks"),
        /// Slanted stripes.
        Striped "striped" english!("Striped"),
        /// A thin line.
        Thin "thin" english!("Thin"),
    } default Smooth
}

choice! {
    /// What the folders of an address are told apart by.
    CrumbStyle {
        /// A small arrow between two.
        Chevrons "chevrons" english!("Arrows"),
        /// A slash.
        Slashes "slashes" english!("Slashes"),
        /// Each a pill.
        Pills "pills" english!("Pills"),
        /// Each a tag with a point toward the next.
        Ribbons "ribbons" english!("Tags"),
    } default Chevrons
}

choice! {
    /// How far apart the letters of the folder's name are in the head.
    HeadTracking {
        /// Nearer than the font has them.
        Tight "tight" english!("Tight"),
        /// As the font has them.
        Normal "normal" english!("Normal"),
        /// Farther.
        Wide "wide" english!("Wide"),
        /// Far, as the title of a magazine.
        Editorial "editorial" english!("Very wide"),
    } default Normal
}

impl HeadTracking {
    /// How much is between two letters, in parts of the size they are written in.
    #[must_use]
    pub const fn em(self) -> f32 {
        match self {
            Self::Tight => -0.02,
            Self::Normal => 0.,
            Self::Wide => 0.06,
            Self::Editorial => 0.14,
        }
    }
}

choice! {
    /// What is done to the folder's name in the head.
    HeadEffect {
        /// Nothing.
        None "none" english!("None"),
        /// It is filled with the accent on its way to its second color.
        Gradient "gradient" english!("In two colors"),
        /// It has a shadow.
        Shadow "shadow" english!("Shadow"),
        /// It has light round it.
        Glow "glow" english!("Glowing"),
        /// Only its outline is drawn.
        Outline "outline" english!("Outlined"),
    } default None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_glint_has_is_what_a_theme_that_does_not_say_has() {
        assert_eq!(CornerShape::default().number(), 0);
        assert!((LineWidth::default().px() - 1.).abs() < f32::EPSILON);
        assert!((CardGap::default().px() - 8.).abs() < f32::EPSILON);
        assert!(HeadTracking::default().em().abs() < f32::EPSILON);
        assert_eq!(CornerShapes::default().rows, None);
    }

    #[test]
    fn each_is_saved_by_its_name() {
        let saved = |value: serde_json::Value| value.as_str().map(str::to_owned);
        assert_eq!(
            saved(serde_json::to_value(LineStyle::BevelRaised).unwrap()).as_deref(),
            Some("bevelRaised")
        );
        assert_eq!(
            serde_json::from_str::<CornerShape>(r#""chamfer""#).unwrap(),
            CornerShape::Chamfer
        );
        assert_eq!(
            serde_json::from_str::<TabShape>(r#""ribbons""#).unwrap(),
            TabShape::Ribbons
        );
        assert!(serde_json::from_str::<MeterStyle>(r#""wavy""#).is_err());
        for (shape, number) in CornerShape::ALL.iter().zip(0_u8..) {
            assert_eq!(shape.number(), number);
        }
    }
}
