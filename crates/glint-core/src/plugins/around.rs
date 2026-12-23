//! What lies around the items that a menu is of. Some commands are only for those in a repository, or in a project of some
//! kind.

use super::files::verbatim;
use crate::host::async_runtime::spawn_blocking;
use glint_model::custom::Target;
use glint_win::files::attributes;
use std::collections::{HashMap, HashSet};
use std::io::{self, ErrorKind};
use std::path::Path;
use std::sync::Arc;

/// Those of `names` that lie around all of these `items`: beside each of them, or in a folder above. What is in a folder
/// that is one of the items is around it too. Without an item, nothing is.
///
/// On a server that doesn't answer this can take minutes, and then nothing is.
pub async fn around(items: Arc<[Target]>, names: Vec<String>) -> HashSet<String> {
    let look = move || of_all(&items, names, is_there).unwrap_or_default();
    spawn_blocking(look).await.unwrap_or_default()
}

/// [`around`], where `is_there` says whether there is something at a path.
///
/// # Errors
///
/// The first that `is_there` had. What it is asked next would take as long, and end alike.
fn of_all(
    items: &[Target],
    names: Vec<String>,
    is_there: impl Fn(&Path) -> io::Result<bool>,
) -> io::Result<HashSet<String>> {
    // What isn't absolute would be looked for from wherever Glint was started.
    if items.is_empty() || items.iter().any(|item| !item.path.is_absolute()) {
        return Ok(HashSet::new());
    }
    // What the folders have around them that the items are in. Most often that is one folder.
    let mut known: HashMap<&Path, HashSet<String>> = HashMap::new();
    let mut left = names;
    for item in items {
        // A drive is in no folder.
        let folder = item.path.parent().unwrap_or(&item.path);
        if !known.contains_key(folder) {
            known.insert(folder, above(folder, &left, &is_there)?);
        }
        let mut still = Vec::with_capacity(left.len());
        for name in left {
            if known[folder].contains(&name) || item.is_folder && is_there(&item.path.join(&name))? {
                still.push(name);
            }
        }
        left = still;
        if left.is_empty() {
            break;
        }
    }
    Ok(left.into_iter().collect())
}

/// Those of `names` that lie in `folder` or in one above it.
///
/// # Errors
///
/// As [`of_all`].
fn above(folder: &Path, names: &[String], is_there: impl Fn(&Path) -> io::Result<bool>) -> io::Result<HashSet<String>> {
    let mut found = HashSet::new();
    for name in names {
        for folder in folder.ancestors() {
            if is_there(&folder.join(name))? {
                found.insert(name.clone());
                break;
            }
        }
    }
    Ok(found)
}

