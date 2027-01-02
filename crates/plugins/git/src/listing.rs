//! The changes at what the person chose, as a page lists them.

use crate::git::{Came, ask};
use crate::repository::Repository;
use crate::status::{Change, Status};
use std::collections::HashSet;
use std::rc::Rc;

/// The changes that a page lists.
#[derive(Debug, Clone, Default)]
pub struct Listing {
    /// Each of them.
    pub changes: Vec<Rc<Change>>,
    /// How many changes there are in other places of the repository.
    pub elsewhere: usize,
    /// The new folders that are left out, as each of them is a repository of its own.
    pub inner: Vec<String>,
}

/// The changes at the `paths`, group by group. A new folder is one change with all its files, unless it is among those that
/// are `opened`: then each file is one.
pub async fn list_changes(
    repository: &Repository,
    status: &Status,
    paths: &[String],
    opened: impl Fn(&str) -> bool,
) -> Came<Listing> {
    let changes = &status.changes;
    let is_chosen = |path: &str| {
        let is_in = |one: &String| {
            let rest = path.strip_prefix(&**one);
            one.is_empty() || rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        };
        paths.iter().any(is_in)
    };
    let has_folders = changes.iter().any(|change| change.path.ends_with('/'));
    let news = if has_folders {
        let asked = ask(&repository.root, ["ls-files", "-z", "--others", "--exclude-standard"]);
        asked.words().await?
    } else {
        Vec::new()
    };
    let mut listing = Listing::default();
    // A file that was moved from there can have changed after that, too.
    let is_moved = |change: &&Rc<Change>| change.from.as_deref().is_some_and(is_chosen);
    let moved: HashSet<&str> = changes.iter().filter(is_moved).map(|change| &*change.path).collect();
    for change in changes {
        let path = &change.path;
        let is_whole = is_chosen(path) || moved.contains(&**path);
        if !path.ends_with('/') {
            if is_whole {
                listing.changes.push(Rc::clone(change));
            } else {
                listing.elsewhere += 1;
            }
            continue;
        }
        let inside = news.iter().filter(|file| file.starts_with(&**path) && is_chosen(file));
        // Of a repository in this one, Git says only where it is.
        let (inner, files): (Vec<String>, Vec<String>) = inside.cloned().partition(|file| file.ends_with('/'));
        if inner.is_empty() && files.is_empty() {
            listing.elsewhere += 1;
        } else if is_whole && !opened(path) {
            if !files.is_empty() {
                let files = Some(files);
                listing.changes.push(Rc::new(Change {
                    files,
                    ..Change::clone(change)
                }));
            }
        } else {
            listing
                .changes
                .extend(files.into_iter().map(|file| Rc::new(change.of_file(file))));
        }
        listing.inner.extend(inner);
    }
    listing.changes.sort_by_key(|change| change.group);
    Ok(listing)
}
