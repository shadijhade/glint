//! How the values of a table look on a page.

use crate::data::bytes::hex_of;
use crate::data::piece::Piece;
use crate::data::values::Cell;
use glint_num::nearest_f64;
use glint_plugin::page::Cell as Value;
use glint_plugin::{js, letters};
use std::borrow::Cow;
use std::sync::Arc;

/// The most columns that a table on a page can have.
pub const MOST_COLUMNS: usize = 100;

/// The most letters that a page has of one value, and of all values together.
const MOST_OF_ONE: usize = 10_000;
const MOST_OF_ALL: usize = 1_500_000;

/// Bytes are shown as digits if there are no more of them.
const MOST_BYTES: usize = 32;

/// So many digits are safe in the numbers that Glint has.
const MOST_DIGITS: usize = 15;

/// The most letters of a value that stand in a row, where nobody sees the end of a long text.
const MOST_IN_ROW: usize = 300;

/// A value as a page keeps it: what is nested is a text, a long text is cut, and many bytes are only counted.
#[derive(Debug, Clone, PartialEq)]
pub enum Kept {
    /// There is no value.
    Nothing,
    /// Yes or no.
    Bool(bool),
    /// A text.
    Text(Arc<str>),
    /// A whole number.
    Whole(i64),
    /// A number with decimals.
    Real(f64),
    /// A number that only its digits hold exactly.
    Digits(Arc<str>),
    /// So many bytes.
    Size(usize),
}

/// The values of a row as a page keeps them.
pub type KeptRow = Arc<[Kept]>;

/// A value as a page keeps it.
#[must_use]
pub fn kept_of(cell: &Cell) -> Kept {
    match cell {
        Cell::Nothing => Kept::Nothing,
        Cell::Bool(is) => Kept::Bool(*is),
        Cell::Whole(number) => Kept::Whole(*number),
        Cell::Real(number) => Kept::Real(*number),
        Cell::Long(digits) | Cell::Decimal(digits) => Kept::Digits(Arc::clone(digits)),
        Cell::Text(text) | Cell::Json(text) => Kept::Text(match shortened(text, MOST_OF_ONE) {
            Cow::Borrowed(_) => Arc::clone(text),
            Cow::Owned(short) => short.into(),
        }),
        Cell::Bytes(bytes) if bytes.len() > MOST_BYTES => Kept::Size(bytes.len()),
        Cell::Bytes(bytes) => Kept::Text(hex_of(bytes).into()),
    }
}

/// A text, or its beginning if it has more letters than these.
#[must_use]
pub fn shortened(text: &str, most: usize) -> Cow<'_, str> {
    if text.len() <= most {
        return Cow::Borrowed(text);
    }
    let first = js::first(text, most);
    if first.len() == text.len() {
        Cow::Borrowed(text)
    } else {
        Cow::Owned(format!("{first}…"))
    }
}

impl Kept {
    /// Its digits, if it is a number.
    #[must_use]
    pub fn digits(&self) -> Option<Cow<'_, str>> {
        match self {
            Self::Whole(number) => Some(number.to_string().into()),
            Self::Real(number) => Some(js::text(*number).into()),
            Self::Digits(digits) => Some(Cow::Borrowed(digits)),
            _ => None,
        }
    }

    /// The number that Glint can write for the person, if it isn't too large or too exact for that.
    fn number(&self) -> Option<f64> {
        match self {
            Self::Whole(number) => (number.unsigned_abs() < 10_u64.pow(15)).then(|| nearest_f64(*number)),
            Self::Real(number) => number.is_finite().then_some(*number),
            Self::Digits(digits) => {
                let count = digits.bytes().filter(u8::is_ascii_digit).count();
                (count <= MOST_DIGITS)
                    .then(|| js::number(digits))
                    .filter(|number| number.is_finite())
            }
            _ => None,
        }
    }

    const fn is_number(&self) -> bool {
        matches!(self, Self::Whole(_) | Self::Real(_) | Self::Digits(_))
    }

    fn is_like_year(&self) -> bool {
        let number = match self {
            Self::Whole(number) => nearest_f64(*number),
            Self::Real(number) => *number,
            Self::Digits(digits) => js::number(digits),
            _ => return false,
        };
        number.fract() == 0.0 && (1800.0..=2200.0).contains(&number)
    }

    /// About how many letters it needs on a page.
    fn length(&self) -> usize {
        if let Self::Text(text) = self {
            js::length(text)
        } else {
            MOST_DIGITS
        }
    }
}

/// Keeps the first rows of a table for a page.
pub struct Keeper {
    rows: Vec<KeptRow>,
    /// What stands in the rows before the columns that come now.
    before: Option<Vec<KeptRow>>,
    end: usize,
    letters: usize,
}

