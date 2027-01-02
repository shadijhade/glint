//! The items of a HEIC or an AVIF: one box says what each of them is, and another one where its pieces are.

use super::boxes::{Cursor, Name, box_in, boxes_in};
use super::edit::Span;
use super::source::{Source, goes_on};
use glint_num::usize_from_u64;
use glint_plugin::fault::Done;
use std::collections::BTreeMap;

/// What there is to say of the picture: EXIF or XMP, and where its pieces are.
pub struct Note {
    /// Whether it is EXIF. Otherwise it is XMP.
    pub is_exif: bool,
    /// Its pieces. There is at least one.
    pub pieces: Vec<Source>,
}

/// What a file is made of.
pub struct Items {
    /// What there is to say of the picture.
    pub notes: Vec<Note>,
    /// Where the pieces of all others are: of the pictures, and of what belongs to them.
    pub others: Vec<Span>,
}

/// The pieces of each item, by its number.
type Places = BTreeMap<u64, Vec<Source>>;

/// The boxes that say how a file is made. No item stands in them, but for those in a small box of the second one.
const FRAME: [&Name; 3] = [b"ftyp", b"meta", b"moov"];

/// Finds the items. `about` is what the box `meta` has behind its version.
pub fn items_in(source: &Source, about: &Source) -> Done<Items> {
    let (list, mut places) = (box_in(about, b"iinf")?, places_in(source, about)?);
    let (mut notes, mut items) = (Vec::new(), Vec::new());
    if let Some(list) = &list {
        // Behind the version, it says in two bytes how many there are, or in four in a newer one.
        let version = list.body.read(0, 1)?.first().copied().unwrap_or(0);
        items = boxes_in(&list.body.from(if version == 0 { 6 } else { 8 }))?;
    }
    for item in items {
        let mut next = Cursor::of(&item.body)?;
        let is_long = next.number(4) >= 3 << 24;
        let number = next.number(if is_long { 4 } else { 2 });
        next.number(2);
        let kind = next.name().to_vec();
        next.text();
        let is_exif = kind == b"Exif";
        let is_xmp = kind == b"mime" && next.text() == "application/rdf+xml";
        if (is_exif || is_xmp)
            && let Some(pieces) = places.remove(&number).filter(|pieces| !pieces.is_empty())
        {
            notes.push(Note { is_exif, pieces });
        }
    }
    let others = places.into_values().flatten().map(|piece| Span {
        at: piece.start,
        length: piece.size,
    });
    Ok(Items {
        notes,
        others: others.collect(),
    })
}

/// Where the pieces of each item are.
fn places_in(source: &Source, about: &Source) -> Done<Places> {
    let mut places = Places::new();
    let Some(list) = box_in(about, b"iloc")? else {
        return Ok(places);
    };
    let own = box_in(about, b"idat")?.map(|own| own.body);
    let mut next = Cursor::of(&list.body)?;
    // The first bit would make it less than 0.
    let version = next.number(4) >> 24;
    let is_old = !(2..128).contains(&version);
    // How many bytes the numbers have that follow.
    let mut halves = || {
        let both = usize_from_u64(next.number(1));
        (both >> 4, both & 15)
    };
    let ((offsets, lengths), (bases, indexes)) = (halves(), halves());
    let numbers = if is_old { 2 } else { 4 };
    let count = next.number(numbers).min(list.length);
    for _ in 0..count {
        // All that follows is the item 0 again and again, which has no pieces.
        if next.is_over() {
            places.insert(0, Vec::new());
            break;
        }
        goes_on()?;
        let number = next.number(numbers);
        // An item is somewhere in the file, or in a box beside this one, or made of others.
        let way = if version == 0 { 0 } else { next.number(2) & 15 };
        let file = match way {
            0 => Some(source),
            1 => own.as_ref(),
            _ => None,
        };
        next.number(2);
        let base = next.number(bases);
        let count = next.number(2).min(list.length);
        let mut pieces = Vec::new();
        for _ in 0..count {
            if version != 0 {
                next.number(indexes);
            }
            let at = base.saturating_add(next.number(offsets));
            let length = next.number(lengths);
            pieces.extend(file.map(|file| file.part(at, length)));
        }
        if file.is_some() {
            places.insert(number, pieces);
        }
    }
    measured(places, source, own)
}

/// The pieces as they really are. Each is in one box. A length of 0 can mean that a piece is all that is left there, up to the
/// next one. But programs that take a note out of a file also leave it like that, and then another item begins there.
fn measured(places: Places, source: &Source, own: Option<Source>) -> Done<Places> {
    let boxes = boxes_in(source)?;
    // In a damaged file, something else can stand where a box should begin.
    let end = boxes.last().map_or(0, |last| last.at + last.length);
    // Nothing here says where the pictures of a video are, and one of them could be what is left.
    let is_video = boxes.iter().any(|own| &own.name == b"moov");
    let bodies = boxes
        .into_iter()
        .filter(|own| !FRAME.contains(&&own.name))
        .map(|own| own.body);
    let parts: Vec<Source> = own.into_iter().chain(bodies).chain([source.from(end)]).collect();
    let all: Vec<Span> = places
        .values()
        .flatten()
        .map(|piece| Span {
            at: piece.start,
            length: piece.size,
        })
        .collect();
    let is_in = |start: u64, at: u64, length: u64| start >= at && start - at < length;
    let measure = |piece: &Source| -> Done<Option<Source>> {
        goes_on()?;
        let Some(part) = parts.iter().find(|part| is_in(piece.start, part.start, part.size)) else {
            return Ok(None);
        };
        let at = piece.start - part.start;
        if piece.size > 0 {
            return Ok(Some(part.part(at, piece.size)));
        }
        if is_video || all.iter().any(|other| is_in(piece.start, other.at, other.length)) {
            return Ok(None);
        }
        let later = all.iter().map(|other| other.at).filter(|at| *at > piece.start);
        let next = later.min().unwrap_or(u64::MAX);
        Ok(Some(part.part(at, next - piece.start)))
    };
    let mut found = Places::new();
    for (number, pieces) in places {
        let mut own = Vec::new();
        for piece in &pieces {
            own.extend(measure(piece)?);
        }
        found.insert(number, own);
    }
    Ok(found)
}
