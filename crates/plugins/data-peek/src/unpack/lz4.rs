//! Unpacks LZ4: single blocks and those of Hadoop, as Parquet has them, and the frames of Arrow.

use super::{Source, Unpacks, add, all_of, repeat, room_for, whole};
use crate::data::broken::broken;
use glint_plugin::fault::Done;

/// Unpacks a block into so many bytes.
pub fn unpack(packed: &[u8], size: usize) -> Done<Vec<u8>> {
    let mut output = room_for(size, packed.len())?;
    read_block(packed, &mut output, size)?;
    whole(output, size)
}

/// What Parquet called LZ4 at first. Each program took that in its own way: Hadoop and Spark write blocks with their sizes,
/// and others a frame or a single block. Read as a size, the beginning of a single one is far too great.
pub fn unpack_old(packed: &[u8], size: usize) -> Done<Vec<u8>> {
    let Some(begin) = packed.first_chunk().filter(|_| packed.len() >= 8) else {
        return unpack(packed, size);
    };
    if u32::from_le_bytes(*begin) == MAGIC {
        return all_of(Frames::new(packed), packed.len(), size);
    }
    if number_from(*begin) > size {
        unpack(packed, size)
    } else {
        unpack_hadoop(packed, size)
    }
}

/// A number whose highest byte comes first.
fn number_from(bytes: [u8; 4]) -> usize {
    usize::try_from(u32::from_be_bytes(bytes)).unwrap_or(usize::MAX)
}

/// Each block says how long it gets. It consists of one or more parts, and each of these says how many bytes it has.
fn unpack_hadoop(packed: &[u8], size: usize) -> Done<Vec<u8>> {
    let mut output = room_for(size, packed.len())?;
    let mut rest = packed;
    let next = |rest: &mut &[u8]| -> Done<usize> {
        let (number, behind) = rest.split_first_chunk().ok_or_else(broken)?;
        *rest = behind;
        Ok(number_from(*number))
    };
    while !rest.is_empty() {
        let end = output.len() + next(&mut rest)?;
        while output.len() < end {
            let length = next(&mut rest)?;
            let (block, behind) = rest.split_at_checked(length).ok_or_else(broken)?;
            rest = behind;
            let before = output.len();
            read_block(block, &mut output, size)?;
            if output.len() == before {
                return Err(broken());
            }
        }
    }
    whole(output, size)
}

/// What a frame begins with, and what says of a block in it that it is as it was.
const MAGIC: u32 = 0x184d_2204;
const IS_PLAIN: u32 = 0x8000_0000;

/// The ways back have two bytes, also those that lead to a block before.
const REACH: usize = 1 << 16;

/// Unpacks the blocks of a frame.
pub struct Frames<S> {
    source: S,
    /// What the head of the frame says, once it has been read.
    head: Option<Head>,
    /// What stands before the next block, and what that says: how long it is, and whether it is packed.
    next: Option<u32>,
}

#[derive(Clone, Copy)]
struct Head {
    has_checksums: bool,
    /// How many bytes a block becomes at most.
    most: usize,
}

impl<S: Source> Frames<S> {
    /// Nothing is unpacked yet.
    pub const fn new(source: S) -> Self {
        Self {
            source,
            head: None,
            next: None,
        }
    }

    fn take<const COUNT: usize>(&mut self) -> Done<[u8; COUNT]> {
        let mut bytes = [0; COUNT];
        match self.source.read_exact(&mut bytes) {
            Ok(()) => Ok(bytes),
            Err(_) => Err(self.source.wrong()),
        }
    }

    fn read_head(&mut self) -> Done<Head> {
        let [a, b, c, d, flags, lengths] = self.take()?;
        let has_dictionary = flags & 1 != 0;
        if u32::from_le_bytes([a, b, c, d]) != MAGIC || has_dictionary {
            return Err(broken());
        }
        // The size of all, if it is there, and a checksum of the head.
        if flags & 8 != 0 {
            self.take::<8>()?;
        }
        self.take::<1>()?;
        // The number 4 means 64 KB, 5 means 256 KB, and so on up to 7.
        Ok(Head {
            has_checksums: flags & 16 != 0,
            most: 1 << (8 + 2 * usize::from((lengths >> 4) & 7)),
        })
    }
}

impl<S: Source> Unpacks for Frames<S> {
    fn reach(&mut self) -> Done<Option<usize>> {
        if self.head.is_none() {
            self.head = Some(self.read_head()?);
        }
        if self.next.is_none() {
            self.next = Some(u32::from_le_bytes(self.take()?));
        }
        Ok(self.next.filter(|next| *next != 0).map(|_| REACH))
    }

