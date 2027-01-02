//! What there is to do for sending files to a server.

use super::work::{Job, Progress};
use crate::names::Names;
use crate::parallel::Once;
use crate::reasons::Came;
use crate::remote::{Entry, Remote};
use glint_plugin::files::Item;
use glint_plugin::say;
use glint_plugin::talk::Going;
use std::fmt;
use std::rc::Rc;

/// What to do with a file whose name is taken on the server.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WhenTaken {
    /// The new one gets another name.
    #[default]
    Both,
    /// The new one takes the place of the old one.
    Replace,
    /// The old one stays, and the new one isn't sent.
    Skip,
}

impl fmt::Display for WhenTaken {
    /// By what a page knows it.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Both => "both",
            Self::Replace => "replace",
            Self::Skip => "skip",
        })
    }
}

/// A folder on the server that something goes into.
struct Into {
    path: String,
    /// Its name below the one that the person chose, with a `/` at its end. That one has none itself.
    name: String,
    /// The folder that it is in. The one that the person chose has none.
    parent: Option<Rc<Self>>,
    /// Whether it is there already, so that nothing has to be made.
    is_there: bool,
    /// Whether there is nothing to go into it.
    is_empty: bool,
    made: Once<()>,
}

impl Into {
    /// Makes it, if it isn't there yet.
    fn make(self: Rc<Self>, remote: Remote) -> Going<Came> {
        Box::pin(async move {
            let Some(parent) = &self.parent else { return Ok(()) };
            let make = || async {
                Rc::clone(parent).make(remote.clone()).await?;
                if !self.is_there && (remote.needs_folders() || self.is_empty) {
                    remote.make_folder(&self.path).await?;
                }
                Ok(())
            };
            self.made.get(make).await
        })
    }
}

/// What is to be sent.
pub struct Uploads<'a> {
    remote: &'a Remote,
    when_taken: WhenTaken,
    progress: &'a Progress,
    /// What sends it.
    pub jobs: Vec<Job>,
    /// How many files are left out as their names are taken.
    pub skipped: usize,
}

/// What sends the `items` into the folder at `path`.
///
/// # Errors
///
/// As whatever is asked of a server, and when a folder here can't be read.
pub async fn uploads<'a>(
    remote: &'a Remote,
    items: &[Item],
    path: &str,
    when_taken: WhenTaken,
    progress: &'a Progress,
) -> Came<Uploads<'a>> {
    let mut all = Uploads {
        remote,
        when_taken,
        progress,
        jobs: Vec::new(),
        skipped: 0,
    };
    let into = Into {
        path: path.to_owned(),
        name: String::new(),
        parent: None,
        is_there: true,
        is_empty: false,
        made: Once::default(),
    };
    let entries = remote.listed(path).await?;
    all.send(items.to_vec(), Rc::new(into), entries).await?;
    Ok(all)
}

impl Uploads<'_> {
    /// Sends the `items` into a folder that has these `entries` already.
    fn send(
        &mut self,
        items: Vec<Item>,
        into: Rc<Into>,
        entries: Vec<Entry>,
    ) -> std::pin::Pin<Box<dyn Future<Output = Came> + '_>> {
        Box::pin(async move {
            let mut before = Names::of(entries.clone());
            let mut taken = Names::of(entries);
            for item in items {
                let is_folder = item.is_folder;
                // What came from here a moment ago isn't replaced: two files can have one name when they are from two
                // folders.
                let old = before.take(&item.name).filter(|old| old.is_folder == is_folder);
                if old.is_some() && !is_folder && self.when_taken == WhenTaken::Skip {
                    self.skipped += 1;
                    continue;
                }
                // A folder never takes the place of a file, or a file that of a folder.
                let old = old.filter(|_| self.when_taken != WhenTaken::Both);
                let goes_there = old.is_some();
                let (name, path) = if let Some(old) = old {
                    (old.name, old.path)
                } else {
                    let name = taken.free(&item.name, is_folder);
                    let path = self.remote.child_of(&into.path, &name, is_folder);
                    (name, path)
                };
                taken.add(Entry {
                    name: name.clone(),
                    path: path.clone(),
                    is_folder,
                    ..Entry::default()
                });
                let whole = format!("{}{name}", into.name);
                if !is_folder {
                    self.jobs.push(file_job(item, whole, path, &into, !goes_there));
                } else if item.is_link && !into.name.is_empty() {
                    self.jobs.push(Job::link(whole));
                } else {
                    self.send_folder(&item, whole, path, &into, goes_there).await?;
                }
            }
            let far = say!("{n} files and folders so far", n = self.jobs.len());
            Ok(self.progress.words(&far).await?)
        })
    }

    async fn send_folder(
        &mut self,
        folder: &Item,
        name: String,
        path: String,
        into: &Rc<Into>,
        is_there: bool,
    ) -> Came {
        let items = folder.list().await?;
        let below = Rc::new(Into {
            name: format!("{name}/"),
            parent: Some(Rc::clone(into)),
            is_there,
            is_empty: items.is_empty(),
            made: Once::default(),
            path: path.clone(),
        });
        let makes = Rc::clone(&below);
        self.jobs
            .push(Job::folder(name, move |remote| Rc::clone(&makes).make(remote)));
        let entries = if is_there {
            self.remote.listed(&path).await?
        } else {
            Vec::new()
        };
        self.send(items, below, entries).await
    }
}

fn file_job(item: Item, name: String, path: String, into: &Rc<Into>, is_new: bool) -> Job {
    let into = Rc::clone(into);
    Job::new(name, Some(item.size), move |remote, sent| {
        let (into, item, path) = (Rc::clone(&into), item.clone(), path.clone());
        async move {
            into.make(remote.clone()).await?;
            remote.write(&path, &item, &sent, is_new).await
        }
    })
}
