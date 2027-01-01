//! Reads parts of a file. Small ones come out of blocks that are kept for a while, as those beside them are next.

use super::broken::broken;
use glint_num::saturating_u64;
use glint_plugin::fault::Done;
use glint_plugin::files::Item;
use glint_plugin::threads::Home;
use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::Arc;

/// How many bytes a block has, and how many of them are kept.
const BLOCK: u64 = 1 << 18;
const MOST_BLOCKS: usize = 64;

/// A file while it is read on a thread of its own.
#[derive(Clone)]
pub struct Reading {
    /// The file.
    pub item: Item,
    /// Where Glint is asked for what is in it.
    pub home: Home,
    /// The blocks that were read last, each with its number. The one that was used last stands at the end.
    blocks: Rc<RefCell<Blocks>>,
}

/// Blocks with their numbers.
type Blocks = VecDeque<(u64, Arc<Vec<u8>>)>;

/// Some bytes, which others can have too.
#[derive(Debug, Clone, Default)]
pub struct Part {
    bytes: Arc<Vec<u8>>,
    from: usize,
    to: usize,
}

impl From<Vec<u8>> for Part {
    fn from(bytes: Vec<u8>) -> Self {
        Self {
            to: bytes.len(),
            bytes: Arc::new(bytes),
            from: 0,
        }
    }
}

impl Part {
    /// Some of these bytes, all of which have to be there.
    pub fn cut(&self, from: usize, to: usize) -> Done<Self> {
        if from > to || to > self.len() {
            return Err(broken());
        }
        Ok(Self {
            bytes: Arc::clone(&self.bytes),
            from: self.from + from,
            to: self.from + to,
        })
    }

    /// Those from a place on, which has to be there.
    pub fn behind(&self, from: usize) -> Done<Self> {
        self.cut(from, self.len())
    }
}

impl std::ops::Deref for Part {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        self.bytes.get(self.from..self.to).unwrap_or_default()
    }
}

impl Reading {
    /// Begins to read a file.
    #[must_use]
    pub fn new(item: &Item, home: &Home) -> Self {
        Self {
            item: item.clone(),
            home: home.clone(),
            blocks: Rc::default(),
        }
    }

    /// How many bytes the file has.
    #[must_use]
    pub fn size(&self) -> u64 {
        saturating_u64(self.item.size)
    }

    /// So many bytes from a place in the file, all of which have to be there.
    ///
    /// # Errors
    ///
    /// When they aren't, or can't be read.
    pub fn part(&self, at: u64, length: u64) -> Done<Part> {
        let end = at
            .checked_add(length)
            .filter(|end| *end <= self.size())
            .ok_or_else(broken)?;
        let (number, from) = (at / BLOCK, at % BLOCK);
        let wide = |number: u64| usize::try_from(number).map_err(|_| broken());
        let part = if end <= (number + 1) * BLOCK {
            Part {
                bytes: self.block(number)?,
                from: wide(from)?,
                to: wide(from + length)?,
            }
        } else {
            self.home.bytes(&self.item, at, Some(length))?.into()
        };
        // The file can have become shorter since.
        if part.len() as u64 == length {
            Ok(part)
        } else {
            Err(broken())
        }
    }

    fn block(&self, number: u64) -> Done<Arc<Vec<u8>>> {
        let known = self.blocks.borrow().iter().rposition(|(own, _)| *own == number);
        if let Some(at) = known {
            let mut blocks = self.blocks.borrow_mut();
            let block = blocks.remove(at).map(|(_, block)| block).unwrap_or_default();
            blocks.push_back((number, Arc::clone(&block)));
            return Ok(block);
        }
        let block = Arc::new(self.home.bytes(&self.item, number * BLOCK, Some(BLOCK))?);
        let mut blocks = self.blocks.borrow_mut();
        if blocks.len() >= MOST_BLOCKS {
            blocks.pop_front();
        }
        blocks.push_back((number, Arc::clone(&block)));
        Ok(block)
    }
}
