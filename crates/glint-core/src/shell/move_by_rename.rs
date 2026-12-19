//! Moving files by a rename: on its own drive a file only takes a new path, which needs a fraction of a millisecond, where
//! Windows' copy engine takes some ten times as long.
//!
//! Only what the engine would do without a question, and with the same outcome, is done here. The rest is left to it.

use super::{Back, Done, FileOp};
use crate::fsx;
use crate::marks::Transfer;
use crate::marks::carry::{Uncarried, carry};
use crate::recycle::{is_connected, root_of};
use glint_model::entries::attr::{
    CLOUD, ENCRYPTED, OFFLINE, RECALL_ON_DATA_ACCESS, RECALL_ON_OPEN, REPARSE_POINT, SYSTEM,
};
use glint_model::paths::into_text;
use glint_win::files::{ExposedPlaceholders, move_no_replace};
use glint_win::security::inheritance::FolderRights;
use glint_win::volumes::{self, DriveType};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// The longest this may take. What is left then is the engine's, which shows how far it is and can be stopped.
const MOST_TIME: Duration = Duration::from_secs(5);

/// What marks a link or a cloud file, or a folder with the files of a cloud provider.
const ELSEWHERE: u32 = REPARSE_POINT | CLOUD | OFFLINE | RECALL_ON_OPEN | RECALL_ON_DATA_ACCESS;

/// What became of a move.
#[derive(Debug, Default)]
pub(super) struct Moved {
    /// The items that are where they were to go.
    pub(super) done: Vec<Done>,
    /// Those of them whose marks didn't come along.
    pub(super) uncarried: Vec<Uncarried>,
    /// The move of the items left to Windows' copy engine, if there are any.
    pub(super) rest: Option<FileOp>,
}

/// Moves each of `sources` into the folder `dest` that only needs a rename.
pub(super) fn move_into(sources: Vec<PathBuf>, dest: PathBuf) -> Moved {
    let items = sources.iter().map(|source| {
        Some(Back {
            path: source.clone(),
            folder: dest.clone(),
            name: source.file_name()?.to_os_string(),
        })
    });
    // A drive has no name.
    let Some(items) = items.collect::<Option<Vec<Back>>>() else {
        return Moved {
            rest: Some(FileOp::Move { sources, dest }),
            ..Moved::default()
        };
    };
    let (moved, left) = rename_each(items, Instant::now() + MOST_TIME);
    Moved {
        rest: (!left.is_empty()).then(|| FileOp::Move {
            sources: left.into_iter().map(|item| item.path).collect(),
            dest,
        }),
        ..moved
    }
}

/// Moves back each of `items` that only needs a rename.
pub(super) fn move_back(items: Vec<Back>) -> Moved {
    let (moved, left) = rename_each(items, Instant::now() + MOST_TIME);
    Moved {
        rest: (!left.is_empty()).then_some(FileOp::MoveBack { items: left }),
        ..moved
    }
}

/// Renames each of `items` that it can until `until`, and their marks follow. Gives the items left too.
fn rename_each(items: Vec<Back>, until: Instant) -> (Moved, Vec<Back>) {
    // Cloud files are known by their placeholders, which Windows hides from a thread that doesn't ask.
    let _exposed = ExposedPlaceholders::on_this_thread();
    // Nothing goes when an item is missing, or would be once the folder it is in has gone: the engine then says which.
    let asked: HashSet<&Path> = items.iter().map(|item| item.path.as_path()).collect();
    let together = |item: &Back| item.path.ancestors().skip(1).any(|above| asked.contains(above));
    if items
        .iter()
        .any(|item| together(item) || fsx::stat(&item.path).is_none())
    {
        return (Moved::default(), items);
    }
    let (mut moved, mut left) = (Moved::default(), Vec::new());
    let mut folders: HashMap<PathBuf, Option<FolderRights>> = HashMap::new();
    for item in items {
        let rights = folders
            .entry(item.folder.clone())
            .or_insert_with_key(|folder| plain_folder(folder).then(|| FolderRights::of(folder).ok()).flatten());
        let to = item.place();
        let can = Instant::now() < until
            && rights
                .as_ref()
                .is_some_and(|rights| only_moves(&item.path, &to, rights));
        if can && move_no_replace(&item.path, &to).is_ok() {
            moved.done.push(Done {
                from: item.path,
                to: Some(to),
            });
        } else {
            left.push(item);
        }
    }
    // Marks take a path as text.
    let pairs: Vec<(String, String)> = moved
        .done
        .iter()
        .filter_map(|done| Some((into_text(&done.from), into_text(done.to.as_deref()?))))
        .collect();
    moved.uncarried = carry(&pairs, Transfer::Move);
    (moved, left)
}

