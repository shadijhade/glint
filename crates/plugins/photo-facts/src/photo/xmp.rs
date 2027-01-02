//! XMP: what a photo says of itself as XML. Programs write it, and some phones, beside EXIF or in its place.

use super::bytes::{find, find_byte, part, rest};
use super::source::{Source, goes_on};
use super::texts::text_of;
use glint_plugin::fault::Done;
use std::collections::HashMap;

/// Something that a photo says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Property {
    /// Its name, as `dc:title`. One that is a part of others has theirs before it: `xmpMM:History/stEvt:when`.
    pub name: String,
    /// Its text, or those of a list. There are none when it has only other properties in it.
    pub values: Vec<String>,
}

/// One that XMP says.
#[derive(Clone)]
pub struct Said {
    /// What it says.
    pub property: Property,
    /// Where all of it stands in the file.
    pub at: u64,
    /// How many bytes it has there.
    pub length: u64,
    /// Where the first of its texts stands.
    pub value_at: u64,
}

/// The most that is read. More than a few pages are only there when a program notes each of its steps.
const MOST: u64 = 8 << 20;

/// How many bytes the names of all properties can have together. Those of the ones that a property is in are a part of its own,
/// so a file could be made to have any number of them.
const MOST_NAMES: usize = 16 << 20;

/// Who defined a property, and the name for that in this plugin. A file can choose its own: older ones have `xap`.
const SPACES: [(&[u8], &[u8]); 17] = [
    (b"adobe:ns:meta/", b"x"),
    (b"http://www.w3.org/1999/02/22-rdf-syntax-ns#", b"rdf"),
    (b"http://purl.org/dc/elements/1.1/", b"dc"),
    (b"http://ns.adobe.com/xap/1.0/", b"xmp"),
    (b"http://ns.adobe.com/xap/1.0/mm/", b"xmpMM"),
    (b"http://ns.adobe.com/xap/1.0/sType/ResourceEvent#", b"stEvt"),
    (b"http://ns.adobe.com/tiff/1.0/", b"tiff"),
    (b"http://ns.adobe.com/exif/1.0/", b"exif"),
    (b"http://ns.adobe.com/exif/1.0/aux/", b"aux"),
    (b"http://cipa.jp/exif/1.0/", b"exifEX"),
    (b"http://ns.adobe.com/photoshop/1.0/", b"photoshop"),
    (b"http://iptc.org/std/Iptc4xmpCore/1.0/xmlns/", b"Iptc4xmpCore"),
    (b"http://iptc.org/std/Iptc4xmpExt/2008-02-29/", b"Iptc4xmpExt"),
    (b"http://www.metadataworkinggroup.com/schemas/regions/", b"mwg-rs"),
    (b"http://ns.microsoft.com/photo/1.2/", b"MP"),
    (b"http://ns.microsoft.com/photo/1.2/t/RegionInfo#", b"MPRI"),
    (b"http://ns.microsoft.com/photo/1.2/t/Region#", b"MPReg"),
];

/// Whether something with this name is no property: the frame that all of them are in, and what says more about one.
fn is_frame(name: &[u8]) -> bool {
    let frames: [&[u8]; 4] = [b"rdf", b"x", b"xml", b"xmlns"];
    let begins = name.split(|byte| *byte == b':').next().unwrap_or_default();
    name == b"xmlns" || (begins.len() < name.len() && frames.contains(&begins))
}

/// What XML takes for a space. The last byte of an "à" would be one to others, too.
const fn is_space(byte: u8) -> bool {
    byte <= b' '
}

/// What a name is made of.
const fn is_of_name(byte: u8) -> bool {
    !is_space(byte) && !matches!(byte, b'"' | b'\'' | b'/' | b'<' | b'=' | b'>' | b'!' | b'?')
}

/// Where a run of these bytes ends that begins at `at`.
fn run(text: &[u8], at: usize, is_in: fn(u8) -> bool) -> usize {
    at + rest(text, at).iter().take_while(|byte| is_in(**byte)).count()
}

