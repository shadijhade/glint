//! Makes the blocks of a page.

use super::{
    Block, Button, Cell, Choices, Draws, Dropped, Field, Filled, Leaf, ListOf, MOST_CODE, MOST_ROWS, MOST_TILES,
    Pictured, Tabs, Tile, View,
};
use crate::fault::Done;
use crate::files::Item;
use crate::js;
use crate::picture::Seen;
use crate::sides;
use serde_json::{Map, Value as Json, json};
use std::future::Future;
use std::rc::Rc;

/// What a function shows: `view` makes the page, and is called again whenever that is drawn.
#[must_use]
pub fn view(view: impl Fn() -> Leaf + 'static) -> Option<View> {
    Some(Rc::new(view))
}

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

/// `text` as a part of a text in Markdown, on one line and whatever signs are in it: `text(format!("**{}**", put(name)))`.
#[must_use]
pub fn put(text: &str) -> String {
    sides::apart(&as_is(&crate::letters::in_one_line(text)))
}

/// A text that is shown as it is, line by line.
#[must_use]
pub fn plain(text: &str) -> Block {
    let lines = text
        .split('\n')
        .map(|line| as_is(line.strip_suffix('\r').unwrap_or(line)));
    let lines: Vec<String> = lines.collect();
    Block::Text(lines.join("  \n"))
}

/// A text as code: as many backticks stand around it as none of its lines has.
#[must_use]
pub fn code(text: &str, language: &str) -> Block {
    let cut = if js::length(text) > MOST_CODE {
        let whole = js::first(text, MOST_CODE + 1);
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
    let cut = match cut.strip_suffix('\n') {
        Some(lines) => lines.strip_suffix('\r').unwrap_or(lines),
        None => &cut,
    };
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

/// What there is to say of something, each with its name. What isn't known is left out.
#[must_use]
pub fn facts(facts: Vec<(String, Cell)>) -> Block {
    Block::Facts(facts)
}

/// A bar for each, as long as its number is large. The longest one is as wide as there is room, or what is the `most` that
/// there can be.
#[must_use]
pub fn bars(bars: Vec<(String, Cell)>, most: Option<f64>) -> Block {
    Block::Bars(bars, most)
}

/// How far something is: `done` of `of`, with a `text` if there is one.
#[must_use]
pub fn progress_of(done: f64, of: f64, text: Option<&str>) -> Block {
    Block::Other(json!({ "progress": { "done": done, "of": of, "text": text } }))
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
    button_with(label, move |_| press())
}

/// A button that calls `press` with what is filled in and ticked on the page.
#[must_use]
pub fn button_with<F>(label: impl Into<String>, press: impl Fn(Filled) -> F + 'static) -> Button
where
    F: Future<Output = Done> + 'static,
{
    Button {
        label: label.into(),
        press: Some(Rc::new(move |filled| Box::pin(press(filled)))),
        more: Map::new(),
    }
}

/// A button that closes the page.
#[must_use]
pub fn close(label: impl Into<String>) -> Button {
    Button {
        label: label.into(),
        press: None,
        more: Map::new(),
    }
}

/// A box for a line of text.
#[must_use]
pub fn input(label: impl Into<String>, value: impl Into<String>) -> Field {
    Field::new("text", label, Json::String(value.into()))
}

/// A box for a password, which nobody sees.
#[must_use]
pub fn secret(label: impl Into<String>, value: impl Into<String>) -> Field {
    Field::new("secret", label, Json::String(value.into()))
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

/// A choice among the things in `of`, each with what it is called. What a thing is written as is its id.
#[must_use]
pub fn choices<T: ToString>(
    label: impl Into<String>,
    value: &T,
    of: impl IntoIterator<Item = (T, String)>,
) -> Choices<T> {
    let (mut ids, mut labels) = (Vec::new(), Vec::new());
    for (thing, label) in of {
        labels.push((thing.to_string(), label));
        ids.push((thing.to_string(), thing));
    }
    Choices {
        field: choice(label, &value.to_string(), labels),
        of: Rc::new(ids),
    }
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
pub fn tiles<T: Clone + 'static>(things: Vec<T>) -> ListOf<T> {
    ListOf::new(things, MOST_TILES, |count| {
        let tile = Tile {
            picture: None,
            title: None,
            detail: None,
        };
        Draws::Tiles(vec![tile; count])
    })
}

/// A table with a row for each of `things`. Its columns are said of what this gives.
#[must_use]
pub fn table<T: Clone + 'static>(things: Vec<T>) -> ListOf<T> {
    ListOf::new(things, MOST_ROWS, |count| Draws::Table {
        heads: Vec::new(),
        rows: vec![Vec::new(); count],
        groups: None,
    })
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
        pan: None,
        zoom: None,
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

/// Calls `press` with the files that are dropped on the page.
#[must_use]
pub fn dropped<F>(label: impl Into<String>, press: impl Fn(Vec<Item>) -> F + 'static) -> Dropped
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
