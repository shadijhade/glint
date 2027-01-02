//! WebP: a row of chunks in a large one, which says at its beginning how long it is.

use super::boxes::Name;
use super::bytes::{number_at, number_bytes};
use super::edit::{Edit, cut, damaged};
use super::exif::exif_in;
use super::found::{Format, Found, Look, Plain, Said, Size};
use super::iptc::in_photoshop;
use super::small_exif::{is_plain, small_exif};
use super::source::{Source, goes_on};
use glint_plugin::fault::Done;

struct Chunk {
    name: Name,
    /// Where it begins.
    at: u64,
    /// How many bytes it has with its name, its length, and the byte that makes this even.
    length: u64,
    body: Source,
}

/// The chunks with the picture, or with one of many that move.
const PICTURES: [&Name; 3] = [b"VP8 ", b"VP8L", b"ANMF"];

/// Those that say what it is like.
const LOOKS: [&Name; 4] = [b"VP8X", b"ALPH", b"ANIM", b"ICCP"];

/// The chunk that Photoshop writes.
const PHOTOSHOP: &Name = b"PSAI";

/// What the first byte of `VP8X` says: that there is EXIF, or XMP.
const HAS_EXIF: u8 = 0x08;
const HAS_XMP: u8 = 0x04;

/// The chunks of a file, one after another.
struct Chunks<'a> {
    source: &'a Source,
    at: u64,
    end: u64,
}

impl<'a> Chunks<'a> {
    fn of(source: &'a Source) -> Done<Self> {
        let end = 8 + number_at(&source.read(4, 4)?, 0, 4, true);
        Ok(Self { source, at: 12, end })
    }

    fn next(&mut self) -> Done<Option<Chunk>> {
        let at = self.at;
        if at + 8 > self.end {
            return Ok(None);
        }
        goes_on()?;
        let Ok(head) = <[u8; 8]>::try_from(self.source.read(at, 8)?) else {
            return Ok(None);
        };
        let [a, b, c, d, size @ ..] = head;
        let size = u64::from(u32::from_le_bytes(size));
        let length = 8 + size.next_multiple_of(2);
        self.at += length;
        Ok(Some(Chunk {
            name: [a, b, c, d],
            at,
            length,
            body: self.source.part(at + 8, size),
        }))
    }
}

struct Webp(Source, Option<Source>);

/// Reads a WebP, if it is one.
pub fn read_webp(source: &Source) -> Done<Option<Found>> {
    let head = source.read(0, 12)?;
    if !head.starts_with(b"RIFF") || !head.ends_with(b"WEBP") {
        return Ok(None);
    }
    let mut found = Found {
        said: Said::default(),
        format: "WebP",
        size: None,
        is_on_its_side: None,
        profile: Vec::new(),
        changed: None,
        texts: Vec::new(),
        unread: 0,
        format_of_file: Box::new(Plain),
    };
    let (mut end, mut chunks) = (0, Chunks::of(source)?);
    while let Some(Chunk { name, at, length, body }) = chunks.next()? {
        end = at + length;
        if found.size.is_none() {
            found.size = size_in(name, &body.read(0, 10)?);
        }
        match &name {
            b"ICCP" => found.profile = body.all()?,
            b"XMP " => found.said.xmp.push(body),
            b"EXIF" => match exif_in(&body)? {
                Some(exif) => found.said.exif.push(exif),
                None => found.unread += body.size,
            },
            PHOTOSHOP => {
                let blocks = in_photoshop(&body)?;
                found.said.iptc.extend(blocks.iptc);
                found.unread += blocks.others;
            }
            // One that goes beyond the end of a damaged file has others in it.
            _ if !is_needed(name) || end > source.size => found.unread += body.size,
            _ => {}
        }
    }
    let behind = (end < source.size).then(|| source.from(end));
    found.format_of_file = Box::new(Webp(source.clone(), behind));
    Ok(Some(found))
}

fn is_needed(name: Name) -> bool {
    PICTURES.contains(&&name) || LOOKS.contains(&&name)
}

/// The size of the picture, in the way of the chunk that says it first.
fn size_in(name: Name, bytes: &[u8]) -> Option<Size> {
    let number = |at, length| number_at(bytes, at, length, true);
    match &name {
        b"VP8X" => Some(Size::of(number(4, 3) + 1, number(7, 3) + 1)),
        b"VP8 " => Some(Size::of(number(6, 2) & 0x3fff, number(8, 2) & 0x3fff)),
        // 14 bits each, behind a byte that is the sign of this kind.
        b"VP8L" => Some(Size::of(
            (number(1, 4) & 0x3fff) + 1,
            ((number(1, 4) >> 14) & 0x3fff) + 1,
        )),
        _ => None,
    }
}

impl Format for Webp {
    fn behind(&self) -> Done<Option<Source>> {
        Ok(self.1.clone())
    }

    fn bare(&self, look: &Look) -> Done<Vec<Edit>> {
        let source = &self.0;
        let exif = if is_plain(look) {
            Vec::new()
        } else {
            chunk_of(*b"EXIF", &small_exif(look))
        };
        let (mut edits, mut has_picture) = (Vec::new(), false);
        let (mut end, mut left, mut chunks) = (12, 12, Chunks::of(source)?);
        while let Some(Chunk { name, at, length, body }) = chunks.next()? {
            if &name == b"VP8X" {
                let flags = body.read(0, 1)?.first().copied().unwrap_or(0) & !(HAS_EXIF | HAS_XMP);
                let flags = if exif.is_empty() { flags } else { flags | HAS_EXIF };
                edits.push(Edit::new(at + 8, 1, vec![flags]));
            }
            if is_needed(name) {
                left += length;
            } else {
                edits.push(cut(at, length));
            }
            has_picture = has_picture || PICTURES.contains(&&name);
            end = at + length;
        }
        if !has_picture || end > source.size {
            return Err(damaged());
        }
        let whole = number_bytes(left + exif.len() as u64 - 8, 4, true);
        edits.insert(0, Edit::new(4, 4, whole));
        edits.push(Edit::new(end, source.size - end, exif));
        Ok(edits)
    }
}

fn chunk_of(name: Name, body: &[u8]) -> Vec<u8> {
    let length = number_bytes(body.len() as u64, 4, true);
    [&name, &*length, body, &vec![0; body.len() % 2]].concat()
}
