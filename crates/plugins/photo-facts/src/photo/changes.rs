//! What has to change in the file of a photo so that it says less, or something else. The picture itself stays as it is.

use super::directories::{Directory, LONGEST};
use super::edit::{Edit, Span, damaged, filled, in_order};
use super::erase::{erased, without};
use super::exif::main;
use super::found::{RAW, Said};
use super::source::{PART, goes_on};
use super::when::{ClockTime, DAY, clock_time_in, with_time};
use super::{Photo, all_said, datasets_of, look_of, properties_of};
use glint_plugin::fault::Done;
use glint_plugin::js;
use glint_plugin::letters::is_word;

/// The times in EXIF: when the file was changed, when the photo was taken, and when it was made digital.
const TIMES_IN_MAIN: [u16; 1] = [0x0132];
const TIMES_IN_SHOT: [u16; 2] = [0x9003, 0x9004];

/// What they are called in XMP.
const TIMES_IN_XMP: [&str; 7] = [
    "exif:DateTimeOriginal",
    "exif:DateTimeDigitized",
    "xmp:CreateDate",
    "xmp:ModifyDate",
    "xmp:MetadataDate",
    "photoshop:DateCreated",
    "tiff:DateTime",
];

/// The numbers of the days in IPTC, each with that of the time that belongs to it: taken, and made digital.
const TIMES_IN_IPTC: [[u8; 2]; 2] = [[55, 60], [62, 63]];

/// How far apart two times can be, in milliseconds, that a camera has written for one photo.
const NEAR: f64 = 60_000.0;

/// Whether something with this name in XMP or in IPTC says where a photo was taken, or one that was put into it.
#[must_use]
pub fn is_place(name: &str) -> bool {
    /// What the names begin with.
    const PLACES: [&str; 8] = [
        "exif:GPS",
        "photoshop:City",
        "photoshop:State",
        "photoshop:Country",
        "Iptc4xmpCore:Location",
        "Iptc4xmpCore:CountryCode",
        "Iptc4xmpExt:Location",
        "xmpDM:shotLocation",
    ];
    name.split('/').any(|own| {
        let is_known = PLACES.iter().any(|place| own.starts_with(place));
        is_known || is_of_drone(own) || names_degrees(own)
    })
}

/// Drones also say how high they flew and what they aimed at.
fn is_of_drone(name: &str) -> bool {
    let own = name.strip_prefix("drone-").and_then(|own| own.split_once(':'));
    own.is_some_and(|(maker, own)| {
        let begins = ["Gps", "LRFTarget", "AbsoluteAltitude", "RelativeAltitude"];
        !maker.is_empty() && maker.chars().all(is_word) && begins.iter().any(|begin| own.starts_with(*begin))
    })
}

/// Whoever else has a name of their own for degrees. One of them writes a letter too many.
fn names_degrees(name: &str) -> bool {
    let own = name.split_once(':').filter(|(space, _)| !space.is_empty());
    let word = own.and_then(|(_, own)| own.split(|letter| !is_word(letter)).next());
    word.is_some_and(|word| {
        ["Latitude", "Longitude", "Longtitude"]
            .iter()
            .any(|degrees| word.contains(degrees))
    })
}

/// What has to change so that a photo doesn't say any more where it was taken.
pub fn without_place(photo: &Photo) -> Done<Vec<Edit>> {
    let mut edits = Vec::new();
    all_said(photo, &mut |said| {
        edits.extend(place_in(said)?);
        Ok(true)
    })?;
    real(photo, edits)
}

/// Whether a photo says where it was taken. The others in the file are read only when the photo itself doesn't say it.
pub fn says_place(photo: &Photo) -> Done<bool> {
    let mut is_said = false;
    all_said(photo, &mut |said| {
        is_said = !place_in(said)?.is_empty();
        Ok(!is_said)
    })?;
    Ok(is_said)
}

fn place_in(said: &Said) -> Done<Vec<Edit>> {
    let mut edits = Vec::new();
    for exif in &said.exif {
        // Many cameras write this directory always, and in it only the number of its version, which is 0.
        let says = |place: &&Directory| place.entries.keys().any(|tag| *tag != 0);
        let Some(place) = exif.place.as_ref().filter(says) else {
            continue;
        };
        edits.extend(erased(Some(place)));
        if let Some(own) = &exif.main {
            edits.extend(without(own, |tag| tag == main::PLACE)?);
        }
    }
    let in_xmp = properties_of(said)?
        .into_iter()
        .filter(|own| is_place(&own.property.name));
    edits.extend(in_xmp.map(|own| filled(own.at, own.length, b' ')));
    let in_iptc = datasets_of(said)?.into_iter().filter(|own| is_place(&own.name));
    edits.extend(in_iptc.map(|own| filled(own.at, own.length, b' ')));
    Ok(edits)
}

