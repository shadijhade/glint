//! The types of the values in an Arrow file: what they are called, and how they lie in the file.

use super::flat::Flat;
use crate::data::broken::broken;
use crate::data::bytes::{utf8_from, uuid_of};
use crate::data::long::{whole_from_bytes, whole_from_unsigned, whole_from_wide};
use crate::data::moments::{date_of, moment_of, span_of, time_of, unit_of};
use crate::data::numbers::{decimal_of, half_of, single_of};
use crate::data::table::Affinity;
use crate::data::values::Cell;
use glint_plugin::fault::{Done, Fault};
use glint_plugin::say;

/// How values lie in the file. What is nested has the layouts of the fields in it, too.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Layout {
    /// Nowhere: none is there.
    Nothing,
    /// One bit for each.
    Bits,
    /// Each has the same number of bytes.
    Fixed(Fixed),
    /// One is behind the other, and the places between them stand before, each with so many bytes.
    Bytes {
        /// How many: 4 or 8.
        width: usize,
        /// Whether they are texts.
        is_text: bool,
    },
    /// Each has a place, and what is short stands there itself.
    Views {
        /// Whether they are texts.
        is_text: bool,
    },
    /// Each has a value in all of the fields inside.
    Struct,
    /// The items of all lists follow one another, with the places between the lists as for bytes.
    List {
        /// How many bytes a place has.
        width: usize,
        /// Whether the items are the pairs of a map.
        is_map: bool,
    },
    /// Each list has a place in the items, and a length.
    ListViews {
        /// How many bytes each of them has.
        width: usize,
    },
    /// Each list has so many items.
    FixedList(u64),
    /// Each value is in one of the fields inside, which have these numbers.
    Union {
        /// Whether each has a place of its own there.
        is_dense: bool,
        /// The numbers of the fields.
        numbers: Vec<i64>,
    },
    /// The first field says where each value of the second one ends.
    Runs,
}

/// What values are that have the same number of bytes each.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fixed {
    /// A whole number.
    Whole {
        /// How many bytes it has.
        width: usize,
        /// Without a sign, the highest bit is a part of the number.
        is_signed: bool,
    },
    /// A number with decimals of 16 bits.
    Half,
    /// One of 32 bits.
    Single,
    /// One of 64 bits.
    Double,
    /// A number of which so many digits stand behind the point.
    Decimal {
        /// How many bytes it has.
        width: usize,
        /// How many digits.
        behind_point: i64,
    },
    /// Days.
    Day,
    /// Milliseconds that make whole days.
    LongDay,
    /// The time of the day.
    Time {
        /// How many bytes it has.
        width: usize,
        /// How many units are in a second.
        per_second: i64,
    },
    /// Units since the beginning of 1970, of which so many are in a second.
    Moment(i64),
    /// A length of time in months.
    Months,
    /// One in days and milliseconds.
    DaysAndMillis,
    /// One in months, days and nanoseconds.
    MonthsDaysAndNanos,
    /// Mere bytes.
    Bytes(usize),
    /// The number of something that has sixteen bytes.
    Uuid,
}

/// How values lie in the file, what the person reads as their type, and what that does to comparisons.
pub type Kind = (Layout, String, Affinity);

