//! Marks follow what Glint copies and moves. Between drives that keep streams Windows' engine and `CopyFileExW`
//! take a file's along, and only the marks kept apart from the file, beside it or on this PC, are carried. Those are
//! a read-only file's, whose streams can't be written. Where the homes differ (NTFS to exFAT and back) the marks are
//! read at the source and written at the destination. A move takes them out of the source's sidecar or the ledger.
//! A folder's own marks are always read and written, as no copy takes a folder's streams (Windows' engine makes the
//! folder anew, without them, and so does the queue).
//!
//! The faces: [`carry`] for a batch of files and folders, [`carry_files`] for the queue's files, [`carry_one`]
//! for one item, and [`taken`] and [`given`] for what is made in the place of another (read before the
//! original goes, written to what takes its place). The first three name each item whose marks didn't come along.

use super::{
    Change, Marks, Sidecars, Transfer, World, beside, caps, find, find_apart, line_in, real_with, sidecar, split,
    streams, work,
};
use glint_model::english;
use glint_model::marks::NotMarked;
use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

/// An item whose marks didn't come along. A copied or moved item keeps them where it was; for a made file they could
/// not be kept at all.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Uncarried {
    /// The item as it was asked for, as text.
    pub source: String,
    /// Where it went, as text.
    pub destination: String,
    /// Why its marks didn't come along.
    pub why: NotCarried,
}

/// Why an item's marks didn't come along, said in the interface's language. The error's text from Windows that some
/// carry is in Windows' language.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NotCarried {
    /// The `.glint-marks` beside the original, which may hold its marks, couldn't be read.
    Unread {
        /// The kind of the error reading it gave.
        kind: std::io::ErrorKind,
        /// The error's text.
        message: String,
    },
    /// The marks couldn't be kept where the item went.
    Refused(NotMarked),
}

impl std::fmt::Display for NotCarried {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            NotCarried::Unread { message, .. } => f.write_str(&crate::said(
                english!("The marks file beside the original couldn't be read: {message}"),
                &[("message", message)],
            )),
            NotCarried::Refused(why) => why.fmt(f),
        }
    }
}

/// Whether the volume of `path` keeps streams, as `caps::has_streams` says, remembered by folder for a few seconds:
/// the queue asks it of two paths for every file it copies, and a folder's files are all on one volume
/// (`has_streams` alone costs a Windows call each).
fn streams_here(path: &Path) -> bool {
    // Process-wide because every copy job on every tab asks about the same volumes, and the answers expire after 10 s.
    static KNOWN: Mutex<Option<HashMap<OsString, (bool, Instant)>>> = Mutex::new(None);
    let Some(folder) = path.parent().filter(|f| !f.as_os_str().is_empty()) else {
        return caps::has_streams(path);
    };
    let key = crate::fsx::lowercase(folder.as_os_str());
    if let Some(&(answer, at)) = KNOWN
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()
        .and_then(|m| m.get(&key))
        && at.elapsed() < Duration::from_secs(10)
    {
        return answer;
    }
    let answer = caps::has_streams(path);
    let mut known = KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
    let known = known.get_or_insert_with(HashMap::new);
    if known.len() > 512 {
        known.clear();
    }
    known.insert(key, (answer, Instant::now()));
    answer
}

/// The world as it is, with the volumes' answers remembered by folder.
pub(super) fn real<R>(f: impl FnOnce(&World<'_>) -> R) -> R {
    real_with(&streams_here, f)
}

/// What a list of pairs may hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Items {
    /// Files and folders, told apart by looking at each destination.
    Any,
    /// Files only, as the queue's are, so no destination is looked at.
    Files,
    /// Folders that went into ones that were there: such a one keeps the marks that it has. What is in it is carried by
    /// itself.
    Merged,
}

/// Carries the marks of each `(source, destination)` pair that Glint copied, moved or renamed, as `transfer` says. A
/// file's marks go when its streams didn't take them along, and a folder's own always go. Gives the pairs whose marks
/// didn't come along and stay where they were, for the caller to tell.
#[must_use = "the person is to be told of marks that didn't come along"]
pub fn carry(pairs: &[(String, String)], transfer: Transfer) -> Vec<Uncarried> {
    real(|w| carry_in(pairs, transfer, Items::Any, w))
}

/// [`carry`] for pairs known to be files, as the queue's are, so no pair is looked at to tell whether it is a folder.
#[must_use = "the person is to be told of marks that didn't come along"]
pub fn carry_files(pairs: &[(String, String)], transfer: Transfer) -> Vec<Uncarried> {
    real(|w| carry_in(pairs, transfer, Items::Files, w))
}

/// [`carry`] for copies of folders that went into ones that were there already. Those keep the marks that they have.
#[must_use = "the person is to be told of marks that didn't come along"]
pub fn carry_merged(pairs: &[(String, String)]) -> Vec<Uncarried> {
    real(|w| carry_in(pairs, Transfer::Copy, Items::Merged, w))
}

/// Takes away what `sources` have beside them and on this PC: they have moved, and their marks with them.
pub fn take_lines(sources: Vec<String>) {
    let after: Vec<_> = sources.into_iter().map(|source| (String::new(), source)).collect();
    real(|w| take_sources(&after, &HashSet::new(), &Sidecars::default(), w));
}

