//! The first scans of a progressive JPEG (ITU T.81, annex G). They have the average of each block of 8 by 8 pixels, which
//! is the photo at an eighth of its size, and come before all that makes it sharp.

use super::Frame;

/// A scan's heading.
#[derive(Debug)]
pub(super) struct Scan {
    /// The parts of the frame that are in it, by their places there, each with the table that has its codes.
    parts: Vec<(usize, usize)>,
    /// Which of a block's 64 numbers it begins with. The average is number 0.
    from: u8,
    /// How many of their last bits an earlier scan left out. 0 for the first one that has these numbers.
    before: u8,
    /// How many this one leaves out.
    left_out: u8,
}

impl Scan {
    /// The heading that `bytes` are, of a scan of `frame`.
    pub(super) fn read(bytes: &[u8], frame: &Frame) -> Option<Self> {
        let (count, rest) = bytes.split_first()?;
        let (parts, rest) = rest.split_at_checked(usize::from(*count) * 2)?;
        let place = |[id, tables]: &[u8; 2]| {
            let place = frame.parts.iter().position(|part| part.id == *id)?;
            Some((place, usize::from(tables >> 4)))
        };
        let &[from, _, bits, ..] = rest else {
            return None;
        };
        Some(Self {
            parts: parts.as_chunks().0.iter().map(place).collect::<Option<_>>()?,
            from,
            before: bits >> 4,
            left_out: bits & 15,
        })
    }

    /// Whether it is the first to have the averages of its parts.
    pub(super) fn has_averages(&self) -> bool {
        self.from == 0 && self.before == 0
    }
}

/// The averages of one part of a photo's colors, a row of blocks after the other.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Averages {
    pub(super) blocks_across: usize,
    pub(super) numbers: Vec<i16>,
}

/// Reads the averages that `data` has, the content of the `scan`, into those of the `found` that it is for. `codes` are
/// the tables, and after `restart` units each part begins at 0 again, unless that is 0. `None` when the scan is cut short
/// or damaged.
pub(super) fn read(
    data: &[u8],
    scan: &Scan,
    frame: &Frame,
    codes: &[Option<Codes>],
    restart: usize,
    found: &mut [Option<Averages>],
) -> Option<()> {
    /// One part, as it is read.
    struct Reading<'a> {
        codes: &'a Codes,
        /// How many of its blocks are in a unit, across and down.
        blocks: (usize, usize),
        averages: Averages,
        /// Each number is written as what it differs by from this one, the last before it.
        last: i32,
        place: usize,
    }
    let units = frame.units();
    let mut parts = Vec::with_capacity(scan.parts.len());
    for (place, table) in &scan.parts {
        let blocks = frame.parts.get(*place)?.blocks;
        parts.push(Reading {
            codes: codes.get(*table)?.as_ref()?,
            blocks,
            averages: Averages {
                blocks_across: units.0 * blocks.0,
                numbers: vec![0; units.0 * blocks.0 * units.1 * blocks.1],
            },
            last: 0,
            place: *place,
        });
    }
    // A part on its own has a unit for each block, and none for those that are outside of the photo.
    let units = match parts.as_mut_slice() {
        [] => return None,
        [only] => {
            let own = frame.blocks_of(only.blocks);
            only.blocks = (1, 1);
            own
        }
        _ => units,
    };
    let mut bits = Bits::new(data);
    // Half of what the bits that are left out could be.
    let half = (1 << scan.left_out) >> 1;
    for unit in 0..units.0 * units.1 {
        if restart > 0 && unit > 0 && unit % restart == 0 {
            bits.restart()?;
            for part in &mut parts {
                part.last = 0;
            }
        }
        let (across, down) = (unit % units.0, unit / units.0);
        for part in &mut parts {
            for block in 0..part.blocks.0 * part.blocks.1 {
                part.last = part.last.checked_add(part.codes.difference(&mut bits)?)?;
                let x = across * part.blocks.0 + block % part.blocks.0;
                let y = down * part.blocks.1 + block / part.blocks.0;
                let number = i16::try_from((part.last << scan.left_out) + half).ok()?;
                *part.averages.numbers.get_mut(y * part.averages.blocks_across + x)? = number;
            }
        }
    }
    bits.were_there().then_some(())?;
    for part in parts {
        *found.get_mut(part.place)? = Some(part.averages);
    }
    Some(())
}

