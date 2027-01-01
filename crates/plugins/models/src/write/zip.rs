//! Writes a ZIP: a 3MF is one.

use super::Sink;
use crate::memory::extend;
use crate::model::small;
use glint_plugin::fault::Done;
use glint_plugin::unpack::Crc32;
use miniz_oxide::deflate::core::{CompressorOxide, TDEFLFlush, compress_to_output, create_comp_flags_from_zip_params};

/// How many bytes are packed at once.
const AT_ONCE: usize = 1 << 18;

/// What a reader has to know, no options, packed by "deflate", and the first of January 1980 as the date of all.
const FIRST: [u16; 5] = [20, 0, 8, 0, (1 << 5) | 1];

/// A ZIP that is written, one file after another.
pub struct Zip<'a> {
    sink: &'a mut dyn Sink,
    /// The list of the files, which comes last, and how many there are.
    list: Vec<u8>,
    count: u16,
    at: usize,
}

/// A file in it, while it is packed.
pub struct Packing {
    state: Box<CompressorOxide>,
    /// What isn't packed yet, and what is.
    waiting: Vec<u8>,
    packed: Vec<u8>,
    size: usize,
    sum: Crc32,
}

impl Packing {
    fn begin() -> Self {
        // As well as others do that say nothing about it.
        let flags = create_comp_flags_from_zip_params(6, 0, 0);
        Self {
            state: Box::new(CompressorOxide::new(flags)),
            waiting: Vec::new(),
            packed: Vec::new(),
            size: 0,
            sum: Crc32::default(),
        }
    }

    fn pack(&mut self, flush: TDEFLFlush) -> Done {
        let Self {
            state,
            waiting,
            packed,
            size,
            sum,
        } = self;
        *size += waiting.len();
        sum.add(waiting);
        let mut end = Ok(());
        compress_to_output(state, waiting, flush, |bytes| {
            end = extend(packed, bytes);
            end.is_ok()
        });
        waiting.clear();
        end
    }
}

impl Sink for Packing {
    fn add(&mut self, bytes: &[u8]) -> Done {
        extend(&mut self.waiting, bytes)?;
        if self.waiting.len() >= AT_ONCE {
            self.pack(TDEFLFlush::None)
        } else {
            Ok(())
        }
    }
}

impl<'a> Zip<'a> {
    /// One that goes to a `sink`.
    pub fn of(sink: &'a mut dyn Sink) -> Self {
        Self {
            sink,
            list: Vec::new(),
            count: 0,
            at: 0,
        }
    }

    /// Adds a file called `name`, whose bytes come from `make`. It is packed in the memory before it goes on, as its size
    /// stands in front of it.
    pub fn add(&mut self, name: &str, make: impl FnOnce(&mut Packing) -> Done) -> Done {
        let mut packing = Packing::begin();
        make(&mut packing)?;
        packing.pack(TDEFLFlush::Finish)?;
        let Packing { packed, size, sum, .. } = packing;
        let mut facts: Vec<u8> = FIRST.into_iter().flat_map(u16::to_le_bytes).collect();
        for number in [sum.sum(), small(packed.len()), small(size)] {
            facts.extend(number.to_le_bytes());
        }
        facts.extend(two(name.len()));
        facts.extend([0; 2]);
        self.sink.add(&0x0403_4b50_u32.to_le_bytes())?;
        self.sink.add(&facts)?;
        self.sink.add(name.as_bytes())?;
        self.sink.add(&packed)?;
        // In the list: no comment, on the first disk, no attributes, and where the file begins.
        self.list.extend(0x0201_4b50_u32.to_le_bytes());
        self.list.extend(two(20));
        self.list.extend(facts);
        self.list.extend([0; 10]);
        self.list.extend(small(self.at).to_le_bytes());
        self.list.extend(name.as_bytes());
        self.count += 1;
        self.at += 30 + name.len() + packed.len();
        Ok(())
    }

    /// Ends it with the list of its files.
    pub fn finish(self) -> Done {
        self.sink.add(&self.list)?;
        let mut end = 0x0605_4b50_u32.to_le_bytes().to_vec();
        end.extend([0; 4]);
        end.extend(self.count.to_le_bytes());
        end.extend(self.count.to_le_bytes());
        end.extend(small(self.list.len()).to_le_bytes());
        end.extend(small(self.at).to_le_bytes());
        end.extend([0; 2]);
        self.sink.add(&end)
    }
}

fn two(number: usize) -> [u8; 2] {
    u16::try_from(number).unwrap_or(u16::MAX).to_le_bytes()
}
