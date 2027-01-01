//! Finds values by what makes them equal: in groups, in joins, behind DISTINCT and behind IN.

use crate::data::memory::Memory;
use crate::data::values::{Cell, Mixer, number_in, weight_of_cell};
use glint_num::usize_from_u64;
use glint_plugin::fault::Done;
use std::borrow::Cow;
use std::hash::Hasher as _;

/// Lists of values have numbers, in the order in which they come. This finds the number of one by its [`hash_of`]. The
/// values themselves are kept by who asks.
#[derive(Debug, Default)]
pub struct Index {
    /// For each place the number of a list and one more, or 0.
    places: Vec<u32>,
    hashes: Vec<u64>,
}

/// About how many bytes the place of a list takes here.
const PLACE: usize = 24;

impl Index {
    /// The number of the list with this hash that is the one which is looked for.
    pub fn find(&self, hash: u64, mut is_it: impl FnMut(usize) -> bool) -> Option<usize> {
        let mask = self.places.len().checked_sub(1)?;
        let mut at = usize_from_u64(hash) & mask;
        loop {
            let number = usize::try_from(*self.places.get(at)?).ok()?.checked_sub(1)?;
            if self.hashes.get(number) == Some(&hash) && is_it(number) {
                return Some(number);
            }
            at = (at + 1) & mask;
        }
    }

    /// Adds a list, and gives its number.
    pub fn add(&mut self, hash: u64) -> usize {
        let number = self.hashes.len();
        self.hashes.push(hash);
        if self.hashes.len() * 2 > self.places.len() {
            self.places = vec![0; (self.places.len() * 2).max(16)];
            (0..number).for_each(|number| self.put(number));
        }
        self.put(number);
        number
    }

    fn put(&mut self, number: usize) {
        let mask = self.places.len() - 1;
        let mut at = usize_from_u64(self.hashes[number]) & mask;
        while self.places[at] != 0 {
            at = (at + 1) & mask;
        }
        self.places[at] = u32::try_from(number + 1).unwrap_or(0);
    }

    /// How many there are.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.hashes.len()
    }

    /// Whether there are none.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.hashes.is_empty()
    }
}

/// One number for several values. It is the same for those that are equal, such as 1 and 1.0.
pub fn hash_of<'c>(cells: impl IntoIterator<Item = &'c Cell>) -> u64 {
    let mut mixer = Mixer::default();
    cells.into_iter().for_each(|cell| mix(&mut mixer, cell));
    mixer.finish()
}

fn mix(mixer: &mut Mixer, cell: &Cell) {
    match cell {
        Cell::Nothing => mixer.write_u8(0),
        Cell::Bool(is) => mixer.write_i64(i64::from(*is)),
        Cell::Whole(number) => mixer.write_i64(*number),
        Cell::Real(number) => mix_real(mixer, *number),
        Cell::Decimal(written) => mix_real(mixer, number_in(written)),
        Cell::Long(text) | Cell::Text(text) | Cell::Json(text) => mixer.write(text.as_bytes()),
        Cell::Bytes(bytes) => mixer.write(bytes),
    }
}

fn mix_real(mixer: &mut Mixer, number: f64) {
    match whole_in(number) {
        Some(whole) => mixer.write_i64(whole),
        None => mixer.write_u64(number.to_bits()),
    }
}

/// The whole number that a real one is, if it is one of 64 bits.
fn whole_in(number: f64) -> Option<i64> {
    /// Above it, and below the same with a minus, there are no whole numbers of 64 bits.
    const MOST: f64 = 9.223_372_036_854_776e18;
    if number.fract() != 0.0 || !(-MOST..MOST).contains(&number) {
        return None;
    }
    #[expect(clippy::cast_possible_truncation, reason = "it is whole, and within 64 bits")]
    Some(number as i64)
}

/// Whether two values count as the same one. Only a whole number that is too long for SQL is another one than the real number
/// that it is there.
#[must_use]
pub fn is_same_value(one: &Cell, other: &Cell) -> bool {
    match (one, other) {
        (Cell::Nothing, Cell::Nothing) => true,
        (Cell::Whole(a), Cell::Whole(b)) => a == b,
        (Cell::Text(a) | Cell::Json(a), Cell::Text(b) | Cell::Json(b)) | (Cell::Long(a), Cell::Long(b)) => a == b,
        (Cell::Real(a), Cell::Real(b)) => {
            whole_in(*a) == whole_in(*b) && (whole_in(*a).is_some() || a.to_bits() == b.to_bits())
        }
        (Cell::Whole(whole), Cell::Real(real)) | (Cell::Real(real), Cell::Whole(whole)) => {
            whole_in(*real) == Some(*whole)
        }
        (Cell::Bytes(a), Cell::Bytes(b)) => a == b,
        (Cell::Bool(_) | Cell::Decimal(_), _) => is_same_value(&one.plain(), other),
        (_, Cell::Bool(_) | Cell::Decimal(_)) => is_same_value(one, &other.plain()),
        _ => false,
    }
}

