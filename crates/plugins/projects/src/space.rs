//! Measures what the tools of projects can make again. What Git keeps isn't among that: somebody wanted it to stay.

use crate::repository::kept_in;
use crate::scan::{Build, Found};
use crate::there::{Seen, find_out};
use glint_plugin::fault::Done;
use glint_plugin::files::Item;
use glint_plugin::run;
use std::cell::RefCell;
use std::rc::Rc;

/// A folder that can go, and how many bytes are in it.
#[derive(Debug, Clone, PartialEq)]
pub struct Folder {
    /// The folder.
    pub item: Item,
    /// How many bytes are in it.
    pub size: f64,
}

/// What one tool can make again in a project.
#[derive(Debug, PartialEq)]
pub struct Spare {
    /// The project's folder.
    pub path: String,
    /// The folder that it was found below.
    pub root: Rc<Item>,
    /// The tool.
    pub by: &'static str,
    /// What isn't gone yet.
    pub folders: RefCell<Vec<Folder>>,
    /// When a file of the project or one of these folders was changed last, in milliseconds since 1970.
    pub changed: f64,
    /// Whether that is more than a month ago.
    pub is_old: bool,
}

impl Spare {
    /// How many bytes that is.
    #[must_use]
    pub fn size(&self) -> f64 {
        self.folders.borrow().iter().map(|folder| folder.size).sum()
    }
}

/// What can go of one or several projects, as far as that is known.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Space {
    /// What can go.
    pub spares: Vec<Rc<Spare>>,
    /// The projects with something of which nobody can tell whether Git keeps it.
    pub unsure: Vec<String>,
}

impl Space {
    /// Adds what is known of another project.
    pub fn add(&mut self, other: Self) {
        self.spares.extend(other.spares);
        self.unsure.extend(other.unsure);
    }
}

/// The space of several projects, and whether that is all there is.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Known {
    /// What can go of them.
    pub space: Space,
    /// Whether all of them were looked at.
    pub is_all: bool,
    /// Whether Git is on this PC.
    pub has_git: bool,
}

const MONTH: f64 = 30.0 * 24.0 * 60.0 * 60.0 * 1000.0;

/// How many bytes all of these have.
#[must_use]
pub fn size_of(spares: &[Rc<Spare>]) -> f64 {
    spares.iter().map(|spare| spare.size()).sum()
}

/// Puts those together that have the same `key`, in the order in which each comes first.
fn groups<'a, K: PartialEq>(builds: &[&'a Build], key: impl Fn(&'a Build) -> K) -> Vec<(K, Vec<&'a Build>)> {
    let mut groups: Vec<(K, Vec<&Build>)> = Vec::new();
    for &build in builds {
        let own = key(build);
        match groups.iter_mut().find(|(other, _)| *other == own) {
            Some((_, some)) => some.push(build),
            None => groups.push((own, vec![build])),
        }
    }
    groups
}

/// Finds out what can go of a project.
pub async fn measure(found: &Found, has_git: bool) -> Done<Space> {
    let (root, mut space) = (&found.root, Space::default());
    let all: Vec<&Build> = found.builds.iter().collect();
    let mut sure: Vec<&Build> = Vec::new();
    for (repository_at, some) in groups(&all, |build| build.repository_at.as_deref()) {
        let kept = if has_git {
            // Where none was seen, one can still begin above the folder that was looked through.
            let at = repository_at.unwrap_or(&found.path);
            match find_out(root, at, kept_in(at, repository_at.is_some())).await? {
                Seen::Gone => continue,
                Seen::Known(kept) => kept,
                Seen::Unreadable => None,
            }
        } else {
            repository_at.is_none().then(Default::default)
        };
        let Some(kept) = kept else {
            space.unsure = vec![found.path.clone()];
            continue;
        };
        // A folder that Git keeps nothing of can be that of a program, which somebody unpacked between their own.
        sure.extend(
            some.into_iter()
                .filter(|Build { item, made, .. }| !kept.has(&item.path) && (made.is_sure || kept.has(item.parent()))),
        );
    }
    for (by, some) in groups(&sure, |build| build.made.by) {
        let mut folders = Vec::new();
        for Build { item, .. } in &some {
            let size = bytes_in(item, root).await?;
            if size > 0.0 {
                folders.push(Folder {
                    item: item.clone(),
                    size,
                });
            }
        }
        let changed = some
            .iter()
            .map(|build| build.item.modified)
            .fold(found.worked, f64::max);
        space.spares.push(Rc::new(Spare {
            path: found.path.clone(),
            root: Rc::clone(root),
            by,
            folders: RefCell::new(folders),
            changed,
            is_old: changed < run::date() - MONTH,
        }));
    }
    Ok(space)
}

/// How many bytes are in a `folder`. A tool that is at work can have deleted it by now.
async fn bytes_in(folder: &Item, root: &Item) -> Done<f64> {
    Ok(match find_out(root, &folder.path, folder.total()).await? {
        Seen::Known((size, _)) => size,
        Seen::Gone | Seen::Unreadable => 0.0,
    })
}
