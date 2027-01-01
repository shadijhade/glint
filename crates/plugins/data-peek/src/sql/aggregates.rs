//! The functions of SQL that say something about all rows of a group: `count(*)`, `sum(price)`.

use super::index::Once;
use super::maths::number_in;
use super::numbers::{Comparing, Number, real_of, text_of};
use super::operators::LONGEST;
use super::order::{Sorting, value_in};
use crate::data::memory::{Memory, shortage};
use crate::data::table::Collation;
use crate::data::values::{Cell, compare, weight_of};
use glint_num::nearest_f64;
use glint_plugin::fault::Done;
use std::borrow::Cow;

/// Gathers what one function needs of the rows of each group. The groups go by their numbers.
pub trait Gatherer {
    /// Takes the values of a row. Whether the result is now the value of this row.
    fn add(&mut self, group: usize, values: &[Cell], memory: &Memory) -> Done<bool>;

    /// What it gives for a group.
    fn result(&mut self, group: usize, memory: &Memory) -> Done<Cell>;
}

/// A function of all rows of a group.
pub struct Aggregate {
    /// What it is called.
    pub name: &'static str,
    /// How few values it takes, and how many.
    pub least: usize,
    /// See `least`.
    pub most: usize,
    /// Begins to gather. The collation is that of the columns that the values come from.
    pub gather: fn(Collation) -> Box<dyn Gatherer>,
}

/// All of them.
pub const AGGREGATES: &[Aggregate] = &[
    of("count", 0, 1, |_| Box::new(Counts::default())),
    of("sum", 1, 1, |_| {
        sums(|sum, count| if count > 0 { sum.cell() } else { Cell::Nothing })
    }),
    of("total", 1, 1, |_| sums(|sum, _| Cell::real(sum.real()))),
    of("avg", 1, 1, |_| {
        sums(|sum, count| {
            if count > 0 {
                Cell::real(sum.real() / nearest_f64(count))
            } else {
                Cell::Nothing
            }
        })
    }),
    of("min", 1, 1, |collation| outermost(collation, false)),
    of("max", 1, 1, |collation| outermost(collation, true)),
    of("group_concat", 1, 2, |_| Box::new(Joined::default())),
    of("string_agg", 2, 2, |_| Box::new(Joined::default())),
    of("median", 1, 1, |_| Box::new(Medians::default())),
];

const fn of(name: &'static str, least: usize, most: usize, gather: fn(Collation) -> Box<dyn Gatherer>) -> Aggregate {
    Aggregate {
        name,
        least,
        most,
        gather,
    }
}

/// The function with this name.
#[must_use]
pub fn aggregate_by(name: &str) -> Option<&'static Aggregate> {
    AGGREGATES.iter().find(|aggregate| aggregate.name == name)
}

/// What is known of a group, which begins with nothing.
fn of_group<Known: Default>(groups: &mut Vec<Known>, group: usize) -> &mut Known {
    if groups.len() <= group {
        groups.resize_with(group + 1, Known::default);
    }
    &mut groups[group]
}

#[derive(Default)]
struct Counts(Vec<i64>);

impl Gatherer for Counts {
    fn add(&mut self, group: usize, values: &[Cell], _: &Memory) -> Done<bool> {
        // Of `count(*)` there is no value, and every row counts.
        if !matches!(values, [Cell::Nothing, ..]) {
            *of_group(&mut self.0, group) += 1;
        }
        Ok(false)
    }

    fn result(&mut self, group: usize, _: &Memory) -> Done<Cell> {
        Ok(Cell::Whole(self.0.get(group).copied().unwrap_or(0)))
    }
}

/// A sum. Whole numbers are added exactly. With the others it keeps what each addition loses, and adds that at the end, so a
/// million times 0.1 is 100000 (Neumaier's way, which `SQLite` has too).
#[derive(Debug, Clone, Copy, Default)]
struct Sum {
    count: u64,
    whole: i128,
    real: Option<f64>,
    loss: f64,
}

impl Sum {
    fn add(&mut self, cell: &Cell) -> Done {
        if cell.is_nothing() {
            return Ok(());
        }
        self.count += 1;
        match number_in(cell)? {
            Some(Number::Whole(number)) => match self.whole.checked_add(number) {
                Some(whole) => self.whole = whole,
                None => self.add_real(Number::Whole(number).real()),
            },
            Some(Number::Real(number)) => self.add_real(number),
            None => self.add_real(real_of(cell)?),
        }
        Ok(())
    }

    fn add_real(&mut self, number: f64) {
        let sum = self.real.unwrap_or(0.0);
        let next = sum + number;
        self.loss += if sum.abs() > number.abs() {
            sum - next + number
        } else {
            number - next + sum
        };
        self.real = Some(next);
    }

