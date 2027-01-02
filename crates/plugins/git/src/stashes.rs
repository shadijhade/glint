//! Puts changes away in Git's stash, and takes them back.

use crate::git::{Came, FROM_INPUT, ask, ask_about, git};
use crate::index::{add, empty_second, hold, make_second, paths_of, reset};
use crate::log::date_of;
use crate::outcome::Outcome;
use crate::repository::{Repository, name_of};
use crate::status::{Change, DELETED, Entry, Group, NEW, OTHER_TYPE, RENAMED, Status, status_of};
use glint_plugin::{run, say};
use std::collections::HashSet;
use std::rc::Rc;

/// Changes that were put away.
#[derive(Debug, Clone, PartialEq)]
pub struct Stash {
    /// The commit that has them.
    pub hash: String,
    /// What the person called it, or the last commit at that time.
    pub name: String,
    /// What Git has as its name: "On main: Half of the parser".
    pub note: String,
    /// When that was, in milliseconds since 1970.
    pub when: f64,
    /// The commit on which the changes were made.
    pub base: String,
    /// A commit of what was staged.
    pub staged: String,
    /// A commit of the new files that weren't staged, if there were any.
    pub added: Option<String>,
}

/// Paths in the order in which they were first named. Git gets them in that one.
#[derive(Debug, Default)]
struct Paths {
    order: Vec<String>,
    known: HashSet<String>,
}

impl Paths {
    fn of(paths: impl IntoIterator<Item = String>) -> Self {
        let mut all = Self::default();
        for path in paths {
            if all.known.insert(path.clone()) {
                all.order.push(path);
            }
        }
        all
    }

    fn has(&self, path: &str) -> bool {
        self.known.contains(path)
    }

    /// Whether a path is in a folder that has the name of one of these files.
    fn has_folder_of(&self, path: &str) -> bool {
        folders_of(path).any(|folder| self.has(folder))
    }
}

/// What happened to files that aren't there any more. To bring them back, Git clears away whatever is in their places,
/// so that has to be in the stash too. Its status doesn't name all of it: not what it ignores, and not what is in a
/// folder that has the name of a file.
const GONE: [&str; 3] = [DELETED, RENAMED, OTHER_TYPE];

/// What was put away, the newest first.
pub async fn stashes_of(repository: &Repository) -> Came<Vec<Stash>> {
    let asked = ask(
        &repository.root,
        ["stash", "list", "-z", "--format=%H%x00%ct%x00%gs%x00%P"],
    );
    let text = asked.text().await?;
    let words: Vec<&str> = text.split_terminator('\0').collect();
    let stashes = words.as_chunks().0.iter().map(|[hash, when, note, parents]| {
        let mut parents = parents.split(' ').map(str::to_owned);
        Stash {
            hash: (*hash).to_owned(),
            name: name_in(note).to_owned(),
            note: (*note).to_owned(),
            when: date_of(when),
            base: parents.next().unwrap_or_default(),
            staged: parents.next().unwrap_or_default(),
            added: parents.next(),
        }
    });
    Ok(stashes.collect())
}

/// The name in "On main: Half of the parser", or in "WIP on main: 0f2e9a0 Half of the parser".
fn name_in(note: &str) -> &str {
    let behind = note.strip_prefix("WIP on ").or_else(|| note.strip_prefix("On "));
    let split = behind
        .and_then(|rest| rest.split_once(':'))
        .filter(|(branch, _)| !branch.is_empty());
    split.and_then(|(_, name)| name.strip_prefix(' ')).unwrap_or(note)
}

