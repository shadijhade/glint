//! Reads what `git status` says: which branch this is, and what has changed since its last commit.

use crate::git::{Came, ask};
use crate::log::Changed;
use crate::repository::written;
use glint_plugin::page::Cell;
use glint_plugin::words::say;
use glint_plugin::{say, sentence};
use std::rc::Rc;

/// Where a change stands on the way into a commit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Group {
    /// Two sides have changed it, and somebody has to say what it is now.
    Conflict,
    /// It goes into the next commit.
    Staged,
    /// It has changed since it was staged, or since the last commit.
    Changed,
    /// No commit has it.
    New,
}

/// One change. A file that is staged in part has two: what is staged of it, and what has changed since.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Change {
    /// Where it stands.
    pub group: Group,
    /// What happened to the file, in a word or two.
    pub kind: &'static str,
    /// Its path in the repository, with `/` between the names, and at the end of a new folder.
    pub path: String,
    /// The path that it had before.
    pub from: Option<String>,
    /// The file as it is in Git's index, which is what is staged. A new one isn't in it.
    pub entry: Option<Entry>,
    /// The files in a new folder.
    pub files: Option<Vec<String>>,
}

impl Change {
    /// A new file, of which Git knows nothing yet.
    #[must_use]
    pub fn new_at(path: impl Into<String>) -> Self {
        Self {
            group: Group::New,
            kind: NEW,
            path: path.into(),
            from: None,
            entry: None,
            files: None,
        }
    }

    /// The paths of the files that it is about: all in a new folder, or the one file.
    pub fn each_file(&self) -> impl Iterator<Item = &String> {
        let own = std::slice::from_ref(&self.path);
        self.files.as_deref().unwrap_or(own).iter()
    }

    /// The same change of another file, and of no folder.
    #[must_use]
    pub fn of_file(&self, path: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            files: None,
            group: self.group,
            kind: self.kind,
            from: self.from.clone(),
            entry: self.entry.clone(),
        }
    }
}

/// How a file is in an index.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Entry {
    /// What kind of file it is.
    pub mode: String,
    /// What is in it.
    pub hash: String,
}

/// How a repository is.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Status {
    /// The branch. There is none while an older commit is checked out.
    pub branch: Option<String>,
    /// The last commit. There is none before the first.
    pub commit: Option<String>,
    /// The branch on the server that this one follows.
    pub upstream: Option<String>,
    /// How many commits the server hasn't yet.
    pub ahead: u64,
    /// How many are only there.
    pub behind: u64,
    /// What has changed.
    pub changes: Vec<Rc<Change>>,
}

/// What happened to a file that no commit has.
pub const NEW: &str = sentence!("new");
/// What happened to one that isn't there any more.
pub const DELETED: &str = sentence!("deleted");
/// What happened to one that has another name.
pub const RENAMED: &str = sentence!("renamed");
/// What happened to one that is a link now, or none any more.
pub const OTHER_TYPE: &str = sentence!("of another type");
const CHANGED: &str = sentence!("changed");

/// What a letter of Git's says.
#[must_use]
pub fn kind_of(letter: char) -> &'static str {
    match letter {
        'A' => NEW,
        'D' => DELETED,
        'R' => RENAMED,
        'C' => sentence!("copied"),
        'T' => OTHER_TYPE,
        _ => CHANGED,
    }
}

/// A file in conflict that only one side has.
pub const NEW_HERE: &str = sentence!("new here");
/// See `NEW_HERE`.
pub const NEW_THERE: &str = sentence!("new there");

/// What two letters say of a file in conflict: the first is for this side, the second for the one that came in.
fn conflict_of(letters: &str) -> &'static str {
    match letters {
        "AA" => sentence!("new on both sides"),
        "DD" => sentence!("deleted on both sides"),
        "DU" => sentence!("deleted here, changed there"),
        "UD" => sentence!("changed here, deleted there"),
        "AU" => NEW_HERE,
        "UA" => NEW_THERE,
        _ => sentence!("changed on both sides"),
    }
}

/// Has Git say what [`read_status`] reads. What has changed inside of a submodule is that repository's own matter.
pub const STATUS: [&str; 5] = [
    "status",
    "--porcelain=v2",
    "-z",
    "--branch",
    "--ignore-submodules=dirty",
];

/// How the repository with this `root` is now.
pub async fn status_of(root: &str) -> Came<Status> {
    let text = ask(root, STATUS).and(["--untracked-files=normal"]).text().await?;
    Ok(read_status(&text))
}

/// Reads the status in Git's format for programs, version 2, in which a NUL ends each entry.
#[must_use]
pub fn read_status(text: &str) -> Status {
    let mut status = Status::default();
    let mut entries = text.split('\0');
    while let Some(entry) = entries.next() {
        let word = |at: usize| entry.split(' ').nth(at).unwrap_or_default();
        let rest = |from: usize| entry.splitn(from + 1, ' ').nth(from).unwrap_or_default();
        let change = |group: Group, kind: &'static str, path: &str| {
            Rc::new(Change {
                group,
                kind,
                ..Change::new_at(path)
            })
        };
        match word(0) {
            "#" => read_head(&mut status, word(1), word(2), word(3)),
            "1" => changes_of(word(1), rest(8), [word(4), word(7)], None, &mut status.changes),
            // What it was called before is an entry of its own.
            "2" => changes_of(
                word(1),
                rest(9),
                [word(4), word(7)],
                entries.next(),
                &mut status.changes,
            ),
            "u" => status
                .changes
                .push(change(Group::Conflict, conflict_of(word(1)), rest(10))),
            "?" => status.changes.push(Rc::new(Change::new_at(rest(1)))),
            _ => {}
        }
    }
    status
}

