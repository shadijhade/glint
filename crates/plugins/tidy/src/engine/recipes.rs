//! The recipes that are there from the beginning.

use super::clean::polished;
use super::clusters::clusters;
use super::kinds::{Kind, broad_kind_of, is_unfinished, kind_of};
use super::names::{folder_named, is_protected};
use super::{Action, Options, Proposal, Recipe, Scope, Shelves};
use glint_plugin::files::Item;
use glint_plugin::{js, run, say};
use std::collections::HashSet;
use std::rc::Rc;

/// How many milliseconds a day has.
const DAY: f64 = 86_400_000.0;

/// How many days ago a file was changed.
#[must_use]
pub fn age_of(item: &Item, now: f64) -> f64 {
    ((now - item.modified) / DAY).max(0.0)
}

impl Scope {
    fn proposal(&self, begin: &str, item: &Rc<Item>, action: Action, reason: String) -> Proposal {
        Proposal {
            id: format!("{begin}:{}", item.path),
            item: Rc::clone(item),
            base: Rc::clone(&self.base),
            action,
            folder: String::new(),
            to_name: item.name.clone(),
            reason,
            shell: None,
        }
    }

    fn moved(&self, begin: &str, item: &Rc<Item>, folder: &str, reason: String) -> Proposal {
        Proposal {
            folder: self.folders.as_there(folder),
            ..self.proposal(begin, item, Action::Move, reason)
        }
    }

    /// The files that may be moved.
    fn free(&self) -> impl Iterator<Item = &Rc<Item>> {
        self.files.iter().filter(|item| !is_protected(&item.name))
    }
}

/// What a recipe would do.
#[must_use]
pub fn proposals_of(recipe: Recipe, scope: &Scope, options: &Options) -> Vec<Proposal> {
    let now = run::date();
    match recipe {
        Recipe::Downloads => downloads(scope, options, now),
        Recipe::Clusters => topics(scope, options),
        Recipe::Timeline => timeline(scope, options, now),
        Recipe::Polish => scope
            .files
            .iter()
            .filter_map(|item| {
                Some(Proposal {
                    to_name: polished(item, options)?,
                    ..scope.proposal("polish", item, Action::Rename, say!("Cleaned name"))
                })
            })
            .collect(),
        Recipe::Kind => scope
            .free()
            .map(|item| {
                let kind = broad_kind_of(item);
                scope.moved("kind", item, kind.folder(), kind.label())
            })
            .collect(),
        Recipe::Extension => scope.free().map(|item| by_type(scope, item)).collect(),
        Recipe::Unbox => unboxed(scope),
        Recipe::Spring => spring(scope, options, now),
    }
}

/// Each file goes where files of its kind belong, and what was never finished to the Recycle Bin.
fn downloads(scope: &Scope, options: &Options, now: f64) -> Vec<Proposal> {
    let proposals = scope.free().filter_map(|item| {
        let kind = kind_of(item);
        if kind == Kind::Unfinished {
            // What is a day old isn't on its way any more.
            let is_over = options.recycles_unfinished && age_of(item, now) >= 1.0;
            let reason = say!("Unfinished download or temp file");
            return is_over.then(|| scope.proposal("dl", item, Action::Recycle, reason));
        }
        let (year, month, _) = js::day(item.modified);
        let folder = match kind {
            Kind::Screenshot if options.splits_years => format!("{}\\{year}-{month:02}", kind.folder()),
            Kind::Paperwork if options.splits_years => format!("{}\\{year}", kind.folder()),
            _ => kind.folder().to_owned(),
        };
        Some(scope.moved("dl", item, &folder, kind.label()))
    });
    proposals.collect()
}

/// Files that have their first words in common go into a folder of that name.
fn topics(scope: &Scope, options: &Options) -> Vec<Proposal> {
    let files: Vec<Rc<Item>> = scope.free().filter(|item| !is_unfinished(item)).cloned().collect();
    let folders = clusters(&files, &scope.folders, options.least_of_topic);
    let proposals = files.iter().zip(folders).filter_map(|(item, folder)| {
        let folder = folder?;
        let reason = say!("Topic: {topic}", topic = &folder);
        Some(Proposal {
            folder,
            ..scope.proposal("cluster", item, Action::Move, reason)
        })
    });
    proposals.collect()
}

/// Files go into folders by when they were changed.
fn timeline(scope: &Scope, options: &Options, now: f64) -> Vec<Proposal> {
    let (this_year, _, _) = js::day(now);
    let proposals = scope.free().filter_map(|item| {
        let age = age_of(item, now);
        if options.older_than_days > 0.0 && age < options.older_than_days {
            return None;
        }
        let (year, month, _) = js::day(item.modified);
        let modified = || say!("Modified in {year}", year = year.to_string());
        let (folder, reason) = match options.shelves {
            Shelves::YearAndFullMonth => (format!("{year}\\{year}-{month:02}"), modified()),
            Shelves::YearAndMonth => (format!("{year}\\{month:02}"), modified()),
            Shelves::Year => (year.to_string(), modified()),
            Shelves::Ages if age <= 7.0 => ("This week".to_owned(), say!("Changed in the last 7 days")),
            Shelves::Ages if age <= 30.0 => ("This month".to_owned(), say!("Changed in the last 30 days")),
            Shelves::Ages if year == this_year => ("Earlier this year".to_owned(), say!("Earlier this year")),
            Shelves::Ages => (format!("Archive\\{year}"), say!("From {year}", year = year.to_string())),
        };
        Some(scope.moved("time", item, &folder, reason))
    });
    proposals.collect()
}

/// Files go into a folder for each type: `PDF`.
fn by_type(scope: &Scope, item: &Rc<Item>) -> Proposal {
    let kind = item.kind();
    let (folder, reason) = if kind.is_empty() {
        ("No extension".to_owned(), say!("No extension"))
    } else {
        (folder_named(&kind.to_uppercase()), format!(".{kind}"))
    };
    let folder = if folder.is_empty() { "Other" } else { &folder };
    scope.moved("ext", item, folder, reason)
}

/// Single files come out of their folders, which go.
fn unboxed(scope: &Scope) -> Vec<Proposal> {
    let proposals = scope.wrappers.iter().map(|wrapper| {
        let name = &wrapper.folder.name;
        let reason = if wrapper.depth > 1 {
            say!("Nested wrapper ({name})", name = name)
        } else {
            say!("Single-file wrapper ({name})", name = name)
        };
        Proposal {
            shell: Some(Rc::clone(&wrapper.folder)),
            ..scope.proposal("unbox", &wrapper.inner, Action::Move, reason)
        }
    });
    proposals.collect()
}

/// What nobody needs any more goes: copies, what was never finished, old installers and empty folders.
fn spring(scope: &Scope, options: &Options, now: f64) -> Vec<Proposal> {
    let files = scope.free().filter_map(|item| {
        let age = age_of(item, now);
        let reason = if let Some(original) = scope.copies.get(&item.path) {
            say!("Identical copy of {name}", name = original)
        } else if is_unfinished(item) && age >= 1.0 {
            say!("Unfinished download or temp file")
        } else if kind_of(item) == Kind::Installer && age >= options.old_installer_days {
            say!("Installer older than {n} days", n = age.floor())
        } else {
            return None;
        };
        Some((item, reason))
    });
    let folders = scope.empty.iter().map(|folder| (folder, say!("Empty folder")));
    let mut seen = HashSet::new();
    files
        .chain(folders)
        .filter(|(item, _)| seen.insert(item.path.clone()))
        .map(|(item, reason)| scope.proposal("spring", item, Action::Recycle, reason))
        .collect()
}
