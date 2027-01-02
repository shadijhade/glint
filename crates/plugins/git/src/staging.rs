//! Makes a commit of exactly the changes that the person ticked, and leaves alone whatever else is staged.

use crate::git::{Came, ask, ask_about, git};
use crate::index::{add, empty_second, entries_of, hold, is_staged, make_second, paths_of, reset};
use crate::repository::Repository;
use crate::status::{Change, Group, Status};
use crate::under_way::Work;
use std::collections::HashSet;
use std::rc::Rc;

/// What is written about a commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Draft {
    /// All of it.
    pub message: String,
    /// Whether it takes the place of the last commit.
    pub is_amended: bool,
}

/// Commits the `ticked` changes. When Git or a hook refuses, this gives what they said, and all is as it was before.
///
/// A commit gets what is in Git's index, and there the person may have staged something else, or only a part of a file. So
/// this fills a second index with the last commit and what is ticked, and has Git take that one.
pub async fn commit_ticked(
    repository: &Repository,
    status: &Status,
    ticked: &[Rc<Change>],
    draft: &Draft,
) -> Came<Option<String>> {
    let root = &*repository.root;
    let args = [
        "-c",
        "i18n.commitEncoding=UTF-8",
        "commit",
        "--file=-",
        "--cleanup=whitespace",
    ];
    let commit = git(root, args)
        .and(draft.is_amended.then_some("--amend"))
        .reads(&*draft.message);
    let is_in_index = |change: &&Rc<Change>| is_staged(change) || change.group == Group::Conflict;
    let in_index = status.changes.iter().filter(is_in_index).count();
    if ticked.len() == in_index && ticked.iter().all(|change| is_staged(change)) {
        return commit.attempt().await;
    }

    let second = make_second(root, status, ticked).await?;
    add(root, ticked, Some(&second.path)).await?;
    // Were it done after the commit, whoever stops this in between would have the old files staged.
    add(root, ticked, None).await?;
    let refusal = commit.index(Some(&second.path)).attempt().await?;
    if refusal.is_some() {
        // What a conflict had there can't be put back, and it is resolved anyway.
        let changed = ticked
            .iter()
            .filter(|change| matches!(change.group, Group::Changed | Group::New));
        hold(root, &entries_of(changed, &second), None).await?;
    } else {
        take_over(root, status, ticked).await?;
    }
    empty_second(root, &second).await?;
    Ok(refusal)
}

/// Has the index hold what a new commit has, as a hook can have put more into that. What wasn't ticked stays staged.
async fn take_over(root: &str, status: &Status, ticked: &[Rc<Change>]) -> Came {
    let asked = ask(root, ["diff-tree", "-r", "-z", "--name-only"]);
    let asked = match &status.commit {
        Some(commit) => asked.and([commit, "HEAD"]),
        None => asked.and(["--root", "--no-commit-id", "HEAD"]),
    };
    let committed = asked.words().await?;
    let taken: HashSet<&str> = ticked.iter().flat_map(|change| paths_of(change)).collect();
    let staged = status.changes.iter().filter(|change| is_staged(change));
    let staged = staged.flat_map(|change| paths_of(change));
    let left: HashSet<&str> = staged.filter(|path| !taken.contains(path)).collect();
    let paths: Vec<String> = committed
        .into_iter()
        .filter(|path| !path.is_empty() && !left.contains(&**path))
        .collect();
    reset(root, &paths, None).await
}

/// Goes on with what is under way, now that the `ticked` conflicts are resolved. It gives what Git said when it can't.
pub async fn go_on(repository: &Repository, work: Work, ticked: &[Rc<Change>]) -> Came<Option<String>> {
    let root = &*repository.root;
    add(root, ticked, None).await?;
    git(root, [work.name(), "--continue"]).attempt().await
}

/// Those of the files that still have the lines with which Git marks a conflict.
pub async fn with_marks(repository: &Repository, paths: &[String]) -> Came<Vec<String>> {
    let asked = ask(&repository.root, ["grep", "-l", "-z", "-e", "^<<<<<<< "]);
    ask_about(asked.codes(&[0, 1]), paths).await
}
