//! Reads one innermost column of a Parquet file, page by page.

use super::runs::{Runs, width_of};
use super::schema::Leaf;
use super::thrift::Struct;
use super::values::{PLAIN, Values, unknown_way};
use super::{Chunk, encrypted, not_below_0};
use crate::data::blocks::{Part, Reading};
use crate::data::broken::broken;
use crate::data::memory::Memory;
use crate::data::values::{Cell, weight_of};
use crate::unpack::unpack_page;
use glint_num::usize_from_u64;
use glint_plugin::fault::Done;
use std::rc::Rc;
use std::sync::Arc;

/// Some values of a column, with their levels if it has any. One that isn't there is nothing.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Portion {
    /// The values.
    pub cells: Vec<Cell>,
    /// How much of what is around each is there.
    pub definitions: Option<Vec<u32>>,
    /// Which list goes on with each.
    pub repetitions: Option<Vec<u32>>,
}

/// The kinds of pages, by their numbers in the format. Those of other kinds only help to find something.
const VALUES: i64 = 0;
const DICTIONARY: i64 = 2;
const NEW_VALUES: i64 = 3;

/// How many bytes are read to find the head of a page, and how many at most if they are too few.
const HEAD: u64 = 1 << 15;
const LONGEST_HEAD: u64 = 1 << 23;

/// How many values are worked out at once. A single page can have millions of them.
const PORTION: usize = 2048;

/// Reads a column.
pub struct Pages {
    file: Reading,
    leaf: Arc<Leaf>,
    codec: i64,
    /// Where the next page begins, and how many values are left from there on.
    at: u64,
    left: u64,
    page: Option<Page>,
    /// The values of its dictionary.
    words: Rc<Vec<Cell>>,
    /// What the dictionary and the page that is read take in memory.
    of_words: Memory,
    of_page: Memory,
}

/// A page with values.
struct Page {
    left: u64,
    way: i64,
    definitions: Option<Runs>,
    repetitions: Option<Runs>,
    /// The bytes of the values that are there, until somebody wants the first of them.
    bytes: Part,
    values: Option<Values>,
}

impl Pages {
    /// Begins with the first page for some of the rows.
    pub fn new(file: &Reading, leaf: &Arc<Leaf>, chunk: Option<&Chunk>) -> Done<Self> {
        let (start, count, codec) = match chunk {
            Some(Chunk::There { start, count, codec }) => (*start, *count, *codec),
            Some(Chunk::Encrypted) => return Err(encrypted()),
            Some(Chunk::Missing) | None => return Err(broken()),
        };
        Ok(Self {
            file: file.clone(),
            leaf: Arc::clone(leaf),
            codec,
            at: start,
            left: count,
            page: None,
            words: Rc::default(),
            of_words: Memory::new(),
            of_page: Memory::new(),
        })
    }

    /// The next values, until there are none.
    pub fn portion(&mut self) -> Done<Option<Portion>> {
        loop {
            if let Some(page) = self.page.as_mut().filter(|page| page.left > 0) {
                return page.portion(&self.leaf, &self.words).map(Some);
            }
            // Nothing is left of the page before, nor of the packed bytes.
            self.page = None;
            self.of_page.clear();
            if self.left == 0 {
                return Ok(None);
            }
            self.read_page()?;
        }
    }

    /// Reads the head of a page. The least and the greatest value can stand in it, and some programs don't cut long texts.
    fn head(&self) -> Done<Head> {
        let mut length = HEAD;
        loop {
            let there = length.min(self.file.size().checked_sub(self.at).ok_or_else(broken)?);
            let bytes = self.file.part(self.at, there)?;
            match Struct::read(&bytes, 0) {
                Ok((head, end)) => return Head::read(&head, end as u64),
                Err(fault) if there < length || length == LONGEST_HEAD => return Err(fault),
                Err(_) => length *= 16,
            }
        }
    }

    fn read_page(&mut self) -> Done {
        let head = self.head()?;
        self.of_page.grow(usize_from_u64(head.packed.max(head.unpacked)))?;
        let start = self.at + head.length;
        let bytes = self.file.part(start, head.packed)?;
        self.at = start + head.packed;
        let size = usize_from_u64(head.unpacked);
        match head.kind {
            VALUES => {
                let page = head.values(&self.unpacked(bytes, size)?, &self.leaf)?;
                self.left = self.left.saturating_sub(page.left);
                self.page = Some(page);
            }
            NEW_VALUES => {
                let levels = head.repetitions.checked_add(head.definitions).ok_or_else(broken)?;
                let rest = bytes.behind(levels)?;
                let is_packed = head.is_packed && !rest.is_empty();
                let values = if is_packed {
                    self.unpacked(rest, size.checked_sub(levels).ok_or_else(broken)?)?
                } else {
                    rest
                };
                let page = head.new_values(&bytes, values, &self.leaf)?;
                self.left = self.left.saturating_sub(page.left);
                self.page = Some(page);
            }
            DICTIONARY => {
                let bytes = self.unpacked(bytes, size)?;
                let mut words = Vec::new();
                Values::new(bytes, PLAIN, &self.leaf, &self.words)?.take(usize_from_u64(head.count), &mut words)?;
                self.of_words.clear();
                self.of_words.grow(weight_of(&words))?;
                self.words = Rc::new(words);
            }
            _ => {}
        }
        Ok(())
    }

