//! The marks of files that Windows' copy engine takes to a drive that keeps no streams, such as a USB stick's. The engine
//! leaves behind there what a file has in streams, its marks among it, and after a move nobody could read them any more. So
//! each file's marks are read right before it goes, and kept beside it once it is there. A folder's own are carried by
//! [`carry`](super::carry::carry()).

use super::carry::{NotCarried, Uncarried, left, real};
use super::{Change, Marks, Sidecars, World, find, find_apart, work};
use glint_model::marks::BESIDE_NAME;
use glint_model::paths::into_text;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// The marks of so many files are kept at once: a folder's `.glint-marks` is written whole every time.
const AT_ONCE: usize = 512;
/// Or those of the files that went in this time. Where a long move is cut short, what has gone by then has its marks.
const KEPT_AFTER: Duration = Duration::from_secs(2);

/// The files that go to a drive without streams, as they go. The marks of those that went are kept there when this is
/// dropped, at the latest.
#[derive(Default)]
pub(crate) struct Going {
    /// What was beside the files, here and there, before the first one of a folder went.
    beside: Sidecars,
    /// The marks of each file that is about to go. Without any it is here only when there is a line for its new name, which
    /// says something of the file that it replaces.
    waiting: HashMap<PathBuf, Marks>,
    /// The files that went, each with the path that it had, the one that it has and its marks, which are still to be kept.
    went: Vec<(String, String, Marks)>,
    /// When the first of those went.
    since: Option<Instant>,
    /// The files whose marks couldn't be kept.
    left: Vec<Uncarried>,
}

impl Going {
    /// The item at `from` is about to go to `to`.
    pub(crate) fn goes(&mut self, from: &Path, to: &Path) {
        real(|w| self.goes_in(from, to, w));
    }

    /// The item that was at `from` is at `to` now.
    pub(crate) fn went(&mut self, from: &Path, to: &Path) {
        real(|w| self.went_in(from, to, w));
    }

    /// Keeps the marks of the files that went, and gives those whose marks couldn't be kept.
    #[must_use = "the person is to be told of marks that didn't come along"]
    pub(crate) fn finish(mut self) -> Vec<Uncarried> {
        real(|w| self.keep(w));
        std::mem::take(&mut self.left)
    }

    fn goes_in(&mut self, from: &Path, to: &Path, w: &World<'_>) {
        if (w.streams)(to) || from.symlink_metadata().map_or(true, |found| found.is_dir()) {
            return;
        }
        // The marks beside the files of a folder go along in their own file.
        if from
            .file_name()
            .is_some_and(|name| name.eq_ignore_ascii_case(BESIDE_NAME))
        {
            return;
        }
        let marks = find(&into_text(from), w, &self.beside).marks;
        let has_line = find_apart(&into_text(to), w, &self.beside).home.is_some();
        if !marks.is_empty() || has_line {
            self.waiting.insert(from.to_path_buf(), marks);
        }
    }

    fn went_in(&mut self, from: &Path, to: &Path, w: &World<'_>) {
        if let Some(marks) = self.waiting.remove(from) {
            self.went.push((into_text(from), into_text(to), marks));
            self.since.get_or_insert_with(Instant::now);
        }
        if self.went.len() >= AT_ONCE || self.since.is_some_and(|since| since.elapsed() >= KEPT_AFTER) {
            self.keep(w);
        }
    }

    /// Keeps the marks of the files that went beside them, and takes away the lines of those that they replaced.
    fn keep(&mut self, w: &World<'_>) {
        self.since = None;
        let went = std::mem::take(&mut self.went);
        let (from, puts): (Vec<String>, Vec<(String, Change)>) = went
            .into_iter()
            .map(|(from, to, marks)| (from, (to, Change::Put(marks))))
            .unzip();
        for (outcome, from) in work(puts, w).into_iter().zip(from) {
            if let Err(why) = outcome.after {
                self.left.push(left(&from, &outcome.path, NotCarried::Refused(why)));
            }
        }
    }
}

