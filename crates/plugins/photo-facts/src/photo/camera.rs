//! What a photo was taken with, in the words that people have for it.

use super::answers::{self, Answers};
use super::bytes::part;
use super::directories::{Block, block_in, directory_at, numbers_in};
use super::exif::{Exif, exif_text, place_in, shot};
use super::found::Said;
use glint_plugin::fault::Done;
use glint_plugin::letters::{is_word, trimmed};
use glint_plugin::{format, js};

/// What a company calls itself beside its name.
const COMPANY: [&str; 13] = [
    "corporation",
    "corp",
    "company",
    "co",
    "ltd",
    "inc",
    "ag",
    "gmbh",
    "imaging",
    "optical",
    "camera",
    "computer",
    "techwin",
];

/// The range of a lens: how long it can be, and how wide it can open at both ends. Each directory has a number of its own for it.
const RANGE_IN_SHOT: u16 = 0xa432;
const RANGE_IN_MAIN: u16 = 0xc630;

/// What the camera is called, with its maker.
pub fn camera_of(answers: &Answers<'_>) -> Done<String> {
    let (make, model) = (answers.text(&answers::MAKE)?, answers.text(&answers::MODEL)?);
    let make = without_company(&make);
    // Many a model has the name of its maker in it already: "NIKON D850" by "NIKON CORPORATION".
    let own = model.to_lowercase();
    let is_named = make.split(' ').any(|word| own.starts_with(&word.to_lowercase()));
    Ok(if is_named {
        model
    } else {
        trimmed(&format!("{make} {model}")).to_owned()
    })
}

/// The name of a maker without what its company is: "NIKON" of "NIKON CORPORATION".
fn without_company(make: &str) -> &str {
    let is_between = |sign: char| matches!(sign, ' ' | ',');
    let mut at = 0;
    while let Some(begins) = make
        .get(at..)
        .and_then(|rest| rest.find(is_between))
        .map(|found| at + found)
    {
        let rest = make.get(begins..).unwrap_or_default();
        let word = rest.trim_start_matches(is_between);
        let is_it = |name: &str| {
            let own = word.get(..name.len()).is_some_and(|own| own.eq_ignore_ascii_case(name));
            own && !word.get(name.len()..).is_some_and(|rest| rest.starts_with(is_word))
        };
        // What a maker writes is in one line.
        let is_in_line = !word.contains(['\n', '\r', '\u{2028}', '\u{2029}']);
        if is_in_line && COMPANY.iter().any(|name| is_it(name)) {
            return make.get(..begins).unwrap_or_default();
        }
        at = make.len() - word.len();
    }
    make
}

/// What the lens is called, or how long and how wide it can be.
pub fn lens_of(said: &Said, answers: &Answers<'_>) -> Done<String> {
    let named = answers.text(&answers::LENS)?;
    if !named.is_empty() {
        return Ok(named);
    }
    let make = answers.text(&answers::MAKE)?;
    for exif in &said.exif {
        let mut lens = lens_in_notes(exif, &make)?;
        if lens.is_empty() {
            lens = range_text(&range_in(exif)?);
        }
        if !lens.is_empty() {
            return Ok(lens);
        }
    }
    Ok(String::new())
}

fn range_in(exif: &Exif) -> Done<Vec<f64>> {
    let range = numbers_in(exif.shot.as_ref(), RANGE_IN_SHOT)?;
    if range.is_empty() {
        numbers_in(exif.main.as_ref(), RANGE_IN_MAIN)
    } else {
        Ok(range)
    }
}

