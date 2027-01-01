//! SQL's functions of numbers.

use super::numbers::{Comparing, Number, integer_of, real_of};
use super::scalar::{Scalar, real, reals, rounding, taking};
use crate::data::long::whole_from_wide;
use crate::data::table::Affinity;
use crate::data::values::Cell;
use glint_plugin::fault::Done;
use glint_plugin::{js, math};

/// The number that a value is. A text that is none has no root and the like, though it counts as 0 in a sum.
pub fn number_in(cell: &Cell) -> Done<Option<Number>> {
    let numeric = Comparing {
        affinity: Affinity::Numeric,
        ..Comparing::default()
    };
    let value = numeric.convert(cell)?;
    Ok(match &*value {
        Cell::Whole(number) => Some(Number::Whole((*number).into())),
        Cell::Real(number) => Some(Number::Real(*number)),
        Cell::Long(digits) => Some(
            digits
                .parse()
                .map_or_else(|_| Number::Real(crate::data::values::number_in(digits)), Number::Whole),
        ),
        _ => None,
    })
}

fn absolute(values: &[Cell]) -> Done<Cell> {
    let [value, ..] = values else { return Ok(Cell::Nothing) };
    Ok(match number_in(value)? {
        Some(Number::Whole(number)) if !matches!(value, Cell::Text(_)) => whole_from_wide(number.saturating_abs()),
        _ => Cell::Real(real_of(value)?.abs()),
    })
}

/// Rounds to so many digits behind the point. Halves go away from 0.
fn round(values: &[Cell]) -> Done<Cell> {
    /// From here on there are no decimals.
    const WHOLE: f64 = 4_503_599_627_370_496.0;
    let [value, rest @ ..] = values else {
        return Ok(Cell::Nothing);
    };
    let number = real_of(value)?;
    let places = rest.first().map_or(Ok(0), integer_of)?.clamp(0, 30);
    Ok(Cell::Real(if number.abs() >= WHOLE {
        number
    } else if places == 0 {
        (number + if number < 0.0 { -0.5 } else { 0.5 }).trunc()
    } else {
        js::fixed(number, usize::try_from(places).unwrap_or(0))
            .parse()
            .unwrap_or(number)
    }))
}

fn sign_of(values: &[Cell]) -> Done<Cell> {
    let number = values.first().map_or(Ok(None), number_in)?;
    Ok(number.map(Number::real).map_or(Cell::Nothing, |number| {
        Cell::Whole(i64::from(number > 0.0) - i64::from(number < 0.0))
    }))
}

/// A logarithm. There is none of 0.
fn above_0(calculate: fn(f64) -> f64, number: f64) -> f64 {
    if number > 0.0 { calculate(number) } else { f64::NAN }
}

/// One with the base 10 or, of two numbers, the logarithm of the second to the first one. There is none to 1 or less.
fn logarithm(values: &[Cell]) -> Done<Cell> {
    let mut numbers = Vec::new();
    for value in values {
        match number_in(value)? {
            Some(number) => numbers.push(number.real()),
            None => return Ok(Cell::Nothing),
        }
    }
    Ok(Cell::real(match numbers[..] {
        [number] => above_0(f64::log10, number),
        [base, number] if base > 1.0 && number > 0.0 => math::ln(number) / math::ln(base),
        _ => f64::NAN,
    }))
}

/// All of them.
pub const MATHS: &[Scalar] = &[
    taking("abs", 1, 1, |values, _| absolute(values)).of_known(),
    taking("round", 1, 2, |values, _| round(values)).of_known(),
    taking("sign", 1, 1, |values, _| sign_of(values)).of_known(),
    rounding("ceil", f64::ceil),
    rounding("ceiling", f64::ceil),
    rounding("floor", f64::floor),
    rounding("trunc", f64::trunc),
    real("sqrt", f64::sqrt),
    real("exp", math::exp),
    reals("pow", math::pow),
    reals("power", math::pow),
    reals("mod", |a, b| a % b),
    real("ln", |number| above_0(math::ln, number)),
    real("log2", |number| above_0(f64::log2, number)),
    real("log10", |number| above_0(f64::log10, number)),
    taking("log", 1, 2, |values, _| logarithm(values)).of_known(),
    taking("pi", 0, 0, |_, _| Ok(Cell::Real(std::f64::consts::PI))),
    real("sin", math::sin),
    real("cos", math::cos),
    real("tan", math::tan),
    real("asin", math::asin),
    real("acos", math::acos),
    real("atan", math::atan),
    reals("atan2", math::atan2),
    real("degrees", |angle| angle * 180.0 / std::f64::consts::PI),
    real("radians", |angle| angle * std::f64::consts::PI / 180.0),
];

#[cfg(test)]
mod tests {
    use super::super::functions::scalar_by;
    use super::*;
    use crate::data::table::Collation;

    fn of(name: &str, values: &[Cell]) -> Cell {
        scalar_by(name)
            .expect("there is one")
            .run(values, Collation::Binary)
            .expect("it never fails")
    }

    #[test]
    fn numbers_are_rounded_and_more() {
        for (name, values, is) in [
            ("abs", vec![Cell::Whole(-5)], Cell::Whole(5)),
            (
                "abs",
                vec![Cell::Whole(i64::MIN)],
                Cell::Long("9223372036854775808".into()),
            ),
            ("abs", vec![Cell::text("-5")], Cell::Real(5.0)),
            ("round", vec![Cell::Real(2.5)], Cell::Real(3.0)),
            ("round", vec![Cell::Real(-2.5)], Cell::Real(-3.0)),
            ("round", vec![Cell::Real(1.005), Cell::Whole(2)], Cell::Real(1.0)),
            ("round", vec![Cell::Real(1234.5678), Cell::Whole(1)], Cell::Real(1234.6)),
            ("round", vec![Cell::Whole(7), Cell::Whole(-3)], Cell::Real(7.0)),
            ("sign", vec![Cell::Real(-0.1)], Cell::Whole(-1)),
            ("sign", vec![Cell::text("x")], Cell::Nothing),
            ("ceil", vec![Cell::Real(1.2)], Cell::Real(2.0)),
            ("floor", vec![Cell::Whole(3)], Cell::Whole(3)),
            ("sqrt", vec![Cell::Whole(9)], Cell::Real(3.0)),
            ("sqrt", vec![Cell::Whole(-9)], Cell::Nothing),
            ("log", vec![Cell::Whole(1000)], Cell::Real(3.0)),
            ("log", vec![Cell::Whole(2), Cell::Whole(8)], Cell::Real(3.0)),
            ("ln", vec![Cell::Whole(0)], Cell::Nothing),
            ("mod", vec![Cell::Whole(7), Cell::Whole(0)], Cell::Nothing),
            ("pow", vec![Cell::Whole(2), Cell::Whole(10)], Cell::Real(1024.0)),
            ("pow", vec![Cell::Nothing, Cell::Whole(10)], Cell::Nothing),
            ("degrees", vec![Cell::Real(std::f64::consts::PI)], Cell::Real(180.0)),
        ] {
            assert_eq!(of(name, &values), is, "{name} {values:?}");
        }
    }
}