impl Drop for Going {
    fn drop(&mut self) {
        if !self.went.is_empty() {
            real(|w| self.keep(w));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::marks::testing::{marked, world};
    use crate::marks::{Ledger, beside, caps, streams};
    use crate::testing::Scratch;
    use std::sync::Mutex;

    /// Folders `from`, whose drive keeps streams, and `to`, whose drive is said not to. `None` where the temp drive keeps
    /// none.
    fn folders(test: &str) -> Option<(Scratch, PathBuf, PathBuf)> {
        let dir = Scratch::new(test);
        let (from, to) = (dir.path().join("from"), dir.path().join("to"));
        std::fs::create_dir_all(&from).unwrap();
        std::fs::create_dir_all(&to).unwrap();
        caps::has_streams(dir.path()).then_some((dir, from, to))
    }

    /// A file at `path` with these marks in it.
    fn file(path: &Path, label: Option<&str>) {
        std::fs::write(path, "text").unwrap();
        if let Some(label) = label {
            streams::write(path, &marked(label)).unwrap();
        }
    }

    /// Moves a file as Windows' engine does to such a drive: what it has in streams stays behind.
    fn moves(going: &mut Going, from: &Path, to: &Path, w: &World<'_>) {
        going.goes_in(from, to, w);
        std::fs::write(to, std::fs::read(from).unwrap()).unwrap();
        std::fs::remove_file(from).unwrap();
        going.went_in(from, to, w);
    }

    /// The labels beside the items of `folder`, each behind the item's name.
    fn labels(folder: &Path) -> Vec<String> {
        let lines = beside::read(folder).map(|beside| beside.lines).unwrap_or_default();
        let mut labels: Vec<String> = lines
            .into_iter()
            .map(|line| format!("{} {}", line.name, line.marks.label.unwrap_or_default()))
            .collect();
        labels.sort_unstable();
        labels
    }

    /// Bug: the marks of a file that was moved to a USB stick, or was in a folder that was copied to one, were gone.
    #[test]
    fn a_files_marks_are_beside_it_where_it_went() {
        let Some((dir, from, to)) = folders("marks-going") else {
            return;
        };
        let ledger = Mutex::new(Ledger::open(Some(dir.path().join("marks.jsonl"))));
        let there = to.clone();
        let streams = move |path: &Path| !path.starts_with(&there);
        let w = world(&ledger, &streams);
        let mut going = Going::default();
        std::fs::create_dir(to.join("album")).unwrap();
        for (name, label) in [("a", Some("Red")), ("b", None), ("c", Some("Blue"))] {
            file(&from.join(name), label);
        }
        moves(&mut going, &from.join("a"), &to.join("a"), &w);
        moves(&mut going, &from.join("b"), &to.join("b"), &w);
        moves(&mut going, &from.join("c"), &to.join("album").join("c"), &w);
        assert_eq!(labels(&to), Vec::<String>::new(), "it is written once for many");
        going.keep(&w);
        assert_eq!(std::mem::take(&mut going.left).len(), 0);
        assert_eq!(
            (labels(&to), labels(&to.join("album"))),
            (vec!["a Red".into()], vec!["c Blue".into()])
        );
    }

    /// Bug: a file without marks that replaced another on a USB stick had the marks of that one. What is only skipped, or gets
    /// a name of its own, leaves them.
    #[test]
    fn a_file_that_replaces_another_has_its_own_marks_and_no_others() {
        let Some((dir, from, to)) = folders("marks-going-over") else {
            return;
        };
        let ledger = Mutex::new(Ledger::open(Some(dir.path().join("marks.jsonl"))));
        let there = to.clone();
        let streams = move |path: &Path| !path.starts_with(&there);
        let w = world(&ledger, &streams);
        let names = ["bare", "both", "new", "skipped"];
        for name in names {
            std::fs::write(to.join(name), "old").unwrap();
        }
        let lines: Vec<_> = names.iter().map(|&name| (name.to_owned(), marked("Blue"))).collect();
        beside::change(&to, &lines, 1).unwrap();
        for (name, label) in [
            ("bare", None),
            ("both", None),
            ("new", Some("Red")),
            ("skipped", Some("Red")),
        ] {
            file(&from.join(name), label);
        }
        let mut going = Going::default();
        moves(&mut going, &from.join("bare"), &to.join("bare"), &w);
        moves(&mut going, &from.join("new"), &to.join("new"), &w);
        going.goes_in(&from.join("skipped"), &to.join("skipped"), &w);
        // "Keep both".
        going.goes_in(&from.join("both"), &to.join("both"), &w);
        std::fs::write(to.join("both (2)"), "new").unwrap();
        going.went_in(&from.join("both"), &to.join("both (2)"), &w);
        going.keep(&w);
        assert_eq!(labels(&to), ["both Blue", "new Red", "skipped Blue"]);
    }

    /// A drive that keeps streams has them from the engine, and a folder's own marks are carried once it is there.
    #[test]
    fn nothing_is_noted_of_folders_and_on_drives_that_keep_streams() {
        let Some((dir, from, to)) = folders("marks-going-not") else {
            return;
        };
        let ledger = Mutex::new(Ledger::open(Some(dir.path().join("marks.jsonl"))));
        let there = to.clone();
        let (none, all) = (move |path: &Path| !path.starts_with(&there), |_: &Path| true);
        let mut going = Going::default();
        file(&from.join("a"), Some("Red"));
        going.goes_in(&from.join("a"), &to.join("a"), &world(&ledger, &all));
        std::fs::create_dir(from.join("album")).unwrap();
        streams::write(&from.join("album"), &marked("Red")).unwrap();
        going.goes_in(&from.join("album"), &to.join("album"), &world(&ledger, &none));
        assert_eq!(going.waiting, HashMap::new());
    }
}
