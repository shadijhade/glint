//! The columns of a Parquet file. They can be nested, and then only the innermost ones have values in the file.

use super::meaning::{Meaning, meaning_of};
use super::texts::unmarked_texts;
use super::thrift::Struct;
use crate::data::broken::broken;
use crate::data::json::write_text;
use glint_plugin::fault::Done;
use std::ops::Range;

/// Each value comes with two levels. Its definition says how much of what is around it is there, and its repetition which of
/// the lists around it goes on with it. Both count from the outside to the inside.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Levels {
    /// How much is there.
    pub definition: u32,
    /// Which list goes on.
    pub repetition: u32,
}

/// An innermost column.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Leaf {
    /// The levels of a value that is there.
    pub levels: Levels,
    /// How its values stand in the file: [`super::meaning::physical`].
    pub physical: i64,
    /// How many bytes each value has, where that is always the same.
    pub length: usize,
    /// What they stand for.
    pub meaning: Meaning,
}

/// A column, or a part of one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shape {
    /// What it is called.
    pub name: String,
    /// The same as the name of a member in JSON, with the colon.
    pub key: String,
    /// The definition from which on it is there. Below it, it is nothing.
    pub definition: u32,
    /// The places of the innermost columns that it consists of among all of the file.
    pub leaves: Range<usize>,
    /// What is in it.
    pub inside: Inside,
}

/// What is in a column.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Inside {
    /// A value.
    Value,
    /// Several others.
    Parts(Vec<Shape>),
    /// A list or a map.
    List(List),
}

/// A list of something.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct List {
    /// One of its items. That of a map has two parts, the key and the value.
    pub item: Box<Shape>,
    /// Whether it is a map.
    pub is_map: bool,
    /// The definition from which on it has an item.
    pub filled: u32,
    /// The repetition that says that this is one more of them.
    pub repetition: u32,
}

impl Shape {
    fn new(name: &str, definition: u32, leaves: Range<usize>, inside: Inside) -> Self {
        let mut key = String::new();
        write_text(&mut key, name);
        key.push(':');
        Self {
            name: name.to_owned(),
            key,
            definition,
            leaves,
            inside,
        }
    }

    /// Whether nothing is nested in it.
    #[must_use]
    pub const fn is_flat(&self) -> bool {
        matches!(self.inside, Inside::Value)
    }
}

/// An element of the schema with those that are in it.
struct Element<'a> {
    about: Struct<'a>,
    name: String,
    /// How often it stands in the one around it.
    times: Times,
    children: Vec<Self>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Times {
    Once,
    Perhaps,
    Often,
}

/// A shape, what the person reads as its type, and as those of its parts.
struct Named {
    shape: Shape,
    type_name: String,
    parts: Vec<String>,
}

/// A column, and what the person reads as its type.
type Shown = (Shape, String);

/// How many elements can stand in one another.
const DEEPEST: usize = 100;

/// The columns with what the person reads as their types, and all innermost ones. They come from a list in which each
/// element is followed by those that are in it. The first one has them all.
pub fn shapes_of(file: &Struct<'_>, writer: &str) -> Done<(Vec<Shown>, Vec<Leaf>)> {
    let mut all = Vec::new();
    file.each_in(2, |element| {
        all.push(element);
        Ok(())
    })?;
    let texts = unmarked_texts(&all, file, writer)?;
    let root = read(&mut all.into_iter(), 0)?;
    let mut shapes = Shapes {
        leaves: Vec::new(),
        texts,
    };
    let columns = root.children.iter().map(|element| {
        let named = shapes.shape_of(element, Levels::default())?;
        Ok((named.shape, named.type_name))
    });
    let columns = columns.collect::<Done<_>>()?;
    Ok((columns, shapes.leaves))
}

fn read<'a>(all: &mut impl Iterator<Item = Struct<'a>>, depth: usize) -> Done<Element<'a>> {
    let about = all.next().filter(|_| depth <= DEEPEST).ok_or_else(broken)?;
    let mut children = Vec::new();
    for _ in 0..about.number_in(5)?.unwrap_or(0) {
        children.push(read(all, depth + 1)?);
    }
    Ok(Element {
        name: about.text_in(4)?,
        times: match about.number_in(3)? {
            Some(1) => Times::Perhaps,
            Some(2) => Times::Often,
            _ => Times::Once,
        },
        about,
        children,
    })
}

