//! Glint's own list of the files it was used on: `recent.jsonl` in Glint's data folder, a line for each use, added at
//! its end.
//!
//! Nothing of it is held in memory and nothing runs between two uses. A use is one small write on the thread that
//! opened the file, and Recent reads the file when it is shown. Every Glint on this PC writes it: the windows, and the
//! ones that stand in for other programs' dialogs. Each writes under a lock beside it (`recent.jsonl.lock`), so no line
//! is lost while another one tidies the file.
//!
//! The file stays small. Once it is larger than [`TIDY_AT`] it is written anew with each file once, the latest
//! [`KEPT`] of them, and no more than half of that size.

use crate::fsx::{self, Locked};
use glint_model::location::Moves;
use serde::{Deserialize, Serialize};
use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{self, Write as _};
use std::path::PathBuf;
use std::time::Duration;

/// The most files it keeps: the ones used last.
const KEPT: usize = 500;

/// The size in bytes above which the file is tidied.
const TIDY_AT: u64 = 128 * 1024;

/// The longest a write waits for another Glint to finish its own, which holds the lock for one read and one write of
/// a file this small. A use that can't be noted by then isn't: the file that was opened matters more than its line.
const LOCK_WAIT: Duration = Duration::from_millis(250);

/// One use, as a line of the file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Use {
    /// When, in milliseconds since the Unix epoch.
    at: i64,
    /// The file's whole path.
    path: String,
}

/// What a file is found by in the list: its path in lower case, as Windows tells no two names apart by their case.
fn key(path: &str) -> String {
    path.to_lowercase()
}

/// Each file of `all` once, with its latest use, the one used last first.
fn each_once(all: impl IntoIterator<Item = Use>) -> Vec<Use> {
    let mut latest: HashMap<String, Use> = HashMap::new();
    for used in all {
        match latest.entry(key(&used.path)) {
            Entry::Occupied(mut known) => {
                if used.at >= known.get().at {
                    known.insert(used);
                }
            }
            Entry::Vacant(new) => {
                new.insert(used);
            }
        }
    }
    let mut uses: Vec<Use> = latest.into_values().collect();
    // Two files used in the same millisecond keep one order from one read to the next.
    uses.sort_by(|a, b| b.at.cmp(&a.at).then_with(|| a.path.cmp(&b.path)));
    uses
}

/// The uses in `lines`, each file once ([`each_once`]). A line that isn't a use is passed over: an empty one, or one cut
/// short by a full disk.
fn uses(lines: &[u8]) -> Vec<Use> {
    let lines = lines.split(|byte| *byte == b'\n');
    each_once(lines.filter_map(|line| serde_json::from_slice::<Use>(line).ok()))
}

/// A use as a line of the file.
fn line_of(used: &Use) -> Option<Vec<u8>> {
    let mut line = serde_json::to_vec(used).ok()?;
    line.push(b'\n');
    Some(line)
}

/// The list in the file at a path.
pub(super) struct Record {
    file: PathBuf,
}

impl Record {
    /// This PC's, in Glint's data folder. None before start-up has said where that is, as in a test.
    pub(super) fn own() -> Option<Self> {
        Some(Self::at(crate::tools::data_dir()?.join("recent.jsonl")))
    }

    /// The one in `file`.
    pub(super) fn at(file: PathBuf) -> Self {
        Self { file }
    }

    /// The files, the one used last first, each once with when it was used last. Empty when nothing was noted yet, or
    /// the file can't be read.
    pub(super) fn read(&self) -> Vec<(PathBuf, i64)> {
        // Under the lock, so that it isn't read while another Glint puts a new file in its place. One that holds it for
        // longer than that is no reason to list nothing.
        let _locked = Locked::take(&self.file, LOCK_WAIT);
        let lines = fs::read(&self.file).unwrap_or_default();
        uses(&lines)
            .into_iter()
            .take(KEPT)
            .map(|used| (PathBuf::from(used.path), used.at))
            .collect()
    }

    /// Notes that `paths` were used at `at`. A path that isn't valid Unicode isn't kept.
    ///
    /// # Errors
    ///
    /// When another Glint holds the file for too long, or it can't be written.
    pub(super) fn note(&self, paths: &[PathBuf], at: i64) -> io::Result<()> {
        let used = paths.iter().filter_map(|path| path.to_str()).map(|path| Use {
            at,
            path: path.to_owned(),
        });
        let lines: Vec<u8> = used.filter_map(|used| line_of(&used)).flatten().collect();
        if lines.is_empty() {
            return Ok(());
        }
        let _locked = Locked::take(&self.file, LOCK_WAIT)?;
        self.add(&lines)
    }

