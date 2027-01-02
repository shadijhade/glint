//! Writes a document as a file. Most of its objects are packed together, and so is the table that says where they are: readers
//! have known that since 2003.

use super::draft::Draft;
use super::filters::packed;
use super::stream::Stream;
use super::table::{bytes_of, width_of};
use super::value::{Dict, Key, Ref, Value, list, name, text};
use glint_num::nearest_f64;
use glint_plugin::fault::{Done, Fault};
use glint_plugin::{js, say};
use std::collections::HashMap;
use std::io::Write as _;
use std::sync::Arc;

/// What the table says of an object: of which kind that is, where it is in the file or in which pack, and at which place there.
type Row = (u8, u64, u8);

/// The kinds of rows.
const IN_FILE: u8 = 1;
const IN_PACK: u8 = 2;

/// How many objects go into a pack.
const MOST_PACKED: usize = 200;

/// The second line has bytes that no text has, so that nobody takes the file for one.
const HEAD: &[u8] = b"%PDF-1.7\n%\xe2\xe3\xcf\xd3\n";

/// What ends an object with a stream.
const TAIL: &[u8] = b"\nendstream\nendobj\n";

/// What comes after one another in the file: some bytes, or those of a stream.
enum Piece<'a> {
    Bytes(&'a [u8]),
    Stream(&'a Stream),
}

/// Gives the bytes of the file to `each`, one part after another.
pub fn write(draft: &Draft, each: &mut dyn FnMut(&[u8]) -> Done) -> Done {
    pieces_of(draft, &mut |piece| match piece {
        Piece::Bytes(bytes) => each(bytes),
        Piece::Stream(stream) => {
            // Its length stands before them already, and what comes behind has its place by that.
            let (size, mut written) = (stream.size()?, 0);
            stream.parts(&mut |part| {
                written += part.len() as u64;
                each(part)
            })?;
            if written == size {
                Ok(())
            } else {
                Err(Fault::said(say!("A file has changed while it was read. Try it again")))
            }
        }
    })
}

/// How many bytes the file will have.
pub fn written_size(draft: &Draft) -> Done<u64> {
    let mut size = 0;
    pieces_of(draft, &mut |piece| {
        size += match piece {
            Piece::Bytes(bytes) => bytes.len() as u64,
            Piece::Stream(stream) => stream.size()?,
        };
        Ok(())
    })?;
    Ok(size)
}

/// The numbers that objects get in the file, in the order in which others lead to them.
struct Numbers<'a> {
    draft: &'a Draft,
    known: HashMap<Key, u64>,
    /// The object of each number. There is none for what the writer adds itself, and nothing has the number 0.
    all: Vec<Option<Ref>>,
}

impl Numbers<'_> {
    /// The number of the object that is written for a reference, if any is.
    fn of(&mut self, reference: &Ref) -> Option<u64> {
        let place = self.draft.place_of(reference)?;
        let next = self.all.len() as u64;
        let number = *self.known.entry(place.key()).or_insert(next);
        if number == next {
            self.all.push(Some(place));
        }
        Some(number)
    }

    fn add(&mut self) -> usize {
        self.all.push(None);
        self.all.len() - 1
    }
}

/// The file as far as it is written.
struct Writing<'a> {
    numbers: Numbers<'a>,
    rows: Vec<Row>,
    /// How many bytes there are until now.
    at: u64,
    each: &'a mut dyn FnMut(Piece<'_>) -> Done,
}

impl Writing<'_> {
    fn row(&mut self, number: usize, row: Row) {
        if self.rows.len() <= number {
            self.rows.resize(number + 1, (0, 0, 0));
        }
        self.rows[number] = row;
    }

    /// Writes an object that is a stream.
    fn stream(&mut self, number: usize, stream: &Stream) -> Done {
        self.row(number, (IN_FILE, self.at, 0));
        self.stream_as_it_is(number, stream)
    }

    fn stream_as_it_is(&mut self, number: usize, stream: &Stream) -> Done {
        let size = stream.size()?;
        let dict = stream
            .dict
            .and(&Dict::with([("Length", Value::Number(nearest_f64(size)))]));
        let mut head = format!("{number} 0 obj\n").into_bytes();
        serialize(
            &Value::Dict(dict),
            &mut |reference| self.numbers.of(reference),
            &mut head,
        )?;
        head.extend_from_slice(b"\nstream\n");
        (self.each)(Piece::Bytes(&head))?;
        (self.each)(Piece::Stream(stream))?;
        (self.each)(Piece::Bytes(TAIL))?;
        self.at += head.len() as u64 + size + TAIL.len() as u64;
        Ok(())
    }

    /// Writes other objects together. Before them stand their numbers, and where each begins.
    fn pack(&mut self, texts: &mut Vec<(usize, Vec<u8>)>) -> Done {
        let pack = self.numbers.add();
        let (mut head, mut at) = (Vec::new(), 0);
        for (index, (number, text)) in texts.iter().enumerate() {
            let _ = write!(head, "{number} {at} ");
            at += text.len() + 1;
            self.row(*number, (IN_PACK, pack as u64, u8::try_from(index).unwrap_or(u8::MAX)));
        }
        let dict = Dict::with([
            ("Type", name("ObjStm")),
            ("N", Value::Number(nearest_f64(texts.len()))),
            ("First", Value::Number(nearest_f64(head.len()))),
        ]);
        let all: Vec<&[u8]> = texts.iter().map(|(_, text)| &**text).collect();
        head.extend(all.join(&b'\n'));
        texts.clear();
        self.stream(pack, &packed(dict, head))
    }
}