/// The types without other fields in them, by their numbers in the format.
pub fn kind_of(number: i64, about: &Flat) -> Done<Kind> {
    let text = |layout: Layout| (layout, "string".into(), Affinity::Text);
    let binary = |layout: Layout| (layout, "binary".into(), Affinity::Blob);
    let bytes = |width: usize, is_text: bool| Layout::Bytes { width, is_text };
    Ok(match number {
        1 => (Layout::Nothing, "null".into(), Affinity::None),
        2 => whole(about.number_in(0, 4, 0)?, about.number_in(1, 1, 0)? != 0)?,
        3 => match about.number_in(0, 2, 0)? {
            0 => fixed(Fixed::Half, "half", Affinity::Real),
            1 => fixed(Fixed::Single, "float", Affinity::Real),
            2 => fixed(Fixed::Double, "double", Affinity::Real),
            _ => return Err(broken()),
        },
        4 => binary(bytes(4, false)),
        5 => text(bytes(4, true)),
        6 => (Layout::Bits, "bool".into(), Affinity::Boolean),
        7 => {
            let (digits, behind_point) = (about.number_in(0, 4, 0)?, about.number_in(1, 4, 0)?);
            let width = width_from(about.number_in(2, 4, 128)?)?;
            let name = format!("decimal({digits}, {behind_point})");
            fixed(Fixed::Decimal { width, behind_point }, &name, Affinity::Numeric)
        }
        8 if about.number_in(0, 2, 1)? == 0 => fixed(Fixed::Day, "date", Affinity::Text),
        8 => fixed(Fixed::LongDay, "date", Affinity::Text),
        9 => {
            let unit = unit_of(about.number_in(0, 2, 1)?)?;
            let time = Fixed::Time {
                width: width_from(about.number_in(1, 4, 32)?)?,
                per_second: unit.per_second,
            };
            fixed(time, &format!("time ({})", unit.name), Affinity::Text)
        }
        10 => {
            let unit = unit_of(about.number_in(0, 2, 0)?)?;
            // With a time zone, the file has the time in UTC all the same.
            let zone = if about.text_in(1)?.is_empty() { "" } else { ", UTC" };
            fixed(
                Fixed::Moment(unit.per_second),
                &format!("timestamp ({}{zone})", unit.name),
                Affinity::Text,
            )
        }
        11 => match about.number_in(0, 2, 0)? {
            0 => fixed(Fixed::Months, "interval", Affinity::Text),
            1 => fixed(Fixed::DaysAndMillis, "interval", Affinity::Text),
            2 => fixed(Fixed::MonthsDaysAndNanos, "interval", Affinity::Text),
            _ => return Err(broken()),
        },
        15 => {
            let width = about.number_in(0, 4, 0)?;
            let bytes = Fixed::Bytes(usize::try_from(width).map_err(|_| broken())?);
            fixed(bytes, &format!("binary({width})"), Affinity::Blob)
        }
        18 => {
            let (layout, _, affinity) = whole(64, true)?;
            (
                layout,
                format!("duration ({})", unit_of(about.number_in(0, 2, 1)?)?.name),
                affinity,
            )
        }
        19 => binary(bytes(8, false)),
        20 => text(bytes(8, true)),
        23 => binary(Layout::Views { is_text: false }),
        24 => text(Layout::Views { is_text: true }),
        _ => {
            return Err(Fault::said(say!("One of its columns has a type that isn't known here")));
        }
    })
}

/// The number of something, as sixteen bytes.
#[must_use]
pub fn uuid() -> Kind {
    fixed(Fixed::Uuid, "uuid", Affinity::Text)
}

fn fixed(fixed: Fixed, name: &str, affinity: Affinity) -> Kind {
    (Layout::Fixed(fixed), name.into(), affinity)
}

/// Whole numbers of so many bits.
pub fn whole(bits: i64, is_signed: bool) -> Done<Kind> {
    let whole = Fixed::Whole {
        width: width_from(bits)?,
        is_signed,
    };
    let sign = if is_signed { "" } else { "u" };
    Ok(fixed(whole, &format!("{sign}int{bits}"), Affinity::Integer))
}

/// How many bytes a whole number of so many bits has.
fn width_from(bits: i64) -> Done<usize> {
    match bits {
        8 => Ok(1),
        16 => Ok(2),
        32 => Ok(4),
        64 => Ok(8),
        128 => Ok(16),
        256 => Ok(32),
        _ => Err(broken()),
    }
}

/// A whole number, of whose bytes the lowest come first.
fn whole_from(bytes: &[u8], is_signed: bool) -> Done<Cell> {
    let eight = |bytes: &[u8]| -> Done<u64> {
        let mut eight = [0; 8];
        eight.get_mut(..bytes.len()).ok_or_else(broken)?.copy_from_slice(bytes);
        Ok(u64::from_le_bytes(eight))
    };
    Ok(match (bytes, is_signed) {
        ([byte], true) => Cell::Whole(byte.cast_signed().into()),
        ([a, b], true) => Cell::Whole(i16::from_le_bytes([*a, *b]).into()),
        ([a, b, c, d], true) => Cell::Whole(i32::from_le_bytes([*a, *b, *c, *d]).into()),
        (_, _) if bytes.len() <= 8 => {
            let number = eight(bytes)?;
            if is_signed {
                Cell::Whole(number.cast_signed())
            } else {
                whole_from_unsigned(number)
            }
        }
        (_, true) if bytes.len() == 16 => {
            whole_from_wide(i128::from_le_bytes(*bytes.first_chunk().ok_or_else(broken)?))
        }
        _ => {
            let sign = if is_signed { None } else { Some(0) };
            let digits: Vec<u8> = sign.into_iter().chain(bytes.iter().rev().copied()).collect();
            whole_from_bytes(&digits).ok_or_else(broken)?
        }
    })
}

/// A whole number that isn't too long for anything.
fn short_from(bytes: &[u8]) -> Done<i64> {
    match whole_from(bytes, true)? {
        Cell::Whole(number) => Ok(number),
        _ => Err(broken()),
    }
}

