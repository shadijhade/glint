//! What a PDF says of itself: its title, who wrote it, and which program made it when. It stands in two places, in a dictionary
//! and in XMP, and both have to say the same.

use super::draft::Draft;
use super::file::Pdf;
use super::filters::{filters_of, is_cut_off, unpack, unpacked};
use super::stream::Stream;
use super::text::{text_bytes, text_of, xml_of};
use super::value::{Dict, Value, dict_in, stream_in, text, value_in};
use super::walk::each_of;
use super::xmp::{DUBLIN_CORE, PDF, Property, XMP, escaped, texts_in, with_property};
use crate::picture::jpeg::bare_jpeg;
use crate::picture::jpeg2000::bare_jpeg2000;
use glint_plugin::fault::Done;
use glint_plugin::js;
use glint_plugin::letters::trimmed;
use std::collections::HashSet;

/// What a person can write there.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Words {
    /// Its title.
    Title,
    /// Who wrote it.
    Author,
    /// What it is about.
    Subject,
    /// Words by which it is found.
    Keywords,
}

/// All of these.
pub const WORDS: [Words; 4] = [Words::Title, Words::Author, Words::Subject, Words::Keywords];

/// What a PDF says of itself. A text that is empty isn't there.
#[derive(Clone, Debug, Default)]
pub struct About {
    /// What a person can write there, in the order of [`WORDS`].
    pub words: [String; 4],
    /// The program in which it was written.
    pub program: String,
    /// The program that made a PDF of that.
    pub maker: String,
    /// When it was made, in milliseconds since 1970.
    pub created: Option<f64>,
    /// When it was changed.
    pub changed: Option<f64>,
    /// Whether the two places say different things in the words, as a program has changed only one of them.
    pub is_mixed: bool,
}

impl About {
    /// What it says by one of the words.
    #[must_use]
    pub fn word(&self, what: Words) -> &str {
        &self.words[what as usize]
    }
}

/// How XMP holds a text: by itself, in a list of all languages, or as one of several, with or without an order.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Shape {
    Text,
    Alt,
    Seq,
    Bag,
}

/// Where something stands: its key in the dictionary, and its properties in XMP.
struct Place {
    key: &'static str,
    in_xmp: &'static [(&'static str, &'static str, Shape)],
}

const PROGRAM: Place = Place {
    key: "Creator",
    in_xmp: &[(XMP, "CreatorTool", Shape::Text)],
};
const MAKER: Place = Place {
    key: "Producer",
    in_xmp: &[(PDF, "Producer", Shape::Text)],
};
const CREATED: Place = Place {
    key: "CreationDate",
    in_xmp: &[(XMP, "CreateDate", Shape::Text)],
};
const CHANGED: Place = Place {
    key: "ModDate",
    in_xmp: &[(XMP, "ModifyDate", Shape::Text)],
};

impl Words {
    const fn place(self) -> Place {
        match self {
            Self::Title => Place {
                key: "Title",
                in_xmp: &[(DUBLIN_CORE, "title", Shape::Alt)],
            },
            Self::Author => Place {
                key: "Author",
                in_xmp: &[(DUBLIN_CORE, "creator", Shape::Seq)],
            },
            Self::Subject => Place {
                key: "Subject",
                in_xmp: &[(DUBLIN_CORE, "description", Shape::Alt)],
            },
            Self::Keywords => Place {
                key: "Keywords",
                in_xmp: &[(PDF, "Keywords", Shape::Text), (DUBLIN_CORE, "subject", Shape::Bag)],
            },
        }
    }
}

/// What programs keep for themselves all over a file, and what else tells where something in it comes from.
const TRACES: [&str; 3] = ["Metadata", "PieceInfo", "LastModified"];

/// What a PDF says of itself.
pub fn about_of(pdf: &Pdf) -> Done<About> {
    let info = dict_in(Some(&pdf.trailer()), "Info")?;
    let xml = xmp_in(Some(pdf.catalog()))?;
    let texts_of = |place: &Place| -> Done<Vec<String>> {
        let own = match value_in(info.as_ref(), place.key)? {
            Value::Text(own) => text_of(&own),
            _ => String::new(),
        };
        let mut texts = vec![own];
        for (space, name, _) in place.in_xmp {
            let property = Property {
                space,
                name: Some(name),
            };
            texts.push(texts_in(&xml, property).join("; "));
        }
        let texts = texts.iter().map(|text| trimmed(text).to_owned());
        Ok(texts.filter(|text| !text.is_empty()).collect())
    };
    let said = |place: &Place| -> Done<String> { Ok(texts_of(place)?.into_iter().next().unwrap_or_default()) };
    let mut about = About::default();
    for what in WORDS {
        let texts = texts_of(&what.place())?;
        about.is_mixed |= texts.iter().collect::<HashSet<_>>().len() > 1;
        about.words[what as usize] = texts.into_iter().next().unwrap_or_default();
    }
    about.program = said(&PROGRAM)?;
    about.maker = said(&MAKER)?;
    about.created = moment_in(&said(&CREATED)?);
    about.changed = moment_in(&said(&CHANGED)?);
    Ok(about)
}