/// An attribute: where it stands with the spaces before it, its name, and its value without the quotes.
struct Attribute {
    from: usize,
    to: usize,
    name: (usize, usize),
    value: (usize, usize),
}

/// A piece of the text.
enum Token {
    /// A comment, an instruction, or a `<` that begins nothing.
    Nothing,
    /// The end of an element with this name.
    End((usize, usize)),
    /// Its beginning. It can be empty, and end there too.
    Begin {
        tag: (usize, usize),
        attributes: Vec<Attribute>,
        is_empty: bool,
    },
    Text,
}

/// Takes a text apart.
struct Tokens<'a> {
    text: &'a [u8],
    at: usize,
    /// From where on no comment ends any more, and no instruction does.
    has_end: [bool; 2],
}

impl Tokens<'_> {
    /// The next piece, where it begins, and where it ends.
    fn next(&mut self) -> Option<(Token, usize, usize)> {
        let from = self.at;
        let first = *self.text.get(from)?;
        let (token, to) = if first == b'<' {
            let found = self.aside(from).or_else(|| self.end(from)).or_else(|| self.begin(from));
            found.unwrap_or((Token::Nothing, from + 1))
        } else {
            let to = find_byte(self.text, b'<', from).unwrap_or(self.text.len());
            (Token::Text, to)
        };
        self.at = to;
        Some((token, from, to))
    }

    /// A comment or an instruction.
    fn aside(&mut self, from: usize) -> Option<(Token, usize)> {
        let kinds: [(&[u8], &[u8]); 2] = [(b"<!--", b"-->"), (b"<?", b"?>")];
        let (number, (begins, ends)) = kinds
            .into_iter()
            .enumerate()
            .find(|(_, (begins, _))| rest(self.text, from).starts_with(begins))?;
        if !self.has_end[number] {
            return None;
        }
        let end = find(self.text, ends, from + begins.len());
        self.has_end[number] = end.is_some();
        end.map(|end| (Token::Nothing, end + ends.len()))
    }

    fn end(&self, from: usize) -> Option<(Token, usize)> {
        if self.text.get(from + 1) != Some(&b'/') {
            return None;
        }
        let name = self.name(from + 2)?;
        let to = run(self.text, name.1, is_space);
        (self.text.get(to) == Some(&b'>')).then_some((Token::End(name), to + 1))
    }

    fn begin(&self, from: usize) -> Option<(Token, usize)> {
        let tag = self.name(from + 1)?;
        let (mut attributes, mut at) = (Vec::new(), tag.1);
        while let Some(attribute) = self.attribute(at) {
            at = attribute.to;
            attributes.push(attribute);
        }
        at = run(self.text, at, is_space);
        let is_empty = self.text.get(at) == Some(&b'/');
        at += usize::from(is_empty);
        let begin = Token::Begin {
            tag,
            attributes,
            is_empty,
        };
        (self.text.get(at) == Some(&b'>')).then_some((begin, at + 1))
    }

    fn name(&self, at: usize) -> Option<(usize, usize)> {
        let to = run(self.text, at, is_of_name);
        (to > at).then_some((at, to))
    }

    fn attribute(&self, from: usize) -> Option<Attribute> {
        let begins = run(self.text, from, is_space);
        let name = self.name(begins).filter(|_| begins > from)?;
        let sign = run(self.text, name.1, is_space);
        if self.text.get(sign) != Some(&b'=') {
            return None;
        }
        let quote_at = run(self.text, sign + 1, is_space);
        let quote = *self.text.get(quote_at).filter(|quote| matches!(quote, b'"' | b'\''))?;
        let end = find_byte(self.text, quote, quote_at + 1)?;
        Some(Attribute {
            from,
            to: end + 1,
            name,
            value: (quote_at + 1, end),
        })
    }
}

/// An element that isn't closed yet.
struct Open {
    /// As it stands in the file.
    tag: (usize, usize),
    at: usize,
    /// The property that it is, or else the one that it is in: an item of a list isn't one itself.
    property: Option<usize>,
    is_property: bool,
}

/// A property whose texts are still to come.
struct Begun {
    name: Vec<u8>,
    values: Vec<String>,
    value_at: usize,
}