    fn unpacked(&self, bytes: Part, size: usize) -> Done<Part> {
        if self.codec == 0 {
            Ok(bytes)
        } else {
            Ok(unpack_page(&bytes, self.codec, size)?.into())
        }
    }
}

/// What stands before a page.
struct Head {
    kind: i64,
    /// How many bytes it has itself.
    length: u64,
    /// How many bytes the page has in the file, and how many once they are unpacked.
    packed: u64,
    unpacked: u64,
    count: u64,
    /// How the values are written, and their levels.
    way: i64,
    definition_way: Option<i64>,
    repetition_way: Option<i64>,
    /// How many bytes the levels have in a page of the second version, and whether its values are packed.
    definitions: usize,
    repetitions: usize,
    is_packed: bool,
}

impl Head {
    fn read(head: &Struct<'_>, length: u64) -> Done<Self> {
        let kind = head.number_in(1)?.unwrap_or(0);
        let is_new = kind == NEW_VALUES;
        let about = match kind {
            VALUES => head.struct_in(5)?,
            NEW_VALUES => head.struct_in(8)?,
            DICTIONARY => head.struct_in(7)?,
            _ => None,
        };
        let about = about.as_ref().unwrap_or(head);
        let size = |number: Option<i64>| u64::try_from(number.unwrap_or(0)).map_err(|_| broken());
        let short = |field: i64| -> Done<usize> {
            let length = if is_new { about.number_in(field)? } else { None };
            usize::try_from(length.unwrap_or(0)).map_err(|_| broken())
        };
        Ok(Self {
            kind,
            length,
            packed: size(head.number_in(3)?)?,
            unpacked: head.number_in(2)?.map_or(0, not_below_0),
            count: size(about.number_in(1)?)?,
            way: about.number_in(if is_new { 4 } else { 2 })?.unwrap_or(0),
            definition_way: about.number_in(3)?,
            repetition_way: about.number_in(4)?,
            definitions: short(5)?,
            repetitions: short(6)?,
            is_packed: about.truth_in(7) != Some(false),
        })
    }

    /// A page in which all is packed together. The levels have their length before them.
    fn values(&self, bytes: &Part, leaf: &Leaf) -> Done<Page> {
        let mut at = 0;
        let mut levels = |most: u32, way: Option<i64>| -> Done<Option<Runs>> {
            if most == 0 {
                return Ok(None);
            }
            if way != Some(3) {
                return Err(unknown_way());
            }
            let length = bytes.get(at..).and_then(<[u8]>::first_chunk).ok_or_else(broken)?;
            let from = at + 4;
            at = usize::try_from(u32::from_le_bytes(*length))
                .ok()
                .and_then(|length| from.checked_add(length))
                .ok_or_else(broken)?;
            Runs::new(bytes.cut(from, at)?, width_of(most)).map(Some)
        };
        let repetitions = levels(leaf.levels.repetition, self.repetition_way)?;
        let definitions = levels(leaf.levels.definition, self.definition_way)?;
        Ok(Page {
            left: self.count,
            way: self.way,
            definitions,
            repetitions,
            bytes: bytes.behind(at)?,
            values: None,
        })
    }

    /// A page of the second version, in which the levels are never packed, and their lengths stand in the head.
    fn new_values(&self, levels: &Part, values: Part, leaf: &Leaf) -> Done<Page> {
        let middle = self.repetitions;
        let runs = |most: u32, from: usize, to: usize| -> Done<Option<Runs>> {
            if most == 0 {
                Ok(None)
            } else {
                Runs::new(levels.cut(from, to)?, width_of(most)).map(Some)
            }
        };
        Ok(Page {
            left: self.count,
            way: self.way,
            repetitions: runs(leaf.levels.repetition, 0, middle)?,
            definitions: runs(leaf.levels.definition, middle, middle + self.definitions)?,
            bytes: values,
            values: None,
        })
    }
}

impl Page {
    fn portion(&mut self, leaf: &Leaf, words: &Rc<Vec<Cell>>) -> Done<Portion> {
        let count = usize_from_u64(self.left).min(PORTION);
        self.left -= count as u64;
        let taken = |runs: &mut Option<Runs>| -> Done<Option<Vec<u32>>> {
            let Some(runs) = runs else { return Ok(None) };
            let mut levels = Vec::with_capacity(count);
            runs.take(count, &mut levels)?;
            Ok(Some(levels))
        };
        let repetitions = taken(&mut self.repetitions)?;
        let definitions = taken(&mut self.definitions)?;
        let level = leaf.levels.definition;
        let filled = definitions.as_ref().map_or(count, |levels| times_in(levels, level));
        let mut cells = Vec::with_capacity(count);
        if filled > 0 {
            // Where nothing is there, the page can have no bytes for the values at all.
            let values = match &mut self.values {
                Some(values) => values,
                None => self
                    .values
                    .insert(Values::new(std::mem::take(&mut self.bytes), self.way, leaf, words)?),
            };
            values.take(filled, &mut cells)?;
        }
        if let Some(levels) = definitions.as_ref().filter(|_| filled < count) {
            let mut values = cells.into_iter();
            let there = |definition: &u32| if *definition == level { values.next() } else { None };
            cells = levels.iter().map(there).map(Option::unwrap_or_default).collect();
        }
        Ok(Portion {
            cells,
            definitions,
            repetitions,
        })
    }
}

/// How many of the levels are this one.
#[must_use]
pub fn times_in(levels: &[u32], level: u32) -> usize {
    levels.iter().filter(|own| **own == level).count()
}