/// One pair (`carry` of a list of one).
#[must_use = "the person is to be told of marks that didn't come along"]
pub fn carry_one(source: &str, destination: &str, transfer: Transfer) -> Vec<Uncarried> {
    carry(&[(source.to_string(), destination.to_string())], transfer)
}

/// The marks of an original about to be recycled (or otherwise replaced), to hand to `given`.
#[must_use]
pub fn taken(original: &str) -> Marks {
    real(|w| find(original, w, &Sidecars::default()).marks)
}

/// Gives the file made in an original's place the marks `taken` from it, in the first home that takes them. Gives
/// back the item's refusal when no home took them, for the caller to tell.
#[must_use = "the person is to be told of marks that didn't come along"]
pub fn given(made: &str, marks: &Marks) -> Vec<Uncarried> {
    real(|w| given_in(made, marks, w))
}

fn given_in(made: &str, marks: &Marks, w: &World<'_>) -> Vec<Uncarried> {
    if marks.is_empty() {
        return Vec::new();
    }
    work(vec![(made.to_string(), Change::Put(marks.clone()))], w)
        .into_iter()
        .filter_map(|outcome| match outcome.after {
            Ok(_) => None,
            Err(why) => Some(left(made, made, NotCarried::Refused(why))),
        })
        .collect()
}

/// An item whose marks stay where they were, and why.
pub(super) fn left(source: &str, destination: &str, why: NotCarried) -> Uncarried {
    Uncarried {
        source: source.to_string(),
        destination: destination.to_string(),
        why,
    }
}

/// [`carry`] in the world `w`, of pairs that hold what `items` says.
fn carry_in(pairs: &[(String, String)], transfer: Transfer, items: Items, w: &World<'_>) -> Vec<Uncarried> {
    let sidecars = Sidecars::default();
    let mut uncarried: Vec<Uncarried> = Vec::new();
    let mut puts: Vec<(String, Change)> = Vec::new();
    // The source of each put, in the same order.
    let mut put_from: Vec<&str> = Vec::new();
    // Each put's destination with the source whose line goes once it is written (a move only).
    let mut after: Vec<(String, String)> = Vec::new();
    let mut seen: HashSet<&str> = HashSet::new();
    // Folder pairs: the ledger's lines under the source go under the destination, whatever the drives keep.
    let mut dirs: Vec<(&str, &str)> = Vec::new();
    for (source, dest) in pairs {
        let dest_dir = items == Items::Merged || (items == Items::Any && Path::new(dest).is_dir());
        if dest_dir && items == Items::Any && source.to_lowercase() != dest.to_lowercase() {
            dirs.push((source, dest));
        }
        if !seen.insert(dest.as_str()) || source.to_lowercase() == dest.to_lowercase() {
            continue;
        }
        // Between two drives that keep streams Windows took the file's own along, so only the homes apart from it
        // are read. They hold the marks of a file whose streams couldn't be written, such as a read-only file.
        let found = if !dest_dir && (w.streams)(Path::new(source)) && (w.streams)(Path::new(dest)) {
            find_apart(source, w, &sidecars)
        } else {
            find(source, w, &sidecars)
        };
        if found.marks.is_empty() && found.unread.is_none() {
            continue;
        }
        if std::fs::symlink_metadata(dest).is_err() {
            continue;
        }
        // Marks the destination's streams hold came with the file, and they are read before any home apart from it.
        let written = streams::read(Path::new(dest)).is_some()
            || (items == Items::Merged && !find_apart(dest, w, &sidecars).marks.is_empty());
        // The source's marks may be on a line of a `.glint-marks` that can't be read, so none are carried and its lines
        // stay where they are.
        if let Some(error) = found.unread {
            if !written {
                let why = NotCarried::Unread {
                    kind: error.kind(),
                    message: error.to_string(),
                };
                uncarried.push(left(source, dest, why));
            }
            continue;
        }
        if !written {
            puts.push((dest.clone(), Change::Put(found.marks)));
            put_from.push(source);
        }
        if transfer == Transfer::Move {
            after.push((if written { String::new() } else { dest.clone() }, source.clone()));
        }
    }
    if !dirs.is_empty() && !w.ledger_empty() {
        uncarried.extend(carry_under(&dirs, transfer, w));
    }
    let mut wrote: HashSet<String> = HashSet::new();
    if !puts.is_empty() {
        for (outcome, source) in work(puts, w).into_iter().zip(put_from) {
            match outcome.after {
                Ok(_) => {
                    wrote.insert(outcome.path);
                }
                Err(why) => uncarried.push(left(source, &outcome.path, NotCarried::Refused(why))),
            }
        }
    }
    take_sources(&after, &wrote, &sidecars, w);
    uncarried
}

/// The ledger's lines under each folder of `dirs` go under the folder it became; gives the folders whose lines stay
/// under the source, as the ledger couldn't be saved.
fn carry_under(dirs: &[(&str, &str)], transfer: Transfer, w: &World<'_>) -> Vec<Uncarried> {
    let mut ledger = w.ledger();
    let carried: Vec<&(&str, &str)> = dirs
        .iter()
        .filter(|(source, dest)| ledger.carry_under(source, dest, transfer) > 0)
        .collect();
    // A save that fails drops the change.
    match ledger.save() {
        Ok(()) => Vec::new(),
        Err(error) => {
            let why = NotMarked::Ledger {
                kind: error.kind(),
                message: error.to_string(),
            };
            carried
                .into_iter()
                .map(|(source, dest)| left(source, dest, NotCarried::Refused(why.clone())))
                .collect()
        }
    }
}

