//! JPEG: a row of segments. Some say how the picture is packed, and others what there is to say of it.

use super::bytes::{find, number_at, number_bytes, part, rest};
use super::edit::{Edit, cut, damaged};
use super::exif::exif_in;
use super::found::{Format, Found, Look, Said, Size};
use super::iptc::in_photoshop;
use super::small_exif::{is_plain, small_exif};
use super::source::{PART, Source, goes_on, has_text};
use super::texts::text_of;
use glint_num::usize_from_u64;
use glint_plugin::fault::Done;
use glint_plugin::say;
use std::cell::RefCell;
use std::collections::BTreeMap;

const START: u8 = 0xd8;
const END: u8 = 0xd9;
const SCAN: u8 = 0xda;
const COMMENT: u8 = 0xfe;
/// The kinds from 0xe0 to 0xef are for whatever a program wants to say.
const JFIF: u8 = 0xe0;
const EXIF: u8 = 0xe1;
const PROFILE: u8 = 0xe2;
const PHOTOSHOP: u8 = 0xed;
const ADOBE: u8 = 0xee;

/// What such segments begin with.
mod names {
    pub(super) const JFIF: &[u8] = b"JFIF\0";
    pub(super) const EXIF: &[u8] = b"Exif\0";
    pub(super) const XMP: &[u8] = b"http://ns.adobe.com/xap/1.0/\0";
    pub(super) const MORE_XMP: &[u8] = b"http://ns.adobe.com/xmp/extension/\0";
    pub(super) const PROFILE: &[u8] = b"ICC_PROFILE\0";
    pub(super) const PICTURES: &[u8] = b"MPF\0";
    pub(super) const PHOTOSHOP: &[u8] = b"Photoshop 3.0\0";
    pub(super) const ADOBE: &[u8] = b"Adobe";
}

/// Behind the name of XMP that is too long for one segment stand a hash, its whole length, and where this piece goes.
const BEFORE_MORE_XMP: u64 = 40;

/// What a `JFIF` says in its 14 bytes. Behind them there can be a small copy of the picture.
const JFIF_SIZE: u64 = 14;

/// The most EXIF that is read of one file. Few have more than one, and a file could be made to have any number of them.
const MOST_EXIF: usize = 1_000;

struct Segment {
    kind: u8,
    /// Where it begins.
    at: u64,
    /// How many bytes it has with the four that say what it is.
    length: u64,
    body: Source,
}

/// The segments before the packed picture.
struct Segments<'a> {
    source: &'a Source,
    at: u64,
}

impl<'a> Segments<'a> {
    const fn of(source: &'a Source) -> Self {
        Self { source, at: 2 }
    }

    fn next(&mut self) -> Done<Option<Segment>> {
        loop {
            goes_on()?;
            let head = self.source.read(self.at, 4)?;
            let [0xff, kind, high, low] = head[..] else {
                return Ok(None);
            };
            match kind {
                SCAN | END => return Ok(None),
                // There can be any number of these bytes before a segment.
                0xff => self.at += 1,
                kind => {
                    let (at, length) = (self.at, 2 + u64::from(u16::from_be_bytes([high, low])));
                    self.at += length;
                    let body = self.source.part(at + 4, length.saturating_sub(4));
                    return Ok(Some(Segment { kind, at, length, body }));
                }
            }
        }
    }
}

struct Jpeg {
    source: Source,
    /// Whether it is worth it to look for what is behind the picture.
    has_more: bool,
    rest: RefCell<Option<Source>>,
}

/// Reads a JPEG, if it is one.
pub fn read_jpeg(source: &Source, is_quick: bool) -> Done<Option<Found>> {
    if !matches!(source.read(0, 3)?[..], [0xff, START, 0xff]) {
        return Ok(None);
    }
    let (mut found, has_pictures) = said_in(source)?;
    // To find what is behind the picture, all of it has to be read. So it is looked for only when a sign says so: a list of the
    // pictures in the file, or another end than a picture has.
    let has_more = has_pictures || (!is_quick && source.read(source.size - 2, 2)? != [0xff, END]);
    found.format_of_file = Box::new(Jpeg {
        source: source.clone(),
        has_more,
        rest: RefCell::default(),
    });
    Ok(Some(found))
}

/// Whether XMP lists the pictures behind the first one, as Google's phones do: `Container:Directory`.
fn has_list(text: &[u8]) -> bool {
    const LIST: &[u8] = b":Directory";
    let mut at = 0;
    while let Some(found) = find(text, LIST, at) {
        at = found + LIST.len();
        if !text
            .get(at)
            .is_some_and(|byte| byte.is_ascii_alphanumeric() || *byte == b'_')
        {
            return true;
        }
    }
    false
}

