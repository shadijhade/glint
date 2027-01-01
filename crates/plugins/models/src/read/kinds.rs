//! The kinds of numbers that files have as bytes.

/// A kind of number.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// 8 bits with a sign.
    Char,
    /// 8 bits.
    Uchar,
    /// 16 bits with a sign.
    Short,
    /// 16 bits.
    Ushort,
    /// 32 bits with a sign.
    Int,
    /// 32 bits.
    Uint,
    /// A float of 32 bits.
    Float,
    /// A float of 64 bits.
    Double,
}

impl Kind {
    /// How many bytes it has.
    #[must_use]
    pub const fn size(self) -> usize {
        match self {
            Self::Char | Self::Uchar => 1,
            Self::Short | Self::Ushort => 2,
            Self::Int | Self::Uint | Self::Float => 4,
            Self::Double => 8,
        }
    }

    /// The largest one, which stands for 1 where the numbers are parts of a color or of a whole.
    #[must_use]
    pub const fn full(self) -> f64 {
        match self {
            Self::Char => 127.0,
            Self::Uchar | Self::Int | Self::Uint => 255.0,
            Self::Short => 32_767.0,
            Self::Ushort => 65_535.0,
            Self::Float | Self::Double => 1.0,
        }
    }

    /// The number that stands at `at` in `bytes`, with its lowest or its highest byte first.
    #[must_use]
    pub fn read(self, bytes: &[u8], at: usize, is_little: bool) -> Option<f64> {
        let rest = bytes.get(at..)?;
        let two = || order(*rest.first_chunk::<2>()?, is_little);
        let four = || order(*rest.first_chunk::<4>()?, is_little);
        Some(match self {
            Self::Char => f64::from(rest.first()?.cast_signed()),
            Self::Uchar => f64::from(*rest.first()?),
            Self::Short => f64::from(i16::from_le_bytes(two()?)),
            Self::Ushort => f64::from(u16::from_le_bytes(two()?)),
            Self::Int => f64::from(i32::from_le_bytes(four()?)),
            Self::Uint => f64::from(u32::from_le_bytes(four()?)),
            Self::Float => f64::from(f32::from_le_bytes(four()?)),
            Self::Double => f64::from_le_bytes(order(*rest.first_chunk()?, is_little)?),
        })
    }
}

/// The `bytes` of a number with the lowest one first.
#[expect(clippy::unnecessary_wraps, reason = "what calls it goes on with `?`")]
fn order<const SIZE: usize>(mut bytes: [u8; SIZE], is_little: bool) -> Option<[u8; SIZE]> {
    if !is_little {
        bytes.reverse();
    }
    Some(bytes)
}

/// The whole number in the two bytes at `at`, the lowest one first.
#[must_use]
pub fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(*bytes.get(at..)?.first_chunk()?))
}

/// The same of four bytes.
#[must_use]
pub fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(*bytes.get(at..)?.first_chunk()?))
}

/// The three floats of 32 bits in the twelve bytes from `at` on.
#[must_use]
pub fn three_at(bytes: &[u8], at: usize) -> Option<[f64; 3]> {
    let twelve: &[u8; 12] = bytes.get(at..)?.first_chunk()?;
    let (fours, _) = twelve.as_chunks::<4>();
    Some(std::array::from_fn(|axis| f64::from(f32::from_le_bytes(fours[axis]))))
}
