//! "Move or copy to": choosing a folder to move the items to, or to copy them to.
//!
//! The submenu is data like every other: finding the folder by its name in Ctrl+K's list, then a heading and "Choose a
//! folder…" for moving, and the same for copying.

use super::event::MenuEvent;
use super::spec::{Command, Entry, Node};
use crate::explorer::JobKind;
use crate::kit::prelude::*;
use crate::t;
use std::path::PathBuf;
use std::sync::Arc;

/// "Choose a folder…" under one heading, to move or copy as `kind` says.
fn choose(paths: &Arc<[PathBuf]>, kind: JobKind) -> Entry {
    Entry::ask(
        t!("Choose a folder…"),
        IconName::FolderSearch,
        MenuEvent::ChooseSendTo {
            paths: paths.clone(),
            kind,
        },
    )
}

/// The "Move or copy to" submenu for `paths`. `why_kept` is why they can only be copied, if that's so.
#[must_use]
pub fn menu(paths: &Arc<[PathBuf]>, why_kept: Option<&SharedString>) -> Node {
    let moves = choose(paths, JobKind::Move).disabled_because(why_kept.is_some(), why_kept);
    let by_name = Entry::command(
        t!("Move or copy to a folder"),
        IconName::FolderOutput,
        Command::SendToFolder,
    );
    let items = vec![
        Some(by_name.node()),
        Some(Node::Heading(t!("Move to"))),
        Some(moves.node()),
        Some(Node::Heading(t!("Copy to"))),
        Some(choose(paths, JobKind::Copy).node()),
    ];
    Node::menu(t!("Move or copy to"), IconName::FolderOutput, items)
}
