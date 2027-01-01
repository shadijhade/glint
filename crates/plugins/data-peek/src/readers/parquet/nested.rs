//! Puts nested values together as JSON. The file has them in pieces, one column for each innermost part.

use super::pages::{Pages, Portion, times_in};
use super::schema::{Inside, Leaf, List, Shape};
use crate::data::broken::{broken, too_large};
use crate::data::json::{as_key, write_json};
use crate::data::values::{Cell, weight_of};
use glint_plugin::fault::Done;
use std::collections::VecDeque;
use std::sync::Arc;

/// How many bytes the values of a single row can take. That is enough for two million numbers.
const LARGEST: usize = 48 << 20;

/// A nested column, with a stream for each of its innermost ones.
pub struct Nested {
    streams: Vec<Stream>,
    json: String,
}

/// The values of an innermost column, one after the other.
struct Stream {
    pages: Pages,
    /// The definition of a value that is there.
    definition: u32,
    /// How many bytes of them are enough at once.
    most: usize,
    /// What was read and isn't used yet, and where the next value is in the first of them.
    loaded: VecDeque<Portion>,
    at: usize,
    /// How many of the values that are there begin a row.
    begun: usize,
}

impl Nested {
    /// Takes a nested column from the pages of its innermost ones.
    #[must_use]
    pub fn new(pages: Vec<Pages>, leaves: &[Arc<Leaf>], most: usize) -> Self {
        let most = most / pages.len().max(1);
        let streams = pages.into_iter().zip(leaves).map(|(pages, leaf)| Stream {
            pages,
            definition: leaf.levels.definition,
            most,
            loaded: VecDeque::new(),
            at: 0,
            begun: 0,
        });
        Self {
            streams: streams.collect(),
            json: String::new(),
        }
    }

    /// Reads on until so many rows are there as a whole, or fewer of them if they are long.
    pub fn load(&mut self, rows: usize) -> Done<usize> {
        self.streams
            .iter_mut()
            .try_fold(rows, |whole, stream| stream.load(whole))
    }

    /// The value of the next row.
    pub fn take(&mut self, shape: &Shape) -> Done<Cell> {
        self.json.clear();
        read(shape, &mut self.streams, &mut self.json)?;
        Ok(if self.json == "null" {
            Cell::Nothing
        } else {
            Cell::Json((&*self.json).into())
        })
    }
}

impl Stream {
    fn load(&mut self, rows: usize) -> Done<usize> {
        let mut weight = 0;
        // The last of the rows is whole when another one begins behind it.
        while self.begun < 2 || (self.begun <= rows && weight < self.most) {
            let Some(portion) = self.pages.portion()? else {
                return if self.begun == 0 {
                    Err(broken())
                } else {
                    Ok(rows.min(self.begun))
                };
            };
            self.begun += portion
                .repetitions
                .as_ref()
                .map_or(portion.cells.len(), |levels| times_in(levels, 0));
            weight += weight_of(&portion.cells);
            self.loaded.push_back(portion);
            if weight > LARGEST {
                return Err(too_large());
            }
        }
        Ok(rows.min(self.begun - 1))
    }

    /// The levels of the next value. Behind the last one, they are 0.
    fn definition(&self) -> u32 {
        let Some(first) = self.loaded.front() else { return 0 };
        first
            .definitions
            .as_ref()
            .map_or(self.definition, |levels| levels.get(self.at).copied().unwrap_or(0))
    }

    fn repetition(&self) -> u32 {
        let levels = self.loaded.front().and_then(|first| first.repetitions.as_ref());
        levels.and_then(|levels| levels.get(self.at)).copied().unwrap_or(0)
    }

    fn take(&mut self) -> Cell {
        if self.repetition() == 0 {
            self.begun = self.begun.saturating_sub(1);
        }
        let Some(first) = self.loaded.front_mut() else {
            return Cell::Nothing;
        };
        let cell = first.cells.get_mut(self.at).map(std::mem::take).unwrap_or_default();
        self.at += 1;
        if self.at >= first.cells.len() {
            self.loaded.pop_front();
            self.at = 0;
        }
        cell
    }
}

/// Writes the next value of a shape as JSON, from the streams of its innermost columns.
fn read(shape: &Shape, streams: &mut [Stream], to: &mut String) -> Done {
    let definition = streams.first().map_or(0, Stream::definition);
    if definition < shape.definition {
        pass(streams, "null", to);
        return Ok(());
    }
    match &shape.inside {
        Inside::Value => {
            for stream in streams {
                write_json(to, &stream.take());
            }
        }
        Inside::Parts(parts) => {
            to.push('{');
            each_part(parts, streams, |place, part, streams| {
                to.push_str(if place > 0 { "," } else { "" });
                to.push_str(&part.key);
                read(part, streams, to)
            })?;
            to.push('}');
        }
        Inside::List(list) if definition < list.filled => pass(streams, if list.is_map { "{}" } else { "[]" }, to),
        Inside::List(list) => read_list(list, streams, to)?,
    }
    Ok(())
}

/// Where nothing is, each innermost column has a value that says so.
fn pass(streams: &mut [Stream], json: &str, to: &mut String) {
    for stream in streams {
        stream.take();
    }
    to.push_str(json);
}

/// Has `each` look at the parts, each with its own streams.
fn each_part<'a>(
    parts: &'a [Shape],
    streams: &mut [Stream],
    mut each: impl FnMut(usize, &'a Shape, &mut [Stream]) -> Done,
) -> Done {
    let mut rest = streams;
    for (place, part) in parts.iter().enumerate() {
        let (own, others) = rest.split_at_mut_checked(part.leaves.len()).ok_or_else(broken)?;
        each(place, part, own)?;
        rest = others;
    }
    Ok(())
}

fn read_list(list: &List, streams: &mut [Stream], to: &mut String) -> Done {
    to.push(if list.is_map { '{' } else { '[' });
    loop {
        match &list.item.inside {
            // The item of a map has a key and a value.
            Inside::Parts(parts) if list.is_map => each_part(parts, streams, |place, part, streams| {
                if place > 0 {
                    return read(part, streams, to);
                }
                let mut key = String::new();
                read(part, streams, &mut key)?;
                to.push_str(&as_key(key));
                to.push(':');
                Ok(())
            })?,
            _ => read(&list.item, streams, to)?,
        }
        if streams
            .first()
            .is_none_or(|first| first.repetition() != list.repetition)
        {
            break;
        }
        to.push(',');
    }
    to.push(if list.is_map { '}' } else { ']' });
    Ok(())
}
