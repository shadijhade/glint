//! Unpacks what was packed with Deflate (RFC 1951): the data in a PNG, a PDF, a GZIP or a ZIP. Of what is cut off or broken it
//! gives all that comes before that, and it says where the packed bytes end, as others can follow.

use super::fault::Done;
use miniz_oxide::inflate::TINFLStatus;
use miniz_oxide::inflate::core::{DecompressorOxide, decompress, inflate_flags};

/// The most bytes that are unpacked when nothing is said: a small file can hold more than there is memory for.
pub const MOST: usize = 256 << 20;

/// What is around the packed bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wrapped {
    /// Nothing, as in a ZIP.
    Raw,
    /// What zlib puts there, as in a PNG or a PDF.
    Zlib,
    /// What GZIP does.
    Gzip,
}

/// What was unpacked.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Unpacked {
    /// The bytes.
    pub bytes: Vec<u8>,
    /// How many of the packed bytes belong to it.
    pub length: usize,
    /// Whether this is all of it, and the sum behind it is right.
    pub is_whole: bool,
}

/// Unpacks the bytes that `packed` begins with, up to `most` of them.
#[must_use]
pub fn unpack(packed: &[u8], wrapped: Wrapped, most: usize) -> Unpacked {
    let Some(begins) = begins(packed, wrapped) else {
        return Unpacked::default();
    };
    let inside = packed.get(begins..).unwrap_or_default();
    let (bytes, used, is_whole) = unpack_raw(inside, most);
    let end = begins + used;
    let sums = match wrapped {
        Wrapped::Raw => 0,
        Wrapped::Zlib => 4,
        Wrapped::Gzip => 8,
    };
    let sum = is_whole.then(|| packed.get(end..end + sums)).flatten();
    let number = |sum: &[u8], of: fn([u8; 4]) -> u32| sum.first_chunk().copied().map(of);
    let is_right = sum.is_some_and(|sum| match wrapped {
        Wrapped::Raw => true,
        Wrapped::Zlib => number(sum, u32::from_be_bytes) == Some(adler32(&bytes)),
        Wrapped::Gzip => {
            let (own, length) = sum.split_at(4);
            let count = bytes.len() as u64 & 0xffff_ffff;
            number(own, u32::from_le_bytes) == Some(crc32(&bytes))
                && number(length, u32::from_le_bytes).map(u64::from) == Some(count)
        }
    });
    Unpacked {
        length: (end + if is_whole { sums } else { 0 }).min(packed.len()),
        is_whole: is_right,
        bytes,
    }
}

/// Where the packed bytes begin, or `None` when it isn't wrapped so.
fn begins(packed: &[u8], wrapped: Wrapped) -> Option<usize> {
    match (wrapped, packed) {
        (Wrapped::Raw, _) => Some(0),
        (Wrapped::Zlib, [first, second, ..]) => {
            let is_zlib = first & 15 == 8 && ((u32::from(*first) << 8) | u32::from(*second)).is_multiple_of(31);
            (is_zlib && second & 32 == 0).then_some(2)
        }
        (Wrapped::Gzip, [0x1f, 0x8b, 8, has, ..]) => {
            let mut at = 10;
            if has & 4 != 0 {
                let long = packed.get(at..at + 2)?;
                at += 2 + usize::from(long[0]) + (usize::from(long[1]) << 8);
            }
            // The name of the file and a remark, each with a zero at its end.
            for text in [8, 16] {
                if has & text != 0 {
                    at += packed.get(at..)?.iter().position(|byte| *byte == 0)? + 1;
                }
            }
            at += usize::from(has & 2 != 0) * 2;
            (at <= packed.len()).then_some(at)
        }
        _ => None,
    }
}

/// What these bytes are unpacked, how many of them that took, and whether it came to its end.
fn unpack_raw(packed: &[u8], most: usize) -> (Vec<u8>, usize, bool) {
    /// How many bytes back a run can be taken over from.
    const WAY: usize = 32 << 10;
    let mut unpacks = Box::new(DecompressorOxide::new());
    let mut bytes = vec![0; packed.len().saturating_mul(4).clamp(1_024, 1 << 24).min(most)];
    let (mut used, mut have) = (0, 0);
    loop {
        let flags = inflate_flags::TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF;
        let left = packed.get(used..).unwrap_or_default();
        let (status, took, gave) = decompress(&mut unpacks, left, &mut bytes, have, flags);
        used += took;
        have += gave;
        match status {
            TINFLStatus::HasMoreOutput if bytes.len() < most => {
                let more = bytes.len().max(WAY).saturating_mul(2).min(most);
                let missing = more - bytes.len();
                if bytes.try_reserve_exact(missing).is_err() {
                    break;
                }
                bytes.resize(more, 0);
            }
            TINFLStatus::Done => {
                bytes.truncate(have);
                return (bytes, used, true);
            }
            _ => break,
        }
    }
    bytes.truncate(have);
    (bytes, used, false)
}

