//! Compare panes, all the way down: how each item in one folder compares with its namesake in the
//! other, counting what's inside subfolders, and by contents if asked; and what Sync copies each
//! way (what's missing over there, and files newer here), into the folder each goes in.

use crate::fsx;
use crate::host::async_runtime::{JoinError, spawn_blocking};
use glint_model::paths::into_text;
use std::collections::{HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

const HIDDEN: u32 = 0x2;
const REPARSE_POINT: u32 = 0x400;
/// FAT and archives round times to 2 seconds.
const SAME_TIME_MS: i64 = 2000;
/// Past this many files it stops: the panes keep the top-level comparison.
const MAX_FILES: usize = 1_000_000;

/// An item to copy to the other side.
#[derive(Debug, PartialEq, Eq)]
pub struct Copy {
    /// The item to copy.
    pub path: PathBuf,
    /// The folder it goes into, on the other side.
    pub folder: PathBuf,
}

/// What differs between two folders.
#[derive(Default, Debug)]
pub struct FolderDiff {
    /// Each item at the top of the left folder (by lowercase name): unique, newer, older, differ or same.
    pub left: HashMap<String, &'static str>,
    /// Each item at the top of the right folder, by lowercase name, with the same words as `left`.
    pub right: HashMap<String, &'static str>,
    /// What Sync copies to the right (and to the left), each into the folder it goes in.
    pub to_right: Vec<Copy>,
    /// What Sync copies to the left, each into the folder it goes in.
    pub to_left: Vec<Copy>,
    /// The number of entries met, files and folders, paired or not: what `MAX_FILES` bounds.
    pub files: usize,
    /// How long the comparison took, in milliseconds.
    pub elapsed_ms: f64,
}

/// Why two folders couldn't be compared.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// A newer comparison, or closing compare panes, stopped it.
    #[error("{}", crate::cancel::CANCELLED)]
    Cancelled,
    /// The folders hold more files than the comparison reads.
    #[error("stopped after {} files", MAX_FILES)]
    TooManyFiles,
    /// A folder couldn't be listed.
    #[error("{}: {error}", .folder.display())]
    Folder {
        /// The folder.
        folder: PathBuf,
        /// Why it couldn't be listed.
        error: io::Error,
    },
    /// The blocking task panicked or ended without an answer.
    #[error(transparent)]
    Task(#[from] JoinError),
}

/// Each comparison's number: a newer one, or closing compare panes, stops the one running. One serves the
/// process because a window runs one comparison at a time.
static LATEST: AtomicU64 = AtomicU64::new(0);

/// Stops the comparison that is running, if any.
pub fn cancel_compare() {
    LATEST.fetch_add(1, Ordering::Relaxed);
}

/// Compares two folders on a thread of the engine's.
///
/// # Errors
///
/// Any error from [`compare`], or from the task that runs it.
pub async fn compare_folders(
    left: PathBuf,
    right: PathBuf,
    subfolders: bool,
    contents: bool,
    hidden: bool,
    exclude: Vec<String>,
) -> Result<FolderDiff, Error> {
    let mine = LATEST.fetch_add(1, Ordering::Relaxed) + 1;
    spawn_blocking(move || {
        let stop = move || LATEST.load(Ordering::Relaxed) != mine;
        let options = Options {
            subfolders,
            contents,
            hidden,
            exclude: exclude.iter().map(|e| e.to_lowercase()).collect(),
            stop: &stop,
        };
        compare(&left, &right, &options)
    })
    .await?
}

/// What a folder comparison covers.
pub struct Options<'a> {
    /// Compare the folders inside too.
    pub subfolders: bool,
    /// Compare files with the same name by content and not by date and size alone.
    pub contents: bool,
    /// Include hidden and system items.
    pub hidden: bool,
    /// Folder and file names to leave out (lowercase), as Find files skips them.
    pub exclude: Vec<String>,
    /// True once it should stop.
    pub stop: &'a (dyn Fn() -> bool + Sync),
}

impl std::fmt::Debug for Options<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Options")
            .field("subfolders", &self.subfolders)
            .field("contents", &self.contents)
            .field("hidden", &self.hidden)
            .field("exclude", &self.exclude)
            .finish_non_exhaustive()
    }
}

