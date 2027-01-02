//! Marks what has changed in a folder that somebody opened, and says above it which branch that is.

use crate::git::{Came, Trouble, ask};
use crate::log::short;
use crate::repository::name_of;
use crate::status::{Change, Group, RENAMED, STATUS, Status, read_status};
use crate::under_way::{Work, work_in};
use glint_plugin::fault::{Done, Fault};
use glint_plugin::files::Item;
use glint_plugin::serve::Mark;
use glint_plugin::words::{Value, said, say};
use glint_plugin::{format, run, say, sentence};
use std::collections::HashMap;
use std::rc::Rc;

/// The groups of changes, from the one that matters most, with how a folder says how many of each are in it.
const GROUPS: [(Group, &str, &str); 4] = [
    (Group::Conflict, "bad", sentence!("{n} in conflict")),
    (Group::Changed, "warn", sentence!("{n} changed")),
    (Group::Staged, "info", sentence!("{n} staged")),
    (Group::New, "good", sentence!("{n} new")),
];

/// What stands beside the files of a `folder`, by their names.
pub async fn marks(folder: Item) -> Done<Vec<(String, Mark)>> {
    match look(&folder.path).await {
        Ok(found) => Ok(marks_of(&found)),
        // It is in no repository, or in one that Git doesn't trust.
        Err(Trouble::Ended(_)) => Ok(Vec::new()),
        Err(Trouble::Fault(fault)) => Err(fault),
    }
}

struct Found {
    status: Status,
    /// The path of the folder in the repository, with a `/` at its end. That of the repository's own is empty.
    prefix: String,
    work: Option<Work>,
}

async fn look(folder: &str) -> Came<Found> {
    let (prefix, guard) = run::both(ask(folder, ["rev-parse", "--show-prefix"]).text(), guarded(folder)).await;
    let (prefix, guard) = (prefix?, guard?);
    let asked = ask(folder, guard)
        .and(STATUS)
        .and(["--untracked-files=normal", "--", "."]);
    let status = read_status(&asked.env("GIT_NO_LAZY_FETCH", "1").text().await?);
    // Each question takes Git a moment, so this one is left out where nothing points to it.
    let points = |change: &Rc<Change>| matches!(change.group, Group::Conflict | Group::Staged);
    let is_likely = status.branch.is_none() || status.changes.iter().any(points);
    Ok(Found {
        work: if is_likely {
            work_in(folder, &status).await?
        } else {
            None
        },
        prefix: prefix.trim_end().to_owned(),
        status,
    })
}

/// Arguments with which Git runs no program that the repository names in its own settings: whoever opens a folder that
/// came out of an archive hasn't asked for that.
async fn guarded(folder: &str) -> Came<Vec<String>> {
    let programs = "^filter\\..*\\.(clean|process)$";
    let args = [
        "config",
        "-z",
        "--includes",
        "--show-scope",
        "--name-only",
        "--get-regexp",
        programs,
    ];
    // The code is 1 where there are none.
    let words = ask(folder, args).codes(&[0, 1]).words().await?;
    let mut filters: Vec<&str> = Vec::new();
    for pair in words.windows(2) {
        let [scope, key] = pair else { continue };
        let filter = key.rsplit_once('.').map_or("", |(filter, _)| filter);
        if matches!(&**scope, "local" | "worktree") && !filters.contains(&filter) {
            filters.push(filter);
        }
    }
    // Such a name can't be told from its value.
    if filters.iter().any(|filter| filter.contains('=')) {
        return Err(Fault::broken(format!("Nothing turns off {}", filters.join(", "))).into());
    }
    let off = |filter: &&str| {
        [
            format!("{filter}.clean="),
            format!("{filter}.process="),
            format!("{filter}.required=false"),
        ]
    };
    let settings = ["core.fsmonitor=false".to_owned()]
        .into_iter()
        .chain(filters.iter().flat_map(off));
    Ok(settings.flat_map(|setting| ["-c".to_owned(), setting]).collect())
}

/// The changes of a file.
struct File<'a> {
    path: &'a str,
    changes: Vec<&'a Change>,
}

impl File<'_> {
    /// The change that matters most.
    fn strongest(&self) -> Option<&Change> {
        let rank = |change: &&&Change| GROUPS.iter().position(|(group, ..)| *group == change.group);
        self.changes.iter().min_by_key(rank).copied()
    }
}

