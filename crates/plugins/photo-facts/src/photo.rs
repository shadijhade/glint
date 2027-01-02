//! A photo of any of the formats, and what is asked of all of them in the same way. All of it is done apart from the plugin's own
//! thread, which only reads the file for it.

pub mod answers;
pub mod boxes;
pub mod bytes;
pub mod camera;
pub mod changes;
pub mod cr3;
pub mod directories;
pub mod edit;
pub mod erase;
pub mod exif;
pub mod found;
pub mod heic;
pub mod iptc;
pub mod items;
pub mod jpeg;
pub mod place;
pub mod png;
pub mod profile;
pub mod raf;
pub mod small_exif;
pub mod source;
pub mod summary;
pub mod texts;
pub mod tiff;
pub mod webp;
pub mod when;
pub mod xmp;

use self::directories::{directory_at, number_in};
use self::exif::{Exif, exif_text, main, place_in, shot};
use self::found::{Found, Look, Said};
use self::iptc::{Dataset, datasets_in};
use self::source::Source;
use glint_plugin::fault::Done;
use glint_plugin::files::Item;
use std::ops::Deref;

/// A file that is a photo.
pub struct Photo {
    /// The file.
    pub item: Item,
    /// What is in it.
    pub source: Source,
    found: Found,
}

impl Deref for Photo {
    type Target = Found;

    fn deref(&self) -> &Found {
        &self.found
    }
}

/// Reads what a file says of itself. There is nothing when it isn't a photo of one of these formats. When it `is_quick`, it looks
/// only at what stands before the picture.
pub fn photo_in(item: &Item, is_quick: bool) -> Done<Option<Photo>> {
    let source = Source::of(item);
    // Each finds out by the first bytes whether a file is for it. What a file is called says little: many a .png is a JPEG.
    let readers: [&dyn Fn() -> Done<Option<Found>>; 7] = [
        &|| jpeg::read_jpeg(&source, is_quick),
        &|| png::read_png(&source, is_quick),
        &|| webp::read_webp(&source),
        &|| cr3::read_cr3(&source),
        &|| heic::read_heic(&source),
        &|| raf::read_raf(&source, is_quick),
        &|| tiff::read_tiff(&source, is_quick),
    ];
    for read in readers {
        if let Some(found) = read()? {
            return Ok(Some(Photo {
                item: item.clone(),
                source: source.clone(),
                found,
            }));
        }
    }
    Ok(None)
}

/// Gives `each` what the photo itself says, and then what the others say that are in the same file, until it has enough.
pub fn all_said(photo: &Found, each: &mut dyn FnMut(&Said) -> Done<bool>) -> Done {
    if each(&photo.said)? {
        photo.format_of_file.others(each)?;
    }
    Ok(())
}

/// All that XMP says.
pub fn properties_of(said: &Said) -> Done<Vec<xmp::Said>> {
    let mut properties = Vec::new();
    for own in &said.xmp {
        properties.extend(xmp::properties_in(own)?);
    }
    Ok(properties)
}

/// All that IPTC says.
pub fn datasets_of(said: &Said) -> Done<Vec<Dataset>> {
    let mut datasets = Vec::new();
    for own in &said.iptc {
        datasets.extend(datasets_in(own)?);
    }
    Ok(datasets)
}

/// What has to stay so that the photo looks as it does.
pub fn look_of(photo: &Found) -> Done<Look> {
    let exif = photo.said.exif.first();
    let orientation = number_in(exif.and_then(|exif| exif.main.as_ref()), main::ORIENTATION)?;
    let is_adobe_rgb = match exif {
        Some(exif) if photo.profile.is_empty() => is_adobe_rgb(exif)?,
        _ => false,
    };
    Ok(Look {
        orientation: orientation.filter(|way| (1.0..=8.0).contains(way)).unwrap_or(1.0),
        is_adobe_rgb,
    })
}

/// The colors of a camera that is set to Adobe RGB. EXIF has no number for them, so another directory says it.
fn is_adobe_rgb(exif: &Exif) -> Done<bool> {
    let Some(own) = &exif.shot else { return Ok(false) };
    let other = directory_at(&own.block, place_in(Some(own), shot::INTEROPERABILITY)?)?;
    Ok(exif_text(other.as_ref(), 1)? == "R03")
}