/// Compares the folders `left` and `right` as `options` says.
///
/// # Errors
///
/// When a folder can't be listed, the walk is cancelled, or it meets too many files ([`Error::TooManyFiles`]).
pub fn compare(left: &Path, right: &Path, options: &Options<'_>) -> Result<FolderDiff, Error> {
    let started = Instant::now();
    let mut diff = FolderDiff::default();
    let mut top = Top::default();
    compare_dirs(left, right, options, &mut diff, Some(&mut top))?;
    // The window matches its rows by name as text.
    let text = |words: HashMap<OsString, &'static str>| words.into_iter().map(|(k, w)| (into_text(k), w)).collect();
    (diff.left, diff.right) = (text(top.left), text(top.right));
    diff.elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
    Ok(diff)
}

#[derive(Default)]
struct Top {
    left: HashMap<OsString, &'static str>,
    right: HashMap<OsString, &'static str>,
}

/// What is in the folder `dir` as `options` has it, and whether any of it was left out for its name. Keyed by name in lower
/// case, with every unpaired surrogate kept: two names that differ only in one are two items.
///
/// # Errors
///
/// When the folder can't be listed.
fn listed(dir: &Path, options: &Options<'_>) -> Result<(HashMap<OsString, fsx::Entry>, bool), Error> {
    let entries = fsx::read_dir(dir).map_err(|error| Error::Folder {
        folder: dir.to_path_buf(),
        error,
    })?;
    let shown = entries.into_iter().filter(|e| options.hidden || e.attrs & HIDDEN == 0);
    let named = shown.map(|e| (fsx::lowercase(&e.name), e));
    let is_excluded = |(key, _): &(OsString, fsx::Entry)| options.exclude.iter().any(|name| key == name.as_str());
    let (excluded, listed): (HashMap<_, _>, HashMap<_, _>) = named.partition(is_excluded);
    Ok((listed, !excluded.is_empty()))
}

/// Compares two folders' items, down through their subfolders. At the top (`top`), it says how each item
/// compares, for the panes' rows.
///
/// # Errors
///
/// When a folder can't be listed, the walk is cancelled, or it meets too many files.
fn compare_dirs(
    left: &Path,
    right: &Path,
    options: &Options<'_>,
    diff: &mut FolderDiff,
    mut top: Option<&mut Top>,
) -> Result<(), Error> {
    // Sync's copies are the walk's own paths, every unpaired surrogate kept.
    let copy = |name: &OsStr, from: &Path, to: &Path| Copy {
        path: from.join(name),
        folder: to.to_path_buf(),
    };
    // The folders still to compare, each with the item at the top it belongs to: a difference anywhere
    // below marks that item "differ". A stack, not a call per folder, so a deep tree can't run the
    // thread's stack out.
    let mut pending: Vec<(PathBuf, PathBuf, Option<OsString>)> = vec![(left.to_path_buf(), right.to_path_buf(), None)];
    let mut top_same: HashMap<OsString, bool> = HashMap::new();
    // Those at the top with something in them that is left out: nobody knows that they are the same.
    let mut partly: HashSet<OsString> = HashSet::new();
    let mut noted = |under: &Option<OsString>, same: bool| {
        if let Some(key) = under {
            *top_same.entry(key.clone()).or_insert(true) &= same;
        }
    };
    while let Some((left, right, under)) = pending.pop() {
        let ((ours, some_out), (theirs, others_out)) = (listed(&left, options)?, listed(&right, options)?);
        if some_out || others_out {
            partly.extend(under.clone());
        }
        for (key, a) in &ours {
            if (options.stop)() {
                return Err(Error::Cancelled);
            }
            // Every entry counts against the limit, not only the paired files: the maps and the Sync lists keep
            // one of each.
            diff.files += 1;
            if diff.files > MAX_FILES {
                return Err(Error::TooManyFiles);
            }
            let Some(b) = theirs.get(key) else {
                noted(&under, false);
                diff.to_right.push(copy(&a.name, &left, &right));
                if let Some(top) = top.as_deref_mut()
                    && under.is_none()
                {
                    top.left.insert(key.clone(), "unique");
                }
                continue;
            };
            let (status, other) = if a.dir != b.dir {
                // A file and a folder of one name: Sync leaves them be.
                ("differ", "differ")
            } else if a.dir {
                // A link to a folder isn't followed, as it may lead anywhere (back here, say).
                let linked = (a.attrs | b.attrs) & REPARSE_POINT != 0;
                if !options.subfolders || linked {
                    partly.extend(under.clone());
                    continue;
                }
                let below = under.clone().or_else(|| Some(key.clone()));
                // Two folders with nothing in them are the same.
                noted(&below, true);
                pending.push((left.join(&a.name), right.join(&b.name), below));
                continue;
            } else {
                compare_files(&left.join(&a.name), a, &right.join(&b.name), b, options)?
            };
            if status == "newer" {
                diff.to_right.push(copy(&a.name, &left, &right));
            } else if status == "older" {
                diff.to_left.push(copy(&b.name, &right, &left));
            }
            noted(&under, status == "same");
            if let Some(top) = top.as_deref_mut()
                && under.is_none()
            {
                top.left.insert(key.clone(), status);
                top.right.insert(key.clone(), other);
            }
        }
        for (key, b) in &theirs {
            if !ours.contains_key(key) {
                if (options.stop)() {
                    return Err(Error::Cancelled);
                }
                diff.files += 1;
                if diff.files > MAX_FILES {
                    return Err(Error::TooManyFiles);
                }
                noted(&under, false);
                diff.to_left.push(copy(&b.name, &right, &left));
                if let Some(top) = top.as_deref_mut()
                    && under.is_none()
                {
                    top.right.insert(key.clone(), "unique");
                }
            }
        }
    }
    if let Some(top) = top {
        // A top-level folder is "same" only when everything below it is.
        for (key, same) in top_same {
            if same && partly.contains(&key) {
                continue;
            }
            let word = if same { "same" } else { "differ" };
            top.left.insert(key.clone(), word);
            top.right.insert(key, word);
        }
    }
    Ok(())
}

