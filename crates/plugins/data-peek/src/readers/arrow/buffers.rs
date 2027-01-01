//! The parts in which the values of an Arrow file stand. Packed ones are unpacked as far as somebody reads in them.

use crate::data::blocks::{Part, Reading};
use crate::data::broken::broken;
use crate::data::memory::Memory;
use crate::unpack::lz4::Frames;
use crate::unpack::zstd::Zstd;
use crate::unpack::{Source, Unpacks};
use glint_num::usize_from_u64;
use glint_plugin::fault::{Done, Fault};
use std::cell::RefCell;
use std::io::{self, Read};

/// How many bytes of packed ones are read at once.
const PORTION: u64 = 1 << 18;

/// How the parts are packed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Packing {
    /// In a frame of LZ4.
    Lz4,
    /// In Zstandard.
    Zstd,
}

/// A part of a file that has some of the values.
pub struct Buffer {
    place: Place,
    /// What was unpacked of it last, if it is packed.
    packed: Option<(Packing, RefCell<Packed>)>,
}

/// Where the bytes stand in the file.
#[derive(Clone)]
struct Place {
    file: Reading,
    start: u64,
    size: u64,
}

impl Place {
    fn read(&self, at: u64, length: u64) -> Done<Part> {
        let is_there = at.checked_add(length).is_some_and(|end| end <= self.size);
        let start = self.start.checked_add(at).filter(|_| is_there).ok_or_else(broken)?;
        self.file.part(start, length)
    }
}

enum Packed {
    /// Nobody has looked into it yet.
    Closed,
    /// What would not become shorter stays as it is, behind the eight bytes of its length.
    Plain,
    Open(Box<Unpacked>),
}

/// Unpacks block after block. In memory is only what was wanted last. Whoever goes back further lets it begin again, and then
/// all of it stays, as places in other parts can lead anywhere.
struct Unpacked {
    unpacks: Box<dyn Unpacks>,
    bytes: Vec<u8>,
    /// The place in the part where the first of these bytes stands.
    start: u64,
    /// How many bytes the whole part becomes.
    size: u64,
    stays_all: bool,
    /// What the bytes take, and for how many of them that was said.
    memory: Memory,
    counted: usize,
}

impl Buffer {
    /// A part of a file that has so many bytes from a place on.
    #[must_use]
    pub fn new(file: &Reading, start: u64, size: u64, packing: Option<Packing>) -> Self {
        Self {
            place: Place {
                file: file.clone(),
                start,
                size,
            },
            packed: packing
                .filter(|_| size > 0)
                .map(|packing| (packing, RefCell::new(Packed::Closed))),
        }
    }

    /// Has `take` look at so many bytes from a place in it.
    pub fn look<R>(&self, at: u64, length: u64, take: impl FnOnce(&[u8]) -> Done<R>) -> Done<R> {
        let Some((packing, packed)) = &self.packed else {
            return take(&self.place.read(at, length)?);
        };
        let mut packed = packed.borrow_mut();
        if matches!(*packed, Packed::Closed) {
            *packed = self.open(*packing)?;
        }
        match &mut *packed {
            Packed::Open(unpacked) => {
                if at < unpacked.start {
                    unpacked.unpacks = self.unpacks(*packing);
                    unpacked.begin_again();
                }
                take(unpacked.read(at, length)?)
            }
            _ => take(&self.place.read(at.checked_add(8).ok_or_else(broken)?, length)?),
        }
    }

    /// Before the packed bytes stands how many they become.
    fn open(&self, packing: Packing) -> Done<Packed> {
        let length = self.place.read(0, 8)?;
        let size = i64::from_le_bytes(*length.first_chunk().ok_or_else(broken)?);
        if size == -1 {
            return Ok(Packed::Plain);
        }
        Ok(Packed::Open(Box::new(Unpacked {
            unpacks: self.unpacks(packing),
            bytes: Vec::new(),
            start: 0,
            size: u64::try_from(size).map_err(|_| broken())?,
            stays_all: false,
            memory: Memory::new(),
            counted: 0,
        })))
    }

    fn unpacks(&self, packing: Packing) -> Box<dyn Unpacks> {
        let Place { file, start, size } = self.place.clone();
        let source = Stretch {
            at: start.saturating_add(8),
            // A part that is cut off can still be read up to there.
            end: start.saturating_add(size).min(file.size()),
            file,
            part: Part::default(),
            failed: None,
        };
        match packing {
            Packing::Lz4 => Box::new(Frames::new(source)),
            Packing::Zstd => Box::new(Zstd::new(source)),
        }
    }
}

impl Unpacked {
    fn begin_again(&mut self) {
        self.bytes.clear();
        self.start = 0;
        self.stays_all = true;
    }

    /// What stands before the `wanted` place can go, unless it is among the bytes that the next block can repeat.
    fn let_go(&mut self, wanted: u64, reach: usize) {
        let before = usize_from_u64(wanted.saturating_sub(self.start)).min(self.bytes.len().saturating_sub(reach));
        // It is only done once it is half of them, so that not each block moves what stays.
        if !self.stays_all && before > self.bytes.len() / 2 {
            self.bytes.drain(..before);
            self.start += before as u64;
        }
    }

    fn read(&mut self, from: u64, length: u64) -> Done<&[u8]> {
        let until = from
            .checked_add(length)
            .filter(|until| *until <= self.size)
            .ok_or_else(broken)?;
        while self.start + (self.bytes.len() as u64) < until {
            let reach = self.unpacks.reach()?.ok_or_else(broken)?;
            self.let_go(from, reach);
            self.unpacks.go_on(&mut self.bytes)?;
            if self.start + self.bytes.len() as u64 > self.size {
                return Err(broken());
            }
            // Besides these, there are the packed bytes that are read at once.
            let all = self.bytes.capacity() + usize_from_u64(PORTION);
            let more = all.saturating_sub(self.counted);
            self.memory.grow(more)?;
            self.counted += more;
        }
        let [from, until] = [from, until].map(|at| usize_from_u64(at - self.start));
        self.bytes.get(from..until).ok_or_else(broken)
    }
}

/// The packed bytes, as they are read one after another.
struct Stretch {
    file: Reading,
    at: u64,
    end: u64,
    /// What was read and isn't used yet.
    part: Part,
    /// Why there are no more, if the file couldn't be read.
    failed: Option<Fault>,
}

impl Read for Stretch {
    fn read(&mut self, to: &mut [u8]) -> io::Result<usize> {
        if self.part.is_empty() && self.at < self.end {
            // Each time up to where a block of the file ends, so that it doesn't have to be put together from two.
            let length = (PORTION - self.at % PORTION).min(self.end - self.at);
            match self.file.part(self.at, length) {
                Ok(part) => self.part = part,
                Err(fault) => {
                    self.failed = Some(fault);
                    return Err(io::ErrorKind::Other.into());
                }
            }
            self.at += length;
        }
        let count = to.len().min(self.part.len());
        to.iter_mut().zip(self.part.iter()).for_each(|(to, from)| *to = *from);
        self.part = self.part.behind(count).unwrap_or_default();
        Ok(count)
    }
}

impl Source for Stretch {
    fn is_over(&mut self) -> Done<bool> {
        Ok(self.part.is_empty() && self.at >= self.end)
    }

    fn wrong(&mut self) -> Fault {
        self.failed.take().unwrap_or_else(broken)
    }
}
