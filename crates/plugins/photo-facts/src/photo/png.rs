//! PNG: a row of chunks. Each has a name, and behind it a sum of its bytes that has to be right.

use super::boxes::Name;
use super::bytes::{find_byte, number_at, number_bytes, rest};
use super::edit::{Edit, cut, damaged, put_in};
use super::exif::exif_in;
use super::found::{Format, Found, Look, Said, Size};
use super::small_exif::{is_plain, small_exif};
use super::source::{Source, goes_on};
use super::texts::text_of;
use super::when::{day_of, days_before};
use glint_num::{nearest_f64, usize_from_u64};
use glint_plugin::fault::Done;
use glint_plugin::unpack::{Wrapped, crc32, unpack};

struct Chunk {
    name: Name,
    /// Where it begins.
    at: u64,
    /// How many bytes it has with its length, its name and its sum.
    length: u64,
    body: Source,
}

const SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";

/// The chunks that say how the picture looks. All others only say something of it. The last is one of Apple's.
const NEEDED: [&Name; 21] = [
    b"IHDR", b"PLTE", b"IDAT", b"IEND", b"tRNS", b"cHRM", b"gAMA", b"iCCP", b"sBIT", b"sRGB", b"cICP", b"mDCV",
    b"cLLI", b"bKGD", b"hIST", b"pHYs", b"sPLT", b"acTL", b"fcTL", b"fdAT", b"CgBI",
];

/// What the texts with XMP and with the time of the picture say that they are about.
const XMP: &str = "XML:com.adobe.xmp";
const CREATED: &str = "Creation Time";

/// The longest text that is read.
const LONGEST: u64 = 64 << 10;

/// The chunks of a file, one after another.
struct Chunks<'a> {
    source: &'a Source,
    at: Option<u64>,
}

impl<'a> Chunks<'a> {
    const fn of(source: &'a Source) -> Self {
        Self {
            source,
            at: Some(SIGNATURE.len() as u64),
        }
    }

    fn next(&mut self) -> Done<Option<Chunk>> {
        let Some(at) = self.at else { return Ok(None) };
        goes_on()?;
        let head = self.source.read(at, 8)?;
        let (Some(size), Some(name)) = (
            head.first_chunk::<4>(),
            head.last_chunk::<4>().filter(|_| head.len() == 8),
        ) else {
            return Ok(None);
        };
        let size = u64::from(u32::from_be_bytes(*size));
        let length = size + 12;
        self.at = (name != b"IEND").then_some(at + length);
        Ok(Some(Chunk {
            name: *name,
            at,
            length,
            body: self.source.part(at + 8, size),
        }))
    }
}

struct Png(Source, Option<Source>);

/// Reads a PNG, if it is one.
pub fn read_png(source: &Source, is_quick: bool) -> Done<Option<Found>> {
    if source.read(0, 8)? != SIGNATURE {
        return Ok(None);
    }
    let (mut found, end) = said_in(source, is_quick)?;
    let behind = (!is_quick && end < source.size).then(|| source.from(end));
    found.format_of_file = Box::new(Png(source.clone(), behind));
    Ok(Some(found))
}

/// What the chunks say, and where the last of them ends. When it `is_quick`, those before the picture.
fn said_in(source: &Source, is_quick: bool) -> Done<(Found, u64)> {
    let mut found = Found {
        said: Said::default(),
        format: "PNG",
        size: None,
        is_on_its_side: None,
        profile: Vec::new(),
        changed: None,
        texts: Vec::new(),
        unread: 0,
        format_of_file: Box::new(super::found::Plain),
    };
    let (mut end, mut chunks) = (0, Chunks::of(source));
    while let Some(Chunk { name, at, length, body }) = chunks.next()? {
        end = at + length;
        match &name {
            // The picture can be in thousands of chunks, and what is said of it is mostly before them.
            b"IDAT" if is_quick => break,
            b"IHDR" => {
                let header = body.read(0, 8)?;
                let side = |at| number_at(&header, at, 4, false);
                found.size = Some(Size::of(side(0), side(4)));
            }
            b"iCCP" => {
                // Before it there are a name that ends with 0, and a byte that says how it is packed.
                let bytes = body.all()?;
                let begins = find_byte(&bytes, 0, 0).map_or(1, |end| end + 2);
                found.profile = unpacked(rest(&bytes, begins));
            }
            b"eXIf" => match exif_in(&body)? {
                Some(exif) => found.said.exif.push(exif),
                None => found.unread += body.size,
            },
            b"tIME" => found.changed = time_in(&body.read(0, 7)?),
            b"tEXt" | b"zTXt" | b"iTXt" => says(&mut found, name, &body)?,
            // One that goes beyond the end of a damaged file has others in it.
            _ if !is_needed(name) || end > source.size => found.unread += body.size,
            _ => {}
        }
    }
    Ok((found, end))
}

fn is_needed(name: Name) -> bool {
    NEEDED.contains(&&name)
}