/// After a move, each source's line goes from its folder's sidecar (one write a folder) and from the ledger, once its
/// marks are written where it went (`wrote`) or came with it (an empty destination in `after`).
fn take_sources(after: &[(String, String)], wrote: &HashSet<String>, sidecars: &Sidecars, w: &World<'_>) {
    let mut lines: HashMap<OsString, (PathBuf, Vec<(String, Marks)>)> = HashMap::new();
    let mut ledger_gone: Vec<&str> = Vec::new();
    for (dest, source) in after {
        if !dest.is_empty() && !wrote.contains(dest) {
            continue; // not written: the source's line is all that is left of them
        }
        if let Some((folder, name)) = split(source)
            && line_in(&sidecar(sidecars, &folder), &name).is_some()
        {
            lines
                .entry(crate::fsx::lowercase(folder.as_os_str()))
                .or_insert_with(|| (folder, Vec::new()))
                .1
                .push((name, Marks::default()));
        }
        ledger_gone.push(source);
    }
    for (folder, changes) in lines.into_values() {
        if let Err(error) = beside::change(&folder, &changes, w.now) {
            crate::crash::note(format_args!(
                "couldn't move the marks beside the items of {}: {error}",
                folder.display()
            ));
        }
    }
    if !ledger_gone.is_empty() && !w.ledger_empty() {
        let mut ledger = w.ledger();
        for source in ledger_gone {
            ledger.take(source);
        }
        ledger.save_or_note();
    }
}

