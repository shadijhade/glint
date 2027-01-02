//! Reads the commits of a repository: a list of them, or one with all that it changed.

use crate::git::{Came, Git, Parts, ask};
use crate::repository::Repository;
use crate::status::kind_of;
use glint_plugin::letters::is_space;
use std::collections::HashMap;

/// A commit.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Commit {
    /// What nothing else is called.
    pub hash: String,
    /// Who made it.
    pub who: String,
    /// When, in milliseconds since 1970.
    pub when: f64,
    /// What was written about it. Its first line is the title.
    pub message: String,
    /// What the file was called in it whose history this is.
    pub path: Option<String>,
}

/// A file in a commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Changed {
    /// What happened to it, in a word or two.
    pub kind: &'static str,
    /// Its path in the repository, with `/` between the names.
    pub path: String,
    /// The path that it had before.
    pub from: Option<String>,
    /// How many lines are new and how many are gone. A file that isn't a text has none.
    pub lines: Option<(u64, u64)>,
}

/// A commit with all that there is to know of it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct WholeCommit {
    /// The commit.
    pub about: Commit,
    /// The address of who made it.
    pub mail: String,
    /// Who put it into the repository. That can be somebody else than who wrote it.
    pub committer: String,
    /// When that was, which can be later.
    pub committed: f64,
    /// The commits that it goes on from. The first has none, and a merge two or more.
    pub parents: Vec<String>,
    /// The branches and tags that are at it.
    pub names: Vec<String>,
    /// What it changed.
    pub files: Vec<Changed>,
}

impl Commit {
    /// The first line of its message.
    #[must_use]
    pub fn title(&self) -> &str {
        self.message.split('\n').next().unwrap_or_default()
    }
}

/// What each commit of a list has, in the order in which it is read.
const FIELDS: &str = "%H%x00%aN%x00%at%x00%B";

/// As much of a commit's hash as people read: hardly ever do two in a repository begin with the same.
#[must_use]
pub fn short(hash: &str) -> &str {
    hash.get(..7).unwrap_or(hash)
}

/// Whether there is a commit in the repository.
pub async fn has_commit(repository: &Repository) -> Came<bool> {
    let asked = ask(&repository.root, ["rev-parse", "--verify", "--quiet", "HEAD"]);
    Ok(!asked.codes(&[0, 1]).text().await?.is_empty())
}

/// The commits of a list, one after another. Git is asked for them once the first is wanted.
pub struct Commits {
    asked: Option<Git>,
    parts: Option<Parts>,
    /// Whether the names of a file come between them, which begin the next commit.
    has_names: bool,
    /// The one whose names are read.
    begun: Option<Commit>,
}

impl Commits {
    /// The commits from the one called `from` back to the first, or only those that changed something at the `paths`. The
    /// path of the repository's own folder is "".
    #[must_use]
    pub fn from(repository: &Repository, from: &str, paths: &[String]) -> Self {
        // There can be more paths than Windows takes as arguments.
        let mut input = format!("{from}\n--\n");
        for path in paths.iter().filter(|path| !path.is_empty()) {
            input.push_str(path);
            input.push('\n');
        }
        let format = format!("--format={FIELDS}");
        let asked = ask(
            &repository.root,
            ["log", "-z", &format, "--no-show-signature", "--stdin"],
        );
        Self {
            asked: Some(asked.reads(input)),
            parts: None,
            has_names: false,
            begun: None,
        }
    }

    /// The commits that changed a file, also under the names that it had before.
    #[must_use]
    pub fn of_file(repository: &Repository, path: &str) -> Self {
        let format = format!("--format=%x01{FIELDS}");
        let args = [
            "log",
            "-z",
            &format,
            "--name-status",
            "--follow",
            "--no-show-signature",
            "--",
            path,
        ];
        Self {
            asked: Some(ask(&repository.root, args)),
            parts: None,
            has_names: true,
            begun: None,
        }
    }

    /// The next one, until there is none.
    pub async fn next(&mut self) -> Came<Option<Commit>> {
        if let Some(asked) = self.asked.take() {
            self.parts = Some(asked.parts(None).await?);
        }
        let Some(parts) = &mut self.parts else { return Ok(None) };
        if !self.has_names {
            return match parts.next().await? {
                Some(hash) => Ok(Some(read_commit(hash, parts).await?)),
                None => Ok(None),
            };
        }
        while let Some(part) = parts.next().await? {
            if let Some(hash) = part.strip_prefix('\u{1}') {
                let next = read_commit(hash.to_owned(), parts).await?;
                if let Some(whole) = self.begun.replace(next) {
                    return Ok(Some(whole));
                }
                continue;
            }
            // The kind of the change, what the file was called, and if it was renamed, what it was called from then on.
            if let Some(commit) = &mut self.begun
                && !part.starts_with('\n')
            {
                commit.path = Some(part);
            }
        }
        Ok(self.begun.take())
    }
}

/// Takes the fields that follow a commit's hash.
async fn read_commit(hash: String, parts: &mut Parts) -> Came<Commit> {
    let who = parts.next().await?.unwrap_or_default();
    let when = date_of(&parts.next().await?.unwrap_or_default());
    let message = parts.next().await?.unwrap_or_default();
    Ok(Commit {
        hash,
        who,
        when,
        message: message.trim_end_matches(is_space).to_owned(),
        path: None,
    })
}

