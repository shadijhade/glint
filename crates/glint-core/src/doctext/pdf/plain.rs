//! A page as its text alone, in the operations that pdf-extract runs as they are meant.

use super::{inherited, numbers};
use glint_model::num::nearest_f32;
use pdf_extract::content::{Content, Operation};
use pdf_extract::{Dictionary, Document, Object, ObjectId, Stream};
use std::collections::{HashMap, HashSet};
use std::panic::catch_unwind;
use std::ptr;

/// Content past this much isn't read. In memory it takes some thirty times the room, and a worker has 1 GB. It is
/// maps and plans that have more, a page of text has a few KB.
const MAX_CONTENT: usize = 16 << 20;
/// Operations past this many are left out.
const MAX_OPERATIONS: usize = 1_000_000;
/// How deep forms are drawn in forms.
const DEEPEST: usize = 12;

/// The operation `operator` with `operands`.
pub(super) fn operation(operator: &str, operands: Vec<Object>) -> Operation {
    Operation::new(operator, operands)
}

/// A page's text alone.
pub(super) struct Plain {
    pub(super) operations: Vec<Operation>,
    /// Its fonts, by the names that `operations` have for them: other ones than the page's, which can have one name for
    /// two fonts, its own and a form's.
    pub(super) fonts: Dictionary,
    /// How many signs aren't in it, as their font can't be read.
    pub(super) left_out: usize,
}

impl Plain {
    /// The text of `page` that is in other fonts than the `unreadable` ones, called by their names in plain pages.
    pub(super) fn of(document: &Document, page: ObjectId, unreadable: &HashSet<Vec<u8>>) -> Self {
        let nothing = Dictionary::new();
        let resources = inherited(document, page, b"Resources").and_then(|entry| entry.as_dict().ok());
        let mut writer = Writer {
            document,
            page,
            unreadable,
            room: MAX_CONTENT,
            fonts_without_number: 0,
            drawing: Vec::new(),
            plain: Self {
                operations: Vec::new(),
                fonts: Dictionary::new(),
                left_out: 0,
            },
        };
        // Each stream is read once, and unpacked only as far as the page has room, so one that unpacks past
        // it costs the text after it, not the whole page.
        let mut content = Vec::new();
        for id in document.get_page_contents(page) {
            let Ok(stream) = document.get_object(id).and_then(Object::as_stream) else {
                continue;
            };
            let room = MAX_CONTENT.saturating_sub(content.len().saturating_add(1));
            if let Some(unpacked) = Writer::unpacked(stream, room) {
                content.extend_from_slice(&unpacked);
                content.push(b'\n');
            }
        }
        writer.add(&content, resources.unwrap_or(&nothing), false);
        writer.plain
    }
}

/// Writes a [`Plain`] page.
struct Writer<'a> {
    document: &'a Document,
    page: ObjectId,
    unreadable: &'a HashSet<Vec<u8>>,
    /// How much more content is read.
    room: usize,
    /// The fonts so far that are no objects of their own.
    fonts_without_number: usize,
    /// The forms that are being drawn, each by the one before it.
    drawing: Vec<&'a Stream>,
    plain: Plain,
}

impl<'a> Writer<'a> {
    /// Adds the text of `content`, which names the fonts and forms in `resources`. `legible` is whether the font set
    /// before it can be read.
    fn add(&mut self, content: &[u8], resources: &'a Dictionary, mut legible: bool) {
        let mut fonts: HashMap<Vec<u8>, Option<Vec<u8>>> = HashMap::new();
        let mut saved: Vec<bool> = Vec::new();
        for Operation { operator, operands } in self.decoded(content) {
            if self.plain.operations.len() >= MAX_OPERATIONS {
                break;
            }
            let are_numbers = || operands.iter().all(|operand| operand.as_float().is_ok());
            match (operator.as_str(), &*operands) {
                ("q", _) => {
                    saved.push(legible);
                    self.push("q", Vec::new());
                }
                ("Q", _) => {
                    // One too many would end what is around a form.
                    if let Some(before) = saved.pop() {
                        legible = before;
                        self.push("Q", Vec::new());
                    }
                }
                ("BT" | "ET" | "T*", _) => self.push(&operator, Vec::new()),
                ("cm" | "Tm", [_, _, _, _, _, _]) | ("Td" | "TD", [_, _]) | ("Tc" | "Tw" | "Tz" | "TL" | "Ts", [_])
                    if are_numbers() =>
                {
                    self.push(&operator, operands);
                }
                ("Tf", [Object::Name(name), size]) if size.as_float().is_ok() => {
                    let known = fonts.entry(name.clone()).or_insert_with(|| self.font(name, resources));
                    legible = known.is_some();
                    if let Some(name) = known {
                        self.push("Tf", vec![Object::Name(name.clone()), size.clone()]);
                    }
                }
                ("Tj", [Object::String(..)]) => self.show(operands, legible),
                ("TJ", [Object::Array(parts)]) => self.show(parts.clone(), legible),
                ("'", [Object::String(..)]) => {
                    self.push("T*", Vec::new());
                    self.show(operands, legible);
                }
                ("\"", [words, signs, text @ Object::String(..)])
                    if words.as_float().is_ok() && signs.as_float().is_ok() =>
                {
                    self.push("Tw", vec![words.clone()]);
                    self.push("Tc", vec![signs.clone()]);
                    self.push("T*", Vec::new());
                    self.show(vec![text.clone()], legible);
                }
                ("Do", [Object::Name(name)]) => self.draw(name, resources, legible),
                _ => {}
            }
        }
        for _ in saved {
            self.push("Q", Vec::new());
        }
    }