    /// The sum, which is whole if all numbers are.
    fn sum(mut self) -> Number {
        if self.real.is_none() {
            return Number::Whole(self.whole);
        }
        if self.whole != 0 {
            self.add_real(Number::Whole(self.whole).real());
        }
        let real = self.real.unwrap_or(0.0);
        // Beyond the greatest number nothing is lost that could be added.
        Number::Real(if self.loss.is_finite() { real + self.loss } else { real })
    }
}

/// A function of the sum of all numbers and of how many there are.
struct Sums {
    groups: Vec<Sum>,
    result: fn(Number, u64) -> Cell,
}

fn sums(result: fn(Number, u64) -> Cell) -> Box<dyn Gatherer> {
    Box::new(Sums {
        groups: Vec::new(),
        result,
    })
}

impl Gatherer for Sums {
    fn add(&mut self, group: usize, values: &[Cell], _: &Memory) -> Done<bool> {
        let sum = of_group(&mut self.groups, group);
        values.first().map_or(Ok(()), |value| sum.add(value))?;
        Ok(false)
    }

    fn result(&mut self, group: usize, _: &Memory) -> Done<Cell> {
        let sum = self.groups.get(group).copied().unwrap_or_default();
        // Infinite numbers with both signs have no sum.
        Ok((self.result)(sum.sum(), sum.count))
    }
}

/// The first one of all values in their order, or the last one.
struct Outermost {
    groups: Vec<Cell>,
    collation: Collation,
    is_last: bool,
}

fn outermost(collation: Collation, is_last: bool) -> Box<dyn Gatherer> {
    Box::new(Outermost {
        groups: Vec::new(),
        collation,
        is_last,
    })
}

impl Gatherer for Outermost {
    fn add(&mut self, group: usize, values: &[Cell], memory: &Memory) -> Done<bool> {
        let before = of_group(&mut self.groups, group);
        let Some(value) = values.first().filter(|value| !value.is_nothing()) else {
            return Ok(false);
        };
        let order = compare(
            &Comparing::by(self.collation, value),
            &Comparing::by(self.collation, before),
        );
        if !before.is_nothing() && if self.is_last { order.is_le() } else { order.is_ge() } {
            return Ok(false);
        }
        if before.is_nothing() {
            memory.grow(weight_of(std::slice::from_ref(value)))?;
        }
        *before = value.clone();
        Ok(true)
    }

    fn result(&mut self, group: usize, _: &Memory) -> Done<Cell> {
        Ok(self.groups.get(group).cloned().unwrap_or_default())
    }
}

/// Texts that are put together.
#[derive(Default)]
struct Joined(Vec<Option<String>>);

impl Gatherer for Joined {
    fn add(&mut self, group: usize, values: &[Cell], memory: &Memory) -> Done<bool> {
        let all = of_group(&mut self.0, group);
        let Some(value) = values.first().filter(|value| !value.is_nothing()) else {
            return Ok(false);
        };
        let text = text_of(value)?;
        let separator = values.get(1).map_or(Ok(Cow::Borrowed(",")), text_of)?;
        memory.grow(text.len() + separator.len())?;
        match all {
            None => *all = Some(text.into_owned()),
            Some(all) if all.len() + text.len() + separator.len() > LONGEST => return Err(shortage()),
            Some(all) => {
                all.push_str(&separator);
                all.push_str(&text);
            }
        }
        Ok(false)
    }

    fn result(&mut self, group: usize, _: &Memory) -> Done<Cell> {
        Ok(self
            .0
            .get_mut(group)
            .and_then(Option::take)
            .map_or(Cell::Nothing, Cell::text))
    }
}

/// The numbers in the middle, once all are in their order.
#[derive(Default)]
struct Medians(Vec<Vec<f64>>);

impl Gatherer for Medians {
    fn add(&mut self, group: usize, values: &[Cell], memory: &Memory) -> Done<bool> {
        let numbers = of_group(&mut self.0, group);
        if let Some(value) = values.first().filter(|value| !value.is_nothing()) {
            numbers.push(real_of(value)?);
            memory.grow(size_of::<f64>() * 2)?;
        }
        Ok(false)
    }

    fn result(&mut self, group: usize, _: &Memory) -> Done<Cell> {
        let mut numbers = self.0.get_mut(group).map(std::mem::take).unwrap_or_default();
        numbers.sort_unstable_by(f64::total_cmp);
        let middle = numbers.len() / 2;
        // With an even number of them, it is between two.
        Ok(
            match (
                numbers.get(middle),
                middle.checked_sub(1).and_then(|before| numbers.get(before)),
            ) {
                (Some(found), Some(before)) if numbers.len().is_multiple_of(2) => {
                    Cell::real(f64::midpoint(*before, *found))
                }
                (Some(found), _) => Cell::real(*found),
                _ => Cell::Nothing,
            },
        )
    }
}

