//! A message in a file of its own, as Outlook saves it (MS-OXMSG): a compound file with a stream for each long property,
//! and with a folder for each person and each file.

use super::compound::{Storage, Stream, open_compound};
use super::properties::{
    self, Inside, KeptFile, Properties, as_page, number_at, of_file, of_message, up_to_zero, value,
};
use crate::bytes::charsets::{text_in, text_in_page};
use crate::bytes::source::Source;
use crate::bytes::{Shared, long_at, short_at};
use glint_plugin::fault::Done;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

/// The message in a file.
pub async fn open_msg(source: Source) -> Done<properties::Kept> {
    let file = open_compound(source).await?;
    let names = Rc::new(Names {
        file: Rc::clone(&file),
        found: RefCell::default(),
    });
    Kept::of(file, names, BEFORE_WHOLE).await.map(properties::Kept::InFile)
}

/// How many bytes stand before the properties in the table of a file, of a message in it, and of all others.
const BEFORE_WHOLE: usize = 32;
const BEFORE_MESSAGE: usize = 24;
const BEFORE_OTHERS: usize = 8;

/// A message, with all that belongs to it.
pub struct Kept {
    /// What is known of itself.
    pub properties: Properties,
    storage: Rc<Storage>,
    names: Rc<Names>,
    page: Option<u32>,
}

impl Kept {
    async fn of(storage: Rc<Storage>, names: Rc<Names>, before: usize) -> Done<Self> {
        let properties = InFile::of(&storage, before, None).await?;
        let page = properties.numbers.get(&of_message::PAGE).map(|_| properties.page);
        Ok(Self {
            properties: Properties::InFile(properties),
            storage,
            names,
            page,
        })
    }

    /// A message that stands in another one.
    pub(super) async fn inside(storage: &Rc<Storage>, names: &Rc<Names>) -> Done<Self> {
        Self::of(Rc::clone(storage), Rc::clone(names), BEFORE_MESSAGE).await
    }

    pub(super) async fn named(&self, set: u32, id: u32) -> Done<u16> {
        self.names.find(set, id).await
    }

    pub(super) async fn people(&self) -> Done<Vec<Properties>> {
        let mut people = Vec::new();
        for folder in self.storage.storages_with("__RECIP_") {
            people.push(Properties::InFile(InFile::of(&folder, BEFORE_OTHERS, self.page).await?));
        }
        Ok(people)
    }

    pub(super) async fn files(&self) -> Done<Vec<KeptFile>> {
        let data = stream_name(of_file::DATA, value::OBJECT);
        let folders = self.storage.storages_with("__ATTACH_").into_iter().map(|folder| {
            let inside = folder.storage(&data).map(super::compound::Folder::open);
            (folder, inside.filter(|inside| inside.stream(TABLE).is_some()))
        });
        let folders: Vec<(Rc<Storage>, Option<Rc<Storage>>)> = folders.collect();
        let mut files = Vec::new();
        for (folder, inside) in folders {
            files.push(KeptFile {
                properties: Properties::InFile(InFile::of(&folder, BEFORE_OTHERS, self.page).await?),
                inside: inside.map(|inside| Inside::InFile(inside, Rc::clone(&self.names))),
            });
        }
        Ok(files)
    }
}

/// The table has the short values itself. For the long ones there are streams.
const TABLE: &str = "__PROPERTIES_VERSION1.0";

const WESTERN: u32 = 1_252;

/// The properties of something that has a folder in the file.
pub struct InFile {
    storage: Rc<Storage>,
    numbers: HashMap<u16, f64>,
    /// The code page of its older texts.
    page: u32,
}

