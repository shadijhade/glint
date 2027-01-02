//! Photos and when they were taken, for the commands that name and sort files by that.

use super::files::{Failures, go_through};
use crate::photo::summary::summary_of;
use crate::photo::when::{ClockTime, clock_time_in, clock_time_of};
use glint_plugin::fault::Done;
use glint_plugin::files::Item;
use glint_plugin::page::{Block, Cell, ui};
use glint_plugin::serve::Stay;
use glint_plugin::{now, run, say};
use glint_win::collation::Collator;
use std::collections::HashMap;
use std::pin::Pin;
use std::rc::Rc;

/// Files that belong together, because only their ends differ: a photo, its raw file, and what a program notes beside it.
pub struct Shot {
    /// The files. There is at least one.
    pub items: Vec<Item>,
    /// The folder they are in.
    pub parent: String,
    /// What their names begin with.
    pub stem: String,
    /// When it was taken, if the photo says that.
    pub taken: Option<ClockTime>,
}

/// What says when a shot was taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum By {
    /// The photo itself.
    Photo,
    /// What it is called.
    Name,
    /// The date of the file.
    File,
}

/// A shot with the time that it is named and sorted by.
#[derive(Clone)]
pub struct Dated {
    /// The files.
    pub shot: Rc<Shot>,
    /// The time.
    pub time: ClockTime,
    /// What says it.
    pub by: By,
}

/// What the names of photos end in.
const PHOTOS: [&str; 23] = [
    ".jpg", ".jpeg", ".png", ".webp", ".heic", ".heif", ".hif", ".avif", ".tif", ".tiff", ".dng", ".cr2", ".cr3",
    ".nef", ".nrw", ".arw", ".srf", ".sr2", ".orf", ".rw2", ".pef", ".raf", ".srw",
];

/// The name of a photo without what it ends in, if it is called like one.
fn without_end(name: &str) -> Option<&str> {
    PHOTOS.iter().find_map(|end| {
        let (stem, own) = name.split_at_checked(name.len().checked_sub(end.len())?)?;
        own.eq_ignore_ascii_case(end).then_some(stem)
    })
}

/// The name without its end. Some programs put theirs behind the end of the photo: `IMG_1.CR2.xmp`.
fn stem_of(item: &Item) -> &str {
    let stem = item.stem();
    without_end(stem).unwrap_or(stem)
}

/// Finds the photos among the chosen items, or in the folder that they are, and reads when they were taken.
pub async fn shots_in(stay: &Stay, failures: &Failures) -> Done<Vec<Rc<Shot>>> {
    let lists = stay.items.iter().map(|item| {
        let item = item.clone();
        Box::pin(files_in(item)) as Pin<Box<dyn Future<Output = Done<Vec<Item>>>>>
    });
    let files: Done<Vec<Vec<Item>>> = run::all(lists.collect()).await.into_iter().collect();
    let (mut groups, mut numbers): (Vec<Vec<Item>>, HashMap<String, usize>) = (Vec::new(), HashMap::new());
    for item in files?.into_iter().flatten() {
        let key = format!("{}\\{}", item.parent(), stem_of(&item)).to_lowercase();
        let number = *numbers.entry(key).or_insert_with(|| {
            groups.push(Vec::new());
            groups.len() - 1
        });
        groups[number].push(item);
    }
    let is_photo = |item: &Item| without_end(&item.name).is_some();
    groups.retain(|items| items.iter().any(is_photo));
    // The number of its shot for each photo.
    let photos = groups.iter().enumerate();
    let photos = photos.flat_map(|(number, items)| {
        items
            .iter()
            .filter(|item| is_photo(item))
            .map(move |item| (number, item))
    });
    let (owners, photos): (Vec<usize>, Vec<Item>) = photos.map(|(number, item)| (number, item.clone())).unzip();
    let mut taken: Vec<Option<ClockTime>> = vec![None; groups.len()];
    let read = |item: &Item| Ok(summary_of(item, false)?.and_then(|summary| summary.taken));
    // They come in their order, and the first that says it counts.
    go_through(&photos, stay, failures, read, |number, time| {
        if let Some(own) = owners.get(number).and_then(|owner| taken.get_mut(*owner)) {
            *own = own.or(time);
        }
    })
    .await?;
    let mut shots: Vec<Rc<Shot>> = Vec::new();
    for (items, taken) in groups.into_iter().zip(taken) {
        if let Some(first) = items.first() {
            let (parent, stem) = (first.parent().to_owned(), stem_of(first).to_owned());
            shots.push(Rc::new(Shot {
                items,
                parent,
                stem,
                taken,
            }));
        }
    }
    sort_by(&mut shots, |shot| &shot.stem);
    Ok(shots)
}

/// What a person sees in a folder, but not what is in those below. A Mac leaves hidden files there, named as the photos.
async fn files_in(item: Item) -> Done<Vec<Item>> {
    if !item.is_folder {
        return Ok(vec![item]);
    }
    let mut items = item.list().await?;
    items.retain(|item| !item.is_folder && !item.is_hidden);
    Ok(items)
}

