//! The values in the cells of all tables, whatever file they come from: how they compare, and how they are looked up.

use super::long;
use std::cmp::Ordering;
use std::hash::{BuildHasherDefault, Hash, Hasher};
use std::sync::Arc;

/// A value in a cell. Whole numbers and real ones are apart, as SQL tells them apart: 7 / 2 is 3, and 7.0 / 2 is 3.5. No
/// real one is `NaN`: that is nothing, as in SQL.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum Cell {
    /// There is no value.
    #[default]
    Nothing,
    /// Yes or no.
    Bool(bool),
    /// A whole number of 64 bits.
    Whole(i64),
    /// A whole number that is too long for those, with its digits: "-12345678901234567890".
    Long(Arc<str>),
    /// A number with decimals.
    Real(f64),
    /// A text.
    Text(Arc<str>),
    /// Bytes.
    Bytes(Arc<[u8]>),
    /// What is nested, as the JSON that it is in the file.
    Json(Arc<str>),
    /// A number with decimals that only a text holds exactly, as it stands in the file: "1.50".
    Decimal(Arc<str>),
}

/// The values of a row.
pub type Row = [Cell];

impl Cell {
    /// A text.
    pub fn text(text: impl Into<Arc<str>>) -> Self {
        Self::Text(text.into())
    }

    /// Whether there is no value.
    #[must_use]
    pub const fn is_nothing(&self) -> bool {
        matches!(self, Self::Nothing)
    }

    /// A real number, or nothing where it is none.
    #[must_use]
    pub const fn real(number: f64) -> Self {
        if number.is_nan() {
            Self::Nothing
        } else {
            Self::Real(number)
        }
    }

    /// The value as SQL calculates with it: yes is 1, JSON is a text, and a decimal number is a real one.
    #[must_use]
    pub fn plain(&self) -> Self {
        match self {
            Self::Bool(is) => Self::Whole(i64::from(*is)),
            Self::Json(json) => Self::Text(Arc::clone(json)),
            Self::Decimal(written) => Self::Real(number_in(written)),
            other => other.clone(),
        }
    }

    /// A plain value as SQL has it, where whole numbers have 64 bits, and longer ones are real. Files can have longer ones.
    #[must_use]
    pub fn in_sql(self) -> Self {
        match self {
            Self::Long(digits) => Self::Real(number_in(&digits)),
            other => other,
        }
    }
}

/// The number that is nearest to what digits say, which make one.
#[must_use]
pub fn number_in(digits: &str) -> f64 {
    digits.parse().unwrap_or_default()
}

/// The order of two values as `SQLite` has it: first nothing, then numbers, texts and bytes.
#[must_use]
pub fn compare(one: &Cell, other: &Cell) -> Ordering {
    match (one, other) {
        (Cell::Whole(a), Cell::Whole(b)) => a.cmp(b),
        (Cell::Real(a), Cell::Real(b)) => a.partial_cmp(b).unwrap_or(Ordering::Equal),
        (Cell::Text(a), Cell::Text(b)) => a.as_bytes().cmp(b.as_bytes()),
        (Cell::Bytes(a), Cell::Bytes(b)) => a.cmp(b),
        (Cell::Bool(_) | Cell::Json(_) | Cell::Decimal(_), _)
        | (_, Cell::Bool(_) | Cell::Json(_) | Cell::Decimal(_)) => compare(&one.plain(), &other.plain()),
        (Cell::Whole(a), Cell::Real(b)) => compare_to_real(*a, *b),
        (Cell::Real(a), Cell::Whole(b)) => compare_to_real(*b, *a).reverse(),
        // Beside a real number, a long one counts as real, too.
        (Cell::Long(a), Cell::Real(b)) => number_in(a).partial_cmp(b).unwrap_or(Ordering::Equal),
        (Cell::Real(a), Cell::Long(b)) => a.partial_cmp(&number_in(b)).unwrap_or(Ordering::Equal),
        (Cell::Long(a), Cell::Long(b)) => long::compare(a, b),
        (Cell::Long(a), Cell::Whole(_)) => long::beside_short(a),
        (Cell::Whole(_), Cell::Long(b)) => long::beside_short(b).reverse(),
        _ => rank_of(one).cmp(&rank_of(other)),
    }
}