/// Puts the `chosen` changes away. Their files are as in the last commit then.
pub async fn put_away(repository: &Repository, status: &Status, chosen: &[Rc<Change>], name: &str) -> Came<Outcome> {
    let root = &*repository.root;
    let note = format!("On {}: {name}", status.branch.as_deref().unwrap_or("(no branch)"));
    let (changes, gone) = all_of(root, status, chosen.to_vec()).await?;
    let all = commit_of(root, status, &changes, &gone, &note).await?;
    if !gone.order.is_empty()
        && let Some(inner) = repository_in(root, &all).await?
    {
        return Ok(Outcome::bad(say!(
            "“{name}” is a repository of its own now, so nothing was put away",
            name = name_of(&inner)
        )));
    }
    ask(root, ["stash", "store", "--message", &note, &all]).run().await?;

    // From here on nothing can be lost. Git takes away a new file only when it is staged. No other is staged for that:
    // one that was staged and is gone from the folder would be in neither then, and for such a name Git refuses all.
    let added: Vec<Rc<Change>> = changes
        .iter()
        .filter(|change| change.group == Group::New)
        .cloned()
        .collect();
    add(root, &added, None).await?;
    // What is in a folder that took the place of a file goes with that folder, and Git doesn't know it any more then.
    // Nor does it know what was staged in a folder that a new file took the place of.
    let news = Paths::of(added.iter().map(|change| change.path.clone()));
    let is_known = |path: &&str| !gone.has_folder_of(path) && (gone.has(path) || !news.has_folder_of(path));
    let paths: Vec<&str> = changes
        .iter()
        .flat_map(|change| paths_of(change))
        .filter(is_known)
        .collect();
    let restore = [
        "--literal-pathspecs",
        "restore",
        "--source=HEAD",
        "--staged",
        "--worktree",
    ];
    let bring = |paths: String| git(root, restore).and(FROM_INPUT).reads(paths).attempt();
    let mut refusal = bring(paths.join("\0")).await?;
    // Where only the letter case of a name was changed, Git takes the file away again after it has brought it back.
    if refusal.is_none() && !gone.order.is_empty() {
        refusal = bring(gone.order.join("\0")).await?;
    }
    Ok(match refusal {
        Some(refusal) => Outcome::bad(say!(
            "“{name}” is put away, but Git couldn't change some of the files. A program may have them open",
            name = name
        ))
        .said(refusal),
        None => Outcome::good(say!(
            "“{name}” is put away, and the files are as in the last commit",
            name = name
        )),
    })
}

/// The `chosen` changes, and with them what has the places of files that come back. The paths are those of these files, as
/// the last commit has them.
async fn all_of(root: &str, status: &Status, chosen: Vec<Rc<Change>>) -> Came<(Vec<Rc<Change>>, Paths)> {
    let mut chosen = chosen;
    loop {
        let is_new =
            |change: &&Rc<Change>| change.group == Group::Staged && (change.kind == NEW || change.from.is_some());
        let news: HashSet<&str> = chosen.iter().filter(is_new).map(|change| &*change.path).collect();
        let left = chosen.iter().filter(|change| GONE.contains(&change.kind));
        let left: Vec<&String> = left
            .map(|change| change.from.as_ref().unwrap_or(&change.path))
            .collect();
        let gone = Paths::of(
            left.iter()
                .filter(|path| !news.contains(path.as_str()))
                .map(|path| (*path).clone()),
        );
        let above: HashSet<&str> = gone.order.iter().flat_map(|path| folders_of(path)).collect();

        // Something else can be staged there, and that can be a file that was moved from a third place.
        let is_in_way = |path: &str| above.contains(path) || gone.has_folder_of(path);
        let of = |change: &Rc<Change>| (change.group, change.path.clone());
        let taken: HashSet<(Group, String)> = chosen.iter().map(of).collect();
        let others = status
            .changes
            .iter()
            .filter(|one| one.group != Group::New && is_in_way(&one.path) && !taken.contains(&of(one)));
        let others: Vec<Rc<Change>> = others.cloned().collect();
        if others.is_empty() {
            // Of a folder in the place of a new file that is gone, the status says nothing.
            let places: Vec<String> = left
                .into_iter()
                .filter(|path| news.contains(path.as_str()))
                .cloned()
                .collect();
            let asked = ask(root, ["ls-files", "-z", "--others", "--exclude-standard"]);
            let inside = ask_about(asked, &places).await?;
            chosen.extend(inside.into_iter().map(|path| Rc::new(Change::new_at(path))));
            return Ok((chosen, gone));
        }
        chosen.extend(others);
    }
}