/// All that there is to know of a commit.
pub async fn whole_commit(repository: &Repository, hash: &str) -> Came<WholeCommit> {
    let format = "--format=%H%x00%P%x00%D%x00%aE%x00%cN%x00%ct%x00%aN%x00%at%x00%B";
    let args = [
        "log",
        "-1",
        "-z",
        format,
        "--no-show-signature",
        "--decorate=short",
        hash,
        "--",
    ];
    let text = ask(&repository.root, args).text().await?;
    let words: Vec<&str> = text.split('\0').collect();
    let word = |at: usize| words.get(at).copied().unwrap_or_default();
    let parents: Vec<String> = word(1)
        .split(' ')
        .filter(|parent| !parent.is_empty())
        .map(str::to_owned)
        .collect();
    // "HEAD -> main, tag: v1.0, origin/main"
    let names = word(2).split(", ").map(|name| {
        let name = if name == "HEAD" { "" } else { name };
        name.strip_prefix("HEAD -> ")
            .or_else(|| name.strip_prefix("tag: "))
            .unwrap_or(name)
    });
    let names = names.filter(|name| !name.is_empty()).map(str::to_owned).collect();
    Ok(WholeCommit {
        files: files_between(repository, parents.first().map(|parent| &**parent), word(0)).await?,
        about: Commit {
            hash: word(0).to_owned(),
            who: word(6).to_owned(),
            when: date_of(word(7)),
            message: word(8).trim_end_matches(is_space).to_owned(),
            path: None,
        },
        mail: word(3).to_owned(),
        committer: word(4).to_owned(),
        committed: date_of(word(5)),
        parents,
        names,
    })
}

/// What has changed from one commit to another. Without a commit `before`, all that is there is new.
pub async fn files_between(repository: &Repository, before: Option<&str>, after: &str) -> Came<Vec<Changed>> {
    let asked = ask(&repository.root, ["diff-tree", "-r", "-z", "--raw", "--numstat", "-M"]);
    let asked = match before {
        Some(before) => asked.and([before, after]),
        None => asked.and(["--root", "--no-commit-id", after]),
    };
    Ok(read_files(&asked.text().await?))
}

fn read_files(text: &str) -> Vec<Changed> {
    let (mut files, mut places): (Vec<Changed>, HashMap<&str, usize>) = (Vec::new(), HashMap::new());
    let mut words = text.split('\0');
    while let Some(word) = words.next() {
        if let Some(raw) = word.strip_prefix(':') {
            // ":100644 100644 3f2a1c… 8d1e2b… R096", and then its path, or the one before and the one after.
            let letter = raw
                .split(' ')
                .nth(4)
                .and_then(|score| score.chars().next())
                .unwrap_or(' ');
            let from = if matches!(letter, 'R' | 'C') {
                words.next()
            } else {
                None
            };
            let path = words.next().unwrap_or_default();
            let changed = Changed {
                kind: kind_of(letter),
                path: path.to_owned(),
                from: from.map(str::to_owned),
                lines: None,
            };
            let place = *places.entry(path).or_insert(files.len());
            match files.get_mut(place) {
                Some(known) => *known = changed,
                None => files.push(changed),
            }
        } else if !word.is_empty() {
            // "12\t3\tpath". For a renamed one there is no path yet, and both of them follow. A "-" is for what is no text.
            let mut parts = word.splitn(3, '\t');
            let counts = [parts.next(), parts.next()].map(|count| count.and_then(|count| count.parse::<u64>().ok()));
            let path = match parts.next().filter(|path| !path.is_empty()) {
                Some(path) => path,
                None => words.nth(1).unwrap_or_default(),
            };
            if let (Some(place), [Some(added), Some(removed)]) = (places.get(path), counts)
                && let Some(file) = files.get_mut(*place)
            {
                file.lines = Some((added, removed));
            }
        }
    }
    files
}

/// When so many seconds since 1970 have gone by, in milliseconds.
#[must_use]
pub fn date_of(seconds: &str) -> f64 {
    seconds.trim().parse::<f64>().unwrap_or(0.0) * 1000.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_have_their_kind_and_how_many_lines_are_new() {
        let text = [
            ":100644 100644 aa bb M",
            "a b.txt",
            ":100644 100644 aa bb R096",
            "old.txt",
            "new.txt",
            ":000000 100644 00 bb A",
            "picture.png",
            "12\t3\ta b.txt",
            "1\t0\t",
            "old.txt",
            "new.txt",
            "-\t-\tpicture.png",
            "",
        ];
        let files = read_files(&text.join("\0"));
        let all = files
            .iter()
            .map(|file| (file.kind, &*file.path, file.from.as_deref(), file.lines));
        let expected = [
            ("changed", "a b.txt", None, Some((12, 3))),
            ("renamed", "new.txt", Some("old.txt"), Some((1, 0))),
            ("new", "picture.png", None, None),
        ];
        assert_eq!(all.collect::<Vec<_>>(), expected);
        assert_eq!(read_files(""), []);
    }
}