impl Keeper {
    /// Keeps so many rows at the most.
    #[must_use]
    pub const fn new(most: usize) -> Self {
        Self {
            rows: Vec::new(),
            before: None,
            end: most,
            letters: 0,
        }
    }

    /// Adds more columns to the rows that were kept `before`.
    #[must_use]
    pub fn behind(before: Vec<KeptRow>) -> Self {
        Self {
            end: before.len(),
            before: Some(before),
            ..Self::new(0)
        }
    }

    /// The rows that are kept so far.
    #[must_use]
    pub fn rows(&self) -> &[KeptRow] {
        &self.rows
    }

    /// The same when there are no more.
    #[must_use]
    pub fn into_rows(self) -> Vec<KeptRow> {
        self.rows
    }

    /// Keeps the rows of a piece while there is room, and says whether there is room for more.
    pub fn add(&mut self, piece: &Piece) -> bool {
        for row in piece.rows() {
            if self.is_full() {
                return false;
            }
            let before = self.before.as_ref().and_then(|before| before.get(self.rows.len()));
            let before = before.map(|row| row.iter().cloned()).into_iter().flatten();
            let kept: KeptRow = before.chain(row.iter().take(MOST_COLUMNS).map(kept_of)).collect();
            self.letters += kept.iter().map(Kept::length).sum::<usize>();
            self.rows.push(kept);
        }
        !self.is_full()
    }

    const fn is_full(&self) -> bool {
        self.rows.len() >= self.end || self.letters > MOST_OF_ALL
    }
}

/// How the values of a column are shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Style {
    /// Numbers stand under one another, if a column has nothing else.
    pub is_number: bool,
    /// Whether its numbers only name something, as years do. They have no groups of digits then.
    pub are_names: bool,
}

/// What the names of columns end in whose numbers count nothing, such as `customer_id` and `ZipCode`.
const NAMING: [&str; 16] = [
    "id", "ids", "rowid", "uid", "pid", "key", "code", "nr", "no", "num", "number", "zip", "postcode", "plz", "year",
    "jahr",
];

impl Style {
    /// How a column with these values is shown.
    #[must_use]
    pub fn of<'v>(name: &str, values: impl Iterator<Item = &'v Kept> + Clone) -> Self {
        let known = values.filter(|value| **value != Kept::Nothing);
        let last = last_word(name).to_lowercase();
        Self {
            is_number: known.clone().next().is_some() && known.clone().all(Kept::is_number),
            are_names: NAMING.contains(&&*last) || known.clone().all(Kept::is_like_year),
        }
    }

    /// The number that Glint writes for the person, where the value is one.
    #[must_use]
    pub fn number(self, kept: &Kept) -> Option<f64> {
        if self.are_names { None } else { kept.number() }
    }

    /// The value, or its beginning if it is a text with more letters than these.
    fn up_to(self, kept: &Kept, most: usize) -> Value {
        if let Some(number) = self.number(kept) {
            return number.into();
        }
        match kept {
            Kept::Nothing => Value::default(),
            Kept::Bool(is) => (*is).into(),
            Kept::Size(size) => Value::size(nearest_f64(*size)),
            Kept::Text(text) => (*shortened(text, most)).into(),
            number => (*shortened(&number.digits().unwrap_or_default(), most)).into(),
        }
    }

    /// The value as it stands in a row.
    #[must_use]
    pub fn in_line(self, kept: &Kept) -> Value {
        self.up_to(kept, MOST_IN_ROW)
    }

    /// All that is kept of the value.
    #[must_use]
    pub fn in_full(self, kept: &Kept) -> Value {
        self.up_to(kept, usize::MAX)
    }
}

