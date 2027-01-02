//! Reads "winmail.dat" (MS-OXTNEF). Outlook packs a message and its files into one when it takes somebody for a user of
//! Outlook, and nobody else can open that.

use super::message::message_from;
use super::properties::{self, Inside, KeptFile, Properties, number_at, of_file, of_message, up_to_zero, value};
use crate::bytes::charsets::{text_in, text_in_page};
use crate::bytes::{Shared, long_at, short_at};
use crate::mail::message::Message;
use glint_plugin::fault::Done;
use std::collections::HashMap;
use std::rc::Rc;

const SIGNATURE: u32 = 0x223e_9f78;

/// Whether the bytes are such a file.
#[must_use]
pub fn is_tnef(bytes: &[u8]) -> bool {
    bytes.len() > 6 && long_at(bytes, 0) == Some(SIGNATURE)
}

/// The message in the bytes, or nothing if they are something else. It stands in so many others.
pub async fn read_tnef(bytes: &Shared, depth: usize) -> Done<Option<Message>> {
    if !is_tnef(bytes) {
        return Ok(None);
    }
    let kept = properties::Kept::Packed(Kept::of(bytes));
    Box::pin(message_from(&kept, depth)).await.map(Some)
}

/// The numbers of the parts that a message is packed into.
mod part {
    pub(super) const SUBJECT: u16 = 0x8004;
    pub(super) const TEXT: u16 = 0x800c;
    pub(super) const FILE_BYTES: u16 = 0x800f;
    pub(super) const FILE_NAME: u16 = 0x8010;
    pub(super) const FILE: u16 = 0x9002;
    pub(super) const PROPERTIES: u16 = 0x9003;
    pub(super) const PEOPLE: u16 = 0x9004;
    pub(super) const FILE_PROPERTIES: u16 = 0x9005;
    pub(super) const PAGE: u16 = 0x9007;
}

struct Value {
    kind: u16,
    bytes: Shared,
}

/// Values by the numbers of their properties.
#[derive(Clone)]
pub struct Values {
    values: Rc<HashMap<u16, Value>>,
    /// The code page of the older texts.
    page: u32,
}

/// The numbers of the properties that have others in sets of their own.
type Names = HashMap<(u32, u32), u16>;

/// A message that is packed, with all that belongs to it.
pub struct Kept {
    /// What is known of itself.
    pub properties: Properties,
    people: Vec<Values>,
    files: Vec<Values>,
    names: Names,
}

impl Kept {
    /// The message in the bytes.
    pub(super) fn of(packed: &Shared) -> Self {
        let (mut own, mut files, mut people): (HashMap<_, _>, Vec<HashMap<_, _>>, _) = Default::default();
        let (mut names, mut page) = (Names::new(), 1_252);
        let old = |bytes: Shared| Value {
            kind: value::OLD_TEXT,
            bytes,
        };
        for (id, bytes) in parts_in(packed) {
            match (id, files.last_mut()) {
                // A file begins with a part that says so, and what comes behind belongs to it.
                (part::FILE, _) => files.push(HashMap::new()),
                (part::PAGE, _) => page = Cursor::of(bytes).take_number(),
                (part::SUBJECT, _) => {
                    own.insert(of_message::SUBJECT, old(bytes));
                }
                (part::TEXT, _) => {
                    own.insert(of_message::PLAIN, old(bytes));
                }
                (part::FILE_NAME, Some(file)) => {
                    file.insert(of_file::SHORT_NAME, old(bytes));
                }
                (part::FILE_BYTES, Some(file)) => {
                    let kind = value::BYTES;
                    file.insert(of_file::DATA, Value { kind, bytes });
                }
                (part::PROPERTIES, _) => Cursor::of(bytes).take_values(&mut own, &mut names),
                (part::FILE_PROPERTIES, Some(file)) => Cursor::of(bytes).take_values(file, &mut names),
                (part::PEOPLE, _) => people = Cursor::of(bytes).take_rows(&mut names),
                _ => {}
            }
        }
        let with_page = |values| Values {
            values: Rc::new(values),
            page,
        };
        Self {
            properties: Properties::Packed(with_page(own)),
            people: people.into_iter().map(with_page).collect(),
            files: files.into_iter().map(with_page).collect(),
            names,
        }
    }

    pub(super) fn named(&self, set: u32, id: u32) -> u16 {
        self.names.get(&(set, id)).copied().unwrap_or(0)
    }

    pub(super) fn people(&self) -> Vec<Properties> {
        self.people.iter().cloned().map(Properties::Packed).collect()
    }