/// The order of a whole number and a real one, by all of their digits.
fn compare_to_real(whole: i64, real: f64) -> Ordering {
    /// The first number above all whole ones of 64 bits.
    const ABOVE: f64 = 9.223_372_036_854_776e18;
    if real >= ABOVE {
        return Ordering::Less;
    }
    if real < -ABOVE {
        return Ordering::Greater;
    }
    let cut = real.trunc();
    #[expect(clippy::cast_possible_truncation, reason = "it is whole, and within 64 bits")]
    let order = whole.cmp(&(cut as i64));
    order.then_with(|| 0.0_f64.partial_cmp(&(real - cut)).unwrap_or(Ordering::Equal))
}

const fn rank_of(cell: &Cell) -> u8 {
    match cell {
        Cell::Nothing => 0,
        Cell::Bool(_) | Cell::Whole(_) | Cell::Long(_) | Cell::Real(_) | Cell::Decimal(_) => 1,
        Cell::Text(_) | Cell::Json(_) => 2,
        Cell::Bytes(_) => 3,
    }
}

/// What finds a value in a map. Values that are equal have the same one, such as 1 and 1.0. Only a whole number that is too
/// long for SQL has another one than the real number that it is there.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Key {
    /// Of nothing.
    Nothing,
    /// Of a whole number, and of a real one without decimals.
    Whole(i64),
    /// Of a whole number with more than 64 bits.
    Long(Arc<str>),
    /// Of a real number, by its bits.
    Real(u64),
    /// Of a text.
    Text(Arc<str>),
    /// Of bytes.
    Bytes(Arc<[u8]>),
}

/// What finds a value in a map.
#[must_use]
pub fn key_of(cell: &Cell) -> Key {
    match cell {
        Cell::Nothing => Key::Nothing,
        Cell::Bool(is) => Key::Whole(i64::from(*is)),
        Cell::Whole(number) => Key::Whole(*number),
        Cell::Long(digits) => Key::Long(Arc::clone(digits)),
        Cell::Real(number) => key_of_real(*number),
        Cell::Decimal(written) => key_of_real(number_in(written)),
        Cell::Text(text) | Cell::Json(text) => Key::Text(Arc::clone(text)),
        Cell::Bytes(bytes) => Key::Bytes(Arc::clone(bytes)),
    }
}

fn key_of_real(number: f64) -> Key {
    /// Above it, and below the same with a minus, there are no whole numbers of 64 bits.
    const MOST: f64 = 9.223_372_036_854_776e18;
    if number.fract() == 0.0 && (-MOST..MOST).contains(&number) {
        #[expect(clippy::cast_possible_truncation, reason = "it is whole, and within 64 bits")]
        return Key::Whole(number as i64);
    }
    Key::Real(number.to_bits())
}

/// Mixes the numbers and texts of keys quickly. Nobody can choose the keys to make them fall together: each run of the
/// program begins with another number.
#[derive(Clone, Copy)]
pub struct Mixer(u64);

impl Default for Mixer {
    fn default() -> Self {
        Self(begin())
    }
}

impl Mixer {
    fn mix(&mut self, value: u64) {
        const ODD: u64 = 0x9e37_79b9_7f4a_7c15;
        let both = u128::from(self.0 ^ value) * u128::from(ODD);
        let [low, high] = [both, both >> 64].map(|part| u64::try_from(part & u128::from(u64::MAX)).unwrap_or_default());
        self.0 = low ^ high;
    }
}

/// Another number each time that the program runs.
fn begin() -> u64 {
    use std::hash::BuildHasher as _;
    use std::sync::OnceLock;
    static BEGIN: OnceLock<u64> = OnceLock::new();
    *BEGIN.get_or_init(|| std::collections::hash_map::RandomState::new().hash_one(0) | 1)
}

impl Hasher for Mixer {
    fn write(&mut self, bytes: &[u8]) {
        let (eights, rest) = bytes.as_chunks::<8>();
        for eight in eights {
            self.mix(u64::from_le_bytes(*eight));
        }
        if !rest.is_empty() {
            let mut last = [0; 8];
            last.iter_mut().zip(rest).for_each(|(to, from)| *to = *from);
            self.mix(u64::from_le_bytes(last));
        }
        self.mix(bytes.len() as u64);
    }

    fn write_u8(&mut self, value: u8) {
        self.mix(u64::from(value));
    }