/// What has to change so that nothing is left but the picture. Nothing can, for a raw file.
pub fn without_all(photo: &Photo) -> Done<Vec<Edit>> {
    if photo.format == RAW {
        return Ok(Vec::new());
    }
    real(photo, photo.format_of_file.bare(&look_of(photo)?)?)
}

/// What has to change so that a photo that says it was `taken` then says that it was at the `right` time. All times in it that are
/// the same go along. Another one was written later, by a program on a PC whose clock was right.
pub fn with_taken(photo: &Photo, taken: ClockTime, right: ClockTime) -> Done<Vec<Edit>> {
    let mut edits = Vec::new();
    all_said(photo, &mut |said| {
        for spans in times_in(said)? {
            edits.extend(moved(photo, &spans, taken, right)?);
        }
        Ok(true)
    })?;
    real(photo, edits)
}

/// What has to change for one time, which stands in these places.
fn moved(photo: &Photo, spans: &[Span], taken: ClockTime, right: ClockTime) -> Done<Vec<Edit>> {
    let mut texts = Vec::new();
    for span in spans {
        // No time is longer.
        texts.push(latin(&photo.source.read(span.at, span.length.min(LONGEST))?));
    }
    let text = texts.join(" ");
    let Some(time) = clock_time_in(&text) else {
        return Ok(Vec::new());
    };
    let is_day = text.bytes().filter(u8::is_ascii_digit).count() == 8;
    let apart = time - if is_day { (taken / DAY).floor() * DAY } else { taken };
    if apart.abs() > NEAR {
        return Ok(Vec::new());
    }
    let moved = with_time(&text, if is_day { right } else { right + apart });
    let (then, now): (Vec<char>, Vec<char>) = (text.chars().collect(), moved.chars().collect());
    let (mut edits, mut from) = (Vec::new(), 0);
    for (span, text) in spans.iter().zip(&texts) {
        let length = text.chars().count();
        // What is behind the time stays. If more is said to belong to it than does, that is another one.
        let mut to = from + length;
        while to > from && now[to - 1] == then[to - 1] {
            to -= 1;
        }
        let data = now[from..to]
            .iter()
            .map(|letter| u8::try_from(u32::from(*letter)).unwrap_or(b'?'));
        edits.push(Edit::new(span.at, (to - from) as u64, data.collect()));
        from += length + 1;
    }
    Ok(edits)
}

/// Bytes as a text with a letter for each.
fn latin(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| char::from(*byte)).collect()
}

/// Where the times stand. One in IPTC is in two pieces, the day and the time.
fn times_in(said: &Said) -> Done<Vec<Vec<Span>>> {
    let mut times = Vec::new();
    for exif in &said.exif {
        times.extend(spans_of(exif.main.as_ref(), &TIMES_IN_MAIN).map(|span| vec![span]));
        times.extend(spans_of(exif.shot.as_ref(), &TIMES_IN_SHOT).map(|span| vec![span]));
    }
    times.extend(said.created.iter().map(|created| {
        vec![Span {
            at: created.start,
            length: created.size,
        }]
    }));
    for own in properties_of(said)? {
        if TIMES_IN_XMP.contains(&&*own.property.name)
            && let Some(value) = own.property.values.first()
        {
            times.push(vec![Span {
                at: own.value_at,
                length: js::length(value) as u64,
            }]);
        }
    }
    let datasets = datasets_of(said)?;
    times.extend(TIMES_IN_IPTC.iter().map(|numbers| {
        let own = numbers
            .iter()
            .filter_map(|number| datasets.iter().find(|own| own.number == *number));
        own.map(|own| Span {
            at: own.at,
            length: own.length,
        })
        .collect()
    }));
    Ok(times)
}

fn spans_of(directory: Option<&Directory>, tags: &'static [u16]) -> impl Iterator<Item = Span> {
    directory.into_iter().flat_map(move |own| {
        let found = tags.iter().filter_map(|tag| own.entries.get(tag));
        found.map(|entry| Span {
            at: own.block.source.start + entry.at,
            length: entry.length,
        })
    })
}

/// Those of the `edits` that make a difference, and what else has to be right in the file then.
fn real(photo: &Photo, edits: Vec<Edit>) -> Done<Vec<Edit>> {
    let mut changes = Vec::new();
    for edit in in_order(edits) {
        if edit.end() > photo.source.size {
            return Err(damaged());
        }
        if makes_a_difference(photo, &edit)? {
            changes.push(edit);
        }
    }
    if changes.is_empty() {
        return Ok(changes);
    }
    photo.format_of_file.sealed(changes)
}

fn makes_a_difference(photo: &Photo, edit: &Edit) -> Done<bool> {
    if edit.size() != edit.length {
        return Ok(true);
    }
    let mut at = 0;
    while at < edit.length {
        goes_on()?;
        if photo.source.read(edit.at + at, PART.min(edit.length - at))? != *edit.bytes(at, PART) {
            return Ok(true);
        }
        at += PART;
    }
    Ok(false)
}
