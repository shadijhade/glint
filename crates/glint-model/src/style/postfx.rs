//! What is done to the picture of the whole window once it is drawn: the glass of an old screen, the dots of print, a
//! few colors in place of many, light round what is bright. Each is there or not, with a few numbers of its own, and
//! nothing of it moves a thing in the window: what is clicked is where it looks to be.

use super::{Ink, choice};
use crate::english;
use crate::store::lenient_deserialize;
use crate::wallpaper::Percent;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

/// The glass of an old screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
pub struct Crt {
    /// How plain the lines across it are.
    pub scanlines: Percent,
    /// How plain the three colors of each of its dots are.
    pub mask: Percent,
    /// How far its corners are darkened and bent back. Only what is seen bends: a click lands where it looks to.
    pub curvature: Percent,
    /// How much light there is round what is bright on it.
    pub bloom: Percent,
}

impl Default for Crt {
    fn default() -> Self {
        Self {
            scanlines: Percent::new(50),
            mask: Percent::new(30),
            curvature: Percent::NONE,
            bloom: Percent::new(20),
        }
    }
}

lenient_deserialize!(Crt {
    "scanlines" => scanlines,
    "mask" => mask,
    "curvature" => curvature,
    "bloom" => bloom,
});

choice! {
    /// What a print is made of.
    PrintKind {
        /// Dots that are larger where it is darker, as in a newspaper.
        Halftone "halftone" english!("Newspaper dots"),
        /// Two inks that don't quite lie on each other, as from a copier of the eighties.
        Risograph "risograph" english!("Two inks"),
    } default Halftone
}

/// The window as something printed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
pub struct Print {
    /// What it is made of.
    pub kind: PrintKind,
    /// The way its rows of dots go, in degrees: none to 179.
    pub angle: u8,
    /// How fine its dots are.
    pub frequency: Percent,
    /// Whether one ink lies a pixel beside the other.
    pub offset: bool,
}

impl Default for Print {
    fn default() -> Self {
        Self {
            kind: PrintKind::default(),
            angle: 45,
            frequency: Percent::new(50),
            offset: false,
        }
    }
}

lenient_deserialize!(Print {
    "kind" => kind,
    "angle" => angle with |raw: Value| raw.as_u64().map(|angle| u8::try_from(angle % 180).unwrap_or_default()).ok_or(()),
    "frequency" => frequency,
    "offset" => offset,
});

choice! {
    /// How the few colors are strewn that stand for many.
    DitherKind {
        /// In a pattern of four by four, which is seen.
        Bayer4 "bayer4" english!("Coarse pattern"),
        /// In one of eight by eight.
        Bayer8 "bayer8" english!("Fine pattern"),
        /// As evenly as sand, without a pattern.
        BlueNoise "bluenoise" english!("Without a pattern"),
    } default Bayer4
}

/// The window in a few colors, as early screens had it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
pub struct Dither {
    /// How the colors are strewn.
    pub kind: DitherKind,
    /// How many shades there are of each of red, green and blue: two to eight.
    pub levels: u8,
}

impl Dither {
    /// The fewest shades of a color, and the most.
    pub const LEVELS: std::ops::RangeInclusive<u8> = 2..=8;
}

impl Default for Dither {
    fn default() -> Self {
        Self {
            kind: DitherKind::default(),
            levels: 2,
        }
    }
}

lenient_deserialize!(Dither {
    "kind" => kind,
    "levels" => levels with |raw: Value| {
        let (least, most) = (u64::from(*Dither::LEVELS.start()), u64::from(*Dither::LEVELS.end()));
        raw.as_u64().map(|levels| u8::try_from(levels.clamp(least, most)).unwrap_or(2)).ok_or(())
    },
});

/// Light round what is bright.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
pub struct Bloom {
    /// How much of it there is.
    pub strength: Percent,
    /// How bright something has to be to have it.
    pub threshold: Percent,
}

impl Default for Bloom {
    fn default() -> Self {
        Self {
            strength: Percent::new(40),
            threshold: Percent::new(70),
        }
    }
}

lenient_deserialize!(Bloom {
    "strength" => strength,
    "threshold" => threshold,
});

