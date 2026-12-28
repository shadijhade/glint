//! The second home: `.glint-marks`, a hidden JSON Lines file in the item's folder, for drives without streams.
//! Written whole through a temp file that takes its name; read on any drive, capped.

#![deny(clippy::indexing_slicing)]

use crate::host::async_runtime::JoinError;
use crate::said;
use glint_model::english;
use glint_model::entries::attr::READONLY;
use glint_model::marks::lines::BESIDE_MAX_BYTES;
use glint_model::marks::{BESIDE_NAME, Beside, Line, Marks, read_beside, write_beside};
use glint_model::paths::into_text;
use glint_win::files::attributes;
use std::collections::{HashMap, HashSet};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

/// Why marks couldn't be kept beside a folder's items, or moved into them.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The path isn't a folder.
    #[error("{}", said(english!("This folder can't keep marks beside its items"), &[]))]
    NotAFolder,
    /// The marks file goes past the caps of what is read, so writing it back would lose the rest. The same words as
    /// [`NotMarked::BesideTooBig`](glint_model::marks::NotMarked::BesideTooBig)'s, which an item refused for it gets.
    #[error("{}", said(english!("This folder's marks file is too big to change"), &[]))]
    TooBig,
    /// The marks file is there but couldn't be read, so what it holds isn't known.
    #[error(transparent)]
    Unreadable(io::Error),
    /// The marks file couldn't be written.
    #[error(transparent)]
    Io(#[from] io::Error),
    /// The blocking task panicked or ended without an answer.
    #[error(transparent)]
    Task(#[from] JoinError),
}

/// Writes of one process don't interleave: held from the read to the write. It has the folders of each [`Leaving`].
static WRITING: Mutex<Vec<Arc<HashSet<PathBuf>>>> = Mutex::new(Vec::new());

/// While it is held, a folder that items are moved out of, or one in it, keeps the lines of those that have gone. The marks of
/// many go along at once, and a change of marks there meanwhile would drop them.
pub(crate) struct Leaving(Arc<HashSet<PathBuf>>);

impl Leaving {
    /// For a move of `items`.
    pub(crate) fn of(items: &[PathBuf]) -> Self {
        let folders = items.iter().filter_map(|item| item.parent());
        let folders = Arc::new(folders.map(Path::to_path_buf).collect());
        WRITING
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(Arc::clone(&folders));
        Leaving(folders)
    }
}

impl Drop for Leaving {
    fn drop(&mut self) {
        let mut leaving = WRITING.lock().unwrap_or_else(PoisonError::into_inner);
        leaving.retain(|folders| !Arc::ptr_eq(folders, &self.0));
    }
}

/// A parsed `.glint-marks` indexed by lowercase name for O(1) per-item lookup in large folders.
#[derive(Debug)]
pub struct IndexedBeside {
    beside: Beside,
    index: HashMap<String, usize>,
}

impl IndexedBeside {
    /// Indexes `beside`'s lines by lowercase name.
    #[must_use]
    pub fn from_beside(beside: Beside) -> Self {
        let mut index = HashMap::with_capacity(beside.lines.len());
        for (i, line) in beside.lines.iter().enumerate() {
            index.entry(line.name.to_lowercase()).or_insert(i);
        }
        Self { beside, index }
    }

    /// O(1) case-insensitive lookup, using a stack buffer for ASCII filenames to avoid heap allocations.
    #[must_use]
    pub fn line(&self, name: &str) -> Option<&Line> {
        let mut buf = [0u8; 256];
        let idx = match ascii_lowercase(name, &mut buf) {
            Some(lower) => self.index.get(lower),
            None => self.index.get(&name.to_lowercase()),
        };
        idx.and_then(|&i| self.beside.lines.get(i))
    }
}

/// `name` in lower case, written in `buf`; None when it isn't ASCII or doesn't fit.
fn ascii_lowercase<'a>(name: &str, buf: &'a mut [u8]) -> Option<&'a str> {
    let lower = buf.get_mut(..name.len()).filter(|_| name.is_ascii())?;
    lower.copy_from_slice(name.as_bytes());
    lower.make_ascii_lowercase();
    std::str::from_utf8(lower).ok()
}

