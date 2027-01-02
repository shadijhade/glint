//! Reads a file here and there without having all of it in memory: a PDF says at its end where its parts are.

use super::kept::Kept;
use crate::bytes::part;
use glint_num::{saturating_u64, usize_from_u64};
use glint_plugin::fault::Done;
use glint_plugin::files::Item;
use glint_plugin::threads;
use std::sync::{Arc, Mutex, PoisonError};

/// How much is read at once, and how many of these blocks are kept.
const BLOCK: u64 = 256 << 10;
const MOST_BLOCKS: usize = 64;

/// How many bytes come in one part.
pub const PART: u64 = 1 << 20;

/// A file, or what there is of it from a place on.
pub struct Source {
    bytes: Held,
    /// How many bytes there are.
    pub size: u64,
}

enum Held {
    File {
        item: Item,
        /// What is called 0 is here in the file, for one with something else before it.
        starts: u64,
        blocks: Mutex<Kept<u64, Arc<[u8]>>>,
    },
    Memory(Arc<[u8]>),
}

impl Source {
    /// Reads `item` from where it `starts`.
    #[must_use]
    pub fn of(item: &Item, starts: u64) -> Arc<Self> {
        Arc::new(Self {
            bytes: Held::File {
                item: item.clone(),
                starts,
                blocks: Mutex::new(Kept::new(MOST_BLOCKS)),
            },
            size: saturating_u64(item.size).saturating_sub(starts),
        })
    }

    /// The same for bytes that are in memory.
    #[must_use]
    pub fn of_bytes(bytes: impl Into<Arc<[u8]>>) -> Arc<Self> {
        let bytes = bytes.into();
        Arc::new(Self {
            size: bytes.len() as u64,
            bytes: Held::Memory(bytes),
        })
    }

    /// `length` bytes from `at` on, or as many as there are.
    pub fn read(&self, at: u64, length: u64) -> Done<Vec<u8>> {
        let end = at.saturating_add(length).min(self.size);
        if at >= end {
            return Ok(Vec::new());
        }
        let (item, starts, blocks) = match &self.bytes {
            Held::Memory(bytes) => return Ok(part(bytes, usize_from_u64(at), usize_from_u64(end)).to_vec()),
            Held::File { item, starts, blocks } => (item, *starts, blocks),
        };
        let first = at / BLOCK;
        if first != (end - 1) / BLOCK {
            return threads::here()?.bytes(item, starts + at, Some(end - at));
        }
        let kept = blocks.lock().unwrap_or_else(PoisonError::into_inner).get(&first);
        let block = if let Some(block) = kept {
            block
        } else {
            let read = threads::here()?.bytes(item, starts + first * BLOCK, Some(BLOCK))?;
            let block: Arc<[u8]> = read.into();
            let mut blocks = blocks.lock().unwrap_or_else(PoisonError::into_inner);
            blocks.put(first, Arc::clone(&block));
            block
        };
        let from = usize_from_u64(at - first * BLOCK);
        Ok(part(&block, from, from + usize_from_u64(end - at)).to_vec())
    }

    /// The same bytes one part after another, for more of them than should be in memory at once. It ends when `each` says
    /// that it has enough.
    pub fn parts(&self, at: u64, length: u64, each: &mut dyn FnMut(&[u8]) -> Done<bool>) -> Done {
        let end = at.saturating_add(length).min(self.size);
        let at = at.min(end);
        match &self.bytes {
            Held::Memory(bytes) => {
                let own = part(bytes, usize_from_u64(at), usize_from_u64(end));
                for part in own.chunks(usize_from_u64(PART)) {
                    if !each(part)? {
                        break;
                    }
                }
            }
            Held::File { .. } if end - at <= PART => {
                if end > at {
                    each(&self.read(at, end - at)?)?;
                }
            }
            Held::File { item, starts, .. } => {
                let mut pieces = threads::here()?.parts(item, starts + at, end - at, PART);
                while let Some(piece) = pieces.next()? {
                    if !each(&piece)? {
                        break;
                    }
                }
            }
        }
        Ok(())
    }
}