impl InFile {
    async fn of(storage: &Rc<Storage>, before: usize, page_of_message: Option<u32>) -> Done<Self> {
        let table = bytes_in(storage, TABLE).await?;
        // Each property takes 16 bytes in the table: its type, its number, what may be done with it, and its value.
        let (rows, _) = table.get(before..).unwrap_or_default().as_chunks::<16>();
        let numbers: HashMap<u16, f64> = rows
            .iter()
            .filter_map(|row| Some((short_at(row, 2)?, number_at(row, 8, short_at(row, 0)?)?)))
            .collect();
        let own = numbers.get(&of_message::PAGE).copied().map(as_page);
        Ok(Self {
            storage: Rc::clone(storage),
            numbers,
            page: page_of_message.or(own).unwrap_or(WESTERN),
        })
    }

    fn stream(&self, id: u16, kind: u16) -> Option<&Stream> {
        self.storage.stream(&stream_name(id, kind))
    }

    pub(super) async fn text(&self, id: u16) -> Done<Option<String>> {
        if let Some(stream) = self.stream(id, value::TEXT) {
            return Ok(Some(up_to_zero(text_in(&stream.bytes().await?, "utf-16le"))));
        }
        let Some(stream) = self.stream(id, value::OLD_TEXT) else {
            return Ok(None);
        };
        Ok(Some(up_to_zero(text_in_page(&stream.bytes().await?, self.page))))
    }

    pub(super) async fn bytes(&self, id: u16) -> Done<Option<Shared>> {
        match self.stream(id, value::BYTES) {
            Some(stream) => Ok(Some(stream.bytes().await?.into())),
            None => Ok(None),
        }
    }

    pub(super) fn number(&self, id: u16) -> Option<f64> {
        self.numbers.get(&id).copied()
    }

    pub(super) fn size_of(&self, id: u16) -> usize {
        let kinds = [value::BYTES, value::TEXT, value::OLD_TEXT];
        kinds
            .into_iter()
            .find_map(|kind| self.stream(id, kind))
            .map_or(0, Stream::size)
    }
}

fn stream_name(id: u16, kind: u16) -> String {
    format!("__SUBSTG1.0_{id:04X}{kind:04X}")
}

async fn bytes_in(storage: &Storage, name: &str) -> Done<Vec<u8>> {
    match storage.stream(name) {
        Some(stream) => stream.bytes().await,
        None => Ok(Vec::new()),
    }
}

/// The numbers of the properties that have others in sets of their own. They hold for all messages in the file.
pub struct Names {
    file: Rc<Storage>,
    /// By the set and the number in it.
    found: RefCell<Option<HashMap<(u32, u32), u16>>>,
}

impl Names {
    async fn find(&self, set: u32, id: u32) -> Done<u16> {
        if self.found.borrow().is_none() {
            let names = self.read().await?;
            *self.found.borrow_mut() = Some(names);
        }
        let found = self.found.borrow();
        Ok(found
            .as_ref()
            .and_then(|names| names.get(&(set, id)).copied())
            .unwrap_or(0))
    }

    async fn read(&self) -> Done<HashMap<(u32, u32), u16>> {
        let mut names = HashMap::new();
        let Some(folder) = self
            .file
            .storage("__NAMEID_VERSION1.0")
            .map(super::compound::Folder::open)
        else {
            return Ok(names);
        };
        let sets = bytes_in(&folder, "__SUBSTG1.0_00020102").await?;
        let entries = bytes_in(&folder, "__SUBSTG1.0_00030102").await?;
        for entry in entries.as_chunks::<8>().0 {
            let (Some(id), Some(kind), Some(number)) = (long_at(entry, 0), short_at(entry, 4), short_at(entry, 6))
            else {
                continue;
            };
            // Some have a name in place of a number, and none of those is wanted here. The first two sets are known to
            // everybody, and the third one is the first in the list.
            let set = usize::from(kind >> 1).checked_sub(3).filter(|_| kind % 2 == 0);
            let set = set
                .and_then(|set| sets.get(set * 16..set * 16 + 16))
                .and_then(|set| long_at(set, 0));
            if let Some(set) = set {
                names.insert((set, id), number.wrapping_add(0x8000));
            }
        }
        Ok(names)
    }
}
