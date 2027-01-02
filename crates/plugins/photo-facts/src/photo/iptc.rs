//! IPTC: what agencies wrote into their photos before there was XMP. Many programs still write both.

use super::bytes::{number_at, part};
use super::source::Source;
use super::texts::text_of;
use glint_num::usize_from_u64;
use glint_plugin::fault::Done;
use std::borrow::Cow;

/// Something that IPTC says.
pub struct Dataset {
    /// The number that it has.
    pub number: u8,
    /// What XMP calls the same.
    pub name: Cow<'static, str>,
    /// What it says.
    pub text: String,
    /// Where it stands in the file.
    pub at: u64,
    /// How many bytes it has.
    pub length: u64,
}

/// The name that XMP has for what IPTC has a number for. A day and its time are two there, and one in XMP.
const fn name_of(number: u8) -> Option<&'static str> {
    Some(match number {
        5 => "dc:title",
        7 => "EditStatus",
        10 => "photoshop:Urgency",
        15 => "photoshop:Category",
        20 => "photoshop:SupplementalCategories",
        25 => "dc:subject",
        26 => "Iptc4xmpExt:LocationCode",
        27 => "Iptc4xmpExt:LocationName",
        40 => "photoshop:Instructions",
        55 | 60 => "photoshop:DateCreated",
        62 | 63 => "exif:DateTimeDigitized",
        65 => "xmp:CreatorTool",
        80 => "dc:creator",
        85 => "photoshop:AuthorsPosition",
        90 => "photoshop:City",
        92 => "Iptc4xmpCore:Location",
        95 => "photoshop:State",
        100 => "Iptc4xmpCore:CountryCode",
        101 => "photoshop:Country",
        103 => "photoshop:TransmissionReference",
        105 => "photoshop:Headline",
        110 => "photoshop:Credit",
        115 => "photoshop:Source",
        116 => "dc:rights",
        118 => "Contact",
        120 => "dc:description",
        122 => "photoshop:CaptionWriter",
        _ => return None,
    })
}

/// The most of it that is read.
const MOST: u64 = 1 << 20;

/// The number that Photoshop has for IPTC among the blocks of its own.
const IPTC_BLOCK: [u8; 2] = [0x04, 0x04];

/// All that stands in a piece of IPTC.
pub fn datasets_in(source: &Source) -> Done<Vec<Dataset>> {
    let bytes = source.read(0, MOST)?;
    let (mut found, mut at) = (Vec::new(), 0);
    // Each has five bytes before its value: a sign, the kind of record, the number, and the length.
    while bytes.get(at) == Some(&0x1c) {
        let length = usize_from_u64(number_at(&bytes, at + 3, 2, false));
        let value = part(&bytes, at + 5, at + 5 + length);
        // The first record is only about how the texts are written.
        if let Some([2, number]) = bytes.get(at + 1..at + 3) {
            let text = text_of(value);
            if !text.is_empty() {
                let name = name_of(*number).map_or_else(|| Cow::Owned(format!("IPTC {number}")), Cow::Borrowed);
                found.push(Dataset {
                    number: *number,
                    name,
                    text,
                    at: source.start + at as u64 + 5,
                    length: value.len() as u64,
                });
            }
        }
        at += 5 + length;
    }
    Ok(found)
}

/// What Photoshop writes, in blocks with a number each: IPTC is in one of them, and all others are for itself.
#[derive(Default)]
pub struct Blocks {
    /// Those with IPTC.
    pub iptc: Vec<Source>,
    /// How many bytes all others have.
    pub others: u64,
}

/// Takes them apart.
pub fn in_photoshop(source: &Source) -> Done<Blocks> {
    let (mut blocks, mut at) = (Blocks::default(), 0);
    while source.read(at, 4)? == b"8BIM" {
        let head = source.read(at + 4, 3)?;
        // The name and the value begin at even places.
        let named = u64::from(head.get(2).copied().unwrap_or(0));
        let size_at = at + 6 + ((named + 2) & !1);
        let size = number_at(&source.read(size_at, 4)?, 0, 4, false);
        let own = source.part(size_at + 4, size);
        if head.starts_with(&IPTC_BLOCK) {
            blocks.iptc.push(own);
        } else {
            blocks.others += own.size;
        }
        at = size_at + 4 + size.div_ceil(2) * 2;
    }
    Ok(blocks)
}