/// Lists of values, each of which is there once.
#[derive(Debug, Default)]
pub struct Once {
    index: Index,
    /// The values, one list behind the other. All are as long.
    cells: Vec<Cell>,
}

/// What gives a value of a list by its place.
pub trait Gives<'c>: Fn(usize) -> Cow<'c, Cell> {}

impl<'c, F: Fn(usize) -> Cow<'c, Cell>> Gives<'c> for F {}

impl Once {
    fn hash<'c>(width: usize, value: &impl Gives<'c>) -> u64 {
        let mut mixer = Mixer::default();
        (0..width).for_each(|place| mix(&mut mixer, &value(place)));
        mixer.finish()
    }

    fn find_by_hash<'c>(&self, hash: u64, width: usize, value: &impl Gives<'c>) -> Option<usize> {
        self.index.find(hash, |number| {
            let own = self.cells.get(number * width..(number + 1) * width).unwrap_or_default();
            own.iter()
                .enumerate()
                .all(|(place, own)| is_same_value(own, &value(place)))
        })
    }

    /// The number of a list of so many values, if it is there.
    pub fn find<'c>(&self, width: usize, value: impl Gives<'c>) -> Option<usize> {
        self.find_by_hash(Self::hash(width, &value), width, &value)
    }

    /// The number of a list of so many values, which is added if it is new.
    pub fn place<'c>(&mut self, width: usize, value: impl Gives<'c>, memory: &Memory) -> Done<(usize, bool)> {
        let hash = Self::hash(width, &value);
        if let Some(number) = self.find_by_hash(hash, width, &value) {
            return Ok((number, false));
        }
        let begin = self.cells.len();
        self.cells.extend((0..width).map(|place| value(place).into_owned()));
        memory.grow(weight_of_place(self.cells.get(begin..).unwrap_or_default()))?;
        Ok((self.index.add(hash), true))
    }

    /// Adds a list of values. Whether it is new.
    pub fn add(&mut self, values: &[Cell], memory: &Memory) -> Done<bool> {
        let value = |place: usize| values.get(place).map_or(Cow::Owned(Cell::Nothing), Cow::Borrowed);
        Ok(self.place(values.len(), value, memory)?.1)
    }

    /// The values of the list with this number, of which there are so many.
    #[must_use]
    pub fn values(&self, number: usize, width: usize) -> &[Cell] {
        self.cells.get(number * width..(number + 1) * width).unwrap_or_default()
    }

    /// How many there are.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.index.len()
    }

    /// Whether there are none.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.index.is_empty()
    }
}

/// About how many bytes these values take in such a list.
#[must_use]
pub fn weight_of_place(values: &[Cell]) -> usize {
    PLACE
        + values
            .iter()
            .map(|cell| size_of::<Cell>() + weight_of_cell(cell))
            .sum::<usize>()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_equal_is_found() {
        let long = Cell::Long("18446744073709551616".into());
        let all = [
            Cell::Nothing,
            Cell::Whole(1),
            Cell::Real(1.5),
            Cell::text("1"),
            Cell::Bytes(b"1"[..].into()),
            long.clone(),
            Cell::Real(1.844_674_407_370_955_2e19),
        ];
        let memory = Memory::new();
        let mut once = Once::default();
        for cell in &all {
            assert_eq!(once.add(std::slice::from_ref(cell), &memory), Ok(true), "{cell:?}");
        }
        for (cell, number) in [
            (Cell::Real(1.0), Some(1)),
            (Cell::Bool(true), Some(1)),
            (Cell::Decimal("1.50".into()), Some(2)),
            (Cell::Json("1".into()), Some(3)),
            (Cell::Whole(2), None),
            (long, Some(5)),
        ] {
            assert_eq!(once.find(1, |_| Cow::Borrowed(&cell)), number, "{cell:?}");
            assert_eq!(once.add(&[cell], &memory), Ok(number.is_none()));
        }
        assert!(memory.size() > 0 && once.len() == all.len() + 1);
        assert!(
            is_same_value(&Cell::Real(0.0), &Cell::Real(-0.0)) && is_same_value(&Cell::Whole(0), &Cell::Real(-0.0))
        );
    }

    #[test]
    fn many_are_found_by_their_numbers() {
        let memory = Memory::new();
        let mut once = Once::default();
        for number in 0..10_000 {
            assert_eq!(
                once.add(&[Cell::Whole(number), Cell::text(format!("{}", number % 7))], &memory),
                Ok(true)
            );
        }
        for number in (0..10_000).step_by(37) {
            let values = [Cell::Real(f64::from(number)), Cell::text(format!("{}", number % 7))];
            assert_eq!(
                once.find(2, |place| Cow::Borrowed(&values[place])),
                usize::try_from(number).ok()
            );
        }
        let others = [Cell::Whole(3), Cell::text("4")];
        assert_eq!(once.find(2, |place| Cow::Borrowed(&others[place])), None);
    }
}