    /// Adds `lines` at the end, and tidies the file when that made it large. The lock is held.
    ///
    /// # Errors
    ///
    /// When the file can't be written, or not be read to tidy it.
    fn add(&self, lines: &[u8]) -> io::Result<()> {
        let mut file = fs::OpenOptions::new().append(true).create(true).open(&self.file)?;
        // On a line of their own, whatever the write before left: after one that was cut short they would be lost with it.
        // One write, so that a reader never finds half of it.
        file.write_all(&[b"\n", lines].concat())?;
        let size = file.metadata()?.len();
        drop(file);
        if size > TIDY_AT {
            let lines = fs::read(&self.file)?;
            self.write(&uses(&lines))?;
        }
        Ok(())
    }

    /// Writes the file anew with `uses`, the one used last first: the latest [`KEPT`], and of those as many as half of
    /// [`TIDY_AT`] holds, so that the next tidying is many uses away. Without a use there is no file. The lock is held.
    ///
    /// # Errors
    ///
    /// When the file can't be written, or not be removed.
    fn write(&self, uses: &[Use]) -> io::Result<()> {
        let mut size = 0;
        let mut kept: Vec<Vec<u8>> = Vec::new();
        for line in uses.iter().take(KEPT).filter_map(line_of) {
            size += line.len();
            // The latest stays, however long its path is.
            if !kept.is_empty() && u64::try_from(size).is_ok_and(|size| size > TIDY_AT / 2) {
                break;
            }
            kept.push(line);
        }
        if kept.is_empty() {
            return match fs::remove_file(&self.file) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
                _ => Ok(()),
            };
        }
        // The oldest first, as they would have been added.
        let lines: Vec<u8> = kept.into_iter().rev().flatten().collect();
        fsx::write_whole(&self.file, &lines)
    }

    /// Changes the list with `change`, which says whether it did: the file is written only then.
    ///
    /// # Errors
    ///
    /// When another Glint holds the file for too long, or it can't be read or written.
    fn change(&self, change: impl FnOnce(&mut Vec<Use>) -> bool) -> io::Result<()> {
        if !self.file.exists() {
            return Ok(());
        }
        let _locked = Locked::take(&self.file, LOCK_WAIT)?;
        let lines = match fs::read(&self.file) {
            Ok(lines) => lines,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(error),
        };
        let mut uses = uses(&lines);
        if change(&mut uses) {
            self.write(&uses)?;
        }
        Ok(())
    }

    /// Takes the files at `wanted` out, each a path in lower case.
    ///
    /// # Errors
    ///
    /// When another Glint holds the file for too long, or it can't be read or written.
    pub(super) fn forget(&self, wanted: &HashSet<String>) -> io::Result<()> {
        self.change(|uses| {
            let before = uses.len();
            uses.retain(|used| !wanted.contains(&key(&used.path)));
            uses.len() != before
        })
    }

    /// Takes the files along that are among `moves`, or in a folder that is: each is listed where it is now, as often
    /// as before.
    ///
    /// # Errors
    ///
    /// When another Glint holds the file for too long, or it can't be read or written.
    pub(super) fn follow(&self, moves: &Moves) -> io::Result<()> {
        self.change(|uses| {
            let mut went = false;
            for used in uses.iter_mut() {
                if let Some(now) = moves.text(&used.path) {
                    used.path = now;
                    went = true;
                }
            }
            if went {
                // One of them can be where another file of the list was.
                *uses = each_once(std::mem::take(uses));
            }
            went
        })
    }

    /// Empties the list, and gives the lines it had, which [`Record::put_back`] takes.
    ///
    /// # Errors
    ///
    /// When another Glint holds the file for too long, or it can't be read or removed.
    pub(super) fn clear(&self) -> io::Result<Vec<u8>> {
        if !self.file.exists() {
            return Ok(Vec::new());
        }
        let _locked = Locked::take(&self.file, LOCK_WAIT)?;
        let lines = match fs::read(&self.file) {
            Ok(lines) => lines,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(error),
        };
        fs::remove_file(&self.file)?;
        Ok(lines)
    }

    /// Puts `lines` back that [`Record::clear`] took, beside what was noted since.
    ///
    /// # Errors
    ///
    /// When another Glint holds the file for too long, or it can't be written.
    pub(super) fn put_back(&self, lines: &[u8]) -> io::Result<()> {
        if lines.is_empty() {
            return Ok(());
        }
        let _locked = Locked::take(&self.file, LOCK_WAIT)?;
        let mut whole = lines.to_vec();
        if whole.last() != Some(&b'\n') {
            whole.push(b'\n');
        }
        self.add(&whole)
    }

    /// The file it is in.
    #[cfg(test)]
    fn file(&self) -> &std::path::Path {
        &self.file
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Scratch;

    fn record(scratch: &Scratch) -> Record {
        Record::at(scratch.path().join("recent.jsonl"))
    }

    fn paths(record: &Record) -> Vec<String> {
        record
            .read()
            .into_iter()
            .map(|(path, _)| glint_model::paths::into_text(path))
            .collect()
    }

    fn note(record: &Record, path: &str, at: i64) {
        record.note(&[PathBuf::from(path)], at).unwrap();
    }

    fn lines_of(uses: &[Use]) -> Vec<u8> {
        uses.iter().filter_map(line_of).flatten().collect()
    }

    #[test]
    fn the_file_used_last_is_first_and_each_is_there_once() {
        let scratch = Scratch::new("recent-order");
        let record = record(&scratch);
        assert_eq!(record.read(), Vec::new(), "nothing was noted yet");
        note(&record, r"C:\Work\one.txt", 10);
        note(&record, r"C:\Work\two.txt", 20);
        note(&record, r"c:\work\ONE.txt", 30);
        assert_eq!(
            record.read(),
            vec![
                (PathBuf::from(r"c:\work\ONE.txt"), 30),
                (PathBuf::from(r"C:\Work\two.txt"), 20)
            ],
            "a file is the same one however its name is cased, and is spelled as it was used last"
        );
        // A clock that was set back doesn't put an older use before a newer one.
        note(&record, r"C:\Work\two.txt", 5);
        assert_eq!(paths(&record), [r"c:\work\ONE.txt", r"C:\Work\two.txt"]);
    }

    #[test]
    fn several_files_are_noted_at_once_and_a_name_that_is_not_unicode_is_left_out() {
        let scratch = Scratch::new("recent-several");
        let record = record(&scratch);
        let (odd, _) = crate::testing::surrogate_names(scratch.path());
        let files = [
            PathBuf::from(r"C:\a.txt"),
            scratch.path().join(odd),
            PathBuf::from(r"C:\b.txt"),
        ];
        record.note(&files, 7).unwrap();
        assert_eq!(paths(&record), [r"C:\a.txt", r"C:\b.txt"]);
        record.note(&files[1..2], 8).unwrap();
        assert_eq!(paths(&record).len(), 2, "and nothing is written for it alone");
    }

    #[test]
    fn a_line_that_is_not_a_use_is_passed_over() {
        let scratch = Scratch::new("recent-torn");
        let record = record(&scratch);
        note(&record, r"C:\kept.txt", 1);
        let mut torn = fs::read(record.file()).unwrap();
        torn.extend_from_slice(b"{\"at\":2,\"path\":\"C:\\\\cut sho");
        fs::write(record.file(), &torn).unwrap();
        assert_eq!(paths(&record), [r"C:\kept.txt"]);
        // The next use isn't lost with what was cut short: it starts on a line of its own.
        note(&record, r"C:\next.txt", 3);
        assert_eq!(paths(&record), [r"C:\next.txt", r"C:\kept.txt"]);
    }

    #[test]
    fn forgetting_takes_files_out_in_any_case_and_leaves_no_empty_file() {
        let scratch = Scratch::new("recent-forget");
        let record = record(&scratch);
        note(&record, r"C:\Work\one.txt", 1);
        note(&record, r"C:\Work\two.txt", 2);
        let before = fs::read(record.file()).unwrap();
        record.forget(&HashSet::from([r"c:\elsewhere.txt".to_owned()])).unwrap();
        assert_eq!(
            fs::read(record.file()).unwrap(),
            before,
            "nothing is written when nothing went"
        );
        record.forget(&HashSet::from([r"c:\work\one.txt".to_owned()])).unwrap();
        assert_eq!(paths(&record), [r"C:\Work\two.txt"]);
        record.forget(&HashSet::from([r"c:\work\two.txt".to_owned()])).unwrap();
        assert!(!record.file().exists());
        record.forget(&HashSet::from([r"c:\work\two.txt".to_owned()])).unwrap();
    }

    #[test]
    fn files_go_along_with_what_was_renamed_or_moved() {
        let scratch = Scratch::new("recent-follow");
        let record = record(&scratch);
        note(&record, r"C:\Work\Plan\draft.txt", 1);
        note(&record, r"C:\Work\notes.txt", 2);
        note(&record, r"C:\Workshop\saw.txt", 3);
        note(&record, r"C:\Done\final.txt", 4);
        // A folder with files of the list in it, and a file that takes the place of one in the list.
        let moves: Moves = [
            (r"C:\Work", r"D:\Archive"),
            (r"C:\Workshop\saw.txt", r"C:\Done\final.txt"),
        ]
        .into_iter()
        .collect();
        record.follow(&moves).unwrap();
        assert_eq!(
            record.read(),
            vec![
                (PathBuf::from(r"C:\Done\final.txt"), 4),
                (PathBuf::from(r"D:\Archive\notes.txt"), 2),
                (PathBuf::from(r"D:\Archive\Plan\draft.txt"), 1),
            ]
        );
        let before = fs::read(record.file()).unwrap();
        let elsewhere: Moves = [(r"C:\Other", r"C:\Another")].into_iter().collect();
        record.follow(&elsewhere).unwrap();
        assert_eq!(fs::read(record.file()).unwrap(), before);
    }

    #[test]
    fn clearing_gives_what_can_be_put_back_beside_what_came_since() {
        let scratch = Scratch::new("recent-clear");
        let record = record(&scratch);
        assert_eq!(record.clear().unwrap(), Vec::<u8>::new());
        note(&record, r"C:\old.txt", 1);
        note(&record, r"C:\both.txt", 2);
        let cleared = record.clear().unwrap();
        assert!(!record.file().exists());
        assert_eq!(record.read(), Vec::new());
        note(&record, r"C:\both.txt", 3);
        record.put_back(&cleared).unwrap();
        assert_eq!(
            record.read(),
            vec![(PathBuf::from(r"C:\both.txt"), 3), (PathBuf::from(r"C:\old.txt"), 1)]
        );
    }

    #[test]
    fn the_file_is_tidied_once_it_is_large() {
        let scratch = Scratch::new("recent-tidy");
        let record = record(&scratch);
        let folder = format!(r"C:\{}", "long name ".repeat(20));
        // The same few files over and over: the file grows by a line each time, until it is written anew.
        let (mut largest, mut before, mut tidied) = (0, 0, 0);
        for at in 0..1_500 {
            note(&record, &format!(r"{folder}\{}.txt", at % 7), at);
            let size = fs::metadata(record.file()).unwrap().len();
            if size < before {
                tidied += 1;
                assert!(size < 4 * 1024, "seven lines are left: {size}");
            }
            (largest, before) = (largest.max(size), size);
        }
        assert_eq!(tidied, 2);
        assert!(largest > TIDY_AT - 512 && largest <= TIDY_AT, "{largest}");
        assert_eq!(record.read().len(), 7);
        assert_eq!(record.read().first().map(|(_, at)| *at), Some(1_499));
    }

    #[test]
    fn no_more_files_are_kept_than_the_latest_and_than_fit() {
        let scratch = Scratch::new("recent-most");
        let record = record(&scratch);
        let many: Vec<Use> = (0..KEPT + 50)
            .map(|n| Use {
                at: i64::try_from(n).unwrap(),
                path: format!(r"C:\{n}.txt"),
            })
            .collect();
        fs::write(record.file(), lines_of(&many)).unwrap();
        assert_eq!(uses(&fs::read(record.file()).unwrap()).len(), KEPT + 50);
        assert_eq!(record.read().len(), KEPT);
        assert_eq!(record.read().last().map(|(_, at)| *at), Some(50));
        // Paths this long don't all fit in half of the size the file is tidied at.
        let long = "x".repeat(1_000);
        let wide: Vec<Use> = (0..200)
            .map(|n| Use {
                at: n,
                path: format!(r"C:\{long}\{n}.txt"),
            })
            .collect();
        fs::write(record.file(), lines_of(&wide)).unwrap();
        note(&record, r"C:\newest.txt", 1_000);
        let kept = record.read();
        assert!(fs::metadata(record.file()).unwrap().len() <= TIDY_AT / 2);
        assert!((30..100).contains(&kept.len()), "{}", kept.len());
        assert_eq!(kept.first(), Some(&(PathBuf::from(r"C:\newest.txt"), 1_000)));
    }

    #[test]
    fn a_use_is_not_noted_while_another_glint_holds_the_file() {
        let scratch = Scratch::new("recent-held");
        let record = record(&scratch);
        note(&record, r"C:\first.txt", 1);
        let held = Locked::take_now(record.file()).unwrap().expect("nobody holds it");
        let refused = record.note(&[PathBuf::from(r"C:\second.txt")], 2).unwrap_err();
        assert_eq!(refused.kind(), io::ErrorKind::WouldBlock);
        assert_eq!(paths(&record), [r"C:\first.txt"], "what it has is still listed");
        drop(held);
        note(&record, r"C:\third.txt", 3);
        assert_eq!(paths(&record), [r"C:\third.txt", r"C:\first.txt"]);
    }
}