/// How the left file compares with the right one, and the right with the left: by date first (the
/// newer one is synced), unless the contents are the same.
///
/// # Errors
///
/// When the comparison is cancelled while reading the two.
fn compare_files(
    left: &Path,
    a: &fsx::Entry,
    right: &Path,
    b: &fsx::Entry,
    options: &Options<'_>,
) -> Result<(&'static str, &'static str), Error> {
    let same_bytes = || -> Result<bool, Error> {
        if a.size != b.size {
            return Ok(false);
        }
        match same_contents(left, right, options.stop) {
            Ok(Some(same)) => Ok(same),
            Ok(None) => Err(Error::Cancelled),
            // One couldn't be read: as before, not the same.
            Err(_) => Ok(false),
        }
    };
    if a.modified > 0 && b.modified > 0 && (a.modified - b.modified).abs() > SAME_TIME_MS {
        if options.contents && same_bytes()? {
            return Ok(("same", "same"));
        }
        return Ok(if a.modified > b.modified {
            ("newer", "older")
        } else {
            ("older", "newer")
        });
    }
    if a.size != b.size || (options.contents && !same_bytes()?) {
        return Ok(("differ", "differ"));
    }
    Ok(("same", "same"))
}

/// Reads both until they differ or `stop` returns true, giving None when stopped so a comparison of gigabytes
/// can end early.
///
/// # Errors
///
/// When either file can't be opened or read.
fn same_contents(left: &Path, right: &Path, stop: &(dyn Fn() -> bool + Sync)) -> io::Result<Option<bool>> {
    let (mut left_file, mut right_file) = (File::open(left)?, File::open(right)?);
    let (mut left_buf, mut right_buf) = (vec![0u8; 1 << 20], vec![0u8; 1 << 20]);
    loop {
        if stop() {
            return Ok(None);
        }
        let left_len = read_full(&mut left_file, &mut left_buf)?;
        let right_len = read_full(&mut right_file, &mut right_buf)?;
        if left_len != right_len || left_buf[..left_len] != right_buf[..right_len] {
            return Ok(Some(false));
        }
        if left_len == 0 {
            return Ok(Some(true));
        }
    }
}

