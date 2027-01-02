//! The list in which the person ticks what goes into a commit, and beside it what is different in a file.

use crate::diff::{of_change, show_differences};
use crate::git::Came;
use crate::listing::{Listing, list_changes};
use crate::repository::{Repository, on_disk, written};
use crate::status::{Change, DELETED, Group, Status, chip_of, path_of};
use glint_plugin::fault::Done;
use glint_plugin::page::{Block, ListOf, Pick, Stands, ui};
use glint_plugin::{does, say};
use std::cell::{Ref, RefCell};
use std::collections::HashSet;
use std::rc::Rc;

/// As many rows as a table shows.
const MOST_ROWS: usize = 5_000;

/// The changes that are ticked, in the order in which the person did that. Git gets their paths in that one.
#[derive(Debug, Default)]
pub struct Ticked {
    order: Vec<Rc<Change>>,
    known: HashSet<*const Change>,
}

impl Ticked {
    /// These, each of them once.
    fn of(changes: impl IntoIterator<Item = Rc<Change>>) -> Self {
        let mut ticked = Self::default();
        ticked.add_all(changes);
        ticked
    }

    fn add_all(&mut self, changes: impl IntoIterator<Item = Rc<Change>>) {
        for change in changes {
            if self.known.insert(Rc::as_ptr(&change)) {
                self.order.push(change);
            }
        }
    }

    /// Takes one out, and says whether it was ticked.
    fn take(&mut self, change: &Rc<Change>) -> bool {
        let was_there = self.known.remove(&Rc::as_ptr(change));
        if was_there {
            self.order.retain(|other| !Rc::ptr_eq(other, change));
        }
        was_there
    }

    /// Whether this one is ticked.
    #[must_use]
    pub fn has(&self, change: &Rc<Change>) -> bool {
        self.known.contains(&Rc::as_ptr(change))
    }

    /// All of them.
    #[must_use]
    pub fn all(&self) -> &[Rc<Change>] {
        &self.order
    }
}

/// The list.
pub struct Choice {
    repository: Repository,
    listing: RefCell<Listing>,
    ticked: RefCell<Ticked>,
    /// The new folders of which each file is listed.
    opened: RefCell<HashSet<String>>,
    differences: RefCell<Block>,
}

impl Choice {
    /// A list with nothing in it yet.
    #[must_use]
    pub fn of(repository: &Repository) -> Rc<Self> {
        Rc::new(Self {
            repository: repository.clone(),
            listing: RefCell::default(),
            ticked: RefCell::default(),
            opened: RefCell::default(),
            differences: RefCell::new(Block::Nothing),
        })
    }

    /// What is listed.
    pub fn listing(&self) -> Ref<'_, Listing> {
        self.listing.borrow()
    }

    /// What is ticked of that.
    pub fn ticked(&self) -> Ref<'_, Ticked> {
        self.ticked.borrow()
    }

    /// Ticks these, and no others.
    pub fn tick(&self, changes: impl IntoIterator<Item = Rc<Change>>) {
        self.ticked.replace(Ticked::of(changes));
    }

    /// Takes what is ticked on the page, which doesn't show all of a long list.
    fn tick_shown(&self, changes: Vec<Rc<Change>>) {
        let unseen: Vec<Rc<Change>> = {
            let (listing, ticked) = (self.listing.borrow(), self.ticked.borrow());
            let rest = listing.changes.iter().skip(MOST_ROWS);
            rest.filter(|change| ticked.has(change)).cloned().collect()
        };
        self.tick(changes.into_iter().chain(unseen));
    }

    /// Lists what there is now at the paths. What was ticked and is as it was stays ticked.
    pub async fn take(&self, status: &Status, paths: &[String]) -> Came {
        let before: HashSet<Rc<Change>> = self.ticked.borrow().order.iter().cloned().collect();
        let opened = self.opened.borrow().clone();
        let listing = list_changes(&self.repository, status, paths, |path| opened.contains(path)).await?;
        let same: Vec<Rc<Change>> = listing
            .changes
            .iter()
            .filter(|change| before.contains(*change))
            .cloned()
            .collect();
        self.listing.replace(listing);
        self.tick(same);
        Ok(())
    }

    /// Shows what is different in a file, or the files of a new folder.
    async fn open(&self, change: Rc<Change>) -> Done {
        let Some(files) = &change.files else {
            let head = ui::text(format!("**{}**", ui::put(&written(&change.path))));
            let differences = show_differences(&self.repository, &of_change(&change)).await?;
            self.differences.replace(vec![head, differences].into());
            return Ok(());
        };
        // The files of a new folder take its place, so that each can be ticked.
        let inside: Vec<Rc<Change>> = files.iter().map(|file| Rc::new(change.of_file(file))).collect();
        let mut listing = self.listing.borrow_mut();
        if let Some(place) = listing.changes.iter().position(|other| Rc::ptr_eq(other, &change)) {
            listing.changes.splice(place..=place, inside.iter().cloned());
        }
        let mut ticked = self.ticked.borrow_mut();
        if ticked.take(&change) {
            ticked.add_all(inside);
        }
        self.opened.borrow_mut().insert(change.path.clone());
        Ok(())
    }

    /// As a page has it. `more` says what else can be done with one of the changes.
    pub fn show(self: &Rc<Self>, more: impl FnOnce(ListOf<Rc<Change>>) -> ListOf<Rc<Change>>) -> Block {
        let listing = self.listing.borrow();
        let changes = &listing.changes;
        if changes.is_empty() {
            return ui::note(say!("Nothing has changed here since the last commit"));
        }
        let gone = changes.iter().filter(|change| change.kind == DELETED);
        let gone: HashSet<&str> = gone.map(|change| &*change.path).collect();
        let (choice, ticked) = (Rc::clone(self), self.ticked.borrow());
        let table = ui::table(changes.clone())
            .column(say!("File"), |change| name_of_row(change))
            .column(say!("Change"), |change| chip_of(&**change))
            .pick(Pick::Many)
            .picked(|change| ticked.has(change))
            .on_change(does!(
                [choice] | changes | {
                    choice.tick_shown(changes);
                    Ok(())
                }
            ))
            .on_open(does!([choice] | change | { choice.open(change).await }))
            .group(|change| match change.group {
                Group::Conflict => say!("In conflict"),
                Group::Staged => say!("Staged"),
                Group::Changed => say!("Changed"),
                Group::New => say!("New"),
            })
            .stands(|change| {
                let path = &*change.path;
                let place = on_disk(&self.repository, path.strip_suffix('/').unwrap_or(path));
                let stands = if change.files.is_some() {
                    Stands::folder(place)
                } else {
                    Stands::at(place)
                };
                (!gone.contains(path)).then_some(stands)
            });
        let table = more(table).into();
        match &*self.differences.borrow() {
            Block::Nothing => vec![table, ui::text(say!("Open a file to see what is different in it"))].into(),
            differences => ui::columns(vec![vec![table], vec![differences.clone()]]),
        }
    }
}

fn name_of_row(change: &Change) -> String {
    match &change.files {
        Some(files) => say!("{path} ({n} files)", path = written(&change.path), n = files.len()),
        None => path_of(change),
    }
}
