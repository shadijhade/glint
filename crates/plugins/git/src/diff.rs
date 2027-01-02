//! Shows what is different between two states of a file: its lines, or a picture before and after.

use crate::git::{Came, git};
use crate::lines::lines_of;
use crate::log::Changed;
use crate::repository::{Repository, on_disk};
use crate::status::{Change, DELETED, Group, NEW, NEW_HERE, NEW_THERE};
use glint_plugin::fault::{Done, Fault};
use glint_plugin::files::item_at;
use glint_plugin::letters::is_space;
use glint_plugin::page::{Block, ui};
use glint_plugin::picture::Picture;
use glint_plugin::{run, say};

/// A state of a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State {
    /// What Git keeps by this name, as "HEAD:folder/a.png".
    Kept(String),
    /// What is in the folder now, at this path of the repository.
    File(String),
}

/// Two states of a file. It is new without the first, gone without the second, and in conflict without both of them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Comparison {
    /// The path of the file.
    pub path: String,
    /// The command of Git's that says what is different, and what it gets.
    pub asks: Vec<String>,
    /// How it was.
    pub before: Option<State>,
    /// How it is.
    pub after: Option<State>,
}

/// A page shows the first 64,000 characters, each of which has up to four bytes.
const MOST_BYTES: usize = 256 << 10;

/// The files that Glint draws from their bytes.
const PICTURES: [&str; 7] = ["png", "jpg", "jpeg", "gif", "webp", "bmp", "svg"];

fn is_picture(path: &str) -> bool {
    let kind = path.rsplit_once('.').map(|(_, kind)| kind.to_ascii_lowercase());
    kind.is_some_and(|kind| PICTURES.contains(&&*kind))
}

/// A command with what it gets, and behind that the paths that it is about.
fn asks(command: &[&str], paths: &[&str]) -> Vec<String> {
    let behind = if paths.is_empty() { &[][..] } else { &["--"][..] };
    command
        .iter()
        .chain(behind)
        .chain(paths)
        .map(|arg| (*arg).to_owned())
        .collect()
}

/// The path that a file had before, if it had another one, and the one that it has.
fn both<'a>(from: Option<&'a str>, path: &'a str) -> Vec<&'a str> {
    from.into_iter().chain([path]).collect()
}

/// What is different in a file that the status lists.
#[must_use]
pub fn of_change(change: &Change) -> Comparison {
    let (path, kind, from) = (&*change.path, change.kind, change.from.as_deref());
    let own = || path.to_owned();
    match change.group {
        Group::Conflict => of_conflict(kind, path),
        Group::New => Comparison {
            path: own(),
            asks: asks(&["diff", "--no-index"], &["/dev/null", path]),
            before: None,
            after: Some(State::File(own())),
        },
        Group::Staged => Comparison {
            path: own(),
            asks: asks(&["diff", "--cached", "-M"], &both(from, path)),
            before: (kind != NEW).then(|| State::Kept(format!("HEAD:{}", from.unwrap_or(path)))),
            after: (kind != DELETED).then(|| State::Kept(format!(":{path}"))),
        },
        Group::Changed => Comparison {
            path: own(),
            asks: asks(&["diff", "-M"], &both(from, path)),
            before: Some(State::Kept(format!(":{}", from.unwrap_or(path)))),
            after: (kind != DELETED).then(|| State::File(own())),
        },
    }
}

/// What is different in a file in conflict. Git compares it with both sides at once where both of them have it.
fn of_conflict(kind: &str, path: &str) -> Comparison {
    if kind == NEW_HERE || kind == NEW_THERE {
        return of_change(&Change::new_at(path));
    }
    if !kind.contains(DELETED) {
        return Comparison {
            path: path.to_owned(),
            asks: asks(&["diff", "-M"], &[path]),
            before: None,
            after: None,
        };
    }
    // This is how it was before one of them changed it and the other deleted it.
    Comparison {
        path: path.to_owned(),
        asks: asks(&["diff", "--base"], &[path]),
        before: Some(State::Kept(format!(":1:{path}"))),
        after: Some(State::File(path.to_owned())),
    }
}