/// Reads into `buf` until it is full or `file` ends: how many bytes it got.
///
/// # Errors
///
/// When `file` can't be read.
fn read_full(file: &mut File, buf: &mut [u8]) -> io::Result<usize> {
    let mut filled = 0;
    while filled < buf.len() {
        match file.read(&mut buf[filled..])? {
            0 => break,
            n => filled += n,
        }
    }
    Ok(filled)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Sync copies the file whose name holds an unpaired surrogate, never one whose name only reads the same as
    /// text (U+FFFD in place of the surrogate).
    #[test]
    fn a_sync_copy_of_a_surrogate_name_is_that_file() {
        let root = std::env::temp_dir().join(format!("glint-compare-copy-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (l, r) = (root.join("left"), root.join("right"));
        std::fs::create_dir_all(&l).unwrap();
        std::fs::create_dir_all(&r).unwrap();
        let name = crate::testing::name_with("a", 0xD800, "b.txt");
        std::fs::write(l.join(&name), "kept").unwrap();
        let options = Options {
            subfolders: true,
            contents: true,
            hidden: true,
            exclude: Vec::new(),
            stop: &|| false,
        };
        let diff = compare(&l, &r, &options).unwrap();
        assert_eq!(diff.to_right.len(), 1);
        let path = Path::new(&diff.to_right[0].path);
        assert!(path.exists(), "the copy is a file on the disk: {path:?}");
        assert_eq!(path.file_name(), Some(name.as_os_str()));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Bug: a folder was the same whatever was in the folders inside it that are left out.
    #[test]
    fn a_folder_with_something_in_it_that_is_left_out_is_not_called_the_same() {
        let root = crate::testing::Scratch::new("compare-left-out");
        let (l, r) = (root.path().join("left"), root.path().join("right"));
        for side in [&l, &r] {
            for folder in ["whole", "part", "linked", "changed"] {
                std::fs::create_dir_all(side.join(folder)).unwrap();
                std::fs::write(side.join(folder).join("a.txt"), "same").unwrap();
            }
            glint_win::files::make_junction(&side.join("linked\\way"), root.path()).unwrap();
        }
        std::fs::create_dir_all(l.join("part\\deeper\\node_modules")).unwrap();
        std::fs::create_dir_all(r.join("part\\deeper")).unwrap();
        std::fs::create_dir_all(r.join("changed\\node_modules")).unwrap();
        std::fs::write(r.join("changed\\a.txt"), "not the same").unwrap();
        let options = Options {
            subfolders: true,
            contents: true,
            hidden: true,
            exclude: vec!["node_modules".into()],
            stop: &|| false,
        };
        let diff = compare(&l, &r, &options).unwrap();
        let mut told: Vec<_> = diff.left.iter().map(|(name, word)| (name.as_str(), *word)).collect();
        told.sort_unstable();
        assert_eq!(told, [("changed", "differ"), ("whole", "same")]);
        assert_eq!(diff.left, diff.right);
    }

    #[test]
    fn names_that_differ_only_in_an_unpaired_surrogate_are_compared_apart() {
        let root = std::env::temp_dir().join(format!("glint-compare-surrogates-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (l, r) = (root.join("left"), root.join("right"));
        std::fs::create_dir_all(&l).unwrap();
        std::fs::create_dir_all(&r).unwrap();
        let (first, second) = (
            crate::testing::name_with("a", 0xD800, "b.txt"),
            crate::testing::name_with("a", 0xDBFF, "b.txt"),
        );
        std::fs::write(l.join(&first), "1").unwrap();
        std::fs::write(l.join(&second), "2").unwrap();
        std::fs::copy(l.join(&first), r.join(&first)).unwrap();
        let options = Options {
            subfolders: true,
            contents: true,
            hidden: true,
            exclude: Vec::new(),
            stop: &|| false,
        };
        let diff = compare(&l, &r, &options).unwrap();
        assert_eq!(
            diff.to_right,
            [Copy {
                path: l.join(&second),
                folder: r.clone(),
            }]
        );
        assert_eq!(diff.to_left, []);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A comparison of two big files stops while reading them when it is cancelled, not after both are read to
    /// the end.
    #[test]
    fn a_contents_comparison_stops_when_cancelled() {
        let root = std::env::temp_dir().join(format!("glint-compare-stop-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (l, r) = (root.join("left"), root.join("right"));
        std::fs::create_dir_all(&l).unwrap();
        std::fs::create_dir_all(&r).unwrap();
        let bytes = vec![7u8; 8 << 20];
        std::fs::write(l.join("big.bin"), &bytes).unwrap();
        std::fs::write(r.join("big.bin"), &bytes).unwrap();
        let calls = std::sync::atomic::AtomicUsize::new(0);
        // The entry's own check passes; the third check, inside the read loop, stops it.
        let stop = || calls.fetch_add(1, Ordering::Relaxed) >= 2;
        let options = Options {
            subfolders: true,
            contents: true,
            hidden: true,
            exclude: Vec::new(),
            stop: &stop,
        };
        let result = compare(&l, &r, &options);
        let _ = std::fs::remove_dir_all(&root);
        assert!(matches!(result, Err(Error::Cancelled)), "{result:?}");
    }

    /// A folder is "same" only when everything below it is, however many levels down, and a file at the
    /// bottom is still synced.
    #[test]
    fn compares_all_the_way_down_a_tree() {
        let root = std::env::temp_dir().join(format!("glint-compare-deep-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (mut left, mut right) = (root.join("left"), root.join("right"));
        std::fs::create_dir_all(&left).unwrap();
        std::fs::create_dir_all(&right).unwrap();
        for _ in 0..50 {
            left.push("d");
            right.push("d");
            std::fs::create_dir_all(&left).unwrap();
            std::fs::create_dir_all(&right).unwrap();
        }
        std::fs::write(left.join("deep.txt"), "deep").unwrap();
        let options = Options {
            subfolders: true,
            contents: true,
            hidden: true,
            exclude: Vec::new(),
            stop: &|| false,
        };
        let diff = compare(&root.join("left"), &root.join("right"), &options).unwrap();
        assert_eq!(diff.to_right.len(), 1);
        assert!(diff.to_right[0].path.ends_with("deep.txt"));
        assert_eq!(diff.left["d"], "differ");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn compares_down_through_subfolders_and_by_contents() {
        let root = std::env::temp_dir().join(format!("glint-compare-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (l, r) = (root.join("left"), root.join("right"));
        for dir in [r"sub\deep", "same", "empty", r"nested\empty"] {
            std::fs::create_dir_all(l.join(dir)).unwrap();
            std::fs::create_dir_all(r.join(dir)).unwrap();
        }
        let write = |p: &Path, text: &str| std::fs::write(p, text).unwrap();
        write(&l.join("only-left.txt"), "a");
        write(&r.join("only-right.txt"), "b");
        write(&l.join(r"same\x.txt"), "x");
        write(&r.join(r"same\x.txt"), "x");
        // Deep inside, the left has a file the right hasn't: the folder differs, and Sync copies just that file.
        write(&l.join(r"sub\deep\new.txt"), "n");
        // Same size and time, other bytes: only a content check sees it.
        write(&l.join("twin.txt"), "aaaa");
        write(&r.join("twin.txt"), "bbbb");
        let when = std::fs::metadata(l.join("twin.txt")).unwrap().modified().unwrap();
        File::options()
            .write(true)
            .open(r.join("twin.txt"))
            .unwrap()
            .set_modified(when)
            .unwrap();

        let options = |contents| Options {
            subfolders: true,
            contents,
            hidden: true,
            exclude: Vec::new(),
            stop: &|| false,
        };
        let diff = compare(&l, &r, &options(false)).unwrap();
        assert_eq!(diff.left["only-left.txt"], "unique");
        assert_eq!(diff.right["only-right.txt"], "unique");
        assert_eq!(diff.left["same"], "same");
        // Bug: nothing was said of folders that have no files, so they counted as not compared.
        for empty in ["empty", "nested"] {
            assert_eq!(
                (diff.left.get(empty), diff.right.get(empty)),
                (Some(&"same"), Some(&"same"))
            );
        }
        assert_eq!(diff.left["sub"], "differ");
        assert_eq!(diff.left["twin.txt"], "same");
        let copied: Vec<&str> = diff
            .to_right
            .iter()
            .filter_map(|c| c.path.file_name().and_then(OsStr::to_str))
            .collect();
        assert!(copied.contains(&"only-left.txt") && copied.contains(&"new.txt") && !copied.contains(&"sub"));
        let new = diff.to_right.iter().find(|c| c.path.ends_with("new.txt")).unwrap();
        assert!(new.folder.ends_with(r"right\sub\deep"));
        assert_eq!(diff.to_left.len(), 1);

        assert_eq!(compare(&l, &r, &options(true)).unwrap().left["twin.txt"], "differ");
        // Without subfolders, folders are left to the panes.
        let shallow = compare(
            &l,
            &r,
            &Options {
                subfolders: false,
                ..options(false)
            },
        )
        .unwrap();
        assert!(!shallow.left.contains_key("sub") && shallow.to_right.len() == 1);
        let stopped = compare(
            &l,
            &r,
            &Options {
                stop: &|| true,
                ..options(false)
            },
        );
        assert!(matches!(stopped, Err(Error::Cancelled)), "{stopped:?}");
        let _ = std::fs::remove_dir_all(&root);
    }
}