/// Something that lies over the whole window, as strong as it says and in a color.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
pub struct Wash {
    /// How much of it there is.
    pub strength: Percent,
    /// What color it has. Black, or what suits it, while none is chosen.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tint: Option<Ink>,
}

impl Default for Wash {
    fn default() -> Self {
        Self {
            strength: Percent::new(50),
            tint: None,
        }
    }
}

lenient_deserialize!(Wash {
    "strength" => strength,
    "tint" => tint,
});

/// What is done to the picture of the whole window. Nothing, to begin with.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize)]
pub struct PostFx {
    /// The glass of an old screen.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub crt: Option<Crt>,
    /// The dots of print.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub print: Option<Print>,
    /// A few colors in place of many.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dither: Option<Dither>,
    /// Light round what is bright.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bloom: Option<Bloom>,
    /// The grain of film, as strong as it says: in place of the one that [`super::Film::Grain`] has.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grain: Option<Wash>,
    /// Darker corners, as dark as it says: in place of what [`super::Film::Vignette`] has.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vignette: Option<Wash>,
}

/// One of them as a file says it: with its numbers, or `true` for it as it comes.
///
/// # Errors
/// Where it says anything else: that is not it.
fn part<T: serde::de::DeserializeOwned + Default>(raw: Value) -> Result<Option<T>, ()> {
    match raw {
        Value::Object(_) => serde_json::from_value(raw).map(Some).map_err(|_| ()),
        Value::Bool(true) => Ok(Some(T::default())),
        _ => Err(()),
    }
}

lenient_deserialize!(PostFx {
    "crt" => crt with part,
    "print" => print with part,
    "dither" => dither with part,
    "bloom" => bloom with part,
    "grain" => grain with part,
    "vignette" => vignette with part,
});

impl PostFx {
    /// Whether nothing is done.
    #[must_use]
    pub fn is_none(&self) -> bool {
        *self == Self::default()
    }

    /// Whether it needs the picture of the window drawn once more: all but the grain and the corners, which lie on it.
    #[must_use]
    pub const fn redraws(&self) -> bool {
        self.crt.is_some() || self.print.is_some() || self.dither.is_some() || self.bloom.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn each_is_there_with_what_it_says_and_the_rest_as_it_comes() {
        let said = json!({
            "crt": {"scanlines": 80, "curvature": 300},
            "print": {"kind": "risograph", "angle": 200, "offset": true},
            "dither": {"kind": "bluenoise", "levels": 40},
            "bloom": true,
            "grain": {"strength": 25, "tint": "accent"},
            "vignette": {"tint": "#102030"},
            "sparkle": {"strength": 9}
        });
        let read: PostFx = serde_json::from_value(said).unwrap();
        let crt = read.crt.unwrap();
        // A number that is none of a hundred is not read, and so it is what it comes as.
        assert_eq!((crt.scanlines.get(), crt.mask.get(), crt.curvature.get()), (80, 30, 0));
        let print = read.print.unwrap();
        assert_eq!(
            (print.kind, print.angle, print.offset),
            (PrintKind::Risograph, 20, true)
        );
        assert_eq!(
            read.dither,
            Some(Dither {
                kind: DitherKind::BlueNoise,
                levels: 8
            })
        );
        assert_eq!(read.bloom, Some(Bloom::default()));
        assert_eq!(read.grain.unwrap().strength.get(), 25);
        assert_eq!(read.vignette.unwrap().tint, Ink::parse("#102030"));
        assert!(read.redraws() && !read.is_none());
        let written = serde_json::to_value(read).unwrap();
        assert_eq!(serde_json::from_value::<PostFx>(written).unwrap(), read);
    }

    #[test]
    fn nothing_is_done_until_a_theme_says_so() {
        let none = PostFx::default();
        assert!(none.is_none() && !none.redraws());
        assert_eq!(serde_json::to_string(&none).unwrap(), "{}");
        let grain: PostFx = serde_json::from_value(json!({"grain": {"strength": 60}, "dither": "strong"})).unwrap();
        assert!(
            !grain.is_none() && !grain.redraws(),
            "grain lies on the picture as it is"
        );
        assert_eq!(grain.dither, None, "what does not read is not there");
        assert_eq!(serde_json::to_string(&grain).unwrap(), r#"{"grain":{"strength":60}}"#);
    }
}
