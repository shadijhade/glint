//! Opens an Arrow file. It has the same messages as a stream does, and at its end a list of the places where they are.

pub mod buffers;
pub mod cells;
pub mod dictionaries;
pub mod flat;
pub mod layout;
pub mod messages;
pub mod nested;
pub mod pieces;
pub mod schema;
pub mod vectors;

use crate::data::blocks::Reading;
use crate::data::broken::broken;
use crate::data::piece::{Gives, HEAVY, PIECE, Piece, Rows};
use crate::data::table::{Column, Holds, Source, Table};
use cells::cells_of;
use dictionaries::Dictionaries;
use flat::{Flat, number_at};
use glint_num::usize_from_u64;
use glint_plugin::fault::{Done, Fault};
use glint_plugin::say;
use messages::{DICTIONARY, Message, ROWS, SCHEMA, message_at};
use pieces::end_of_piece;
use schema::{Field, fields_of};
use std::sync::Arc;
use vectors::{Vector, vectors_of};

/// What a file begins and ends with, and what one of the first version of Feather begins with.
const MARK: &[u8] = b"ARROW1";
const OLD_MARK: &[u8] = b"FEA1";

/// Opens such a file, or a stream.
pub fn open_arrow(file: &Reading) -> Done<Source> {
    let beginning = file.part(0, file.size().min(MARK.len() as u64))?;
    if beginning.starts_with(OLD_MARK) {
        return Err(Fault::said(say!(
            "It is a Feather file of the first version, which can't be read here"
        )));
    }
    let is_file = &*beginning == MARK;
    let (schema, places) = if is_file {
        content_of_file(file)?
    } else {
        content_of_stream(file)?
    };
    if schema.number_in(0, 2, 0)? != 0 {
        return Err(Fault::said(say!(
            "Its numbers are written for another kind of processor, and can't be read here"
        )));
    }
    let (fields, types): (Vec<_>, Vec<_>) = fields_of(&schema)?.into_iter().unzip();
    let columns = fields.iter().zip(types).map(|(field, type_name)| Column {
        name: field.name.clone(),
        type_name,
        affinity: field.affinity,
        collation: None,
    });
    let columns = columns.collect();
    let mut table = Table::new("", columns, Arrow { fields, places });
    table.is_by_columns = true;
    Ok(Source {
        kind: if is_file { "Arrow".into() } else { say!("Arrow stream") },
        tables: vec![table],
        views: Vec::new(),
        facts: Vec::new(),
        notes: Vec::new(),
    })
}

/// Where the messages behind the schema are.
#[derive(Clone)]
enum Places {
    /// All of them are known: first those of the dictionaries, and then those of the rows.
    Known(Arc<[u64]>),
    /// One follows the other from here on.
    From(u64),
}

fn content_of_file(file: &Reading) -> Done<(Flat, Places)> {
    let end = file.size().checked_sub(10).ok_or_else(broken)?;
    let last = file.part(end, 10)?;
    let (Some(size), Some(MARK)) = (last.first_chunk(), last.get(4..)) else {
        return Err(broken());
    };
    let size = u64::from(u32::from_le_bytes(*size));
    let footer = Flat::root(file.part(end.checked_sub(size).ok_or_else(broken)?, size)?)?;
    let schema = footer.table_in(1)?.ok_or_else(broken)?;
    let mut places = Vec::new();
    for field in [2, 3] {
        // Each place takes 24 bytes with the lengths behind it.
        let (length, start) = footer.list_in(field)?;
        for index in 0..length {
            let place = number_at(footer.bytes(), start + index * 24, 8)?;
            places.push(u64::try_from(place).map_err(|_| broken())?);
        }
    }
    Ok((schema, Places::Known(places.into())))
}

fn content_of_stream(file: &Reading) -> Done<(Flat, Places)> {
    match message_at(file, 0)? {
        Some(Message {
            kind: SCHEMA,
            content,
            end,
            ..
        }) => Ok((content, Places::From(end))),
        _ => Err(broken()),
    }
}

/// The table of a file.
struct Arrow {
    fields: Vec<Arc<Field>>,
    places: Places,
}

impl Holds for Arrow {
    fn rows(&self, file: &Reading, columns: &[usize]) -> Done<Rows> {
        Ok(Box::new(Batches {
            file: file.clone(),
            places: self.places.clone(),
            next: 0,
            dictionaries: Dictionaries::new(self.fields.clone()),
            fields: self.fields.clone(),
            wanted: columns.to_vec(),
            columns: Vec::new(),
            from: 0,
            count: 0,
        }))
    }
}

/// Reads the messages one after another, each of which has some of the rows.
struct Batches {
    file: Reading,
    places: Places,
    /// How many of the known places have been used.
    next: usize,
    fields: Vec<Arc<Field>>,
    dictionaries: Dictionaries,
    wanted: Vec<usize>,
    /// The columns of the rows that are read, which of them comes next, and how many there are.
    columns: Vec<Vector>,
    from: u64,
    count: u64,
}

impl Batches {
    fn message(&mut self) -> Done<Option<Message>> {
        match &mut self.places {
            Places::Known(places) => {
                let Some(place) = places.get(self.next) else {
                    return Ok(None);
                };
                self.next += 1;
                message_at(&self.file, *place)?.map_or_else(|| Err(broken()), |message| Ok(Some(message)))
            }
            Places::From(at) => {
                let message = message_at(&self.file, *at)?;
                if let Some(message) = &message {
                    *at = message.end;
                }
                Ok(message)
            }
        }
    }
}

impl Gives for Batches {
    fn next(&mut self) -> Done<Option<Piece>> {
        while self.from >= self.count {
            self.columns.clear();
            let Some(message) = self.message()? else {
                return Ok(None);
            };
            match message.kind {
                DICTIONARY => self.dictionaries.add(&message.content, &self.file, message.body)?,
                ROWS => {
                    self.columns = vectors_of(&self.fields, &message.content, &self.file, message.body)?;
                    self.count = u64::try_from(message.content.number_in(0, 8, 0)?).map_err(|_| broken())?;
                    self.from = 0;
                    if self.columns.iter().any(|column| column.length != self.count) {
                        return Err(broken());
                    }
                }
                _ => {}
            }
        }
        let columns = self
            .wanted
            .iter()
            .map(|column| self.columns.get(*column).ok_or_else(broken));
        let columns = columns.collect::<Done<Vec<_>>>()?;
        let from = self.from;
        let most = HEAVY / columns.len().max(1);
        let to = columns
            .iter()
            .try_fold(self.count.min(from + PIECE as u64), |to, column| {
                end_of_piece(column, from, to, most)
            })?;
        let mut cells = Vec::with_capacity(columns.len());
        for column in &columns {
            cells.push(cells_of(column, from, to, &self.dictionaries)?.into_iter());
        }
        self.from = to;
        let mut piece = Piece::with_room(columns.len(), usize_from_u64(to - from));
        for _ in from..to {
            piece.push(cells.iter_mut().map(|column| column.next().unwrap_or_default()));
        }
        Ok(Some(piece))
    }
}
