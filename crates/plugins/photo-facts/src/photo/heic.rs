//! HEIC and AVIF: a file of items, each of them a picture or what there is to say of it. Nothing is moved in such a file, as
//! every place in it counts from its beginning.

use super::boxes::{Cursor, IsoBox, Name, box_in, boxes_in};
use super::bytes::{number_at, number_bytes};
use super::edit::{Edit, Needed, Span, blank, cut, damaged};
use super::exif::{Exif, exif_in};
use super::found::{Format, Found, Look, Said, Size};
use super::items::{Note, items_in};
use super::small_exif::small_exif;
use super::source::{PART, Source};
use glint_num::usize_from_u64;
use glint_plugin::fault::Done;

/// The boxes that a file needs.
const NEEDED: [&Name; 5] = [b"ftyp", b"meta", b"moov", b"mdat", b"free"];

/// That of a video that a phone took. Others are there for whatever a program wants.
const VIDEO: &Name = b"mpvd";

/// XMP that says nothing.
const NO_XMP: &[u8] =
    br#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"/></x:xmpmeta>"#;

/// The beginning of EXIF, behind which zeros say nothing. Some programs open no picture whose EXIF hasn't got it.
const NO_EXIF: &[u8; 12] = b"\0\0\0\0MM\0\x2a\0\0\0\x08";

struct Heic {
    source: Source,
    notes: Vec<Note>,
    /// Where the pieces of the pictures are, and of what belongs to them.
    others: Vec<Span>,
    video: Option<Source>,
}

/// Reads a HEIC or an AVIF, if it is one.
pub fn read_heic(source: &Source) -> Done<Option<Found>> {
    let Some(kind) = box_in(source, b"ftyp")? else {
        return Ok(None);
    };
    let Some(meta) = (if kind.at == 0 { box_in(source, b"meta")? } else { None }) else {
        return Ok(None);
    };
    // Many boxes begin with four bytes that say of which version they are.
    let about = meta.body.from(4);
    let items = items_in(source, &about)?;
    let (mut said, mut unread, mut end, mut video) = (Said::default(), 0, 0, None);
    for note in &items.notes {
        unread += read_note(note, &mut said)?;
    }
    for IsoBox { name, at, length, body } in boxes_in(source)? {
        if &name == VIDEO {
            video.get_or_insert(body);
        } else if !NEEDED.contains(&&name) {
            unread += body.size;
        }
        end = at + length;
    }
    // In a damaged file, something else can stand where a box should begin.
    unread += source.from(end).size;
    let pictures = properties_of_picture(&about)?;
    let cursor = |name: &Name| -> Done<Option<Cursor>> {
        let own = pictures.iter().find(|property| property.name == *name);
        own.map(|own| Cursor::of(&own.body)).transpose()
    };
    let size = cursor(b"ispe")?.map(|mut size| {
        size.number(4);
        Size::of(size.number(4), size.number(4))
    });
    let is_on_its_side = cursor(b"irot")?.is_some_and(|mut turn| turn.number(1) % 2 == 1);
    Ok(Some(Found {
        said,
        format: if Cursor::of(&kind.body)?.name().starts_with(b"avi") {
            "AVIF"
        } else {
            "HEIC"
        },
        size,
        is_on_its_side: Some(is_on_its_side),
        profile: profile_in(&pictures)?,
        changed: None,
        texts: Vec::new(),
        unread,
        format_of_file: Box::new(Heic {
            source: source.clone(),
            notes: items.notes,
            others: items.others,
            video,
        }),
    }))
}

/// Reads a note. One that is in several pieces can't be read here. How many bytes of it there are then.
fn read_note(note: &Note, said: &mut Said) -> Done<u64> {
    let whole = match &note.pieces[..] {
        [whole] => Some(whole),
        _ => None,
    };
    if let Some(whole) = whole {
        if !note.is_exif {
            said.xmp.push(whole.clone());
            return Ok(0);
        }
        if let Some(exif) = exif_in_note(whole)? {
            said.exif.push(exif);
            return Ok(0);
        }
    }
    // What was taken out of a file has left pieces there that say nothing.
    let mut unread = 0;
    for piece in &note.pieces {
        if !says_nothing(&piece.read(0, PART)?) {
            unread += piece.size;
        }
    }
    Ok(unread)
}

fn says_nothing(piece: &[u8]) -> bool {
    let is_empty = |bytes: &[u8]| bytes.iter().all(|byte| *byte == 0);
    let begins = piece.len().min(NO_EXIF.len());
    is_empty(piece) || (piece.get(..begins) == NO_EXIF.get(..begins) && piece.get(begins..).is_some_and(is_empty))
}

/// EXIF begins here with a number that says how many bytes there are before it.
fn exif_in_note(note: &Source) -> Done<Option<Exif>> {
    let before = number_at(&note.read(0, 4)?, 0, 4, false);
    exif_in(&note.from(4 + before))
}

