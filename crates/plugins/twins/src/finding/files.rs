//! The files below some folders, and where they are.

use super::batch::Unread;
use glint_plugin::fault::{Done, Fault};
use glint_plugin::files::{Finds, Found, Item, find};
use glint_plugin::{js, say};
use std::cell::RefCell;
use std::collections::HashSet;
use std::hash::{Hash, Hasher};
use std::ops::Deref;
use std::rc::Rc;
use std::slice;

/// A file or a folder that was found. It is itself: what is ticked and what wasn't read goes by that, and not by its path.
#[derive(Debug, Clone)]
pub struct File(Rc<Item>);

impl From<Item> for File {
    fn from(item: Item) -> Self {
        Self(Rc::new(item))
    }
}

impl Deref for File {
    type Target = Item;

    fn deref(&self) -> &Item {
        &self.0
    }
}

impl PartialEq for File {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for File {}

impl Hash for File {
    fn hash<H: Hasher>(&self, state: &mut H) {
        Rc::as_ptr(&self.0).hash(state);
    }
}

/// Which files are looked at.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Filter {
    /// Their types, as [`Item::kind`] has them. Where there are none, all are looked at.
    pub types: Vec<String>,
    /// The least bytes that a file has.
    pub least: f64,
    /// The names of folders in which nothing is looked for.
    pub skip: Vec<String>,
}

/// The files below folders that lie [`apart`], without links: what they lead to is somewhere else. Folders that can't be read
/// go to those that weren't.
pub struct Below<'a> {
    folders: slice::Iter<'a, Item>,
    filter: &'a Filter,
    unread: &'a RefCell<Unread>,
    found: Option<Found>,
}

impl<'a> Below<'a> {
    /// What the `filter` lets through below these `folders`.
    #[must_use]
    pub fn of(folders: &'a [Item], filter: &'a Filter, unread: &'a RefCell<Unread>) -> Self {
        Self {
            folders: folders.iter(),
            filter,
            unread,
            found: None,
        }
    }

    /// The next one, and `None` once there is no more.
    pub async fn next(&mut self) -> Done<Option<File>> {
        loop {
            let Some(found) = &mut self.found else {
                let Some(folder) = self.folders.next() else {
                    return Ok(None);
                };
                let (types, skip) = (texts(&self.filter.types), texts(&self.filter.skip));
                let finds = Finds {
                    names: &[],
                    types: &types,
                    skip: &skip,
                };
                self.found = Some(find(folder, finds).await?);
                continue;
            };
            let next = found.next().await?;
            for (folder, _) in found.missed.drain(..) {
                self.unread.borrow_mut().add(folder.into());
            }
            match next {
                Some(item) if !item.is_folder && !item.is_link && item.size >= self.filter.least => {
                    return Ok(Some(item.into()));
                }
                Some(_) => {}
                None => self.found = None,
            }
        }
    }
}

fn texts(each: &[String]) -> Vec<&str> {
    each.iter().map(String::as_str).collect()
}

/// The folders without those that lie in another one, so that no file is looked at twice. A link can lead anywhere.
pub fn apart(folders: &[Item]) -> Done<Vec<Item>> {
    if folders.len() > 1
        && let Some(link) = folders.iter().find(|folder| folder.is_link)
    {
        return Err(Fault::said(say!(
            "“{name}” only leads to another folder. Choose that one instead",
            name = &link.name
        )));
    }
    let insides: Vec<Inside> = folders.iter().map(|folder| Inside::of(&folder.path)).collect();
    let apart = folders
        .iter()
        .filter(|folder| !insides.iter().any(|inside| inside.has(&folder.path)));
    Ok(apart.cloned().collect())
}

/// All that is somewhere below a folder, whether in large or in small letters.
#[derive(Debug, Clone)]
pub struct Inside {
    /// How the paths begin, in small letters.
    begins: String,
    /// How long that is as it was written.
    length: usize,
}

impl Inside {
    /// Below the folder at this path.
    #[must_use]
    pub fn of(folder: &str) -> Self {
        let top = format!("{}\\", without_end(folder));
        Self {
            begins: top.to_lowercase(),
            length: js::length(&top),
        }
    }

