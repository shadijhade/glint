//! TIFF, and the raw files that are one inside: those of Adobe, Canon (CR2), Nikon, Olympus, Panasonic, Pentax and Sony.

use super::directories::{
    Block, Directory, HEAD, block_in, bytes_in, directories_from, directory_at, first_numbers_in, number_in, numbers_in,
};
use super::edit::{Edit, Needed, Span, damaged};
use super::erase::{erased, without};
use super::exif::{Exif, exif_in, main, place_in, shot};
use super::found::{Format, Found, Look, RAW, Said, Size};
use super::iptc::in_photoshop;
use super::jpeg::read_jpeg;
use super::source::Source;
use glint_num::saturating_u64;
use glint_plugin::fault::Done;
use glint_plugin::js;
use std::ops::RangeInclusive;

/// What stands for the colors when the pixels are those of a camera's sensor, or almost.
const SENSOR_COLORS: [u16; 2] = [32803, 34892];

/// What Panasonic's raw files say in numbers of their own: where the picture is on the sensor, and a photo for a quick look.
mod panasonic {
    pub(super) const TOP: u16 = 4;
    pub(super) const LEFT: u16 = 5;
    pub(super) const BOTTOM: u16 = 6;
    pub(super) const RIGHT: u16 = 7;
    pub(super) const PHOTO: u16 = 0x2e;
}

/// What says where the pixels are, and how many bytes they have: in strips, in tiles, or as one JPEG.
const PIXELS: [(u16, u16); 3] = [(273, 279), (324, 325), (513, 514)];

/// What Windows adds to a directory so that there is room for more in it later.
const ROOM: u16 = 0xea1c;

/// The most colors that are read as ICC.
const MOST_PROFILE: u64 = 4 << 20;

/// The most pieces of pictures that are looked at. A file can say of the same ones again and again.
const MOST_PIECES: usize = 16 << 20;

/// The entries that a picture needs: how it is packed, what its colors are, how large it is printed, where others are, the layers
/// that Photoshop has in it, and what LERC needs to unpack it.
const NEEDED: [RangeInclusive<u16>; 8] = [
    254..=266,
    273..=284,
    288..=301,
    317..=347,
    512..=532,
    34675..=34675,
    37724..=37724,
    50674..=50674,
];

fn is_needed(tag: u16) -> bool {
    NEEDED.iter().any(|tags| tags.contains(&tag))
}

struct Tiff {
    block: Block,
    exif: Vec<Exif>,
    /// A photo for a quick look.
    photo: Option<Source>,
}

/// Reads a TIFF or a raw file, if it is one.
pub fn read_tiff(source: &Source, is_quick: bool) -> Done<Option<Found>> {
    let Some(block) = block_in(source)? else {
        return Ok(None);
    };
    let Some(exif) = exif_in(source)? else { return Ok(None) };
    let Some(first) = &exif.main else { return Ok(None) };
    let first = first.clone();
    let directories = [vec![first.clone()], below_of(&first)?].concat();
    let is_raw = is_raw_in(&block, &directories)?;
    // Each page can say something of its own.
    let pages = if is_quick {
        vec![first.clone()]
    } else {
        directories_from(&block, block.first)?
    };
    let size = if is_raw {
        raw_size(&exif, &directories)?
    } else {
        size_of(&first)?
    };
    let all = [vec![exif], exif_of_others(&block, pages.get(1..).unwrap_or_default())?].concat();
    let own = |tag: u16| {
        let found = pages.iter().filter_map(move |page| page.entries.get(&tag));
        found.map(|entry| source.part(entry.at, entry.length))
    };
    let (mut iptc, mut unread): (Vec<Source>, u64) = (own(main::IPTC).collect(), 0);
    for own in own(main::PHOTOSHOP) {
        let blocks = in_photoshop(&own)?;
        iptc.extend(blocks.iptc);
        unread += blocks.others;
    }
    Ok(Some(Found {
        format: if is_raw { RAW } else { "TIFF" },
        size,
        said: Said {
            exif: all.clone(),
            xmp: own(main::XMP).collect(),
            iptc,
            created: None,
        },
        is_on_its_side: None,
        profile: bytes_in(Some(&first), main::PROFILE, MOST_PROFILE)?,
        changed: None,
        texts: Vec::new(),
        unread,
        format_of_file: Box::new(Tiff {
            photo: own(panasonic::PHOTO).next(),
            block,
            exif: all,
        }),
    }))
}

