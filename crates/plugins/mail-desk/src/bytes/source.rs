//! Where bytes are read from: a file, of which only some parts are wanted, or something that is in memory already.

use super::{Shared, part};
use glint_num::saturating_usize;
use glint_plugin::fault::Done;
use glint_plugin::files::Item;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

/// How much of a file is read at once.
const BLOCK: usize = 1 << 16;

/// Something with bytes in it.
pub enum Source {
    /// They are all here.
    Bytes(Shared),
    /// A file, which is read in blocks that are kept. What is wanted of a message from Outlook are hundreds of small parts,
    /// and most of them are close together.
    File {
        /// The file.
        item: Item,
        /// The blocks that were read, by their numbers.
        blocks: RefCell<HashMap<usize, Rc<[u8]>>>,
    },
}

impl Source {
    /// That of a file.
    #[must_use]
    pub fn of(item: &Item) -> Self {
        Self::File {
            item: item.clone(),
            blocks: RefCell::default(),
        }
    }

    /// How many bytes there are.
    #[must_use]
    pub fn size(&self) -> usize {
        match self {
            Self::Bytes(bytes) => bytes.len(),
            Self::File { item, .. } => saturating_usize(item.size),
        }
    }

    /// The bytes from `at` on. At the end there are fewer of them than the `length`.
    pub async fn read(&self, at: usize, length: usize) -> Done<Vec<u8>> {
        let (item, blocks) = match self {
            Self::Bytes(bytes) => return Ok(part(bytes, at, at.saturating_add(length)).to_vec()),
            Self::File { item, blocks } => (item, blocks),
        };
        if length > BLOCK {
            return item.bytes_from(at as u64, Some(length as u64)).await;
        }
        let (first, from) = (at / BLOCK, at % BLOCK);
        let mut found = Vec::with_capacity(length);
        for number in first..=(at + length.max(1) - 1) / BLOCK {
            let known = blocks.borrow().get(&number).cloned();
            let block = if let Some(block) = known {
                block
            } else {
                let place = (number * BLOCK) as u64;
                let block: Rc<[u8]> = item.bytes_from(place, Some(BLOCK as u64)).await?.into();
                blocks.borrow_mut().insert(number, Rc::clone(&block));
                block
            };
            let begin = if number == first { from } else { 0 };
            let left = length - found.len();
            found.extend_from_slice(part(&block, begin, begin + left));
        }
        Ok(found)
    }
}
