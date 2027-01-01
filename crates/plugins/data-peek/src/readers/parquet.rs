//! Opens a Parquet file. What is in it stands at its end, and the rows are in groups, in which each column is by itself.

pub mod bits;
pub mod columns;
pub mod deltas;
pub mod meaning;
pub mod nested;
pub mod pages;
pub mod runs;
pub mod schema;
pub mod texts;
pub mod thrift;
pub mod values;

use crate::data::blocks::Reading;
use crate::data::broken::broken;
use crate::data::piece::{Gives, HEAVY, PIECE, Piece, Rows};
use crate::data::table::{Affinity, Column, Holds, Source, Table};
use crate::data::values::Cell;
use columns::Columns;
use glint_num::usize_from_u64;
use glint_plugin::fault::{Done, Fault};
use glint_plugin::say;
use schema::{Leaf, Shape, shapes_of};
use std::sync::Arc;
use thrift::Struct;

fn encrypted() -> Fault {
    Fault::said(say!("It is encrypted, so nothing in it can be read without its key"))
}

/// Opens such a file.
pub fn open_parquet(file: &Reading) -> Done<Source> {
    let end = file.size().checked_sub(8).ok_or_else(broken)?;
    let last = file.part(end, 8)?;
    let [a, b, c, d, mark @ ..] = &*last else {
        return Err(broken());
    };
    match mark {
        b"PARE" => return Err(encrypted()),
        b"PAR1" => {}
        _ => return Err(broken()),
    }
    let size = u64::from(u32::from_le_bytes([*a, *b, *c, *d]));
    let footer = file.part(end.checked_sub(size).ok_or_else(broken)?, size)?;
    let (about, _) = Struct::read(&footer, 0)?;

    let writer = about.text_in(6)?;
    let mut groups = Vec::new();
    about.each_in(4, |group| {
        groups.push(Group::read(&group)?);
        Ok(())
    })?;
    let (shapes, leaves) = shapes_of(&about, &writer)?;
    let columns = shapes.iter().map(|(shape, type_name)| Column {
        name: shape.name.clone(),
        type_name: type_name.clone(),
        affinity: match leaves.get(shape.leaves.start) {
            Some(leaf) if shape.is_flat() => leaf.meaning.affinity(),
            _ => Affinity::Text,
        },
        collation: None,
    });
    let columns = columns.collect();
    let count = about.number_in(3)?.map(not_below_0);
    let facts = vec![
        (
            say!("Groups of rows"),
            Cell::Whole(i64::try_from(groups.len()).unwrap_or(i64::MAX)),
        ),
        (say!("Written by"), Cell::text(writer)),
    ];
    let content = Content {
        shapes: shapes.into_iter().map(|(shape, _)| shape).collect(),
        leaves: leaves.into_iter().map(Arc::new).collect(),
        groups,
    };
    let mut table = Table::new("", columns, Parquet(Arc::new(content)));
    table.count = count;
    table.is_by_columns = true;
    Ok(Source {
        kind: "Parquet".into(),
        tables: vec![table],
        views: Vec::new(),
        facts,
        notes: Vec::new(),
    })
}

/// What is known of a file once its end is read.
struct Content {
    shapes: Vec<Shape>,
    leaves: Vec<Arc<Leaf>>,
    groups: Vec<Group>,
}

/// Some of the rows, and where the values of each innermost column stand.
struct Group {
    count: u64,
    chunks: Vec<Chunk>,
}

/// Where the values of an innermost column stand for some of the rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Chunk {
    /// They can be read.
    There {
        /// Where the first page begins.
        start: u64,
        /// How many values there are.
        count: u64,
        /// How they are packed.
        codec: i64,
    },
    /// They can't without a key.
    Encrypted,
    /// The file doesn't say where.
    Missing,
}

impl Group {
    fn read(group: &Struct<'_>) -> Done<Self> {
        let mut chunks = Vec::new();
        group.each_in(1, |chunk| {
            chunks.push(Chunk::read(&chunk)?);
            Ok(())
        })?;
        Ok(Self {
            count: group.number_in(3)?.map_or(0, not_below_0),
            chunks,
        })
    }
}

impl Chunk {
    fn read(chunk: &Struct<'_>) -> Done<Self> {
        let Some(about) = chunk.struct_in(3)? else {
            return Ok(if chunk.has(8) { Self::Encrypted } else { Self::Missing });
        };
        let values = about.number_in(9)?.unwrap_or(0);
        // Some programs write 0 where there is no dictionary.
        let words = about.number_in(11)?.filter(|words| *words != 0).unwrap_or(values);
        Ok(Self::There {
            start: u64::try_from(values.min(words)).unwrap_or(u64::MAX),
            count: about.number_in(5)?.map_or(0, not_below_0),
            codec: about.number_in(4)?.unwrap_or(0),
        })
    }
}

/// A number of things, which only a broken file can have below 0.
fn not_below_0(count: i64) -> u64 {
    count.max(0).cast_unsigned()
}

/// The table of a file.
struct Parquet(Arc<Content>);

impl Holds for Parquet {
    fn rows(&self, file: &Reading, columns: &[usize]) -> Done<Rows> {
        Ok(Box::new(Groups {
            file: file.clone(),
            content: Arc::clone(&self.0),
            wanted: columns.to_vec(),
            next: 0,
            columns: Columns::default(),
            left: 0,
        }))
    }
}

/// Reads one group after another.
struct Groups {
    file: Reading,
    content: Arc<Content>,
    wanted: Vec<usize>,
    /// The number of the group that comes next, and how many rows of the one before are left.
    next: usize,
    columns: Columns,
    left: u64,
}

impl Gives for Groups {
    fn next(&mut self) -> Done<Option<Piece>> {
        while self.left == 0 {
            self.columns = Columns::default();
            let Some(group) = self.content.groups.get(self.next) else {
                return Ok(None);
            };
            self.next += 1;
            self.left = group.count;
            let most = HEAVY / self.wanted.len().max(1);
            for column in &self.wanted {
                let shape = self.content.shapes.get(*column).ok_or_else(broken)?;
                let leaves = self.content.leaves.get(shape.leaves.clone()).ok_or_else(broken)?;
                self.columns
                    .open(&self.file, *column, shape, leaves, &group.chunks, most)?;
            }
        }
        let most = usize_from_u64(self.left.min(PIECE as u64));
        let (count, cells) = self.columns.read(&self.content.shapes, most)?;
        self.left -= count as u64;
        Ok(Some(Piece::of(self.wanted.len(), count, cells)))
    }
}