/// The folder's `.glint-marks` indexed for O(1) lookups; None when there is none.
///
/// # Errors
///
/// When it is there but can't be read, so what it holds isn't known.
pub fn read_indexed(folder: &Path) -> io::Result<Option<IndexedBeside>> {
    let bytes = bytes_in(folder)?;
    Ok(bytes.map(|bytes| IndexedBeside::from_beside(read_beside(&String::from_utf8_lossy(&bytes)))))
}

/// The folder's `.glint-marks` as it reads; None when there is none (or it can't be read).
#[must_use]
pub fn read(folder: &Path) -> Option<Beside> {
    let bytes = bytes_in(folder).ok().flatten()?;
    Some(read_beside(&String::from_utf8_lossy(&bytes)))
}

/// The folder's `.glint-marks` read to be changed and written back; None when there is none.
///
/// # Errors
///
/// [`Error::Unreadable`] when it is there but can't be read, since a file written without its lines would lose
/// them, as it is when it isn't UTF-8 text (which Glint always writes), since written back as read its other bytes
/// would change. [`Error::TooBig`] when it goes past the caps.
fn read_whole(folder: &Path) -> Result<Option<Beside>, Error> {
    let Some(bytes) = bytes_in(folder).map_err(Error::Unreadable)? else {
        return Ok(None);
    };
    let text = String::from_utf8(bytes)
        .map_err(|_| Error::Unreadable(io::Error::new(io::ErrorKind::InvalidData, "it isn't UTF-8 text")))?;
    let beside = read_beside(&text);
    if beside.past_caps {
        return Err(Error::TooBig);
    }
    Ok(Some(beside))
}

/// The bytes of the folder's `.glint-marks`, at most one past the cap; None when there is none, or a folder has the
/// name, which holds no marks.
///
/// # Errors
///
/// When it is there but can't be opened or read.
fn bytes_in(folder: &Path) -> io::Result<Option<Vec<u8>>> {
    let path = folder.join(BESIDE_NAME);
    let file = match std::fs::File::open(&path) {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        // Windows refuses to open a folder as a file, as it refuses a file that may not be read.
        Err(_) if path.is_dir() => return Ok(None),
        Err(e) => return Err(e),
    };
    let mut bytes = Vec::new();
    file.take(BESIDE_MAX_BYTES as u64 + 1).read_to_end(&mut bytes)?;
    Ok(Some(bytes))
}

fn same_name(a: &str, b: &str) -> bool {
    if a.is_ascii() && b.is_ascii() {
        a.eq_ignore_ascii_case(b)
    } else {
        a.to_lowercase() == b.to_lowercase()
    }
}

/// The line for the item named `name` (names alike in `to_lowercase()` are one).
#[must_use]
pub fn line<'a>(beside: &'a Beside, name: &str) -> Option<&'a Line> {
    beside.lines.iter().find(|l| same_name(&l.name, name))
}

