//! Reads the rows of a `SQLite` table from the cells of its tree.

use super::pages::Database;
use super::trees::{Cells, Tree};
use crate::data::blocks::Reading;
use crate::data::broken::{broken, too_large};
use crate::data::bytes::LARGEST;
use crate::data::piece::{Gives, HEAVY, PIECE, Piece};
use crate::data::values::Cell;
use glint_num::{nearest_f64, usize_from_u64};
use glint_plugin::fault::Done;

/// A column, and where its values stand.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Stored {
    /// The number of its field in each record. Without one, its values are the numbers of the rows.
    pub field: Option<usize>,
    /// Whether all of its numbers are real. One without decimals is kept as a whole one, to save space.
    pub is_real: bool,
    /// What it has in rows that were written before there was the column.
    pub preset: Cell,
}

/// What is wanted of a row: a field, and its place in what is given.
struct Wanted {
    field: usize,
    to: usize,
    is_real: bool,
    preset: Cell,
}

/// Reads the rows of a table with the values of some of its columns.
pub struct Reads {
    file: Reading,
    database: Database,
    tree: Tree,
    /// Whether it is in the tree of an index. Then it has no numbers of rows.
    is_index: bool,
    width: usize,
    /// What is wanted, in the order of the fields, and the places where the number of the row goes.
    wanted: Vec<Wanted>,
    numbers: Vec<usize>,
    /// The cells that are read, and how many of them are through.
    cells: Option<(Cells, usize)>,
    is_over: bool,
}

impl Reads {
    /// Begins with the first row of the table whose first page is `root`.
    #[must_use]
    pub fn new(file: &Reading, database: Database, root: u64, columns: &[Stored], is_index: bool) -> Self {
        let mut wanted = Vec::new();
        let mut numbers = Vec::new();
        for (to, column) in columns.iter().enumerate() {
            match column.field {
                None => numbers.push(to),
                Some(field) => wanted.push(Wanted {
                    field,
                    to,
                    is_real: column.is_real,
                    preset: column.preset.clone(),
                }),
            }
        }
        wanted.sort_by_key(|wanted| wanted.field);
        Self {
            file: file.clone(),
            database,
            tree: Tree::new(file, database, root),
            is_index,
            width: columns.len(),
            wanted,
            numbers,
            cells: None,
            is_over: false,
        }
    }

    /// Puts the values of the row in a cell behind the others. It gives how many bytes of it were read.
    fn read(&self, page: &[u8], place: usize, to: &mut Vec<Cell>) -> Done<usize> {
        let begin = to.len();
        to.resize(begin + self.width, Cell::Nothing);
        if self.width == 0 {
            return Ok(0);
        }
        let row = to.get_mut(begin..).unwrap_or_default();
        let record = Record::at(&self.database, page, place, self.is_index)?;
        for number in &self.numbers {
            if let Some(cell) = row.get_mut(*number) {
                *cell = Cell::Whole(record.number);
            }
        }
        let needed = if record.is_whole() {
            0
        } else {
            self.needed_of(page, &record)?
        };
        if needed > record.local {
            let bytes = self.gather(page, &record, needed)?;
            self.fill(&bytes, row)?;
        } else {
            self.fill(page.get(record.start..).ok_or_else(broken)?, row)?;
        }
        Ok(needed.max(record.local))
    }

    /// How many bytes of a record the wanted values need.
    fn needed_of(&self, page: &[u8], record: &Record) -> Done<usize> {
        let bytes = page.get(record.start..).ok_or_else(broken)?;
        let (head, width) = size_at(bytes, 0)?;
        if head > record.local {
            return Ok(record.size);
        }
        let fields = self.wanted.last().map_or(0, |last| last.field + 1);
        let (mut at, mut needed) = (width, head);
        for _ in 0..fields {
            if at >= head {
                break;
            }
            let (kind, width) = size_at(bytes, at)?;
            needed = needed.saturating_add(length_of(kind));
            at += width;
        }
        Ok(needed.min(record.size))
    }

