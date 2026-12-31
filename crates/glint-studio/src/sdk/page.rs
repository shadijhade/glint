//! What the studio shows. A page is a list of blocks, and [`ui`] makes them: a text, buttons, fields, tiles, a picture.
//! Glint draws them, and calls the functions in them when the person does something there. [`Shown`] is a page as it
//! was shown once: what Glint reads of it (`glint_model::plugins::page`), and what Glint can call there.

use super::fault::{Done, Fault};
use super::picture::Seen;
use super::talk::Going;
use serde_json::{Map, Value as Json, json};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::future::Future;
use std::rc::Rc;

/// The most tiles that are shown.
const MOST_TILES: usize = 2_000;

/// The most that Glint takes of what else there is on a page: `glint_model::plugins::page` has the same.
const MOST_BLOCKS: usize = 200;
const MOST_TEXT: usize = 256 << 10;
const MOST_BESIDE: usize = 3;
const MOST_FIELDS: usize = 100;
const MOST_CHOICES: usize = 1_000;
const MOST_TABS: usize = 12;
const MOST_HANDLES: usize = 50;
const MOST_ON_WHEEL: usize = 8;
const MOST_ENTRIES: usize = 20;
const MOST_CODE: usize = 64 << 10;

/// What Glint presses when the person has filled in or ticked something: then all fields and lists are looked at.
const CHANGE: &str = "change";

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
    pub items: Vec<Json>,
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
    /// Tiles: small pictures with a title.
    Tiles(Tiles),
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
    press: Option<Rc<dyn Fn() -> Going<Done>>>,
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
    press: With<Vec<Json>>,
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

/// Tiles, whatever they stand for.
#[derive(Clone)]
pub struct Tiles {
    id: Option<String>,
    /// What stands above them, where they are the rows of a table: [`ui::table`].
    heading: Option<String>,
    each: Vec<Tile>,
    more: Map<String, Json>,
    pick: Option<Pick>,
    picked: Option<Vec<usize>>,
    change: Option<With<Vec<usize>>>,
    open: Option<With<usize>>,
    menu: Vec<Entry>,
    order: Option<With<Vec<usize>>>,
    total: Option<usize>,
}

/// Tiles that stand for `T`s: [`ui::tiles`] begins them, and what is said of them here makes them.
pub struct TilesOf<T> {
    things: Rc<Vec<T>>,
    /// How many things there were before those that are shown were taken.
    all: usize,
    tiles: Tiles,
}

