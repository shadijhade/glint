//! What a function of SQL is that gives one value for others.

use super::maths::number_in;
use super::numbers::Number;
use crate::data::table::Collation;
use crate::data::values::Cell;
use glint_plugin::fault::Done;

/// Any number of values.
pub const ANY: usize = usize::MAX;

/// A function.
#[derive(Clone, Copy)]
pub struct Scalar {
    /// What it is called.
    pub name: &'static str,
    /// How few values it takes, and how many.
    pub least: usize,
    /// See `least`.
    pub most: usize,
    /// Whether it gives nothing when a value is missing.
    is_of_known: bool,
    does: Does,
}

/// What it gives. The collation is that of the columns that the values come from.
type Calculates = fn(&[Cell], Collation) -> Done<Cell>;

#[derive(Clone, Copy)]
enum Does {
    Any(Calculates),
    Real(fn(f64) -> f64),
    Reals(fn(f64, f64) -> f64),
    Rounds(fn(f64) -> f64),
}

/// A function that takes from `least` to `most` values.
pub const fn taking(name: &'static str, least: usize, most: usize, does: Calculates) -> Scalar {
    Scalar {
        name,
        least,
        most,
        is_of_known: false,
        does: Does::Any(does),
    }
}

/// A function of a number with decimals. What has no result, such as the root of -1, is nothing.
pub const fn real(name: &'static str, does: fn(f64) -> f64) -> Scalar {
    Scalar {
        name,
        least: 1,
        most: 1,
        is_of_known: true,
        does: Does::Real(does),
    }
}

/// The same of two.
pub const fn reals(name: &'static str, does: fn(f64, f64) -> f64) -> Scalar {
    Scalar {
        name,
        least: 2,
        most: 2,
        is_of_known: true,
        does: Does::Reals(does),
    }
}

/// One that rounds in its way. Whole numbers stay as they are.
pub const fn rounding(name: &'static str, does: fn(f64) -> f64) -> Scalar {
    Scalar {
        name,
        least: 1,
        most: 1,
        is_of_known: true,
        does: Does::Rounds(does),
    }
}

impl Scalar {
    /// The same function, which gives nothing when a value is missing.
    #[must_use]
    pub const fn of_known(mut self) -> Self {
        self.is_of_known = true;
        self
    }

    /// What it gives for these values.
    pub fn run(&self, values: &[Cell], collation: Collation) -> Done<Cell> {
        if self.is_of_known && values.iter().any(Cell::is_nothing) {
            return Ok(Cell::Nothing);
        }
        match (self.does, values) {
            (Does::Any(does), _) => does(values, collation),
            (Does::Real(does), [value]) => {
                Ok(number_in(value)?.map_or(Cell::Nothing, |number| Cell::real(does(number.real()))))
            }
            (Does::Reals(does), [one, other]) => match (number_in(one)?, number_in(other)?) {
                (Some(one), Some(other)) => Ok(Cell::real(does(one.real(), other.real()))),
                _ => Ok(Cell::Nothing),
            },
            (Does::Rounds(does), [value]) => Ok(match number_in(value)? {
                None => Cell::Nothing,
                Some(Number::Real(number)) => Cell::Real(does(number)),
                Some(whole) => whole.cell(),
            }),
            _ => Ok(Cell::Nothing),
        }
    }
}
