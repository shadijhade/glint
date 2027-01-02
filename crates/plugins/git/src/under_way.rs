//! Tells when a merge, a rebase or the like has begun and isn't over, and how to go on then.

use crate::git::{Came, ask};
use crate::status::Status;
use glint_plugin::sentence;
use glint_plugin::words::say;

/// Something that takes Git more than one step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Work {
    /// Commits are made anew on top of others.
    Rebase,
    /// Two branches are joined.
    Merge,
    /// A commit of another branch is made here too.
    CherryPick,
    /// A commit is undone by another one.
    Revert,
    /// The commit is looked for that broke something.
    Bisect,
}

/// What Git keeps while each of them is under way. A rebase comes first, as it can have a merge in it.
const SIGNS: [(&str, Work); 5] = [
    ("REBASE_HEAD", Work::Rebase),
    ("MERGE_HEAD", Work::Merge),
    ("CHERRY_PICK_HEAD", Work::CherryPick),
    ("REVERT_HEAD", Work::Revert),
    ("refs/bisect/bad", Work::Bisect),
];

impl Work {
    /// Git's word for it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Rebase => "rebase",
            Self::Merge => "merge",
            Self::CherryPick => "cherry-pick",
            Self::Revert => "revert",
            Self::Bisect => "bisect",
        }
    }

    /// Whether it ends with a commit of all that is staged, for which Git has a message.
    #[must_use]
    pub fn is_bound(self) -> bool {
        self != Self::Bisect
    }

    /// Says what is under way, and how to undo it.
    #[must_use]
    pub fn said(self) -> String {
        say(match self {
            Self::Rebase => sentence!(
                "A rebase has stopped here. “Commit…” goes on with it once nothing is in conflict. To undo all of it, run “git rebase --abort” in a terminal"
            ),
            Self::Merge => sentence!(
                "A merge is under way. “Commit…” ends it once nothing is in conflict. To undo it, run “git merge --abort” in a terminal"
            ),
            Self::CherryPick => sentence!(
                "A cherry-pick is under way. “Commit…” goes on with it once nothing is in conflict. To undo it, run “git cherry-pick --abort” in a terminal"
            ),
            Self::Revert => sentence!(
                "A revert is under way. “Commit…” goes on with it once nothing is in conflict. To undo it, run “git revert --abort” in a terminal"
            ),
            Self::Bisect => sentence!(
                "Git looks for the commit that broke something (bisect). To end that, run “git bisect reset” in a terminal"
            ),
        })
    }
}

/// What is under way in the repository of a folder with this status, if anything is.
pub async fn work_in(folder: &str, status: &Status) -> Came<Option<Work>> {
    let input: String = SIGNS.iter().flat_map(|(head, _)| [*head, "\n"]).collect();
    let text = ask(folder, ["cat-file", "--batch-check"]).reads(input).text().await?;
    let mut answers = text.split('\n');
    let works = SIGNS.iter().filter(|(_, work)| {
        let is_there = answers.next().is_some_and(|answer| !answer.ends_with(" missing"));
        // REBASE_HEAD can be left from one that is over. While one is under way, no branch is checked out.
        is_there && (*work != Work::Rebase || status.branch.is_none())
    });
    let works: Vec<Work> = works.map(|(_, work)| *work).collect();
    Ok(works.first().copied())
}