/// The last word in the name of a column: "ID" of `CustomerID`, and "no" of `order_no2`.
fn last_word(name: &str) -> &str {
    let (mut word, mut left) = ("", name);
    while let Some(first) = left.chars().next() {
        let small = |text: &str| text.find(|letter| !letters::is_small(letter)).unwrap_or(text.len());
        let behind = left.get(first.len_utf8()..).unwrap_or_default();
        let length = if letters::is_capital(first) {
            match small(behind) {
                0 => left.find(|letter| !letters::is_capital(letter)).unwrap_or(left.len()),
                small => first.len_utf8() + small,
            }
        } else {
            small(left)
        };
        if length > 0 {
            word = left.get(..length).unwrap_or_default();
        }
        left = left.get(length.max(first.len_utf8())..).unwrap_or_default();
    }
    word
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value as Json, json};

    fn style(name: &str, values: &[Kept]) -> Style {
        Style::of(name, values.iter())
    }

    /// The values of a column as they stand in its rows.
    fn shown(name: &str, cells: &[Cell]) -> Vec<Json> {
        let kept: Vec<Kept> = cells.iter().map(kept_of).collect();
        let style = style(name, &kept);
        kept.iter().map(|kept| style.in_line(kept).written()).collect()
    }

    #[test]
    fn the_last_word_of_a_name_tells_whether_its_numbers_count_something() {
        for (name, word) in [
            ("CustomerID", "ID"),
            ("customer_id", "id"),
            ("ZipCode", "Code"),
            ("IDs", "s"),
            ("customerIDNumber", "umber"),
            ("order_no2", "no"),
            ("Jahr", "Jahr"),
            ("Übergröße", "Übergröße"),
            ("2026", ""),
            ("", ""),
            ("ключ", "ключ"),
        ] {
            assert_eq!(last_word(name), word, "{name}");
        }
        let number = [Kept::Whole(1_234_567)];
        assert!(style("CustomerID", &number).are_names && style("JAHR", &number).are_names);
        assert!(!style("amount", &number).are_names);
        // Years tell themselves that they are some.
        assert!(
            style(
                "amount",
                &[Kept::Whole(1999), Kept::Nothing, Kept::Digits("2026".into())]
            )
            .are_names
        );
        assert!(!style("amount", &[Kept::Whole(1999), Kept::Real(2000.5)]).are_names);
    }

    #[test]
    fn numbers_that_glint_cant_hold_exactly_keep_their_digits() {
        let long = "12345678901234567890";
        let cells = [
            Cell::Whole(1_234_567),
            Cell::Whole(999_999_999_999_999),
            Cell::Whole(-1_000_000_000_000_000),
            Cell::Real(0.25),
            Cell::Real(f64::INFINITY),
            Cell::Long(long.into()),
            Cell::Decimal("1.50".into()),
            Cell::Decimal("-1234567890.123456".into()),
        ];
        let expected = json!([
            1_234_567,
            999_999_999_999_999_i64,
            "-1000000000000000",
            0.25,
            "Infinity",
            long,
            1.5,
            "-1234567890.123456"
        ]);
        assert_eq!(Json::from(shown("amount", &cells)), expected);
        assert_eq!(shown("code", &cells[..1]), [json!("1234567")]);
    }

    #[test]
    fn long_texts_are_cut_and_bytes_are_digits_or_a_size() {
        let long = "ä".repeat(10_001);
        let Kept::Text(kept) = kept_of(&Cell::text(&*long)) else {
            panic!("it is a text")
        };
        assert_eq!(js::length(&kept), 10_001);
        assert!(kept.ends_with("ä…"));
        let line = shown(
            "text",
            &[
                Cell::text(&*long),
                Cell::text("ä".repeat(300)),
                Cell::Json("[1]".into()),
            ],
        );
        assert_eq!(line[0], json!(format!("{}…", "ä".repeat(300))));
        assert_eq!(line[1..], [json!("ä".repeat(300)), json!("[1]")]);
        // A character that is half in and half out is out.
        assert_eq!(shortened("ab😀", 3), "ab…");
        let bytes = [
            Cell::Bytes([1, 0xab].into()),
            Cell::Bytes([0; 33].into()),
            Cell::Bool(true),
            Cell::Nothing,
        ];
        assert_eq!(
            Json::from(shown("data", &bytes)),
            json!(["01AB", { "size": 33 }, true, null])
        );
    }

    #[test]
    fn the_first_rows_are_kept_while_there_is_room() {
        let piece = |rows: i64| Piece::of(1, rows.try_into().unwrap_or(0), (0..rows).map(Cell::Whole).collect());
        let mut keeper = Keeper::new(3);
        assert!(keeper.add(&piece(2)));
        assert!(!keeper.add(&piece(2)));
        let rows = keeper.into_rows();
        assert_eq!(
            rows.iter().map(|row| row[0].clone()).collect::<Vec<_>>(),
            [0, 1, 0].map(Kept::Whole)
        );
        // More columns go behind those.
        let mut keeper = Keeper::behind(rows);
        keeper.add(&piece(9));
        assert_eq!(keeper.rows().len(), 3);
        assert_eq!(*keeper.rows()[2], [Kept::Whole(0), Kept::Whole(2)]);
        let mut keeper = Keeper::new(1000);
        let long = Piece::of(1, 200, vec![Cell::text("x".repeat(20_000)); 200]);
        assert!(!keeper.add(&long));
        assert_eq!(keeper.rows().len(), 150);
    }
}