    fn go_on(&mut self, to: &mut Vec<u8>) -> Done {
        let (Some(head), Some(start)) = (self.head, self.next.take()) else {
            return Ok(());
        };
        let length = usize::try_from(start & !IS_PLAIN).map_err(|_| broken())?;
        // No block is packed to become longer.
        if length > head.most.max(REACH) {
            return Err(broken());
        }
        let mut block = vec![0; length];
        if self.source.read_exact(&mut block).is_err() {
            return Err(self.source.wrong());
        }
        if start & IS_PLAIN != 0 {
            to.extend_from_slice(&block);
        } else {
            let most = to.len() + head.most;
            read_block(&block, to, most)?;
        }
        if head.has_checksums {
            self.take::<4>()?;
        }
        Ok(())
    }
}

/// Unpacks a block behind what is there, until there are `most` bytes.
fn read_block(bytes: &[u8], to: &mut Vec<u8>, most: usize) -> Done {
    let mut at = 0;
    // A length whose first four bits stand in the token. If they are all set, bytes follow that are added to it.
    let length_from = |at: &mut usize, bits: u8| -> Done<usize> {
        let mut length = usize::from(bits);
        let mut more = if bits < 15 { 0 } else { 255 };
        while more == 255 {
            more = *bytes.get(*at).ok_or_else(broken)?;
            *at += 1;
            length += usize::from(more);
        }
        Ok(length)
    };
    while let Some(token) = bytes.get(at) {
        at += 1;
        let plain = length_from(&mut at, token >> 4)?;
        add(to, bytes, at, plain, most)?;
        at += plain;
        // The last sequence has nothing to repeat.
        if at == bytes.len() {
            return Ok(());
        }
        let Some([low, high]) = bytes.get(at..at + 2) else {
            return Err(broken());
        };
        at += 2;
        let length = length_from(&mut at, token & 15)? + 4;
        repeat(to, usize::from(*low) + usize::from(*high) * 256, length, most)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// "Glint", then twenty letters from five back, and "!".
    const BLOCK: [u8; 11] = [0x5f, b'G', b'l', b'i', b'n', b't', 5, 0, 1, 0x10, b'!'];
    const TEXT: &[u8] = b"GlintGlintGlintGlintGlint!";

    #[test]
    fn a_block_is_unpacked() {
        assert_eq!(unpack(&BLOCK, TEXT.len()).as_deref(), Ok(TEXT));
        assert_eq!(unpack_old(&BLOCK, TEXT.len()).as_deref(), Ok(TEXT));
        // A length can have several bytes of its own.
        let long = [&[0xf0, 255, 30][..], &[9; 300]].concat();
        assert_eq!(unpack(&long, 300), Ok(vec![9; 300]));
        for (packed, size) in [
            (&BLOCK[..], 25),
            (&BLOCK, 27),
            (&BLOCK[..7], 26),
            (&BLOCK[..4], 26),
            (&[0x0f, 1, 0][..], 26),
            (&[], 1),
        ] {
            assert_eq!(unpack(packed, size), Err(broken()));
        }
    }

    #[test]
    fn hadoop_writes_the_sizes_before_its_blocks() {
        let size = |size: usize| u32::try_from(size).expect("it is small").to_be_bytes();
        let part = [&size(BLOCK.len())[..], &BLOCK].concat();
        let page = [&size(2 * TEXT.len())[..], &part, &part, &size(TEXT.len()), &part].concat();
        assert_eq!(unpack_old(&page, 3 * TEXT.len()), Ok(TEXT.repeat(3)));
        assert_eq!(unpack_old(&page[..page.len() - 1], 3 * TEXT.len()), Err(broken()));
        // Nothing comes of a part without bytes.
        assert_eq!(
            unpack_old(&[&size(9)[..], &size(0), &size(0)].concat(), 9),
            Err(broken())
        );
    }

    #[test]
    fn a_block_of_a_frame_can_repeat_what_stands_in_the_one_before() {
        let frame = [
            &MAGIC.to_le_bytes()[..],
            &[0x48, 0x40, 0, 0, 0, 0, 0, 0, 0, 0, 0],
            &[11, 0, 0, 0],
            &BLOCK,
            // Five letters from six back.
            &[3, 0, 0, 0, 0x01, 6, 0],
            &[2, 0, 0, 0x80, b'?', b'?'],
            &[0; 4],
        ]
        .concat();
        let text = [TEXT, b"Glint", b"??"].concat();
        assert_eq!(unpack_old(&frame, text.len()), Ok(text));
        let mut with_checksums = frame;
        with_checksums[4] |= 16;
        assert_eq!(unpack_old(&with_checksums, 33), Err(broken()));
        with_checksums[4] |= 1;
        assert_eq!(unpack_old(&with_checksums, 33), Err(broken()));
    }
}
