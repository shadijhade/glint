//! What differs between two folders.

use super::batch::{Unread, grouped};
use super::copies::{Far, OFTEN, bytes_of, compared};
use super::files::{File, Inside, place_in};
use glint_plugin::fault::{Done, Fault};
use glint_plugin::files::Item;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

/// Dates that are no further apart than this, in milliseconds, are the same: some drives count in steps of 2 seconds.
const MOMENT: f64 = 2_000.0;

/// What Windows has for itself on each drive.
const OF_WINDOWS: [&str; 2] = ["$recycle.bin\\", "system volume information\\"];

/// A file in the first folder, and one in the second.
pub type Pair = [File; 2];

/// What only one of the folders has: a file, or a folder with files in it.
#[derive(Debug, Clone)]
pub struct Missing {
    /// The file or the folder.
    pub item: File,
    /// How many files that is.
    pub files: usize,
    /// How many bytes they have.
    pub size: f64,
    /// How many of its files the other folder has too, but elsewhere.
    pub elsewhere: usize,
    /// Whether it is to be copied.
    pub is_ticked: Cell<bool>,
}

/// What there is to say of two folders.
#[derive(Debug, Clone)]
pub struct Differences {
    /// What only the first folder has, and what only the second has.
    pub missing: [Vec<Rc<Missing>>; 2],
    /// Files with the same name in the same place that aren't the same.
    pub different: Vec<Pair>,
    /// Files that are the same, but have other names or are in other places.
    pub moved: Vec<Pair>,
    /// How many files are the same, by the same name in the same place.
    pub same: usize,
    /// What wasn't read.
    pub unread: Unread,
}

/// What is in a folder.
#[derive(Default)]
struct Listed {
    /// All with their places in there, which are in small letters and have a `\` at their end for a folder.
    items: Vec<(Rc<str>, File)>,
    /// Which of them is at a place.
    numbers: HashMap<Rc<str>, usize>,
    /// The places of folders that can't be read.
    closed: Vec<Rc<str>>,
}

impl Listed {
    fn add(&mut self, place: Rc<str>, item: File) {
        // A folder can have two files whose names only differ in large and small letters.
        if let Some((_, held)) = self.numbers.get(&place).and_then(|number| self.items.get_mut(*number)) {
            *held = item;
            return;
        }
        self.numbers.insert(Rc::clone(&place), self.items.len());
        self.items.push((place, item));
    }

    fn at(&self, place: &str) -> Option<&File> {
        let (_, item) = self.items.get(*self.numbers.get(place)?)?;
        Some(item)
    }

    fn all(&self) -> impl Iterator<Item = &File> {
        self.items.iter().map(|(_, item)| item)
    }
}

/// Files with the same names in the same places.
#[derive(Default)]
struct AtSamePlaces {
    different: Vec<Pair>,
    /// Those of which it takes their bytes to know.
    unsure: Vec<Pair>,
    same: usize,
}

/// Compares two folders, and `tells` how far that is. Files with the same size and date count as the same, unless it
/// `is_sure` once all bytes are compared.
pub async fn differences_of(
    [one, other]: &Pair,
    is_sure: bool,
    tells: &impl AsyncFn(Far) -> Done,
) -> Done<Differences> {
    let unread = RefCell::default();
    let first = listed(one, &unread, 0, tells).await?;
    let second = listed(other, &unread, first.items.len(), tells).await?;
    let alone = [alone_in(&first, &second), alone_in(&second, &first)];
    let AtSamePlaces {
        mut different,
        unsure,
        mut same,
    } = at_same_places(&first, &second, is_sure);
    let in_one = Inside::of(&one.path);
    let alike = of_same_size(alone.iter().flatten(), first.all().chain(second.all()), &in_one);
    let to_read = bytes_of(unsure.iter().flatten()) + bytes_of(alike.iter().flatten());
    let files = first.items.len() + second.items.len();
    tells(Far::Files { files, to_read }).await?;

    for pair in unsure {
        if !compared(&pair, &unread, tells).await?.is_empty() {
            same += 1;
        } else if !pair.iter().any(|file| unread.borrow().has(file)) {
            different.push(pair);
        }
    }
    let is_alone: HashSet<&File> = alone.iter().flatten().collect();
    let mut moved = Vec::new();
    for files in &alike {
        for copies in compared(files, &unread, tells).await? {
            moved.extend(pairs_among(&copies, &is_alone, &in_one));
        }
    }
    let elsewhere: HashSet<&File> = moved.iter().flatten().collect();
    Ok(Differences {
        missing: alone.each_ref().map(|alone| missing_of(alone, &elsewhere)),
        different,
        moved,
        same,
        unread: unread.take(),
    })
}

