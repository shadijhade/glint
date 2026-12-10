//! "Move or copy to": choosing a folder to move the items to, or to copy them to.
//!
//! The submenu is data like every other: a heading and "Choose a folder…" for moving, and the same for copying.

use super::event::MenuEvent;
use super::spec::{Entry, Node};
use crate::explorer::JobKind;
use crate::kit::prelude::*;
use crate::t;
use std::path::PathBuf;

/// "Choose a folder…" under one heading, to move or copy as `kind` says.
fn choose(paths: &[PathBuf], kind: JobKind) -> Node {
    Entry::ask(
        t!("Choose a folder…"),
        IconName::FolderSearch,
        MenuEvent::ChooseSendTo {
            paths: paths.to_vec(),
            kind,
        },
    )
    .node()
}

/// The "Move or copy to" submenu for `paths`.
#[must_use]
pub fn menu(paths: &[PathBuf]) -> Node {
    let items = vec![
        Some(Node::Heading(t!("Move to"))),
        Some(choose(paths, JobKind::Move)),
        Some(Node::Heading(t!("Copy to"))),
        Some(choose(paths, JobKind::Copy)),
    ];
    Node::menu(t!("Move or copy to"), IconName::FolderOutput, items)
}
