//! Reads a page from the JSON of a plugin, and says where it isn't one.

use super::super::form::{Field, MOST_FIELDS};
use super::super::look::{Options, Surface};
use super::super::picture::{self, Picture};
use super::super::value::{Kind, Value};
use super::menu::MOST_ENTRIES;
use super::{
    Bar, Block, Column, Does, Drops, MOST_ROWS, MOST_TILES, Moves, Page, Pick, Progress, Table, Tabs, Tile, TileSize,
    Tiles, What,
};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value as Json};
use std::collections::HashSet;
use std::fmt;
use std::sync::Arc;

/// The most blocks of a page, those in columns among them.
pub(super) const MOST_BLOCKS: usize = 200;

/// The most bytes of Markdown in a page.
pub(super) const MOST_TEXT: usize = 256 << 10;

/// The most columns of a table.
pub(super) const MOST_COLUMNS: usize = 100;

/// The most blocks that stand side by side.
const MOST_BESIDE: usize = 3;

/// The most bars of a block.
const MOST_BARS: usize = 1_000;

/// The most sides of a page.
const MOST_TABS: usize = 12;

/// The most handles on a picture.
const MOST_HANDLES: usize = 50;

/// What isn't as a page has it, for who wrote the plugin: where, as they would write it, and what.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("blocks{place}: {what}")]
pub struct Wrong {
    place: String,
    what: String,
}

/// The page that `json` is. `bytes` came with it.
///
/// # Errors
///
/// As [`Page::read`].
pub(super) fn page(json: Json, bytes: Arc<[u8]>) -> Result<Page, Wrong> {
    let (title, blocks) = match json {
        Json::Null => (None, Vec::new()),
        Json::Array(blocks) => (None, blocks),
        Json::Object(mut page) if page.contains_key("blocks") => {
            let title = page.remove("title");
            let title = title.and_then(|title| title.as_str().map(str::to_owned));
            match page.remove("blocks") {
                Some(Json::Array(blocks)) => (title, blocks),
                _ => return Err(At::default().wrong("a list was expected")),
            }
        }
        alone => (None, vec![alone]),
    };
    let mut reading = Reading {
        bytes,
        blocks: HashSet::new(),
        fields: HashSet::new(),
        text: 0,
        is_beside: false,
    };
    Ok(Page {
        title: title.filter(|title| !title.trim().is_empty()),
        blocks: reading.blocks(blocks, &At::default())?,
        version: 0,
    })
}

/// Where something is on a page.
#[derive(Clone, Default)]
struct At {
    /// By the numbers of the blocks around it and its own: "2.0.1".
    id: String,
    /// As it would be written in JavaScript: `[2].columns[0][1]`.
    place: String,
}

impl At {
    /// Number `number` of the list that is here.
    fn inside(&self, number: usize) -> Self {
        let dot = if self.id.is_empty() { "" } else { "." };
        Self {
            id: format!("{}{dot}{number}", self.id),
            place: format!("{}[{number}]", self.place),
        }
    }

    /// What is under `key` here.
    fn key(&self, key: &str) -> Self {
        Self {
            id: self.id.clone(),
            place: format!("{}.{key}", self.place),
        }
    }

    /// `what` is wrong here.
    fn wrong(&self, what: impl fmt::Display) -> Wrong {
        Wrong {
            place: self.place.clone(),
            what: what.to_string(),
        }
    }

    /// What `json` is as a `T`.
    ///
    /// # Errors
    ///
    /// When it is none.
    fn read<T: DeserializeOwned>(&self, json: Json) -> Result<T, Wrong> {
        serde_json::from_value(json).map_err(|error| self.wrong(error))
    }

    /// What each of the list that `json` is becomes by `read`. There are at most `most`.
    ///
    /// # Errors
    ///
    /// When it is none, or a longer one, or `read` can't read one of them.
    fn each<T>(
        &self,
        json: Json,
        most: usize,
        mut read: impl FnMut(Json, &Self) -> Result<T, Wrong>,
    ) -> Result<Vec<T>, Wrong> {
        let Json::Array(list) = json else {
            return Err(self.wrong("a list was expected"));
        };
        if list.len() > most {
            return Err(self.wrong(format_args!("{} of them: there can be {most}", list.len())));
        }
        let read = |(number, json)| read(json, &self.inside(number));
        list.into_iter().enumerate().map(read).collect()
    }
}

/// A page being read.
struct Reading {
    bytes: Arc<[u8]>,
    /// What the blocks so far are known by.
    blocks: HashSet<String>,
    /// What the fields so far are known by.
    fields: HashSet<String>,
    /// How many bytes of Markdown.
    text: usize,
    /// Whether those that are read now stand beside others.
    is_beside: bool,
}