/// Lists what is in a `folder`. There were so many items `before` it.
async fn listed(
    folder: &File,
    unread: &RefCell<Unread>,
    before: usize,
    tells: &impl AsyncFn(Far) -> Done,
) -> Done<Listed> {
    let mut listed = Listed::default();
    let mut walk = folder.walk();
    loop {
        let item = match walk.next().await {
            Ok(Some(item)) => item,
            Ok(None) => return Ok(listed),
            Err((closed, fault)) => {
                if fault == Fault::Stopped || closed.path == folder.path {
                    return Err(fault);
                }
                let place = place_of(folder, &closed);
                if !is_of_windows(&place) {
                    unread.borrow_mut().add(closed.into());
                    listed.closed.push(place);
                }
                continue;
            }
        };
        let place = place_of(folder, &item);
        // What a link leads to is somewhere else.
        if item.is_link || is_of_windows(&place) {
            continue;
        }
        listed.add(place, item.into());
        if listed.items.len().is_multiple_of(OFTEN) {
            let files = before + listed.items.len();
            tells(Far::Files { files, to_read: 0.0 }).await?;
        }
    }
}

fn place_of(folder: &File, item: &Item) -> Rc<str> {
    let mut place = place_in(&folder.path, &item.path).to_lowercase();
    if item.is_folder {
        place.push('\\');
    }
    place.into()
}

fn is_of_windows(place: &str) -> bool {
    OF_WINDOWS.iter().any(|folder| place.starts_with(folder))
}

/// What only the first of these has. Nobody knows that of what is in a folder that can't be read in one of them.
fn alone_in(listed: &Listed, other: &Listed) -> Vec<File> {
    let is_unknown = |place: &str| {
        let mut unknown = listed.closed.iter().chain(&other.closed);
        unknown.any(|folder| place.starts_with(&**folder))
    };
    let alone = listed.items.iter();
    let alone = alone.filter(|(place, _)| other.at(place).is_none() && !is_unknown(place));
    alone.map(|(_, item)| item.clone()).collect()
}

/// Compares files with the same names in the same places, as far as that goes without reading them.
fn at_same_places(first: &Listed, second: &Listed, is_sure: bool) -> AtSamePlaces {
    let mut found = AtSamePlaces::default();
    for (place, file) in &first.items {
        let Some(other) = second.at(place).filter(|_| !file.is_folder) else {
            continue;
        };
        let has_same_date = (file.modified - other.modified).abs() <= MOMENT;
        if file.size.total_cmp(&other.size).is_ne() {
            found.different.push([file.clone(), other.clone()]);
        } else if file.size > 0.0 && (is_sure || !has_same_date) {
            found.unsure.push([file.clone(), other.clone()]);
        } else {
            found.same += 1;
        }
    }
    found
}

/// The files of both folders that may be the same as one of those that are `alone`, in groups of one size.
fn of_same_size<'a>(
    alone: impl Iterator<Item = &'a File>,
    files: impl Iterator<Item = &'a File>,
    in_one: &Inside,
) -> Vec<Vec<File>> {
    // Empty files are all the same, and that says nothing.
    let sizes = alone.filter(|file| file.size != 0.0).map(|file| file.size.to_bits());
    let sizes: HashSet<u64> = sizes.collect();
    let wanted = files.filter(|file| sizes.contains(&file.size.to_bits()));
    let mut groups = grouped(wanted.map(|file| (file.size.to_bits(), file.clone())));
    groups.retain(|group| {
        let in_one = group.iter().filter(|file| in_one.has(&file.path)).count();
        in_one > 0 && in_one < group.len()
    });
    groups
}

/// Files that are the same, with one from each folder: those that are alone, and any other where there are none left.
fn pairs_among(copies: &[File], is_alone: &HashSet<&File>, in_one: &Inside) -> Vec<Pair> {
    let (ones, others): (Vec<&File>, Vec<&File>) = copies.iter().partition(|file| in_one.has(&file.path));
    let (Some(one), Some(other)) = (ones.first(), others.first()) else {
        return Vec::new();
    };
    let lonely = |files: &[&File]| -> Vec<File> {
        let lonely = files.iter().filter(|file| is_alone.contains(**file));
        lonely.map(|file| (*file).clone()).collect()
    };
    let (lonely_ones, lonely_others) = (lonely(&ones), lonely(&others));
    let pair = |at: usize| {
        let of = |lonely: &[File], any: &File| lonely.get(at).unwrap_or(any).clone();
        [of(&lonely_ones, one), of(&lonely_others, other)]
    };
    (0..lonely_ones.len().max(lonely_others.len())).map(pair).collect()
}

/// What is missing in the other folder, without what it has `elsewhere`. A folder stands for all that is in it.
fn missing_of(alone: &[File], elsewhere: &HashSet<&File>) -> Vec<Rc<Missing>> {
    let mut missing: Vec<Missing> = Vec::new();
    // The folders by their paths, each with the number of the topmost one around it that is missing.
    let mut tops: HashMap<&str, usize> = HashMap::new();
    for item in alone {
        let number = tops.get(item.parent()).copied().unwrap_or_else(|| {
            missing.push(Missing {
                item: item.clone(),
                files: 0,
                size: 0.0,
                elsewhere: 0,
                is_ticked: Cell::new(true),
            });
            missing.len() - 1
        });
        if item.is_folder {
            tops.insert(&item.path, number);
            continue;
        }
        if let Some(top) = missing.get_mut(number) {
            top.files += 1;
            top.size += item.size;
            top.elsewhere += usize::from(elsewhere.contains(item));
        }
    }
    // A folder whose files are all elsewhere was only moved, and one without files is no loss.
    missing.retain(|one| one.elsewhere < one.files);
    missing.into_iter().map(Rc::new).collect()
}