/// Makes the commit that is a stash of the `changes`, and before it the one of what is staged of them. In the places of
/// the files that are `gone` there can be others.
///
/// “git stash push” would also put away what is staged of other files. So this makes the same commits as that, but from
/// a second index, which has nothing else in it.
async fn commit_of(root: &str, status: &Status, changes: &[Rc<Change>], gone: &Paths, note: &str) -> Came<String> {
    let second = make_second(root, status, changes).await?;
    let index = Some(&*second.path);
    let commit = async |message: &str, parents: &[&str]| -> Came<String> {
        let tree = ask(root, ["write-tree"]).index(index).text().await?;
        let after = parents.iter().flat_map(|parent| ["-p", parent]);
        let asked = ask(root, ["commit-tree"]).and(after).and(["-F", "-", tree.trim()]);
        Ok(asked.reads(message).text().await?.trim().to_owned())
    };
    let staged = commit(&format!("index {note}"), &["HEAD"]).await?;
    add(root, changes, index).await?;
    if !gone.order.is_empty() {
        // With these as in the last commit, Git takes along whatever has their places. Without --force, it says nothing
        // of a folder there that it ignores.
        reset(root, &gone.order, index).await?;
        let above = Paths::of(gone.order.iter().flat_map(|path| folders_of(path)).map(str::to_owned));
        let killed = ask(root, ["ls-files", "-z", "--killed"]).index(index);
        let files = ask_about(killed, &above.order).await?;
        let files = files.iter().filter(|path| above.has(path));
        let paths: Vec<&str> = gone.order.iter().chain(files).map(|path| &**path).collect();
        let asked = ask(root, ["add", "-A", "--force"]).and(FROM_INPUT);
        asked.reads(paths.join("\0")).index(index).run().await?;
    }
    let all = commit(note, &["HEAD", &staged]).await?;
    empty_second(root, &second).await?;
    Ok(all)
}

/// The folders that a path is in, as "a" and "a/b" of "a/b/c.txt".
fn folders_of(path: &str) -> impl Iterator<Item = &str> {
    path.match_indices('/').filter_map(|(at, _)| path.get(..at))
}

/// Another repository in the place of a file. The commit `all` has only its name, so what is in it would be lost.
async fn repository_in(root: &str, all: &str) -> Came<Option<String>> {
    let asked = ask(root, ["diff-tree", "-r", "-z", "--raw", "--no-renames", "HEAD", all]);
    let words = asked.words().await?;
    // ":100644 160000 3f2a1c… 8d1e2b… T", and then the path.
    let found = words.as_chunks().0.iter().find_map(|[about, path]| {
        let mut modes = about.strip_prefix(':')?.split(' ');
        (modes.next()? != SUBMODULE && modes.next()? == SUBMODULE).then(|| path.clone())
    });
    Ok(found)
}

/// What Git's index has as the mode of another repository in this one.
pub const SUBMODULE: &str = "160000";

/// Puts the changes of a stash into the folder again. The stash stays, so nothing is lost when this doesn't fit any more.
pub async fn take_back(repository: &Repository, stash: &Stash) -> Came<Outcome> {
    let root = &*repository.root;
    let Stash {
        hash,
        name,
        base,
        staged,
        ..
    } = stash;
    if let Some(in_way) = changed_here(root, stash).await? {
        return Ok(Outcome::bad(say!(
            "“{name}” has changes now that no commit has. Commit them or put them away first",
            name = name_of(&in_way)
        )));
    }
    let differs = ask(
        root,
        ["diff-index", "--cached", "--name-only", "--no-renames", "-z", base],
    );
    let differs = differs.words().await?;
    // Where a whole folder was moved, Git would also move what somebody else has staged in it since.
    let apply = git(root, ["-c", "merge.directoryRenames=false", "stash", "apply", hash]);
    if let Some(refusal) = apply.attempt().await? {
        return Ok(Outcome::bad(say!(
            "It doesn't fit in all places any more. “Commit…” shows what is in conflict now. The stash is still there"
        ))
        .said(refusal));
    }
    // Git doesn't stage what was staged, and stages new files. All that is as it was then where nothing else has come since.
    let others = Paths::of(differs);
    let above: HashSet<&str> = others.order.iter().flat_map(|path| folders_of(path)).collect();
    let is_other = |path: &str| others.has(path) || above.contains(path) || others.has_folder_of(path);
    let (since, before) = run::both(entries_between(root, hash, staged), entries_between(root, base, staged)).await;
    let (since, before) = (since?, before?);
    let entries = since.into_iter().chain(before).filter(|(path, _)| !is_other(path));
    hold(root, &entries.collect::<Vec<_>>(), None).await?;
    Ok(Outcome::good(say!(
        "“{name}” is back in the folder. The stash is there until you drop it",
        name = name
    )))
}

