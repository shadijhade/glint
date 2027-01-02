//! The branches of a repository, what is done with them, and what goes between them and a server.

use crate::git::{Came, ask, attempt_aloud, git};
use crate::log::{date_of, short};
use crate::outcome::Outcome;
use crate::repository::Repository;
use crate::status::{Status, status_of};
use glint_plugin::serve::Stay;
use glint_plugin::{run, say};
use std::collections::HashSet;

/// A branch.
#[derive(Debug, Clone, PartialEq)]
pub struct Branch {
    /// "main", or "origin/main" for one that is on a server.
    pub name: String,
    /// The whole name, which nothing else has: "refs/heads/main". A tag can be called "main" too.
    pub path: String,
    /// Whether it is on this PC. Else it is only on the server, or was at the last fetch.
    pub is_here: bool,
    /// Whether it is the one that is checked out in this folder.
    pub is_current: bool,
    /// Whether the current branch has all its commits too.
    pub is_merged: bool,
    /// The branch on the server that it follows, if it follows one.
    pub upstream: Option<Upstream>,
    /// Its last commit.
    pub hash: String,
    /// The first line that was written about that.
    pub title: String,
    /// Who made it.
    pub who: String,
    /// When, in milliseconds since 1970.
    pub when: f64,
}

/// A branch on a server that one here follows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Upstream {
    /// "origin/main".
    pub name: String,
    /// Whether it isn't there any more.
    pub is_gone: bool,
    /// How many commits the server hasn't yet.
    pub ahead: u64,
    /// How many are only there.
    pub behind: u64,
}

/// Where Git has the branches that are here.
const HERE: &str = "refs/heads/";

/// What Git says of each branch.
const FIELDS: [&str; 10] = [
    "%(refname)",
    "%(refname:short)",
    "%(HEAD)",
    "%(symref)",
    "%(upstream:short)",
    "%(upstream:track,nobracket)",
    "%(objectname)",
    "%(contents:subject)",
    "%(authorname)",
    "%(authordate:unix)",
];

/// The branches that are here, and after them those that are only on a server. The newest are first.
pub async fn branches_of(repository: &Repository, has_commit: bool) -> Came<Vec<Branch>> {
    let list = ask(&repository.root, ["for-each-ref", "--sort=-authordate"]);
    let format = format!("--format={}", FIELDS.join("%00"));
    let all = list.clone().and([&*format, "refs/heads", "refs/remotes"]);
    let merged = list.and(["--format=%(refname:short)", "--merged=HEAD", "refs/heads"]);
    let merged = async {
        if has_commit {
            merged.text().await
        } else {
            Ok(String::new())
        }
    };
    let (all, merged) = run::both(all.text(), merged).await;
    let (all, merged) = (all?, merged?);
    let is_merged: HashSet<&str> = merged.split('\n').collect();
    let branches = all.split('\n').filter_map(|line| read_branch(line, &is_merged));
    let (mut here, there): (Vec<Branch>, Vec<Branch>) = branches.partition(|branch| branch.is_here);
    let followed: HashSet<&str> = here
        .iter()
        .filter_map(|branch| branch.upstream.as_ref())
        .map(|upstream| &*upstream.name)
        .collect();
    let others: Vec<Branch> = there
        .into_iter()
        .filter(|branch| !followed.contains(&*branch.name))
        .collect();
    here.extend(others);
    Ok(here)
}

fn read_branch(line: &str, is_merged: &HashSet<&str>) -> Option<Branch> {
    let mut words = line.split('\0');
    let mut word = || words.next().unwrap_or_default();
    let (path, name, head, leads_to, upstream, track) = (word(), word(), word(), word(), word(), word());
    let (hash, title, who, when) = (word(), word(), word(), word());
    // "origin/HEAD" only says which branch of the server is the main one.
    if line.is_empty() || !leads_to.is_empty() {
        return None;
    }
    let here = path.strip_prefix(HERE);
    Some(Branch {
        // When there is a tag called "v1", too, Git calls the branch "heads/v1", and doesn't switch to that.
        name: here.unwrap_or(name).to_owned(),
        path: path.to_owned(),
        is_here: here.is_some(),
        is_current: head == "*",
        is_merged: is_merged.contains(name),
        upstream: (!upstream.is_empty()).then(|| Upstream {
            name: upstream.to_owned(),
            is_gone: track == "gone",
            ahead: count_in(track, "ahead "),
            behind: count_in(track, "behind "),
        }),
        hash: hash.to_owned(),
        title: title.to_owned(),
        who: who.to_owned(),
        when: date_of(when),
    })
}

