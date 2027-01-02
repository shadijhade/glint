//! Reads many files, a few at once.

use super::files::File;
use glint_plugin::fault::{Done, Fault};
use glint_plugin::run;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::future::Future;

/// How many files are read at once.
const AT_ONCE: usize = 6;

/// Files and folders that weren't read: something is wrong with them, or they are only online. Each is there once, in the
/// order in which that was found.
#[derive(Debug, Clone, Default)]
pub struct Unread {
    each: Vec<File>,
    known: HashSet<File>,
}

impl Unread {
    /// This one wasn't read either.
    pub fn add(&mut self, file: File) {
        if self.known.insert(file.clone()) {
            self.each.push(file);
        }
    }

    /// Whether this one wasn't read.
    #[must_use]
    pub fn has(&self, file: &File) -> bool {
        self.known.contains(file)
    }

    /// Whether all were.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.each.is_empty()
    }

    /// Those that weren't.
    #[must_use]
    pub fn each(&self) -> &[File] {
        &self.each
    }
}

/// Calls `read` for each of the `files`, but not for those that are only online: that would download them.
pub async fn read_each<F>(files: &[File], unread: &RefCell<Unread>, read: impl Fn(File) -> F) -> Done
where
    F: Future<Output = Done>,
{
    // Once one of them has ended with a fault, no other begins.
    let fault = RefCell::new(None);
    run::each(files.to_vec(), AT_ONCE, |_, file| {
        let (fault, read) = (&fault, &read);
        async move {
            if fault.borrow().is_some() {
                return;
            }
            let is_read = if file.is_online {
                Ok(false)
            } else {
                goes_well(read(file.clone()).await)
            };
            match is_read {
                Ok(true) => {}
                Ok(false) => unread.borrow_mut().add(file),
                Err(why) => {
                    fault.borrow_mut().get_or_insert(why);
                }
            }
        }
    })
    .await;
    fault.into_inner().map_or(Ok(()), Err)
}

/// Puts files into groups by what `read` gives for each of them, but for those that can't be read. They stay in their order,
/// whichever was read first.
pub async fn groups_by<F>(files: &[File], unread: &RefCell<Unread>, read: impl Fn(File) -> F) -> Done<Vec<Vec<File>>>
where
    F: Future<Output = Done<String>>,
{
    let keys = RefCell::new(HashMap::new());
    read_each(files, unread, |file| {
        let (keys, reads) = (&keys, read(file.clone()));
        async move {
            let key = reads.await?;
            keys.borrow_mut().insert(file, key);
            Ok(())
        }
    })
    .await?;
    let mut keys = keys.into_inner();
    let known = files.iter().filter_map(|file| Some((keys.remove(file)?, file.clone())));
    Ok(grouped(known))
}

/// Things in groups by their keys, in their order, and that of the first of each group.
pub(super) fn grouped<K: Eq + std::hash::Hash, T>(each: impl IntoIterator<Item = (K, T)>) -> Vec<Vec<T>> {
    let mut places = HashMap::new();
    let mut groups: Vec<Vec<T>> = Vec::new();
    for (key, one) in each {
        let place = *places.entry(key).or_insert(groups.len());
        match groups.get_mut(place) {
            Some(group) => group.push(one),
            None => groups.push(vec![one]),
        }
    }
    groups
}

/// Whether a file can be read. Being stopped and faults in the code go on their way.
fn goes_well(end: Done) -> Done<bool> {
    match end {
        Ok(()) => Ok(true),
        Err(Fault::Refused(_)) => Ok(false),
        Err(fault) if fault.is_for_person() => Ok(false),
        Err(fault) => Err(fault),
    }
}