    /// Puts the first bytes of a long record together.
    fn gather(&self, page: &[u8], record: &Record, needed: usize) -> Done<Vec<u8>> {
        let Database {
            usable, count, portion, ..
        } = self.database;
        if needed as u64 > count.saturating_mul(usable as u64) {
            return Err(broken());
        }
        if needed > LARGEST {
            return Err(too_large());
        }
        let number = |bytes: &[u8], at: usize| -> Done<u64> {
            let bytes = bytes.get(at..).and_then(<[u8]>::first_chunk).ok_or_else(broken)?;
            Ok(u64::from(u32::from_be_bytes(*bytes)))
        };
        let end = record.start + record.local;
        let mut all = Vec::with_capacity(needed);
        all.extend_from_slice(page.get(record.start..end).ok_or_else(broken)?);
        let mut next = number(page, end)?;
        while all.len() < needed {
            // A chain that ends too early leads to page 0.
            if next < 1 || next > count {
                return Err(broken());
            }
            // The rest mostly lies on pages that follow one another, so that they can be read at once.
            let first = next;
            let length = (needed - all.len()).div_ceil(usable - 4).min(portion) as u64;
            let numbers: Vec<u64> = (first..first + length.min(count - first + 1)).collect();
            for (page, own) in self.database.read(&self.file, &numbers)?.iter().zip(numbers) {
                if own != next {
                    break;
                }
                let some = (usable - 4).min(needed - all.len());
                all.extend_from_slice(page.get(4..4 + some).ok_or_else(broken)?);
                next = number(page, 0)?;
            }
        }
        // Pages that go on behind the end of the record lead in a circle, or to those of another one.
        if all.len() == record.size && next != 0 {
            Err(broken())
        } else {
            Ok(all)
        }
    }

    /// Puts the wanted values of a record into a row. First come the types of all its fields, and then their values.
    fn fill(&self, bytes: &[u8], row: &mut [Cell]) -> Done {
        let (end, width) = size_at(bytes, 0)?;
        let (mut kind, mut value, mut at) = (width, end, 0);
        for wanted in &self.wanted {
            while at < wanted.field && kind < end {
                let (found, width) = size_at(bytes, kind)?;
                value = value.checked_add(length_of(found)).ok_or_else(broken)?;
                kind += width;
                at += 1;
            }
            let found = if kind < end {
                self.value_at(bytes, value, size_at(bytes, kind)?.0)?
            } else {
                wanted.preset.clone()
            };
            if let Some(to) = row.get_mut(wanted.to) {
                *to = match found {
                    Cell::Whole(number) if wanted.is_real => Cell::Real(nearest_f64(number)),
                    other => other,
                };
            }
        }
        Ok(())
    }

    fn value_at(&self, bytes: &[u8], at: usize, kind: usize) -> Done<Cell> {
        let length = length_of(kind);
        let value = bytes.get(at..).and_then(|rest| rest.get(..length)).ok_or_else(broken)?;
        Ok(match (kind, value) {
            (0, _) => Cell::Nothing,
            (7, _) => Cell::real(f64::from_be_bytes(*value.first_chunk().ok_or_else(broken)?)),
            (8, _) => Cell::Whole(0),
            (9, _) => Cell::Whole(1),
            (10 | 11, _) => return Err(broken()),
            (1..=6, [first, ..]) => {
                let mut all = [if *first < 0x80 { 0 } else { 0xff }; 8];
                all.iter_mut()
                    .rev()
                    .zip(value.iter().rev())
                    .for_each(|(to, from)| *to = *from);
                Cell::Whole(i64::from_be_bytes(all))
            }
            _ if kind % 2 == 1 => Cell::Text(self.database.text_of(value)?),
            _ => Cell::Bytes(value.into()),
        })
    }
}

