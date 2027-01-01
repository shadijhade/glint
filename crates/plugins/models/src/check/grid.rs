//! Finds places by where they are as seen from above, among millions of them.

use crate::memory::filled;
use crate::model::small;
use crate::model::sorted::{begins_of, sorted_by};
use glint_num::{nearest_f64, saturating_usize};
use glint_plugin::fault::Done;

/// Places in the cells of a grid that has about as many of these.
pub struct Grid {
    /// How many cells there are along each side.
    size: usize,
    /// The numbers of the places cell by cell, and where in them each cell begins.
    order: Vec<u32>,
    begins: Vec<u32>,
    /// In which column and in which row of cells a place is.
    columns: Cells,
    rows: Cells,
}

/// Cells along a side.
#[derive(Debug, Clone, Copy)]
struct Cells {
    low: f64,
    per_unit: f64,
    size: usize,
}

impl Cells {
    /// So many between the first and the last of the `places`.
    fn along(places: &[f64], size: usize) -> Self {
        let low = places.iter().copied().fold(f64::INFINITY, f64::min);
        let high = places.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        Self {
            low,
            per_unit: if high > low {
                nearest_f64(size) / (high - low)
            } else {
                0.0
            },
            size,
        }
    }

    fn of(&self, place: f64) -> usize {
        saturating_usize((place - self.low) * self.per_unit).min(self.size - 1)
    }
}

impl Grid {
    /// The places that are so far across and down, of which there has to be one.
    pub fn of(x: &[f64], y: &[f64]) -> Done<Self> {
        let size = x.len().isqrt();
        let size = if size * size == x.len() { size } else { size + 1 };
        let (columns, rows) = (Cells::along(x, size), Cells::along(y, size));
        let mut cells = filled(x.len(), 0_u32)?;
        for (cell, (x, y)) in cells.iter_mut().zip(x.iter().zip(y)) {
            *cell = small(rows.of(*y) * size + columns.of(*x));
        }
        Ok(Self {
            size,
            order: sorted_by(&cells, None, size * size)?,
            begins: begins_of(&cells, size * size)?,
            columns,
            rows,
        })
    }

    /// Calls `each` with the numbers of all places between these two corners, and with those of some next to them.
    pub fn each_in(&self, low: [f64; 2], high: [f64; 2], mut each: impl FnMut(usize)) {
        let (first, last) = (self.columns.of(low[0]), self.columns.of(high[0]));
        for row in self.rows.of(low[1])..=self.rows.of(high[1]) {
            let line = row * self.size;
            let cells = self.begins[line + first] as usize..self.begins[line + last + 1] as usize;
            for place in &self.order[cells] {
                each(*place as usize);
            }
        }
    }
}