    /// The content of `stream`, unpacked, when it fits in `room`. None past it, or when the stream can't be read:
    /// zlib is the one filter that expands without bound, so it is read only up to the room.
    fn unpacked(stream: &Stream, room: usize) -> Option<Vec<u8>> {
        let filters = stream.filters().unwrap_or_default();
        if filters.is_empty() {
            // Nothing to unpack: it is taken as it is, if it fits.
            return (stream.content.len() <= room).then(|| stream.content.clone());
        }
        let flate = filters.iter().any(|filter| filter.eq_ignore_ascii_case(b"FlateDecode"));
        let content = if flate {
            // zlib alone, with no predictor, is read as it unpacks. Any other arrangement is unpacked whole by
            // the library first, which the room here is to stop.
            if filters.len() > 1 || predicts(stream) {
                return None;
            }
            unpacked_zlib(&stream.content, room)
        } else {
            stream.decompressed_content().ok()?
        };
        (content.len() <= room).then_some(content)
    }

    /// The operations of `content`, none when it can't be read.
    fn decoded(&mut self, content: &[u8]) -> Vec<Operation> {
        let room = self.room.checked_sub(content.len());
        // The parser panics on some pictures that are part of the content.
        let decoded = room.and_then(|_| catch_unwind(|| Content::decode(content)).ok()?.ok());
        self.room = room.unwrap_or(self.room);
        decoded.map_or_else(
            || {
                self.plain.left_out += content.len();
                Vec::new()
            },
            |content| content.operations,
        )
    }

    fn push(&mut self, operator: &str, operands: Vec<Object>) {
        self.plain.operations.push(operation(operator, operands));
    }

    /// Shows the strings in `parts`, which can have numbers between them that move the next one.
    fn show(&mut self, parts: Vec<Object>, legible: bool) {
        if legible {
            self.push("TJ", vec![Object::Array(parts)]);
        } else {
            let strings = parts.iter().filter_map(|part| part.as_str().ok());
            self.plain.left_out += strings.map(<[u8]>::len).sum::<usize>();
        }
    }

    /// What the font `name` of `resources` is called in the plain page. None for one that can't be read.
    fn font(&mut self, name: &[u8], resources: &Dictionary) -> Option<Vec<u8>> {
        let fonts = resources.get_deref(b"Font", self.document).and_then(Object::as_dict);
        let font = fonts.and_then(|fonts| fonts.get(name)).ok()?;
        let name = if let Object::Reference((number, generation)) = font {
            format!("F{number}.{generation}")
        } else {
            self.fonts_without_number += 1;
            format!("P{}.{}.{}", self.page.0, self.page.1, self.fonts_without_number)
        }
        .into_bytes();
        if self.unreadable.contains(&name) {
            return None;
        }
        self.plain.fonts.set(name.clone(), font.clone());
        Some(name)
    }

    /// Adds the text of the form `name` of `resources`, where it is drawn.
    fn draw(&mut self, name: &[u8], resources: &'a Dictionary, legible: bool) {
        let document = self.document;
        let drawn = resources.get_deref(b"XObject", document).and_then(Object::as_dict);
        let Ok(form) = drawn
            .and_then(|drawn| drawn.get_deref(name, document))
            .and_then(Object::as_stream)
        else {
            return;
        };
        let entry = |key| form.dict.get_deref(key, document).ok();
        // Others are pictures.
        let is_form = entry(b"Subtype").and_then(|subtype| subtype.as_name().ok()) == Some(b"Form");
        let draws_itself = self.drawing.iter().any(|around| ptr::eq(*around, form));
        if !is_form || draws_itself || self.drawing.len() == DEEPEST {
            return;
        }
        let Some(content) = Self::unpacked(form, self.room) else {
            return;
        };
        self.push("q", Vec::new());
        if let Some(matrix) = entry(b"Matrix").and_then(|matrix| numbers(document, matrix))
            && matrix.len() == 6
        {
            self.push(
                "cm",
                matrix
                    .into_iter()
                    .map(|number| Object::Real(nearest_f32(number)))
                    .collect(),
            );
        }
        // Old forms have the names of the page they are drawn on.
        let own = entry(b"Resources").and_then(|own| own.as_dict().ok());
        self.drawing.push(form);
        self.add(&content, own.unwrap_or(resources), legible);
        self.drawing.pop();
        self.push("Q", Vec::new());
    }
}

/// Whether the stream's decoder parameters ask for a PNG predictor, which the bounded zlib read doesn't undo (the
/// library's own unpacking applies it, and that is the unbounded one).
fn predicts(stream: &Stream) -> bool {
    stream
        .dict
        .get(b"DecodeParms")
        .and_then(Object::as_dict)
        .is_ok_and(|params| {
            params
                .get(b"Predictor")
                .is_ok_and(|predictor| predictor.as_i64().is_ok_and(|n| (10..=15).contains(&n)))
        })
}

/// The zlib content of `input`, unpacked, at most one byte past `room` (which the caller refuses). What was read is
/// kept even when the stream ends badly, as the library kept it: a damaged checksum leaves whole data behind.
fn unpacked_zlib(input: &[u8], room: usize) -> Vec<u8> {
    use std::io::Read as _;
    let limit = u64::try_from(room).unwrap_or(u64::MAX).saturating_add(1);
    let mut content = Vec::new();
    let read = flate2::read::ZlibDecoder::new(input)
        .take(limit)
        .read_to_end(&mut content);
    // A header that isn't zlib, as a raw deflate stream's: read the rest as deflate, as the library did. Whatever
    // decodes is kept; an error here only means less text.
    if read.is_err() && content.is_empty() && input.len() > 2 {
        let _ = flate2::read::DeflateDecoder::new(&input[2..])
            .take(limit)
            .read_to_end(&mut content);
    }
    content
}
