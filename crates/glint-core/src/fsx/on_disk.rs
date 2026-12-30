//! What files take up on the disk, which a listing for the window says of each once Settings wants it.

use super::Entry;
use super::paths::lowercase;
use super::win::{read_dir, read_dir_sized};
use glint_model::entries::OnDisk;
use rayon::prelude::*;
use std::collections::HashMap;
use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

/// Whether listings and folder sizes say it. Not until Settings has said so.
static WANTED: AtomicBool = AtomicBool::new(false);

/// Says whether a folder listed for the window, and the sizes of its folders, come with what they take up on the disk, as
/// Settings has it.
pub fn want_on_disk(on: bool) {
    WANTED.store(on, Ordering::Relaxed);
}

/// Whether [`want_on_disk`] asked for it.
pub(crate) fn wants_on_disk() -> bool {
    WANTED.load(Ordering::Relaxed)
}

/// A folder for the window: [`read_dir`], with what its files take up on the disk while that is wanted.
///
/// # Errors
///
/// When `dir` can't be opened or listed.
pub(crate) fn read_shown(dir: &Path) -> io::Result<Vec<Entry>> {
    if wants_on_disk() {
        read_dir_sized(dir)
    } else {
        read_dir(dir)
    }
}

/// Says of each file among `items`, which have paths of their own, what it takes up on the disk, while that is wanted. The
/// folders they are in are listed for it, which asks no more of a cloud file than any listing does.
pub(crate) fn add_to(items: &mut [Entry]) {
    if wants_on_disk() {
        add(items);
    }
}

/// [`add_to`], whatever Settings wants.
fn add(items: &mut [Entry]) {
    let mut folders: HashMap<PathBuf, HashMap<OsString, usize>> = HashMap::new();
    for (at, item) in items.iter().enumerate().filter(|(_, item)| !item.dir) {
        let place = item
            .path
            .as_deref()
            .and_then(|path| Some((path.parent()?, path.file_name()?)));
        if let Some((folder, name)) = place {
            folders
                .entry(folder.to_path_buf())
                .or_default()
                .insert(lowercase(name), at);
        }
    }
    let found: Vec<(usize, OnDisk)> = folders
        .into_par_iter()
        .flat_map_iter(|(folder, wanted)| {
            // Of one that can't be listed nothing is known.
            let listed = read_dir_sized(&folder).unwrap_or_default();
            listed
                .into_iter()
                .filter_map(move |entry| Some((*wanted.get(&lowercase(&entry.name))?, entry.on_disk)))
        })
        .collect();
    for (at, on_disk) in found {
        items[at].on_disk = on_disk;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fsx::entry_for_path;
    use crate::testing::Scratch;

    #[test]
    fn items_from_many_folders_are_told_what_they_take_up() {
        let scratch = Scratch::new("fsx-on-disk");
        let folder = scratch.path().join("Deep");
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(folder.join("Report.txt"), vec![7; 100_000]).unwrap();
        std::fs::write(scratch.path().join("empty"), []).unwrap();
        // One as a shortcut has it, in another case than the disk's; a folder; and one that is gone.
        let paths = ["empty", r"Deep\REPORT.TXT", "Deep", r"Gone\a.txt"].map(|name| scratch.path().join(name));
        let mut items = paths.map(|path| entry_for_path(&path, false));
        assert!(items.iter().all(|item| item.on_disk == OnDisk::UNKNOWN));
        add(&mut items);
        let [empty, report, deep, gone] = items.map(|item| item.on_disk.bytes());
        assert_eq!((empty, deep, gone), (Some(0), None, None));
        assert!(report.is_some_and(|bytes| bytes >= 100_000), "{report:?}");
    }

    #[test]
    fn a_folder_read_for_its_sizes_on_disk_lists_as_it_always_did() {
        let scratch = Scratch::new("fsx-read-sized");
        std::fs::create_dir(scratch.path().join("folder")).unwrap();
        std::fs::write(scratch.path().join("file.txt"), vec![7; 5_000]).unwrap();
        let said = |entries: Vec<Entry>| -> Vec<_> {
            let said = |e: Entry| (e.name, e.path, e.dir, e.size, e.modified, e.attrs);
            let mut said: Vec<_> = entries.into_iter().map(said).collect();
            said.sort();
            said
        };
        let sized = read_dir_sized(scratch.path()).unwrap();
        let taken: Vec<_> = sized.iter().map(|e| (e.dir, e.on_disk.bytes().is_some())).collect();
        assert!(
            taken.iter().all(|&(dir, known)| dir != known),
            "of files only: {taken:?}"
        );
        assert_eq!(said(sized), said(read_dir(scratch.path()).unwrap()));
        // One that isn't there fails as it always did.
        let missing = scratch.path().join("missing");
        let kind = |read: io::Result<Vec<Entry>>| read.map(drop).map_err(|e| e.kind());
        assert_eq!(kind(read_dir_sized(&missing)), kind(read_dir(&missing)));
    }
}
