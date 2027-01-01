//! What the values of a Parquet column stand for. The file has only a few kinds of them, and says how they are meant.

use super::thrift::Struct;
use crate::data::broken::broken;
use crate::data::bytes::{utf8_from, uuid_of};
use crate::data::long::{whole_from_bytes, whole_from_unsigned, whole_from_wide};
use crate::data::moments::{Unit, date_of, moment_of, moment_of_wide, span_of, time_of, unit_of};
use crate::data::numbers::{decimal_of, half_of, single_of};
use crate::data::table::Affinity;
use crate::data::values::Cell;
use glint_num::nearest_f64;
use glint_plugin::fault::Done;

/// The kinds of values that a file has, by their numbers in the format.
pub mod physical {
    /// One bit.
    pub const BOOLEAN: i64 = 0;
    /// A whole number of four bytes.
    pub const INT32: i64 = 1;
    /// One of eight.
    pub const INT64: i64 = 2;
    /// One of twelve, which is always a date with a time.
    pub const INT96: i64 = 3;
    /// A number with decimals of four bytes.
    pub const FLOAT: i64 = 4;
    /// One of eight.
    pub const DOUBLE: i64 = 5;
    /// Any number of bytes.
    pub const BYTES: i64 = 6;
    /// Always the same number of bytes.
    pub const FIXED_BYTES: i64 = 7;
}

/// A value as it stands in the file.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Raw<'a> {
    /// Yes or no.
    Bool(bool),
    /// A whole number.
    Whole(i64),
    /// A number with decimals of 32 bits.
    Single(f32),
    /// One of 64 bits.
    Double(f64),
    /// Bytes.
    Bytes(&'a [u8]),
}

/// What a value stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Meaning {
    /// Yes or no.
    Bool,
    /// A whole number of so many bits.
    Whole {
        /// How many.
        bits: i64,
        /// Without a sign, the highest bit is a part of the number.
        is_signed: bool,
    },
    /// A number with decimals of 32 bits.
    Single,
    /// One of 64 bits.
    Double,
    /// One of 16 bits, as two bytes.
    Half,
    /// A number of which so many digits stand behind the point.
    Decimal(i64),
    /// Mere bytes.
    Bytes,
    /// A text.
    Text,
    /// The number of something that has sixteen bytes.
    Uuid,
    /// Days since the first one of 1970.
    Date,
    /// The time of the day, with so many units in a second.
    Time(i64),
    /// Units since the beginning of 1970.
    Moment(i64),
    /// Nanoseconds of the day, and the number of the day.
    OldMoment,
    /// Months, days and milliseconds.
    Span,
}

/// What a value stands for, and what the person reads as its type.
type Named = (Meaning, String);

/// What the description of a column says of its values. Newer files have a struct for it, and older ones a number. Those of
/// a text that nobody calls so are `marked` as such.
pub fn meaning_of(element: &Struct<'_>, is_text: bool) -> Done<Named> {
    if is_text {
        return Ok((Meaning::Text, "string".into()));
    }
    if let Some(logical) = element.struct_in(10)?
        && let Some(named) = from_logical(&logical)?
    {
        return Ok(named);
    }
    if let Some(named) = from_converted(element)? {
        return Ok(named);
    }
    from_physical(element)
}

fn from_logical(logical: &Struct<'_>) -> Done<Option<Named>> {
    let number = logical.first().unwrap_or(0);
    let Some(more) = logical.struct_in(number)? else {
        return from_plain_logical(number);
    };
    let unit = || -> Done<Unit> {
        let unit = more.struct_in(2)?.and_then(|unit| unit.first()).unwrap_or(1);
        unit_of(unit)
    };
    Ok(Some(match number {
        5 => decimal(more.number_in(2)?, more.number_in(1)?),
        7 => time(unit()?),
        8 => moment(unit()?, more.truth_in(1) == Some(true)),
        10 => whole(more.number_in(1)?.unwrap_or(32), more.truth_in(2) == Some(true)),
        _ => return from_plain_logical(number),
    }))
}

/// One that has nothing more to say.
fn from_plain_logical(number: i64) -> Done<Option<Named>> {
    Ok(Some(match number {
        1 => (Meaning::Text, "string".into()),
        4 => (Meaning::Text, "enum".into()),
        5 => decimal(None, None),
        6 => (Meaning::Date, "date".into()),
        7 => time(unit_of(1)?),
        8 => moment(unit_of(1)?, false),
        10 => whole(32, false),
        12 => (Meaning::Text, "json".into()),
        14 => (Meaning::Uuid, "uuid".into()),
        15 => (Meaning::Half, "half".into()),
        _ => return Ok(None),
    }))
}