/// Whether `folder` is there, and is no link, no folder of a cloud provider and none that encrypts what comes in.
fn plain_folder(folder: &Path) -> bool {
    fsx::stat(folder).is_some_and(|found| found.dir && found.attrs & (ELSEWHERE | ENCRYPTED) == 0)
}

/// Whether Windows would do no more than rename the file at `path` to `to`, in the plain folder that gives `rights`.
///
/// It would ask about a system file and about a name that is taken, and moves a web page and the folder of its files
/// together. A folder is never only renamed: Windows also changes where Music is when that folder or one it is in moves,
/// and what File Explorer's pins and the network's shares point at. Its engine moves one folder about as fast.
fn only_moves(path: &Path, to: &Path, rights: &FolderRights) -> bool {
    let Some(found) = fsx::stat(path) else { return false };
    if found.dir || found.attrs & (ELSEWHERE | ENCRYPTED | SYSTEM) != 0 || is_connected(path, false) {
        return false;
    }
    let root = root_of(path);
    root.as_deref()
        .is_some_and(|root| volumes::drive_type(root) == DriveType::Fixed)
        && root == root_of(to)
        && path.parent().is_some_and(plain_folder)
        // The item itself has it when it is to go where it is.
        && fsx::stat(to).is_none()
        && rights.leave_as_is(path, false).unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use glint_win::files::{make_junction, set_attributes};
    use std::fs::{self, File};
    use std::os::windows::fs::OpenOptionsExt;
    use std::process::Command;

    /// A folder for a test, deleted with everything in it at its end. Items go from its folder `from` into `to`.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(test: &str) -> Scratch {
            let folder = std::env::temp_dir().join(format!("glint-move-{test}-{}", std::process::id()));
            for name in ["from", "to"] {
                fs::create_dir_all(folder.join(name)).unwrap();
            }
            // The temp folder may be named by a short path.
            let folder = fs::canonicalize(folder).unwrap();
            Scratch(PathBuf::from(folder.to_str().unwrap().trim_start_matches(r"\\?\")))
        }

        fn to(&self) -> PathBuf {
            self.0.join("to")
        }

        /// A file at `name` in this folder, with its name in it, and the folders it is in.
        fn file(&self, name: &str) -> PathBuf {
            let file = self.0.join(name);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(&file, name).unwrap();
            file
        }

        /// An empty folder at `name` in this one.
        fn folder(&self, name: &str) -> PathBuf {
            let folder = self.0.join(name);
            fs::create_dir_all(&folder).unwrap();
            folder
        }

        fn take(&self, sources: &[&PathBuf]) -> Moved {
            move_into(sources.iter().copied().cloned().collect(), self.to())
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            fsx::tidy(fs::remove_dir_all(&self.0));
        }
    }

    /// The items moved, and those left to the engine.
    fn outcome(moved: &Moved) -> (Vec<&Path>, Vec<&Path>) {
        let left = match &moved.rest {
            Some(FileOp::Move { sources, .. }) => sources.iter().map(PathBuf::as_path).collect(),
            Some(FileOp::MoveBack { items }) => items.iter().map(|item| item.path.as_path()).collect(),
            _ => Vec::new(),
        };
        (moved.done.iter().map(|done| done.from.as_path()).collect(), left)
    }

    #[test]
    fn items_move_by_a_rename_and_back() {
        let scratch = Scratch::new("back");
        let (file, song) = (scratch.file(r"from\notes.txt"), scratch.file(r"from\song"));
        let moved = scratch.take(&[&file, &song]);
        assert_eq!(outcome(&moved), (vec![file.as_path(), &song], vec![]));
        assert!(!file.exists() && !song.exists());
        assert_eq!(fs::read(scratch.to().join("song")).unwrap(), br"from\song");
        let items = moved.done.into_iter().map(|done| Back {
            path: done.to.unwrap(),
            folder: done.from.parent().unwrap().to_path_buf(),
            name: done.from.file_name().unwrap().to_os_string(),
        });
        let back = move_back(items.collect());
        assert_eq!((back.done.len(), back.rest.is_none()), (2, true));
        assert!(file.exists() && song.exists());
    }

    #[test]
    fn what_windows_asks_about_or_does_more_to_is_left_to_the_engine() {
        let scratch = Scratch::new("left");
        scratch.file(r"to\taken");
        let (taken, system) = (scratch.file(r"from\taken"), scratch.file(r"from\system"));
        set_attributes(&system, SYSTEM).unwrap();
        // Music, or a folder with a pin or a share, may be in it.
        let folder = scratch.folder(r"from\folder");
        let link = scratch.0.join(r"from\link");
        make_junction(&link, &scratch.to()).unwrap();
        let (page, files) = (scratch.file(r"from\page.htm"), scratch.folder(r"from\page_files"));
        let there = scratch.0.join(r"to\taken");
        let plain = scratch.file(r"from\plain");
        // Open without leave to rename it.
        let held = scratch.file(r"from\held");
        let open = File::options().read(true).share_mode(0x1).open(&held).unwrap();
        let moved = scratch.take(&[&taken, &system, &folder, &link, &page, &files, &there, &plain, &held]);
        let left: Vec<&Path> = vec![&taken, &system, &folder, &link, &page, &files, &there, &held];
        assert_eq!(outcome(&moved), (vec![plain.as_path()], left));
        assert_eq!(fs::read(&there).unwrap(), br"to\taken");
        drop(open);
    }

    #[test]
    fn a_missing_item_or_one_in_another_leaves_all_of_them_to_the_engine() {
        let scratch = Scratch::new("missing");
        let (file, inside) = (scratch.file(r"from\file"), scratch.file(r"from\folder\inside"));
        let (folder, missing) = (scratch.0.join(r"from\folder"), scratch.0.join(r"from\missing"));
        for items in [[&file, &missing], [&folder, &inside]] {
            let moved = scratch.take(&items);
            assert_eq!(outcome(&moved), (vec![], items.map(PathBuf::as_path).to_vec()));
        }
        // The folder to move into is a link, or isn't there.
        let link = scratch.0.join("link");
        make_junction(&link, &scratch.to()).unwrap();
        for dest in [link, scratch.0.join("nowhere")] {
            assert_eq!(move_into(vec![file.clone()], dest).done.len(), 0);
        }
        assert!(file.exists());
    }

    #[test]
    fn items_that_would_get_other_rights_are_left_to_the_engine() {
        let scratch = Scratch::new("rights");
        let file = scratch.file(r"from\file");
        // Guests may read what is in the folder.
        let shared = Command::new("icacls")
            .arg(scratch.to())
            .args(["/grant", "*S-1-5-32-546:(OI)(CI)R"])
            .output()
            .unwrap();
        assert!(shared.status.success(), "{shared:?}");
        assert_eq!(outcome(&scratch.take(&[&file])), (vec![], vec![file.as_path()]));
    }

    #[test]
    fn past_its_time_the_rest_is_left_to_the_engine() {
        let scratch = Scratch::new("time");
        let item = Back {
            path: scratch.file(r"from\file"),
            folder: scratch.to(),
            name: "file".into(),
        };
        let (moved, left) = rename_each(vec![item], Instant::now());
        assert_eq!((moved.done.len(), left.len()), (0, 1));
    }
}
