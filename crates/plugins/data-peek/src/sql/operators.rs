//! What the operators of SQL do that calculate something of two values. Where one is missing, so is the result.

use super::json::{As, extract};
use super::numbers::{Number, integer_of, number_of, real_of, text_of};
use super::syntax::Operator;
use crate::data::long::whole_from_wide;
use crate::data::memory::shortage;
use crate::data::values::Cell;
use glint_plugin::fault::Done;

/// How many bytes a text can have that is put together of others.
pub const LONGEST: usize = 1 << 28;

/// Works something out of two values that are both there.
pub type Calculate = fn(&Cell, &Cell) -> Done<Cell>;

/// What an operator calculates. Those that compare something, and AND and OR, aren't among them.
#[must_use]
pub fn calculation_of(operator: Operator) -> Option<Calculate> {
    Some(match operator {
        Operator::Plus => |a, b| arithmetic(a, b, i64::checked_add, i128::checked_add, |a, b| a + b),
        Operator::Minus => |a, b| arithmetic(a, b, i64::checked_sub, i128::checked_sub, |a, b| a - b),
        Operator::Times => |a, b| arithmetic(a, b, i64::checked_mul, i128::checked_mul, |a, b| a * b),
        Operator::Divide => |a, b| {
            if real_of(b)? == 0.0 {
                return Ok(Cell::Nothing);
            }
            arithmetic(a, b, i64::checked_div, i128::checked_div, |a, b| a / b)
        },
        Operator::Remainder => remainder,
        Operator::BitAnd => |a, b| Ok(whole_from_wide(integer_of(a)? & integer_of(b)?)),
        Operator::BitOr => |a, b| Ok(whole_from_wide(integer_of(a)? | integer_of(b)?)),
        Operator::ShiftLeft => |a, b| Ok(Cell::Whole(shifted(integer_of(a)?, integer_of(b)?))),
        Operator::ShiftRight => |a, b| Ok(Cell::Whole(shifted(integer_of(a)?, integer_of(b)?.saturating_neg()))),
        Operator::Join => |a, b| {
            let (a, b) = (text_of(a)?, text_of(b)?);
            if a.len() + b.len() > LONGEST {
                return Err(shortage());
            }
            let mut both = String::with_capacity(a.len() + b.len());
            both.push_str(&a);
            both.push_str(&b);
            Ok(Cell::text(both))
        },
        Operator::Json => |a, b| extract(a, b, As::Json),
        Operator::JsonValue => |a, b| extract(a, b, As::Value),
        Operator::Or
        | Operator::And
        | Operator::Equal
        | Operator::Is
        | Operator::Less
        | Operator::LessOrEqual
        | Operator::Greater
        | Operator::GreaterOrEqual => return None,
    })
}

/// Whole numbers stay whole, unless the result has more than 64 bits.
fn arithmetic(
    first: &Cell,
    second: &Cell,
    short: fn(i64, i64) -> Option<i64>,
    wide: fn(i128, i128) -> Option<i128>,
    real: fn(f64, f64) -> f64,
) -> Done<Cell> {
    if let (Cell::Whole(a), Cell::Whole(b)) = (first, second)
        && let Some(result) = short(*a, *b)
    {
        return Ok(Cell::Whole(result));
    }
    let (a, b) = (number_of(first)?, number_of(second)?);
    if let (Number::Whole(a), Number::Whole(b)) = (a, b)
        && let Some(result) = wide(a, b).and_then(|result| i64::try_from(result).ok())
    {
        return Ok(Cell::Whole(result));
    }
    Ok(Cell::real(real(a.real(), b.real())))
}

/// What a division leaves. It is one of whole numbers, whatever the two are.
fn remainder(first: &Cell, second: &Cell) -> Done<Cell> {
    let Some(rest) = integer_of(first)?.checked_rem(integer_of(second)?) else {
        return Ok(Cell::Nothing);
    };
    let are_whole = matches!(
        (number_of(first)?, number_of(second)?),
        (Number::Whole(_), Number::Whole(_))
    );
    Ok(if are_whole {
        whole_from_wide(rest)
    } else {
        Cell::Real(Number::Whole(rest).real())
    })
}

