//! Unpacks Zstandard, by its frames and their blocks. The checksum at the end of a frame isn't looked at.

mod bits;
mod literals;
mod sequences;
mod states;

use super::{Source, Unpacks};
use crate::data::broken::broken;
use glint_num::usize_from_u64;
use glint_plugin::fault::Done;
use literals::{Code, read_literals};
use sequences::{Tables, run_sequences};
use std::io::{Read, copy, sink};
use std::rc::Rc;

/// What a frame begins with. Those with sixteen other signs say something else, and are to be passed over.
const MAGIC: u32 = 0xfd2f_b528;

/// How many bytes a block becomes at most.
const MOST_IN_BLOCK: usize = 1 << 17;

/// Unpacks frames that stand one behind the other.
pub struct Zstd<S> {
    source: S,
    /// The frame that is read, if it is within one.
    frame: Option<Frame>,
}

/// What is known of a frame, and what its next block can use again.
struct Frame {
    reach: usize,
    has_checksum: bool,
    code: Option<Rc<Code>>,
    tables: Option<Tables>,
    /// The last three ways back, the newest first.
    backs: [usize; 3],
}

impl<S: Source> Zstd<S> {
    /// Nothing is unpacked yet.
    pub const fn new(source: S) -> Self {
        Self { source, frame: None }
    }

    /// The next so many bytes.
    fn take(&mut self, count: usize) -> Done<Vec<u8>> {
        let mut bytes = vec![0; count];
        match self.source.read_exact(&mut bytes) {
            Ok(()) => Ok(bytes),
            Err(_) => Err(self.source.wrong()),
        }
    }

    /// A whole number of four bytes.
    fn take_whole(&mut self) -> Done<u32> {
        let mut bytes = [0; 4];
        match self.source.read_exact(&mut bytes) {
            Ok(()) => Ok(u32::from_le_bytes(bytes)),
            Err(_) => Err(self.source.wrong()),
        }
    }

    /// Goes past so many bytes, or as many as there are.
    fn pass(&mut self, count: u64) -> Done {
        match copy(&mut Read::by_ref(&mut self.source).take(count), &mut sink()) {
            Ok(_) => Ok(()),
            Err(_) => Err(self.source.wrong()),
        }
    }

    /// Reads what stands at the beginning of a frame.
    fn read_head(&mut self) -> Done<Frame> {
        let flags = self.take(1)?.first().copied().unwrap_or(0);
        let is_single = flags & 0x20 != 0;
        let width = if is_single {
            0
        } else {
            self.take(1)?.first().copied().unwrap_or(0)
        };
        // Without the dictionary that it was packed with, a frame can't be read. The number 0 means none.
        let dictionary = self.take([0, 1, 2, 4][usize::from(flags & 3)])?;
        if dictionary.iter().any(|byte| *byte != 0) {
            return Err(broken());
        }
        self.take([usize::from(is_single), 2, 4, 8][usize::from(flags >> 6)])?;
        // The width has three bits behind the point. Without one, a block can repeat whatever stands before it in the frame.
        let one = 1_u64 << (10 + (width >> 3));
        let reach = if is_single {
            u64::MAX
        } else {
            one + one / 8 * u64::from(width & 7)
        };
        Ok(Frame {
            reach: usize_from_u64(reach),
            has_checksum: flags & 4 != 0,
            code: None,
            tables: None,
            backs: [1, 4, 8],
        })
    }
}

impl<S: Source> Unpacks for Zstd<S> {
    fn reach(&mut self) -> Done<Option<usize>> {
        while self.frame.is_none() {
            if self.source.is_over()? {
                return Ok(None);
            }
            match self.take_whole()? {
                MAGIC => self.frame = Some(self.read_head()?),
                0x184d_2a50..=0x184d_2a5f => {
                    let length = self.take_whole()?;
                    self.pass(length.into())?;
                }
                _ => return Err(broken()),
            }
        }
        Ok(self.frame.as_ref().map(|frame| frame.reach))
    }

    fn go_on(&mut self, to: &mut Vec<u8>) -> Done {
        let Some(mut frame) = self.frame.take() else {
            return Ok(());
        };
        let head = self
            .take(3)?
            .iter()
            .rev()
            .fold(0, |head, byte| (head << 8) | usize::from(*byte));
        let (is_last, kind, size) = (head & 1 == 1, (head >> 1) & 3, head >> 3);
        if size > MOST_IN_BLOCK {
            return Err(broken());
        }
        let block = self.take(if kind == 1 { 1 } else { size })?;
        match kind {
            0 => to.extend_from_slice(&block),
            1 => to.resize(to.len() + size, block.first().copied().unwrap_or(0)),
            2 => {
                let most = to.len() + MOST_IN_BLOCK;
                let literals = read_literals(&block, frame.code.take())?;
                let rest = block.get(literals.end..).ok_or_else(broken)?;
                let before = frame.tables.take();
                frame.tables = run_sequences(rest, &literals.bytes, &mut frame.backs, before, to, most)?;
                frame.code = literals.code;
            }
            _ => return Err(broken()),
        }
        if !is_last {
            self.frame = Some(frame);
        } else if frame.has_checksum {
            self.pass(4)?;
        }
        Ok(())
    }
}