/// All directories of a file: its pages, and what is below each.
fn all_in(block: &Block) -> Done<Vec<Directory>> {
    let mut found = Vec::new();
    for page in directories_from(block, block.first)? {
        let below = below_of(&page)?;
        found.push(page);
        found.extend(below);
    }
    Ok(found)
}

/// The directories of other pictures that one has, as the raw one below a small one.
fn below_of(directory: &Directory) -> Done<Vec<Directory>> {
    let mut found = Vec::new();
    for at in numbers_in(Some(directory), main::OTHERS)? {
        found.extend(directories_from(&directory.block, saturating_u64(at))?);
    }
    Ok(found)
}

/// What the pages behind the first one say in EXIF. Some programs that put files together say a wrong place for it, and what
/// stands there can be the picture. So a directory counts only when it has the right numbers and hits nothing else.
fn exif_of_others(block: &Block, pages: &[Directory]) -> Done<Vec<Exif>> {
    let has_own = |page: &Directory| page.entries.contains_key(&main::SHOT) || page.entries.contains_key(&main::PLACE);
    let needed = if pages.iter().any(has_own) {
        let all = all_in(block)?;
        let mut needed = needed_by(&all)?;
        needed.extend(all.iter().map(|own| Span {
            at: own.at,
            length: own.length,
        }));
        needed.push(Span { at: 0, length: HEAD });
        Some(Needed::of(needed))
    } else {
        None
    };
    let below = |page: &Directory, tag: u16, tags: RangeInclusive<u16>| match &needed {
        Some(needed) => below_page(block, page, tag, &tags, needed),
        None => Ok(None),
    };
    let exif = pages.iter().map(|page| {
        Ok(Exif {
            shot: below(page, main::SHOT, 0x8000..=0xffff)?,
            place: below(page, main::PLACE, 0..=31)?,
            main: Some(page.clone()),
            small: None,
        })
    });
    exif.collect()
}

/// The directory that a page has below it, if its numbers are these.
fn below_page(
    block: &Block,
    page: &Directory,
    tag: u16,
    tags: &RangeInclusive<u16>,
    needed: &Needed,
) -> Done<Option<Directory>> {
    let at = place_in(Some(page), tag)?;
    // Pillow leaves the header of each file that becomes a page, and there the place counts from that.
    let header = match page.at.checked_sub(HEAD) {
        Some(header) => block_in(&block.source.from(header))?.filter(|own| own.first == HEAD),
        None => None,
    };
    for block in header.iter().chain([block]) {
        let Some(directory) = directory_at(block, at)? else {
            continue;
        };
        let mut own = directory.entries.keys().filter(|tag| **tag != ROOM).peekable();
        let is_right = own.peek().is_some() && own.all(|tag| tags.contains(tag));
        if is_right && !erased(Some(&directory)).iter().any(|edit| needed.is_hit(edit)) {
            return Ok(Some(directory));
        }
    }
    Ok(None)
}

