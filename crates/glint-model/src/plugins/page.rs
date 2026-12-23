//! What a plugin shows: pages of blocks, which Glint draws. A plugin says what is in a block, and Glint how that looks,
//! which keys it answers to and what a screen reader says of it.
//!
//! A page is read from the JSON a plugin gives. That can be all of it, a list of blocks, a block alone, or a text. The
//! key of a block says what kind it is, as in `{"note": "Nothing was changed"}`. A block of a kind that only a later
//! version of Glint knows is shown as the `text` it has beside that.

use super::form::Field;
use super::picture::{Picture, Source};
use super::value::{Kind, Tone, Value};
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;
use std::collections::BTreeSet;
use std::sync::Arc;

pub use grid::{Grid, Landing, Way};
pub use order::moved;
pub use read::{Wrong, values};
pub use ticks::Ticks;

mod grid;
mod order;
mod read;
#[cfg(test)]
mod tests;
mod ticks;

/// The most rows of a table.
pub const MOST_ROWS: usize = 5_000;

/// The most tiles of a block.
const MOST_TILES: usize = 2_000;

/// A page.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Page {
    /// What stands above it, in place of the command's own name.
    pub title: Option<String>,
    /// What is on it, from its top down.
    pub blocks: Vec<Block>,
    /// Which state of its page this is, by the number that the plugin's code gave it. What is pressed goes to the code with
    /// that number: the page can have changed by the time it gets there.
    pub version: u64,
}

/// A part of a page.
#[derive(Debug, Clone, PartialEq)]
pub struct Block {
    /// What it is known by when the page is shown again, so that it stays scrolled and a text in it stays typed: its own
    /// `id`, or its place on the page.
    pub id: String,
    /// What is in it.
    pub what: What,
}

/// What is in a block.
#[derive(Debug, Clone, PartialEq)]
pub enum What {
    /// Markdown.
    Text(String),
    /// A line or two to mind.
    Note(Tone, String),
    /// Each a name and what it is.
    Facts(Vec<(String, Value)>),
    /// A table.
    Table(Arc<Table>),
    /// Pictures in rows, each with what it is called.
    Tiles(Arc<Tiles>),
    /// Bars under one another, to compare how long they are.
    Bars(Vec<Bar>),
    /// What the person fills in.
    Form(Vec<Field>),
    /// A picture, what is in it for who doesn't see it, and what can be done with that.
    Picture(Picture, String, Moves),
    /// Two pictures in one place, with a line between them to move, and what is in them for who doesn't see them.
    Compare(Box<[Picture; 2]>, String),
    /// How far something is.
    Progress(Progress),
    /// Blocks side by side, where there is room for that.
    Columns(Vec<Vec<Block>>),
    /// What can be pressed. At the end of a dialog's page they are the dialog's own.
    Buttons(Vec<Button>),
    /// A kind of block that this version of Glint doesn't know, and that has no text beside.
    Later,
}

/// A table.
#[derive(Debug, Clone, PartialEq)]
pub struct Table {
    /// Its columns. There are as many as its longest row has.
    pub columns: Vec<Column>,
    /// Its rows, each with a value for each column.
    pub rows: Vec<Vec<Value>>,
    /// What stands above the rows that belong together, with the number of the first of them. The rows before the first
    /// head belong to none.
    pub groups: Vec<(usize, String)>,
    /// How many rows there are, when they aren't all here.
    pub total: Option<u64>,
    /// What can be done with its rows.
    pub does: Does,
}

impl Table {
    /// The numbers of its rows, sorted by the column at `column` within each group. What has no value there comes last,
    /// whether the least or the greatest comes first. Rows that have the same there stay in the order they have.
    #[must_use]
    pub fn sorted(&self, column: usize, greatest_first: bool) -> Vec<usize> {
        let value = |row: usize| {
            self.rows
                .get(row)
                .and_then(|row| row.get(column))
                .unwrap_or(&Value::Nothing)
        };
        let mut rows = Vec::from_iter(0..self.rows.len());
        let mut left = rows.as_mut_slice();
        let mut first = 0;
        let ends = self.groups.iter().map(|(number, _)| *number);
        for end in ends.chain([self.rows.len()]) {
            let (group, rest) = left.split_at_mut((end - first).min(left.len()));
            group.sort_by(|&a, &b| {
                let (a, b) = (value(a), value(b));
                let by_value = if greatest_first { b.compare(a) } else { a.compare(b) };
                a.is_nothing().cmp(&b.is_nothing()).then(by_value)
            });
            (left, first) = (rest, end);
        }
        rows
    }