/// What the segments before the picture say, and whether one of them lists other pictures in the file.
fn said_in(source: &Source) -> Done<(Found, bool)> {
    let (mut said, mut size, mut texts) = (Said::default(), None, Vec::new());
    let (mut has_pictures, mut unread, mut end) = (false, 0, 2);
    let mut profile: BTreeMap<u8, Vec<u8>> = BTreeMap::new();
    let mut segments = Segments::of(source);
    while let Some(Segment { kind, at, length, body }) = segments.next()? {
        end = at + length;
        let name = body.read(0, 40)?;
        let after = |before: &[u8]| body.from(before.len() as u64);
        match kind {
            _ if is_frame(kind) => {
                let frame = body.read(0, 5)?;
                size = Some(Size::of(number_at(&frame, 3, 2, false), number_at(&frame, 1, 2, false)));
            }
            EXIF if name.starts_with(names::EXIF) => match exif_in(&body)? {
                Some(exif) if said.exif.len() < MOST_EXIF => said.exif.push(exif),
                _ => unread += body.size,
            },
            EXIF if name.starts_with(names::XMP) => {
                let packet = after(names::XMP);
                has_pictures = has_pictures || has_text(&packet, has_list)?;
                said.xmp.push(packet);
            }
            EXIF if name.starts_with(names::MORE_XMP) => {
                said.xmp.push(after(names::MORE_XMP).from(BEFORE_MORE_XMP));
            }
            PHOTOSHOP if name.starts_with(names::PHOTOSHOP) => {
                let blocks = in_photoshop(&after(names::PHOTOSHOP))?;
                said.iptc.extend(blocks.iptc);
                unread += blocks.others;
            }
            PROFILE if name.starts_with(names::PROFILE) => {
                // It can be cut into pieces. The first of the two bytes behind its name says which one this is.
                let piece = after(names::PROFILE).all()?;
                if let Some(number) = piece.first() {
                    profile.insert(*number, rest(&piece, 2).to_vec());
                }
            }
            PROFILE if name.starts_with(names::PICTURES) => has_pictures = true,
            COMMENT => texts.push((say!("Comment"), text_of(&body.all()?))),
            JFIF if name.starts_with(names::JFIF) => unread += body.from(JFIF_SIZE).size,
            _ if !is_needed(kind, &name) => unread += body.size,
            _ => {}
        }
    }
    // In a damaged file, something else can stand where a segment should begin.
    if source.read(end, 1)?.first().is_some_and(|mark| *mark != 0xff) {
        unread += source.from(end).size;
    }
    let found = Found {
        said,
        format: "JPEG",
        size,
        is_on_its_side: None,
        profile: profile.into_values().flatten().collect(),
        changed: None,
        texts,
        unread,
        format_of_file: Box::new(super::found::Plain),
    };
    Ok((found, has_pictures))
}

/// Whether a segment says how large the picture is: one of 13 kinds, for the ways in which a picture can be packed.
const fn is_frame(kind: u8) -> bool {
    matches!(kind, 0xc0..=0xcf) && !matches!(kind, 0xc4 | 0xc8 | 0xcc)
}

/// Whether the picture needs a segment: all that say how it is packed, and two that say what its colors are.
fn is_needed(kind: u8, name: &[u8]) -> bool {
    match kind {
        PROFILE => name.starts_with(names::PROFILE),
        ADOBE => name.starts_with(names::ADOBE),
        _ => kind != COMMENT && !matches!(kind, 0xe0..=0xef),
    }
}

/// What stands behind the picture, without the zeros that some cameras put there.
fn behind_jpeg(source: &Source) -> Done<Source> {
    let mut at = end_of(source)?.unwrap_or(source.size);
    loop {
        let bytes = source.read(at, PART)?;
        let filled = bytes.iter().position(|byte| *byte != 0);
        if filled.is_some() || bytes.is_empty() {
            return Ok(source.from(at + filled.unwrap_or(0) as u64));
        }
        at += PART;
    }
}

/// What was read last of a source, for what goes through it from one end to the other. A picture can be in very many pieces.
struct Window<'a> {
    source: &'a Source,
    start: u64,
    bytes: Vec<u8>,
}

impl Window<'_> {
    /// Some of the bytes from `at` on: `count` of them at the least, if there are so many.
    fn read(&mut self, at: u64, count: usize) -> Done<&[u8]> {
        let known = at.checked_sub(self.start).map(usize_from_u64);
        let known = known.filter(|from| from.saturating_add(count) <= self.bytes.len());
        if known.is_none() {
            self.bytes = self.source.read(at, PART)?;
            self.start = at;
        }
        Ok(rest(&self.bytes, known.unwrap_or(0)))
    }
}

