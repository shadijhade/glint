//! What stands for a font in the lists of files: its thumbnail, its columns, and the mark of a variable one.

use crate::font::container::Format;
use crate::font::facts::{Axis, Facts};
use crate::font::{self, TYPES, draw};
use glint_plugin::fault::{Done, Fault};
use glint_plugin::files::Item;
use glint_plugin::js;
use glint_plugin::page::Cell;
use glint_plugin::picture::Picture;
use glint_plugin::run;
use glint_plugin::serve::Mark;
use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;

/// The largest file that gets a thumbnail. Somebody scrolls while it is drawn.
const LARGEST: f64 = 20.0 * 1_048_576.0;

/// Of how many files it is kept what they say, and how many of a folder get a mark.
const MOST_KNOWN: usize = 600;
const MOST_MARKED: usize = 250;

/// How many files are read at once.
const AT_ONCE: usize = 8;

/// A file as it was when it was read: where it is, how large, and when it was changed.
type Key = (String, u64, u64);

/// What the fonts say that were read last. A list asks for several columns of each, and a folder for its marks.
#[derive(Debug, Default)]
pub struct Known {
    facts: RefCell<HashMap<Key, Option<Rc<Facts>>>>,
    /// Their files, the oldest one first.
    order: RefCell<VecDeque<Key>>,
}

/// Whether `item` is a font that can be read without a word of the person: what is only online would be downloaded.
fn is_font(item: &Item) -> bool {
    !item.is_folder && !item.is_online && !item.is_link && TYPES.contains(&item.kind().as_str())
}

impl Known {
    /// What the font in `item` says, and `None` where it is none or can't be read.
    async fn of(&self, item: &Item) -> Done<Option<Rc<Facts>>> {
        if !is_font(item) {
            return Ok(None);
        }
        let key = (item.path.to_lowercase(), item.size.to_bits(), item.modified.to_bits());
        if let Some(known) = self.facts.borrow().get(&key) {
            return Ok(known.clone());
        }
        let facts = match font::facts_of(item).await {
            Ok(facts) => Some(Rc::new(facts)),
            // Whoever asks again gets another answer then.
            Err(Fault::Stopped) => return Err(Fault::Stopped),
            Err(_) => None,
        };
        if self.facts.borrow_mut().insert(key.clone(), facts.clone()).is_none() {
            let mut order = self.order.borrow_mut();
            order.push_back(key);
            if order.len() > MOST_KNOWN
                && let Some(oldest) = order.pop_front()
            {
                self.facts.borrow_mut().remove(&oldest);
            }
        }
        Ok(facts)
    }
}

/// What a column has for `item`: `of` says it of a font, and anything else has nothing.
pub async fn column(known: &Known, item: &Item, of: fn(&Facts) -> Cell) -> Done<Cell> {
    Ok(known.of(item).await?.map(|facts| of(&facts)).unwrap_or_default())
}

/// Two letters of the font in `item`, drawn by itself.
pub async fn thumbnail(item: &Item) -> Done<Option<Picture>> {
    if item.is_folder || item.is_online || item.is_link || item.size > LARGEST {
        return Ok(None);
    }
    match font::open(item, 0).await {
        Ok(font) => Ok(Some(Picture::of_bytes(draw::thumbnail(&font).into_bytes()))),
        Err(Fault::Stopped) => Err(Fault::Stopped),
        // One that can't be read has Windows' own sign.
        Err(_) => Ok(None),
    }
}

/// The marks of the fonts in `folder` that aren't like most: a variable one, one whose letters are all as wide as each
/// other, one for the web, and one that is several.
pub async fn marks(known: &Known, folder: &Item) -> Done<Vec<(String, Mark)>> {
    let items = match folder.list().await {
        Ok(items) => items,
        Err(Fault::Stopped) => return Err(Fault::Stopped),
        Err(_) => return Ok(Vec::new()),
    };
    let fonts: Vec<Item> = items.into_iter().filter(is_font).take(MOST_MARKED).collect();
    let marks = run::each(fonts, AT_ONCE, |_, item| async move {
        let facts = known.of(&item).await?;
        Ok(facts.and_then(|facts| Some((item.name.clone(), mark_of(&facts)?))))
    });
    Ok(marks
        .await
        .into_iter()
        .collect::<Done<Vec<_>>>()?
        .into_iter()
        .flatten()
        .collect())
}

fn mark_of(facts: &Facts) -> Option<Mark> {
    let family = &facts.family;
    let name = || format!("{family} · {}", facts.style);
    if facts.is_variable() {
        let axes: Vec<String> = facts.axes.iter().map(range_of).collect();
        let tip = format!("{family} ({})", axes.join(", "));
        return Some(Mark::new("VAR").tone("good").tip(tip));
    }
    if facts.is_mono {
        return Some(Mark::new("MONO").tone("info").tip(name()));
    }
    if facts.format == Format::Woff2 {
        return Some(Mark::new("WOFF2").tone("info").tip(name()));
    }
    (facts.faces > 1).then(|| {
        let tip = format!("{family} ({} faces)", facts.faces);
        Mark::new(facts.format.name()).tone("info").tip(tip)
    })
}

/// How far an axis goes: "wght 100–900".
fn range_of(axis: &Axis) -> String {
    format!("{} {}–{}", axis.tag, js::text(axis.least), js::text(axis.most))
}
