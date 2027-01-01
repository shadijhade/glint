//! Whole numbers as the differences between them, and texts by such numbers.

use super::bits::{bits_at, groups_at};
use crate::data::blocks::Part;
use crate::data::broken::broken;
use glint_plugin::fault::Done;

/// Numbers that are written as differences. They come in blocks, and these have parts.
pub struct Deltas {
    bytes: Part,
    /// How many bits a number has. What is above them is lost.
    bits: u32,
    /// How many differences are in a part, and how many parts are in a block.
    in_part: usize,
    parts: usize,
    /// How many numbers are left, and the one that was taken last.
    left: u64,
    last: i64,
    /// The first number stands before all blocks.
    is_first: bool,
    /// What is to be added to all differences of the block, and where the widths of its parts stand.
    least: i64,
    widths: usize,
    /// The part that is read, where its bytes begin, and how many of its differences were taken.
    part: usize,
    at: usize,
    taken: usize,
}

impl Deltas {
    /// Begins at a place in the bytes.
    pub fn new(bytes: Part, start: usize, bits: u32) -> Done<Self> {
        let (in_block, at) = groups_at(&bytes, start)?;
        let (parts, at) = groups_at(&bytes, at)?;
        let (count, at) = groups_at(&bytes, at)?;
        let (first, at) = signed_at(&bytes, at)?;
        let in_part = in_block
            .checked_div(parts)
            .filter(|in_part| in_part * parts == in_block);
        // A part has to end with a whole byte, however many bits each difference has.
        let in_part = in_part
            .filter(|in_part| *in_part > 0 && in_part % 8 == 0)
            .ok_or_else(broken)?;
        let parts = usize::try_from(parts)
            .ok()
            .filter(|parts| *parts <= bytes.len())
            .ok_or_else(broken)?;
        Ok(Self {
            bits,
            in_part: usize::try_from(in_part).map_err(|_| broken())?,
            parts,
            left: count,
            last: first,
            is_first: true,
            least: 0,
            widths: at,
            part: parts,
            at,
            taken: 0,
            bytes,
        })
    }

    fn width(&self) -> Done<u32> {
        self.bytes
            .get(self.widths + self.part)
            .copied()
            .map(u32::from)
            .ok_or_else(broken)
    }

    /// Goes to the next part. Its bytes have to be there.
    fn go_on(&mut self) -> Done {
        if self.part >= self.parts {
            // Each block has its own least difference, and each of its parts its own number of bits for what is above it.
            let (least, at) = signed_at(&self.bytes, self.at)?;
            self.least = least;
            self.widths = at;
            self.at = at + self.parts;
            self.part = 0;
        }
        self.taken = 0;
        let width = self.width()?;
        if width > 64 || self.end_of_part(width)? > self.bytes.len() {
            return Err(broken());
        }
        Ok(())
    }

    fn end_of_part(&self, width: u32) -> Done<usize> {
        let length = (self.in_part / 8).checked_mul(width as usize);
        length.and_then(|length| length.checked_add(self.at)).ok_or_else(broken)
    }

    /// Has `take` look at the next so many numbers.
    pub fn take(&mut self, count: usize, mut take: impl FnMut(i64) -> Done) -> Done {
        self.left = self.left.checked_sub(count as u64).ok_or_else(broken)?;
        let mut wanted = count;
        if self.is_first && wanted > 0 {
            self.is_first = false;
            wanted -= 1;
            // As if the part before the first one had been read.
            self.taken = self.in_part;
            self.part = self.parts;
            take(self.last)?;
        }
        while wanted > 0 {
            if self.taken == self.in_part {
                if self.part < self.parts {
                    self.at = self.end_of_part(self.width()?)?;
                    self.part += 1;
                }
                self.go_on()?;
            }
            let width = self.width()?;
            let some = wanted.min(self.in_part - self.taken);
            let from = self.at * 8 + self.taken * width as usize;
            for place in 0..some {
                let above = bits_at(&self.bytes, from + place * width as usize, width).cast_signed();
                let sum = self.last.wrapping_add(self.least).wrapping_add(above);
                self.last = if self.bits == 32 { low_half(sum) } else { sum };
                take(self.last)?;
            }
            self.taken += some;
            wanted -= some;
        }
        Ok(())
    }

