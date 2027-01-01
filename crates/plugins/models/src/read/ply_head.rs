//! The head of a PLY: which elements the file has, such as points and faces, and which numbers stand in each of them.

use super::kinds::Kind;
use super::text::text_of;
use super::{Source, broken};
use glint_num::saturating_usize;
use glint_plugin::fault::{Done, Fault};
use glint_plugin::{js, letters, say};

/// What the head of a file says.
#[derive(Debug, Clone)]
pub struct Head {
    /// How its numbers are written.
    pub written: Written,
    /// What is in it, one behind the other.
    pub elements: Vec<Element>,
    /// What programs have said in it.
    pub comments: Vec<String>,
    /// Where the numbers begin.
    pub size: u64,
}

/// How numbers are written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Written {
    /// As a text.
    Text,
    /// As bytes with the lowest one first.
    Little,
    /// As bytes with the highest one first.
    Big,
}

/// So many things of the same kind.
#[derive(Debug, Clone)]
pub struct Element {
    /// What they are called: "vertex", "face".
    pub name: String,
    /// How many there are.
    pub count: usize,
    /// What each of them has.
    pub properties: Vec<Property>,
}

/// A number, or a list of them.
#[derive(Debug, Clone)]
pub struct Property {
    /// What it is called.
    pub name: String,
    /// What kind of number it is.
    pub kind: Kind,
    /// What the number before a list is that says how long it is. Only a list has it.
    pub length: Option<Kind>,
}

impl Element {
    /// Where the property called `name` stands in a row.
    #[must_use]
    pub fn column(&self, name: &str) -> Option<usize> {
        self.properties.iter().position(|property| property.name == name)
    }

    /// Where those with these names stand.
    #[must_use]
    pub fn columns<const COUNT: usize>(&self, names: [&str; COUNT]) -> [Option<usize>; COUNT] {
        names.map(|name| self.column(name))
    }
}

/// The most bytes that a head can have.
const LONGEST: u64 = 1 << 18;

/// The head of a file, unless it is none.
pub fn head_of(source: &Source<'_>) -> Done<Head> {
    let bytes = source.bytes(0, LONGEST)?;
    let end = end_in(&bytes).filter(|_| bytes.starts_with(b"ply"));
    let Some((end, size)) = end else {
        return Err(Fault::said(say!("It isn't a 3D model")));
    };
    let mut head = Head {
        written: Written::Text,
        elements: Vec::new(),
        comments: Vec::new(),
        size: size as u64,
    };
    for line in text_of(&bytes[..end]).split(['\r', '\n']) {
        let mut words = line.split(letters::is_space).filter(|word| !word.is_empty());
        let (key, words) = (words.next().unwrap_or_default(), words.collect::<Vec<_>>());
        match key {
            "format" => head.written = written_by(words.first().copied())?,
            "comment" | "obj_info" => head.comments.push(words.join(" ")),
            "element" => {
                // A broken file can say any number. There can't be more of something than the file has bytes.
                let told = words.get(1).map(|count| js::number(count));
                let told = told.filter(|told| !told.is_nan()).unwrap_or(0.0);
                head.elements.push(Element {
                    name: words.first().copied().unwrap_or_default().to_owned(),
                    count: saturating_usize(told.min(source.item.size)),
                    properties: Vec::new(),
                });
            }
            "property" => {
                if let Some(element) = head.elements.last_mut() {
                    element.properties.push(property_by(&words)?);
                }
            }
            _ => {}
        }
    }
    Ok(head)
}

/// Where the line begins that ends a head, and where the next one does.
fn end_in(bytes: &[u8]) -> Option<(usize, usize)> {
    // What is blank in Windows' old code page.
    let is_blank = |byte: &u8| matches!(byte, b'\t' | 0x0b | 0x0c | b' ' | 0xa0);
    let mut begin = 0;
    loop {
        let line = &bytes[begin..];
        let length = line.iter().position(|byte| matches!(byte, b'\r' | b'\n'))?;
        let (line, rest) = line.split_at(length);
        let from = line.iter().position(|byte| !is_blank(byte)).unwrap_or(length);
        let behind = line[from..].strip_prefix(b"end_header");
        if behind.is_some_and(|behind| behind.iter().all(is_blank)) {
            let end = if rest.starts_with(b"\r\n") { 2 } else { 1 };
            return Some((begin, begin + length + end));
        }
        begin += length + 1;
    }
}

fn written_by(word: Option<&str>) -> Done<Written> {
    match word {
        Some("ascii") => Ok(Written::Text),
        Some("binary_little_endian") => Ok(Written::Little),
        Some("binary_big_endian") => Ok(Written::Big),
        word => Err(unknown(word)),
    }
}

/// Such as "float x", or "list uchar int `vertex_indices`".
fn property_by(words: &[&str]) -> Done<Property> {
    let word = |at: usize| words.get(at).copied();
    let named = |at: usize| word(at).unwrap_or_default().to_owned();
    if word(0) != Some("list") {
        return Ok(Property {
            kind: kind_of(word(0))?,
            length: None,
            name: named(1),
        });
    }
    Ok(Property {
        length: Some(kind_of(word(1))?),
        kind: kind_of(word(2))?,
        name: named(3),
    })
}

/// The kind with this name. Each has two.
fn kind_of(word: Option<&str>) -> Done<Kind> {
    Ok(match word {
        Some("char" | "int8") => Kind::Char,
        Some("uchar" | "uint8") => Kind::Uchar,
        Some("short" | "int16") => Kind::Short,
        Some("ushort" | "uint16") => Kind::Ushort,
        Some("int" | "int32") => Kind::Int,
        Some("uint" | "uint32") => Kind::Uint,
        Some("float" | "float32") => Kind::Float,
        Some("double" | "float64") => Kind::Double,
        word => return Err(unknown(word)),
    })
}

/// What is wrong with a `word` that has to say how numbers are written. Without one, the line ends before it.
fn unknown(word: Option<&str>) -> Fault {
    let Some(word) = word else { return broken() };
    Fault::said(say!(
        "Its numbers are written in a way that nobody knows: “{word}”",
        word = word
    ))
}