/// Passes on only the first of the values that are equal, for each group: `count(DISTINCT city)`.
pub struct OnlyOnce {
    /// What they are passed on to.
    pub inner: Box<dyn Gatherer>,
    /// How each value compares.
    pub collations: Vec<Collation>,
    /// Those that have come, each with the number of its group before it.
    pub seen: Once,
}

impl Gatherer for OnlyOnce {
    fn add(&mut self, group: usize, values: &[Cell], memory: &Memory) -> Done<bool> {
        let number = Cell::Whole(i64::try_from(group).unwrap_or(i64::MAX));
        let value = |place: usize| match place.checked_sub(1) {
            None => Cow::Borrowed(&number),
            Some(place) => value_in(values, place, &self.collations),
        };
        let (_, is_new) = self.seen.place(self.collations.len() + 1, value, memory)?;
        if is_new {
            self.inner.add(group, values, memory)
        } else {
            Ok(false)
        }
    }

    fn result(&mut self, group: usize, memory: &Memory) -> Done<Cell> {
        self.inner.result(group, memory)
    }
}

/// Passes the values on in an order. What they are ordered by stands behind them.
pub struct InOrder {
    /// What they are passed on to.
    pub inner: Box<dyn Gatherer>,
    /// How many values there are before that.
    pub count: usize,
    /// The order.
    pub sorting: Sorting,
    /// The values of each group.
    pub groups: Vec<Vec<Box<[Cell]>>>,
}

impl Gatherer for InOrder {
    fn add(&mut self, group: usize, values: &[Cell], memory: &Memory) -> Done<bool> {
        of_group(&mut self.groups, group).push(values.into());
        memory.grow(weight_of(values) + size_of::<Box<[Cell]>>() * 2)?;
        Ok(false)
    }

    fn result(&mut self, group: usize, memory: &Memory) -> Done<Cell> {
        let mut all = self.groups.get_mut(group).map(std::mem::take).unwrap_or_default();
        all.sort_by(|a, b| self.sorting.compare(a, b));
        for values in all {
            self.inner
                .add(group, values.get(..self.count).unwrap_or_default(), memory)?;
        }
        self.inner.result(group, memory)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(name: &str, rows: &[&[Cell]]) -> Cell {
        let memory = Memory::new();
        let mut gatherer = (aggregate_by(name).expect("there is one").gather)(Collation::NoCase);
        for row in rows {
            gatherer.add(1, row, &memory).expect("there is room");
        }
        assert!(
            gatherer
                .result(0, &memory)
                .is_ok_and(|none| matches!(none, Cell::Nothing | Cell::Whole(0) | Cell::Real(0.0)))
        );
        gatherer.result(1, &memory).expect("it never fails")
    }

    #[test]
    fn a_group_has_a_sum_limits_and_a_middle() {
        let numbers: Vec<[Cell; 1]> = [3, 1, 2].map(|number| [Cell::Whole(number)]).into();
        let numbers: Vec<&[Cell]> = numbers
            .iter()
            .map(|row| &row[..])
            .chain([&[Cell::Nothing][..]])
            .collect();
        for (name, is) in [
            ("count", Cell::Whole(3)),
            ("sum", Cell::Whole(6)),
            ("total", Cell::Real(6.0)),
            ("avg", Cell::Real(2.0)),
            ("min", Cell::Whole(1)),
            ("max", Cell::Whole(3)),
            ("median", Cell::Real(2.0)),
            ("group_concat", Cell::text("3,1,2")),
        ] {
            assert_eq!(all(name, &numbers), is, "{name}");
        }
        let tenth = [Cell::Real(0.1)];
        assert_eq!(all("sum", &vec![&tenth[..]; 1_000_000]), Cell::Real(100_000.0));
        assert_eq!(
            all("sum", &[&[Cell::Whole(i64::MAX)], &[Cell::Whole(1)]]),
            Cell::Long("9223372036854775808".into())
        );
        assert_eq!(
            all("sum", &[&[Cell::text("2")], &[Cell::text("x")], &[Cell::Whole(1)]]),
            Cell::Real(3.0)
        );
        assert_eq!(
            all("sum", &[&[Cell::Real(f64::INFINITY)], &[Cell::Real(f64::NEG_INFINITY)]]),
            Cell::Nothing
        );
        assert_eq!(all("median", &[&[Cell::Whole(1)], &[Cell::Whole(4)]]), Cell::Real(2.5));
        assert_eq!(
            all("max", &[&[Cell::text("b")], &[Cell::text("B")], &[Cell::text("a")]]),
            Cell::text("b")
        );
        assert_eq!(
            all(
                "string_agg",
                &[&[Cell::text("a"), Cell::text("-")], &[Cell::Whole(1), Cell::text("+")]]
            ),
            Cell::text("a+1")
        );
        assert_eq!(all("count", &[&[], &[]]), Cell::Whole(2));
    }
}