fn marks_of(Found { status, prefix, work }: &Found) -> Vec<(String, Mark)> {
    // The changes by the names in this folder, and in each by the file's path.
    let mut names: Vec<(&str, Vec<File<'_>>)> = Vec::new();
    let (mut places, mut of_paths): (HashMap<&str, usize>, HashMap<&str, usize>) = (HashMap::new(), HashMap::new());
    let is_new = status.changes.iter().any(|change| prefix.starts_with(&change.path));
    for change in status.changes.iter().filter(|_| !is_new) {
        let inside = change.path.get(prefix.len()..).unwrap_or_default();
        let name = inside.split('/').next().unwrap_or_default();
        let place = *places.entry(name).or_insert_with(|| {
            names.push((name, Vec::new()));
            names.len() - 1
        });
        let Some((_, files)) = names.get_mut(place) else {
            continue;
        };
        let place = *of_paths.entry(&change.path).or_insert(files.len());
        match files.get_mut(place) {
            Some(file) => file.changes.push(change),
            None => files.push(File {
                path: &change.path,
                changes: vec![change],
            }),
        }
    }
    let mut marks: Vec<(String, Mark)> = Vec::with_capacity(names.len() + 1);
    for (name, files) in &names {
        let file_at = |end: &str| {
            let is_at =
                |file: &&File<'_>| file.path.get(prefix.len()..).and_then(|path| path.strip_prefix(name)) == Some(end);
            files.iter().find(is_at)
        };
        let own = file_at("").or_else(|| file_at("/"));
        let mark = own.map_or_else(|| mark_of_folder(files), mark_of_file);
        marks.push(((*name).to_owned(), mark));
    }
    let all: Vec<&File<'_>> = names.iter().flat_map(|(_, files)| files).collect();
    marks.push((".".into(), mark_above(status, &all, is_new, *work)));
    marks
}

fn mark_of_file(file: &File<'_>) -> Mark {
    let Some(first) = file.strongest() else {
        return Mark::default();
    };
    let is_staged = file.changes.iter().any(|change| change.group == Group::Staged);
    match first.group {
        Group::Conflict => Mark::new(say!("conflict"))
            .tone("bad")
            .tip(say!("In conflict: {kind}", kind = say(first.kind))),
        Group::New => Mark::new(say!("new")).tone("good").tip(say!("No commit has it yet")),
        Group::Changed => Mark::new(say!("changed")).tone("warn").tip(if is_staged {
            say!("Staged in part. The rest has changed since")
        } else {
            say!("Changed since the last commit")
        }),
        Group::Staged => match &first.from {
            Some(from) if first.kind == RENAMED => Mark::new(say!("renamed"))
                .tone("info")
                .tip(say!("Staged. It was called “{name}”", name = name_of(from))),
            _ => Mark::new(say!("staged"))
                .tone("info")
                .tip(say!("Goes into the next commit")),
        },
    }
}

/// How many files have changed below a folder.
fn mark_of_folder(files: &[File<'_>]) -> Mark {
    let counted = counts(&files.iter().collect::<Vec<_>>());
    let tips: Vec<String> = counted.iter().map(|(text, _)| text.clone()).collect();
    let mark = Mark::new(format::number(glint_plugin::js::number(&files.len().to_string()), 0)).tip(tips.join("\n"));
    match counted.first() {
        Some((_, tone)) => mark.tone(tone),
        None => mark,
    }
}

/// What is known of the folder itself.
fn mark_above(status: &Status, files: &[&File<'_>], is_new: bool, work: Option<Work>) -> Mark {
    let Status {
        branch,
        commit,
        upstream,
        ahead,
        behind,
        ..
    } = status;
    let (ahead, behind) = (*ahead, *behind);
    let name = branch
        .as_deref()
        .unwrap_or_else(|| short(commit.as_deref().unwrap_or_default()));
    let mut text = work.map_or_else(|| name.to_owned(), |work| say_working(work, name));
    let mut tips: Vec<String> = Vec::new();
    for (count, arrow) in [(ahead, '↑'), (behind, '↓')] {
        if count > 0 {
            text = format!("{text} {arrow}{count}");
        }
    }
    if branch.is_none() {
        tips.push(say!("No branch is checked out"));
    }
    if commit.is_none() {
        tips.push(say!("There is no commit yet"));
    }
    if is_new {
        tips.push(say!("This folder is new: no commit has it yet"));
    }
    if ahead > 0 {
        tips.push(say!("{n} commits to push", n = ahead));
    }
    if behind > 0 {
        tips.push(say!("{n} commits to pull", n = behind));
    }
    match upstream {
        Some(upstream) if ahead == 0 && behind == 0 => {
            tips.push(say!("As “{branch}” was at the last fetch", branch = upstream));
        }
        None if branch.is_some() && commit.is_some() => tips.push(say!("This branch follows none on a server")),
        _ => {}
    }
    tips.extend(counts(files).into_iter().map(|(text, _)| text));
    let mark = Mark::new(text).tip(tips.join("\n"));
    if work.is_some() { mark.tone("warn") } else { mark }
}

/// How the mark above the files says that something is under way.
fn say_working(work: Work, branch: &str) -> String {
    match work {
        Work::Rebase => say!("{branch}, rebasing", branch = branch),
        Work::Merge => say!("{branch}, merging", branch = branch),
        Work::CherryPick => say!("{branch}, cherry-picking", branch = branch),
        Work::Revert => say!("{branch}, reverting", branch = branch),
        Work::Bisect => say!("{branch}, bisecting", branch = branch),
    }
}

/// How many of the `files` are in each group. One that is staged in part counts as changed.
fn counts(files: &[&File<'_>]) -> Vec<(String, &'static str)> {
    let each = GROUPS.iter().filter_map(|(group, tone, count)| {
        let is_in = |file: &&File<'_>| file.strongest().is_some_and(|change| change.group == *group);
        let n = files.iter().copied().filter(is_in).count();
        (n > 0).then(|| (said(count, &[("n", Value::from(n))]), *tone))
    });
    each.collect()
}
