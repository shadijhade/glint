//! What a plugin shows. A page is a list of blocks, and [`ui`] makes them: a text, buttons, fields, a table, a picture.
//! Glint draws them, and calls the functions in them when the person does something there. [`Shown`] is a page as it
//! was shown once: what Glint reads of it (`glint_model::plugins::page`), and what Glint can call there.

mod cell;
mod shown;
pub mod ui;

pub use cell::{Cell, Stands};
pub use shown::{Listed, Said, Shown};

use super::fault::Done;
use super::files::Item;
use super::picture::Seen;
use super::talk::Going;
use serde_json::{Map, Value as Json};
use std::collections::BTreeMap;
use std::future::Future;
use std::rc::Rc;

/// The most tiles and the most rows of a table that are shown.
const MOST_TILES: usize = 2_000;
const MOST_ROWS: usize = 5_000;

/// The most that Glint takes of what else there is on a page: `glint_model::plugins::page` has the same.
const MOST_BLOCKS: usize = 200;
const MOST_TEXT: usize = 256 << 10;
const MOST_COLUMNS: usize = 100;
const MOST_BESIDE: usize = 3;
const MOST_BARS: usize = 1_000;
const MOST_FIELDS: usize = 100;
const MOST_CHOICES: usize = 1_000;
const MOST_TABS: usize = 12;
const MOST_HANDLES: usize = 50;
const MOST_ON_WHEEL: usize = 8;
const MOST_ENTRIES: usize = 20;
const MOST_CODE: usize = 64 << 10;

/// What a button, a field or a tile calls: `does!([work, given] |name| { … })` is a function that keeps its own
/// `work` and `given`, takes `name`, and waits for what stands in the braces. Without it each of them is cloned by
/// hand twice: once for the function, and once for each time that it is called.
#[macro_export]
macro_rules! does {
    ([$($held:ident),* $(,)?] | $($taken:ident $(: $kind:ty)?),* | $body:block) => {{
        $(let $held = $held.clone();)*
        move |$($taken $(: $kind)?),*| {
            $(let $held = $held.clone();)*
            async move $body
        }
    }};
    ([$($held:ident),* $(,)?] || $body:block) => {{
        $(let $held = $held.clone();)*
        move || {
            $(let $held = $held.clone();)*
            async move $body
        }
    }};
}

/// What the person has filled in and ticked on a page, for a button that needs it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Filled {
    /// What is in each field, by the fields' ids.
    pub fields: Map<String, Json>,
    /// The numbers of the rows and tiles that are ticked, by the ids of their lists.
    pub picked: BTreeMap<String, Vec<usize>>,
}

impl Filled {
    /// What is in the field `id`: a text, or what was chosen there.
    #[must_use]
    pub fn text(&self, id: &str) -> &str {
        self.fields.get(id).and_then(Json::as_str).unwrap_or_default()
    }

    /// The number in the field `id`. An empty box has none.
    #[must_use]
    pub fn number(&self, id: &str) -> Option<f64> {
        self.fields.get(id).and_then(Json::as_f64)
    }

    /// Whether the switch `id` is on.
    #[must_use]
    pub fn is_on(&self, id: &str) -> bool {
        self.fields.get(id).and_then(Json::as_bool).unwrap_or(false)
    }

    /// The numbers of those that are ticked in the list `id`.
    #[must_use]
    pub fn rows(&self, id: &str) -> &[usize] {
        self.picked.get(id).map(Vec::as_slice).unwrap_or_default()
    }
}

/// What Glint says of something that the person did, beside the name of the function that is for it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Pressed {
    /// The number of the row that it was done to.
    pub row: Option<usize>,
    /// The numbers that the tiles of a block had, in the order they were put in.
    pub order: Option<Vec<usize>>,
    /// How what is in a picture was moved.
    pub by: Json,
    /// The files that were dropped.
    pub items: Vec<Item>,
    /// What is filled in and ticked on the page.
    pub filled: Filled,
}

/// A function of a page, as Glint calls it.
pub type Does = Rc<dyn Fn(Pressed) -> Going<Done>>;

/// A function that is called with one thing.
type With<T> = Rc<dyn Fn(T) -> Going<Done>>;

/// What makes a page: it is called whenever the page is drawn.
pub type View = Rc<dyn Fn() -> Leaf>;