#[cfg(test)]
#[expect(clippy::disallowed_methods, reason = "tests check their own paths as text")]
mod tests {
    use super::*;
    use crate::marks::ledger::Ledger;
    use crate::marks::testing::{marked, world};
    use crate::marks::{Home, caps};
    use std::path::Path;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// A folder of the test's own, empty.
    fn folder() -> PathBuf {
        // Process-wide, as tests run at once on threads of this process.
        static N: AtomicUsize = AtomicUsize::new(0);
        let d = std::env::temp_dir().join(format!(
            "glint-carry-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&d);
        let _ = std::fs::create_dir_all(&d);
        d
    }

    fn ledger_in(dir: &Path) -> Mutex<Ledger> {
        Mutex::new(Ledger::open(Some(dir.join("marks.jsonl"))))
    }

    fn file(dir: &Path, name: &str) -> String {
        let p = dir.join(name);
        std::fs::write(&p, b"hello").unwrap();
        p.to_string_lossy().into_owned()
    }

    fn pair(a: &str, b: &str) -> (String, String) {
        (a.to_string(), b.to_string())
    }

    fn sidecar_text(dir: &Path) -> String {
        std::fs::read_to_string(dir.join(".glint-marks")).unwrap_or_default()
    }

    fn beside_label(dir: &Path, name: &str) -> Option<String> {
        let side = beside::read(dir)?;
        beside::line(&side, name).and_then(|l| l.marks.label.clone())
    }

    fn no(_: &Path) -> bool {
        false
    }

    /// Makes `path` read-only, and gives back the permissions that make it writable again.
    fn read_only(path: &str) -> std::fs::Permissions {
        let writable = std::fs::metadata(path).unwrap().permissions();
        let mut read_only = writable.clone();
        read_only.set_readonly(true);
        std::fs::set_permissions(path, read_only).unwrap();
        writable
    }

    /// A read-only file's streams can't be written, so on a drive with streams its marks are kept beside it. A
    /// move or a copy between two folders with streams lost them without a word: no stream took them along, and
    /// nothing kept apart from the file was looked for.
    #[test]
    fn a_read_only_files_marks_kept_beside_it_follow_a_move_and_a_copy_between_folders_with_streams() {
        let dir = folder();
        if !caps::has_streams(&dir) {
            return;
        }
        let l = ledger_in(&dir);
        let w = world(&l, &caps::has_streams);
        let (a, c) = (file(&dir, "a.txt"), file(&dir, "c.txt"));
        let writable = read_only(&a);
        read_only(&c);
        let put = work(
            vec![
                (a.clone(), Change::Put(marked("Red"))),
                (c.clone(), Change::Put(marked("Blue"))),
            ],
            &w,
        );
        assert!(put.iter().all(|o| matches!(o.after, Ok((_, Home::Beside)))), "{put:?}");
        let sub = dir.join("sub");
        std::fs::create_dir(&sub).unwrap();
        let (a_to, c_to) = (
            sub.join("a.txt").to_string_lossy().into_owned(),
            sub.join("c.txt").to_string_lossy().into_owned(),
        );
        // A rename as Windows' engine makes it, then a copy as the queue makes it (`CopyFileExW` keeps read-only).
        std::fs::rename(&a, &a_to).unwrap();
        let moved = carry_in(&[pair(&a, &a_to)], Transfer::Move, Items::Any, &w);
        std::fs::copy(&c, &c_to).unwrap();
        let copied = carry_in(&[pair(&c, &c_to)], Transfer::Copy, Items::Files, &w);
        let read = |path: &str| {
            let found = find(path, &w, &Sidecars::default());
            (found.marks, found.home)
        };
        let (a_now, c_now) = (read(&a_to), read(&c_to));
        for path in [&a_to, &c, &c_to] {
            std::fs::set_permissions(path, writable.clone()).unwrap();
        }
        assert_eq!((moved, copied), (vec![], vec![]));
        assert_eq!(a_now, (marked("Red"), Some(Home::Beside)));
        assert_eq!(c_now, (marked("Blue"), Some(Home::Beside)));
        assert_eq!(beside_label(&dir, "a.txt"), None, "the moved file's line went with it");
        assert_eq!(
            beside_label(&dir, "c.txt").as_deref(),
            Some("Blue"),
            "the original of a copy keeps its line"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A read-only file in a folder that can't keep a sidecar has its marks in the ledger: they follow it too.
    #[test]
    fn a_read_only_files_marks_in_the_ledger_follow_a_move_between_folders_with_streams() {
        let dir = folder();
        if !caps::has_streams(&dir) {
            return;
        }
        let l = ledger_in(&dir);
        let w = world(&l, &caps::has_streams);
        let a = file(&dir, "a.txt");
        l.lock()
            .unwrap()
            .put(&a, &marked("Red"), glint_model::marks::Why::Shut, 1);
        let writable = read_only(&a);
        let sub = dir.join("sub");
        std::fs::create_dir(&sub).unwrap();
        let a_to = sub.join("a.txt").to_string_lossy().into_owned();
        std::fs::rename(&a, &a_to).unwrap();
        let moved = carry_in(&[pair(&a, &a_to)], Transfer::Move, Items::Files, &w);
        let found = find(&a_to, &w, &Sidecars::default());
        std::fs::set_permissions(&a_to, writable).unwrap();
        assert_eq!(moved, []);
        assert_eq!((found.marks, found.home), (marked("Red"), Some(Home::Beside)));
        assert!(l.lock().unwrap().get(&a).is_none(), "the old path's line went");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn between_two_folders_that_keep_streams_a_file_with_no_marks_kept_apart_writes_nothing() {
        let (src, dst) = (folder(), folder());
        let l = ledger_in(&src);
        let a = file(&src, "a.txt");
        file(&src, "b.txt");
        beside::change(&src, &[("b.txt".into(), marked("Red"))], 5).unwrap();
        let planted = std::fs::read(src.join(".glint-marks")).unwrap();
        let copy = file(&dst, "a.txt");
        assert_eq!(
            carry_in(&[pair(&a, &copy)], Transfer::Copy, Items::Any, &world(&l, &|_| true)),
            []
        );
        assert_eq!(
            carry_in(&[pair(&a, &copy)], Transfer::Move, Items::Any, &world(&l, &|_| true)),
            []
        );
        assert_eq!(std::fs::read(src.join(".glint-marks")).unwrap(), planted);
        assert!(!dst.join(".glint-marks").exists());
        assert!(l.lock().unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&src);
        let _ = std::fs::remove_dir_all(&dst);
    }

    /// The marks a file's streams took along are read before any home apart from it, so a stale line kept beside the
    /// original is not put over them, and a move takes that line out.
    #[test]
    fn marks_that_came_in_a_files_streams_stand_over_a_stale_line_kept_beside_it() {
        let (src, dst) = (folder(), folder());
        if !caps::has_streams(&src) || !caps::has_streams(&dst) {
            return;
        }
        let l = ledger_in(&src);
        let w = world(&l, &caps::has_streams);
        let a = file(&src, "a.txt");
        streams::write(Path::new(&a), &marked("Red")).unwrap();
        beside::change(&src, &[("a.txt".into(), marked("Blue"))], 5).unwrap();
        let to = dst.join("a.txt").to_string_lossy().into_owned();
        std::fs::copy(&a, &to).unwrap();
        assert_eq!(carry_in(&[pair(&a, &to)], Transfer::Copy, Items::Any, &w), []);
        assert_eq!(streams::read(Path::new(&to)), Some(marked("Red")));
        assert!(!dst.join(".glint-marks").exists());
        assert_eq!(
            beside_label(&src, "a.txt").as_deref(),
            Some("Blue"),
            "a copy leaves the original's folder as it was"
        );
        std::fs::remove_file(&to).unwrap();
        std::fs::rename(&a, &to).unwrap();
        assert_eq!(carry_in(&[pair(&a, &to)], Transfer::Move, Items::Any, &w), []);
        assert_eq!(streams::read(Path::new(&to)), Some(marked("Red")));
        assert_eq!(beside_label(&src, "a.txt"), None);
        let _ = std::fs::remove_dir_all(&src);
        let _ = std::fs::remove_dir_all(&dst);
    }

    #[test]
    fn a_folder_copied_between_two_drives_with_streams_keeps_its_own_marks_and_a_file_is_not_read() {
        let (src, dst) = (folder(), folder());
        if !caps::has_streams(&dst) {
            return;
        }
        let l = ledger_in(&src);
        let (from, to) = (src.join("album"), dst.join("album"));
        std::fs::create_dir(&from).unwrap();
        std::fs::create_dir(&to).unwrap();
        let (from, to) = (from.to_string_lossy().into_owned(), to.to_string_lossy().into_owned());
        streams::write(Path::new(&from), &marked("Red")).unwrap();
        // A file whose copy lost its streams some other way: between two such drives it is not Glint's to mend.
        let (a, copy) = (file(&src, "a.txt"), file(&dst, "a.txt"));
        streams::write(Path::new(&a), &marked("Blue")).unwrap();
        carry_in(
            &[pair(&from, &to), pair(&a, &copy)],
            Transfer::Copy,
            Items::Any,
            &world(&l, &|_| true),
        );
        assert_eq!(streams::read(Path::new(&to)), Some(marked("Red")));
        assert_eq!(
            streams::read(Path::new(&from)),
            Some(marked("Red")),
            "a copy leaves the original its marks"
        );
        assert_eq!(streams::read(Path::new(&copy)), None);
        // The queue's files are not looked at.
        let to2 = dst.join("album2");
        std::fs::create_dir(&to2).unwrap();
        carry_in(
            &[pair(&from, &to2.to_string_lossy())],
            Transfer::Copy,
            Items::Files,
            &world(&l, &|_| true),
        );
        assert_eq!(streams::read(&to2), None);
        let _ = std::fs::remove_dir_all(&src);
        let _ = std::fs::remove_dir_all(&dst);
    }

    #[test]
    fn a_copy_from_marks_beside_the_files_to_a_folder_with_streams_has_them_in_its_streams() {
        let (src, dst) = (folder(), folder());
        if !caps::has_streams(&dst) {
            return;
        }
        let l = ledger_in(&src);
        let a = file(&src, "a.txt");
        beside::change(&src, &[("a.txt".into(), marked("Red"))], 5).unwrap();
        let copy = file(&dst, "a.txt");
        let from = format!("{}{}", src.display(), std::path::MAIN_SEPARATOR);
        carry_in(
            &[pair(&a, &copy)],
            Transfer::Copy,
            Items::Any,
            &world(&l, &|p| !p.starts_with(&from)),
        );
        assert_eq!(streams::read(Path::new(&copy)), Some(marked("Red")));
        assert_eq!(
            beside_label(&src, "a.txt").as_deref(),
            Some("Red"),
            "the source keeps its line"
        );
        let _ = std::fs::remove_dir_all(&src);
        let _ = std::fs::remove_dir_all(&dst);
    }

    #[test]
    fn a_move_from_marks_beside_the_files_to_streams_takes_the_line_and_an_empty_sidecar_goes() {
        let (src, dst) = (folder(), folder());
        if !caps::has_streams(&dst) {
            return;
        }
        let l = ledger_in(&src);
        let a = file(&src, "a.txt");
        beside::change(&src, &[("a.txt".into(), marked("Red"))], 5).unwrap();
        let copy = file(&dst, "a.txt");
        let from = format!("{}{}", src.display(), std::path::MAIN_SEPARATOR);
        carry_in(
            &[pair(&a, &copy)],
            Transfer::Move,
            Items::Any,
            &world(&l, &|p| !p.starts_with(&from)),
        );
        assert_eq!(streams::read(Path::new(&copy)), Some(marked("Red")));
        assert!(!src.join(".glint-marks").exists(), "{}", sidecar_text(&src));
        let _ = std::fs::remove_dir_all(&src);
        let _ = std::fs::remove_dir_all(&dst);
    }

    #[test]
    fn a_move_from_streams_to_a_folder_without_leaves_the_line_beside_the_destination() {
        let (src, dst) = (folder(), folder());
        if !caps::has_streams(&src) {
            return;
        }
        let l = ledger_in(&src);
        let a = file(&src, "a.txt");
        streams::write(Path::new(&a), &marked("Red")).unwrap();
        let copy = file(&dst, "a.txt");
        let to = format!("{}{}", dst.display(), std::path::MAIN_SEPARATOR);
        carry_in(
            &[pair(&a, &copy)],
            Transfer::Move,
            Items::Any,
            &world(&l, &|p| !p.starts_with(&to)),
        );
        assert_eq!(beside_label(&dst, "a.txt").as_deref(), Some("Red"));
        assert!(streams::read(Path::new(&copy)).is_none());
        let _ = std::fs::remove_dir_all(&src);
        let _ = std::fs::remove_dir_all(&dst);
    }

    #[test]
    fn a_rename_in_a_folder_without_streams_renames_the_line_and_keeps_the_others_and_unknown_keys() {
        let dir = folder();
        let l = ledger_in(&dir);
        let fixture = format!(
            "{}/../../tests/fixtures/marks/later-version.glint-marks",
            env!("CARGO_MANIFEST_DIR")
        );
        std::fs::copy(fixture, dir.join(".glint-marks")).unwrap();
        let (_a, b) = (file(&dir, "a.txt"), file(&dir, "b.txt"));
        let c = dir.join("c.txt").to_string_lossy().into_owned();
        std::fs::rename(&b, &c).unwrap();
        carry_in(&[pair(&b, &c)], Transfer::Move, Items::Any, &world(&l, &no));
        let text = sidecar_text(&dir);
        assert_eq!(text.lines().next(), Some("{\"glint-marks\":2}"), "{text}");
        let side = beside::read(&dir).unwrap();
        assert_eq!(
            beside::line(&side, "c.txt").map(|l| l.marks.tags.clone()),
            Some(vec!["y".to_string()])
        );
        assert!(beside::line(&side, "b.txt").is_none());
        let a_line = text.lines().find(|l| l.contains("a.txt")).unwrap_or("");
        assert!(
            a_line.contains("\"rating\":4") && a_line.contains("\"color\":\"#ff8800\""),
            "{a_line}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_item_whose_marks_are_in_the_ledger_keeps_them_there_under_its_new_path() {
        let (src, dst) = (folder(), folder());
        // A folder that can't hold a sidecar sends the marks to the ledger.
        std::fs::create_dir(dst.join(".glint-marks")).unwrap();
        let l = ledger_in(&src);
        let a = file(&src, "a.txt");
        let copy = file(&dst, "a.txt");
        l.lock()
            .unwrap()
            .put(&a, &marked("Red"), glint_model::marks::Why::Shut, 1);
        carry_in(&[pair(&a, &copy)], Transfer::Move, Items::Any, &world(&l, &no));
        let ledger = l.lock().unwrap();
        assert_eq!(ledger.get(&copy).map(|line| line.marks.clone()), Some(marked("Red")));
        assert!(ledger.get(&a).is_none());
        let _ = std::fs::remove_dir_all(&src);
        let _ = std::fs::remove_dir_all(&dst);
    }

    #[test]
    fn twenty_pairs_of_one_folder_cost_one_write_of_its_sidecar() {
        let (src, dst) = (folder(), folder());
        let l = ledger_in(&src);
        let names: Vec<String> = (0..20).map(|i| format!("f{i}.txt")).collect();
        let changes: Vec<(String, Marks)> = names.iter().map(|n| (n.clone(), marked("Red"))).collect();
        let pairs: Vec<(String, String)> = names.iter().map(|n| pair(&file(&src, n), &file(&dst, n))).collect();
        beside::change(&src, &changes, 5).unwrap();
        // Watches the destination's sidecar for as many different modified times as writes it sees.
        let stop = std::sync::atomic::AtomicBool::new(false);
        let watched = dst.join(".glint-marks");
        let seen = std::thread::scope(|scope| {
            let sampler = scope.spawn(|| {
                let mut stamps = Vec::new();
                while !stop.load(Ordering::Relaxed) {
                    if let Ok(t) = std::fs::metadata(&watched).and_then(|m| m.modified())
                        && stamps.last() != Some(&t)
                    {
                        stamps.push(t);
                    }
                    std::thread::yield_now();
                }
                stamps
            });
            carry_in(&pairs, Transfer::Copy, Items::Any, &world(&l, &no));
            stop.store(true, Ordering::Relaxed);
            sampler.join().unwrap_or_default()
        });
        assert!(seen.len() <= 1, "{} writes", seen.len());
        assert_eq!(beside::read(&dst).map(|b| b.lines.len()), Some(20));
        let _ = std::fs::remove_dir_all(&src);
        let _ = std::fs::remove_dir_all(&dst);
    }

    #[test]
    fn pairs_that_cannot_be_carried_change_nothing_and_do_not_panic() {
        let (src, dst) = (folder(), folder());
        let l = ledger_in(&src);
        let a = file(&src, "a.txt");
        beside::change(&src, &[("a.txt".into(), marked("Red"))], 5).unwrap();
        let planted = std::fs::read(src.join(".glint-marks")).unwrap();
        let never = |d: &Path| d.join("never.txt").to_string_lossy().into_owned();
        let pairs = [
            pair(&never(&src), &never(&dst)),
            pair(&a, &never(&dst)),
            pair("", ""),
            pair("\u{0}\u{1}*?|", "\u{0}"),
            pair("C:\\", "C:\\"),
            pair("notes\\a.txt", "\\\\?\\nope\\x"),
            pair(&a, &a),
        ];
        for transfer in [Transfer::Copy, Transfer::Move] {
            carry_in(&[], transfer, Items::Any, &world(&l, &no));
            carry_in(&pairs, transfer, Items::Any, &world(&l, &no));
        }
        assert_eq!(carry(&[], Transfer::Move), []);
        assert_eq!(std::fs::read(src.join(".glint-marks")).unwrap(), planted);
        assert!(!dst.join(".glint-marks").exists());
        assert!(l.lock().unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&src);
        let _ = std::fs::remove_dir_all(&dst);
    }

    /// A ledger file holding these lines (`rest` carries a key a later version wrote), opened.
    fn seeded(dir: &Path, names: &[&str]) -> Mutex<Ledger> {
        let lines: Vec<glint_model::marks::Line> = names
            .iter()
            .map(|n| {
                let mut rest = serde_json::Map::new();
                rest.insert("future".into(), serde_json::json!({ "n": 3 }));
                glint_model::marks::Line {
                    name: n.to_string(),
                    marks: marked("Red"),
                    at: 77,
                    why: Some(glint_model::marks::Why::Away),
                    rest,
                }
            })
            .collect();
        std::fs::write(dir.join("marks.jsonl"), glint_model::marks::write_ledger(&lines)).unwrap();
        ledger_in(dir)
    }

    #[test]
    fn a_renamed_folder_takes_the_ledgers_lines_under_it_two_levels_deep_and_a_copy_keeps_both() {
        let dir = folder();
        let (old, new) = (dir.join("old"), dir.join("new"));
        std::fs::create_dir_all(old.join("a").join("b")).unwrap();
        let deep = old.join("a").join("b").join("X.txt").to_string_lossy().into_owned();
        let top = old.join("t.txt").to_string_lossy().into_owned();
        let l = seeded(&dir, &[&deep, &top]);
        std::fs::rename(&old, &new).unwrap();
        // A copy first (the source is gone, but its lines are what is carried): both stay.
        carry_in(
            &[pair(&old.to_string_lossy(), &new.to_string_lossy())],
            Transfer::Copy,
            Items::Any,
            &world(&l, &no),
        );
        let moved_deep = new.join("a").join("b").join("X.txt").to_string_lossy().into_owned();
        {
            let g = l.lock().unwrap();
            assert!(g.get(&deep).is_some() && g.get(&moved_deep).is_some());
        }
        carry_in(
            &[pair(&old.to_string_lossy(), &new.to_string_lossy())],
            Transfer::Move,
            Items::Any,
            &world(&l, &no),
        );
        let g = l.lock().unwrap();
        assert!(g.get(&deep).is_none() && g.get(&top).is_none());
        let line = g.get(&moved_deep).unwrap();
        assert_eq!(
            (line.at, line.why, line.marks.clone()),
            (77, Some(glint_model::marks::Why::Away), marked("Red"))
        );
        assert_eq!(line.name, moved_deep, "the name keeps its case below the folder");
        assert_eq!(line.rest["future"]["n"], 3);
        assert!(g.waits_in(&new.join("a").join("b").to_string_lossy()));
        assert!(!g.waits_in(&old.join("a").join("b").to_string_lossy()));
        drop(g);
        let again = Ledger::open(Some(dir.join("marks.jsonl")));
        assert!(again.get(&moved_deep).is_some() && again.get(&deep).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_folder_whose_name_starts_another_s_moves_only_its_own_lines() {
        let dir = folder();
        let (b, bc, to) = (dir.join("b"), dir.join("bc"), dir.join("moved"));
        std::fs::create_dir_all(&b).unwrap();
        std::fs::create_dir_all(&bc).unwrap();
        std::fs::create_dir_all(&to).unwrap();
        let (inb, inbc) = (
            b.join("x.txt").to_string_lossy().into_owned(),
            bc.join("y.txt").to_string_lossy().into_owned(),
        );
        let l = seeded(&dir, &[&inb, &inbc]);
        carry_in(
            &[pair(&b.to_string_lossy(), &to.to_string_lossy())],
            Transfer::Move,
            Items::Any,
            &world(&l, &no),
        );
        let g = l.lock().unwrap();
        assert!(g.get(&inb).is_none());
        assert!(g.get(&to.join("x.txt").to_string_lossy()).is_some());
        assert!(g.get(&inbc).is_some(), "bc is not under b");
        assert_eq!(g.lines().count(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Whether `left` names only the pair `(source, destination)`, for the reason `why` tells.
    fn names_only(left: &[Uncarried], source: &str, destination: &str, why: impl Fn(&NotCarried) -> bool) -> bool {
        matches!(left, [one] if one.source == source && one.destination == destination && why(&one.why))
    }

    /// The `.glint-marks` that may hold the original's marks can't be read, so none come along, its line stays and the
    /// item is named. They were left behind without a word.
    #[test]
    fn marks_behind_a_sidecar_that_cannot_be_read_stay_where_they_are_and_the_item_is_named() {
        use std::io::ErrorKind;
        let (src, dst) = (folder(), folder());
        let l = ledger_in(&dst);
        let a = file(&src, "a.txt");
        beside::change(&src, &[("a.txt".into(), marked("Red"))], 5).unwrap();
        let sidecar = src.join(".glint-marks");
        let planted = std::fs::read(&sidecar).unwrap();
        let copy = file(&dst, "a.txt");
        // Everyone (S-1-1-0) may delete it but not read it, as on a share where another account wrote it.
        crate::testing::icacls(&sidecar, &["/deny", "*S-1-1-0:(RD)"]);
        let copied = carry_in(&[pair(&a, &copy)], Transfer::Copy, Items::Any, &world(&l, &no));
        let moved = carry_in(&[pair(&a, &copy)], Transfer::Move, Items::Any, &world(&l, &no));
        crate::testing::icacls(&sidecar, &["/remove:d", "*S-1-1-0"]);
        let unread = |why: &NotCarried| {
            matches!(
                why,
                NotCarried::Unread {
                    kind: ErrorKind::PermissionDenied,
                    ..
                }
            )
        };
        assert!(names_only(&copied, &a, &copy, unread), "{copied:?}");
        assert!(names_only(&moved, &a, &copy, unread), "{moved:?}");
        assert_eq!(std::fs::read(&sidecar).unwrap(), planted);
        assert!(!dst.join(".glint-marks").exists());
        assert!(l.lock().unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&src);
        let _ = std::fs::remove_dir_all(&dst);
    }

    /// Where the item went, its folder's `.glint-marks` can't be read, so its marks can't be kept there, the
    /// original's line stays and the item is named. They were left behind without a word.
    #[test]
    fn marks_the_destination_refuses_stay_with_the_original_and_the_item_is_named() {
        let (src, dst) = (folder(), folder());
        let l = ledger_in(&src);
        let a = file(&src, "a.txt");
        beside::change(&src, &[("a.txt".into(), marked("Red"))], 5).unwrap();
        let copy = file(&dst, "a.txt");
        file(&dst, "other.txt");
        beside::change(&dst, &[("other.txt".into(), marked("Blue"))], 5).unwrap();
        let theirs = dst.join(".glint-marks");
        let planted = std::fs::read(&theirs).unwrap();
        crate::testing::icacls(&theirs, &["/deny", "*S-1-1-0:(RD)"]);
        let left = carry_in(&[pair(&a, &copy)], Transfer::Move, Items::Any, &world(&l, &no));
        crate::testing::icacls(&theirs, &["/remove:d", "*S-1-1-0"]);
        let refused = |why: &NotCarried| matches!(why, NotCarried::Refused(NotMarked::Beside { .. }));
        assert!(names_only(&left, &a, &copy, refused), "{left:?}");
        assert_eq!(
            beside_label(&src, "a.txt").as_deref(),
            Some("Red"),
            "the original keeps its line"
        );
        assert_eq!(std::fs::read(&theirs).unwrap(), planted);
        assert!(l.lock().unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&src);
        let _ = std::fs::remove_dir_all(&dst);
    }

    /// The ledger's lines under a folder that can't be saved under its new path stay under the old one, and the
    /// folder is named. The marks of the items in it were left behind without a word.
    #[test]
    fn a_folders_ledger_lines_that_cannot_be_saved_under_its_new_path_stay_and_the_folder_is_named() {
        let dir = folder();
        let (old, new) = (dir.join("old"), dir.join("a folder with a longer name"));
        std::fs::create_dir(&old).unwrap();
        let inside = old.join("x.txt").to_string_lossy().into_owned();
        let file = dir.join("marks.jsonl");
        let mut first = Ledger::open(Some(file.clone()));
        first.put(&inside, &marked("Red"), glint_model::marks::Why::Away, 1);
        first.save().unwrap();
        // Room for the line under the old path, and not under the new one.
        let room = usize::try_from(std::fs::metadata(&file).unwrap().len()).unwrap() + 10;
        let l = Mutex::new(Ledger::open_capped(Some(file.clone()), room));
        std::fs::rename(&old, &new).unwrap();
        let (old, new) = (old.to_string_lossy(), new.to_string_lossy());
        let left = carry_in(&[pair(&old, &new)], Transfer::Move, Items::Any, &world(&l, &no));
        let unsaved = |why: &NotCarried| {
            matches!(
                why,
                NotCarried::Refused(NotMarked::Ledger { kind, .. }) if *kind == std::io::ErrorKind::FileTooLarge
            )
        };
        assert!(names_only(&left, &old, &new, unsaved), "{left:?}");
        assert!(
            l.lock().unwrap().get(&inside).is_some(),
            "the line stays under the old path"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// When every home refuses, `given` keeps nothing, but the refusal comes back named by the item that was to
    /// have the marks.
    #[test]
    fn a_give_no_home_takes_is_reported_with_why() {
        let dir = folder();
        let made = file(&dir, "a.png");
        // The folder's `.glint-marks` is a directory, so it can't be read, and the ledger's path is one too, so
        // there is no home to fall back to.
        std::fs::create_dir(dir.join(".glint-marks")).unwrap();
        let nowhere = dir.join("nowhere");
        std::fs::create_dir(&nowhere).unwrap();
        let l = Mutex::new(Ledger::open(Some(nowhere)));
        let w = world(&l, &no);
        let left = given_in(&made, &marked("Red"), &w);
        assert_eq!(left.len(), 1, "{left:?}");
        assert_eq!(left[0].source, made, "the item that was to have them is named");
        assert!(matches!(left[0].why, NotCarried::Refused(_)), "{:?}", left[0].why);
        assert_eq!(
            find(&made, &w, &Sidecars::default()).marks,
            Marks::default(),
            "no home could keep them"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_made_in_anothers_place_gets_its_marks() {
        let dir = folder();
        let l = ledger_in(&dir);
        let w = world(&l, &no);
        let original = file(&dir, "a.png");
        let all = Marks {
            label: Some("Important".into()),
            tags: vec!["Work".into(), "Red".into()],
            comment: Some("mode 4".into()),
        };
        work(vec![(original.clone(), Change::Put(all.clone()))], &w);
        let marks = find(&original, &w, &Sidecars::default()).marks;
        assert_eq!(marks, all);
        std::fs::remove_file(&original).unwrap();
        let made = file(&dir, "a.jpg");
        assert!(given_in(&made, &marks, &w).is_empty(), "the marks were kept");
        let read = find(&made, &w, &Sidecars::default());
        assert_eq!((read.marks, read.home), (all, Some(Home::Beside)));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
