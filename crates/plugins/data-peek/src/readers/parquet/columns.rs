//! Takes the cells of columns out of the portions in which their pages are read, so many rows at a time.

use super::Chunk;
use super::nested::Nested;
use super::pages::Pages;
use super::schema::{Leaf, Shape};
use crate::data::blocks::Reading;
use crate::data::broken::broken;
use crate::data::values::{Cell, weight_of};
use glint_plugin::fault::Done;
use std::collections::VecDeque;
use std::sync::Arc;

/// The columns of a group of rows that somebody wants.
#[derive(Default)]
pub struct Columns(Vec<Column>);

/// A column.
struct Column {
    /// Its place among all.
    place: usize,
    takes: Takes,
}

enum Takes {
    Flat(Box<Flat>),
    Nested(Nested),
}

impl Columns {
    /// Begins to read one more. If its cells take more bytes in memory than `most`, there are enough of them.
    pub fn open(
        &mut self,
        file: &Reading,
        place: usize,
        shape: &Shape,
        leaves: &[Arc<Leaf>],
        chunks: &[Chunk],
        most: usize,
    ) -> Done {
        let pages = leaves
            .iter()
            .zip(shape.leaves.clone())
            .map(|(leaf, number)| Pages::new(file, leaf, chunks.get(number)));
        let mut pages = pages.collect::<Done<Vec<_>>>()?;
        let takes = match pages.pop() {
            Some(only) if shape.is_flat() => Takes::Flat(Box::new(Flat {
                pages: only,
                most,
                cells: VecDeque::new(),
            })),
            last => {
                pages.extend(last);
                Takes::Nested(Nested::new(pages, leaves, most))
            }
        };
        self.0.push(Column { place, takes });
        Ok(())
    }

    /// Reads so many rows, or fewer of them if they are long. It gives how many there are, which is one at least, and their
    /// values.
    pub fn read(&mut self, shapes: &[Shape], most: usize) -> Done<(usize, Vec<Cell>)> {
        let mut count = most;
        for column in &mut self.0 {
            count = match &mut column.takes {
                Takes::Flat(flat) => flat.load(count)?,
                Takes::Nested(nested) => nested.load(count)?,
            };
        }
        let mut cells = Vec::with_capacity(count * self.0.len());
        for _ in 0..count {
            for column in &mut self.0 {
                cells.push(match &mut column.takes {
                    Takes::Flat(flat) => flat.cells.pop_front().ok_or_else(broken)?,
                    Takes::Nested(nested) => nested.take(shapes.get(column.place).ok_or_else(broken)?)?,
                });
            }
        }
        Ok((count, cells))
    }
}

/// A column that isn't nested.
struct Flat {
    pages: Pages,
    most: usize,
    cells: VecDeque<Cell>,
}

impl Flat {
    /// Reads on until so many rows are there, or fewer of them if they are long.
    fn load(&mut self, rows: usize) -> Done<usize> {
        let mut weight = 0;
        while self.cells.is_empty() || (self.cells.len() < rows && weight < self.most) {
            let portion = self.pages.portion()?.ok_or_else(broken)?;
            weight += weight_of(&portion.cells);
            self.cells.extend(portion.cells);
        }
        Ok(rows.min(self.cells.len()))
    }
}