fn is_raw_in(block: &Block, directories: &[Directory]) -> Done<bool> {
    // Canon has its own sign there, and Olympus and Panasonic have another number than 42.
    let head = block.source.read(0, 10)?;
    let is_tiff = head.starts_with(b"II*\0") || head.starts_with(b"MM\0*");
    let is_dng = directories
        .first()
        .is_some_and(|first| first.entries.contains_key(&main::DNG_VERSION));
    if !is_tiff || head.ends_with(b"CR") || is_dng {
        return Ok(true);
    }
    for directory in directories {
        let colors = number_in(Some(directory), main::COLORS)?;
        if colors.is_some_and(|colors| {
            SENSOR_COLORS
                .iter()
                .any(|own| f64::from(*own).to_bits() == colors.to_bits())
        }) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The size that two numbers say, if both are there and neither is 0.
fn sized(width: Option<f64>, height: Option<f64>) -> Option<Size> {
    let side = |side: Option<f64>| side.filter(|side| *side != 0.0 && !side.is_nan());
    Some(Size {
        width: side(width)?,
        height: side(height)?,
    })
}

/// The size of what a camera makes of a raw picture, or else that of the largest one in the file.
pub fn raw_size(exif: &Exif, directories: &[Directory]) -> Done<Option<Size>> {
    let in_shot = |tag| number_in(exif.shot.as_ref(), tag);
    if let Some(size) = sized(in_shot(shot::WIDTH)?, in_shot(shot::HEIGHT)?) {
        return Ok(Some(size));
    }
    let on_sensor = |tag| number_in(exif.main.as_ref(), tag);
    let (bottom, right) = (on_sensor(panasonic::BOTTOM)?, on_sensor(panasonic::RIGHT)?);
    if let Some(Size { width, height }) = sized(right, bottom) {
        let (top, left) = (on_sensor(panasonic::TOP)?, on_sensor(panasonic::LEFT)?);
        return Ok(Some(Size {
            width: width - left.unwrap_or(0.0),
            height: height - top.unwrap_or(0.0),
        }));
    }
    let mut best: Option<Size> = None;
    for directory in directories {
        let size = size_of(directory)?;
        if size.is_some_and(|size| size.width > best.map_or(0.0, |best| best.width)) {
            best = size;
        }
    }
    Ok(best)
}

fn size_of(directory: &Directory) -> Done<Option<Size>> {
    // In a DNG, there are some pixels around what is to be seen.
    let cropped = first_numbers_in(Some(directory), main::CROPPED, 2)?;
    let size = if cropped.is_empty() {
        let side = |tag| number_in(Some(directory), tag);
        sized(side(main::WIDTH)?, side(main::HEIGHT)?)
    } else {
        sized(cropped.first().copied(), cropped.get(1).copied())
    };
    Ok(size.map(|size| Size {
        width: js::round(size.width),
        height: js::round(size.height),
    }))
}

/// Where the pixels of these pages are, and the longer values that say how they are packed.
fn needed_by(pages: &[Directory]) -> Done<Vec<Span>> {
    let mut found = Vec::new();
    for page in pages {
        let values = page
            .entries
            .iter()
            .filter(|(tag, entry)| is_needed(**tag) && entry.length > 4);
        found.extend(values.map(|(_, entry)| Span {
            at: entry.at,
            length: entry.length,
        }));
        for (places, lengths) in PIXELS {
            let all = first_numbers_in(Some(page), places, u64::MAX)?;
            let sizes = first_numbers_in(Some(page), lengths, u64::MAX)?;
            let sizes = sizes.into_iter().chain(std::iter::repeat(0.0));
            found.extend(all.into_iter().zip(sizes).map(|(at, length)| Span {
                at: saturating_u64(at),
                length: saturating_u64(length),
            }));
        }
        if found.len() > MOST_PIECES {
            return Err(damaged());
        }
    }
    Ok(found)
}

impl Format for Tiff {
    fn others(&self, each: &mut dyn FnMut(&Said) -> Done<bool>) -> Done {
        if let Some(photo) = &self.photo
            && let Some(found) = read_jpeg(photo, true)?
        {
            each(&found.said)?;
        }
        Ok(())
    }

    /// Leaves in each page only what its picture needs.
    fn bare(&self, _look: &Look) -> Done<Vec<Edit>> {
        let mut edits = Vec::new();
        for Exif { shot, place, .. } in &self.exif {
            edits.extend(erased(shot.as_ref()));
            edits.extend(erased(place.as_ref()));
        }
        for page in all_in(&self.block)? {
            edits.extend(without(&page, |tag| !is_needed(tag))?);
        }
        Ok(edits)
    }

    fn sealed(&self, edits: Vec<Edit>) -> Done<Vec<Edit>> {
        Needed::of(needed_by(&all_in(&self.block)?)?).beside(edits)
    }
}
