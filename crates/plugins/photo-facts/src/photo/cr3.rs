//! CR3, the raw files of Canon's newer cameras. They are made of boxes, and each directory of EXIF has one of its own.

use super::boxes::{Name, box_in, boxes_in};
use super::directories::{Directory, block_in, directory_at};
use super::exif::Exif;
use super::found::{Found, Plain, RAW, Said};
use super::source::Source;
use super::tiff::raw_size;
use glint_plugin::fault::Done;

/// What stands at the beginning of the boxes that Canon and Adobe have defined for themselves.
const CANON: [u8; 16] = [
    0x85, 0xc0, 0xb6, 0x87, 0x82, 0x0f, 0x11, 0xe0, 0x81, 0x11, 0xf4, 0xce, 0x46, 0x2b, 0x6a, 0x48,
];
const ADOBE: [u8; 16] = [
    0xbe, 0x7a, 0xcf, 0xcb, 0x97, 0xa9, 0x42, 0xe8, 0x9c, 0x71, 0x99, 0x94, 0x91, 0xe3, 0xaf, 0xac,
];

/// Reads a CR3, if it is one.
pub fn read_cr3(source: &Source) -> Done<Option<Found>> {
    let is_first = box_in(source, b"ftyp")?.is_some_and(|kind| kind.at == 0);
    let Some(movie) = (if is_first { box_in(source, b"moov")? } else { None }) else {
        return Ok(None);
    };
    let Some(own) = own_box(&movie.body, &CANON)? else {
        return Ok(None);
    };
    let directory_in = |name: &Name| -> Done<Option<Directory>> {
        let Some(own) = box_in(&own, name)? else {
            return Ok(None);
        };
        match block_in(&own.body)? {
            Some(block) => directory_at(&block, block.first),
            None => Ok(None),
        }
    };
    let exif = Exif {
        main: directory_in(b"CMT1")?,
        shot: directory_in(b"CMT2")?,
        place: directory_in(b"CMT4")?,
        small: None,
    };
    let size = raw_size(&exif, exif.main.as_slice())?;
    Ok(Some(Found {
        said: Said {
            exif: vec![exif],
            xmp: own_box(source, &ADOBE)?.into_iter().collect(),
            ..Said::default()
        },
        format: RAW,
        size,
        is_on_its_side: None,
        profile: Vec::new(),
        changed: None,
        texts: Vec::new(),
        unread: 0,
        format_of_file: Box::new(Plain),
    }))
}

/// What is in the box with this sign, behind it.
fn own_box(source: &Source, sign: &[u8; 16]) -> Done<Option<Source>> {
    for own in boxes_in(source)? {
        if &own.name == b"uuid" && own.body.read(0, 16)? == sign {
            return Ok(Some(own.body.from(16)));
        }
    }
    Ok(None)
}