/// Unpacks bytes that come in pieces, and have nothing around them. Of what comes of them it holds no more than the last
/// 256 KB, however much that is.
pub struct Unpacks {
    state: Box<DecompressorOxide>,
    /// The last of what came of them, and where the next byte goes.
    ring: Box<[u8]>,
    at: usize,
    is_over: bool,
}

impl Default for Unpacks {
    fn default() -> Self {
        /// As many bytes as a power of two, and more than the longest way back.
        const RING: usize = 256 << 10;
        Self {
            state: Box::new(DecompressorOxide::new()),
            ring: vec![0; RING].into(),
            at: 0,
            is_over: false,
        }
    }
}

impl Unpacks {
    /// Unpacks the next `packed` bytes, and has `take` look at what comes of them, one part after another. It is false when
    /// they can't be what stands there.
    ///
    /// # Errors
    ///
    /// What `take` ends with.
    pub fn go_on(&mut self, packed: &[u8], mut take: impl FnMut(&[u8]) -> Done) -> Done<bool> {
        let mut left = packed;
        while !self.is_over {
            let flags = inflate_flags::TINFL_FLAG_HAS_MORE_INPUT;
            let (status, took, gave) = decompress(&mut self.state, left, &mut self.ring, self.at, flags);
            left = left.get(took..).unwrap_or_default();
            if gave > 0 {
                take(&self.ring[self.at..self.at + gave])?;
            }
            self.at = (self.at + gave) % self.ring.len();
            match status {
                TINFLStatus::HasMoreOutput => {}
                TINFLStatus::NeedsMoreInput => return Ok(true),
                TINFLStatus::Done => self.is_over = true,
                _ => return Ok(false),
            }
        }
        Ok(left.is_empty())
    }

    /// Whether the end of the packed bytes has come.
    #[must_use]
    pub const fn is_over(&self) -> bool {
        self.is_over
    }
}

/// The sum behind what zlib packs.
#[must_use]
pub fn adler32(bytes: &[u8]) -> u32 {
    const PRIME: u32 = 65_521;
    let (mut low, mut high) = (1_u32, 0_u32);
    // So many can be added before the numbers get too large.
    for part in bytes.chunks(5_552) {
        for byte in part {
            low += u32::from(*byte);
            high += low;
        }
        low %= PRIME;
        high %= PRIME;
    }
    (high << 16) | low
}

/// The sum that GZIP, ZIP and PNG have, of bytes that come one after another.
#[derive(Debug, Clone)]
pub struct Crc32(u32);

impl Default for Crc32 {
    fn default() -> Self {
        Self(u32::MAX)
    }
}

impl Crc32 {
    /// Adds the next `bytes`.
    pub fn add(&mut self, bytes: &[u8]) {
        self.0 = bytes.iter().fold(self.0, |sum, byte| {
            let [low, ..] = sum.to_le_bytes();
            SUMS[usize::from(low ^ byte)] ^ (sum >> 8)
        });
    }

    /// The sum of all so far.
    #[must_use]
    pub const fn sum(&self) -> u32 {
        !self.0
    }
}

/// The sum that GZIP, ZIP and PNG have.
#[must_use]
pub fn crc32(bytes: &[u8]) -> u32 {
    let mut sum = Crc32::default();
    sum.add(bytes);
    sum.sum()
}

/// What each byte adds to that sum.
const SUMS: [u32; 256] = {
    let mut sums = [0; 256];
    let mut byte = 0;
    while byte < 256 {
        #[expect(
            clippy::cast_possible_truncation,
            reason = "it is below 256, and a const has no `try_from`"
        )]
        let mut rest = byte as u32;
        let mut bit = 0;
        while bit < 8 {
            rest = if rest & 1 == 1 {
                (rest >> 1) ^ 0xedb8_8320
            } else {
                rest >> 1
            };
            bit += 1;
        }
        sums[byte] = rest;
        byte += 1;
    }
    sums
};

