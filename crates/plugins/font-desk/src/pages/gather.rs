//! The fonts that a command is for: those that the person chose, and those in the folders that they chose.

use crate::font::facts::Facts;
use crate::font::sort::Known;
use crate::font::{self, Font, TYPES};
use glint_plugin::fault::{Done, Fault};
use glint_plugin::files::{Finds, Item, find};
use glint_plugin::run;
use glint_plugin::say;
use glint_plugin::serve::Stay;
use glint_win::locale::Locale;
use std::cell::Cell;
use std::cmp::Ordering;
use std::collections::HashSet;
use std::rc::Rc;

/// The most fonts that are shown beside each other, as each is read with its drawings.
pub const MOST_SHOWN: usize = 80;

/// How many files are read at once.
const AT_ONCE: usize = 4;

/// A font whose glyphs can be drawn, and its file.
#[derive(Debug)]
pub struct Loaded {
    /// The file.
    pub item: Item,
    /// The font.
    pub font: Font,
}

/// The files with fonts among those in `chosen` and below its folders, up to so many.
pub async fn items_in(stay: &Stay, chosen: &[Item], most: usize) -> Done<Vec<Item>> {
    let mut items: Vec<Item> = Vec::new();
    let mut seen = HashSet::new();
    let mut add = |items: &mut Vec<Item>, item: Item| {
        let is_font = !item.is_folder && !item.is_online && !item.is_link && TYPES.contains(&item.kind().as_str());
        if is_font && seen.insert(item.path.to_lowercase()) {
            items.push(item);
        }
    };
    for item in chosen {
        if items.len() >= most {
            break;
        }
        if !item.is_folder {
            add(&mut items, item.clone());
            continue;
        }
        stay.progress(None, Some(&say!("Scanning {name}…", name = &item.name)))
            .await?;
        let types = Finds {
            types: &TYPES,
            ..Finds::default()
        };
        let mut found = find(item, types).await?;
        while items.len() < most
            && let Some(item) = found.next().await?
        {
            add(&mut items, item);
        }
    }
    Ok(items)
}

/// The fonts in these files, in the order of their names, and how many files have none that can be read.
pub async fn loaded(stay: &Stay, items: Vec<Item>) -> Done<(Vec<Rc<Loaded>>, usize)> {
    let fonts = each(stay, items, |item| async move {
        let font = font::open(&item, 0).await?;
        Ok(Rc::new(Loaded { item, font }))
    });
    let (mut fonts, failed) = fonts.await?;
    fonts.sort_by(|one, other| {
        let (own, facts) = (&one.font.facts, &other.font.facts);
        order((&one.item, own), (&other.item, facts))
    });
    Ok((fonts, failed))
}

/// What the fonts in these files say of themselves, in the order of their names, and how many files have none.
pub async fn known(stay: &Stay, items: Vec<Item>) -> Done<(Vec<Known>, usize)> {
    let fonts = each(stay, items, |item| async move {
        let facts = font::facts_of(&item).await?;
        Ok(Known { item, facts })
    });
    let (mut fonts, failed) = fonts.await?;
    fonts.sort_by(|one, other| order((&one.item, &one.facts), (&other.item, &other.facts)));
    Ok((fonts, failed))
}

/// What `reads` makes of each file, and of how many it made nothing. It says how far it is.
async fn each<T, F>(stay: &Stay, items: Vec<Item>, reads: impl Fn(Item) -> F) -> Done<(Vec<T>, usize)>
where
    F: Future<Output = Done<T>>,
{
    let count = items.len();
    let (of, done) = (glint_num::nearest_f64(count), Cell::new(0_u32));
    let (reads, done) = (&reads, &done);
    let read = run::each(items, AT_ONCE, |_, item| async move {
        stay.progress(Some((done.get().into(), of)), Some(&item.name)).await?;
        let end = reads(item).await;
        done.set(done.get() + 1);
        match end {
            Ok(font) => Ok(Some(font)),
            Err(Fault::Stopped) => Err(Fault::Stopped),
            Err(_) => Ok(None),
        }
    });
    let read = read.await.into_iter().collect::<Done<Vec<Option<T>>>>()?;
    let fonts: Vec<T> = read.into_iter().flatten().collect();
    let failed = count - fonts.len();
    Ok((fonts, failed))
}

/// Which of two fonts comes first: by what they are called, then the lighter one, then by their files.
fn order((item, facts): (&Item, &Facts), (other, others): (&Item, &Facts)) -> Ordering {
    let locale = Locale::default();
    let names = |one: &str, other: &str| locale.compare(one, other).unwrap_or_else(|_| one.cmp(other));
    names(&facts.family, &others.family)
        .then(facts.weight.cmp(&others.weight))
        .then_with(|| names(&item.name, &other.name))
}

/// Says that there is no font in what was chosen, or none that can be read.
pub fn some<T>(fonts: Vec<T>, why: impl FnOnce() -> String) -> Done<Vec<T>> {
    if fonts.is_empty() {
        Err(Fault::Said(why()))
    } else {
        Ok(fonts)
    }
}