/// What is different in a changed file since the last commit, whether that is staged or not.
#[must_use]
pub fn since_last(change: &Change, is_gone: bool) -> Comparison {
    let path = &change.path;
    let from = change.from.as_ref().unwrap_or(path);
    if change.group == Group::Conflict {
        return of_change(change);
    }
    // One that was staged as new isn't in the last commit either. When it is gone, what was staged is still there.
    if change.kind == NEW {
        return if is_gone {
            of_change(change)
        } else {
            of_change(&Change::new_at(path))
        };
    }
    // Git can't compare a file that isn't there with what it has by a name.
    if is_gone {
        return Comparison {
            path: path.clone(),
            asks: asks(&["diff", "HEAD"], &[from]),
            before: Some(State::Kept(format!("HEAD:{from}"))),
            after: None,
        };
    }
    since_commit("HEAD", from, path)
}

/// What is different in a file from one commit to another. Without a commit `before`, all that is there is new.
#[must_use]
pub fn between_commits(before: Option<&str>, after: &str, file: &Changed) -> Comparison {
    let (path, from) = (&*file.path, file.from.as_deref());
    let paths = both(from, path);
    Comparison {
        path: path.to_owned(),
        asks: match before {
            Some(before) => asks(&["diff", "-M", before, after], &paths),
            None => asks(&["show", "--format=", after], &paths),
        },
        before: before
            .filter(|_| file.kind != NEW)
            .map(|before| State::Kept(format!("{before}:{}", from.unwrap_or(path)))),
        after: (file.kind != DELETED).then(|| State::Kept(format!("{after}:{path}"))),
    }
}

/// What is different in the file at `path` since a commit, in which it had the path `then`.
#[must_use]
pub fn since_commit(commit: &str, then: &str, path: &str) -> Comparison {
    let kept = format!("{commit}:{then}");
    Comparison {
        path: path.to_owned(),
        asks: asks(&["diff", &kept], &[path]),
        before: Some(State::Kept(kept)),
        after: Some(State::File(path.to_owned())),
    }
}

/// What Git says is different, line by line and up to about so many bytes. It begins with the names of the files.
pub async fn read_differences(repository: &Repository, asks: &[String], most: Option<usize>) -> Came<Vec<String>> {
    let (command, rest) = asks.split_at(asks.len().min(1));
    let plain = ["--no-color", "--no-ext-diff", "--submodule=short"];
    let asked = crate::git::ask(&repository.root, command).and(plain).and(rest);
    // The code is 1 when a file is compared with nothing.
    lines_of(asked.codes(&[0, 1]), Some(most.unwrap_or(MOST_BYTES))).await
}

/// Shows what is different, for a page.
pub async fn show_differences(repository: &Repository, comparison: &Comparison) -> Done<Block> {
    let Comparison {
        path,
        asks,
        before,
        after,
    } = comparison;
    let lines = read_differences(repository, asks, None).await?;
    let pictures = if is_picture(path) {
        pictures_of(repository, comparison).await?
    } else {
        None
    };
    if let Some(start) = lines.iter().position(|line| line.starts_with("@@")) {
        let changed = lines.get(start..).unwrap_or_default();
        let note = || ui::note(say!("Only the ends of lines are different: spaces, or line breaks"));
        return Ok(vec![
            pictures.into(),
            have_other_ends(changed).then(note).into(),
            ui::code(&changed.join("\n"), "diff"),
        ]
        .into());
    }
    if lines.iter().any(|line| line.starts_with("Binary files ")) {
        return Ok(pictures.unwrap_or_else(|| ui::note(say!("It isn't a text that Git can read line by line"))));
    }
    // Of a file in conflict, Git leaves out what is as on one of the sides.
    Ok(ui::note(match (before, after) {
        (None, None) => say!("All that is in it comes from one side or the other"),
        (Some(_), _) => say!("No line in it is different"),
        (None, Some(_)) => say!("It is empty"),
    }))
}