/// The number that stands behind a word in "ahead 2, behind 1".
fn count_in(track: &str, word: &str) -> u64 {
    let number = track.split_once(word).map_or("", |(_, rest)| rest);
    number
        .split(',')
        .next()
        .and_then(|number| number.parse().ok())
        .unwrap_or(0)
}

/// Puts the files of a branch into the folder. For one that is only on a server, that makes one here that follows it.
pub async fn switch_to(stay: &Stay, repository: &Repository, branch: &Branch) -> Came<Outcome> {
    let Branch {
        name, path, is_here, ..
    } = branch;
    // A tag can be called "origin/main" too, so one of a server goes by its whole name. Of one that is here, Git takes
    // only the short one.
    let to: &[&str] = if *is_here { &[name] } else { &["--track", path] };
    let args = [&["switch", "--progress"], to].concat();
    if let Some(refusal) = attempt_aloud(stay, &repository.root, &args).await? {
        return Ok(Outcome::bad(say!("Git didn't switch")).said(refusal));
    }
    let now = status_of(&repository.root).await?.branch;
    let name = now.as_ref().unwrap_or(name);
    Ok(Outcome::good(say!(
        "The folder has the files of “{name}” now",
        name = name
    )))
}

/// Makes a branch that begins where `from` is, which is "HEAD" or a whole name, and switches to it.
pub async fn make(repository: &Repository, name: &str, from: &str) -> Came<Outcome> {
    // Without --no-track, one that begins at a branch of a server would push to that.
    let asked = git(&repository.root, ["switch", "--no-track", "-c", name]);
    // Git begins at "HEAD" by itself, also before the first commit, when it doesn't know that name yet.
    let asked = asked.and((from != "HEAD").then_some(from));
    Ok(match asked.attempt().await? {
        Some(refusal) => Outcome::bad(say!("There is no new branch")).said(refusal),
        None => Outcome::good(say!("“{name}” is there, and what you commit goes into it", name = name)),
    })
}

/// Deletes a branch. Git refuses that while the branch has commits that are nowhere else.
pub async fn remove(repository: &Repository, branch: &Branch) -> Came<Outcome> {
    let (name, commit) = (&branch.name, short(&branch.hash));
    Ok(
        match git(&repository.root, ["branch", "-d", "--", name]).attempt().await? {
            Some(refusal) => Outcome::bad(say!("The branch is still there")).said(refusal),
            None => Outcome::good(say!(
                "“{name}” is deleted. Its last commit was {commit}",
                name = name,
                commit = commit
            )),
        },
    )
}

/// The names of the servers that a repository knows.
pub async fn remotes_of(repository: &Repository) -> Came<Vec<String>> {
    let names = ask(&repository.root, ["remote"]).text().await?;
    Ok(names
        .split('\n')
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .collect())
}

/// Has Git look at what is on the servers. No file changes by that.
pub async fn fetch(stay: &Stay, repository: &Repository) -> Came<Outcome> {
    let refusal = attempt_aloud(stay, &repository.root, &["fetch", "--progress", "--all"]).await?;
    Ok(match refusal {
        Some(refusal) => Outcome::bad(say!("The fetch didn't go through")).said(refusal),
        None => Outcome::good(say!("This is how it is on the server now")),
    })
}