/// Whether there is something at `path`. A folder that this account can't look into has nothing for it.
///
/// # Errors
///
/// When Windows doesn't know, as with a server that can't be reached.
fn is_there(path: &Path) -> io::Result<bool> {
    match attributes(&verbatim(path)) {
        Ok(_) => Ok(true),
        Err(error) if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::PermissionDenied) => Ok(false),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Scratch;
    use std::cell::RefCell;
    use std::fs;
    use std::path::PathBuf;

    fn target(path: impl Into<PathBuf>, is_folder: bool) -> Target {
        Target {
            path: path.into(),
            is_folder,
        }
    }

    /// Those of `.git` and `a.toml` that lie around these items, when there are these paths, and the paths that were asked
    /// about.
    fn found(items: &[(&str, bool)], there: &[&str]) -> (Vec<String>, Vec<PathBuf>) {
        let items: Vec<Target> = items.iter().map(|&(path, is_folder)| target(path, is_folder)).collect();
        let asked = RefCell::new(Vec::new());
        let names = [".git", "a.toml"].map(str::to_owned).to_vec();
        let found = of_all(&items, names, |path| {
            asked.borrow_mut().push(path.to_path_buf());
            Ok(there.iter().any(|one| Path::new(one) == path))
        });
        let mut found: Vec<String> = found.expect("each path is known").into_iter().collect();
        found.sort();
        (found, asked.into_inner())
    }

    #[test]
    fn what_lies_beside_an_item_or_above_it_is_around_it() {
        let (file, folder) = ((r"C:\work\app\src\main.rs", false), (r"C:\work\app", true));
        for (items, there, names) in [
            (&[file] as &[_], &[] as &[_], &[] as &[&str]),
            (&[file], &[r"C:\work\app\src\.git"], &[".git"]),
            (&[file], &[r"C:\.git", r"C:\work\a.toml"], &[".git", "a.toml"]),
            (&[file], &[r"C:\work\other\.git"], &[]),
            // What is in a folder is around the folder, and what is called like a file with something behind it isn't.
            (&[folder], &[r"C:\work\app\.git"], &[".git"]),
            (&[file], &[r"C:\work\app\src\main.rs\.git"], &[]),
            // Around all of them.
            (
                &[file, folder],
                &[r"C:\work\app\.git", r"C:\a.toml"],
                &[".git", "a.toml"],
            ),
            (
                &[folder, (r"C:\work\b", true)],
                &[r"C:\work\app\.git", r"C:\a.toml"],
                &["a.toml"],
            ),
            (
                &[folder, (r"C:\work\b", true)],
                &[r"C:\work\app\.git", r"C:\work\b\.git"],
                &[".git"],
            ),
            // A drive, and a share.
            (&[(r"D:\", true)], &[r"D:\.git"], &[".git"]),
            (&[(r"\\nas\work\app", true)], &[r"\\nas\work\a.toml"], &["a.toml"]),
            // Nothing is around nothing, or around a place that isn't on a drive.
            (&[], &[r"C:\.git"], &[]),
            (&[("", true)], &[".git"], &[]),
        ] {
            assert_eq!(found(items, there).0, names, "{items:?} with {there:?}");
        }
    }

    /// A menu can be of a hundred thousand files.
    #[test]
    fn a_folder_is_asked_about_once_however_many_items_are_in_it() {
        let files: Vec<String> = (0..500).map(|number| format!(r"C:\work\{number}.txt")).collect();
        let files: Vec<(&str, bool)> = files.iter().map(|path| (path.as_str(), false)).collect();
        let (names, asked) = found(&files, &[r"C:\work\.git", r"C:\a.toml"]);
        assert_eq!(names, [".git", "a.toml"]);
        let paths = [r"C:\work\.git", r"C:\work\a.toml", r"C:\a.toml"];
        assert_eq!(asked, paths.map(PathBuf::from));
        // And no more is asked once there is nothing left to find.
        let folders: Vec<String> = (0..500).map(|number| format!(r"C:\work\{number}")).collect();
        let folders: Vec<(&str, bool)> = folders.iter().map(|path| (path.as_str(), true)).collect();
        let (names, asked) = found(&folders, &[]);
        assert_eq!((names.len(), asked.len()), (0, 6));
    }

    #[test]
    fn nothing_is_around_an_item_whose_server_doesnt_answer() {
        let items = [target(r"\\nas\work\a.txt", false), target(r"\\nas\work\b\c.txt", false)];
        let asked = RefCell::new(0);
        let found = of_all(&items, vec![".git".to_owned()], |_| {
            *asked.borrow_mut() += 1;
            Err(io::Error::other("the network path was not found"))
        });
        assert!(found.is_err());
        assert_eq!(asked.into_inner(), 1);
    }

    #[test]
    fn what_is_on_the_disk_is_found() {
        let scratch = Scratch::new("around");
        let inside = scratch.path().join("Repo/src");
        fs::create_dir_all(&inside).unwrap();
        fs::write(inside.join("a.txt"), "").unwrap();
        // In a worktree it is a file, and Windows' names have no case.
        fs::write(scratch.path().join("Repo/.GIT"), "").unwrap();
        let names = || vec![".git".to_owned(), "package.json".to_owned()];
        let of = |path: PathBuf, is_folder| {
            let items = [target(path, is_folder)].into();
            crate::host::async_runtime::block_on(around(items, names()))
        };
        let git = HashSet::from([".git".to_owned()]);
        assert_eq!(of(inside.join("a.txt"), false), git);
        assert_eq!(of(inside.join("is gone.txt"), false), git);
        assert_eq!(of(scratch.path().join("Repo"), true), git);
        assert!(!of(scratch.path().to_path_buf(), true).contains(".git"));
    }
}
