//! Bringing items back from the Recycle Bin, and what becomes of one whose name is taken by then.

use super::file_op::{do_rest, recycle};
use super::{Back, Error, FileOp, Performed};
use crate::fsx;
use crate::queue::{free_name, key};
use crate::recycle::rename_back;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::PathBuf;

/// What to do with an item whose name is taken where it goes back to. A folder there doesn't take the name of another
/// one: the two become one, as in File Explorer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Taken {
    /// It stays in the Recycle Bin, and the operation fails with [`Error::Taken`] once the others are back. The app
    /// then asks. Windows would too, but by the name that an item has in the Recycle Bin, such as `$RPWOXSY.txt`.
    Ask,
    /// What has its name goes to the Recycle Bin.
    Replace,
    /// It gets a number, as in "notes (2).txt".
    KeepBoth,
}

/// Brings `items` back from the Recycle Bin: those that a rename took there by a rename, the others with Windows' copy
/// engine. What it replaced is among what it did, as it is in the Recycle Bin now.
///
/// # Errors
///
/// [`Error::Taken`] with the items whose names are taken, and any error from the engine, with what is done.
pub(super) fn restore(owner: isize, items: Vec<Back>, taken: Taken) -> Result<Performed, Error> {
    // Windows asks about what is too big for the Recycle Bin, and the answer may be to stop.
    let mut completed = true;
    let mut replaced = Vec::new();
    let items = match taken {
        Taken::Ask => items,
        Taken::Replace => {
            let (held, mut items) = split(items);
            let there: BTreeSet<PathBuf> = held.iter().map(Back::place).collect();
            let there = there.into_iter().filter(|place| fsx::stat(place).is_some());
            let recycled = recycle(owner, there.collect())?;
            completed = recycled.completed;
            replaced = recycled.items;
            items.extend(held);
            items
        }
        Taken::KeepBoth => {
            let (held, mut items) = split(items);
            items.extend(numbered(held)?);
            items
        }
    };
    let (mut done, left) = rename_back(items);
    done.extend(replaced);
    let (held, left) = split(left);
    let rest = (!left.is_empty()).then_some(FileOp::Restore { items: left, taken });
    let mut performed = do_rest(owner, done, rest)?;
    performed.completed &= completed;
    if held.is_empty() || !performed.completed {
        return Ok(performed);
    }
    Err(Error::incomplete(performed.items, Error::Taken(held)))
}

/// `items` in two: those whose names are taken where they go, and the others.
fn split(items: Vec<Back>) -> (Vec<Back>, Vec<Back>) {
    // The others are there by the time one of the same name has its turn: where each goes, and whether it is a folder.
    let mut going: HashMap<String, bool> = HashMap::new();
    items.into_iter().partition(|item| {
        // One that isn't in the Recycle Bin any more is left to Windows, which says so: what has its name may be it.
        let Some(from) = fsx::stat(&item.path) else {
            return false;
        };
        let place = item.place();
        let key = key(&place);
        let there = fsx::stat(&place)
            .map(|there| there.dir)
            .or_else(|| going.get(&key).copied());
        let taken = there.is_some_and(|dir| !(dir && from.dir));
        if !taken {
            going.insert(key, from.dir);
        }
        taken
    })
}

/// `items` with the first free number in the name of each.
///
/// # Errors
///
/// [`fsx::Error::NoFreeName`] when every number is taken.
fn numbered(mut items: Vec<Back>) -> Result<Vec<Back>, Error> {
    let mut planned = HashSet::new();
    for item in &mut items {
        let free = free_name(&item.place(), &planned).ok_or(fsx::Error::NoFreeName)?;
        planned.insert(key(&free));
        item.name = free.file_name().unwrap_or_default().to_os_string();
    }
    Ok(items)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    /// A folder of a test's own, which is gone when it ends.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let folder = std::env::temp_dir().join(format!("glint-restore-{name}-{}", std::process::id()));
            fs::create_dir_all(&folder).unwrap();
            Self(folder)
        }

        /// A file named `name` that stands for one in the Recycle Bin, and goes to `to` in this folder.
        fn file(&self, name: &str, to: &str) -> Back {
            let path = self.0.join(name);
            fs::write(&path, name).unwrap();
            Back {
                path,
                folder: self.0.clone(),
                name: to.into(),
            }
        }

        /// The same for a folder.
        fn folder(&self, name: &str, to: &str) -> Back {
            let back = self.file(name, to);
            fs::remove_file(&back.path).unwrap();
            fs::create_dir(&back.path).unwrap();
            back
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            fsx::tidy(fs::remove_dir_all(&self.0));
        }
    }

    #[test]
    fn a_name_is_taken_unless_a_folder_goes_into_a_folder() {
        let scratch = Scratch::new("taken");
        fs::write(scratch.0.join("file"), "there").unwrap();
        fs::create_dir(scratch.0.join("folder")).unwrap();
        let gone = scratch.file("gone", "file");
        fs::remove_file(&gone.path).unwrap();
        let items = vec![
            scratch.file("1", "FILE"),
            scratch.folder("2", "file"),
            scratch.file("3", "folder"),
            scratch.folder("4", "folder"),
            scratch.file("5", "free"),
            // The one before is there by then.
            scratch.file("6", "Free"),
            // It isn't in the Recycle Bin any more, which Windows then says.
            gone,
        ];
        let (held, free) = split(items);
        let names = |items: &[Back]| -> Vec<String> {
            let names = items.iter().filter_map(|item| item.path.file_name()?.to_str());
            names.map(str::to_string).collect()
        };
        assert_eq!(
            (names(&held), names(&free)),
            (
                ["1", "2", "3", "6"].map(str::to_string).to_vec(),
                ["4", "5", "gone"].map(str::to_string).to_vec(),
            )
        );
    }

    #[test]
    fn each_item_gets_a_free_number_of_its_own() {
        let scratch = Scratch::new("numbers");
        fs::write(scratch.0.join("notes (2).txt"), "there").unwrap();
        let items = vec![scratch.file("1", "notes.txt"), scratch.file("2", "Notes.txt")];
        let names: Vec<_> = numbered(items).unwrap().into_iter().map(|item| item.name).collect();
        assert_eq!(names, ["notes (3).txt", "Notes (4).txt"]);
    }
}
