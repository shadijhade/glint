//! Compound files (MS-CFB): a file with folders and files of its own in it. Outlook keeps each message in one.

use crate::bytes::source::Source;
use crate::bytes::{long_at, part, short_at, stands_at};
use glint_plugin::fault::{Done, Fault};
use glint_plugin::js;
use glint_plugin::say;
use std::cell::{Cell, OnceCell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

const SIGNATURE: [u8; 8] = [0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1];

/// Whether the bytes are the start of such a file.
#[must_use]
pub fn is_compound(bytes: &[u8]) -> bool {
    stands_at(bytes, &SIGNATURE, 0)
}

fn damaged() -> Fault {
    Fault::said(say!("The message is damaged"))
}

/// A folder, with what is in it by names in capital letters.
pub struct Storage {
    streams: Vec<(String, Stream)>,
    storages: Vec<(String, Folder)>,
}

/// A folder in another one. It is looked into once somebody wants that.
pub struct Folder {
    file: Rc<Compound>,
    child: u32,
    opened: OnceCell<Rc<Storage>>,
}

/// A file in a folder.
pub struct Stream {
    file: Rc<Compound>,
    first: u32,
    is_small: bool,
    size: usize,
    is_counted: Cell<bool>,
}

struct Compound {
    sectors: Sectors,
    directory: Vec<u8>,
    small_table: u32,
    small: RefCell<Option<Rc<SmallSectors>>>,
    /// Streams with fewer bytes than this are in small sectors.
    least: u64,
    /// Each part of a sound file is in one stream at most. A small file in which a thousand streams are the same one would
    /// take a thousand times its size in memory.
    in_streams: Cell<usize>,
    /// In a damaged file a folder can be in itself, or in two others. Here all is only in the first one that is opened.
    seen: RefCell<HashSet<u32>>,
}

/// Opens the file, and gives the folder that all the others are in.
pub async fn open_compound(source: Source) -> Done<Rc<Storage>> {
    let head = source.read(0, 512).await?;
    if head.len() < 512 {
        return Err(damaged());
    }
    let sectors = Sectors::of(source, &head).await?;
    let directory = sectors.chain(number_at(&head, 12), None, &|_| Ok(())).await?;
    if directory.len() < ENTRY {
        return Err(damaged());
    }
    let file = Rc::new(Compound {
        sectors,
        directory,
        small_table: number_at(&head, 15),
        small: RefCell::default(),
        least: u64::from(number_at(&head, 14)),
        in_streams: Cell::default(),
        seen: RefCell::default(),
    });
    let root = file.entry(0);
    Ok(Rc::new(Storage::of(&file, root.child)))
}

impl Storage {
    fn of(file: &Rc<Compound>, child: u32) -> Self {
        const IS_STORAGE: u8 = 1;
        const IS_STREAM: u8 = 2;
        let (mut streams, mut storages) = (Vec::new(), Vec::new());
        for entry in file.besides(child) {
            match entry.kind {
                IS_STREAM => set(&mut streams, entry.name.clone(), Stream::of(file, &entry)),
                IS_STORAGE => {
                    let folder = Folder {
                        file: Rc::clone(file),
                        child: entry.child,
                        opened: OnceCell::new(),
                    };
                    set(&mut storages, entry.name, folder);
                }
                _ => {}
            }
        }
        Self { streams, storages }
    }

    /// The file with this name.
    #[must_use]
    pub fn stream(&self, name: &str) -> Option<&Stream> {
        self.streams
            .iter()
            .find(|(own, _)| own == name)
            .map(|(_, stream)| stream)
    }

    /// The folder with this name.
    #[must_use]
    pub fn storage(&self, name: &str) -> Option<&Folder> {
        self.storages
            .iter()
            .find(|(own, _)| own == name)
            .map(|(_, folder)| folder)
    }

    /// All folders whose names begin with this, opened.
    #[must_use]
    pub fn storages_with(&self, begin: &str) -> Vec<Rc<Self>> {
        let own = self.storages.iter().filter(|(name, _)| name.starts_with(begin));
        own.map(|(_, folder)| folder.open()).collect()
    }
}

/// Puts something under a `name`, in place of what is there already.
fn set<Of>(all: &mut Vec<(String, Of)>, name: String, one: Of) {
    match all.iter_mut().find(|(own, _)| *own == name) {
        Some((_, there)) => *there = one,
        None => all.push((name, one)),
    }
}

impl Folder {
    /// What is in it.
    #[must_use]
    pub fn open(&self) -> Rc<Storage> {
        Rc::clone(self.opened.get_or_init(|| Rc::new(Storage::of(&self.file, self.child))))
    }
}

impl Stream {
    fn of(file: &Rc<Compound>, entry: &Entry) -> Self {
        Self {
            file: Rc::clone(file),
            first: entry.first,
            is_small: entry.size < file.least,
            // Anybody can write any size.
            size: usize::try_from(entry.size)
                .unwrap_or(usize::MAX)
                .min(file.sectors.source.size()),
            is_counted: Cell::new(false),
        }
    }

    /// How many bytes it has.
    #[must_use]
    pub const fn size(&self) -> usize {
        self.size
    }

    /// What is in it.
    pub async fn bytes(&self) -> Done<Vec<u8>> {
        let file = &self.file;
        let count = |length: usize| {
            if !self.is_counted.replace(true) {
                file.in_streams.set(file.in_streams.get().saturating_add(length));
            }
            if file.in_streams.get() > file.sectors.source.size() {
                Err(damaged())
            } else {
                Ok(())
            }
        };
        if self.is_small {
            file.small().await?.chain(self.first, self.size, &count)
        } else {
            file.sectors.chain(self.first, Some(self.size), &count).await
        }
    }
}

/// The number of no sector: a chain ends with it.
const NONE: u32 = u32::MAX;

/// The number at this place in a list of them.
fn number_at(numbers: &[u8], at: usize) -> u32 {
    long_at(numbers, at * 4).unwrap_or(NONE)
}

/// Is told how many bytes will be read, before they are.
type Before<'a> = &'a dyn Fn(usize) -> Done;

/// Pieces of a file, all of one size, and which one of them comes behind which.
struct Sectors {
    source: Source,
    size: usize,
    /// How many there can be.
    count: usize,
    /// In which sectors the table is that says which one is next.
    places: Vec<u32>,
    tables: RefCell<HashMap<usize, Rc<[u8]>>>,
}

impl Sectors {
    async fn of(source: Source, head: &[u8]) -> Done<Self> {
        let size = match short_at(head, 30) {
            Some(9) => 512,
            Some(12) => 4_096,
            _ => return Err(damaged()),
        };
        let mut sectors = Self {
            count: source.size().div_ceil(size),
            source,
            size,
            places: Vec::new(),
            tables: RefCell::default(),
        };
        sectors.places = sectors.table_places(head).await?;
        Ok(sectors)
    }

    async fn read(&self, first: u32, count: usize) -> Done<Vec<u8>> {
        self.source
            .read((first as usize + 1) * self.size, count * self.size)
            .await
    }

    fn is_there(&self, number: u32) -> bool {
        (number as usize) < self.count
    }

    /// Which sectors the table is in. The head has the numbers of the first ones, and those of long files go on elsewhere.
    async fn table_places(&self, head: &[u8]) -> Done<Vec<u32>> {
        let mut places: Vec<u32> = (0..109).map(|at| number_at(head, 19 + at)).collect();
        let mut next = number_at(head, 17);
        while self.is_there(next) && places.len() < self.count {
            let more = self.read(next, 1).await?;
            let last = self.size / 4 - 1;
            places.extend((0..last).map(|at| number_at(&more, at)));
            next = number_at(&more, last);
        }
        Ok(places)
    }

    /// The number of the sector behind this one. The table has it, which is in pieces in sectors itself.
    async fn behind(&self, number: u32) -> Done<u32> {
        let (place, at) = (number as usize / (self.size / 4), number as usize % (self.size / 4));
        let known = self.tables.borrow().get(&place).cloned();
        let table = if let Some(table) = known {
            table
        } else {
            let sector = self.places.get(place).copied().filter(|sector| self.is_there(*sector));
            let table: Rc<[u8]> = match sector {
                Some(sector) => self.read(sector, 1).await?.into(),
                None => Rc::from([]),
            };
            self.tables.borrow_mut().insert(place, Rc::clone(&table));
            table
        };
        Ok(number_at(&table, at))
    }

    /// The bytes in the sectors from the `first` on, but no more than the `length`. How many there are in those sectors is
    /// said before they are read.
    async fn chain(&self, first: u32, length: Option<usize>, before: Before<'_>) -> Done<Vec<u8>> {
        let most = length.map_or(self.count, |length| length.div_ceil(self.size).min(self.count));
        // Sectors that stand one behind another are read at once.
        let mut runs: Vec<(u32, usize)> = Vec::new();
        let (mut done, mut number) = (0, first);
        while done < most && self.is_there(number) {
            match runs.last_mut() {
                Some((first, count)) if *first as usize + *count == number as usize => *count += 1,
                _ => runs.push((number, 1)),
            }
            number = self.behind(number).await?;
            done += 1;
        }
        before(done * self.size)?;
        let mut all = Vec::new();
        for (first, count) in runs {
            let more = self.read(first, count).await?;
            if all.is_empty() {
                all = more;
            } else {
                all.extend_from_slice(&more);
            }
        }
        all.truncate(length.unwrap_or(usize::MAX));
        Ok(all)
    }
}

/// Short streams are in sectors of 64 bytes, which stand in a stream of their own: that of the folder around all.
struct SmallSectors {
    table: Vec<u8>,
    bytes: Vec<u8>,
}

impl SmallSectors {
    fn chain(&self, first: u32, length: usize, before: Before<'_>) -> Done<Vec<u8>> {
        const SIZE: usize = 64;
        let most = length.min(self.bytes.len()).div_ceil(SIZE);
        let (mut all, mut done, mut number) = (Vec::new(), 0, first);
        while done < most && number != NONE {
            let begin = number as usize * SIZE;
            all.extend_from_slice(part(&self.bytes, begin, begin + SIZE));
            number = number_at(&self.table, number as usize);
            done += 1;
        }
        before(done * SIZE)?;
        all.truncate(length);
        Ok(all)
    }
}

/// What the directory says about a stream or a folder.
struct Entry {
    /// In capital letters.
    name: String,
    kind: u8,
    /// The number of the first thing in it, and those of the ones beside it.
    child: u32,
    beside: [u32; 2],
    /// The number of the sector with its first bytes.
    first: u32,
    size: u64,
}

/// How many bytes the directory has for each stream and folder.
const ENTRY: usize = 128;

impl Compound {
    async fn small(&self) -> Done<Rc<SmallSectors>> {
        let known = self.small.borrow().clone();
        if let Some(known) = known {
            return Ok(known);
        }
        let root = self.entry(0);
        let all = |_| Ok(());
        let small = Rc::new(SmallSectors {
            table: self.sectors.chain(self.small_table, None, &all).await?,
            bytes: self
                .sectors
                .chain(root.first, Some(usize::try_from(root.size).unwrap_or(usize::MAX)), &all)
                .await?,
        });
        *self.small.borrow_mut() = Some(Rc::clone(&small));
        Ok(small)
    }

    fn entry(&self, number: u32) -> Entry {
        let bytes = part(&self.directory, number as usize * ENTRY, (number as usize + 1) * ENTRY);
        let letters = usize::from(short_at(bytes, 64).unwrap_or(0) / 2)
            .saturating_sub(1)
            .min(31);
        let codes: Vec<u16> = (0..letters).filter_map(|at| short_at(bytes, at * 2)).collect();
        let long = |at| long_at(bytes, at).unwrap_or(0);
        // In files with small sectors a size has four bytes, and what stands behind them means nothing.
        let above = if self.sectors.size > 512 { long(124) } else { 0 };
        let name: String = char::decode_utf16(codes)
            .map(|letter| letter.unwrap_or(char::REPLACEMENT_CHARACTER))
            .collect();
        Entry {
            name: name.to_uppercase(),
            kind: bytes.get(66).copied().unwrap_or(0),
            beside: [long(68), long(72)],
            child: long(76),
            first: long(116),
            size: (u64::from(above) << 32) | u64::from(long(120)),
        }
    }

    /// All that is in the same folder as the `first`, by names. It is a tree there, and what was seen isn't in it again.
    fn besides(&self, first: u32) -> Vec<Entry> {
        let count = self.directory.len() / ENTRY;
        let (mut found, mut waiting) = (Vec::new(), vec![first]);
        let mut seen = self.seen.borrow_mut();
        while let Some(number) = waiting.pop() {
            if number as usize >= count || !seen.insert(number) {
                continue;
            }
            let entry = self.entry(number);
            waiting.extend(entry.beside);
            found.push(entry);
        }
        found.sort_by(|one, other| js::order(&one.name, &other.name));
        found
    }
}
