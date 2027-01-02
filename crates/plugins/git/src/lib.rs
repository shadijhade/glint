//! Git: what has changed in a repository, what goes into its next commit, and who changed what and when.
//!
//! It is a plugin of Glint's own makers, and its code is this program (`glint-git.exe`), which Glint starts once it has
//! checked their signature. It asks the `git.exe` of the person for all that it says and does: [`git`] runs that, and
//! [`pages`] is what the person sees.
//!
//! It was a script before: Git 1.4.1, the TypeScript at the tag `git-1.4.1` of glint-plugins. The walks in `gold` are what
//! that showed of the repositories that the tests make up, and what it asked of Git for them.

#![forbid(unsafe_code)]
#![warn(missing_docs)]
#![recursion_limit = "256"]
#![cfg_attr(test, allow(clippy::missing_panics_doc, reason = "a test panics when it fails"))]
#![expect(
    clippy::missing_errors_doc,
    reason = "whatever asks Git for something fails when Git says so or the person stops it: `git::Trouble`"
)]

pub mod branches;
pub mod columns;
pub mod diff;
pub mod git;
pub mod index;
pub mod lines;
pub mod listing;
pub mod log;
pub mod marks;
pub mod outcome;
pub mod pages;
pub mod repository;
pub mod staging;
pub mod stashes;
pub mod status;
pub mod suggest;
pub mod under_way;
pub mod words;

#[cfg(test)]
mod made;
#[cfg(test)]
mod tests;

use columns::Known;
use glint_plugin::does;
use glint_plugin::fault::Done;
use glint_plugin::page::{Cell, View};
use glint_plugin::serve::{Plugin, Stay};
use glint_plugin::talk::Going;
use pages::{blame, changes, commit, history};
use std::rc::Rc;

/// A command, which shows its pages by itself.
fn shown<F>(command: impl Fn(Stay) -> F + 'static) -> impl Fn(Stay) -> Going<Done<Option<View>>>
where
    F: Future<Output = Done> + 'static,
{
    move |stay| {
        let command = command(stay);
        Box::pin(async { command.await.map(|()| None) })
    }
}

/// What the plugin is: the functions that its `plugin.json` names.
#[must_use]
pub fn plugin() -> Plugin {
    let known = Rc::new(Known::default());
    Plugin::default()
        .speaks(words::LANGUAGES)
        .command("commit", shown(commit::commit))
        .command("history", shown(history::history))
        .command("changes", shown(changes::changes))
        .command("blame", shown(blame::blame))
        .command("stash", shown(pages::stashes::stash))
        .command("branches", shown(pages::branches::branches))
        .column(
            "lastCommit",
            does!(
                [known] | item | {
                    let last = known.last_of(&item).await?;
                    Ok(last.map(|last| Cell::date(last.when)).unwrap_or_default())
                }
            ),
        )
        .column(
            "changedBy",
            does!(
                [known] | item | {
                    let last = known.last_of(&item).await?;
                    Ok(last.map(|last| Cell::from(&last.who)).unwrap_or_default())
                }
            ),
        )
        .marks("marks", marks::marks)
}
