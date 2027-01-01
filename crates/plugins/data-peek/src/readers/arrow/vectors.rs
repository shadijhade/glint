//! What some of the rows of an Arrow file have of each field. The values stand in parts, and which parts there are depends on
//! the layout.

use super::buffers::{Buffer, Packing};
use super::flat::{Flat, number_at};
use super::layout::Layout;
use super::schema::Field;
use crate::data::blocks::Reading;
use crate::data::broken::broken;
use glint_plugin::fault::Done;
use std::sync::Arc;

/// The values that some rows have of a field.
pub struct Vector {
    /// The field.
    pub field: Arc<Field>,
    /// How many values there are.
    pub length: u64,
    /// Whether some of them are nothing, which the first part says of each.
    pub has_gaps: bool,
    /// The parts in which they stand.
    pub buffers: Vec<Buffer>,
    /// The same of the fields inside.
    pub fields: Vec<Self>,
}

impl Vector {
    /// How its values lie in the file, which are only the places in a dictionary if it has one.
    #[must_use]
    pub fn layout(&self) -> &Layout {
        self.field
            .dictionary
            .as_ref()
            .map_or(&self.field.layout, |(_, places)| places)
    }

    /// The part with this number.
    pub fn buffer(&self, number: usize) -> Done<&Buffer> {
        self.buffers.get(number).ok_or_else(broken)
    }
}

/// How many parts a layout has. Views have as many more as the batch says.
const fn buffers_in(layout: &Layout) -> usize {
    match layout {
        Layout::Nothing | Layout::Runs => 0,
        Layout::Struct | Layout::FixedList(_) | Layout::Union { is_dense: false, .. } => 1,
        Layout::Bytes { .. } | Layout::ListViews { .. } => 3,
        _ => 2,
    }
}

/// Gives each field what is its own of a batch, where the parts of all fields stand one after the other from a place on.
pub fn vectors_of(fields: &[Arc<Field>], batch: &Flat, file: &Reading, body: u64) -> Done<Vec<Vector>> {
    let packing = match batch.table_in(3)? {
        None => None,
        Some(packing) if packing.number_in(0, 1, 0)? == 0 => Some(Packing::Lz4),
        Some(_) => Some(Packing::Zstd),
    };
    let mut batch = Batch {
        content: batch,
        file,
        body,
        packing,
        nodes: Following::new(batch, 1, 16)?,
        buffers: Following::new(batch, 2, 16)?,
        counts: Following::new(batch, 4, 8)?,
    };
    fields.iter().map(|field| batch.vector(field)).collect()
}

/// What is left of a batch for the fields that come next.
struct Batch<'a> {
    content: &'a Flat,
    file: &'a Reading,
    body: u64,
    packing: Option<Packing>,
    nodes: Following,
    buffers: Following,
    counts: Following,
}

/// Goes through a list in which each thing has so many bytes.
struct Following {
    at: usize,
    left: usize,
    width: usize,
}

impl Following {
    fn new(batch: &Flat, field: usize, width: usize) -> Done<Self> {
        let (left, at) = batch.list_in(field)?;
        Ok(Self { at, left, width })
    }

    fn next(&mut self) -> Done<usize> {
        self.left = self.left.checked_sub(1).ok_or_else(broken)?;
        let at = self.at;
        self.at += self.width;
        Ok(at)
    }
}

impl Batch<'_> {
    /// A number that is never below 0.
    fn number(&self, at: usize) -> Done<u64> {
        u64::try_from(number_at(self.content.bytes(), at, 8)?).map_err(|_| broken())
    }

    fn vector(&mut self, field: &Arc<Field>) -> Done<Vector> {
        let node = self.nodes.next()?;
        let mut vector = Vector {
            field: Arc::clone(field),
            length: self.number(node)?,
            has_gaps: false,
            buffers: Vec::new(),
            fields: Vec::new(),
        };
        let can_have_gaps = !matches!(vector.layout(), Layout::Nothing | Layout::Runs | Layout::Union { .. });
        vector.has_gaps = can_have_gaps && number_at(self.content.bytes(), node + 8, 8)? != 0;
        let mut count = buffers_in(vector.layout()) as u64;
        if matches!(vector.layout(), Layout::Views { .. }) {
            let more = self.counts.next()?;
            count = count.saturating_add(self.number(more)?);
        }
        for _ in 0..count {
            let place = self.buffers.next()?;
            // One that makes no sense is no harm where nobody reads it.
            let start = self
                .number(place)
                .ok()
                .and_then(|at| self.body.checked_add(at))
                .unwrap_or(u64::MAX);
            let size = self.number(place + 8).unwrap_or(0);
            vector.buffers.push(Buffer::new(self.file, start, size, self.packing));
        }
        // Fields in the values of a dictionary come with the dictionary.
        if field.dictionary.is_none() {
            vector.fields = field
                .fields
                .iter()
                .map(|field| self.vector(field))
                .collect::<Done<_>>()?;
        }
        Ok(vector)
    }
}