    pub(super) fn files(&self) -> Vec<KeptFile> {
        let file_of = |values: &Values| {
            let data = values
                .values
                .get(&of_file::DATA)
                .filter(|data| data.kind == value::OBJECT);
            // Before a message in it there is the name of the way that Outlook opens it.
            let inside = data.map(|data| data.bytes.rest(16)).filter(|inside| is_tnef(inside));
            KeptFile {
                properties: Properties::Packed(values.clone()),
                inside: inside.map(Inside::Packed),
            }
        };
        self.files.iter().map(file_of).collect()
    }
}

impl Values {
    pub(super) fn text(&self, id: u16) -> Option<String> {
        let Value { kind, bytes } = self.values.get(&id)?;
        match *kind {
            value::TEXT => Some(up_to_zero(text_in(bytes, "utf-16le"))),
            value::OLD_TEXT => Some(up_to_zero(text_in_page(bytes, self.page))),
            _ => None,
        }
    }

    pub(super) fn bytes(&self, id: u16) -> Option<Shared> {
        let value = self.values.get(&id)?;
        (value.kind == value::BYTES).then(|| value.bytes.clone())
    }

    pub(super) fn number(&self, id: u16) -> Option<f64> {
        let Value { kind, bytes } = self.values.get(&id)?;
        let mut whole = [0; 8];
        for (to, from) in whole.iter_mut().zip(bytes.iter()) {
            *to = *from;
        }
        number_at(&whole, 0, *kind)
    }

    pub(super) fn size_of(&self, id: u16) -> usize {
        self.values.get(&id).map_or(0, |value| value.bytes.len())
    }
}

/// Each part has its number and its type, its length, its bytes, and their sum.
fn parts_in(packed: &Shared) -> impl Iterator<Item = (u16, Shared)> {
    let mut at = 6;
    std::iter::from_fn(move || {
        let (id, length) = (short_at(packed, at + 1)?, long_at(packed, at + 5)?);
        let begin = at + 9;
        let end = begin + length as usize;
        at = end + 2;
        Some((id, packed.part(begin, end)))
    })
}

/// Bytes that are read from the start to the end.
struct Cursor {
    bytes: Shared,
    at: usize,
}

impl Cursor {
    const fn of(bytes: Shared) -> Self {
        Self { bytes, at: 0 }
    }

    fn is_at_end(&self) -> bool {
        self.at >= self.bytes.len()
    }

    /// The next bytes. Whatever their `length` is, they take a multiple of four.
    fn take(&mut self, length: usize) -> Shared {
        let bytes = self.bytes.part(self.at, self.at + length);
        self.at += length.next_multiple_of(4);
        bytes
    }

    /// The next number, or 0 at the end.
    fn take_number(&mut self) -> u32 {
        long_at(&self.take(4), 0).unwrap_or(0)
    }

    fn take_values(&mut self, values: &mut HashMap<u16, Value>, names: &mut Names) {
        /// With this in its type, a property has a list of values.
        const IS_LIST: u16 = 0x1000;
        let mut left = self.take_number();
        while left > 0 && !self.is_at_end() {
            left -= 1;
            let about = self.take(4);
            let (kind, id) = (short_at(&about, 0).unwrap_or(0), short_at(&about, 2).unwrap_or(0));
            let is_list = kind & IS_LIST > 0;
            let kind = kind & !IS_LIST;
            if id >= 0x8000 {
                self.take_name(id, names);
            }
            // Values of these types have a length of their own.
            let is_long = matches!(kind, value::OBJECT | value::OLD_TEXT | value::TEXT | value::BYTES);
            let size = match kind {
                value::DOUBLE | value::PRICE | value::DAY | value::LONGER | value::MOMENT => 8,
                value::GUID => 16,
                _ => 4,
            };
            let count = if is_long || is_list { self.take_number() } else { 1 };
            for index in 0..count {
                if self.is_at_end() {
                    break;
                }
                let length = if is_long { self.take_number() as usize } else { size };
                let bytes = self.take(length);
                if index == 0 {
                    values.insert(id, Value { kind, bytes });
                }
            }
        }
    }

    /// Properties from 0x8000 on have another number in a set, or a name, which isn't wanted here.
    fn take_name(&mut self, id: u16, names: &mut Names) {
        let set = self.take(16);
        let is_number = self.take_number() == 0;
        let number = self.take_number();
        if !is_number {
            self.take(number as usize);
        } else if let Some(set) = long_at(&set, 0).filter(|_| set.len() == 16) {
            names.insert((set, number), id);
        }
    }

    fn take_rows(&mut self, names: &mut Names) -> Vec<HashMap<u16, Value>> {
        let mut rows = Vec::new();
        let mut left = self.take_number();
        while left > 0 && !self.is_at_end() {
            left -= 1;
            let mut values = HashMap::new();
            self.take_values(&mut values, names);
            rows.push(values);
        }
        rows
    }
}
