//! The boxes that a video of the MP4 family (MP4, MOV, 3GP) is a row of, each of its length, four letters and what is in it,
//! which may be boxes again.

use std::io::{Read, Seek};

/// The most that is read of a box.
const MOST: u64 = 64 << 20;
/// How many boxes are looked at for one. A video has a handful of them.
const BOXES: usize = 1000;

/// What is in the next box of this `kind` in `file`, which is read from where it stands, and stands behind that box then.
pub(super) fn next(file: &mut (impl Read + Seek), kind: [u8; 4]) -> Option<Vec<u8>> {
    for _ in 0..BOXES {
        let (length, name) = (number(file)?, bytes::<4>(file)?);
        let left = match length {
            // It goes on to the end of the file.
            0 => u64::MAX,
            // The real length follows, for a box of more than 4 GB.
            1 => u64::from_be_bytes(bytes(file)?).checked_sub(16)?,
            length => u64::from(length).checked_sub(8)?,
        };
        if name == kind {
            let mut inside = Vec::new();
            file.by_ref().take(left.min(MOST)).read_to_end(&mut inside).ok()?;
            return Some(inside);
        }
        file.seek_relative(i64::try_from(left).ok()?).ok()?;
    }
    None
}

/// What is in each of the boxes of this `kind` in `boxes`, up to one that is cut short.
pub(super) fn inside(mut boxes: &[u8], kind: [u8; 4]) -> impl Iterator<Item = &[u8]> {
    let all = std::iter::from_fn(move || {
        let (length, name) = (number(&mut boxes)?, bytes::<4>(&mut boxes)?);
        let length = usize::try_from(length).ok()?.checked_sub(8)?;
        let (body, rest) = boxes.split_at_checked(length)?;
        boxes = rest;
        Some((name, body))
    });
    all.filter(move |(name, _)| *name == kind).map(|(_, body)| body)
}

/// What is in the first box of the last of these `kinds`, each of which is in the first one of the kind before it.
pub(super) fn first<'a>(boxes: &'a [u8], kinds: &[&[u8; 4]]) -> Option<&'a [u8]> {
    kinds.iter().try_fold(boxes, |boxes, kind| inside(boxes, **kind).next())
}

/// The next number.
pub(super) fn number(from: &mut impl Read) -> Option<u32> {
    bytes(from).map(u32::from_be_bytes)
}

/// The next so many bytes.
pub(super) fn bytes<const N: usize>(from: &mut impl Read) -> Option<[u8; N]> {
    let mut bytes = [0; N];
    from.read_exact(&mut bytes).ok()?;
    Some(bytes)
}

/// Boxes as the tests write them.
#[cfg(test)]
pub(super) mod testing {
    /// A box of this `kind`.
    pub(crate) fn a_box(kind: &[u8], inside: &[u8]) -> Vec<u8> {
        let length = u32::try_from(8 + inside.len()).unwrap();
        [&length.to_be_bytes(), kind, inside].concat()
    }

    /// These numbers in a row.
    pub(crate) fn numbers(numbers: &[u32]) -> Vec<u8> {
        numbers.iter().flat_map(|n| n.to_be_bytes()).collect()
    }
}