/// Makes shapes of elements.
struct Shapes {
    /// The innermost ones so far.
    leaves: Vec<Leaf>,
    /// For each innermost column, whether it has texts though the file doesn't say so.
    texts: Vec<bool>,
}

impl Shapes {
    fn shape_of(&mut self, element: &Element<'_>, around: Levels) -> Done<Named> {
        if element.times == Times::Often {
            // Something repeated without a list around it is one itself, which is never null.
            return self.list_of(&element.name, around, false, |shapes, inside| {
                shapes.content_of(element, inside)
            });
        }
        let more = u32::from(element.times == Times::Perhaps);
        let levels = Levels {
            definition: around.definition + more,
            ..around
        };
        self.content_of(element, levels)
    }

    /// What an element is, at the levels at which it is there.
    fn content_of(&mut self, element: &Element<'_>, levels: Levels) -> Done<Named> {
        let Element {
            about, name, children, ..
        } = element;
        let first = self.leaves.len();
        if children.is_empty() {
            let is_text = self.texts.get(first) == Some(&true);
            let (meaning, type_name) = meaning_of(about, is_text)?;
            self.leaves.push(Leaf {
                levels,
                physical: about.number_in(1)?.unwrap_or(-1),
                length: about
                    .number_in(2)?
                    .and_then(|length| usize::try_from(length).ok())
                    .unwrap_or(0),
                meaning,
            });
            return Ok(Named {
                shape: Shape::new(name, levels.definition, first..first + 1, Inside::Value),
                type_name,
                parts: Vec::new(),
            });
        }
        if let [only] = &children[..]
            && only.times == Times::Often
        {
            if is_map(about)? && only.children.len() == 2 {
                return self.list_of(name, levels, true, |shapes, inside| shapes.content_of(only, inside));
            }
            if is_list(about)? {
                return self.list_of(name, levels, false, |shapes, inside| match only_child(only, name) {
                    Some(item) => shapes.shape_of(item, inside),
                    None => shapes.content_of(only, inside),
                });
            }
        }
        let (mut parts, mut types, mut told) = (Vec::new(), Vec::new(), Vec::new());
        for child in children {
            let part = self.shape_of(child, levels)?;
            told.push(format!("{}: {}", part.shape.name, part.type_name));
            types.push(part.type_name);
            parts.push(part.shape);
        }
        let leaves = first..self.leaves.len();
        Ok(Named {
            shape: Shape::new(name, levels.definition, leaves, Inside::Parts(parts)),
            type_name: format!("struct<{}>", told.join(", ")),
            parts: types,
        })
    }

    fn list_of(
        &mut self,
        name: &str,
        around: Levels,
        is_map: bool,
        read_item: impl FnOnce(&mut Self, Levels) -> Done<Named>,
    ) -> Done<Named> {
        let inside = Levels {
            definition: around.definition + 1,
            repetition: around.repetition + 1,
        };
        let item = read_item(self, inside)?;
        let type_name = if is_map {
            format!("map<{}>", item.parts.join(", "))
        } else {
            format!("list<{}>", item.type_name)
        };
        let list = List {
            is_map,
            filled: inside.definition,
            repetition: inside.repetition,
            item: Box::new(item.shape),
        };
        Ok(Named {
            shape: Shape::new(name, around.definition, list.item.leaves.clone(), Inside::List(list)),
            type_name,
            parts: Vec::new(),
        })
    }
}

/// What the repeated element of a list has in it, if that is the items, and it isn't one itself. Files of the first years
/// left that open, and the format says how to tell it by the names.
fn only_child<'e, 'a>(element: &'e Element<'a>, list: &str) -> Option<&'e Element<'a>> {
    let Element { name, children, .. } = element;
    let is_around = name != "array" && name.strip_suffix("_tuple") != Some(list);
    match &children[..] {
        [item] if is_around && item.times != Times::Often => Some(item),
        _ => None,
    }
}

/// Newer files say it in a struct with a number for each type, and older ones by other numbers.
fn is_list(about: &Struct<'_>) -> Done<bool> {
    Ok(about.struct_in(10)?.is_some_and(|logical| logical.has(3)) || about.number_in(6)? == Some(3))
}

fn is_map(about: &Struct<'_>) -> Done<bool> {
    Ok(about.struct_in(10)?.is_some_and(|logical| logical.has(2)) || matches!(about.number_in(6)?, Some(1 | 2)))
}
