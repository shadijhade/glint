//! What the readers of all formats give: where in the file the things stand that a photo says of itself.

use super::edit::Edit;
use super::exif::Exif;
use super::source::Source;
use glint_num::nearest_f64;
use glint_plugin::fault::Done;

/// How large a picture is. A directory can say it in any kind of number.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Size {
    /// From its left to its right.
    pub width: f64,
    /// From its top to its bottom.
    pub height: f64,
}

impl Size {
    /// As a format with whole numbers says it.
    #[must_use]
    pub fn of(width: u64, height: u64) -> Self {
        Self {
            width: nearest_f64(width),
            height: nearest_f64(height),
        }
    }
}

/// What has to stay of what a photo says, so that it looks as it did.
#[derive(Clone, Copy, Debug)]
pub struct Look {
    /// From 1 to 8, as EXIF counts them. 1 is upright. In a damaged file it can lie between two of them.
    pub orientation: f64,
    /// Whether its colors are those of Adobe RGB, and only EXIF says so.
    pub is_adobe_rgb: bool,
}

/// What a photo says of itself.
#[derive(Default)]
pub struct Said {
    /// What cameras write. When there is more than one, the first is that of the photo itself.
    pub exif: Vec<Exif>,
    /// Where the two others stand, which programs write.
    pub xmp: Vec<Source>,
    /// See there.
    pub iptc: Vec<Source>,
    /// Where the time stands that the format itself has a place for. Windows takes the date of a PNG from there.
    pub created: Option<Source>,
}

/// What a raw file is called, whatever camera wrote it.
pub const RAW: &str = "Raw";

/// A photo as a reader has found it.
pub struct Found {
    /// What it says.
    pub said: Said,
    /// What the format is called.
    pub format: &'static str,
    /// How large the picture is as it is stored. It can lie on its side there.
    pub size: Option<Size>,
    /// Whether the format itself says that it lies on its side, as HEIC does. Then nobody looks at EXIF for that.
    pub is_on_its_side: Option<bool>,
    /// What the colors are exactly (ICC). It is empty when the file doesn't say that.
    pub profile: Vec<u8>,
    /// When the picture was changed, in milliseconds since 1970, if the format itself has a place for that.
    pub changed: Option<f64>,
    /// Texts that the format itself has a place for, with their names.
    pub texts: Vec<(String, String)>,
    /// How many bytes there are that can't be read here: what programs keep for themselves or have packed, and what a damaged
    /// place hides.
    pub unread: u64,
    /// What else is done with such a file.
    pub format_of_file: Box<dyn Format>,
}

/// What is done with a file in the way of its format.
pub trait Format {
    /// Gives `each` of the others in the same file, such as a preview or a picture behind the picture, until it has enough.
    fn others(&self, _each: &mut dyn FnMut(&Said) -> Done<bool>) -> Done {
        Ok(())
    }

    /// What else is in the file behind the picture: phones hide a video there. There can be nothing in it.
    fn behind(&self) -> Done<Option<Source>> {
        Ok(None)
    }

    /// What has to change so that nothing is left but the picture and its `look`. Of a raw file, more than that is needed, and so
    /// nobody asks for one.
    fn bare(&self, _look: &Look) -> Done<Vec<Edit>> {
        Ok(Vec::new())
    }

    /// Adds to changes inside of the parts what else has to be right in the file then.
    fn sealed(&self, edits: Vec<Edit>) -> Done<Vec<Edit>> {
        Ok(edits)
    }
}

/// A file of which nothing more is asked than what it says.
pub struct Plain;

impl Format for Plain {}