/// A table as it is written.
#[derive(Deserialize)]
struct WrittenTable {
    #[serde(default)]
    columns: Vec<WrittenColumn>,
    rows: Vec<Vec<Json>>,
    #[serde(default)]
    groups: Vec<(usize, String)>,
    total: Option<u64>,
    #[serde(flatten)]
    does: Does,
}

/// A column as it is written: its title alone, or more of it.
#[derive(Deserialize)]
#[serde(untagged)]
enum WrittenColumn {
    Title(String),
    Whole {
        #[serde(default)]
        title: String,
        kind: Option<Kind>,
    },
}

impl WrittenColumn {
    /// Its title, and its kind where it says one.
    fn parts(self) -> (String, Option<Kind>) {
        match self {
            Self::Title(title) => (title, None),
            Self::Whole { title, kind } => (title, kind),
        }
    }
}

/// Tiles as they are written.
#[derive(Deserialize)]
struct WrittenTiles {
    each: Json,
    total: Option<u64>,
    #[serde(flatten)]
    does: Does,
    order: Option<String>,
    #[serde(default)]
    size: TileSize,
    ratio: Option<f32>,
}

/// One of them.
#[derive(Deserialize)]
struct WrittenTile {
    picture: Option<picture::Written>,
    #[serde(default)]
    title: String,
    #[serde(default)]
    detail: String,
}

/// A picture as it is written, with what is in it.
#[derive(Deserialize)]
struct WrittenPicture {
    #[serde(flatten)]
    picture: picture::Written,
    #[serde(default)]
    alt: String,
    #[serde(flatten)]
    moves: Moves,
}

impl Reading {
    /// The blocks that `list` is, which is `at` this place.
    ///
    /// # Errors
    ///
    /// The first thing that is wrong in one of them.
    fn blocks(&mut self, list: Vec<Json>, at: &At) -> Result<Vec<Block>, Wrong> {
        at.each(Json::Array(list), MOST_BLOCKS, |json, at| self.block(json, at))
    }

    /// The block that `json` is.
    ///
    /// # Errors
    ///
    /// The first thing that is wrong in it.
    fn block(&mut self, json: Json, at: &At) -> Result<Block, Wrong> {
        let block = match json {
            Json::Object(block) => block,
            Json::String(text) => Map::from_iter([("text".to_owned(), Json::String(text))]),
            _ => return Err(at.wrong("a block or a text was expected")),
        };
        let own = block.get("id").and_then(Json::as_str).filter(|id| !id.is_empty());
        let id = own.map_or_else(|| at.id.clone(), str::to_owned);
        if !self.blocks.insert(id.clone()) {
            return Err(at.wrong(format_args!("another block is known by `{id}`")));
        }
        if self.blocks.len() > MOST_BLOCKS {
            return Err(at.wrong(format_args!("a page can have {MOST_BLOCKS} blocks")));
        }
        Ok(Block {
            id,
            what: self.what(block, at)?,
        })
    }

    /// What is in `block`.
    ///
    /// # Errors
    ///
    /// The first thing that is wrong in it.
    fn what(&mut self, mut block: Map<String, Json>, at: &At) -> Result<What, Wrong> {
        let mut take = |key: &str| Some((block.remove(key)?, at.key(key)));
        if let Some((note, at)) = take("note") {
            let tone = take("tone").map(|(tone, at)| at.read(tone)).transpose()?;
            return Ok(What::Note(tone.unwrap_or_default(), at.read(note)?));
        }
        if let Some((facts, at)) = take("facts") {
            return Ok(What::Facts(at.each(facts, MOST_ROWS, fact)?));
        }
        if let Some((written, at)) = take("table") {
            return Ok(What::Table(Arc::new(table(at.read(written)?, &at)?)));
        }
        if let Some((written, at)) = take("tiles") {
            return Ok(What::Tiles(Arc::new(self.tiles(at.read(written)?, &at)?)));
        }
        if let Some((bars, at)) = take("bars") {
            return Ok(What::Bars(at.each(bars, MOST_BARS, bar)?));
        }
        if let Some((form, at)) = take("form") {
            return Ok(What::Form(at.each(form, MOST_FIELDS, |json, at| self.field(json, at))?));
        }
        if let Some((written, at)) = take("picture") {
            let written: WrittenPicture = at.read(written)?;
            let moves = moves(written.moves, &at)?;
            return Ok(What::Picture(self.picture(written.picture, &at)?, written.alt, moves));
        }
        if let Some((both, at)) = take("compare") {
            let alt = take("alt").map(|(alt, at)| at.read(alt)).transpose()?;
            let [before, after]: [picture::Written; 2] = at.read(both)?;
            let both = [
                self.picture(before, &at.inside(0))?,
                self.picture(after, &at.inside(1))?,
            ];
            return Ok(What::Compare(Box::new(both), alt.unwrap_or_default()));
        }
        if let Some((progress, at)) = take("progress") {
            return Ok(What::Progress(match progress.as_f64() {
                // The part of it that is done.
                Some(part) => Progress {
                    done: part,
                    of: Some(1.0),
                    text: None,
                },
                None => at.read(progress)?,
            }));
        }
        if let Some((columns, at)) = take("columns") {
            // Each would take some of the stack that Glint draws on.
            if std::mem::replace(&mut self.is_beside, true) {
                return Err(at.wrong("columns can't be in others"));
            }
            let column = |json, at: &At| self.blocks(at.read(json)?, at);
            let columns = at.each(columns, MOST_BESIDE, column)?;
            self.is_beside = false;
            return Ok(What::Columns(columns));
        }
        if let Some(what) = alone(&mut take)? {
            return Ok(what);
        }
        // The last, as it stands beside what only a later version knows, and says the same in words.
        let Some((text, at)) = take("text") else {
            return Ok(What::Later);
        };
        let text: String = at.read(text)?;
        self.text += text.len();
        if self.text > MOST_TEXT {
            return Err(at.wrong(format_args!("a page can have {MOST_TEXT} bytes of text")));
        }
        Ok(What::Text(text))
    }