    /// Where the bytes go on behind all numbers.
    pub fn end(&self) -> Done<usize> {
        let mut at = self.at;
        let mut left = self.left.saturating_sub(1);
        while left > 0 {
            let (_, from) = signed_at(&self.bytes, at)?;
            at = from + self.parts;
            let widths = self.bytes.get(from..at).ok_or_else(broken)?;
            for width in widths {
                // Parts behind the last number have a width all the same, but no bytes.
                if left == 0 {
                    break;
                }
                at = (self.in_part / 8)
                    .checked_mul(usize::from(*width))
                    .and_then(|length| length.checked_add(at))
                    .ok_or_else(broken)?;
                left = left.saturating_sub(self.in_part as u64);
            }
        }
        if at > self.bytes.len() { Err(broken()) } else { Ok(at) }
    }
}

/// The lowest 32 bits of a number, of which the first one is the sign.
fn low_half(number: i64) -> i64 {
    (number << 32) >> 32
}

/// A number in groups of seven bits, where 0, 1, 2, 3 and 4 stand for 0, -1, 1, -2 and 2.
fn signed_at(bytes: &[u8], at: usize) -> Done<(i64, usize)> {
    let (number, end) = groups_at(bytes, at)?;
    Ok(((number >> 1).cast_signed() ^ -(number & 1).cast_signed(), end))
}

/// Texts one behind the other, with all of their lengths before them.
pub struct ByLengths {
    lengths: Deltas,
    at: usize,
}

impl ByLengths {
    /// Begins at a place in the bytes.
    pub fn new(bytes: Part, start: usize) -> Done<Self> {
        let lengths = Deltas::new(bytes, start, 32)?;
        Ok(Self {
            at: lengths.end()?,
            lengths,
        })
    }

    /// Has `take` look at the next so many texts.
    pub fn take(&mut self, count: usize, mut take: impl FnMut(&[u8]) -> Done) -> Done {
        let bytes = self.lengths.bytes.clone();
        let at = &mut self.at;
        self.lengths.take(count, |length| {
            let from = *at;
            *at = usize::try_from(length)
                .ok()
                .and_then(|length| from.checked_add(length))
                .ok_or_else(broken)?;
            take(bytes.get(from..*at).ok_or_else(broken)?)
        })
    }
}

/// Texts without what they have in common with the beginning of the one before them.
pub struct ByBeginnings {
    /// How many bytes each has in common with the one before it.
    kept: Deltas,
    endings: ByLengths,
    before: Vec<u8>,
}

impl ByBeginnings {
    /// Begins at the beginning of the bytes.
    pub fn new(bytes: Part) -> Done<Self> {
        let kept = Deltas::new(bytes.clone(), 0, 32)?;
        Ok(Self {
            endings: ByLengths::new(bytes, kept.end()?)?,
            kept,
            before: Vec::new(),
        })
    }

