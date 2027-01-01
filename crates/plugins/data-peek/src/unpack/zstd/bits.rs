//! The bits of ZSTD's streams. Most of them are read from their end to their beginning.

use crate::data::broken::broken;
use glint_plugin::fault::Done;

/// Eight bytes from a place on, of which the lowest come first. Behind the end there are only zeros.
fn eight_at(bytes: &[u8], at: usize) -> u64 {
    let rest = bytes.get(at..).unwrap_or_default();
    if let Some(eight) = rest.first_chunk() {
        return u64::from_le_bytes(*eight);
    }
    let mut eight = [0; 8];
    eight.iter_mut().zip(rest).for_each(|(to, from)| *to = *from);
    u64::from_le_bytes(eight)
}

/// Up to 57 bits that begin so many bits behind the beginning.
pub(super) fn bits_at(bytes: &[u8], from: usize, count: u32) -> usize {
    let bits = (eight_at(bytes, from >> 3) >> (from & 7)) & ((1 << count) - 1);
    glint_num::usize_from_u64(bits)
}

/// A stream that is read from its end.
pub(super) struct Back<'a> {
    bytes: &'a [u8],
    /// How many bits are left.
    left: usize,
    /// How many were taken that stand before the beginning. They are zeros.
    missing: usize,
}

impl<'a> Back<'a> {
    /// Begins at the end. The highest bit of the last byte only marks where it is.
    pub(super) fn new(bytes: &'a [u8]) -> Done<Self> {
        let last = bytes.last().filter(|last| **last != 0).ok_or_else(broken)?;
        Ok(Self {
            bytes,
            left: bytes.len() * 8 - last.leading_zeros() as usize - 1,
            missing: 0,
        })
    }

    /// The next bits, up to 57 of them.
    pub(super) fn next(&mut self, count: u32) -> usize {
        let wanted = count as usize;
        if let Some(left) = self.left.checked_sub(wanted) {
            self.left = left;
            return bits_at(self.bytes, left, count);
        }
        let found = bits_at(self.bytes, 0, u32::try_from(self.left).unwrap_or(0));
        let missing = wanted - self.left;
        self.missing += missing;
        self.left = 0;
        found
            .checked_shl(u32::try_from(missing).unwrap_or(u32::MAX))
            .unwrap_or(0)
    }

    /// The next bits without going past them.
    pub(super) fn look(&self, count: u32) -> usize {
        let wanted = count as usize;
        match self.left.checked_sub(wanted) {
            Some(from) => bits_at(self.bytes, from, count),
            None => bits_at(self.bytes, 0, u32::try_from(self.left).unwrap_or(0)) << (wanted - self.left),
        }
    }

    /// The next bits without going past them, as the highest ones of a number. There are 57 at least, if so many are left.
    pub(super) fn peek(&self) -> Option<u64> {
        // The eight bytes that end with the byte in which the next bit is.
        let end = self.left.div_ceil(8);
        let at = end.checked_sub(8)?;
        Some(eight_at(self.bytes, at) << (end * 8 - self.left))
    }

    /// Goes past so many bits, which are there.
    pub(super) fn pass(&mut self, count: usize) {
        self.left = self.left.saturating_sub(count);
    }

    /// Whether more bits were taken than there are.
    pub(super) const fn is_beyond(&self) -> bool {
        self.missing > 0
    }

    /// Whether all bits were taken, and no more.
    pub(super) const fn is_over(&self) -> bool {
        self.left == 0 && self.missing == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stream_is_read_from_its_end() {
        // The mark, then 101, 0000, 11110000 and 1.
        let mut stream = Back::new(&[0b1110_0001, 0b0000_0001, 0b0000_1101]).expect("it has a mark");
        assert_eq!(stream.next(3), 0b101);
        assert_eq!(stream.next(7), 0);
        assert_eq!(stream.peek(), None);
        assert_eq!(stream.next(9), 0b1_1110_0001);
        assert!(stream.is_over() && !stream.is_beyond());
        assert_eq!(stream.next(2), 0);
        assert!(stream.is_beyond() && !stream.is_over());
        let mut stream = Back::new(&[0b101, 1]).expect("it has a mark");
        assert_eq!((stream.next(5), stream.next(5)), (0, 0b10100));
        assert!(Back::new(&[1, 0]).is_err() && Back::new(&[]).is_err());
        let long: Vec<u8> = (1..=20).collect();
        let mut stream = Back::new(&long).expect("it has a mark");
        let peeked = stream.peek().expect("there is enough");
        assert_eq!(peeked >> 7, stream.next(57) as u64);
    }
}