/// Gives each named item of `folder` these marks, in one read and one write: empty marks take the line away. The lines
/// it can't read are written back as they were, and the line of an item that is gone is dropped on the way, but not while
/// items are `Leaving`.
///
/// # Errors
///
/// `Error::NotAFolder` when `folder` isn't a folder, `Error::TooBig` when its `.glint-marks` goes past the caps, or
/// the error from reading or writing that file. A file that is there but can't be read, or isn't UTF-8 text, is left
/// as it is.
pub fn change(folder: &Path, changes: &[(String, Marks)], at: i64) -> Result<(), Error> {
    if !folder.is_dir() {
        return Err(Error::NotAFolder);
    }
    let leaving = WRITING.lock().unwrap_or_else(PoisonError::into_inner);
    let was = read_whole(folder)?.unwrap_or_default();
    let mut now = was.clone();
    if changes.len().saturating_mul(now.lines.len()) > 256 {
        let mut by_name: HashMap<String, usize> = HashMap::with_capacity(now.lines.len() + changes.len());
        for (i, line) in now.lines.iter().enumerate() {
            by_name.entry(line.name.to_lowercase()).or_insert(i);
        }
        // Whether each line goes, one flag per line.
        let mut removed = vec![false; now.lines.len()];
        for (name, marks) in changes {
            let key = name.to_lowercase();
            let found = by_name
                .get(&key)
                .and_then(|&i| Some((removed.get_mut(i)?, now.lines.get_mut(i)?)));
            match (found, marks.is_empty()) {
                (Some((gone, _)), true) => *gone = true,
                (Some((gone, line)), false) => {
                    *gone = false;
                    line.marks = marks.clone();
                    line.at = at;
                }
                (None, true) => {}
                (None, false) => {
                    by_name.insert(key, now.lines.len());
                    now.lines.push(Line {
                        name: name.clone(),
                        marks: marks.clone(),
                        at,
                        ..Line::default()
                    });
                    removed.push(false);
                }
            }
        }
        let mut removed = removed.into_iter();
        now.lines.retain(|_| !removed.next().unwrap_or(false));
    } else {
        for (name, marks) in changes {
            let found = now.lines.iter_mut().enumerate().find(|(_, l)| same_name(&l.name, name));
            match (found, marks.is_empty()) {
                (Some((i, _)), true) => {
                    now.lines.remove(i);
                }
                (Some((_, line)), false) => {
                    line.marks = marks.clone();
                    line.at = at;
                }
                (None, true) => {}
                (None, false) => now.lines.push(Line {
                    name: name.clone(),
                    marks: marks.clone(),
                    at,
                    ..Line::default()
                }),
            }
        }
    }
    if !(leaving.iter()).any(|folders| folder.ancestors().any(|above| folders.contains(above))) {
        drop_gone(folder, &mut now.lines);
    }
    if now == was {
        return Ok(());
    }
    let path = folder.join(BESIDE_NAME);
    let text = write_beside(&now);
    if text.is_empty() {
        return match std::fs::remove_file(&path) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        };
    }
    // Hidden before it takes the name, so a reader finds the old sidecar or the new one, hidden. A reader that finds
    // none takes the folder for one without marks, and a writer would then write only its own lines, so the move waits
    // while a reader has the old one open. Windows' own replace can still leave none for a moment, rarely.
    crate::through_temp(&path, text.as_bytes(), |temp| {
        crate::actions::hide(temp);
        move_over(temp, &path)
    })?;
    Ok(())
}

/// Drops the lines of the items that are gone from `folder`.
fn drop_gone(folder: &Path, lines: &mut Vec<Line>) {
    if lines.len() > 32
        && let Ok(entries) = crate::fsx::read_dir(folder)
    {
        // A sidecar names its items as text, so a listed name is matched by its text.
        let present: HashSet<String> = entries.into_iter().map(|e| into_text(e.name).to_lowercase()).collect();
        lines.retain(|l| present.contains(&l.name.to_lowercase()));
    } else {
        lines.retain(|l| !gone(folder, &l.name));
    }
}

/// Whether the item named `name` is known to be gone from `folder`: it isn't there, or no item can have the name. One
/// whose check fails another way (a read refused, a connection dropped) may still be there, and keeps its line.
fn gone(folder: &Path, name: &str) -> bool {
    std::fs::symlink_metadata(folder.join(name))
        .is_err_and(|e| matches!(e.kind(), io::ErrorKind::NotFound | io::ErrorKind::InvalidFilename))
}

/// Moves `temp` over the sidecar `path`, and asks again each millisecond, up to 50 times, while a reader that has the
/// old sidecar open makes Windows refuse. `std::fs::rename` would take the name from under that reader by a POSIX
/// rename, which leaves the folder without a sidecar for a moment.
///
/// # Errors
///
/// When the move is still refused after the last try, or fails another way.
fn move_over(temp: &Path, path: &Path) -> io::Result<()> {
    let mut refused = 0;
    loop {
        match glint_win::files::move_replacing(temp, path) {
            // A reader holds the sidecar for microseconds.
            Err(e) if e.kind() == io::ErrorKind::PermissionDenied && refused < 50 => {
                refused += 1;
                thread::sleep(Duration::from_millis(1));
            }
            moved => return moved,
        }
    }
}