/// A page: its title, and what stands on it.
pub struct Leaf {
    /// What it is called.
    pub title: Option<String>,
    /// What stands on it.
    pub blocks: Vec<Block>,
}

/// Something that stands on a page.
#[derive(Clone)]
pub enum Block {
    /// Nothing: what isn't there just now.
    Nothing,
    /// Several, one after another.
    Many(Vec<Self>),
    /// A text in Markdown.
    Text(String),
    /// A note, in a tone: "info", "good", "warn" or "bad".
    Note {
        /// What it says.
        note: String,
        /// How it says it.
        tone: Option<String>,
    },
    /// Names, each with what there is to say of it.
    Facts(Vec<(String, Cell)>),
    /// Names, each with a bar that is as long as its number is large, among all of them or of the most there can be.
    Bars(Vec<(String, Cell)>, Option<f64>),
    /// Tiles, which are small pictures with a title, or a table.
    List(Box<List>),
    /// A picture, which the person may move something in.
    Picture(Pictured),
    /// Two pictures with a line between them that the person moves.
    Compare {
        /// What is at the one side of the line.
        before: Seen,
        /// What is at its other side.
        after: Seen,
        /// What they show, for who can't see them.
        alt: String,
    },
    /// Blocks side by side.
    Columns(Vec<Vec<Self>>),
    /// Tabs, one of which is open.
    Tabs(Tabs),
    /// What is called with the files that are dropped on the page.
    Dropped(Dropped),
    /// A button. Those that follow one another are one line.
    Button(Button),
    /// A field. Those that follow one another are one form.
    Field(Field),
    /// The wheel that the colors of a look are chosen on.
    Wheel(Wheeled),
    /// What is called when the look of the window has changed.
    Changed(Rc<dyn Fn() -> Going<Done>>),
    /// A block as Glint reads it, such as `{"section": "fonts"}`. An "id" in it is its own.
    Other(Json),
}

impl From<Vec<Self>> for Block {
    fn from(blocks: Vec<Self>) -> Self {
        Self::Many(blocks)
    }
}

impl<B: Into<Self>> From<Option<B>> for Block {
    fn from(block: Option<B>) -> Self {
        block.map_or(Self::Nothing, Into::into)
    }
}

/// A button.
#[derive(Clone)]
pub struct Button {
    label: String,
    press: Option<With<Filled>>,
    more: Map<String, Json>,
}

impl Button {
    /// With one of Glint's signs before its label.
    #[must_use]
    pub fn icon(self, icon: &str) -> Self {
        self.more("icon", icon)
    }

    /// Smaller than the others.
    #[must_use]
    pub fn small(self) -> Self {
        self.more("small", true)
    }

    /// The one that most people press.
    #[must_use]
    pub fn main(self) -> Self {
        self.more("kind", "main")
    }

    /// One that takes something away for good.
    #[must_use]
    pub fn danger(self) -> Self {
        self.more("kind", "danger")
    }

    /// With keys that press it: "Ctrl+Z".
    #[must_use]
    pub fn keys(self, keys: &str) -> Self {
        self.more("keys", keys)
    }

    /// One that can't be pressed just now, if `is_off`.
    #[must_use]
    pub fn off(self, is_off: bool) -> Self {
        if is_off { self.more("off", true) } else { self }
    }

    /// With something else that Glint reads of a button.
    #[must_use]
    pub fn more(mut self, key: &str, value: impl Into<Json>) -> Self {
        self.more.insert(key.to_owned(), value.into());
        self
    }
}

impl From<Button> for Block {
    fn from(button: Button) -> Self {
        Self::Button(button)
    }
}

/// A field: something that the person fills in, moves or chooses.
#[derive(Clone)]
pub struct Field {
    kind: &'static str,
    id: Option<String>,
    label: String,
    value: Json,
    /// What there is to choose from, each with what it is called.
    of: Option<Vec<(Json, String)>>,
    change: Option<With<Json>>,
    wrong: Option<String>,
    more: Map<String, Json>,
}

impl Field {
    fn new(kind: &'static str, label: impl Into<String>, value: Json) -> Self {
        Self {
            kind,
            id: None,
            label: label.into(),
            value,
            of: None,
            change: None,
            wrong: None,
            more: Map::new(),
        }
    }

    /// With an id of its own, in place of its label.
    #[must_use]
    pub fn id(mut self, id: impl Into<String>) -> Self {
        self.id = Some(id.into());
        self
    }