#[cfg(test)]
mod tests {
    use super::*;
    use miniz_oxide::deflate::{compress_to_vec, compress_to_vec_zlib};

    fn text() -> Vec<u8> {
        (0..40_000_u32)
            .flat_map(|number| format!("{} ", number.wrapping_mul(7_919) % 1_000).into_bytes())
            .collect()
    }

    fn gzip(bytes: &[u8]) -> Vec<u8> {
        let count = u32::try_from(bytes.len()).expect("a short text");
        [
            &[0x1f, 0x8b, 8, 8 | 4, 0, 0, 0, 0, 0, 3, 2, 0, 7, 7][..],
            b"name\0",
            &compress_to_vec(bytes, 6),
            &crc32(bytes).to_le_bytes(),
            &count.to_le_bytes(),
        ]
        .concat()
    }

    #[test]
    fn what_was_packed_comes_out_with_its_length_whatever_follows_it() {
        let text = text();
        let packed = [
            (Wrapped::Raw, compress_to_vec(&text, 6)),
            (Wrapped::Zlib, compress_to_vec_zlib(&text, 6)),
            (Wrapped::Gzip, gzip(&text)),
        ];
        for (wrapped, packed) in packed {
            let length = packed.len();
            let followed = [&packed[..], b"and more"].concat();
            let unpacked = unpack(&followed, wrapped, MOST);
            assert_eq!(
                (unpacked.length, unpacked.is_whole, unpacked.bytes == text),
                (length, true, true),
                "{wrapped:?}"
            );
        }
        assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
        assert_eq!(adler32(b"Wikipedia"), 0x11e6_0398);
    }

    #[test]
    fn of_what_is_cut_off_broken_or_too_large_there_is_what_comes_before() {
        let text = text();
        let packed = compress_to_vec_zlib(&text, 6);
        let cut = unpack(&packed[..packed.len() / 2], Wrapped::Zlib, MOST);
        let same = cut
            .bytes
            .iter()
            .zip(&text)
            .take_while(|(one, other)| one == other)
            .count();
        assert_eq!(
            (cut.is_whole, same),
            (false, cut.bytes.len()),
            "of {} packed",
            packed.len()
        );
        assert!(same > 1_000, "{same}");
        assert_eq!(cut.length, packed.len() / 2);

        let small = unpack(&packed, Wrapped::Zlib, 1_000);
        assert!(!small.is_whole && small.bytes == text[..1_000]);

        let mut wrong = packed.clone();
        *wrong.last_mut().expect("a byte") ^= 1;
        let wrong = unpack(&wrong, Wrapped::Zlib, MOST);
        assert!(!wrong.is_whole && wrong.bytes == text && wrong.length == packed.len());

        for (none, wrapped) in [
            (&b""[..], Wrapped::Zlib),
            (b"PK", Wrapped::Zlib),
            (b"\x1f\x8b\x08", Wrapped::Gzip),
        ] {
            assert_eq!(unpack(none, wrapped, MOST), Unpacked::default());
        }
        assert_eq!(unpack(&[], Wrapped::Raw, MOST), Unpacked::default());
    }

    /// What comes of `packed` in pieces of so many bytes, whether it could be unpacked, and whether its end has come.
    fn in_pieces(packed: &[u8], size: usize) -> (Vec<u8>, bool, bool) {
        let (mut unpacks, mut all) = (Unpacks::default(), Vec::new());
        let is_right = packed.chunks(size).all(|piece| {
            let take = |part: &[u8]| {
                all.extend_from_slice(part);
                Ok(())
            };
            unpacks.go_on(piece, take) == Ok(true)
        });
        (all, is_right, unpacks.is_over())
    }

    #[test]
    fn what_comes_in_pieces_is_unpacked_piece_by_piece() {
        // More than the ring has room for.
        let text = text().repeat(10);
        assert!(text.len() > 1 << 20);
        let packed = compress_to_vec(&text, 6);
        for size in [1, 1_000, packed.len()] {
            assert!(in_pieces(&packed, size) == (text.clone(), true, true), "{size}");
        }
        let cut = in_pieces(&packed[..packed.len() - 3], 100);
        assert!(cut.1 && !cut.2 && text.starts_with(&cut.0));
        let followed = in_pieces(&[&packed[..], b"x"].concat(), 64);
        assert!(!followed.1 && followed.0 == text);
        let none = in_pieces(&[6], 1);
        assert_eq!(none, (Vec::new(), false, false));
        assert_eq!(in_pieces(&[], 1), (Vec::new(), true, false));
    }
}