/// Where the picture ends. Nobody can say that of a file in which something else stands where a segment should begin.
fn end_of(source: &Source) -> Done<Option<u64>> {
    let (mut at, mut segments) = (2, Segments::of(source));
    while let Some(segment) = segments.next()? {
        at = segment.at + segment.length;
    }
    let (mut has_pixels, mut window) = (
        false,
        Window {
            source,
            start: 0,
            bytes: Vec::new(),
        },
    );
    while at < source.size {
        goes_on()?;
        let head = window.read(at, 4)?;
        if head.first() != Some(&0xff) {
            return Ok(None);
        }
        match head.get(1) {
            Some(&END) => return Ok(has_pixels.then_some(at + 2)),
            // Only the last 255 of several belongs to what follows.
            Some(0xff) => {
                at += 1;
                continue;
            }
            _ => {}
        }
        let is_scan = head.get(1) == Some(&SCAN);
        let byte = |at: usize| u64::from(head.get(at).copied().unwrap_or(0));
        at += 2 + byte(2) * 256 + byte(3);
        if is_scan {
            // A picture that gets clearer step by step is in several pieces, with segments between them.
            has_pixels = true;
            at = behind_pixels(&mut window, at)?;
        }
    }
    // One that is cut off has no end. All that is there belongs to it.
    Ok(has_pixels.then_some(source.size))
}

/// Where the next segment begins behind packed pixels from `at` on. Among these, a 255 has a 0 behind it, or a counter.
fn behind_pixels(window: &mut Window<'_>, mut at: u64) -> Done<u64> {
    let is_pixel = |byte: u8| matches!(byte, 0 | 0xff | 0xd0..=0xd7);
    loop {
        goes_on()?;
        let bytes = window.read(at, 2)?;
        if bytes.len() < 2 {
            return Ok(window.source.size);
        }
        let ends = |found: &usize| bytes.get(found + 1).is_some_and(|next| !is_pixel(*next));
        if let Some(found) = memchr::memchr_iter(0xff, bytes).find(ends) {
            return Ok(at + found as u64);
        }
        // The last byte is read again, together with the one behind it.
        at += bytes.len() as u64 - 1;
    }
}

impl Jpeg {
    fn rest(&self) -> Done<Source> {
        if let Some(rest) = &*self.rest.borrow() {
            return Ok(rest.clone());
        }
        let rest = behind_jpeg(&self.source)?;
        *self.rest.borrow_mut() = Some(rest.clone());
        Ok(rest)
    }
}

impl Format for Jpeg {
    /// What the JPEGs behind the first one say: large previews, or how bright a picture is to be on a good screen.
    fn others(&self, each: &mut dyn FnMut(&Said) -> Done<bool>) -> Done {
        if !self.has_more {
            return Ok(());
        }
        let mut rest = self.rest()?;
        while let Some(found) = read_jpeg(&rest, true)? {
            if !each(&found.said)? {
                break;
            }
            rest = behind_jpeg(&rest)?;
        }
        Ok(())
    }

    fn behind(&self) -> Done<Option<Source>> {
        self.has_more.then(|| self.rest()).transpose()
    }

    fn bare(&self, look: &Look) -> Done<Vec<Edit>> {
        let source = &self.source;
        let (mut edits, mut exif_at, mut segments) = (Vec::new(), 2, Segments::of(source));
        while let Some(Segment { kind, at, length, body }) = segments.next()? {
            let name = body.read(0, 12)?;
            if kind == JFIF && name.starts_with(names::JFIF) {
                exif_at = at + length;
                // One that is cut short has no small copy, and no program reads it.
                if body.size < JFIF_SIZE {
                    continue;
                }
                // The last two bytes say how large the small copy is.
                let start = [
                    source.read(at, 2)?,
                    number_bytes(JFIF_SIZE + 2, 2, false),
                    part(&name, 0, 12).to_vec(),
                    vec![0; 2],
                ];
                edits.push(Edit::new(at, length, start.concat()));
            } else if !is_needed(kind, &name) {
                edits.push(cut(at, length));
            }
        }
        if !is_plain(look) {
            let exif = [names::EXIF, b"\0", &small_exif(look)].concat();
            let head = [vec![0xff, EXIF], number_bytes(exif.len() as u64 + 2, 2, false)].concat();
            edits.push(Edit::new(exif_at, 0, [head, exif].concat()));
        }
        let end = end_of(source)?.ok_or_else(damaged)?;
        edits.push(cut(end, source.size.saturating_sub(end)));
        Ok(edits)
    }
}
