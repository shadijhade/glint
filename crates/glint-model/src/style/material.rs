//! What the glass of a window is made of: how it bends what is behind it, how its edge is cut, and what its surface is.
//!
//! All of it is numbers within limits and a choice of a few: a theme says what the glass looks like, and what draws it
//! is Glint's own.

use super::choice;
use crate::english;
use crate::store::lenient_deserialize;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

choice! {
    /// What the edge of a piece of glass is cut as.
    BevelProfile {
        /// A quarter of a circle, as Glint has it.
        QuarterCircle "quarterCircle" english!("Round"),
        /// A curve that begins sooner and turns later.
        Squircle "squircle" english!("Squircle"),
        /// Cut off straight, with a flat face.
        ChamferFlat "chamferFlat" english!("Cut flat"),
        /// Two ridges, one inside the other.
        DoubleRidge "doubleRidge" english!("Two ridges"),
        /// Hollow, as a lens that makes things small.
        ConcaveLens "concaveLens" english!("Hollow"),
    } default QuarterCircle
}

choice! {
    /// What the surface of a material is.
    Finish {
        /// Clear, as glass is.
        Smooth "smooth" english!("Smooth"),
        /// Frosted: a grain so fine that what is behind it is a haze.
        FrostedCrystal "frostedCrystal" english!("Frosted"),
        /// Brushed one way, as metal is.
        BrushedMetal "brushedMetal" english!("Brushed metal"),
        /// The fibers of paper.
        PaperFiber "paperFiber" english!("Paper"),
        /// The weave of cloth.
        Linen "linen" english!("Linen"),
        /// Colors that go with the angle it is seen at, as oil on water.
        Iridescent "iridescent" english!("Iridescent"),
    } default Smooth
}

choice! {
    /// Where the light comes from that a piece of glass shines in.
    LightMode {
        /// Always from the same side.
        Fixed "fixed" english!("From one side"),
        /// From where the pointer is, while the window is in front.
        Pointer "pointer" english!("From the pointer"),
    } default Fixed
}

/// What a material is, where it isn't what its kind of glass has. Each is a number within limits, which is kept to them
/// when a file says more.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MaterialSpec {
    /// How blurred what is behind it is, in pixels: none to 48.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blur: Option<u8>,
    /// How far its edge bends what is behind it, in pixels: 40 either way.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refraction: Option<i8>,
    /// How wide the cut of its edge is, in pixels: none to 48.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bevel_depth: Option<u8>,
    /// What its edge is cut as.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bevel_profile: Option<BevelProfile>,
    /// How far it takes the colors of light apart at its edge, in hundredths: none to 45.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dispersion: Option<u8>,
    /// How strong the colors behind it are, in percent of what they are: none to 300.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub saturation: Option<u16>,
    /// How bright the light on its rim is, in percent of Glint's own: none to 200.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rim_intensity: Option<u8>,
    /// How wide that light is, in tenths of a pixel: 5 to 60.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rim_width: Option<u8>,
    /// How much of the light it gathers falls into its shadow, in percent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub caustic_shadow: Option<u8>,
    /// What its surface is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub finish: Option<Finish>,
    /// Where its light comes from.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub light_mode: Option<LightMode>,
}

/// The whole number `raw` is, kept between `least` and `most`.
///
/// # Errors
/// Where it is no whole number.
fn kept<T: TryFrom<i64>>(raw: &Value, least: i64, most: i64) -> Result<Option<T>, &'static str> {
    let number = raw.as_i64().ok_or("not a whole number")?;
    T::try_from(number.clamp(least, most))
        .map(Some)
        .map_err(|_| "out of range")
}

lenient_deserialize!(MaterialSpec {
    "blur" => blur with |raw: Value| kept(&raw, 0, i64::from(MaterialSpec::MOST_BLUR)),
    "refraction" => refraction with |raw: Value| {
        let far = i64::from(MaterialSpec::MOST_REFRACTION);
        kept(&raw, -far, far)
    },
    "bevelDepth" => bevel_depth with |raw: Value| kept(&raw, 0, i64::from(MaterialSpec::MOST_BEVEL)),
    "bevelProfile" => bevel_profile,
    "dispersion" => dispersion with |raw: Value| kept(&raw, 0, i64::from(MaterialSpec::MOST_DISPERSION)),
    "saturation" => saturation with |raw: Value| kept(&raw, 0, i64::from(MaterialSpec::MOST_SATURATION)),
    "rimIntensity" => rim_intensity with |raw: Value| kept(&raw, 0, i64::from(MaterialSpec::MOST_RIM)),
    "rimWidth" => rim_width with |raw: Value| {
        kept(&raw, i64::from(MaterialSpec::RIM_WIDTHS.0), i64::from(MaterialSpec::RIM_WIDTHS.1))
    },
    "causticShadow" => caustic_shadow with |raw: Value| kept(&raw, 0, 100),
    "finish" => finish,
    "lightMode" => light_mode,
});