/// A table of Huffman codes, by their lengths of up to 16 bits.
#[derive(Debug)]
pub(super) struct Codes {
    /// For each length, the lowest 16 bits that begin with none of its codes and none of a shorter one's.
    ends: [u32; 16],
    /// What makes a code of each length the place of its symbol.
    places: [u32; 16],
    symbols: Vec<u8>,
}

impl Codes {
    /// The table that has so many codes of each length, for these `symbols`. `None` when there can't be as many.
    pub(super) fn new(counts: &[u8; 16], symbols: &[u8]) -> Option<Self> {
        let (mut ends, mut places) = ([0; 16], [0; 16]);
        let (mut code, mut place) = (0_u32, 0_u32);
        for (length, count) in (1..).zip(counts) {
            places[length - 1] = place.wrapping_sub(code);
            code += u32::from(*count);
            place += u32::from(*count);
            if code > 1 << length {
                return None;
            }
            ends[length - 1] = code << (16 - length);
            code <<= 1;
        }
        Some(Self {
            ends,
            places,
            symbols: symbols.to_vec(),
        })
    }

    /// The next symbol in `bits`.
    fn symbol(&self, bits: &mut Bits) -> Option<u8> {
        let next = bits.next(16);
        let shorter = self.ends.iter().position(|end| next < *end)?;
        let length = u32::try_from(shorter + 1).ok()?;
        bits.skip(length);
        let place = (next >> (16 - length)).wrapping_add(self.places[shorter]);
        self.symbols.get(usize::try_from(place).ok()?).copied()
    }

    /// The next number in `bits`: how many bits it has, and then those, whose lower half stands for the numbers below 0.
    fn difference(&self, bits: &mut Bits) -> Option<i32> {
        /// The averages of 8 bits for each color never differ by more.
        const LONGEST: u8 = 11;
        bits.fill();
        let length = u32::from(self.symbol(bits).filter(|length| *length <= LONGEST)?);
        let number = bits.next(length).cast_signed();
        bits.skip(length);
        let is_lower = length > 0 && number >> (length - 1) == 0;
        Some(if is_lower { number - (1 << length) + 1 } else { number })
    }
}

/// The bits of a scan.
struct Bits<'a> {
    data: &'a [u8],
    at: usize,
    /// The next ones, from the highest on.
    held: u64,
    count: u32,
    /// How many of those are zeros that stand for what comes after the last.
    made_up: u32,
}

impl<'a> Bits<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            at: 0,
            held: 0,
            count: 0,
            made_up: 0,
        }
    }

    /// Holds 57 bits at least, as far as the next marker: 0xFF and something else than the 0 that follows it in a scan.
    fn fill(&mut self) {
        while self.count <= 56 {
            let byte = match self.data.get(self.at..) {
                Some([0xFF, 0, ..]) => {
                    self.at += 2;
                    0xFF
                }
                Some([byte @ 0..=0xFE, ..]) => {
                    self.at += 1;
                    *byte
                }
                _ => {
                    self.made_up += 8;
                    0
                }
            };
            self.held |= u64::from(byte) << (56 - self.count);
            self.count += 8;
        }
    }

    /// The next bits, 16 at the most, which stay.
    fn next(&self, many: u32) -> u32 {
        u32::try_from(self.held >> 48 >> (16 - many)).unwrap_or(0)
    }

    fn skip(&mut self, many: u32) {
        self.held <<= many;
        self.count = self.count.saturating_sub(many);
    }

    /// Whether all bits that were taken are in the scan.
    fn were_there(&self) -> bool {
        self.made_up <= self.count
    }

    /// Goes on after the marker that is next.
    fn restart(&mut self) -> Option<()> {
        self.were_there().then_some(())?;
        let rest = self.data.get(self.at..)?;
        // There can be any number of 0xFF in front of one.
        let filled = rest.iter().take_while(|byte| **byte == 0xFF).count();
        (filled > 0 && matches!(rest.get(filled), Some(0xD0..=0xD7))).then_some(())?;
        *self = Self {
            at: self.at + filled + 1,
            ..Self::new(self.data)
        };
        Some(())
    }
}