/// A file that a stash would change, in the folder or in the index, and that has changed here too. Git does all the rest
/// before it says no to such a file.
async fn changed_here(root: &str, stash: &Stash) -> Came<Option<String>> {
    let Stash {
        hash,
        base,
        staged,
        added,
        ..
    } = stash;
    let names = ["-r", "-z", "--name-only"];
    let between = |before: &str, after: &str| {
        let asked = ask(root, ["diff-tree"]).and(names);
        asked.and(["--no-renames", before, after]).text()
    };
    let news = async {
        match added {
            Some(added) => ask(root, ["ls-tree"]).and(names).and([added]).text().await,
            None => Ok(String::new()),
        }
    };
    let (changed, (in_index, news)) = run::both(between(base, hash), run::both(between(base, staged), news)).await;
    let (changed, in_index, news) = (changed?, in_index?, news?);
    let paths = || {
        [&changed, &in_index, &news]
            .into_iter()
            .flat_map(|names| names.split_terminator('\0'))
    };
    let tops = Paths::of(paths().map(|path| path.split('/').next().unwrap_or_default().to_owned()));
    // These are also the files that Git ignores, which it would write over.
    let unknown = ask_about(ask(root, ["ls-files", "-z", "--others"]), &tops.order);
    let (status, unknown) = run::both(status_of(root), unknown).await;
    let (status, unknown) = (status?, unknown?);
    let own = status
        .changes
        .iter()
        .flat_map(|change| paths_of(change))
        .map(str::to_owned);
    let here = Paths::of(unknown.into_iter().chain(own));
    // It also clears away a folder that has the name of a file by now, and a file that has the name of a folder.
    let written = [&changed, &news]
        .into_iter()
        .flat_map(|names| names.split_terminator('\0'));
    let written = Paths::of(written.map(str::to_owned));
    let above: HashSet<&str> = written.order.iter().flat_map(|path| folders_of(path)).collect();
    let is_in_way = |path: &&str| above.contains(path) || written.has_folder_of(path);
    let found = paths().find(|path| here.has(path));
    let found = found.or_else(|| here.order.iter().map(|path| &**path).find(is_in_way));
    // Git says "lib/" of a repository in this one.
    Ok(found.map(|path| path.strip_suffix('/').unwrap_or(path).to_owned()))
}

/// The files that are different in the commit `after`, as they are there.
async fn entries_between(root: &str, before: &str, after: &str) -> Came<Vec<(String, Entry)>> {
    let asked = ask(root, ["diff-tree", "-r", "-z", "--raw", "--no-renames", before, after]);
    let words = asked.words().await?;
    let entries = words.as_chunks().0.iter().filter_map(|[about, path]| {
        // ":100644 100644 3f2a1c… 8d1e2b… M", and then the path.
        let mut about = about.split(' ').skip(1);
        let (mode, hash) = (about.next()?.to_owned(), about.nth(1)?.to_owned());
        Some((path.clone(), Entry { mode, hash }))
    });
    Ok(entries.collect())
}

/// Takes a stash out of Git's list. Git keeps what is in it for some weeks, so that it can be brought back.
pub async fn drop_stash(repository: &Repository, stash: &Stash) -> Came<Outcome> {
    let stashes = stashes_of(repository).await?;
    if let Some(place) = stashes.iter().position(|other| other.hash == stash.hash) {
        let asked = git(&repository.root, ["stash", "drop", &format!("stash@{{{place}}}")]);
        if let Some(refusal) = asked.attempt().await? {
            return Ok(Outcome::bad(say!("The stash is still there")).said(refusal));
        }
    }
    Ok(Outcome::good(say!("“{name}” is dropped", name = &stash.name)))
}

/// Puts a stash that was dropped into the list again.
pub async fn bring_back(repository: &Repository, stash: &Stash) -> Came<Outcome> {
    let args = ["stash", "store", "--message", &stash.note, &stash.hash];
    ask(&repository.root, args).run().await?;
    Ok(Outcome::good(say!("“{name}” is there again", name = &stash.name)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stash_is_called_what_the_person_called_it() {
        for (note, name) in [
            ("On main: Half of the parser", "Half of the parser"),
            ("On main: a: b", "a: b"),
            ("WIP on idea/one: 0f2e9a0 Title", "0f2e9a0 Title"),
            ("On (no branch): x", "x"),
            ("On main:x", "On main:x"),
            ("On : x", "On : x"),
            ("Something else: x", "Something else: x"),
        ] {
            assert_eq!(name_in(note), name);
        }
    }

    #[test]
    fn paths_know_the_folders_that_they_are_in() {
        assert_eq!(folders_of("a/b/c.txt").collect::<Vec<_>>(), ["a", "a/b"]);
        assert_eq!(folders_of("c.txt").count(), 0);
        let paths = Paths::of(["b".to_owned(), "a/b".to_owned(), "b".to_owned()]);
        assert_eq!(paths.order, ["b", "a/b"]);
        assert!(paths.has_folder_of("b/c") && paths.has_folder_of("a/b/c/d"));
        assert!(!paths.has_folder_of("b") && !paths.has_folder_of("a/c"));
    }
}
