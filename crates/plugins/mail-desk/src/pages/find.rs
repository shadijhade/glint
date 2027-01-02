//! Finds the messages in the files that the person chose, and in the folders among them.

use super::batch::{AT_ONCE, Failures};
use crate::boxes::entries::{Entries, Entry, MOST_ENTRIES, What, add_box};
use glint_plugin::fault::Done;
use glint_plugin::files::{Finds, Found, Item, find};
use glint_plugin::run;
use std::cell::RefCell;
use std::collections::HashSet;
use std::pin::Pin;
use std::rc::Rc;
use std::slice::Iter;

/// The types of files that are a message each.
pub const MESSAGES: [&str; 4] = ["eml", "emlx", "msg", "oft"];

/// Whether a file is a mailbox.
#[must_use]
pub fn is_box(item: &Item) -> bool {
    matches!(item.kind().as_str(), "mbox" | "mbx")
}

/// All that has messages. Outlook packs some of them as "winmail.dat", and Windows puts a number behind a second one.
const MAIL: Finds<'static> = Finds {
    names: &["winmail*.dat"],
    types: &["eml", "emlx", "msg", "oft", "mbox", "mbx", "p7m"],
    skip: &[],
};

/// The chosen files, and what is wanted in the chosen folders, each of them once.
pub struct Files<'a> {
    left: Iter<'a, Item>,
    wanted: Finds<'a>,
    /// What is found in the folder that it is at.
    found: Option<Found>,
    seen: HashSet<String>,
    failures: &'a Failures,
}

impl<'a> Files<'a> {
    /// Those of the `items`. The `failures` hear of the folders that can't be read.
    #[must_use]
    pub fn of(items: &'a [Item], wanted: Finds<'a>, failures: &'a Failures) -> Self {
        Self {
            left: items.iter(),
            wanted,
            found: None,
            seen: HashSet::new(),
            failures,
        }
    }

    /// The next one, and nothing once there is no more.
    async fn next(&mut self) -> Done<Option<Rc<Item>>> {
        loop {
            let file = match &mut self.found {
                Some(found) => {
                    let file = found.next().await?;
                    for (folder, why) in found.missed.drain(..) {
                        self.failures.note(What::File(Rc::new(folder)), &why);
                    }
                    if file.is_none() {
                        self.found = None;
                        continue;
                    }
                    file
                }
                None => match self.left.next() {
                    Some(item) if item.is_folder => {
                        self.found = Some(find(item, self.wanted).await?);
                        continue;
                    }
                    item => item.cloned(),
                },
            };
            let Some(file) = file else { return Ok(None) };
            if !file.is_folder && self.seen.insert(file.path.clone()) {
                return Ok(Some(Rc::new(file)));
            }
        }
    }

    /// The next few of them, which are read at once.
    pub async fn some(&mut self) -> Done<Vec<Rc<Item>>> {
        let mut some = Vec::new();
        while some.len() < AT_ONCE
            && let Some(file) = self.next().await?
        {
            some.push(file);
        }
        Ok(some)
    }
}

/// Does the `work` for all of `things` side by side, and gives what comes of it in their order.
pub async fn at_once<Of, Result>(things: &[Of], work: impl AsyncFn(&Of) -> Result) -> Vec<Result> {
    type Work<'a, Result> = Pin<Box<dyn Future<Output = Result> + 'a>>;
    let works = things.iter().map(|thing| Box::pin(work(thing)) as Work<'_, Result>);
    run::all(works.collect()).await
}

/// Adds all messages in the chosen files and folders to the `entries`. `watch` is called after each step.
pub async fn gather(items: &[Item], entries: &Entries, failures: &Failures, watch: impl AsyncFn() -> Done) -> Done {
    let boxes: RefCell<Vec<Rc<Item>>> = RefCell::default();
    let mut files = Files::of(items, MAIL, failures);
    'all: loop {
        let some = files.some().await?;
        if some.is_empty() {
            break;
        }
        let read = async |file: &Rc<Item>| {
            if is_box(file) {
                boxes.borrow_mut().push(Rc::clone(file));
                return Ok(None);
            }
            failures.tried(What::File(Rc::clone(file)), Entry::of(file)).await
        };
        for entry in at_once(&some, read).await {
            if let Some(entry) = entry? {
                entries.borrow_mut().push(Rc::new(entry));
            }
            if entries.borrow().len() >= MOST_ENTRIES {
                break 'all;
            }
            watch().await?;
        }
    }
    for item in boxes.into_inner() {
        let work = add_box(&item, entries, async |_| watch().await);
        failures.tried(What::File(Rc::clone(&item)), work).await?;
    }
    Ok(())
}
