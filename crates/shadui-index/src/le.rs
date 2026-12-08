//! Little-endian numbers out of a byte slice. Each is `None` when the slice ends before the number does, so a
//! short or damaged buffer is an error to whoever reads it and never a panic.

#![forbid(unsafe_code)]

pub(crate) fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(*b.get(at..)?.first_chunk()?))
}

pub(crate) fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(*b.get(at..)?.first_chunk()?))
}

pub(crate) fn u64_at(b: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_le_bytes(*b.get(at..)?.first_chunk()?))
}

pub(crate) fn i64_at(b: &[u8], at: usize) -> Option<i64> {
    Some(i64::from_le_bytes(*b.get(at..)?.first_chunk()?))
}

pub(crate) fn u128_at(b: &[u8], at: usize) -> Option<u128> {
    Some(u128::from_le_bytes(*b.get(at..)?.first_chunk()?))
}

/// A pointer-sized number, such as an address Windows wrote into a buffer.
pub(crate) fn usize_at(b: &[u8], at: usize) -> Option<usize> {
    Some(usize::from_le_bytes(*b.get(at..)?.first_chunk()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_whole_numbers_and_nothing_past_the_end() {
        let bytes = [1u8, 2, 3, 4, 5, 6, 7, 8, 9];
        assert_eq!(u16_at(&bytes, 0), Some(0x0201));
        assert_eq!(u32_at(&bytes, 1), Some(0x0504_0302));
        assert_eq!(u64_at(&bytes, 1), Some(0x0908_0706_0504_0302));
        assert_eq!(i64_at(&bytes, 0), Some(0x0807_0605_0403_0201));
        assert_eq!(u16_at(&bytes, 8), None);
        assert_eq!(u64_at(&bytes, 2), None);
        assert_eq!(u128_at(&bytes, 0), None);
        assert_eq!(u32_at(&bytes, usize::MAX), None);
        assert_eq!(usize_at(&bytes, 0), Some(0x0807_0605_0403_0201));
        assert_eq!(usize_at(&bytes, 2), None);
    }
}