/// Puts `IMG_9` before `IMG_10`.
pub fn sort_by<T>(all: &mut [T], name: impl Fn(&T) -> &str) {
    match Collator::numeric(&now::app().region) {
        Some(order) => all.sort_by_cached_key(|one| order.key(name(one))),
        None => all.sort_by(|one, other| name(one).cmp(name(other))),
    }
}

/// Those of the shots with a time, in its order. When it `is_lenient`, the name of the file will do, or its date.
#[must_use]
pub fn dated_of(shots: &[Rc<Shot>], is_lenient: bool) -> Vec<Dated> {
    let dated = shots.iter().filter_map(|shot| {
        let (time, by) = match shot.taken {
            Some(time) => (time, By::Photo),
            None if !is_lenient => return None,
            None => time_in_name(&shot.stem).map_or_else(
                || {
                    // What a program notes beside a photo is written later.
                    let times = shot.items.iter().map(|item| item.modified);
                    (clock_time_of(times.fold(f64::INFINITY, f64::min)), By::File)
                },
                |time| (time, By::Name),
            ),
        };
        let shot = Rc::clone(shot);
        Some(Dated { shot, time, by })
    });
    let mut dated: Vec<Dated> = dated.collect();
    dated.sort_by(|one, other| one.time.total_cmp(&other.time));
    dated
}

/// The time that a name says, or the beginning of its day: `IMG_20260503_071409`, `Screenshot 2026-05-03 at 07.14.09`,
/// `signal-2026-05-03-07-14-09-123`. Behind a day there can also be a count, so a time has all of its six digits.
fn time_in_name(name: &str) -> Option<ClockTime> {
    let bytes = name.as_bytes();
    let is_digit = |at: usize| bytes.get(at).is_some_and(u8::is_ascii_digit);
    // So many digits, and where they end.
    let digits = |at: usize, count: usize| (at..at + count).all(is_digit).then_some(at + count);
    let behind_sign = |at: usize| at + usize::from(bytes.get(at).is_some_and(|sign| b"-_.".contains(sign)));
    let all = |at: usize, first: usize| digits(behind_sign(digits(behind_sign(digits(at, first)?), 2)?), 2);
    let begins = |at: &usize| {
        let is_year = bytes
            .get(*at..)
            .is_some_and(|rest| rest.starts_with(b"19") || rest.starts_with(b"20"));
        is_year && !at.checked_sub(1).is_some_and(is_digit)
    };
    let (day, time) = (0..bytes.len()).filter(begins).find_map(|from| {
        let end = all(from, 4)?;
        let rest = bytes.get(end..).unwrap_or_default();
        let begin = match rest.first() {
            _ if rest.starts_with(b" at ") => end + 4,
            Some(sign) if b"-_. T".contains(sign) => end + 1,
            _ => end,
        };
        // Parts of a second can follow.
        let time = all(begin, 2).filter(|to| {
            let more = (0..3).take_while(|more| is_digit(to + more)).count();
            !is_digit(to + more)
        });
        match time {
            Some(to) => Some(((from, end), Some((begin, to)))),
            None => (!is_digit(end)).then_some(((from, end), None)),
        }
    })?;
    let digits_in = |(from, to): (usize, usize)| -> String {
        let own = name.get(from..to).unwrap_or_default();
        own.chars().filter(char::is_ascii_digit).collect()
    };
    let day = digits_in(day);
    let whole = format!("{day} {}", time.map(digits_in).unwrap_or_default());
    clock_time_in(&whole).or_else(|| clock_time_in(&day))
}

/// Asks whether the photos that don't say it are to have another date. It is nothing when all say it.
pub fn lenient_switch<F>(shots: &[Rc<Shot>], is_lenient: bool, change: impl Fn(bool) -> F + 'static) -> Block
where
    F: Future<Output = Done> + 'static,
{
    let count = shots.iter().filter(|shot| shot.taken.is_none()).count();
    if count == 0 {
        return Block::Nothing;
    }
    let switch = ui::switch(say!("Use another date for them"), is_lenient)
        .id("lenient")
        .more("hint", say!("The one in their name, or else the date of the file"))
        .on_switch(change);
    vec![
        ui::note(say!("{n} photos don't say when they were taken", n = count)),
        switch.into(),
    ]
    .into()
}

/// How the files of the `shots` are called in a table: after the folders that aren't the same for all of them.
#[must_use]
pub fn shown_among(shots: &[Rc<Shot>]) -> usize {
    let mut folders = shots.iter().filter_map(|shot| shot.items.first()).map(|item| {
        let mut steps: Vec<&str> = item.path.split('\\').collect();
        steps.pop();
        steps
    });
    let Some(first) = folders.next() else { return 0 };
    folders.fold(first.len(), |shared, other| {
        let same = first.iter().zip(&other).take(shared);
        same.take_while(|(one, other)| one == other).count()
    })
}

/// The name of a file behind the first `shared` folders of its path.
#[must_use]
pub fn shown(item: &Item, shared: usize) -> Cell {
    let steps: Vec<&str> = item.path.split('\\').skip(shared).collect();
    Cell::file(steps.join("\\"))
}

/// What says the time of a shot, in words.
#[must_use]
pub fn source_text(by: By) -> String {
    match by {
        By::Photo => say!("Photo"),
        By::Name => say!("Name of the file"),
        By::File => say!("Date of the file"),
    }
}