    /// Its lines from the top down: the rows, sorted by a column and maybe with the greatest first, or as they are. Each
    /// group of them comes under its head.
    #[must_use]
    pub fn lines(&self, sort: Option<(usize, bool)>) -> Vec<Line> {
        let rows = match sort {
            Some((column, greatest_first)) => self.sorted(column, greatest_first),
            None => (0..self.rows.len()).collect(),
        };
        let mut heads = self.groups.iter().enumerate().peekable();
        let mut lines = Vec::with_capacity(rows.len() + self.groups.len());
        for (place, row) in rows.into_iter().enumerate() {
            let head = heads.next_if(|(_, (first, _))| *first == place);
            lines.extend(head.map(|(number, _)| Line::Head(number)));
            lines.push(Line::Row(row));
        }
        lines
    }

    /// For each row that there is in `now`, the number that it had here, if it was here.
    #[must_use]
    pub fn stood(&self, now: &Self) -> Vec<Option<usize>> {
        order::stood(&self.rows, &now.rows, |row| row)
    }
}

/// What stands in a line of a table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Line {
    /// The head of the group of this number.
    Head(usize),
    /// The row of this number.
    Row(usize),
}

/// What can be done with the rows of a table, or with tiles.
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize)]
pub struct Does {
    /// Which of them can be ticked.
    #[serde(default)]
    pub pick: Pick,
    /// The numbers of those that are ticked, where the plugin says so itself.
    #[serde(default)]
    pub picked: Option<Vec<usize>>,
    /// The function to call with those that are ticked, once these are others.
    #[serde(default)]
    pub change: Option<String>,
    /// The function to call with the number of the one that is opened.
    #[serde(default)]
    pub open: Option<String>,
}

/// Pictures in rows.
#[derive(Debug, Clone, PartialEq)]
pub struct Tiles {
    /// The tiles, in their order.
    pub each: Vec<Tile>,
    /// How many there are, when they aren't all here.
    pub total: Option<u64>,
    /// What can be done with them.
    pub does: Does,
    /// The function to call with their numbers in another order, once the person has moved one.
    pub order: Option<String>,
}

impl Tiles {
    /// For each tile that there is in `now`, the number that it had here, if it was here.
    #[must_use]
    pub fn stood(&self, now: &Self) -> Vec<Option<usize>> {
        let mut stood = order::stood(&self.each, &now.each, |tile| (&tile.title, &tile.detail));
        // One that looks different now, or has something else said of it, is of the same item still.
        let found: BTreeSet<usize> = stood.iter().flatten().copied().collect();
        let gone = self
            .each
            .iter()
            .enumerate()
            .filter(|(number, _)| !found.contains(number));
        let (gone, were): (Vec<_>, Vec<_>) = gone.map(|(number, tile)| (number, tile.is_of())).unzip();
        let new: Vec<_> = now
            .each
            .iter()
            .zip(&mut stood)
            .filter(|(_, stood)| stood.is_none())
            .collect();
        let are: Vec<_> = new.iter().map(|(tile, _)| tile.is_of()).collect();
        for ((_, stood), place) in new.into_iter().zip(order::stood(&were, &are, |is_of| *is_of)) {
            *stood = place.and_then(|place| gone.get(place).copied());
        }
        stood
    }

    /// Whether the tiles in `now` are these in this `order`, which has their numbers here.
    #[must_use]
    pub fn is_put(&self, order: &[usize], now: &Self) -> bool {
        let each = order.iter().map(|&number| self.each.get(number).map(Tile::is_of));
        each.eq(now.each.iter().map(|tile| Some(tile.is_of())))
    }
}

/// One of them.
#[derive(Debug, Clone, PartialEq)]
pub struct Tile {
    /// What there is to see.
    pub picture: Option<Picture>,
    /// What it is called.
    pub title: String,
    /// What else there is to say of it.
    pub detail: String,
}

impl Tile {
    /// What it is of: the file that there is a picture of, with the page and the moment in it, or else what it is called.
    fn is_of(&self) -> (&str, Option<u32>, Option<u64>) {
        match self.picture.as_ref().map(|picture| &picture.from) {
            Some(Source::Item(seen)) => (&seen.path, seen.page, seen.second.map(f64::to_bits)),
            _ => (&self.title, None, None),
        }
    }
}