    /// The field that `json` is. The values of all fields go to the plugin together, by what they are called.
    ///
    /// # Errors
    ///
    /// When it is none, or another one is called like it.
    fn field(&mut self, json: Json, at: &At) -> Result<Field, Wrong> {
        let field = Field::read(json).map_err(|what| at.wrong(what))?;
        if self.fields.insert(field.id.clone()) {
            Ok(field)
        } else {
            Err(at.wrong(format_args!("another field is called `{}`", field.id)))
        }
    }

    /// The tiles that are `written`.
    ///
    /// # Errors
    ///
    /// When there are too many, or one of them is none.
    fn tiles(&self, written: WrittenTiles, at: &At) -> Result<Tiles, Wrong> {
        let each = at.key("each").each(written.each, MOST_TILES, |json, at| {
            let written: WrittenTile = at.read(json)?;
            let picture = written.picture.map(|picture| self.picture(picture, at));
            Ok(Tile {
                picture: picture.transpose()?,
                title: written.title,
                detail: written.detail,
            })
        })?;
        Ok(Tiles {
            does: written.does.with(each.len(), at)?,
            each,
            total: written.total,
            order: written.order,
            size: written.size,
            // There is room for something in each of them, whatever is said.
            ratio: written.ratio.map(|ratio| ratio.clamp(0.25, 8.)),
        })
    }

    /// The picture that is `written`.
    ///
    /// # Errors
    ///
    /// When it is none.
    fn picture(&self, written: picture::Written, at: &At) -> Result<Picture, Wrong> {
        written.read(&self.bytes).map_err(|what| at.wrong(what))
    }
}

/// The block whose key `take` finds, of those that have neither text nor pictures and no other block in them.
///
/// # Errors
///
/// The first thing that is wrong in it.
fn alone(take: &mut impl FnMut(&str) -> Option<(Json, At)>) -> Result<Option<What>, Wrong> {
    if let Some((buttons, at)) = take("buttons") {
        return Ok(Some(What::Buttons(at.read(buttons)?)));
    }
    if let Some((written, at)) = take("tabs") {
        let tabs: Tabs = at.read(written)?;
        let count = tabs.each.len();
        if count > MOST_TABS || tabs.open >= count {
            let what = format_args!("number {} of {count} is open: there can be {MOST_TABS}", tabs.open);
            return Err(at.wrong(what));
        }
        return Ok(Some(What::Tabs(tabs)));
    }
    if let Some((rows, at)) = take("rows") {
        let rows = at.each(rows, MOST_FIELDS, |json, at| at.read(json))?;
        return Ok(Some(What::Look(Options::Rows(rows))));
    }
    if let Some((section, at)) = take("section") {
        return Ok(Some(What::Look(Options::Section(at.read(section)?))));
    }
    if let Some((surface, at)) = take("surface") {
        return Ok(Some(match at.read::<Surface>(surface)? {
            Surface::Later => What::Later,
            surface => {
                let surface = surface.checked().map_err(|what| at.wrong(what))?;
                What::Look(Options::Surface(Box::new(surface)))
            }
        }));
    }
    if let Some((function, at)) = take("changed") {
        return Ok(Some(What::Changed(at.read(function)?)));
    }
    if let Some((written, at)) = take("dropped") {
        let mut drops: Drops = at.read(written)?;
        for kind in &mut drops.types {
            *kind = kind.trim_start_matches('.').to_lowercase();
        }
        return Ok(Some(What::Dropped(drops)));
    }
    Ok(None)
}