/// Has a document say these `words` of itself, and that it was changed `now`. What isn't among them stays as it was.
pub fn change_about(draft: &mut Draft, words: &[(Words, String)], now: f64) -> Done {
    let moment = js::iso(now).unwrap_or_default();
    let mut info = Dict::default();
    for (what, own) in words {
        let value = if own.is_empty() {
            Value::Null
        } else {
            text(text_bytes(own))
        };
        info.set(what.place().key, value);
    }
    let seconds = moment.split('.').next().unwrap_or_default();
    let digits: String = seconds
        .chars()
        .filter(|sign| !matches!(sign, '-' | ':' | 'T'))
        .collect();
    info.set(CHANGED.key, text(text_bytes(&format!("D:{digits}Z"))));
    let held = draft.trailer.value("Info");
    if let Value::Ref(held) = &held {
        draft.edit(held, &info)?;
    } else {
        let info = draft.added(Value::Dict(info));
        draft.trailer.set("Info", info);
    }

    let root = dict_in(Some(&draft.trailer), "Root")?;
    let metadata = root.as_ref().map(|root| root.value("Metadata")).unwrap_or_default();
    let mut xml = xmp_in(root.as_ref())?;
    // Every reader looks into the dictionary, so a file without XMP does without it.
    let Value::Ref(place) = &metadata else { return Ok(()) };
    if xml.is_empty() {
        return Ok(());
    }
    let words = words.iter().map(|(what, own)| (what.place(), own.as_str()));
    for (place, own) in words.chain([(CHANGED, moment.as_str())]) {
        for (space, name, shape) in place.in_xmp {
            let property = Property {
                space,
                name: Some(name),
            };
            let element = |rdf: &str| element_of(name, *shape, own, rdf);
            let element = (!own.is_empty()).then_some(&element as &dyn Fn(&str) -> String);
            xml = with_property(&xml, property, element);
        }
    }
    let dict = metadata.dict()?.unwrap_or_default();
    draft.set(place, Value::Stream(Stream::of(dict, xml.into_bytes())));
    Ok(())
}

/// Has a document say nothing of itself, and neither anything in it, such as a picture.
pub fn drop_about(draft: &mut Draft) -> Done {
    draft.trailer.remove("Info");
    draft.id = draft.version.clone();
    each_of(draft, |reference, value| {
        if let Value::Stream(stream) = value
            && let Some(photo) = bare_photo(stream)?
        {
            draft.set(reference, Value::Stream(photo));
        }
        let dict = match value {
            Value::Stream(stream) => &stream.dict,
            Value::Dict(dict) => dict,
            _ => return Ok(()),
        };
        if TRACES.iter().any(|key| dict.has(key)) {
            draft.edit(reference, &Dict::with(TRACES.map(|key| (key, Value::Null))))?;
        }
        Ok(())
    })
}

/// What takes out of a photo all that it says of itself.
type Bares = fn(&[u8]) -> Vec<u8>;

/// The same by the filter that stands for its kind.
const BARE: [(&str, Bares); 2] = [("DCTDecode", bare_jpeg), ("JPXDecode", bare_jpeg2000)];

/// The photo in `stream` without what a camera and other programs have written into it. It is made again when the file is written,
/// as there can be more of them than there is memory for.
fn bare_photo(stream: &Stream) -> Done<Option<Stream>> {
    let filters = filters_of(&stream.dict)?;
    let Some(last) = filters.last() else { return Ok(None) };
    let Some((_, bare)) = BARE.iter().find(|(name, _)| last.is(name)) else {
        return Ok(None);
    };
    let (bytes, left) = unpack(stream, None)?;
    // Of a photo that was unpacked up to the limit, this can be only the beginning.
    if left.len() > 1 || (left.len() < filters.len() && is_cut_off(&bytes)) {
        return Ok(None);
    }
    let size = bare(&bytes).len() as u64;
    let changes = Dict::with([
        ("Filter", Value::Name(last.name.clone())),
        ("DecodeParms", last.options.clone().map_or(Value::Null, Value::Dict)),
    ]);
    let (own, bare) = (stream.clone(), *bare);
    let make = move || Ok(bare(&unpack(&own, None)?.0));
    Ok(Some(Stream::made(stream.dict.and(&changes), size, Box::new(make))))
}