/// How many items of `folder` have their marks in its `.glint-marks` though the drive keeps streams: what
/// the pane's head offers to move into the files. 0 where there is no such file or the drive keeps none.
#[must_use]
pub fn waiting_in(folder: &Path) -> u64 {
    if !super::caps::has_streams(folder) {
        return 0;
    }
    read(folder).map_or(0, |side| waiting(folder, side).len() as u64)
}

/// The lines of `folder`'s `.glint-marks`, `side`, that wait to move: an item that is there, holds marks, and whose
/// own streams hold none (a stream wins over a line: that line is stale, not waiting). One that is read-only, as every
/// folder with an icon of its own is, doesn't wait: Windows lets nobody write its streams. Names were refused by
/// `read_beside` when they leave the folder; the path is only `folder` and a name.
fn waiting(folder: &Path, side: Beside) -> Vec<(String, Marks)> {
    side.lines
        .into_iter()
        .filter(|l| !l.marks.is_empty())
        .filter(|l| {
            let path = folder.join(&l.name);
            attributes(&path).is_ok_and(|item| item & READONLY == 0) && super::streams::read(&path).is_none()
        })
        .map(|l| (l.name, l.marks))
        .collect()
}

/// Moves those marks into the files' own streams, each line taken out as its stream is written; how many moved.
///
/// An item that can't be written (read-only, in use) keeps its line and isn't counted. A line also holds keys a
/// later version wrote (`Line::rest`): they leave with the line, since the streams have no place for them.
///
/// # Errors
///
/// When the `.glint-marks` can't be read whole, before any mark moves, or can't be written once the marks have moved.
pub fn move_in(folder: &Path) -> Result<u64, Error> {
    if !super::caps::has_streams(folder) {
        return Ok(0);
    }
    let Some(side) = read_whole(folder)? else {
        return Ok(0);
    };
    let mut moved: Vec<(String, Marks)> = Vec::new();
    for (name, marks) in waiting(folder, side) {
        if super::streams::write(&folder.join(&name), &marks).is_ok() {
            moved.push((name, Marks::default()));
        }
    }
    if moved.is_empty() {
        return Ok(0);
    }
    // One write of the sidecar for all of them; it goes when no line is left.
    change(folder, &moved, 0)?;
    Ok(moved.len() as u64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::marks::{caps, streams};
    use crate::testing::icacls;
    use glint_model::marks::lines::BESIDE_MAX_LINES;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn folder() -> PathBuf {
        // Process-wide, as tests run at once on threads of this process.
        static N: AtomicUsize = AtomicUsize::new(0);
        let d = std::env::temp_dir().join(format!(
            "glint-beside-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&d);
        let _ = std::fs::create_dir_all(&d);
        d
    }

    fn marks(label: &str) -> Marks {
        Marks {
            label: Some(label.into()),
            tags: vec!["x".into(), "y".into()],
            comment: Some("note".into()),
        }
    }

    fn path(dir: &Path, name: &str) -> PathBuf {
        dir.join(name)
    }

    /// `a.txt` waits, `b.txt` has marks in its streams already (its line is stale), `gone.txt` is gone.
    fn three_lines(dir: &Path) {
        for n in ["a.txt", "b.txt", "gone.txt"] {
            std::fs::write(dir.join(n), b"hello").unwrap();
        }
        let all: Vec<(String, Marks)> = ["a.txt", "b.txt", "gone.txt"]
            .iter()
            .map(|n| (n.to_string(), marks(n)))
            .collect();
        change(dir, &all, 5).unwrap();
        streams::write(&path(dir, "b.txt"), &marks("Own")).unwrap();
        std::fs::remove_file(dir.join("gone.txt")).unwrap();
    }

    fn names(dir: &Path) -> Vec<String> {
        read(dir)
            .map(|b| b.lines.into_iter().map(|l| l.name).collect())
            .unwrap_or_default()
    }

    #[test]
    fn a_line_waits_only_when_its_item_is_there_and_its_streams_hold_nothing() {
        let dir = folder();
        if !caps::has_streams(&dir) {
            return;
        }
        three_lines(&dir);
        assert_eq!(waiting_in(&dir), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn moving_in_writes_the_streams_keeps_dates_and_contents_and_takes_only_that_line_out() {
        let dir = folder();
        if !caps::has_streams(&dir) {
            return;
        }
        three_lines(&dir);
        let a = path(&dir, "a.txt");
        let before = std::fs::metadata(&a).unwrap().modified().unwrap();
        assert_eq!(move_in(&dir).unwrap(), 1);
        assert_eq!(streams::read(&a), Some(marks("a.txt")));
        assert_eq!(std::fs::metadata(&a).unwrap().modified().unwrap(), before);
        assert_eq!(std::fs::read(&a).unwrap(), b"hello");
        assert_eq!(streams::read(&path(&dir, "b.txt")), Some(marks("Own")));
        assert_eq!(
            names(&dir),
            vec!["b.txt".to_string()],
            "the stale line stays, the gone one goes with change"
        );
        assert_eq!(waiting_in(&dir), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn when_every_line_moved_the_sidecar_is_gone() {
        let dir = folder();
        if !caps::has_streams(&dir) {
            return;
        }
        std::fs::write(dir.join("a.txt"), b"x").unwrap();
        change(&dir, &[("a.txt".into(), marks("A"))], 5).unwrap();
        assert!(dir.join(BESIDE_NAME).exists());
        assert_eq!(move_in(&dir).unwrap(), 1);
        assert!(!dir.join(BESIDE_NAME).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_read_only_file_keeps_its_line_and_is_not_counted_and_the_others_still_move() {
        let dir = folder();
        if !caps::has_streams(&dir) {
            return;
        }
        for n in ["a.txt", "b.txt"] {
            std::fs::write(dir.join(n), b"x").unwrap();
        }
        change(&dir, &[("a.txt".into(), marks("A")), ("b.txt".into(), marks("B"))], 5).unwrap();
        let b = dir.join("b.txt");
        let writable = std::fs::metadata(&b).unwrap().permissions();
        let mut read_only = writable.clone();
        read_only.set_readonly(true);
        std::fs::set_permissions(&b, read_only).unwrap();
        let answer = move_in(&dir);
        std::fs::set_permissions(&b, writable).unwrap();
        assert_eq!(answer.unwrap(), 1);
        assert_eq!(streams::read(&path(&dir, "a.txt")), Some(marks("A")));
        assert_eq!(streams::read(&path(&dir, "b.txt")), None);
        assert_eq!(names(&dir), vec!["b.txt".to_string()]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The pane's head offered to move the label of a folder with an icon of its own into it, and nothing came of it.
    #[test]
    fn a_read_only_file_or_folder_waits_only_once_it_can_be_written() {
        use glint_win::files::set_attributes;
        let dir = folder();
        if !caps::has_streams(&dir) {
            return;
        }
        let items = [dir.join("a.txt"), dir.join("inner")];
        std::fs::write(&items[0], b"x").unwrap();
        std::fs::create_dir(&items[1]).unwrap();
        change(&dir, &[("a.txt".into(), marks("A")), ("inner".into(), marks("B"))], 5).unwrap();
        assert_eq!(waiting_in(&dir), 2);
        for item in &items {
            set_attributes(item, attributes(item).unwrap() | READONLY).unwrap();
            assert!(streams::write(item, &marks("C")).is_err(), "{}", item.display());
        }
        assert_eq!(waiting_in(&dir), 0);
        assert_eq!(move_in(&dir).unwrap(), 0);
        for item in &items {
            set_attributes(item, attributes(item).unwrap() & !READONLY).unwrap();
        }
        assert_eq!(waiting_in(&dir), 2);
        assert_eq!(move_in(&dir).unwrap(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_folder_with_no_sidecar_has_nothing_waiting_and_move_in_writes_nothing() {
        let dir = folder();
        std::fs::write(dir.join("a.txt"), b"x").unwrap();
        assert_eq!(waiting_in(&dir), 0);
        assert_eq!(move_in(&dir).unwrap(), 0);
        assert!(!dir.join(BESIDE_NAME).exists());
        assert_eq!(streams::read(&path(&dir, "a.txt")), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_reader_finds_the_sidecar_whole_and_hidden_each_time_while_it_is_written() {
        use std::os::windows::fs::MetadataExt;
        use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_HIDDEN;
        let dir = folder();
        let items: Vec<String> = (0..60).map(|i| format!("{i}.txt")).collect();
        for name in &items {
            std::fs::write(dir.join(name), b"x").unwrap();
        }
        let mark = |name: &String| change(&dir, &[(name.clone(), marks("Red"))], 1);
        mark(&items[0]).unwrap();
        let done = std::sync::atomic::AtomicBool::new(false);
        thread::scope(|s| {
            // As a listing, or another copy of Glint about to write, which takes a folder without a sidecar for one
            // without marks. Windows' own replace can leave none for a moment under load, so the lister looks again
            // after a miss, but the sidecar must be back within a second.
            let lister = s.spawn(|| {
                let mut looks = 0;
                while !done.load(Ordering::Relaxed) {
                    let (beside, seen) = (0..1000)
                        .find_map(|_| {
                            let found = read(&dir).zip(std::fs::metadata(dir.join(BESIDE_NAME)).ok());
                            if found.is_none() {
                                thread::sleep(Duration::from_millis(1));
                            }
                            found
                        })
                        .expect("the sidecar is back within a second");
                    assert!((1..=items.len()).contains(&beside.lines.len()));
                    assert_ne!(seen.file_attributes() & FILE_ATTRIBUTE_HIDDEN.0, 0);
                    looks += 1;
                }
                looks
            });
            let wrote = items.iter().skip(1).try_for_each(mark);
            done.store(true, Ordering::Relaxed);
            assert!(lister.join().unwrap() > 0);
            wrote.unwrap();
        });
        assert_eq!(names(&dir).len(), items.len());
        assert_eq!(
            std::fs::read_dir(&dir).unwrap().count(),
            items.len() + 1,
            "no temp file is left"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_sidecar_is_never_swapped_from_under_a_reader_that_has_it_open() {
        let dir = folder();
        for name in ["a.txt", "b.txt"] {
            std::fs::write(dir.join(name), b"x").unwrap();
        }
        change(&dir, &[("a.txt".into(), marks("Red"))], 1).unwrap();
        let reader = std::fs::File::open(dir.join(BESIDE_NAME)).unwrap();
        assert!(matches!(
            change(&dir, &[("b.txt".into(), marks("Red"))], 1),
            Err(Error::Io(e)) if e.kind() == io::ErrorKind::PermissionDenied
        ));
        drop(reader);
        assert_eq!(names(&dir), ["a.txt"]);
        change(&dir, &[("b.txt".into(), marks("Red"))], 1).unwrap();
        assert_eq!(names(&dir), ["a.txt", "b.txt"]);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 3, "no temp file is left");
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn labels(dir: &Path) -> Vec<(String, Option<String>)> {
        read(dir)
            .map(|b| b.lines.into_iter().map(|l| (l.name, l.marks.label)).collect())
            .unwrap_or_default()
    }

    /// A line the sidecar holds that Glint can't read (another tool's, or a hand edit's) survives a change to the
    /// folder's marks.
    #[test]
    fn a_change_keeps_the_lines_it_cannot_read() {
        let dir = folder();
        for name in ["a.txt", "b.txt"] {
            std::fs::write(dir.join(name), b"x").unwrap();
        }
        let sidecar = dir.join(BESIDE_NAME);
        std::fs::write(
            &sidecar,
            "{\"glint-marks\":1}\n{\"name\":\"a.txt\",\"label\":\"Red\"}\n{\"name\":\"b.txt\",\"label\":\"Bl\n",
        )
        .unwrap();
        change(&dir, &[("b.txt".into(), marks("Green"))], 2).unwrap();
        let text = std::fs::read_to_string(&sidecar).unwrap();
        assert!(text.contains("{\"name\":\"b.txt\",\"label\":\"Bl\n"), "{text}");
        assert_eq!(
            labels(&dir),
            [
                ("a.txt".to_string(), Some("Red".to_string())),
                ("b.txt".to_string(), Some("Green".to_string()))
            ]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A sidecar that isn't UTF-8 text isn't Glint's to rewrite: written back as read, its other bytes would change.
    #[test]
    fn a_sidecar_that_isnt_text_is_left_as_it_was() {
        let dir = folder();
        for name in ["a.txt", "b.txt"] {
            std::fs::write(dir.join(name), b"x").unwrap();
        }
        let sidecar = dir.join(BESIDE_NAME);
        // A comment saved in another code page: 0xE9 is "é" in Windows-1252, and not UTF-8.
        let was = b"{\"glint-marks\":1}\n{\"name\":\"a.txt\",\"comment\":\"caf\xE9\"}\n".to_vec();
        std::fs::write(&sidecar, &was).unwrap();
        let changed = change(&dir, &[("b.txt".into(), marks("Green"))], 2);
        assert!(
            matches!(&changed, Err(Error::Unreadable(e)) if e.kind() == io::ErrorKind::InvalidData),
            "{changed:?}"
        );
        assert_eq!(std::fs::read(&sidecar).unwrap(), was);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// An item that can't be checked may still be there, so its line stays: only a line whose item is gone is dropped.
    #[test]
    fn an_item_that_cannot_be_checked_keeps_its_line() {
        let dir = folder();
        for name in ["kept.txt", "b.txt", "gone.txt"] {
            std::fs::write(dir.join(name), b"x").unwrap();
        }
        change(
            &dir,
            &[("kept.txt".into(), marks("Red")), ("gone.txt".into(), marks("Blue"))],
            1,
        )
        .unwrap();
        std::fs::remove_file(dir.join("gone.txt")).unwrap();
        // Everyone (S-1-1-0) may neither list the folder nor read the attributes of kept.txt, so checking it fails.
        let kept = dir.join("kept.txt");
        icacls(&dir, &["/deny", "*S-1-1-0:(RD)"]);
        icacls(&kept, &["/deny", "*S-1-1-0:(RA)"]);
        let checked = std::fs::symlink_metadata(&kept).map(|_| ());
        let changed = change(&dir, &[("b.txt".into(), marks("Green"))], 2);
        // The folder first: until it may be listed again, the file's own rights can't be read to be changed.
        icacls(&dir, &["/remove:d", "*S-1-1-0"]);
        icacls(&kept, &["/remove:d", "*S-1-1-0"]);
        assert!(
            checked
                .as_ref()
                .is_err_and(|e| e.kind() == io::ErrorKind::PermissionDenied),
            "{checked:?}"
        );
        changed.unwrap();
        // gone.txt's line went with it.
        assert_eq!(
            labels(&dir),
            [
                ("b.txt".to_string(), Some("Green".to_string())),
                ("kept.txt".to_string(), Some("Red".to_string()))
            ]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_sidecar_that_cannot_be_read_is_left_as_it_was() {
        let dir = folder();
        for name in ["a.txt", "b.txt"] {
            std::fs::write(dir.join(name), b"x").unwrap();
        }
        change(
            &dir,
            &[("a.txt".into(), marks("Red")), ("b.txt".into(), marks("Blue"))],
            1,
        )
        .unwrap();
        let sidecar = dir.join(BESIDE_NAME);
        let was = std::fs::read(&sidecar).unwrap();
        // Everyone (S-1-1-0) may delete it but not read it, as on a share where another account wrote it.
        icacls(&sidecar, &["/deny", "*S-1-1-0:(RD)"]);
        let changed = change(&dir, &[("b.txt".into(), marks("Green"))], 2);
        icacls(&sidecar, &["/remove:d", "*S-1-1-0"]);
        assert!(
            matches!(&changed, Err(Error::Unreadable(e)) if e.kind() == io::ErrorKind::PermissionDenied),
            "{changed:?}"
        );
        assert_eq!(std::fs::read(&sidecar).unwrap(), was);
        assert_eq!(
            labels(&dir),
            [
                ("a.txt".to_string(), Some("Red".to_string())),
                ("b.txt".to_string(), Some("Blue".to_string()))
            ]
        );
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 3, "no temp file is left");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_sidecar_past_the_caps_is_never_written_back_short() {
        let dir = folder();
        std::fs::write(dir.join("a.txt"), b"x").unwrap();
        let line = |name: &str| format!("{{\"name\":\"{name}\",\"label\":\"Red\"}}\n");
        // One line past BESIDE_MAX_LINES, and one past BESIDE_MAX_BYTES.
        let many: String = std::iter::once(line("a.txt"))
            .chain((0..BESIDE_MAX_LINES).map(|i| line(&format!("{i}.txt"))))
            .collect();
        let long = format!(
            "{}{{\"name\":\"b.txt\",\"comment\":\"{}\"}}\n",
            line("a.txt"),
            "x".repeat(BESIDE_MAX_BYTES)
        );
        for text in [many, long] {
            let sidecar = dir.join(BESIDE_NAME);
            std::fs::write(&sidecar, &text).unwrap();
            let changed = change(&dir, &[("a.txt".into(), marks("Blue"))], 2);
            assert!(matches!(changed, Err(Error::TooBig)), "{changed:?}");
            if caps::has_streams(&dir) {
                let moved = move_in(&dir);
                assert!(matches!(moved, Err(Error::TooBig)), "{moved:?}");
                assert_eq!(streams::read(&path(&dir, "a.txt")), None, "nothing moves");
            }
            assert!(
                std::fs::read(&sidecar).unwrap() == text.as_bytes(),
                "the sidecar is as it was"
            );
        }
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2, "no temp file is left");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_sidecar_past_max_path_is_hidden_like_any_other() {
        use std::os::windows::fs::MetadataExt;
        use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_HIDDEN;
        let top = folder();
        let dir = top.join("d".repeat(120)).join("e".repeat(120));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(dir.join(BESIDE_NAME).as_os_str().len() > 260);
        std::fs::write(dir.join("a.txt"), b"x").unwrap();
        change(&dir, &[("a.txt".into(), marks("Red"))], 1).unwrap();
        let seen = std::fs::metadata(dir.join(BESIDE_NAME)).unwrap().file_attributes();
        assert_ne!(seen & FILE_ATTRIBUTE_HIDDEN.0, 0);
        let _ = std::fs::remove_dir_all(&top);
    }

    #[test]
    fn an_indexed_sidecar_finds_each_line_by_its_name_in_any_case_and_the_first_of_two_stands() {
        // The first fills the stack buffer for an ASCII name, and the second is past it.
        let (full, long) = (format!("{}.txt", "F".repeat(252)), format!("{}.txt", "N".repeat(300)));
        let named = |name: &str, label: &str| Line {
            name: name.into(),
            marks: marks(label),
            at: 1,
            why: None,
            rest: serde_json::Map::new(),
        };
        let indexed = IndexedBeside::from_beside(Beside {
            version: 1,
            lines: vec![
                named("Photo.JPG", "short"),
                named(&full, "full"),
                named(&long, "long"),
                named("Ärger.txt", "wide"),
                named("photo.jpg", "second"),
            ],
            refused: 0,
            unread: Vec::new(),
            past_caps: false,
        });
        let label = |name: &str| indexed.line(name).and_then(|l| l.marks.label.clone());
        for (name, want) in [
            ("photo.jpg", Some("short")),
            ("PHOTO.JPG", Some("short")),
            (full.to_lowercase().as_str(), Some("full")),
            (long.to_lowercase().as_str(), Some("long")),
            ("äRGER.TXT", Some("wide")),
            ("ärger.txt", Some("wide")),
            ("photo.jpeg", None),
            ("", None),
        ] {
            assert_eq!(label(name).as_deref(), want, "{name}");
        }
    }

    /// Why a folder's marks couldn't be moved beside its items is said in the interface's language.
    #[test]
    fn why_a_folders_marks_were_not_moved_in_is_said_in_the_interfaces_language() {
        use glint_model::i18n::{Language, speaking};
        let said = speaking(Language::Pseudo, || {
            [Error::NotAFolder, Error::TooBig].map(|error| error.to_string())
        });
        for text in &said {
            assert!(text.starts_with('[') && text.ends_with(']'), "{text}");
        }
    }
}