impl MaterialSpec {
    /// The most blur, in pixels.
    pub const MOST_BLUR: u8 = 48;
    /// The farthest an edge bends what is behind it, in pixels, either way.
    pub const MOST_REFRACTION: i8 = 40;
    /// The widest cut of an edge, in pixels.
    pub const MOST_BEVEL: u8 = 48;
    /// The farthest the colors of light are taken apart, in hundredths.
    pub const MOST_DISPERSION: u8 = 45;
    /// The strongest colors, in percent of what they are.
    pub const MOST_SATURATION: u16 = 300;
    /// The brightest rim, in percent of Glint's own.
    pub const MOST_RIM: u8 = 200;
    /// The narrowest light on a rim and the widest, in tenths of a pixel.
    pub const RIM_WIDTHS: (u8, u8) = (5, 60);

    /// Whether it says nothing, and the material is what its kind of glass has.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// This, with what it doesn't say as `under` has it.
    #[must_use]
    pub fn over(self, under: Self) -> Self {
        Self {
            blur: self.blur.or(under.blur),
            refraction: self.refraction.or(under.refraction),
            bevel_depth: self.bevel_depth.or(under.bevel_depth),
            bevel_profile: self.bevel_profile.or(under.bevel_profile),
            dispersion: self.dispersion.or(under.dispersion),
            saturation: self.saturation.or(under.saturation),
            rim_intensity: self.rim_intensity.or(under.rim_intensity),
            rim_width: self.rim_width.or(under.rim_width),
            caustic_shadow: self.caustic_shadow.or(under.caustic_shadow),
            finish: self.finish.or(under.finish),
            light_mode: self.light_mode.or(under.light_mode),
        }
    }

    /// How far the colors of light are taken apart, as what draws the glass counts it: 0 to 0.45.
    #[must_use]
    pub fn dispersion_share(&self) -> Option<f32> {
        self.dispersion.map(|hundredths| f32::from(hundredths) / 100.)
    }

    /// How strong the colors behind it are, where 1 is as they are.
    #[must_use]
    pub fn saturation_times(&self) -> Option<f32> {
        self.saturation.map(|percent| f32::from(percent) / 100.)
    }

    /// How bright its rim is, where 1 is Glint's own.
    #[must_use]
    pub fn rim_times(&self) -> Option<f32> {
        self.rim_intensity.map(|percent| f32::from(percent) / 100.)
    }

    /// How wide the light on its rim is, in pixels.
    #[must_use]
    pub fn rim_px(&self) -> Option<f32> {
        self.rim_width.map(|tenths| f32::from(tenths) / 10.)
    }

    /// How much of its light falls into its shadow, 0 to 1.
    #[must_use]
    pub fn caustic_share(&self) -> Option<f32> {
        self.caustic_shadow.map(|percent| f32::from(percent) / 100.)
    }
}

/// A part of the window that can be of a material of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Pane {
    /// The sheet the files are on.
    Sheet,
    /// The sidebar.
    Sidebar,
    /// The toolbar.
    Toolbar,
    /// What floats: menus and dialogs.
    Floating,
    /// Rows and tiles that are cards.
    Cards,
    /// The address and the other fields.
    Fields,
    /// The head over the files.
    Head,
}

/// The materials of the window's parts, where one isn't what all glass is of.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize)]
pub struct Materials {
    /// The sheet the files are on.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sheet: Option<MaterialSpec>,
    /// The sidebar.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sidebar: Option<MaterialSpec>,
    /// The toolbar.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub toolbar: Option<MaterialSpec>,
    /// What floats: menus and dialogs.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub floating: Option<MaterialSpec>,
    /// Rows and tiles that are cards.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cards: Option<MaterialSpec>,
    /// The address and the other fields.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fields: Option<MaterialSpec>,
    /// The head over the files.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub head: Option<MaterialSpec>,
}