/// What stands in XMP, or an empty text when there is none.
fn xmp_in(catalog: Option<&Dict>) -> Done<String> {
    let stream = stream_in(catalog, "Metadata")?;
    let bytes = stream.map_or(Ok(None), |stream| unpacked(&stream))?;
    Ok(bytes.map(|bytes| xml_of(&bytes)).unwrap_or_default())
}

/// `text` as an element of XMP, whose own words begin with `rdf`.
fn element_of(name: &str, shape: Shape, text: &str, rdf: &str) -> String {
    let (kind, language) = match shape {
        Shape::Text => return format!("<own:{name}>{}</own:{name}>", escaped(text)),
        Shape::Alt => ("Alt", " xml:lang=\"x-default\""),
        Shape::Seq => ("Seq", ""),
        Shape::Bag => ("Bag", ""),
    };
    // What separates several authors or keywords in one text.
    let separators: &[char] = match shape {
        Shape::Seq => &[';'],
        Shape::Bag => &[',', ';'],
        Shape::Text | Shape::Alt => &[],
    };
    let parts: Vec<&str> = if separators.is_empty() {
        vec![text]
    } else {
        text.split(separators)
            .map(trimmed)
            .filter(|part| !part.is_empty())
            .collect()
    };
    let items = parts
        .iter()
        .map(|part| format!("<{rdf}:li{language}>{}</{rdf}:li>", escaped(part)));
    let items: String = items.collect();
    format!("<own:{name}><{rdf}:{kind}>{items}</{rdf}:{kind}></own:{name}>")
}

/// A moment as PDF has it, `D:20261223140506+09'00'`, or XMP, `2026-12-23T14:05:06+09:00`. All behind the year can be missing.
fn moment_in(text: &str) -> Option<f64> {
    let mut left = text.strip_prefix("D:").unwrap_or(text);
    let mut take = |count: usize, before: &[char]| -> Option<String> {
        let own = left.strip_prefix(before).unwrap_or(left);
        let digits = own
            .get(..count)
            .filter(|digits| digits.bytes().all(|digit| digit.is_ascii_digit()));
        // What stands before the digits can be there without them.
        left = digits.map_or(own, |digits| own.get(digits.len()..).unwrap_or_default());
        digits.map(str::to_owned)
    };
    let year = take(4, &[])?;
    let (month, day) = (take(2, &['-']), take(2, &['-']));
    let (hour, minute, second) = (take(2, &['T']), take(2, &[':']), take(2, &[':']));
    if let Some(parts) = left.strip_prefix('.') {
        let behind = parts.trim_start_matches(|digit: char| digit.is_ascii_digit());
        left = if behind.len() < parts.len() { behind } else { left };
    }
    let sign = left.chars().next().filter(|sign| matches!(sign, '-' | '+' | 'Z'));
    left = left.strip_prefix(['-', '+', 'Z']).unwrap_or(left);
    let mut zone = |before: &[char]| -> Option<String> {
        let own = left.strip_prefix(before).unwrap_or(left);
        let digits = own
            .get(..2)
            .filter(|digits| digits.bytes().all(|digit| digit.is_ascii_digit()));
        left = digits.map_or(own, |_| own.get(2..).unwrap_or_default());
        digits.map(str::to_owned)
    };
    let (hours, minutes) = (zone(&[]), zone(&['\'', ':']));
    let or = |part: Option<String>, usual: &str| part.unwrap_or_else(|| usual.to_owned());
    // Without a sign it is the time where it is read.
    let zone = match sign {
        Some('Z') => "Z".to_owned(),
        Some(sign) => format!("{sign}{}:{}", or(hours, "00"), or(minutes, "00")),
        None => String::new(),
    };
    let (month, day) = (or(month, "01"), or(day, "01"));
    let (hour, minute, second) = (or(hour, "00"), or(minute, "00"), or(second, "00"));
    js::date(&format!("{year}-{month}-{day}T{hour}:{minute}:{second}{zone}"))
}