/// The functions to call when the person moves what is in a picture.
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize)]
pub struct Moves {
    /// They dragged it.
    #[serde(default)]
    pub drag: Option<String>,
    /// They want to see it larger or smaller.
    #[serde(default)]
    pub zoom: Option<String>,
}

/// How the person moved what is in a picture.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(untagged)]
pub enum By {
    /// They dragged it to the right by so much of its width, and down by so much of its height.
    Drag(f64, f64),
    /// They want it so many times as large.
    Zoom(f64),
}

impl By {
    /// This, and then `more` of the same.
    #[must_use]
    pub fn and(self, more: Self) -> Self {
        match (self, more) {
            (Self::Drag(across, down), Self::Drag(more_across, more_down)) => {
                Self::Drag(across + more_across, down + more_down)
            }
            (Self::Zoom(times), Self::Zoom(more)) => Self::Zoom(times * more),
            (Self::Drag(..) | Self::Zoom(_), _) => more,
        }
    }
}

/// A bar.
#[derive(Debug, Clone, PartialEq)]
pub struct Bar {
    /// What it is of.
    pub name: String,
    /// How much that is.
    pub value: Value,
    /// How long it is, from 0 to 1.
    pub part: f64,
}

/// A column of a table.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Column {
    /// What stands above it.
    pub title: String,
    /// What its values are.
    pub kind: Kind,
}

/// Which rows of a table can be ticked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Pick {
    /// None.
    #[default]
    None,
    /// One at a time.
    One,
    /// Any of them.
    Many,
}

/// How far something is.
#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
pub struct Progress {
    /// How much is done.
    #[serde(default)]
    pub done: f64,
    /// Of how much. Without it nobody knows how long it takes.
    #[serde(default)]
    pub of: Option<f64>,
    /// What is under way.
    #[serde(default)]
    pub text: Option<String>,
}

impl Progress {
    /// The part of it that is done, from 0 to 1, if that is known.
    #[must_use]
    pub fn part(&self) -> Option<f64> {
        let of = self.of.filter(|of| *of > 0.0)?;
        Some((self.done / of).clamp(0.0, 1.0))
    }
}

/// What can be pressed.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Button {
    /// What it says.
    pub label: String,
    /// The function to call when it is pressed. Without one it only closes.
    #[serde(default)]
    pub press: Option<String>,
    /// What it is among the others.
    #[serde(default)]
    pub kind: ButtonKind,
    /// Whether the page is done with once the function has ended well.
    #[serde(default)]
    pub closes: bool,
    /// Whether it can't be pressed now.
    #[serde(default, rename = "off")]
    pub is_off: bool,
    /// The sign before its label, by its name.
    #[serde(default)]
    pub icon: Option<String>,
}

/// What a button is among the others of its page. At the end of a page they stand in this order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ButtonKind {
    /// One of them.
    #[default]
    Plain,
    /// It does what can't be undone.
    Danger,
    /// What the page is for. Enter presses it.
    Main,
}

impl Page {
    /// The page that `json` is. `bytes` came with it, and its pictures are parts of them.
    ///
    /// # Errors
    ///
    /// The first thing in it that isn't as a page has it, or is too much for one.
    pub fn read(json: Json, bytes: Arc<[u8]>) -> Result<Self, Wrong> {
        read::page(json, bytes)
    }

    /// Each block of the page, those in columns too.
    pub fn each_block(&self) -> impl Iterator<Item = &Block> {
        let mut left: Vec<&Block> = self.blocks.iter().rev().collect();
        std::iter::from_fn(move || {
            let block = left.pop()?;
            if let What::Columns(columns) = &block.what {
                left.extend(columns.iter().rev().flat_map(|column| column.iter().rev()));
            }
            Some(block)
        })
    }

    /// Each picture of the page.
    pub fn pictures(&self) -> impl Iterator<Item = &Picture> {
        self.each_block().flat_map(|block| {
            let (one, two, tiles) = match &block.what {
                What::Picture(picture, ..) => (Some(picture), None, None),
                What::Compare(both, _) => (None, Some(both.iter()), None),
                What::Tiles(tiles) => (
                    None,
                    None,
                    Some(tiles.each.iter().filter_map(|tile| tile.picture.as_ref())),
                ),
                _ => (None, None, None),
            };
            one.into_iter()
                .chain(two.into_iter().flatten())
                .chain(tiles.into_iter().flatten())
        })
    }
}