fn pieces_of(draft: &Draft, each: &mut dyn FnMut(Piece<'_>) -> Done) -> Done {
    each(Piece::Bytes(HEAD))?;
    let numbers = Numbers {
        draft,
        known: HashMap::new(),
        all: vec![None],
    };
    let mut writing = Writing {
        numbers,
        rows: vec![(0, 0, 0)],
        at: HEAD.len() as u64,
        each,
    };
    for (_, value) in draft.trailer.iter() {
        if let Value::Ref(reference) = value {
            writing.numbers.of(reference);
        }
    }
    // There get to be more of them on the way, as each object can lead to others.
    let (mut texts, mut number) = (Vec::new(), 1);
    while let Some(reference) = writing.numbers.all.get(number).cloned() {
        if let Some(reference) = reference {
            match draft.value_of(&reference)? {
                Value::Stream(stream) => writing.stream(number, &stream)?,
                value => {
                    let mut text = Vec::new();
                    serialize(&value, &mut |reference| writing.numbers.of(reference), &mut text)?;
                    texts.push((number, text));
                }
            }
        }
        if texts.len() == MOST_PACKED {
            writing.pack(&mut texts)?;
        }
        number += 1;
    }
    if !texts.is_empty() {
        writing.pack(&mut texts)?;
    }
    finish(draft, writing)
}

/// Writes the table of where each object is, which has the trailer in it. It stands in itself, too.
fn finish(draft: &Draft, mut writing: Writing<'_>) -> Done {
    let (number, at) = (writing.numbers.add(), writing.at);
    writing.row(number, (IN_FILE, at, 0));
    let width = width_of(at);
    let rows = writing.rows.iter().flat_map(|(kind, place, index)| {
        let mut row = bytes_of(*place, width);
        row.insert(0, *kind);
        row.push(*index);
        row
    });
    let rows: Vec<u8> = rows.collect();
    let ids = [&draft.id, &draft.version].map(|id| text(Arc::clone(id)));
    let widths = [1, width, 1].map(|width| Value::Number(nearest_f64(width)));
    let table = draft.trailer.and(&Dict::with([
        ("ID", list(ids.to_vec())),
        ("Type", name("XRef")),
        ("Size", Value::Number(nearest_f64(writing.rows.len()))),
        ("W", list(widths.to_vec())),
    ]));
    writing.stream_as_it_is(number, &packed(table, rows))?;
    (writing.each)(Piece::Bytes(format!("startxref\n{at}\n%%EOF\n").as_bytes()))
}

/// Writes `value` as it stands in the file. `number_of` gives the number of an object that it stands for.
pub fn serialize(value: &Value, number_of: &mut dyn FnMut(&Ref) -> Option<u64>, out: &mut Vec<u8>) -> Done {
    match value {
        Value::Null => out.extend_from_slice(b"null"),
        Value::Bool(is) => out.extend_from_slice(if *is { b"true" } else { b"false" }),
        Value::Number(number) => out.extend(numeral(*number).bytes()),
        Value::Text(text) => {
            out.push(b'(');
            for byte in text.iter() {
                match byte {
                    b'\r' => out.extend_from_slice(b"\\r"),
                    b'\\' | b'(' | b')' => out.extend([b'\\', *byte]),
                    _ => out.push(*byte),
                }
            }
            out.push(b')');
        }
        Value::Name(name) => write_name(name, out),
        Value::Ref(reference) => match number_of(reference) {
            Some(number) => out.extend(format!("{number} 0 R").bytes()),
            None => out.extend_from_slice(b"null"),
        },
        Value::List(list) => {
            out.push(b'[');
            for (at, item) in list.iter().enumerate() {
                if at > 0 {
                    out.push(b' ');
                }
                serialize(item, number_of, out)?;
            }
            out.push(b']');
        }
        Value::Dict(dict) => {
            out.extend_from_slice(b"<<");
            // A key without a value is the same as none.
            for (key, item) in dict.iter().filter(|(_, item)| !item.is_null()) {
                write_name(key, out);
                out.push(b' ');
                serialize(item, number_of, out)?;
            }
            out.extend_from_slice(b">>");
        }
        Value::Stream(_) => {
            return Err(Fault::broken(
                "A stream is an object of its own, and only a reference to it can be in others",
            ));
        }
    }
    Ok(())
}

/// A number without an exponent, which PDF doesn't know.
fn numeral(number: f64) -> String {
    let text = js::text(number);
    if !text.contains('e') {
        text
    } else if number.abs() < 1.0 {
        let text = format!("{number:.10}");
        text.trim_end_matches('0').trim_end_matches('.').to_owned()
    } else {
        format!("{number:.0}")
    }
}

/// A name with all in it as a number that could end it.
fn write_name(name: &[u8], out: &mut Vec<u8>) {
    out.push(b'/');
    for byte in name {
        if byte.is_ascii_graphic() && !b"()<>[]{}/%#".contains(byte) {
            out.push(*byte);
        } else {
            let _ = write!(out, "#{byte:02x}");
        }
    }
}
