//! The quick names' rows (Settings → Right-click menu → Quick renames and folders): "Rename as", the items renamed by a saved
//! pattern in one press, and New's quick folders, a folder made by a saved name in one press. Each row is named by
//! what it makes, so it says what one press does.

use super::data::MenuData;
use super::event::MenuEvent;
use super::spec::{Entry, Node, separator};
use crate::dialogs::batch_rename::{Item, quick};
use crate::kit::prelude::*;
use crate::t;
use glint_model::entries::FileEntry;
use std::collections::HashSet;
use std::sync::Arc;

/// "Rename as" for `targets`: a row for each saved pattern, named by what the first item would be called (or by the
/// pattern, when it reads something inside the files), then the way to Settings. `None` without targets or patterns.
pub fn rename_as_menu(targets: &[FileEntry], data: &MenuData) -> Option<Node> {
    if data.quick_renames.is_empty() {
        return None;
    }
    let items: Arc<[Item]> = targets.iter().map(Item::from_entry).collect();
    let first = items.first()?;
    let mut rows: Vec<Option<Node>> = data
        .quick_renames
        .iter()
        .map(|pattern| {
            let label = quick::preview(first, pattern, data.now).unwrap_or_else(|| pattern.clone());
            Some(
                Entry::ask(
                    SharedString::from(label),
                    IconName::PenLine,
                    MenuEvent::RenameAs {
                        items: items.clone(),
                        pattern: pattern.clone(),
                        now: data.now,
                    },
                )
                .node(),
            )
        })
        .collect();
    rows.push(Some(separator()));
    rows.push(Some(edit_row(t!("Edit quick renames…"))));
    Some(Node::menu(t!("Rename as"), IconName::PenLine, rows))
}

/// New's quick folders in `folder`, made now: a row for each saved name, named as the folder would be, then the way
/// to Settings. A name that can't be a folder's, or that another row has already, is left out; none without names.
#[must_use]
pub fn folder_rows(templates: &[String], folder: &str, now: i64) -> Vec<Node> {
    let mut seen = HashSet::new();
    let mut rows: Vec<Node> = templates
        .iter()
        .filter_map(|template| quick::folder_name(template, folder, now))
        .filter(|name| seen.insert(name.to_lowercase()))
        .map(|name| {
            Entry::ask(
                SharedString::from(name.clone()),
                IconName::FolderPlus,
                MenuEvent::NewFolderNamed { name },
            )
            .node()
        })
        .collect();
    if !rows.is_empty() {
        rows.push(edit_row(t!("Edit quick folders…")));
    }
    rows
}

/// The row that opens Settings at the quick names.
fn edit_row(label: SharedString) -> Node {
    Entry::ask(label, IconName::Settings, MenuEvent::EditQuickNames).node()
}