/// A material that says something, or none.
///
/// # Errors
/// Where `raw` is something that no material reads from.
fn said(raw: Value) -> Result<Option<MaterialSpec>, serde_json::Error> {
    let spec: MaterialSpec = serde_json::from_value(raw)?;
    Ok((!spec.is_empty()).then_some(spec))
}

lenient_deserialize!(Materials {
    "sheet" => sheet with said,
    "sidebar" => sidebar with said,
    "toolbar" => toolbar with said,
    "floating" => floating with said,
    "cards" => cards with said,
    "fields" => fields with said,
    "head" => head with said,
});

impl Materials {
    /// Whether no part has one of its own.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// The material of `pane`: its own over `all`, what all glass of the window is of.
    #[must_use]
    pub fn of(&self, pane: Pane, all: MaterialSpec) -> MaterialSpec {
        let own = match pane {
            Pane::Sheet => self.sheet,
            Pane::Sidebar => self.sidebar,
            Pane::Toolbar => self.toolbar,
            Pane::Floating => self.floating,
            Pane::Cards => self.cards,
            Pane::Fields => self.fields,
            Pane::Head => self.head,
        };
        own.map_or(all, |own| own.over(all))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_material_is_read_number_by_number_and_kept_to_its_limits() {
        let json = r#"{"blur":90,"refraction":-70,"bevelDepth":12,"bevelProfile":"doubleRidge","dispersion":80,
            "saturation":140,"rimIntensity":250,"rimWidth":1,"causticShadow":40,"finish":"linen","lightMode":"pointer",
            "glitter":true}"#;
        let read: MaterialSpec = serde_json::from_str(json).unwrap();
        assert_eq!(
            (read.blur, read.refraction, read.bevel_depth, read.dispersion),
            (Some(48), Some(-40), Some(12), Some(45))
        );
        assert_eq!(
            (read.saturation, read.rim_intensity, read.rim_width),
            (Some(140), Some(200), Some(5))
        );
        assert_eq!(read.bevel_profile, Some(BevelProfile::DoubleRidge));
        assert_eq!(
            (read.finish, read.light_mode),
            (Some(Finish::Linen), Some(LightMode::Pointer))
        );
        let written = serde_json::to_string(&read).unwrap();
        assert_eq!(serde_json::from_str::<MaterialSpec>(&written).unwrap(), read);
        assert!((read.dispersion_share().unwrap() - 0.45).abs() < 1e-6);
        assert!((read.rim_px().unwrap() - 0.5).abs() < 1e-6);
        assert!((read.saturation_times().unwrap() - 1.4).abs() < 1e-6);
        assert!((read.rim_times().unwrap() - 2.).abs() < 1e-6);
        assert!((read.caustic_share().unwrap() - 0.4).abs() < 1e-6);
    }

    #[test]
    fn what_does_not_read_costs_its_own_number_and_nothing_else() {
        let read: MaterialSpec =
            serde_json::from_str(r#"{"blur":"much","finish":"velvet","bevelDepth":7.5,"refraction":9}"#).unwrap();
        assert_eq!(
            read,
            MaterialSpec {
                refraction: Some(9),
                ..MaterialSpec::default()
            }
        );
        assert!(MaterialSpec::default().is_empty() && !read.is_empty());
        assert_eq!(serde_json::to_string(&MaterialSpec::default()).unwrap(), "{}");
    }

    #[test]
    fn a_part_has_its_own_material_over_the_one_of_all_glass() {
        let all = MaterialSpec {
            blur: Some(20),
            finish: Some(Finish::FrostedCrystal),
            ..MaterialSpec::default()
        };
        let json =
            r#"{"cards":{"finish":"paperFiber","blur":0},"toolbar":{"finish":"brushedMetal"},"head":{},"roof":{}}"#;
        let own: Materials = serde_json::from_str(json).unwrap();
        assert_eq!(own.head, None, "one that says nothing is none");
        let cards = own.of(Pane::Cards, all);
        assert_eq!((cards.blur, cards.finish), (Some(0), Some(Finish::PaperFiber)));
        let bar = own.of(Pane::Toolbar, all);
        assert_eq!((bar.blur, bar.finish), (Some(20), Some(Finish::BrushedMetal)));
        assert_eq!(own.of(Pane::Floating, all), all);
        assert_eq!(
            serde_json::to_string(&own).unwrap(),
            r#"{"toolbar":{"finish":"brushedMetal"},"cards":{"blur":0,"finish":"paperFiber"}}"#
        );
        assert!(Materials::default().is_empty() && !own.is_empty());
    }
}