impl<T: Clone + 'static> TilesOf<T> {
    /// With an id of their own.
    #[must_use]
    pub fn id(mut self, id: impl Into<String>) -> Self {
        self.tiles.id = Some(id.into());
        self
    }

    /// As large as this: "small", "medium", "large".
    #[must_use]
    pub fn size(self, size: &str) -> Self {
        self.more("size", size)
    }

    /// With something else that Glint reads of tiles.
    #[must_use]
    pub fn more(mut self, key: &str, value: impl Into<Json>) -> Self {
        self.tiles.more.insert(key.to_owned(), value.into());
        self
    }

    /// With the picture that `picture` gives for each.
    #[must_use]
    pub fn picture(mut self, picture: impl Fn(&T) -> Seen) -> Self {
        for (tile, thing) in self.tiles.each.iter_mut().zip(self.things.iter()) {
            tile.picture = Some(picture(thing));
        }
        self
    }

    /// With the title that `title` gives for each.
    #[must_use]
    pub fn title(mut self, title: impl Fn(&T) -> String) -> Self {
        for (tile, thing) in self.tiles.each.iter_mut().zip(self.things.iter()) {
            tile.title = Some(title(thing));
        }
        self
    }

    /// With a line below the title, which `detail` gives for each.
    #[must_use]
    pub fn detail(mut self, detail: impl Fn(&T) -> String) -> Self {
        for (tile, thing) in self.tiles.each.iter_mut().zip(self.things.iter()) {
            tile.detail = Some(detail(thing));
        }
        self
    }

    /// One of them can be ticked, or any.
    #[must_use]
    pub fn pick(mut self, pick: Pick) -> Self {
        self.tiles.pick = Some(pick);
        self
    }

    /// Those are ticked of which `is_picked` says so.
    #[must_use]
    pub fn picked(mut self, is_picked: impl Fn(&T) -> bool) -> Self {
        let numbers = self.things.iter().enumerate().filter(|(_, thing)| is_picked(thing));
        self.tiles.picked = Some(numbers.map(|(number, _)| number).collect());
        self
    }

    /// Calls `change` with those that are ticked, when the person has ticked others.
    #[must_use]
    pub fn on_change<F>(mut self, change: impl Fn(Vec<T>) -> F + 'static) -> Self
    where
        F: Future<Output = Done> + 'static,
    {
        let things = Rc::clone(&self.things);
        self.tiles.change = Some(Rc::new(move |numbers: Vec<usize>| {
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
        self.tiles.open = Some(Rc::new(move |number: usize| match things.get(number) {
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
        self.tiles.menu.push(Entry {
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
        if let Some(entry) = self.tiles.menu.last_mut() {
            entry.is_danger = true;
        }
        self
    }

    /// The person can put them in another order, and `order` is called with all of them in that one.
    #[must_use]
    pub fn on_order<F>(mut self, order: impl Fn(Vec<T>) -> F + 'static) -> Self
    where
        F: Future<Output = Done> + 'static,
    {
        let things = Rc::clone(&self.things);
        self.tiles.order = Some(Rc::new(move |places: Vec<usize>| {
            let moved = places.iter().filter_map(|place| things.get(*place).cloned());
            Box::pin(order(moved.collect()))
        }));
        self
    }
}

impl<T> From<TilesOf<T>> for Block {
    fn from(tiles: TilesOf<T>) -> Self {
        let TilesOf { things, all, mut tiles } = tiles;
        tiles.total = (all > things.len()).then_some(all);
        Self::Tiles(tiles)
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

/// Makes the blocks of a page.
pub mod ui {
    use super::{
        Block, Button, Done, Dropped, Field, Future, Json, Leaf, MOST_CODE, MOST_TILES, Map, Pictured, Rc, Seen, Tabs,
        Tile, Tiles, TilesOf, json,
    };

    /// A page that is called `title`, with these `blocks`.
    #[must_use]
    pub fn page(title: impl Into<String>, blocks: Vec<Block>) -> Leaf {
        Leaf {
            title: Some(title.into()),
            blocks,
        }
    }

    /// A text in Markdown.
    #[must_use]
    pub fn text(text: impl Into<String>) -> Block {
        Block::Text(text.into())
    }

    /// The Markdown text that shows `text`, whatever signs are in it.
    #[must_use]
    pub fn as_is(text: &str) -> String {
        let mut written = String::with_capacity(text.len());
        for sign in text.chars() {
            if sign.is_ascii_punctuation() {
                written.push('\\');
            }
            written.push(sign);
        }
        written
    }

    /// A text that is shown as it is, line by line.
    #[must_use]
    pub fn plain(text: &str) -> Block {
        let lines: Vec<String> = text.lines().map(as_is).collect();
        Block::Text(lines.join("  \n"))
    }

    /// A text as code: as many backticks stand around it as none of its lines has.
    #[must_use]
    pub fn code(text: &str, language: &str) -> Block {
        let cut = if text.len() > MOST_CODE {
            let mut end = MOST_CODE;
            while !text.is_char_boundary(end) {
                end -= 1;
            }
            let (whole, _) = text.split_at(end);
            let (lines, _) = whole.rsplit_once('\n').unwrap_or((whole, ""));
            format!("{lines}\n…")
        } else {
            text.to_owned()
        };
        let mut longest = 2;
        let mut run = 0;
        for sign in cut.chars() {
            run = if sign == '`' { run + 1 } else { 0 };
            longest = longest.max(run);
        }
        let fence = "`".repeat(longest + 1);
        let cut = cut.strip_suffix('\n').unwrap_or(&cut);
        let cut = cut.strip_suffix('\r').unwrap_or(cut);
        Block::Text(format!("{fence}{language}\n{cut}\n{fence}"))
    }

    /// A note.
    #[must_use]
    pub fn note(note: impl Into<String>) -> Block {
        Block::Note {
            note: note.into(),
            tone: None,
        }
    }

    /// A note in a tone: "info", "good", "warn" or "bad".
    #[must_use]
    pub fn note_in(note: impl Into<String>, tone: &str) -> Block {
        Block::Note {
            note: note.into(),
            tone: Some(tone.to_owned()),
        }
    }

    /// What is under way, of which nobody knows how far it is.
    #[must_use]
    pub fn progress(text: impl Into<String>) -> Block {
        Block::Other(json!({ "progress": { "text": text.into() } }))
    }

    /// A button that calls `press`.
    #[must_use]
    pub fn button<F>(label: impl Into<String>, press: impl Fn() -> F + 'static) -> Button
    where
        F: Future<Output = Done> + 'static,
    {
        Button {
            label: label.into(),
            press: Some(Rc::new(move || Box::pin(press()))),
            more: Map::new(),
        }
    }

    /// A box for a line of text.
    #[must_use]
    pub fn input(label: impl Into<String>, value: impl Into<String>) -> Field {
        Field::new("text", label, Json::String(value.into()))
    }

    /// A box for a number. `None` is an empty one.
    #[must_use]
    pub fn number(label: impl Into<String>, value: Option<f64>) -> Field {
        Field::new("number", label, value.map_or(Json::Null, |value| json!(value)))
    }

    /// A slider, from 0 to 100 unless it says something else.
    #[must_use]
    pub fn slider(label: impl Into<String>, value: f64) -> Field {
        Field::new("slider", label, json!(value)).min(0.0).max(100.0)
    }

    /// A choice among `of`, each a value with what it is called.
    #[must_use]
    pub fn choice(label: impl Into<String>, value: &str, of: Vec<(String, String)>) -> Field {
        let mut field = Field::new("choice", label, json!(value));
        field.of = Some(
            of.into_iter()
                .map(|(value, label)| (Json::String(value), label))
                .collect(),
        );
        field
    }

    /// A switch.
    #[must_use]
    pub fn switch(label: impl Into<String>, value: bool) -> Field {
        Field::new("switch", label, json!(value))
    }

    /// A color: "#1d4ed8".
    #[must_use]
    pub fn color(label: impl Into<String>, value: impl Into<String>) -> Field {
        Field::new("color", label, Json::String(value.into()))
    }

    /// Tiles, one for each of `things`. What they show is said of what this gives.
    #[must_use]
    pub fn tiles<T: Clone + 'static>(things: Vec<T>) -> TilesOf<T> {
        let all = things.len();
        let mut things = things;
        things.truncate(MOST_TILES);
        let each = things.iter().map(|_| Tile {
            picture: None,
            title: None,
            detail: None,
        });
        TilesOf {
            tiles: Tiles {
                id: None,
                heading: None,
                each: each.collect(),
                more: Map::new(),
                pick: None,
                picked: None,
                change: None,
                open: None,
                menu: Vec::new(),
                order: None,
                total: None,
            },
            things: Rc::new(things),
            all,
        }
    }

    /// A table with one column, called `heading`. Its rows are what `value` says of each of `things`, and can be ticked
    /// as tiles are.
    #[must_use]
    pub fn table<T: Clone + 'static>(
        heading: impl Into<String>,
        things: Vec<T>,
        value: impl Fn(&T) -> String,
    ) -> TilesOf<T> {
        let mut table = tiles(things).title(value);
        table.tiles.heading = Some(heading.into());
        table
    }

    /// A picture. `alt` says what it shows, for who can't see it.
    #[must_use]
    pub fn picture(picture: impl Into<Seen>, alt: impl Into<String>) -> Pictured {
        let picture = picture.into();
        picture_as(move |_| picture.clone(), alt)
    }

    /// A picture that `picture` makes: it is told whether the person is moving something in it, which lets it be
    /// drawn with less care.
    #[must_use]
    pub fn picture_as(picture: impl Fn(bool) -> Seen + 'static, alt: impl Into<String>) -> Pictured {
        Pictured {
            id: None,
            picture: Rc::new(picture),
            alt: alt.into(),
            handles: Vec::new(),
            drag: None,
            moved: None,
            draw: None,
        }
    }

    /// Two pictures with a line between them that the person moves.
    #[must_use]
    pub fn compare(before: impl Into<Seen>, after: impl Into<Seen>, alt: impl Into<String>) -> Block {
        Block::Compare {
            before: before.into(),
            after: after.into(),
            alt: alt.into(),
        }
    }

    /// Blocks side by side.
    #[must_use]
    pub fn columns(columns: Vec<Vec<Block>>) -> Block {
        Block::Columns(columns)
    }

    /// Tabs, each a label and a sign, of which the one with the number `open` is open. `change` is called with the
    /// number of the one that the person opens.
    #[must_use]
    pub fn tabs<F>(open: usize, each: Vec<(String, Option<String>)>, change: impl Fn(usize) -> F + 'static) -> Block
    where
        F: Future<Output = Done> + 'static,
    {
        Block::Tabs(Tabs {
            open,
            each,
            change: Rc::new(move |number| Box::pin(change(number))),
        })
    }

    /// Calls `press` with the files that are dropped on the page, each as Glint says it: `sdk::files::Item::read`.
    #[must_use]
    pub fn dropped<F>(label: impl Into<String>, press: impl Fn(Vec<Json>) -> F + 'static) -> Dropped
    where
        F: Future<Output = Done> + 'static,
    {
        Dropped {
            label: label.into(),
            types: None,
            press: Rc::new(move |items| Box::pin(press(items))),
        }
    }

    /// Calls `changed` when the look of the window has changed.
    #[must_use]
    pub fn changed<F>(changed: impl Fn() -> F + 'static) -> Block
    where
        F: Future<Output = Done> + 'static,
    {
        Block::Changed(Rc::new(move || Box::pin(changed())))
    }
}

/// What a page says of a field.
pub struct Said {
    /// What is in it, as Glint tells it.
    pub says: Json,
    /// What is called for a change of it.
    pub change: Option<With<Json>>,
}

/// What a page says of its tiles.
pub struct Listed {
    /// How each tile is written, as a text: those that look the same have the same.
    looks: Vec<String>,
    /// Which of them the page says are ticked.
    pub says: Option<Vec<usize>>,
    /// Whether only one can be.
    pub is_one: bool,
    /// What is called when others are ticked.
    pub change: Option<With<Vec<usize>>>,
}

/// A page as it was shown once: what Glint draws of it, and what Glint can call there.
pub struct Shown {
    /// What Glint reads. `None` once something newer is shown.
    pub json: Option<Json>,
    /// The bytes of its pictures. In `json` each has its part of them.
    pub pictures: Vec<u8>,
    /// What its buttons, tiles and pictures call, by the names that Glint has for that.
    pub functions: HashMap<String, Does>,
    /// Its fields, by their ids.
    pub fields: BTreeMap<String, Said>,
    /// Its tiles, by their ids.
    pub lists: BTreeMap<String, Listed>,
    /// The ids of its blocks and the names of its functions.
    names: HashSet<String>,
    text_length: usize,
    count: usize,
    is_beside: bool,
    is_moving: bool,
}

impl Shown {
    /// What `view` makes, as it is shown now. `is_moving` says whether the person is moving what is in a picture.
    ///
    /// # Errors
    ///
    /// When there is more on it than a page can have, or two things with one id.
    pub fn of(view: &View, is_moving: bool) -> Done<Self> {
        let mut shown = Self {
            json: None,
            pictures: Vec::new(),
            functions: HashMap::new(),
            fields: BTreeMap::new(),
            lists: BTreeMap::new(),
            names: HashSet::new(),
            text_length: 0,
            count: 0,
            is_beside: false,
            is_moving,
        };
        let Leaf { title, blocks } = view();
        let blocks = shown.blocks(blocks)?;
        let mut page = Map::new();
        put(&mut page, "title", title);
        page.insert("blocks".into(), Json::Array(blocks));
        shown.json = Some(Json::Object(page));
        Ok(shown)
    }

    /// Something newer is shown now. What the person did before they saw that is still to be told.
    pub fn ages(&mut self) {
        self.json = None;
        self.pictures = Vec::new();
    }

    /// Whether nobody can tell it from `other`.
    #[must_use]
    pub fn is_like(&self, other: &Self) -> bool {
        self.json.is_some() && self.json == other.json && self.pictures == other.pictures
    }

    /// The rows of the list `id` that have these `numbers`, as a text. It is the same for as long as they look the
    /// same.
    #[must_use]
    pub fn looks_of(&self, id: &str, numbers: Option<&[usize]>) -> String {
        let (Some(list), Some(numbers)) = (self.lists.get(id), numbers) else {
            return String::new();
        };
        // Those that look the same are told apart by their order.
        let mut alike: HashMap<&str, usize> = HashMap::new();
        let mut looks = Vec::new();
        for (number, look) in list.looks.iter().enumerate() {
            let before = alike.entry(look).or_default();
            if numbers.contains(&number) {
                looks.push(format!("{look} {before}"));
            }
            *before += 1;
        }
        looks.sort();
        looks.join("\n")
    }

    /// The blocks in `list`. There can be lists in it too, and nothing for what isn't there just now.
    fn blocks(&mut self, list: Vec<Block>) -> Done<Vec<Json>> {
        let mut flat = Vec::new();
        flatten(list, &mut flat);
        let mut blocks: Vec<Json> = Vec::new();
        // Fields one after another are one form, and buttons one line.
        let mut gathers = "";
        for block in flat {
            let one = match &block {
                Block::Field(_) => "form",
                Block::Button(_) => "buttons",
                _ => "",
            };
            if !one.is_empty() && one != gathers {
                let id = self.name(one, None)?;
                blocks.push(json!({ "id": id, one: [] }));
            }
            gathers = one;
            match block {
                Block::Field(field) => {
                    let field = self.field(field)?;
                    if let Some(form) = gathered(&mut blocks, "form") {
                        form.push(field);
                        check_count(form.len(), MOST_FIELDS, "fields one after another")?;
                    }
                }
                Block::Button(button) => {
                    let button = self.button(button)?;
                    if let Some(buttons) = gathered(&mut blocks, "buttons") {
                        buttons.push(button);
                    }
                }
                other => blocks.extend(self.block(other)?),
            }
        }
        self.count += blocks.len();
        check_count(self.count, MOST_BLOCKS, "blocks on a page")?;
        Ok(blocks)
    }

    /// The `block` as Glint reads it, unless there is nothing in it.
    fn block(&mut self, block: Block) -> Done<Option<Json>> {
        Ok(Some(match block {
            Block::Nothing | Block::Many(_) | Block::Field(_) | Block::Button(_) => return Ok(None),
            Block::Text(text) => {
                self.text_length += text.len();
                check_count(self.text_length, MOST_TEXT, "bytes of text on a page")?;
                json!({ "id": self.name("text", None)?, "text": text })
            }
            Block::Note { note, tone } => {
                let mut written = Map::new();
                written.insert("note".into(), json!(note));
                put(&mut written, "tone", tone);
                written.insert("id".into(), json!(self.name("note", None)?));
                Json::Object(written)
            }
            Block::Tiles(tiles) => {
                let kind = if tiles.heading.is_some() { "table" } else { "tiles" };
                let id = self.name(kind, tiles.id.clone())?;
                let tiles = self.tiles(tiles, &id)?;
                json!({ "id": id, kind: tiles })
            }
            Block::Picture(picture) => {
                let id = self.name("picture", picture.id.clone())?;
                let picture = self.pictured(picture, &id)?;
                json!({ "id": id, "picture": picture })
            }
            Block::Compare { before, after, alt } => {
                let id = self.name("compare", None)?;
                let both = [self.picture(&before), self.picture(&after)];
                json!({ "id": id, "compare": both, "alt": alt })
            }
            Block::Columns(columns) => {
                check_count(columns.len(), MOST_BESIDE, "columns side by side")?;
                if self.is_beside {
                    return Err(Fault::broken("Columns can't be in others"));
                }
                let id = self.name("columns", None)?;
                self.is_beside = true;
                let mut written = Vec::new();
                for column in columns {
                    let blocks = self.blocks(column)?;
                    if !blocks.is_empty() {
                        written.push(Json::Array(blocks));
                    }
                }
                self.is_beside = false;
                if written.is_empty() {
                    return Ok(None);
                }
                json!({ "id": id, "columns": written })
            }
            Block::Tabs(tabs) => {
                let id = self.name("tabs", None)?;
                let tabs = self.tabbed(tabs, &id)?;
                json!({ "id": id, "tabs": tabs })
            }
            Block::Dropped(dropped) => {
                let id = self.name("dropped", None)?;
                let Dropped { label, types, press } = dropped;
                let mut written = Map::new();
                written.insert("label".into(), json!(label));
                put(&mut written, "types", types);
                let press = self.function(id.clone(), move |pressed: Pressed| press(pressed.items));
                written.insert("press".into(), json!(press));
                json!({ "id": id, "dropped": written })
            }
            Block::Wheel(wheel) => {
                let id = self.name("surface", wheel.id.clone())?;
                let wheel = self.wheeled(wheel, &id)?;
                json!({ "id": id, "surface": wheel })
            }
            Block::Changed(changed) => {
                let id = self.name("changed", None)?;
                let changed = self.function(id.clone(), move |_| changed());
                json!({ "id": id, "changed": changed })
            }
            Block::Other(mut block) => {
                let Some(written) = block.as_object_mut() else {
                    return Err(Fault::broken(format!("This is no block of a page: {block}")));
                };
                let own = written.get("id").and_then(Json::as_str).map(str::to_owned);
                let kind = written.keys().find(|key| *key != "id").cloned().unwrap_or_default();
                let id = self.name(&kind, own)?;
                written.insert("id".into(), json!(id));
                block
            }
        }))
    }

    fn tiles(&mut self, tiles: Tiles, id: &str) -> Done<Json> {
        let Tiles {
            heading,
            each,
            more,
            pick,
            picked,
            change,
            open,
            menu,
            order,
            total,
            ..
        } = tiles;
        let is_table = heading.is_some();
        let each: Vec<Json> = each
            .into_iter()
            .map(|tile| {
                if is_table {
                    return json!([tile.title]);
                }
                let mut written = Map::new();
                put(
                    &mut written,
                    "picture",
                    tile.picture.map(|picture| self.picture(&picture)),
                );
                put(&mut written, "title", tile.title);
                put(&mut written, "detail", tile.detail);
                Json::Object(written)
            })
            .collect();
        let mut written = more;
        put(
            &mut written,
            "pick",
            pick.map(|pick| if pick == Pick::One { "one" } else { "many" }),
        );
        put(&mut written, "picked", picked.clone());
        if change.is_some() {
            written.insert("change".into(), json!(CHANGE));
        }
        if let Some(open) = open {
            let open = self.function(format!("open {id}"), move |pressed: Pressed| match pressed.row {
                Some(row) => open(row),
                None => Box::pin(async { Ok(()) }),
            });
            written.insert("open".into(), json!(open));
        }
        let entries = self.menu(menu, id)?;
        if !entries.is_empty() {
            written.insert("menu".into(), Json::Array(entries));
        }
        self.lists.insert(
            id.to_owned(),
            Listed {
                looks: each.iter().map(Json::to_string).collect(),
                says: picked,
                is_one: pick == Some(Pick::One),
                change,
            },
        );
        if let Some(heading) = heading {
            written.insert("columns".into(), json!([{ "title": heading }]));
            written.insert("rows".into(), Json::Array(each));
        } else {
            written.insert("each".into(), Json::Array(each));
        }
        if let Some(order) = order {
            let order = self.function(format!("order {id}"), move |pressed: Pressed| {
                order(pressed.order.unwrap_or_default())
            });
            written.insert("order".into(), json!(order));
        }
        put(&mut written, "total", total);
        Ok(Json::Object(written))
    }

    /// The `menu` of the rows of the list `id`.
    fn menu(&mut self, menu: Vec<Entry>, id: &str) -> Done<Vec<Json>> {
        check_count(menu.len(), MOST_ENTRIES, "entries of a menu")?;
        let mut entries = Vec::new();
        for (number, entry) in menu.into_iter().enumerate() {
            let Entry {
                label,
                icon,
                is_danger,
                press,
                without,
            } = entry;
            let mut one = Map::new();
            one.insert("label".into(), json!(label));
            put(&mut one, "icon", icon);
            if is_danger {
                one.insert("danger".into(), json!(true));
            }
            let press = self.function(format!("menu {number} {id}"), move |pressed: Pressed| {
                match pressed.row {
                    Some(row) => press(row),
                    None => Box::pin(async { Ok(()) }),
                }
            });
            one.insert("press".into(), json!(press));
            if !without.is_empty() {
                one.insert("without".into(), json!(without));
            }
            entries.push(Json::Object(one));
        }
        Ok(entries)
    }

    fn tabbed(&mut self, tabs: Tabs, id: &str) -> Done<Json> {
        let Tabs { open, each, change } = tabs;
        check_count(each.len(), MOST_TABS, "tabs")?;
        if open >= each.len() {
            return Err(Fault::broken(format!(
                "No tab has the number {open}, which is to be open"
            )));
        }
        let written: Vec<Json> = each
            .into_iter()
            .map(|(label, icon)| {
                let mut tab = Map::new();
                tab.insert("label".into(), json!(label));
                put(&mut tab, "icon", icon);
                Json::Object(tab)
            })
            .collect();
        let chosen = self.function(format!("tab {id}"), move |pressed: Pressed| match pressed.row {
            Some(row) => change(row),
            None => Box::pin(async { Ok(()) }),
        });
        Ok(json!({ "open": open, "each": written, "change": chosen }))
    }

    fn wheeled(&mut self, wheel: Wheeled, id: &str) -> Done<Json> {
        let Wheeled {
            handles,
            turns,
            is_together,
            held,
            moved,
            relit,
            ..
        } = wheel;
        check_count(handles.len(), MOST_ON_WHEEL, "handles on a wheel")?;
        let mut written = Map::new();
        written.insert("kind".into(), json!("wheel"));
        let handles = handles.into_iter().map(|handle| {
            json!({
                "across": handle.across,
                "down": handle.down,
                "light": handle.light,
                "label": handle.label,
                "sets": handle.sets,
            })
        });
        written.insert("handles".into(), handles.collect());
        if !turns.is_empty() {
            written.insert("turns".into(), json!(turns));
        }
        if is_together {
            written.insert("together".into(), json!(true));
        }
        put(&mut written, "held", held);
        if let Some(moved) = moved {
            let moved = self.function(format!("move {id}"), move |pressed: Pressed| {
                let by = &pressed.by;
                let handle = by.get("handle").and_then(Json::as_u64).unwrap_or(0);
                moved((
                    usize::try_from(handle).unwrap_or(0),
                    number_in(by, "across"),
                    number_in(by, "down"),
                ))
            });
            written.insert("move".into(), json!(moved));
        }
        if let Some(relit) = relit {
            let relit = self.function(format!("relight {id}"), move |pressed: Pressed| {
                relit(pressed.by.as_f64().unwrap_or(0.0))
            });
            written.insert("relight".into(), json!(relit));
        }
        Ok(Json::Object(written))
    }

    fn pictured(&mut self, pictured: Pictured, id: &str) -> Done<Json> {
        let Pictured {
            picture,
            alt,
            handles,
            drag,
            moved,
            draw,
            ..
        } = pictured;
        check_count(handles.len(), MOST_HANDLES, "handles on a picture")?;
        let Json::Object(mut written) = self.picture(&picture(self.is_moving)) else {
            return Err(Fault::broken("A picture is written as an object"));
        };
        written.insert("alt".into(), json!(alt));
        if let Some(drag) = drag {
            let drag = self.function(format!("drag {id}"), move |pressed: Pressed| {
                drag((number_at(&pressed.by, 0), number_at(&pressed.by, 1)))
            });
            written.insert("drag".into(), json!(drag));
        }
        if !handles.is_empty() {
            let handles = handles.into_iter().map(|handle| {
                let mut one = Map::new();
                one.insert("across".into(), json!(handle.across));
                one.insert("down".into(), json!(handle.down));
                put(&mut one, "label", handle.label);
                put(&mut one, "color", handle.color);
                put(&mut one, "step", handle.step);
                Json::Object(one)
            });
            written.insert("handles".into(), handles.collect());
        }
        if let Some(moved) = moved {
            let moved = self.function(format!("move {id}"), move |pressed: Pressed| {
                let by = &pressed.by;
                let handle = by.get("handle").and_then(Json::as_u64).unwrap_or(0);
                moved((
                    usize::try_from(handle).unwrap_or(0),
                    number_in(by, "across"),
                    number_in(by, "down"),
                ))
            });
            written.insert("move".into(), json!(moved));
        }
        if let Some(draw) = draw {
            let draw = self.function(format!("draw {id}"), move |pressed: Pressed| {
                let by = &pressed.by;
                let line = by
                    .get("line")
                    .and_then(Json::as_array)
                    .map(|line| line.iter().map(|at| (number_at(at, 0), number_at(at, 1))).collect());
                draw(Drawn {
                    line: line.unwrap_or_default(),
                    begins: by.get("begins").and_then(Json::as_bool).unwrap_or(false),
                    ends: by.get("ends").and_then(Json::as_bool).unwrap_or(false),
                })
            });
            written.insert("draw".into(), json!(draw));
        }
        Ok(Json::Object(written))
    }

    fn field(&mut self, field: Field) -> Done<Json> {
        let Field {
            kind,
            id,
            label,
            value,
            of,
            change,
            wrong,
            more,
        } = field;
        let id = match id {
            Some(own) if self.fields.contains_key(&own) => {
                return Err(Fault::broken(format!("Two things on one page have the id \"{own}\"")));
            }
            Some(own) => own,
            None => free_name(&label, |name| self.fields.contains_key(name)),
        };
        if let Some(of) = &of {
            if of.is_empty() {
                return Err(Fault::broken(format!("There is nothing to choose from in \"{label}\"")));
            }
            check_count(of.len(), MOST_CHOICES, "choices")?;
        }
        let says = says_of(kind, &value, &more, of.as_deref())?;
        let mut written = more;
        written.insert("kind".into(), json!(kind));
        written.insert("id".into(), json!(id));
        written.insert("label".into(), json!(label));
        written.insert("value".into(), says.clone());
        if let Some(of) = of {
            let choices = of.into_iter().map(|(value, label)| {
                let value = value.as_str().map_or_else(|| value.to_string(), str::to_owned);
                json!({ "value": value, "label": label })
            });
            written.insert("of".into(), choices.collect());
        }
        put(&mut written, "wrong", wrong);
        if change.is_some() {
            written.insert("change".into(), json!(CHANGE));
        }
        self.fields.insert(id, Said { says, change });
        Ok(Json::Object(written))
    }

    fn button(&mut self, button: Button) -> Done<Json> {
        let Button { label, press, more } = button;
        let mut written = more;
        written.insert("label".into(), json!(label));
        if let Some(press) = press {
            let name = self.name("press", None)?;
            let press = self.function(name, move |_| press());
            written.insert("press".into(), json!(press));
        }
        Ok(Json::Object(written))
    }

    fn picture(&mut self, picture: &Seen) -> Json {
        let pictures = &mut self.pictures;
        picture.written(&mut |data| {
            pictures.extend_from_slice(data);
            (pictures.len() - data.len(), data.len())
        })
    }

    /// Has Glint `call` the function that has this `name`.
    fn function(&mut self, name: String, call: impl Fn(Pressed) -> Going<Done> + 'static) -> String {
        self.functions.insert(name.clone(), Rc::new(call));
        name
    }

    /// A name that nothing else on the page has: the `own` one that the page gave it, or else this `name`.
    fn name(&mut self, name: &str, own: Option<String>) -> Done<String> {
        let free = match own {
            Some(own) if self.names.contains(&own) => {
                return Err(Fault::broken(format!("Two things on one page have the id \"{own}\"")));
            }
            Some(own) => own,
            None => free_name(name, |name| self.names.contains(name)),
        };
        self.names.insert(free.clone());
        Ok(free)
    }
}

/// `list` without the lists in it, and without what is nothing.
fn flatten(list: Vec<Block>, flat: &mut Vec<Block>) {
    for block in list {
        match block {
            Block::Nothing => {}
            Block::Many(more) => flatten(more, flat),
            one => flat.push(one),
        }
    }
}

/// The fields or the buttons that the last of `blocks` gathers.
fn gathered<'a>(blocks: &'a mut [Json], kind: &str) -> Option<&'a mut Vec<Json>> {
    blocks.last_mut()?.get_mut(kind)?.as_array_mut()
}

/// `name`, with a number when it `is_taken`.
fn free_name(name: &str, is_taken: impl Fn(&str) -> bool) -> String {
    let mut free = name.to_owned();
    let mut number = 2;
    while is_taken(&free) {
        free = format!("{name} {number}");
        number += 1;
    }
    free
}

/// Looks whether there are more of `what` than there can be.
fn check_count(count: usize, most: usize, what: &str) -> Done {
    if count > most {
        return Err(Fault::broken(format!("{count} {what}: there can be {most}")));
    }
    Ok(())
}

/// Puts `value` into `written` as `key`, if there is one.
fn put(written: &mut Map<String, Json>, key: &str, value: Option<impl Into<Json>>) {
    if let Some(value) = value {
        written.insert(key.to_owned(), value.into());
    }
}

fn number_at(list: &Json, at: usize) -> f64 {
    list.get(at).and_then(Json::as_f64).unwrap_or(0.0)
}

fn number_in(map: &Json, key: &str) -> f64 {
    map.get(key).and_then(Json::as_f64).unwrap_or(0.0)
}

/// What is in a field of this `kind` when the page says `value`, in the way that Glint tells it. Where that can't be,
/// it is what Glint has in its place. Otherwise it would come back from there as something that the person changed.
fn says_of(kind: &str, value: &Json, more: &Map<String, Json>, choices: Option<&[(Json, String)]>) -> Done<Json> {
    let bound = |key: &str, without: f64| more.get(key).and_then(Json::as_f64).unwrap_or(without);
    let within = |number: f64| {
        number
            .max(bound("min", f64::NEG_INFINITY))
            .min(bound("max", f64::INFINITY))
    };
    Ok(match kind {
        "number" => value
            .as_f64()
            .filter(|number| number.is_finite())
            .map_or(Json::Null, |number| json!(within(number))),
        "slider" => json!(within(value.as_f64().unwrap_or(0.0))),
        "choice" => {
            let choices = choices.unwrap_or_default();
            let written = |value: &Json| value.as_str().map_or_else(|| value.to_string(), str::to_owned);
            let said = written(value);
            let chosen = choices
                .iter()
                .find(|(choice, _)| written(choice) == said)
                .or_else(|| choices.first());
            json!(chosen.map(|(choice, _)| written(choice)).unwrap_or_default())
        }
        "switch" => json!(value.as_bool().unwrap_or(false)),
        "color" => json!(color_of(value.as_str().unwrap_or_default())?),
        _ => json!(value.as_str().unwrap_or_default()),
    })
}

/// The color that is `written` as Glint tells it: "#1d4ed8".
fn color_of(written: &str) -> Done<String> {
    let digits = written.strip_prefix('#').unwrap_or(written);
    let is_color = matches!(digits.len(), 3 | 6) && digits.chars().all(|digit| digit.is_ascii_hexdigit());
    if !is_color {
        return Err(Fault::broken(format!(
            "A color is written like \"#1d4ed8\", and not \"{written}\""
        )));
    }
    let digits = digits.to_ascii_lowercase();
    if digits.len() == 3 {
        let twice: String = digits.chars().flat_map(|digit| [digit, digit]).collect();
        return Ok(format!("#{twice}"));
    }
    Ok(format!("#{digits}"))
}