fn read_head(status: &mut Status, key: &str, value: &str, second: &str) {
    match key {
        "branch.oid" if value != "(initial)" => status.commit = Some(value.to_owned()),
        "branch.head" if value != "(detached)" => status.branch = Some(value.to_owned()),
        "branch.upstream" => status.upstream = Some(value.to_owned()),
        "branch.ab" => {
            let count = |text: &str| text.trim_start_matches(['+', '-']).parse().unwrap_or(0);
            (status.ahead, status.behind) = (count(value), count(second));
        }
        _ => {}
    }
}

/// What is staged of a file, and what has changed since. A dot stands for neither.
fn changes_of(letters: &str, path: &str, [mode, hash]: [&str; 2], before: Option<&str>, changes: &mut Vec<Rc<Change>>) {
    for (group, letter) in [Group::Staged, Group::Changed].into_iter().zip(letters.chars()) {
        if letter == '.' {
            continue;
        }
        changes.push(Rc::new(Change {
            group,
            kind: kind_of(letter),
            path: path.to_owned(),
            from: before.filter(|_| matches!(letter, 'R' | 'C')).map(str::to_owned),
            entry: Some(Entry {
                mode: mode.to_owned(),
                hash: hash.to_owned(),
            }),
            files: None,
        }));
    }
}

/// What a table can say of a file that something has changed.
pub trait Shown {
    /// Where the change stands on the way into a commit, if it is in none yet.
    fn group(&self) -> Option<Group> {
        None
    }
    /// What happened to the file.
    fn kind(&self) -> &'static str;
    /// Its path.
    fn path(&self) -> &str;
    /// The path that it had before.
    fn from(&self) -> Option<&str>;
    /// How many lines are new, and how many are gone, if somebody has counted them.
    fn lines(&self) -> Option<(u64, u64)> {
        None
    }
}

impl Shown for Change {
    fn group(&self) -> Option<Group> {
        Some(self.group)
    }

    fn kind(&self) -> &'static str {
        self.kind
    }

    fn path(&self) -> &str {
        &self.path
    }

    fn from(&self) -> Option<&str> {
        self.from.as_deref()
    }
}

impl Shown for Changed {
    fn kind(&self) -> &'static str {
        self.kind
    }

    fn path(&self) -> &str {
        &self.path
    }

    fn from(&self) -> Option<&str> {
        self.from.as_deref()
    }

    fn lines(&self) -> Option<(u64, u64)> {
        self.lines
    }
}

/// What happened to a file, as a word that stands out in a table.
pub fn chip_of(file: &impl Shown) -> Cell {
    let tone = match file.kind() {
        _ if file.group() == Some(Group::Conflict) => "bad",
        NEW => "good",
        CHANGED => "warn",
        DELETED => "bad",
        _ => "info",
    };
    Cell::chip(say(file.kind())).tone(tone)
}

/// The path of a file as a table has it, with the one before when it was renamed.
pub fn path_of(file: &impl Shown) -> String {
    let path = written(file.path());
    match file.from() {
        Some(before) => say!("{path} (was {before})", path = path, before = written(before)),
        None => path,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_status_has_the_branch_and_each_change() {
        let text = [
            "# branch.oid 5f0c2f2f",
            "# branch.head idea/one two",
            "# branch.upstream origin/idea",
            "# branch.ab +2 -3",
            "1 MM N... 100644 100644 100644 aa bb src/a b.txt",
            "1 .D N... 100644 100644 000000 aa bb gone.txt",
            "2 R. N... 100644 100644 100644 aa cc R096 new name.txt",
            "old name.txt",
            "u DU N... 000000 100644 100644 100644 0 aa bb both of them.txt",
            "? docs/",
            "",
        ];
        let status = read_status(&text.join("\0"));
        assert_eq!(status.commit.as_deref(), Some("5f0c2f2f"));
        assert_eq!(
            (status.branch.as_deref(), status.upstream.as_deref()),
            (Some("idea/one"), Some("origin/idea"))
        );
        assert_eq!((status.ahead, status.behind), (2, 3));
        let all = status
            .changes
            .iter()
            .map(|change| (change.group, change.kind, &*change.path, change.from.as_deref()));
        let expected = [
            (Group::Staged, "changed", "src/a b.txt", None),
            (Group::Changed, "changed", "src/a b.txt", None),
            (Group::Changed, "deleted", "gone.txt", None),
            (Group::Staged, "renamed", "new name.txt", Some("old name.txt")),
            (Group::Conflict, "deleted here, changed there", "both of them.txt", None),
            (Group::New, "new", "docs/", None),
        ];
        assert_eq!(all.collect::<Vec<_>>(), expected);
        let entry = status.changes[3].entry.clone().map(|entry| (entry.mode, entry.hash));
        assert_eq!(entry, Some(("100644".into(), "cc".into())));
        let empty = read_status("# branch.oid (initial)\0# branch.head (detached)\0");
        assert_eq!(empty, Status::default());
    }
}