    /// A number or a slider from `min` on.
    #[must_use]
    pub fn min(self, min: f64) -> Self {
        self.more("min", min)
    }

    /// And up to `max`.
    #[must_use]
    pub fn max(self, max: f64) -> Self {
        self.more("max", max)
    }

    /// In steps of `step`.
    #[must_use]
    pub fn step(self, step: f64) -> Self {
        self.more("step", step)
    }

    /// Says what is wrong with what is in it, if something is.
    #[must_use]
    pub fn wrong(mut self, wrong: Option<String>) -> Self {
        self.wrong = wrong.filter(|wrong| !wrong.is_empty());
        self
    }

    /// With something else that Glint reads of a field.
    #[must_use]
    pub fn more(mut self, key: &str, value: impl Into<Json>) -> Self {
        self.more.insert(key.to_owned(), value.into());
        self
    }

    /// Calls `change` with the text that the person has written or chosen.
    #[must_use]
    pub fn on_text<F>(mut self, change: impl Fn(String) -> F + 'static) -> Self
    where
        F: Future<Output = Done> + 'static,
    {
        self.change = Some(Rc::new(move |held: Json| {
            let text = held.as_str().map_or_else(|| held.to_string(), str::to_owned);
            Box::pin(change(text))
        }));
        self
    }

    /// Calls `change` with the number that the person has set. An empty box is no number, and nothing is called.
    #[must_use]
    pub fn on_number<F>(mut self, change: impl Fn(f64) -> F + 'static) -> Self
    where
        F: Future<Output = Done> + 'static,
    {
        self.change = Some(Rc::new(move |held: Json| match held.as_f64() {
            Some(number) => Box::pin(change(number)),
            None => Box::pin(async { Ok(()) }),
        }));
        self
    }

    /// Calls `change` with the number that the person has set, or with nothing when they have emptied the box.
    #[must_use]
    pub fn on_amount<F>(mut self, change: impl Fn(Option<f64>) -> F + 'static) -> Self
    where
        F: Future<Output = Done> + 'static,
    {
        self.change = Some(Rc::new(move |held: Json| Box::pin(change(held.as_f64()))));
        self
    }

    /// Calls `change` with whether the switch is on.
    #[must_use]
    pub fn on_switch<F>(mut self, change: impl Fn(bool) -> F + 'static) -> Self
    where
        F: Future<Output = Done> + 'static,
    {
        self.change = Some(Rc::new(move |held: Json| {
            Box::pin(change(held.as_bool().unwrap_or(false)))
        }));
        self
    }
}

impl From<Field> for Block {
    fn from(field: Field) -> Self {
        Self::Field(field)
    }
}

/// A field for one of a few things, which [`ui::choices`] begins.
pub struct Choices<T> {
    field: Field,
    of: Rc<Vec<(String, T)>>,
}

impl<T: Clone + 'static> Choices<T> {
    /// With an id of its own, in place of its label.
    #[must_use]
    pub fn id(mut self, id: impl Into<String>) -> Self {
        self.field = self.field.id(id);
        self
    }

    /// Calls `change` with the one that the person has chosen.
    #[must_use]
    pub fn on_change<F>(self, change: impl Fn(T) -> F + 'static) -> Field
    where
        F: Future<Output = Done> + 'static,
    {
        let Self { mut field, of } = self;
        field.change = Some(Rc::new(move |held: Json| {
            let chosen = of.iter().find(|(id, _)| held.as_str() == Some(id));
            match chosen {
                Some((_, chosen)) => Box::pin(change(chosen.clone())),
                None => Box::pin(async { Ok(()) }),
            }
        }));
        field
    }
}

/// Tabs.
#[derive(Clone)]
pub struct Tabs {
    open: usize,
    each: Vec<(String, Option<String>)>,
    change: With<usize>,
}

/// What is called with the files that are dropped on the page.
#[derive(Clone)]
pub struct Dropped {
    label: String,
    types: Option<Vec<String>>,
    press: With<Vec<Item>>,
}

impl Dropped {
    /// Only for files of these types: "png", "json".
    #[must_use]
    pub fn types(mut self, types: &[&str]) -> Self {
        self.types = Some(types.iter().map(|kind| (*kind).to_owned()).collect());
        self
    }
}

impl From<Dropped> for Block {
    fn from(dropped: Dropped) -> Self {
        Self::Dropped(dropped)
    }
}

/// How many of a list's rows can be ticked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pick {
    /// One of them.
    One,
    /// Any of them.
    Many,
}

/// A tile as it is drawn.
#[derive(Clone)]
struct Tile {
    picture: Option<Seen>,
    title: Option<String>,
    detail: Option<String>,
}

/// An entry in the menu of a tile.
#[derive(Clone)]
struct Entry {
    label: String,
    icon: Option<String>,
    is_danger: bool,
    press: With<usize>,
    /// The numbers of the rows that haven't got it.
    without: Vec<usize>,
}

/// A column of a table.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Head {
    title: String,
    /// What is in all its cells, if Glint is to know: "number", "size", "code".
    kind: Option<&'static str>,
}

/// What a list draws for each of its things.
#[derive(Clone)]
enum Draws {
    Tiles(Vec<Tile>),
    Table {
        heads: Vec<Head>,
        rows: Vec<Vec<Cell>>,
        /// What stands above some of the rows, by their numbers.
        groups: Option<Vec<(usize, String)>>,
    },
}

/// Tiles or a table, whatever they stand for.
#[derive(Clone)]
pub struct List {
    id: Option<String>,
    draws: Draws,
    more: Map<String, Json>,
    pick: Option<Pick>,
    picked: Option<Vec<usize>>,
    change: Option<With<Vec<usize>>>,
    open: Option<With<usize>>,
    menu: Vec<Entry>,
    /// The file or folder that each is for, where they are for any.
    stands: Option<Vec<Option<Stands>>>,
    order: Option<With<Vec<usize>>>,
    total: Option<usize>,
}

/// Tiles, or the rows of a table, that stand for `T`s: [`ui::tiles`] and [`ui::table`] begin them, and what is said of them
/// here makes them.
pub struct ListOf<T> {
    things: Rc<Vec<T>>,
    /// Those that there is no room for.
    rest: Rc<Vec<T>>,
    list: List,
}

impl<T: Clone + 'static> ListOf<T> {
    fn new(things: Vec<T>, most: usize, draws: impl FnOnce(usize) -> Draws) -> Self {
        let mut things = things;
        let rest = things.split_off(things.len().min(most));
        Self {
            list: List {
                id: None,
                draws: draws(things.len()),
                more: Map::new(),
                pick: None,
                picked: None,
                change: None,
                open: None,
                menu: Vec::new(),
                stands: None,
                order: None,
                total: None,
            },
            things: Rc::new(things),
            rest: Rc::new(rest),
        }
    }

    /// With an id of their own.
    #[must_use]
    pub fn id(mut self, id: impl Into<String>) -> Self {
        self.list.id = Some(id.into());
        self
    }

    /// As large as this: "small", "medium", "large".
    #[must_use]
    pub fn size(self, size: &str) -> Self {
        self.more("size", size)
    }

    /// With something else that Glint reads of tiles or of a table.
    #[must_use]
    pub fn more(mut self, key: &str, value: impl Into<Json>) -> Self {
        self.list.more.insert(key.to_owned(), value.into());
        self
    }

    /// Each of the tiles, with what it stands for. A table has none.
    fn each_tile(&mut self, mut does: impl FnMut(&mut Tile, &T)) {
        if let Draws::Tiles(tiles) = &mut self.list.draws {
            for (tile, thing) in tiles.iter_mut().zip(self.things.iter()) {
                does(tile, thing);
            }
        }
    }

    /// With the picture that `picture` gives for each tile.
    #[must_use]
    pub fn picture<S: Into<Seen>>(mut self, picture: impl Fn(&T) -> S) -> Self {
        self.each_tile(|tile, thing| tile.picture = Some(picture(thing).into()));
        self
    }

    /// With the title that `title` gives for each tile.
    #[must_use]
    pub fn title(mut self, title: impl Fn(&T) -> String) -> Self {
        self.each_tile(|tile, thing| tile.title = Some(title(thing)));
        self
    }

    /// With a line below the title, which `detail` gives for each tile.
    #[must_use]
    pub fn detail(mut self, detail: impl Fn(&T) -> String) -> Self {
        self.each_tile(|tile, thing| tile.detail = Some(detail(thing)));
        self
    }

    /// With a column of the table that is called `title`, in which each row has what `value` gives.
    #[must_use]
    pub fn column<C: Into<Cell>>(self, title: impl Into<String>, value: impl Fn(&T) -> C) -> Self {
        self.with_column(title.into(), None, value)
    }

    /// The same, and all in it is of one `kind`: "number", "size", "date", "code".
    #[must_use]
    pub fn column_of<C: Into<Cell>>(
        self,
        kind: &'static str,
        title: impl Into<String>,
        value: impl Fn(&T) -> C,
    ) -> Self {
        self.with_column(title.into(), Some(kind), value)
    }

    /// The same as [`Self::column`], but only when a row has something in it.
    #[must_use]
    pub fn column_if_any<C: Into<Cell>>(self, title: impl Into<String>, value: impl Fn(&T) -> C) -> Self {
        let cells: Vec<Cell> = self.things.iter().map(|thing| value(thing).into()).collect();
        // An empty text is nothing to see either.
        let is_used = cells.iter().any(|cell| !cell.is_empty() && *cell != Cell::from(""));
        if is_used {
            self.with_cells(title.into(), None, cells)
        } else {
            self
        }
    }

    fn with_column<C: Into<Cell>>(self, title: String, kind: Option<&'static str>, value: impl Fn(&T) -> C) -> Self {
        let things = Rc::clone(&self.things);
        self.with_cells(title, kind, things.iter().map(|thing| value(thing).into()))
    }

    fn with_cells(mut self, title: String, kind: Option<&'static str>, cells: impl IntoIterator<Item = Cell>) -> Self {
        if let Draws::Table { heads, rows, .. } = &mut self.list.draws {
            heads.push(Head { title, kind });
            for (row, cell) in rows.iter_mut().zip(cells) {
                row.push(cell);
            }
        }
        self
    }

    /// The rows of the table are under what `group` says of them: a head stands wherever that is another one than before.
    #[must_use]
    pub fn group(mut self, group: impl Fn(&T) -> String) -> Self {
        if let Draws::Table { groups, .. } = &mut self.list.draws {
            let mut heads: Vec<(usize, String)> = Vec::new();
            for (number, thing) in self.things.iter().enumerate() {
                let head = group(thing);
                if heads.last().is_none_or(|(_, last)| *last != head) {
                    heads.push((number, head));
                }
            }
            *groups = Some(heads);
        }
        self
    }

    /// There are so many in all, of which these are some.
    #[must_use]
    pub fn total(mut self, total: usize) -> Self {
        self.list.total = Some(total);
        self
    }

    /// Each stands for the file or the folder that `stands` gives: Glint draws its sign, drags it, and has its own menu for
    /// it.
    #[must_use]
    pub fn stands(mut self, stands: impl Fn(&T) -> Option<Stands>) -> Self {
        self.list.stands = Some(self.things.iter().map(stands).collect());
        self
    }

    /// One of them can be ticked, or any.
    #[must_use]
    pub fn pick(mut self, pick: Pick) -> Self {
        self.list.pick = Some(pick);
        self
    }

    /// Those are ticked of which `is_picked` says so.
    #[must_use]
    pub fn picked(mut self, is_picked: impl Fn(&T) -> bool) -> Self {
        let numbers = self.things.iter().enumerate().filter(|(_, thing)| is_picked(thing));
        self.list.picked = Some(numbers.map(|(number, _)| number).collect());
        self
    }

    /// Calls `change` with those that are ticked, when the person has ticked others.
    #[must_use]
    pub fn on_change<F>(mut self, change: impl Fn(Vec<T>) -> F + 'static) -> Self
    where
        F: Future<Output = Done> + 'static,
    {
        let things = Rc::clone(&self.things);
        self.list.change = Some(Rc::new(move |numbers: Vec<usize>| {
            let picked = numbers.iter().filter_map(|number| things.get(*number).cloned());
            Box::pin(change(picked.collect()))
        }));
        self
    }

    /// Calls `open` with the one that the person opens.
    #[must_use]
    pub fn on_open<F>(mut self, open: impl Fn(T) -> F + 'static) -> Self
    where
        F: Future<Output = Done> + 'static,
    {
        let things = Rc::clone(&self.things);
        self.list.open = Some(Rc::new(move |number: usize| match things.get(number) {
            Some(thing) => Box::pin(open(thing.clone())),
            None => Box::pin(async { Ok(()) }),
        }));
        self
    }

    /// With an entry in the menu of each for which `when` says so, which calls `press` with that one.
    #[must_use]
    pub fn entry<F>(
        mut self,
        label: impl Into<String>,
        icon: Option<&str>,
        when: impl Fn(&T) -> bool,
        press: impl Fn(T) -> F + 'static,
    ) -> Self
    where
        F: Future<Output = Done> + 'static,
    {
        let things = Rc::clone(&self.things);
        let without = self.things.iter().enumerate().filter(|(_, thing)| !when(thing));
        self.list.menu.push(Entry {
            label: label.into(),
            icon: icon.map(str::to_owned),
            is_danger: false,
            without: without.map(|(number, _)| number).collect(),
            press: Rc::new(move |number: usize| match things.get(number) {
                Some(thing) => Box::pin(press(thing.clone())),
                None => Box::pin(async { Ok(()) }),
            }),
        });
        self
    }

    /// The last entry of the menu takes something away for good.
    #[must_use]
    pub fn danger(mut self) -> Self {
        if let Some(entry) = self.list.menu.last_mut() {
            entry.is_danger = true;
        }
        self
    }

    /// The person can put the tiles in another order, and `order` is called with all of them in that one.
    #[must_use]
    pub fn on_order<F>(mut self, order: impl Fn(Vec<T>) -> F + 'static) -> Self
    where
        F: Future<Output = Done> + 'static,
    {
        let (things, rest) = (Rc::clone(&self.things), Rc::clone(&self.rest));
        self.list.order = Some(Rc::new(move |places: Vec<usize>| {
            let moved = places.iter().filter_map(|place| things.get(*place).cloned());
            Box::pin(order(moved.chain(rest.iter().cloned()).collect()))
        }));
        self
    }
}

impl<T> From<ListOf<T>> for Block {
    fn from(list: ListOf<T>) -> Self {
        let ListOf { things, rest, mut list } = list;
        if list.total.is_none() && !rest.is_empty() {
            list.total = Some(things.len() + rest.len());
        }
        Self::List(Box::new(list))
    }
}

/// A place in a picture that the person can move.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Handle {
    /// How far it is from the left, from 0 to 1.
    pub across: f64,
    /// And from the top.
    pub down: f64,
    /// What it is called.
    pub label: Option<String>,
    /// Its color.
    pub color: Option<String>,
    /// How far the arrow keys move it.
    pub step: Option<f64>,
}

/// A picture on a page, and what is called when the person moves something in it.
#[derive(Clone)]
pub struct Pictured {
    id: Option<String>,
    picture: Rc<dyn Fn(bool) -> Seen>,
    alt: String,
    handles: Vec<Handle>,
    drag: Option<With<(f64, f64)>>,
    pan: Option<With<(f64, f64)>>,
    zoom: Option<With<(f64, f64, f64)>>,
    moved: Option<With<(usize, f64, f64)>>,
    draw: Option<With<Drawn>>,
}

/// A part of a line that the person draws in a picture.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Drawn {
    /// The places that the pointer was at, each from the left and from the top, from 0 to 1.
    pub line: Vec<(f64, f64)>,
    /// Whether a line begins with them.
    pub begins: bool,
    /// Whether it ends with them.
    pub ends: bool,
}

impl Pictured {
    /// With an id of its own.
    #[must_use]
    pub fn id(mut self, id: impl Into<String>) -> Self {
        self.id = Some(id.into());
        self
    }

    /// Calls `drag` with how far the person has dragged it: to the right by so much of its width, and down.
    #[must_use]
    pub fn on_drag<F>(mut self, drag: impl Fn(f64, f64) -> F + 'static) -> Self
    where
        F: Future<Output = Done> + 'static,
    {
        self.drag = Some(Rc::new(move |(across, down)| Box::pin(drag(across, down))));
        self
    }

    /// Calls `pan` with how far the person has dragged it with the other button: to the right by so much of its width, and
    /// down.
    #[must_use]
    pub fn on_pan<F>(mut self, pan: impl Fn(f64, f64) -> F + 'static) -> Self
    where
        F: Future<Output = Done> + 'static,
    {
        self.pan = Some(Rc::new(move |(across, down)| Box::pin(pan(across, down))));
        self
    }

    /// Calls `zoom` with how many times as large the person wants it, and where the pointer is meanwhile: so much of its
    /// width from the left, and of its height from the top.
    #[must_use]
    pub fn on_zoom<F>(mut self, zoom: impl Fn(f64, f64, f64) -> F + 'static) -> Self
    where
        F: Future<Output = Done> + 'static,
    {
        self.zoom = Some(Rc::new(move |(times, across, down)| {
            Box::pin(zoom(times, across, down))
        }));
        self
    }

    /// With `handles`, and `moved` is called with the number of the one that the person has moved, and where it is.
    #[must_use]
    pub fn handles<F>(mut self, handles: Vec<Handle>, moved: impl Fn(usize, f64, f64) -> F + 'static) -> Self
    where
        F: Future<Output = Done> + 'static,
    {
        self.handles = handles;
        self.moved = Some(Rc::new(move |(handle, across, down)| {
            Box::pin(moved(handle, across, down))
        }));
        self
    }

    /// Calls `draw` with each part of a line that the person draws in it.
    #[must_use]
    pub fn on_draw<F>(mut self, draw: impl Fn(Drawn) -> F + 'static) -> Self
    where
        F: Future<Output = Done> + 'static,
    {
        self.draw = Some(Rc::new(move |drawn| Box::pin(draw(drawn))));
        self
    }
}

impl From<Pictured> for Block {
    fn from(picture: Pictured) -> Self {
        Self::Picture(picture)
    }
}

/// A handle on the wheel of colors.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct WheelHandle {
    /// How far it is from the left of the wheel, from 0 to 1. Its color is the wheel's at that place.
    pub across: f64,
    /// And from its top.
    pub down: f64,
    /// How light its color is, from 0.05 to 0.97.
    pub light: f64,
    /// What it is for.
    pub label: String,
    /// The colors of the look that are this color as soon as it moves, by their names in a theme.
    pub sets: Vec<String>,
}

/// The wheel that the colors of a look are chosen on, which Glint draws and moves itself, and what is called when
/// the person has moved something on it. A handle follows their hand at once, and so do the colors of the look that
/// it sets: what is called hears of it afterwards, and the page that is drawn then says where the handles are.
#[derive(Clone)]
pub struct Wheeled {
    id: Option<String>,
    handles: Vec<WheelHandle>,
    turns: Vec<f64>,
    is_together: bool,
    held: Option<usize>,
    moved: Option<With<(usize, f64, f64)>>,
    relit: Option<With<f64>>,
}

impl Wheeled {
    /// One with these `handles`, each of which moves by itself.
    #[must_use]
    pub fn new(handles: Vec<WheelHandle>) -> Self {
        Self {
            id: None,
            handles,
            turns: Vec::new(),
            is_together: false,
            held: None,
            moved: None,
            relit: None,
        }
    }

    /// With an id of its own.
    #[must_use]
    pub fn id(mut self, id: impl Into<String>) -> Self {
        self.id = Some(id.into());
        self
    }

    /// The handles turn with the one that is dragged: `turns` says how far each is from the first, in degrees round
    /// the wheel. All of them turn as one, each as far from the others as it is, where they are `together`.
    #[must_use]
    pub fn turns(mut self, turns: Vec<f64>, together: bool) -> Self {
        self.turns = turns;
        self.is_together = together;
        self
    }

    /// The slider is for the handle of this number. Without it that is the one that the person moved last.
    #[must_use]
    pub fn held(mut self, handle: usize) -> Self {
        self.held = Some(handle);
        self
    }

    /// Calls `moved` with the number of the handle that the person has moved, and where it is now.
    #[must_use]
    pub fn on_move<F>(mut self, moved: impl Fn(usize, f64, f64) -> F + 'static) -> Self
    where
        F: Future<Output = Done> + 'static,
    {
        self.moved = Some(Rc::new(move |(handle, across, down)| {
            Box::pin(moved(handle, across, down))
        }));
        self
    }

    /// Calls `relit` with how light the handle is now that was moved last, from 0 to 1.
    #[must_use]
    pub fn on_relight<F>(mut self, relit: impl Fn(f64) -> F + 'static) -> Self
    where
        F: Future<Output = Done> + 'static,
    {
        self.relit = Some(Rc::new(move |light| Box::pin(relit(light))));
        self
    }
}

impl From<Wheeled> for Block {
    fn from(wheel: Wheeled) -> Self {
        Self::Wheel(wheel)
    }
}