/// A property as it was found in the bytes.
struct Found {
    name: Vec<u8>,
    values: Vec<String>,
    at: usize,
    length: usize,
    value_at: usize,
}

/// Puts the properties of a text together.
struct Reader<'a> {
    text: &'a [u8],
    /// What the names in the packet are called here.
    names: HashMap<&'a [u8], &'a [u8]>,
    begun: Vec<Begun>,
    open: Vec<Open>,
    /// How many elements are open with each name.
    count: HashMap<&'a [u8], usize>,
    found: Vec<Found>,
    /// How many bytes of names there is still room for.
    room: usize,
}

/// All that a piece of XMP says.
pub fn properties_in(source: &Source) -> Done<Vec<Said>> {
    let bytes = source.read(0, MOST)?;
    let found = Reader::of(&bytes).read()?;
    let said = found.into_iter().map(|found| Said {
        property: Property {
            name: text_of(&found.name),
            values: found.values,
        },
        at: source.start + found.at as u64,
        length: found.length as u64,
        value_at: source.start + found.value_at as u64,
    });
    Ok(said.collect())
}

impl<'a> Reader<'a> {
    fn of(text: &'a [u8]) -> Self {
        Self {
            text,
            names: names_in(text),
            begun: Vec::new(),
            open: Vec::new(),
            count: HashMap::new(),
            found: Vec::new(),
            room: MOST_NAMES,
        }
    }

    fn read(mut self) -> Done<Vec<Found>> {
        let mut tokens = Tokens {
            text: self.text,
            at: 0,
            has_end: [true; 2],
        };
        while let Some((token, from, to)) = tokens.next() {
            if self.room == 0 {
                break;
            }
            goes_on()?;
            match token {
                Token::Nothing => {}
                Token::End(tag) => self.end(tag, to),
                Token::Begin {
                    tag,
                    attributes,
                    is_empty,
                } => {
                    self.begin(tag, &attributes, from);
                    if is_empty {
                        self.end(tag, to);
                    }
                }
                Token::Text => self.says(from, to),
            }
        }
        Ok(self.found)
    }

    fn piece(&self, (from, to): (usize, usize)) -> &'a [u8] {
        part(self.text, from, to)
    }

    /// The name of something as it is called here.
    fn name_of(&self, own: (usize, usize)) -> Vec<u8> {
        let name = self.piece(own);
        let prefix = find_byte(name, b':', 0)
            .filter(|at| *at > 0)
            .map(|at| part(name, 0, at));
        let known = prefix.and_then(|prefix| Some((prefix, self.names.get(prefix)?)));
        known.map_or_else(
            || name.to_vec(),
            |(prefix, known)| [known, rest(name, prefix.len())].concat(),
        )
    }

    fn begin(&mut self, tag: (usize, usize), attributes: &[Attribute], at: usize) {
        let around = self.open.last().and_then(|open| open.property);
        let name = self.name_of(tag);
        let is_property = !is_frame(&name);
        let property = if is_property {
            let name = self.name_in(around, &name);
            self.begun.push(Begun {
                name,
                values: Vec::new(),
                value_at: 0,
            });
            Some(self.begun.len() - 1)
        } else {
            around
        };
        for attribute in attributes {
            let own = self.name_of(attribute.name);
            if is_frame(&own) {
                continue;
            }
            let name = self.name_in(property, &own);
            let (from, to) = attribute.value;
            let values = if to > from {
                vec![plain(&text_of(self.piece(attribute.value)))]
            } else {
                Vec::new()
            };
            self.found.push(Found {
                name,
                values,
                at: attribute.from,
                length: attribute.to - attribute.from,
                value_at: from,
            });
        }
        *self.count.entry(self.piece(tag)).or_default() += 1;
        self.open.push(Open {
            tag,
            at,
            property,
            is_property,
        });
    }

    /// The name of something in a property.
    fn name_in(&mut self, around: Option<usize>, name: &[u8]) -> Vec<u8> {
        let whole = match around {
            Some(around) => [&*self.begun[around].name, b"/", name].concat(),
            None => name.to_vec(),
        };
        self.room = self.room.saturating_sub(whole.len());
        whole
    }

    fn end(&mut self, tag: (usize, usize), at: usize) {
        // In a broken file, an element can end that never began, or never end.
        let name = self.piece(tag);
        if self.count.get(name).is_none_or(|count| *count == 0) {
            return;
        }
        while let Some(last) = self.open.pop() {
            let own = self.piece(last.tag);
            self.count.entry(own).and_modify(|count| *count -= 1);
            if last.is_property
                && let Some(property) = last.property.and_then(|property| self.begun.get(property))
            {
                self.found.push(Found {
                    name: property.name.clone(),
                    values: property.values.clone(),
                    at: last.at,
                    length: at - last.at,
                    value_at: property.value_at,
                });
            }
            if own == name {
                break;
            }
        }
    }

    fn says(&mut self, from: usize, to: usize) {
        let text_at = run(self.text, from, is_space);
        let Some(property) = self.open.last().and_then(|open| open.property) else {
            return;
        };
        if text_at >= to {
            return;
        }
        let value = plain(&text_of(self.piece((from, to))));
        let property = &mut self.begun[property];
        if property.value_at == 0 {
            property.value_at = text_at;
        }
        property.values.push(value);
    }
}