/// How what is in a picture can be moved, as `written`, with its handles on it.
///
/// # Errors
///
/// When there are too many of those.
fn moves(mut written: Moves, at: &At) -> Result<Moves, Wrong> {
    let count = written.handles.len();
    if count > MOST_HANDLES {
        let what = format_args!("{count} of them: there can be {MOST_HANDLES}");
        return Err(at.key("handles").wrong(what));
    }
    for handle in &mut written.handles {
        handle.across = handle.across.clamp(0.0, 1.0);
        handle.down = handle.down.clamp(0.0, 1.0);
        handle.step = handle.step.clamp(0.0, 1.0);
    }
    Ok(written)
}

/// The fact that `json` is: a pair of its name and what it is.
///
/// # Errors
///
/// When it is none.
fn fact(json: Json, at: &At) -> Result<(String, Value), Wrong> {
    let (name, value): (String, Json) = at.read(json)?;
    Ok((name, Value::read(&value, Kind::Text)))
}

/// The bar that `json` is: what it is of, how much that is, and how long it is.
///
/// # Errors
///
/// When it is none.
fn bar(json: Json, at: &At) -> Result<Bar, Wrong> {
    let (name, value, part): (String, Json, f64) = at.read(json)?;
    Ok(Bar {
        name,
        value: Value::read(&value, Kind::Text),
        part: part.clamp(0.0, 1.0),
    })
}

/// The table that is `written`.
///
/// # Errors
///
/// When it has too many rows or columns, or its groups aren't in their order.
fn table(written: WrittenTable, at: &At) -> Result<Table, Wrong> {
    let count = written.rows.len();
    if count > MOST_ROWS {
        let what = format_args!("{count} of them: there can be {MOST_ROWS}, and `total` says how many there are");
        return Err(at.key("rows").wrong(what));
    }
    let firsts: Vec<usize> = written.groups.iter().map(|(first, _)| *first).collect();
    if !firsts.is_sorted_by(|a, b| a < b) || firsts.last().is_some_and(|last| *last >= count) {
        return Err(at.key("groups").wrong("each has a row of its own, one after another"));
    }
    let (titles, mut kinds): (Vec<_>, Vec<_>) = written.columns.into_iter().map(WrittenColumn::parts).unzip();
    let mut columns: Vec<Column> = titles
        .into_iter()
        .zip(&kinds)
        .map(|(title, kind)| Column {
            title,
            kind: kind.unwrap_or_default(),
        })
        .collect();
    // What a row has past the last column isn't left out.
    let longest = written.rows.iter().map(Vec::len).max().unwrap_or_default();
    let width = columns.len().max(longest);
    if width > MOST_COLUMNS {
        return Err(at.wrong(format_args!("{width} columns: there can be {MOST_COLUMNS}")));
    }
    columns.resize(width, Column::default());
    kinds.resize(width, None);
    let rows: Vec<Vec<Value>> = written.rows.iter().map(|row| values(row, &columns)).collect();
    // Numbers are a column of numbers without its having to be said.
    for (at, column) in columns.iter_mut().enumerate().filter(|(at, _)| kinds[*at].is_none()) {
        column.kind = Kind::of(rows.iter().filter_map(|row| row.get(at)));
    }
    Ok(Table {
        rows,
        columns,
        groups: written.groups,
        total: written.total,
        does: written.does.with(count, at)?,
    })
}

impl Does {
    /// The same for so many rows or tiles, without ticks that there can't be.
    ///
    /// # Errors
    ///
    /// When the plugin has too many entries for a menu.
    fn with(mut self, count: usize, at: &At) -> Result<Self, Wrong> {
        let entries = self.menu.len();
        if entries > MOST_ENTRIES {
            let what = format_args!("{entries} of them: there can be {MOST_ENTRIES}");
            return Err(at.key("menu").wrong(what));
        }
        let most = match self.pick {
            Pick::None => 0,
            Pick::One => 1,
            Pick::Many => count,
        };
        if let Some(picked) = &mut self.picked {
            picked.retain(|number| *number < count);
            picked.truncate(most);
        }
        Ok(self)
    }
}

/// The values of `row`, one for each of `columns`.
#[must_use]
pub fn values(row: &[Json], columns: &[Column]) -> Vec<Value> {
    let value = |(number, column): (usize, &Column)| {
        let written = row.get(number);
        written.map_or(Value::Nothing, |value| Value::read(value, column.kind))
    };
    columns.iter().enumerate().map(value).collect()
}