/// Moves the bits of a number to the left, or to the right by less than 0. What is above 64 bits is lost.
fn shifted(value: i128, by: i128) -> i64 {
    let low = |value: i128| {
        #[expect(clippy::cast_possible_truncation, reason = "only the lowest 64 bits are wanted")]
        let low = value as i64;
        low
    };
    match by {
        ..=-64 => i64::from(value >= 0) - 1,
        -63..0 => low(value >> -by),
        0..64 => low(value << by),
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(operator: Operator, first: &Cell, second: &Cell) -> Cell {
        calculation_of(operator).expect("it calculates")(first, second).expect("it never fails")
    }

    #[test]
    fn whole_numbers_stay_whole_while_they_fit() {
        let (max, min) = (Cell::Whole(i64::MAX), Cell::Whole(i64::MIN));
        for (operator, first, second, is) in [
            (Operator::Plus, Cell::Whole(2), Cell::Whole(3), Cell::Whole(5)),
            (
                Operator::Plus,
                max.clone(),
                Cell::Whole(1),
                Cell::Real(9.223_372_036_854_776e18),
            ),
            (Operator::Minus, Cell::text("10.5"), Cell::Whole(3), Cell::Real(7.5)),
            (
                Operator::Times,
                Cell::Whole(1 << 40),
                Cell::Whole(1 << 40),
                Cell::Real(1.208_925_819_614_629_2e24),
            ),
            (Operator::Divide, Cell::Whole(7), Cell::Whole(2), Cell::Whole(3)),
            (Operator::Divide, Cell::Whole(7), Cell::Real(2.0), Cell::Real(3.5)),
            (Operator::Divide, Cell::Whole(7), Cell::Whole(0), Cell::Nothing),
            (
                Operator::Divide,
                min.clone(),
                Cell::Whole(-1),
                Cell::Real(9.223_372_036_854_776e18),
            ),
            (Operator::Remainder, Cell::Whole(-7), Cell::Whole(3), Cell::Whole(-1)),
            (Operator::Remainder, Cell::Real(7.9), Cell::Whole(4), Cell::Real(3.0)),
            (Operator::Remainder, min, Cell::Whole(-1), Cell::Whole(0)),
            (Operator::Remainder, Cell::Whole(7), Cell::Real(0.5), Cell::Nothing),
            (Operator::BitAnd, Cell::Whole(6), Cell::text("3"), Cell::Whole(2)),
            (
                Operator::ShiftLeft,
                Cell::Whole(1),
                Cell::Whole(63),
                Cell::Whole(i64::MIN),
            ),
            (Operator::ShiftLeft, Cell::Whole(-8), Cell::Whole(-1), Cell::Whole(-4)),
            (Operator::ShiftRight, Cell::Whole(-8), Cell::Whole(99), Cell::Whole(-1)),
            (Operator::ShiftRight, Cell::Whole(8), Cell::Whole(99), Cell::Whole(0)),
            (Operator::Join, Cell::Whole(1), Cell::Real(2.0), Cell::text("12.0")),
        ] {
            assert_eq!(of(operator, &first, &second), is, "{first:?} {operator:?} {second:?}");
        }
        // Files can have whole numbers with more bits, and what comes of them is exact where it fits.
        let long = Cell::Long("18446744073709551615".into());
        assert_eq!(of(Operator::Remainder, &long, &Cell::Whole(10)), Cell::Whole(5));
        assert_eq!(
            of(Operator::Minus, &long, &Cell::Long("18446744073709551614".into())),
            Cell::Whole(1)
        );
        assert_eq!(of(Operator::BitAnd, &long, &Cell::Whole(255)), Cell::Whole(255));
        assert_eq!(
            of(Operator::Plus, &long, &Cell::Whole(1)),
            Cell::Real(1.844_674_407_370_955_2e19)
        );
    }
}