fn from_converted(element: &Struct<'_>) -> Done<Option<Named>> {
    let number = element.number_in(6)?.unwrap_or(-1);
    Ok(Some(match number {
        0 => (Meaning::Text, "string".into()),
        4 => (Meaning::Text, "enum".into()),
        5 => decimal(element.number_in(8)?, element.number_in(7)?),
        6 => (Meaning::Date, "date".into()),
        7 | 8 => time(unit_of(number - 6)?),
        9 | 10 => moment(unit_of(number - 8)?, true),
        // Whole numbers of 8, 16, 32 and 64 bits: first the four without a sign, and then the four with one.
        11..=18 => whole(8 << ((number - 11) % 4), number >= 15),
        19 => (Meaning::Text, "json".into()),
        21 => (Meaning::Span, "interval".into()),
        _ => return Ok(None),
    }))
}

fn from_physical(element: &Struct<'_>) -> Done<Named> {
    Ok(match element.number_in(1)? {
        Some(physical::BOOLEAN) => (Meaning::Bool, "bool".into()),
        Some(physical::INT32) => whole(32, true),
        Some(physical::INT64) => whole(64, true),
        Some(physical::INT96) => (Meaning::OldMoment, "timestamp (ns)".into()),
        Some(physical::FLOAT) => (Meaning::Single, "float".into()),
        Some(physical::DOUBLE) => (Meaning::Double, "double".into()),
        Some(physical::FIXED_BYTES) => {
            let length = element.number_in(2)?.unwrap_or(0);
            (Meaning::Bytes, format!("binary({length})"))
        }
        _ => (Meaning::Bytes, "binary".into()),
    })
}

fn whole(bits: i64, is_signed: bool) -> Named {
    let sign = if is_signed { "" } else { "u" };
    (Meaning::Whole { bits, is_signed }, format!("{sign}int{bits}"))
}

fn decimal(digits: Option<i64>, behind_point: Option<i64>) -> Named {
    let (digits, behind) = (digits.unwrap_or(0), behind_point.unwrap_or(0));
    (Meaning::Decimal(behind), format!("decimal({digits}, {behind})"))
}

fn time(unit: Unit) -> Named {
    (Meaning::Time(unit.per_second), format!("time ({})", unit.name))
}

fn moment(unit: Unit, is_utc: bool) -> Named {
    let zone = if is_utc { ", UTC" } else { "" };
    (
        Meaning::Moment(unit.per_second),
        format!("timestamp ({}{zone})", unit.name),
    )
}

/// The day of 1970's beginning, counted from the year -4712.
const FIRST_DAY: i128 = 2_440_588;

impl Meaning {
    /// What such a type does to comparisons.
    #[must_use]
    pub const fn affinity(self) -> Affinity {
        match self {
            Self::Bool => Affinity::Boolean,
            Self::Whole { .. } => Affinity::Integer,
            Self::Single | Self::Double | Self::Half => Affinity::Real,
            Self::Decimal(_) => Affinity::Numeric,
            Self::Bytes => Affinity::Blob,
            Self::Text | Self::Uuid | Self::Date | Self::Time(_) | Self::Moment(_) | Self::OldMoment | Self::Span => {
                Affinity::Text
            }
        }
    }

    /// The value as a cell.
    pub fn cell_of(self, raw: Raw<'_>) -> Done<Cell> {
        Ok(match (self, raw) {
            (Self::Whole { is_signed: true, .. }, raw) => whole_of(raw)?,
            (Self::Whole { bits, is_signed: false }, raw) => without_sign(&whole_of(raw)?, bits)?,
            (Self::Text, Raw::Bytes(bytes)) => Cell::Text(utf8_from(bytes)?),
            (Self::Double, Raw::Double(number)) => Cell::real(number),
            (Self::Single, Raw::Single(number)) => single_of(number),
            (Self::Single | Self::Double, raw) => Cell::real(real_of(raw)?),
            (Self::Bool, raw) => Cell::Bool(raw == Raw::Bool(true)),
            (Self::Date, raw) => date_of(short_of(raw)?),
            (Self::Time(per_second), raw) => time_of(short_of(raw)?, per_second),
            (Self::Moment(per_second), raw) => match whole_of(raw)? {
                Cell::Whole(units) => moment_of(units, per_second),
                other => other,
            },
            (Self::Decimal(behind_point), raw) => decimal_of(&whole_of(raw)?, behind_point)?,
            (Self::Bytes, Raw::Bytes(bytes)) => Cell::Bytes(bytes.into()),
            (Self::Uuid, Raw::Bytes(bytes)) => Cell::text(uuid_of(bytes)),
            (Self::Half, Raw::Bytes(bytes)) => half_of(u16::from_le_bytes(*bytes.first_chunk().ok_or_else(broken)?)),
            (Self::Span, Raw::Bytes(bytes)) => {
                let [months, days, rest] = [0, 4, 8].map(|at| bytes.get(at..).and_then(<[u8]>::first_chunk).copied());
                let whole = |bytes: Option<[u8; 4]>| bytes.map(u32::from_le_bytes).ok_or_else(broken);
                span_of(whole(months)?.into(), whole(days)?.into(), whole(rest)?.into(), 1_000)
            }
            (Self::OldMoment, Raw::Bytes(bytes)) => {
                let time = u64::from_le_bytes(*bytes.first_chunk().ok_or_else(broken)?);
                let day = bytes.get(8..).and_then(<[u8]>::first_chunk).ok_or_else(broken)?;
                let days = i128::from(u32::from_le_bytes(*day)) - FIRST_DAY;
                moment_of_wide(days * 86_400_000_000_000 + i128::from(time), 1_000_000_000)
            }
            (Self::Text | Self::Bytes | Self::Uuid | Self::Half | Self::Span | Self::OldMoment, _) => Cell::Nothing,
        })
    }
}

