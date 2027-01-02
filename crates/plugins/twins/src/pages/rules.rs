//! Which of several copies is kept.

use crate::finding::files::{File, Folders, Inside};
use glint_plugin::fault::Done;
use glint_plugin::page::{Block, ui};
use glint_plugin::talk::Going;
use glint_plugin::{does, js, now, say};
use glint_win::collation::Collator;
use std::collections::HashSet;
use std::rc::Rc;

/// The most choices of a field.
const MOST_CHOICES: usize = 1_000;

/// Which one is kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Keeps {
    /// The one that was changed first.
    Oldest,
    /// The one that was changed last.
    Newest,
    /// The one with the shortest path.
    Shortest,
    /// The one in a folder, or the oldest where none is in it.
    Folder,
}

impl Keeps {
    const ALL: [Self; 4] = [Self::Oldest, Self::Newest, Self::Shortest, Self::Folder];

    /// What it is called where it is kept.
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::Oldest => "oldest",
            Self::Newest => "newest",
            Self::Shortest => "shortest",
            Self::Folder => "folder",
        }
    }

    /// The one that is kept so.
    #[must_use]
    pub fn of(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|keeps| keeps.id() == id)
    }

    fn label(self) -> String {
        match self {
            Self::Oldest => say!("The oldest"),
            Self::Newest => say!("The newest"),
            Self::Shortest => say!("The one with the shortest path"),
            Self::Folder => say!("The one in a folder"),
        }
    }
}

/// Which of several copies is kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rule {
    /// Which one.
    pub keeps: Keeps,
    /// The path of the folder in which copies are kept.
    pub folder: String,
}

/// Has other copies kept from now on.
pub type SetsRule = Rc<dyn Fn(Rule) -> Going<Done>>;

impl Rule {
    /// The copies in its order: the first is the one to keep.
    #[must_use]
    pub fn in_order(&self, copies: &[File]) -> Vec<File> {
        let inside = Inside::of(&self.folder);
        let about = |file: &File| {
            let is_elsewhere = self.keeps == Keeps::Folder && !inside.has(&file.path);
            (is_elsewhere, js::length(&file.path), file.clone())
        };
        let mut each: Vec<(bool, usize, File)> = copies.iter().map(about).collect();
        each.sort_by(
            |(is_elsewhere, length, one), (is_other_elsewhere, other_length, other)| {
                let by_age = one.modified.total_cmp(&other.modified);
                let by_length = length.cmp(other_length);
                let order = match self.keeps {
                    Keeps::Oldest => by_age,
                    Keeps::Newest => by_age.reverse(),
                    Keeps::Shortest => by_length,
                    Keeps::Folder => is_elsewhere.cmp(is_other_elsewhere),
                };
                // Copies often are as old as what they were made of, but "Cat - Copy.jpg" is longer than "Cat.jpg".
                let order = order.then(by_age).then(by_length);
                order.then_with(|| js::order(&one.path, &other.path))
            },
        );
        each.into_iter().map(|(_, _, file)| file).collect()
    }

    /// The fields for it, for `copies` that were found below these `folders`.
    #[must_use]
    pub fn fields(&self, copies: &[Vec<File>], folders: &Folders, sets: &SetsRule) -> Vec<Block> {
        let all = Keeps::ALL.map(|keeps| (keeps.id().to_owned(), keeps.label()));
        let rule = self.clone();
        let keep = ui::choice(say!("Keep"), self.keeps.id(), all.into()).on_text(does!([sets, rule] | id: String | {
            let keeps = Keeps::of(&id).unwrap_or(rule.keeps);
            sets(Rule { keeps, ..rule }).await
        }));
        if self.keeps != Keeps::Folder {
            return vec![keep.into()];
        }
        let places = self.places(copies, folders).into_iter();
        let places = places.map(|path| {
            let label = folders.shortened(&path);
            (path, label)
        });
        let folder = ui::choice(say!("Folder"), &self.folder, places.collect())
            .more("hint", say!("Where none is in it, the oldest is kept"));
        let folder = folder.on_text(does!([sets, rule] | folder: String | {
            sets(Rule { folder, ..rule }).await
        }));
        vec![keep.into(), folder.into()]
    }

    /// The folders that can be chosen: those that have copies in them or below them, down from the chosen `folders`.
    fn places(&self, copies: &[Vec<File>], folders: &Folders) -> Vec<String> {
        let mut known: HashSet<&str> = HashSet::new();
        let mut places: Vec<&str> = Vec::new();
        let chosen = folders.each.iter().map(|folder| folder.path.as_str());
        for path in std::iter::once(self.folder.as_str()).chain(chosen) {
            if known.insert(path) {
                places.push(path);
            }
        }
        for file in copies.iter().flatten() {
            let mut path = file.parent();
            while !known.contains(path) && folders.have(path) {
                known.insert(path);
                places.push(path);
                path = path.rsplit_once('\\').map_or("", |(folder, _)| folder);
            }
        }
        places.truncate(MOST_CHOICES);
        match Collator::of(&now::app().region) {
            Some(order) => places.sort_by_cached_key(|path| order.key(path)),
            None => places.sort_unstable(),
        }
        places.into_iter().map(str::to_owned).collect()
    }
}
