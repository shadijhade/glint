//! Reads a photo here and there. What it says of itself is mostly in its first bytes, so not much of a file is read.

use super::bytes::part;
use glint_num::{saturating_u64, usize_from_u64};
use glint_plugin::fault::{Done, Fault};
use glint_plugin::files::Item;
use glint_plugin::threads;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex, PoisonError};

/// How much is read at once, and how many of these blocks are kept for each file.
const BLOCK: u64 = 64 << 10;
const MOST_BLOCKS: usize = 16;

/// How much is read at once of what is looked through from one end to the other.
pub const PART: u64 = 1 << 20;

/// A file that is read.
struct File {
    item: Item,
    size: u64,
    /// The last blocks that were read, by their numbers.
    blocks: Mutex<VecDeque<(u64, Arc<[u8]>)>>,
}

/// A file, or a part of one.
#[derive(Clone)]
pub struct Source {
    file: Arc<File>,
    /// Where it begins in the file.
    pub start: u64,
    /// How many bytes it has.
    pub size: u64,
}

impl Source {
    /// All of a file.
    #[must_use]
    pub fn of(item: &Item) -> Self {
        let size = saturating_u64(item.size);
        Self {
            file: Arc::new(File {
                item: item.clone(),
                size,
                blocks: Mutex::default(),
            }),
            start: 0,
            size,
        }
    }

    /// The part of it from `at` on.
    #[must_use]
    pub fn from(&self, at: u64) -> Self {
        self.part(at, u64::MAX)
    }

    /// The part of it from `at` on, with `length` bytes, or as many as there are.
    #[must_use]
    pub fn part(&self, at: u64, length: u64) -> Self {
        Self {
            file: Arc::clone(&self.file),
            start: self.start.saturating_add(at),
            size: length.min(self.size.saturating_sub(at)),
        }
    }

    /// `length` bytes from `at` on, or as many as there are.
    pub fn read(&self, at: u64, length: u64) -> Done<Vec<u8>> {
        let length = length.min(self.size.saturating_sub(at));
        self.file.read(self.start.saturating_add(at), length)
    }

    /// All of it.
    pub fn all(&self) -> Done<Vec<u8>> {
        self.read(0, self.size)
    }
}

impl File {
    fn read(&self, at: u64, length: u64) -> Done<Vec<u8>> {
        let end = at.saturating_add(length).min(self.size);
        if at >= end {
            return Ok(Vec::new());
        }
        let first = at / BLOCK;
        if first != (end - 1) / BLOCK {
            return threads::here()?.bytes(&self.item, at, Some(end - at));
        }
        let block = self.block(first)?;
        let from = usize_from_u64(at - first * BLOCK);
        Ok(part(&block, from, from + usize_from_u64(end - at)).to_vec())
    }

    fn block(&self, number: u64) -> Done<Arc<[u8]>> {
        let known = |blocks: &VecDeque<(u64, Arc<[u8]>)>| {
            let known = blocks.iter().find(|(own, _)| *own == number);
            known.map(|(_, block)| Arc::clone(block))
        };
        if let Some(block) = known(&self.blocks.lock().unwrap_or_else(PoisonError::into_inner)) {
            return Ok(block);
        }
        let read = threads::here()?.bytes(&self.item, number * BLOCK, Some(BLOCK))?;
        let block: Arc<[u8]> = read.into();
        let mut blocks = self.blocks.lock().unwrap_or_else(PoisonError::into_inner);
        if blocks.len() == MOST_BLOCKS {
            blocks.pop_front();
        }
        blocks.push_back((number, Arc::clone(&block)));
        Ok(block)
    }
}

/// Whether something in a source is what `is_there` looks for, which has at most 16 letters.
pub fn has_text(source: &Source, is_there: impl Fn(&[u8]) -> bool) -> Done<bool> {
    let mut at = 0;
    while at < source.size {
        // One can begin in this part and end in the next.
        if is_there(&source.read(at, PART + 16)?) {
            return Ok(true);
        }
        at += PART;
    }
    Ok(false)
}

/// Ends the work when nobody waits for it any more. In a file that leads round and round, it could go on for long without
/// asking Glint for anything.
pub fn goes_on() -> Done {
    if threads::is_wanted() {
        Ok(())
    } else {
        Err(Fault::Stopped)
    }
}