/// A whole number, whatever it stands as in the file.
fn whole_of(raw: Raw<'_>) -> Done<Cell> {
    match raw {
        Raw::Whole(number) => Ok(Cell::Whole(number)),
        Raw::Bool(is) => Ok(Cell::Whole(i64::from(is))),
        Raw::Bytes(bytes) => whole_from_bytes(bytes).ok_or_else(broken),
        Raw::Single(_) | Raw::Double(_) => Err(broken()),
    }
}

/// One that no format has longer than 64 bits.
fn short_of(raw: Raw<'_>) -> Done<i64> {
    match whole_of(raw)? {
        Cell::Whole(number) => Ok(number),
        _ => Err(broken()),
    }
}

fn real_of(raw: Raw<'_>) -> Done<f64> {
    match raw {
        Raw::Double(number) => Ok(number),
        Raw::Single(number) => Ok(f64::from(number)),
        other => Ok(nearest_f64(short_of(other)?)),
    }
}

/// The same bits as a number without a sign.
fn without_sign(whole: &Cell, bits: i64) -> Done<Cell> {
    let (Cell::Whole(number), 0..=128) = (whole, bits) else {
        return Err(broken());
    };
    let all = number.cast_unsigned();
    match bits {
        0..=63 => Ok(whole_from_unsigned(all & ((1 << bits) - 1))),
        64 => Ok(whole_from_unsigned(all)),
        _ if *number >= 0 => Ok(Cell::Whole(*number)),
        127 | 128 => Err(broken()),
        _ => Ok(whole_from_wide((1_i128 << bits) + i128::from(*number))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_without_a_sign_has_the_highest_bit_too() {
        let unsigned = |bits| Meaning::Whole { bits, is_signed: false };
        for (bits, number, is) in [
            (8, -1, Cell::Whole(255)),
            (16, -2, Cell::Whole(65_534)),
            (32, -1, Cell::Whole(4_294_967_295)),
            (64, -1, Cell::Long("18446744073709551615".into())),
            (64, 7, Cell::Whole(7)),
        ] {
            assert_eq!(unsigned(bits).cell_of(Raw::Whole(number)), Ok(is));
        }
        assert!(unsigned(-1).cell_of(Raw::Whole(1)).is_err());
    }

    #[test]
    fn bytes_can_stand_for_anything() {
        let bytes = [0, 0x10, 0xa5, 0xd4, 0xe8, 0, 0, 0, 0x8c, 0x3d, 0x25, 0];
        assert_eq!(
            Meaning::OldMoment.cell_of(Raw::Bytes(&bytes)),
            Ok(Cell::text("1970-01-01 00:16:40"))
        );
        assert_eq!(
            Meaning::Span.cell_of(Raw::Bytes(&[1, 0, 0, 0, 2, 0, 0, 0, 0xac, 0x0d, 0, 0])),
            Ok(Cell::text("P1M2DT3.5S"))
        );
        assert_eq!(
            Meaning::Decimal(2).cell_of(Raw::Bytes(&[0xff, 0x38])),
            Ok(Cell::Decimal("-2.00".into()))
        );
        assert_eq!(Meaning::Half.cell_of(Raw::Bytes(&[0, 0x3c])), Ok(Cell::Real(1.0)));
        for meaning in [Meaning::Half, Meaning::Span, Meaning::OldMoment, Meaning::Decimal(99)] {
            assert!(meaning.cell_of(Raw::Bytes(&[1])).is_err());
        }
        assert_eq!(Meaning::Text.cell_of(Raw::Whole(1)), Ok(Cell::Nothing));
    }
}