/// Whether each run of old lines is followed by new ones that look the same.
fn have_other_ends(changed: &[String]) -> bool {
    let mut runs = changed
        .split(|line| !line.starts_with(['-', '+', '\\']))
        .filter(|run| !run.is_empty());
    runs.all(|run| {
        let side = |sign: char| -> Vec<&str> {
            let lines = run.iter().filter_map(|line| line.strip_prefix(sign));
            lines.map(|line| line.trim_end_matches(is_space)).collect()
        };
        // An empty line that is gone is only a line break, too.
        !side('-').is_empty() && side('-').join("\n") == side('+').join("\n")
    })
}

/// The picture before and after, or the one that there is.
async fn pictures_of(repository: &Repository, comparison: &Comparison) -> Done<Option<Block>> {
    let Comparison {
        path, before, after, ..
    } = comparison;
    let (was, is) = run::both(read(repository, before.as_ref()), read(repository, after.as_ref())).await;
    let (was, is) = match (was, is) {
        // The page can show more than what the person chose, and there the plugin may not look.
        (Err(Fault::Refused(_)), _) | (_, Err(Fault::Refused(_))) => return Ok(None),
        (was, is) => (was?, is?),
    };
    Ok(match (was, is) {
        (Some(was), Some(is)) => Some(ui::compare(was, is, say!("“{path}” before and after", path = path))),
        (was, is) => was.or(is).map(|only| ui::picture(only, path).into()),
    })
}

async fn read(repository: &Repository, state: Option<&State>) -> Done<Option<Picture>> {
    match state {
        None => Ok(None),
        Some(State::File(path)) => Ok(item_at(&on_disk(repository, path)).await?.map(|item| item.picture())),
        Some(State::Kept(kept)) => {
            let ran = git(&repository.root, ["cat-file", "--filters", kept]).run().await?;
            // A file with nothing in it is no picture, and Glint takes no page with one.
            Ok((!ran.bytes.is_empty()).then(|| Picture::of_bytes(ran.bytes)))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_ends_of_lines_can_be_different() {
        let lines = |text: &str| -> Vec<String> { text.lines().map(str::to_owned).collect() };
        assert!(have_other_ends(&lines(
            "@@ -1,2 +1,2 @@\n-a \n-b\n+a\n+b\n c\n-d\n\\ No newline at end of file\n+d"
        )));
        assert!(have_other_ends(&lines("@@ -1,2 +1 @@\n a\n-")));
        assert!(!have_other_ends(&lines("@@ -1 +1 @@\n-a\n+b")));
        assert!(!have_other_ends(&lines("@@ -1 +1,2 @@\n a\n+b")));
        assert!(!have_other_ends(&lines("@@ -1,2 +1 @@\n-a\n-b\n+a")));
    }

    #[test]
    fn a_comparison_asks_for_what_the_change_is_about() {
        let change = |group: Group, kind: &'static str, from: Option<&str>| Change {
            group,
            kind,
            from: from.map(str::to_owned),
            ..Change::new_at("b.png")
        };
        let staged = of_change(&change(Group::Staged, "renamed", Some("a.png")));
        assert_eq!(staged.asks.join(" "), "diff --cached -M -- a.png b.png");
        assert_eq!(staged.before, Some(State::Kept("HEAD:a.png".into())));
        assert_eq!(staged.after, Some(State::Kept(":b.png".into())));
        let conflict = of_change(&change(Group::Conflict, "deleted here, changed there", None));
        assert_eq!(conflict.asks.join(" "), "diff --base -- b.png");
        let both = of_change(&change(Group::Conflict, "changed on both sides", None));
        assert_eq!(
            (both.asks.join(" "), both.before, both.after),
            ("diff -M -- b.png".into(), None, None)
        );
        let gone = since_last(&change(Group::Changed, "deleted", None), true);
        assert_eq!((gone.asks.join(" "), gone.after), ("diff HEAD -- b.png".into(), None));
        assert!(is_picture("a/b.JPeG") && !is_picture("png") && !is_picture("a.jpe"));
    }
}