impl Gives for Reads {
    fn next(&mut self) -> Done<Option<Piece>> {
        if self.is_over {
            return Ok(None);
        }
        let mut row = Vec::new();
        let (mut count, mut weight) = (0, 0);
        while count < PIECE && weight < HEAVY {
            let Some((cells, next)) = &mut self.cells else {
                self.cells = self.tree.cells()?.map(|cells| (cells, 0));
                self.is_over = self.cells.is_none();
                if self.is_over {
                    break;
                }
                continue;
            };
            let Some(place) = cells.places.get(*next).copied() else {
                self.cells = None;
                continue;
            };
            *next += 1;
            let page = cells.page.clone();
            weight += self.read(&page, place, &mut row)?;
            count += 1;
        }
        Ok((count > 0).then(|| Piece::of(self.width, count, row)))
    }
}

/// A record in a cell. If it is long, only its beginning stands there, and the rest on other pages.
struct Record {
    /// Where it begins on the page, how many bytes it has, and how many of them stand here.
    start: usize,
    size: usize,
    local: usize,
    /// The number of the row, or 0 where rows have none.
    number: i64,
}

impl Record {
    fn at(database: &Database, page: &[u8], place: usize, is_index: bool) -> Done<Self> {
        let (size, width) = size_at(page, place)?;
        let mut start = place + width;
        let mut number = 0;
        if !is_index {
            let (whole, width) = whole_at(page, start)?;
            number = whole;
            start += width;
        }
        // These numbers are from the file format. Four rows of an index have to fit on a page.
        let usable = database.usable;
        let most = if is_index {
            (usable - 12) * 64 / 255 - 23
        } else {
            usable - 35
        };
        let local = if size <= most {
            size
        } else {
            let least = (usable - 12) * 32 / 255 - 23;
            let fitting = least + (size - least) % (usable - 4);
            if fitting <= most { fitting } else { least }
        };
        Ok(Self {
            start,
            size,
            local,
            number,
        })
    }

    const fn is_whole(&self) -> bool {
        self.local == self.size
    }
}

/// How many bytes the values of a type take. From 12 on they are bytes, and texts where the number is odd.
fn length_of(kind: usize) -> usize {
    /// Those of the first types.
    const LENGTHS: [usize; 12] = [0, 1, 2, 3, 4, 6, 8, 8, 0, 0, 0, 0];
    LENGTHS.get(kind).copied().unwrap_or_else(|| (kind - 12) / 2)
}

/// A number for sizes and types, and how many bytes it takes. All but the last one are above 127, and of a size there are
/// eight at most.
fn size_at(bytes: &[u8], at: usize) -> Done<(usize, usize)> {
    let mut size = 0_u64;
    for (index, byte) in bytes.get(at..).unwrap_or_default().iter().take(8).enumerate() {
        size = (size << 7) | u64::from(byte & 127);
        if *byte < 128 {
            return Ok((usize_from_u64(size), index + 1));
        }
    }
    Err(broken())
}

/// The number that stands here, with all its 64 bits, and how many bytes it takes.
fn whole_at(bytes: &[u8], at: usize) -> Done<(i64, usize)> {
    let mut whole = 0_u64;
    for (index, byte) in bytes.get(at..).unwrap_or_default().iter().take(9).enumerate() {
        // Only the ninth byte has eight bits of it.
        if index == 8 {
            return Ok((((whole << 8) | u64::from(*byte)).cast_signed(), 9));
        }
        whole = (whole << 7) | u64::from(byte & 127);
        if *byte < 128 {
            return Ok((whole.cast_signed(), index + 1));
        }
    }
    Err(broken())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_take_up_to_nine_bytes() {
        assert_eq!(size_at(&[9, 0x81, 0], 1), Ok((128, 2)));
        assert_eq!(whole_at(&[0xff; 9], 0), Ok((-1, 9)));
        assert_eq!(whole_at(&[0x7f], 0), Ok((127, 1)));
        assert!(size_at(&[0xff; 9], 0).is_err() && size_at(&[0x80], 0).is_err() && whole_at(&[], 3).is_err());
        assert_eq!([0, 5, 7, 9, 12, 13, 14, 15].map(length_of), [0, 6, 8, 0, 0, 0, 1, 1]);
    }
}