    /// Whether `path` is there.
    #[must_use]
    pub fn has(&self, path: &str) -> bool {
        if path.is_ascii() {
            let begins = path.get(..self.begins.len());
            return path.len() > self.length && begins.is_some_and(|begins| begins.eq_ignore_ascii_case(&self.begins));
        }
        js::length(path) > self.length && path.to_lowercase().starts_with(&self.begins)
    }
}

/// Whether `path` is somewhere below the `folder`.
#[must_use]
pub fn is_in(path: &str, folder: &str) -> bool {
    Inside::of(folder).has(path)
}

/// Whether a path is one of the `paths`, is somewhere below one of them or has one of them below it.
pub fn touching<'a>(paths: &[&'a str]) -> impl Fn(&str) -> bool + use<'a> {
    let own: HashSet<&str> = paths.iter().copied().collect();
    let above: HashSet<&str> = paths.iter().copied().flat_map(folders_of).collect();
    move |path| own.contains(path) || above.contains(path) || folders_of(path).any(|folder| own.contains(folder))
}

/// The paths of all folders in which something is.
fn folders_of(path: &str) -> impl Iterator<Item = &str> {
    path.match_indices('\\').filter_map(|(at, _)| path.get(..at))
}

/// Whether neither of two folders is in the other, or is the other.
#[must_use]
pub fn are_apart(one: &str, other: &str) -> bool {
    one.to_lowercase() != other.to_lowercase() && !is_in(one, other) && !is_in(other, one)
}

/// The path of a folder without the `\` that a drive has at its end.
fn without_end(folder: &str) -> &str {
    folder.strip_suffix('\\').unwrap_or(folder)
}

/// Where the `path` of something in a `folder` is from there: `2025\Cat.jpg`. It is empty for the folder itself.
#[must_use]
pub fn place_in<'a>(folder: &str, path: &'a str) -> &'a str {
    path.get(without_end(folder).len() + 1..).unwrap_or_default()
}

/// What has the same place in the folder `to` as `path` has in the folder `from`.
#[must_use]
pub fn sidestep(path: &str, from: &str, to: &str) -> String {
    match place_in(from, path) {
        "" => to.to_owned(),
        place => format!("{}\\{place}", without_end(to)),
    }
}

/// What the `folders` are called: by their names, with as much of where they are as it takes to tell them apart.
#[must_use]
pub fn names_of<'a>(folders: impl IntoIterator<Item = &'a Item>) -> Vec<String> {
    let parts = |folder: &'a Item| folder.path.split('\\').filter(|part| !part.is_empty()).collect();
    let paths: Vec<Vec<&str>> = folders.into_iter().map(parts).collect();
    let longest = paths.iter().map(Vec::len).max().unwrap_or(0);
    let mut names: Vec<String> = Vec::new();
    for count in 1..=longest {
        if names.iter().collect::<HashSet<_>>().len() == paths.len() {
            break;
        }
        let last = |path: &Vec<&str>| {
            path.get(path.len().saturating_sub(count)..)
                .unwrap_or_default()
                .join("\\")
        };
        names = paths.iter().map(last).collect();
    }
    names
}

/// The folders in which something is looked for, with what they are called.
#[derive(Debug, Clone)]
pub struct Folders {
    /// The folders.
    pub each: Vec<Item>,
    names: Vec<String>,
    insides: Vec<Inside>,
}

impl From<Vec<Item>> for Folders {
    fn from(each: Vec<Item>) -> Self {
        Self {
            names: names_of(&each),
            insides: each.iter().map(|folder| Inside::of(&folder.path)).collect(),
            each,
        }
    }
}

impl Folders {
    /// Whether `path` is somewhere below one of them.
    #[must_use]
    pub fn have(&self, path: &str) -> bool {
        self.insides.iter().any(|inside| inside.has(path))
    }

    /// `path` as it is written from the one of them on in which it is: `Photos\2025`.
    #[must_use]
    pub fn shortened(&self, path: &str) -> String {
        let mut all = self.each.iter().zip(&self.names).zip(&self.insides);
        let found = all.find(|((folder, _), inside)| path == folder.path || inside.has(path));
        let Some(((folder, name), _)) = found else {
            return path.to_owned();
        };
        match place_in(&folder.path, path) {
            "" => name.clone(),
            place => format!("{name}\\{place}"),
        }
    }
}