/// The names that a file has for those who define properties, and what these are called here.
fn names_in(text: &[u8]) -> HashMap<&[u8], &[u8]> {
    const SIGN: &[u8] = b"xmlns:";
    let (mut names, mut at) = (HashMap::new(), 0);
    while let Some(found) = find(text, SIGN, at) {
        let begins = found + SIGN.len();
        // Whatever follows: the next one can't begin before this.
        at = begins;
        // A space that the one before has taken isn't there any more.
        let is_apart = found
            .checked_sub(1)
            .and_then(|before| text.get(before))
            .is_some_and(|byte| is_space(*byte));
        let name_end = run(text, begins, is_of_name);
        let sign = run(text, name_end, is_space);
        if !is_apart || name_end == begins || text.get(sign) != Some(&b'=') {
            continue;
        }
        let quote = run(text, sign + 1, is_space);
        if !matches!(text.get(quote), Some(b'"' | b'\'')) {
            continue;
        }
        let end = run(text, quote + 1, |byte| !matches!(byte, b'"' | b'\''));
        let (prefix, uri) = (part(text, begins, name_end), part(text, quote + 1, end));
        let known = SPACES.iter().find(|(space, _)| *space == uri);
        names.insert(prefix, known.map_or(prefix, |(_, name)| *name));
        at = end;
    }
    names
}

/// As many letters as `#x10ffff` and `#1114111` have.
const LONGEST_ENTITY: usize = 8;

/// The text that a piece of XML stands for.
fn plain(xml: &str) -> String {
    let (mut text, mut left) = (String::with_capacity(xml.len()), xml);
    while let Some((before, after)) = left.split_once('&') {
        text.push_str(before);
        // None of those that are known here is longer.
        let end = after.bytes().take(LONGEST_ENTITY + 1).position(|byte| byte == b';');
        let letters = end.and_then(|end| Some((letter_of(after.get(..end)?)?, end)));
        if let Some((letter, end)) = letters {
            text.push(letter);
            left = after.get(end + 1..).unwrap_or_default();
        } else {
            text.push('&');
            left = after;
        }
    }
    text.push_str(left);
    text
}

/// The letter that stands between the signs of an entity: `amp`, `#228`, `#xe4`.
fn letter_of(name: &str) -> Option<char> {
    let number = |digits: &str, radix, most| {
        let is_number =
            (1..=most).contains(&digits.len()) && digits.bytes().all(|digit| char::from(digit).is_digit(radix));
        let code = is_number.then(|| u32::from_str_radix(digits, radix).ok()).flatten()?;
        (code <= 0x0010_ffff).then(|| char::from_u32(code).unwrap_or(char::REPLACEMENT_CHARACTER))
    };
    match name {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        _ => match name.strip_prefix("#x") {
            Some(digits) => number(digits, 16, 6),
            None => number(name.strip_prefix('#')?, 10, 7),
        },
    }
}