/// Looks for the lens in the makers' own notes, where it stood before EXIF had a place for it. Four of them can be read.
fn lens_in_notes(exif: &Exif, make: &str) -> Done<String> {
    let notes = exif
        .shot
        .as_ref()
        .and_then(|own| Some((&own.block, own.entries.get(&shot::NOTES)?)));
    let Some((block, notes)) = notes else {
        return Ok(String::new());
    };
    let own = block.source.from(notes.at);
    let sign = own.read(0, 10)?;
    if part(make.as_bytes(), 0, 5).eq_ignore_ascii_case(b"canon") {
        return exif_text(directory_at(block, notes.at)?.as_ref(), 0x0095);
    }
    if sign.starts_with(b"Panasonic") {
        return exif_text(directory_at(block, notes.at + 12)?.as_ref(), 0x0051);
    }
    if sign.starts_with(b"Nikon\0\x02") {
        let directory = match block_in(&own.from(10))? {
            Some(inside) => directory_at(&inside, inside.first)?,
            None => None,
        };
        return Ok(range_text(&numbers_in(directory.as_ref(), 0x0084)?));
    }
    // Olympus has the lens in a directory of its own. The places in these notes count from where they begin.
    let begins = match &sign[..] {
        sign if sign.starts_with(b"OLYMPUS\0") => 12,
        sign if sign.starts_with(b"OM SYSTEM") => 16,
        _ => return Ok(String::new()),
    };
    let block = Block {
        source: own,
        ..block.clone()
    };
    let notes = directory_at(&block, begins)?;
    exif_text(
        directory_at(&block, place_in(notes.as_ref(), 0x2010)?)?.as_ref(),
        0x0203,
    )
}

/// "24-70 mm f/2.8" or "18-55 mm f/3.5-5.6". It is empty when nobody knows how long the lens is.
fn range_text(range: &[f64]) -> String {
    let both = |at: usize| {
        let mut ends: Vec<f64> = Vec::new();
        for end in range
            .iter()
            .skip(at)
            .take(2)
            .filter(|end| **end > 0.0 && end.is_finite())
        {
            if !ends.iter().any(|own| own.to_bits() == end.to_bits()) {
                ends.push(*end);
            }
        }
        ends.iter()
            .map(|end| format::number(*end, 1))
            .collect::<Vec<String>>()
            .join("-")
    };
    let (length, opening) = (both(0), both(2));
    match (length.is_empty(), opening.is_empty()) {
        (true, _) => String::new(),
        (_, true) => format!("{length} mm"),
        _ => format!("{length} mm f/{opening}"),
    }
}

/// "1/250 s", "f/2.8" and "ISO 400", as many of them as the photo says.
pub fn exposure_of(answers: &Answers<'_>) -> Done<String> {
    let parts = [
        time_of(answers)?.map(time_text),
        aperture_of(answers)?.map(aperture_text),
        iso_of(answers)?.map(|iso| format!("ISO {}", js::text(iso))),
    ];
    Ok(parts.into_iter().flatten().collect::<Vec<String>>().join(", "))
}

/// How long it took, in seconds. Some cameras say it only as the power of a half.
pub fn time_of(answers: &Answers<'_>) -> Done<Option<f64>> {
    let power = answers.number(&answers::TIME_AS_POWER)?;
    let time = positive(answers.number(&answers::TIME)?);
    Ok(time.or_else(|| positive(power.map(|power| (-power).exp2()))))
}

/// How wide the lens was open, as photographers count it.
pub fn aperture_of(answers: &Answers<'_>) -> Done<Option<f64>> {
    let power = answers.number(&answers::APERTURE_AS_POWER)?;
    let aperture = positive(answers.number(&answers::APERTURE)?);
    Ok(aperture.or_else(|| positive(power.map(|power| (power / 2.0).exp2()))))
}

/// How sensitive it was. The first number has only two bytes, and the greatest stands for one that is too large for them.
pub fn iso_of(answers: &Answers<'_>) -> Done<Option<f64>> {
    const TOO_LARGE: f64 = 65_535.0;
    let iso = positive(answers.number(&answers::ISO)?);
    if iso.is_none_or(|iso| iso.to_bits() != TOO_LARGE.to_bits()) {
        return Ok(iso);
    }
    for places in [&answers::ISO_OF_OUTPUT, &answers::ISO_ADVISED] {
        let found = answers.number(places)?;
        // A 0 isn't said at all.
        if let Some(found) = found {
            return Ok(Some(found).filter(|iso| *iso != 0.0));
        }
    }
    Ok(iso)
}

fn positive(number: Option<f64>) -> Option<f64> {
    number.filter(|number| *number > 0.0)
}

/// Long times are written as they are, and short ones as a part of a second.
#[must_use]
pub fn time_text(seconds: f64) -> String {
    if seconds < 0.3 {
        format!("1/{} s", js::text(js::round(1.0 / seconds)))
    } else {
        format!("{} s", format::number(seconds, 1))
    }
}

/// "f/2.8".
#[must_use]
pub fn aperture_text(aperture: f64) -> String {
    format!("f/{}", format::number(aperture, 1))
}