    /// Has `take` look at the next so many texts.
    pub fn take(&mut self, count: usize, mut take: impl FnMut(&[u8]) -> Done) -> Done {
        let mut kept = Vec::new();
        self.kept.take(count, |length| {
            kept.push(usize::try_from(length).map_err(|_| broken())?);
            Ok(())
        })?;
        let before = &mut self.before;
        let mut kept = kept.into_iter();
        self.endings.take(count, |ending| {
            let length = kept
                .next()
                .filter(|length| *length <= before.len())
                .ok_or_else(broken)?;
            before.truncate(length);
            before.extend_from_slice(ending);
            take(before)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A number in groups of seven bits.
    fn groups(mut number: u64) -> Vec<u8> {
        let mut bytes = Vec::new();
        while number > 127 {
            bytes.push(u8::try_from(number & 127).expect("it is small") | 128);
            number >>= 7;
        }
        bytes.push(u8::try_from(number).expect("it is small"));
        bytes
    }

    fn signed(number: i64) -> Vec<u8> {
        groups(((number << 1) ^ (number >> 63)).cast_unsigned())
    }

    /// Numbers in blocks of sixteen with two parts.
    fn written(numbers: &[i64]) -> Vec<u8> {
        let mut bytes = [
            groups(16),
            groups(2),
            groups(numbers.len() as u64),
            signed(numbers.first().copied().unwrap_or(0)),
        ]
        .concat();
        let differences: Vec<i64> = numbers.windows(2).map(|two| two[1].wrapping_sub(two[0])).collect();
        for block in differences.chunks(16) {
            let least = *block.iter().min().expect("there are some");
            bytes.extend(signed(least));
            let parts: Vec<Vec<u64>> = block
                .chunks(8)
                .map(|part| part.iter().map(|one| one.wrapping_sub(least).cast_unsigned()).collect())
                .collect();
            let widths: Vec<u32> = parts
                .iter()
                .map(|part| 64 - part.iter().max().expect("there are some").leading_zeros())
                .collect();
            // A part that isn't there can have any width.
            bytes.extend((0..2).map(|at| {
                widths
                    .get(at)
                    .map_or(77, |width| u8::try_from(*width).expect("it is small"))
            }));
            for (part, width) in parts.iter().zip(widths) {
                let mut bits = vec![0_u8; width as usize];
                for (place, number) in part.iter().enumerate() {
                    for bit in 0..width as usize {
                        let at = place * width as usize + bit;
                        bits[at / 8] |= u8::from((number >> bit) & 1 == 1) << (at % 8);
                    }
                }
                bytes.extend(bits);
            }
        }
        bytes
    }

    fn all(bytes: &[u8], bits: u32, counts: &[usize]) -> Done<(Vec<i64>, usize)> {
        let mut deltas = Deltas::new(bytes.to_vec().into(), 0, bits)?;
        let end = deltas.end()?;
        let mut numbers = Vec::new();
        for count in counts {
            deltas.take(*count, |number| {
                numbers.push(number);
                Ok(())
            })?;
        }
        Ok((numbers, end))
    }

    #[test]
    fn numbers_are_the_sums_of_their_differences() {
        let numbers: Vec<i64> = (0..43).map(|at| (at * at * 7_919) % 1_000 - 300).collect();
        let bytes = written(&numbers);
        for counts in [&[43][..], &[1, 42], &[0, 9, 8, 16, 10], &[1; 43]] {
            assert_eq!(all(&bytes, 64, counts), Ok((numbers.clone(), bytes.len())));
        }
        assert!(all(&bytes, 64, &[44]).is_err());
        assert!(all(&bytes[..bytes.len() - 1], 64, &[1]).is_err());
        let wide = [i64::MAX, i64::MIN, 0, -1];
        assert_eq!(all(&written(&wide), 64, &[4]).map(|all| all.0), Ok(wide.to_vec()));
        // Of a number with 32 bits, what is above them is lost.
        let over = [i64::from(i32::MAX), i64::from(i32::MAX) + 1];
        assert_eq!(
            all(&written(&over), 32, &[2]).map(|all| all.0),
            Ok(vec![i64::from(i32::MAX), i64::from(i32::MIN)])
        );
        assert_eq!(all(&written(&[]), 64, &[0]), Ok((Vec::new(), 4)));
    }

    #[test]
    fn a_head_that_makes_no_sense_is_broken() {
        for (in_block, parts) in [(0, 1), (16, 0), (16, 3), (12, 2), (8, 800), (u64::MAX, 1)] {
            let bytes = [groups(in_block), groups(parts), groups(99), signed(0), vec![1; 50]].concat();
            assert!(all(&bytes, 64, &[40]).is_err(), "{in_block}, {parts}");
        }
    }

    #[test]
    fn texts_follow_their_lengths() {
        let texts = ["Glint", "", "Glide", "Glider", "x"];
        let lengths = written(&texts.map(|text| i64::try_from(text.len()).expect("it is short")));
        let bytes = [&lengths[..], texts.concat().as_bytes()].concat();
        let mut by_lengths = ByLengths::new(bytes.into(), 0).expect("it is right");
        let mut read = Vec::new();
        let mut keep = |text: &[u8]| {
            read.push(String::from_utf8_lossy(text).into_owned());
            Ok(())
        };
        assert_eq!(by_lengths.take(2, &mut keep), Ok(()));
        assert_eq!(by_lengths.take(3, &mut keep), Ok(()));
        // The same with what they have in common left out.
        let (kept, endings) = ([0, 0, 0, 5, 0], ["Glint", "", "Glide", "r", "x"]);
        let lengths = written(&endings.map(|text| i64::try_from(text.len()).expect("it is short")));
        let bytes = [&written(&kept)[..], &lengths, endings.concat().as_bytes()].concat();
        let mut by_beginnings = ByBeginnings::new(bytes.into()).expect("it is right");
        assert_eq!(by_beginnings.take(4, &mut keep), Ok(()));
        assert_eq!(by_beginnings.take(1, &mut keep), Ok(()));
        assert_eq!(read, [texts, texts].concat());
    }
}
