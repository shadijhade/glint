//! Git's index, which holds what goes into the next commit. There can be a second one, for a command that is to see only
//! some of what is staged.

use crate::git::{Came, FROM_INPUT, ask, ask_about, git};
use crate::status::{Change, Entry, Group, RENAMED, Status};
use std::collections::HashSet;
use std::rc::Rc;

/// A second index.
#[derive(Debug, Clone)]
pub struct Second {
    /// Where it is, for a command that is to work with it.
    pub path: String,
    /// What stands for a file that an index hasn't.
    none: Entry,
}

/// Makes a second index of the last commit and what is staged of the `changes`.
pub async fn make_second(root: &str, status: &Status, changes: &[Rc<Change>]) -> Came<Second> {
    let second = second_of(root, status.commit.as_ref().map(|_| "HEAD")).await?;
    let staged = changes.iter().filter(|change| is_staged(change));
    hold(root, &entries_of(staged, &second), Some(&second.path)).await?;
    Ok(second)
}

/// Makes a second index of all that a commit has. Without one it is empty.
pub async fn second_of(root: &str, commit: Option<&str>) -> Came<Second> {
    let asked = ask(root, ["rev-parse", "--git-path", "glint-index", "--show-object-format"]);
    let about = asked.text().await?;
    let mut lines = about.split('\n');
    let (path, hashes) = (lines.next().unwrap_or_default(), lines.next().unwrap_or_default());
    let reads = ask(root, ["read-tree", &format!("--index-output={path}")]);
    let reads = match commit {
        Some(commit) => reads.and(["--reset", "-i", commit]),
        None => reads.and(["--empty"]),
    };
    reads.run().await?;
    Ok(Second {
        path: path.to_owned(),
        none: Entry {
            mode: "0".into(),
            hash: "0".repeat(if hashes == "sha256" { 64 } else { 40 }),
        },
    })
}

/// Leaves next to nothing of it: a plugin can't delete a file.
pub async fn empty_second(root: &str, second: &Second) -> Came {
    ask(root, ["read-tree", "--empty"])
        .index(Some(&second.path))
        .run()
        .await?;
    Ok(())
}

/// Has an index hold these files. What stands for none takes one out.
pub async fn hold(root: &str, files: &[(String, Entry)], index: Option<&str>) -> Came {
    let lines = files
        .iter()
        .map(|(path, Entry { mode, hash })| format!("{mode} {hash} 0\t{path}\0"));
    let asked = ask(root, ["update-index", "-z", "--index-info"]);
    asked.reads(lines.collect::<String>()).index(index).run().await?;
    Ok(())
}

/// The files of the changes as the index has them.
#[must_use]
pub fn entries_of<'a>(changes: impl Iterator<Item = &'a Rc<Change>>, second: &Second) -> Vec<(String, Entry)> {
    let entries = changes.flat_map(|change| {
        let own = change.entry.as_ref().unwrap_or(&second.none);
        paths_of(change).into_iter().map(move |path| {
            let entry = if change.from.as_deref() == Some(path) {
                &second.none
            } else {
                own
            };
            (path.to_owned(), entry.clone())
        })
    });
    entries.collect()
}

/// Has Git stage files as they are in the folder now. The code says whether it has taken all of them.
async fn stage(root: &str, paths: &[&str], codes: &[i64], options: &[&str], index: Option<&str>) -> Came<i64> {
    // Without a path, Git would take all files.
    if paths.is_empty() {
        return Ok(0);
    }
    let asked = git(root, ["--literal-pathspecs", "add", "-A"])
        .and(options)
        .and(FROM_INPUT);
    Ok(asked
        .reads(paths.join("\0"))
        .index(index)
        .codes(codes)
        .run()
        .await?
        .code)
}

/// Stages those of the changes that aren't staged yet, with the files as they are in the folder now.
pub async fn add(root: &str, changes: &[Rc<Change>], index: Option<&str>) -> Came {
    let unstaged: Vec<&Rc<Change>> = changes.iter().filter(|change| !is_staged(change)).collect();
    let paths: Vec<&str> = unstaged.iter().flat_map(|change| paths_of(change)).collect();
    // Git says no to a file in a folder that it ignores, even when it keeps that file.
    if stage(root, &paths, &[0, 1], &[], index).await? != 1 {
        return Ok(());
    }
    // What is gone from the folder is staged by now, and Git wouldn't find it again.
    let asked = ask(root, ["ls-files", "-z", "--cached", "--others"]).index(index);
    let paths: Vec<String> = paths.into_iter().map(str::to_owned).collect();
    let left: HashSet<String> = ask_about(asked, &paths).await?.into_iter().collect();
    let some = unstaged.iter().filter(|change| left.contains(&change.path));
    let paths: Vec<&str> = some.flat_map(|change| paths_of(change)).collect();
    stage(root, &paths, &[0], &["--force"], index).await?;
    Ok(())
}

/// Has the index hold these files as they are in the last commit.
pub async fn reset(root: &str, paths: &[String], index: Option<&str>) -> Came {
    if !paths.is_empty() {
        let asked = ask(root, ["reset", "-q"]).and(FROM_INPUT);
        asked.reads(paths.join("\0")).index(index).run().await?;
    }
    Ok(())
}

/// Whether a change goes into the next commit.
#[must_use]
pub fn is_staged(change: &Change) -> bool {
    change.group == Group::Staged
}

/// The paths that a change is about. There are two when a file was renamed, and more in a new folder.
#[must_use]
pub fn paths_of(change: &Change) -> Vec<&str> {
    let before = change.from.as_deref().filter(|_| change.kind == RENAMED);
    before
        .into_iter()
        .chain(change.each_file().map(|path| &**path))
        .collect()
}