/// Adds what a chunk with a text says.
fn says(found: &mut Found, name: Name, body: &Source) -> Done {
    let Told { about, text, is_packed } = text_in(name, body)?;
    // What ImageMagick says of EXIF, XMP and IPTC that it writes in a way of its own, as numbers in a text.
    let is_own_way = about
        .strip_prefix("Raw profile type ")
        .is_some_and(|kind| !kind.starts_with("icc") && !kind.starts_with("icm"));
    if about == XMP && !is_packed {
        found.said.xmp.push(text);
    } else if about == XMP || is_own_way {
        found.unread += text.size;
    } else if about == CREATED && !is_packed && found.said.created.is_none() {
        found.said.created = Some(text.part(0, LONGEST));
    } else {
        let bytes = text.read(0, LONGEST)?;
        let bytes = if is_packed { unpacked(&bytes) } else { bytes };
        found.texts.push((about, text_of(&bytes)));
    }
    Ok(())
}

/// The time that PNG has a place for, as clocks in Greenwich show it: the year in two bytes, and each other part in one.
fn time_in(bytes: &[u8]) -> Option<f64> {
    let [high, low, month @ 1..=12, day, hour, minute, second] = *bytes else {
        return None;
    };
    let month = i64::from(month);
    // A year of two digits is one of the last century, as scripts have it.
    let year = match i64::from(u16::from_be_bytes([high, low])) {
        year @ 0..100 => 1900 + year,
        year => year,
    };
    let hours = (days_before(year, month, i64::from(day))) * 24 + i64::from(hour);
    let seconds = (hours * 60 + i64::from(minute)) * 60 + i64::from(second);
    // A day that the month doesn't have is one of the next.
    let (_, own, _) = day_of(seconds.div_euclid(24 * 60 * 60));
    (own == month).then(|| nearest_f64(seconds * 1000))
}

/// The first bytes of what is packed, as many as a long text has.
fn unpacked(bytes: &[u8]) -> Vec<u8> {
    unpack(bytes, Wrapped::Zlib, usize_from_u64(LONGEST)).bytes
}

/// What is in a chunk with a text, and what that is about.
struct Told {
    about: String,
    text: Source,
    is_packed: bool,
}

/// Finds the text in a chunk of one of the three kinds that have one.
fn text_in(kind: Name, body: &Source) -> Done<Told> {
    let bytes = body.read(0, 1024)?;
    // Where the next part begins behind a 0, or the first one when there is none.
    let behind = |at: usize| find_byte(&bytes, 0, at).map_or(0, |end| end + 1);
    let about_end = behind(0);
    let (at, is_packed) = match &kind {
        b"tEXt" => (about_end, false),
        b"zTXt" => (about_end + 1, true),
        // Whether it is packed, and how. Then come its language, and what it is about in that one, which both end with 0.
        _ => (behind(behind(about_end + 2)), bytes.get(about_end) == Some(&1)),
    };
    Ok(Told {
        about: text_of(&bytes),
        text: body.from(at as u64),
        is_packed,
    })
}

impl Format for Png {
    fn behind(&self) -> Done<Option<Source>> {
        Ok(self.1.clone())
    }

    fn bare(&self, look: &Look) -> Done<Vec<Edit>> {
        let source = &self.0;
        let mut exif = (!is_plain(look)).then(|| chunk_of(*b"eXIf", &small_exif(look)));
        let (mut edits, mut end, mut is_whole, mut chunks) = (Vec::new(), 0, false, Chunks::of(source));
        while let Some(Chunk { name, at, length, .. }) = chunks.next()? {
            if &name == b"IDAT"
                && let Some(exif) = exif.take()
            {
                edits.push(Edit::new(at, 0, exif));
            }
            if !is_needed(name) {
                edits.push(cut(at, length));
            }
            (end, is_whole) = (at + length, &name == b"IEND");
        }
        if !is_whole {
            return Err(damaged());
        }
        // The last chunk has nothing in it, whatever it says.
        if end < source.size {
            edits.push(cut(end, source.size - end));
        }
        Ok(edits)
    }

    /// The `edits`, and the new sums of the chunks that they are in.
    fn sealed(&self, mut edits: Vec<Edit>) -> Done<Vec<Edit>> {
        let source = &self.0;
        let (mut sums, mut is_whole, mut chunks) = (Vec::new(), false, Chunks::of(source));
        while let Some(Chunk { name, at, length, .. }) = chunks.next()? {
            is_whole = &name == b"IEND";
            let sum_at = at + length - 4;
            let inside = edits.iter().filter(|edit| edit.at >= at + 8 && edit.end() <= sum_at);
            let inside: Vec<Edit> = inside.cloned().collect();
            if inside.is_empty() {
                continue;
            }
            let mut summed = source.read(at + 4, length - 8)?;
            put_in(&mut summed, at + 4, inside);
            sums.push(Edit::new(sum_at, 4, sum_of(&summed)));
        }
        // Where the length of a chunk is wrong, all that comes behind it is, too.
        if !is_whole {
            return Err(damaged());
        }
        edits.extend(sums);
        Ok(edits)
    }
}

fn chunk_of(name: Name, body: &[u8]) -> Vec<u8> {
    let named = [&name, body].concat();
    let sum = sum_of(&named);
    [number_bytes(body.len() as u64, 4, false), named, sum].concat()
}

fn sum_of(bytes: &[u8]) -> Vec<u8> {
    crc32(bytes).to_be_bytes().to_vec()
}