    fn write_u64(&mut self, value: u64) {
        self.mix(value);
    }

    fn write_i64(&mut self, value: i64) {
        self.mix(value.cast_unsigned());
    }

    fn write_usize(&mut self, value: usize) {
        self.mix(value as u64);
    }

    fn write_isize(&mut self, value: isize) {
        self.mix(value.cast_unsigned() as u64);
    }

    fn finish(&self) -> u64 {
        self.0
    }
}

/// A map from keys.
pub type Keyed<Value> = std::collections::HashMap<Key, Value, BuildHasherDefault<Mixer>>;

/// How many bytes of memory the cells take that are kept in a list.
#[must_use]
pub fn weight_of(cells: &[Cell]) -> usize {
    cells.iter().map(|cell| size_of::<Cell>() + weight_of_cell(cell)).sum()
}

/// What a text or bytes take besides themselves: how often they are held, and what the memory needs to find them.
const HELD: usize = 32;

/// A text that more places than this share, such as one of a dictionary, takes almost nothing in each of them.
const SHARED: usize = 16;

/// About how many bytes a value takes besides its place in a row.
#[must_use]
pub fn weight_of_cell(cell: &Cell) -> usize {
    match cell {
        Cell::Nothing | Cell::Bool(_) | Cell::Whole(_) | Cell::Real(_) => 0,
        Cell::Text(text) | Cell::Json(text) | Cell::Decimal(text) | Cell::Long(text) => {
            if Arc::strong_count(text) > SHARED {
                0
            } else {
                HELD + text.len()
            }
        }
        Cell::Bytes(bytes) => HELD + bytes.len(),
    }
}

/// About how many bytes a key takes in a map, with its place. A text is held once for the key and for the value.
#[must_use]
pub fn weight_of_key(key: &Key) -> usize {
    const PLACE: usize = size_of::<Key>() * 2;
    match key {
        Key::Nothing | Key::Whole(_) | Key::Real(_) => PLACE,
        Key::Text(text) | Key::Long(text) => PLACE + HELD + text.len(),
        Key::Bytes(bytes) => PLACE + HELD + bytes.len(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_have_the_order_of_sqlite() {
        let long = |digits: &str| Cell::Long(digits.into());
        let all = [
            Cell::Nothing,
            Cell::Real(f64::NEG_INFINITY),
            long("-99999999999999999999"),
            Cell::Whole(i64::MIN),
            Cell::Real(-1.5),
            Cell::Bool(false),
            Cell::Real(0.5),
            Cell::Bool(true),
            Cell::Decimal("1.50".into()),
            Cell::Whole(9_007_199_254_740_993),
            Cell::Real(9_007_199_254_740_994.0),
            Cell::Whole(i64::MAX),
            Cell::Real(9.223_372_036_854_776e18),
            long("18446744073709551615"),
            long("18446744073709551616"),
            Cell::Real(f64::INFINITY),
            Cell::text(""),
            Cell::text("B"),
            Cell::text("a"),
            Cell::text("\u{ffff}"),
            Cell::text("\u{10000}"),
            Cell::Bytes([0].into()),
            Cell::Bytes([0, 0].into()),
            Cell::Bytes([1].into()),
        ];
        for (at, one) in all.iter().enumerate() {
            for (beside, other) in all.iter().enumerate() {
                assert_eq!(compare(one, other), at.cmp(&beside), "{one:?}, {other:?}");
            }
        }
    }

    #[test]
    fn what_is_equal_has_the_same_key() {
        for (one, other) in [
            (Cell::Whole(1), Cell::Real(1.0)),
            (Cell::Whole(0), Cell::Real(-0.0)),
            (Cell::Bool(true), Cell::Whole(1)),
            (Cell::Decimal("2.0".into()), Cell::Whole(2)),
            (Cell::Json("[1]".into()), Cell::text("[1]")),
        ] {
            assert_eq!(key_of(&one), key_of(&other));
        }
        for (one, other) in [
            (Cell::text("1"), Cell::Whole(1)),
            (Cell::Bytes(b"a"[..].into()), Cell::text("a")),
            (
                Cell::Long("18446744073709551616".into()),
                Cell::Real(1.844_674_407_370_955_2e19),
            ),
        ] {
            assert_ne!(key_of(&one), key_of(&other));
        }
        assert_eq!(size_of::<Cell>(), 24);
    }
}