/// Takes over what is new on the server, unless that has to be joined with commits from here.
pub async fn pull(stay: &Stay, repository: &Repository) -> Came<Outcome> {
    let root = &*repository.root;
    if let Some(refusal) = attempt_aloud(stay, root, &["fetch", "--progress"]).await? {
        return Ok(Outcome::bad(say!("The fetch didn't go through")).said(refusal));
    }
    let Status { ahead, behind, .. } = status_of(root).await?;
    if behind == 0 {
        return Ok(Outcome::good(say!("There is nothing to pull")));
    }
    if ahead > 0 {
        return Ok(Outcome::info(say!(
            "Here and on the server there are commits that the other side hasn't. Join them in a terminal: “git pull --no-rebase” makes a merge, and “git pull --rebase” puts yours after theirs"
        )));
    }
    let refusal = git(root, ["merge", "--ff-only", "@{upstream}"]).attempt().await?;
    Ok(match refusal {
        Some(refusal) => Outcome::bad(say!("The pull didn't go through")).said(refusal),
        None => Outcome::good(say!("{n} commits are pulled", n = behind)),
    })
}

/// Gives the server the commits of the current branch. One that isn't there yet is made there, on one of the `remotes`.
pub async fn push(stay: &Stay, repository: &Repository, status: &Status, remotes: &[String]) -> Came<Outcome> {
    let origin = remotes
        .iter()
        .find(|name| *name == "origin")
        .or_else(|| remotes.first());
    let target = ["--set-upstream", "--", origin.map_or("", |name| name), "HEAD"];
    let target: &[&str] = if status.upstream.is_some() { &[] } else { &target };
    let args = [&["push", "--progress"], target].concat();
    let Some(refusal) = attempt_aloud(stay, &repository.root, &args).await? else {
        let branch = status.branch.as_deref().unwrap_or_default();
        return Ok(Outcome::good(say!("“{branch}” is pushed", branch = branch)));
    };
    if refusal.split('\n').any(is_behind) {
        return Ok(Outcome::bad(say!(
            "The server has commits that aren't here. Pull them first, in “Branches…”, and then push again"
        )));
    }
    Ok(Outcome::bad(say!("The push didn't go through")).said(refusal))
}

/// Whether Git says in a line that the server has more: `! [rejected]  main -> main (fetch first)`.
fn is_behind(line: &str) -> bool {
    let why = line.split_once("[rejected]").map_or("", |(_, why)| why);
    ["(fetch first)", "(non-fast-forward)"]
        .iter()
        .any(|reason| why.contains(reason))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_branch_is_what_git_says_of_it() {
        let line = |words: &[&str]| words.join("\0");
        let merged = HashSet::from(["main", "heads/v1", ""]);
        let main = [
            "refs/heads/main",
            "main",
            "*",
            "",
            "origin/main",
            "ahead 12, behind 3",
            "aa",
            "Title",
            "Anna",
            "60",
        ];
        let main = read_branch(&line(&main), &merged).expect("a branch");
        assert_eq!(
            (&*main.name, main.is_here, main.is_current, main.is_merged),
            ("main", true, true, true)
        );
        assert_eq!(main.when, 60_000.0);
        let upstream = main.upstream.expect("one on a server");
        assert_eq!(
            (&*upstream.name, upstream.ahead, upstream.behind),
            ("origin/main", 12, 3)
        );
        let tagged = [
            "refs/heads/v1",
            "heads/v1",
            " ",
            "",
            "origin/v1",
            "gone",
            "aa",
            "Title",
            "Anna",
            "60",
        ];
        let tagged = read_branch(&line(&tagged), &merged).expect("a branch");
        assert_eq!((&*tagged.name, tagged.is_merged), ("v1", true));
        assert!(
            tagged
                .upstream
                .is_some_and(|upstream| upstream.is_gone && upstream.ahead == 0)
        );
        let head = [
            "refs/remotes/origin/HEAD",
            "origin",
            "",
            "refs/remotes/origin/main",
            "",
            "",
            "aa",
            "",
            "",
            "",
        ];
        assert_eq!(read_branch(&line(&head), &merged), None);
        assert_eq!(read_branch("", &merged), None);
    }

    #[test]
    fn a_push_can_come_too_late() {
        assert!(is_behind(" ! [rejected]        main -> main (fetch first)"));
        assert!(is_behind(" ! [rejected]        main -> main (non-fast-forward)"));
        assert!(!is_behind(
            " ! [remote rejected] main -> main (pre-receive hook declined)"
        ));
        assert!(!is_behind("hint: (fetch first)"));
    }
}