impl Fixed {
    /// How many bytes each value has.
    #[must_use]
    pub const fn width(self) -> usize {
        match self {
            Self::Whole { width, .. } | Self::Decimal { width, .. } | Self::Time { width, .. } | Self::Bytes(width) => {
                width
            }
            Self::Half => 2,
            Self::Single | Self::Day | Self::Months => 4,
            Self::Double | Self::LongDay | Self::Moment(_) | Self::DaysAndMillis => 8,
            Self::MonthsDaysAndNanos | Self::Uuid => 16,
        }
    }

    /// The value that these bytes are, of which there are as many as it has.
    pub fn cell_of(self, bytes: &[u8]) -> Done<Cell> {
        /// How many milliseconds a day has.
        const DAY: i64 = 86_400_000;
        let part = |from: usize, to: usize| short_from(bytes.get(from..to).ok_or_else(broken)?);
        Ok(match self {
            Self::Whole { is_signed, .. } => whole_from(bytes, is_signed)?,
            Self::Half => half_of(u16::from_le_bytes(*bytes.first_chunk().ok_or_else(broken)?)),
            Self::Single => single_of(f32::from_le_bytes(*bytes.first_chunk().ok_or_else(broken)?)),
            Self::Double => Cell::real(f64::from_le_bytes(*bytes.first_chunk().ok_or_else(broken)?)),
            Self::Decimal { behind_point, .. } => decimal_of(&whole_from(bytes, true)?, behind_point)?,
            Self::Day => date_of(short_from(bytes)?),
            // Where there is no value, there can be any number, and not only one of whole days.
            Self::LongDay => date_of(short_from(bytes)?.div_euclid(DAY)),
            Self::Time { per_second, .. } => time_of(short_from(bytes)?, per_second),
            Self::Moment(per_second) => moment_of(short_from(bytes)?, per_second),
            Self::Months => span_of(short_from(bytes)?, 0, 0, 1),
            Self::DaysAndMillis => span_of(0, part(0, 4)?, part(4, 8)?.into(), 1_000),
            Self::MonthsDaysAndNanos => span_of(part(0, 4)?, part(4, 8)?, part(8, 16)?.into(), 1_000_000_000),
            Self::Bytes(_) => Cell::Bytes(bytes.into()),
            Self::Uuid => Cell::text(uuid_of(bytes)),
        })
    }
}

/// Bytes as the value of a cell.
pub fn cell_from(bytes: &[u8], is_text: bool) -> Done<Cell> {
    if is_text {
        utf8_from(bytes).map(Cell::Text)
    } else {
        Ok(Cell::Bytes(bytes.into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whole_numbers_have_any_number_of_bytes() {
        let whole = |bytes: &[u8], is_signed| {
            Fixed::Whole {
                width: bytes.len(),
                is_signed,
            }
            .cell_of(bytes)
        };
        for (bytes, signed, unsigned) in [
            (&[0xfe_u8][..], "-2", "254"),
            (&[0xfe, 0xff], "-2", "65534"),
            (&[0xfe, 0xff, 0xff, 0xff], "-2", "4294967294"),
            (&[0xff; 8], "-1", "18446744073709551615"),
            (&[0xff; 16], "-1", "340282366920938463463374607431768211455"),
            (&[7; 2], "1799", "1799"),
        ] {
            let digits = |cell: Done<Cell>| cell.map(|cell| crate::data::long::digits_of(&cell).to_string());
            assert_eq!(digits(whole(bytes, true)).as_deref(), Ok(signed));
            assert_eq!(digits(whole(bytes, false)).as_deref(), Ok(unsigned));
        }
    }

    #[test]
    fn a_length_of_time_is_written_in_three_ways() {
        let bytes = [
            &1_i32.to_le_bytes()[..],
            &2_i32.to_le_bytes(),
            &3_500_000_000_i64.to_le_bytes(),
        ]
        .concat();
        assert_eq!(Fixed::MonthsDaysAndNanos.cell_of(&bytes), Ok(Cell::text("P1M2DT3.5S")));
        assert_eq!(Fixed::DaysAndMillis.cell_of(&bytes[..8]), Ok(Cell::text("P1DT0.002S")));
        assert_eq!(Fixed::Months.cell_of(&bytes[..4]), Ok(Cell::text("P1M")));
        assert_eq!(
            Fixed::LongDay.cell_of(&(-1_i64).to_le_bytes()),
            Ok(Cell::text("1969-12-31"))
        );
        assert!(Fixed::Uuid.width() == 16 && Fixed::Double.cell_of(&[1]).is_err());
    }
}