/// What the file says of the item that is its picture: boxes with its size, its turn and its colors.
fn properties_of_picture(about: &Source) -> Done<Vec<IsoBox>> {
    let (Some(first), Some(all)) = (box_in(about, b"pitm")?, box_in(about, b"iprp")?) else {
        return Ok(Vec::new());
    };
    let (Some(list), Some(uses)) = (box_in(&all.body, b"ipco")?, box_in(&all.body, b"ipma")?) else {
        return Ok(Vec::new());
    };
    let mut picture = Cursor::of(&first.body)?;
    let is_long = picture.number(4) >> 24 != 0;
    let number = picture.number(if is_long { 4 } else { 2 });
    let mut properties: Vec<Option<IsoBox>> = boxes_in(&list.body)?.into_iter().map(Some).collect();
    let mut next = Cursor::of(&uses.body)?;
    let (version, flags) = (next.number(1), next.number(3));
    let count = next.number(4).min(uses.length);
    for _ in 0..count {
        let is_over = next.is_over();
        let owner = next.number(if version == 0 { 2 } else { 4 });
        // The first bit of each number says whether a program has to know the property.
        let own = (0..next.number(1)).map(|_| {
            if flags & 1 == 1 {
                next.number(2) & 0x7fff
            } else {
                next.number(1) & 0x7f
            }
        });
        let own: Vec<u64> = own.collect();
        if owner == number {
            let own = own
                .into_iter()
                .filter_map(|at| properties.get_mut(usize_from_u64(at.checked_sub(1)?))?.take());
            return Ok(own.collect());
        }
        // Behind the end, all numbers are 0.
        if is_over {
            break;
        }
    }
    Ok(Vec::new())
}

/// What the colors are exactly, if the file has that as ICC and not only as a number.
fn profile_in(properties: &[IsoBox]) -> Done<Vec<u8>> {
    for IsoBox { name, body, .. } in properties {
        if name == b"colr" && matches!(&body.read(0, 4)?[..], b"prof" | b"rICC") {
            return body.read(4, body.size);
        }
    }
    Ok(Vec::new())
}

/// Nothing in place of a note, but for the little of EXIF that says how the picture looks.
fn bare_note(note: &Note, look: &Look) -> Vec<Edit> {
    let Some((first, others)) = note.pieces.split_first() else {
        return Vec::new();
    };
    let left = if note.is_exif {
        [number_bytes(0, 4, false), small_exif(look)].concat()
    } else {
        NO_XMP.to_vec()
    };
    let has_room = others.is_empty() && left.len() as u64 <= first.size;
    let mut data = vec![if note.is_exif || !has_room { 0 } else { b' ' }; usize_from_u64(first.size)];
    let left: &[u8] = if has_room {
        &left
    } else if note.is_exif && data.len() >= NO_EXIF.len() {
        NO_EXIF
    } else {
        &[]
    };
    if let Some(begins) = data.get_mut(..left.len()) {
        begins.copy_from_slice(left);
    }
    let mut edits = vec![Edit::new(first.start, first.size, data)];
    edits.extend(others.iter().map(|piece| blank(piece.start, piece.size)));
    edits
}

/// Takes out the boxes that the picture doesn't need: those at the end of the file, and what is in all others.
fn other_boxes(source: &Source) -> Done<Vec<Edit>> {
    let (mut edits, mut end, mut last) = (Vec::new(), 0, 0);
    for IsoBox { name, at, length, body } in boxes_in(source)? {
        last = at + length;
        if NEEDED.contains(&&name) {
            end = last;
        } else {
            // With this name, a box is only there to fill the space.
            edits.push(Edit::new(at + 4, 4, b"free".to_vec()));
            edits.push(blank(body.start, body.size));
        }
    }
    // The pixels can be in a box behind one whose length is wrong.
    if last != source.size {
        return Err(damaged());
    }
    edits.retain(|edit| edit.at < end);
    edits.push(cut(end, source.size - end));
    Ok(edits)
}

impl Format for Heic {
    fn behind(&self) -> Done<Option<Source>> {
        Ok(self.video.clone())
    }

    fn bare(&self, look: &Look) -> Done<Vec<Edit>> {
        /// How many times as many bytes as a file has its notes can say that they have. More is only there in one that is made
        /// to fill the memory.
        const MOST_TIMES: u64 = 4;
        let sizes = self
            .notes
            .iter()
            .filter_map(|note| note.pieces.first())
            .map(|piece| piece.size);
        if sizes.fold(0, u64::saturating_add) > self.source.size.saturating_mul(MOST_TIMES) {
            return Err(damaged());
        }
        let mut edits = other_boxes(&self.source)?;
        edits.extend(self.notes.iter().flat_map(|note| bare_note(note, look)));
        Ok(edits)
    }

    fn sealed(&self, edits: Vec<Edit>) -> Done<Vec<Edit>> {
        Needed::of(self.others.clone()).beside(edits)
    }
}
