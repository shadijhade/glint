//! The smaller menus of an item: the Recycle Bin's, Open in, the label swatches and the marks.

use crate::components::menus::spec::{Command, Entry, Node, Task, separator};
use crate::components::menus::{MenuData, MenuEvent};
use crate::kit::prelude::*;
use crate::t;
use glint_model::entries::FileEntry;
use glint_model::location::Location;
use glint_model::marks::shown;
use glint_model::paths::into_text;
use std::path::Path;

/// In the Recycle Bin: back where it was deleted from, a look at it, or gone for good.
pub(super) fn recycled_menu(targets: &[FileEntry]) -> Vec<Option<Node>> {
    let one: Option<&FileEntry> = match targets {
        [only] => Some(only),
        _ => None,
    };
    // The original paths are copied as text.
    let originals: Vec<String> = targets
        .iter()
        .map(|e| into_text(e.origin.as_deref().unwrap_or_else(|| Path::new("")).join(&e.name)))
        .collect();
    vec![
        Some(
            Entry::ask(
                if one.is_some() {
                    t!("Restore")
                } else {
                    t!(
                        "Restore {items}",
                        items = glint_model::format::plural(targets.len(), "item")
                    )
                },
                IconName::RotateCcw,
                MenuEvent::Restore {
                    paths: targets.iter().map(|e| e.path.clone()).collect(),
                },
            )
            .node(),
        ),
        one.map(|_| Entry::command(t!("Quick Look"), IconName::Eye, Command::QuickLook))
            .map(Entry::node),
        one.and_then(|e| e.origin.clone()).map(|origin| {
            Entry::task(
                t!("Open the folder it was deleted from"),
                IconName::FolderOpen,
                Task::Navigate(Location::from_path(origin)),
            )
            .node()
        }),
        Some(separator()),
        Some(
            Entry::task(
                if one.is_some() {
                    t!("Copy original path")
                } else {
                    t!("Copy original paths")
                },
                IconName::ClipboardCopy,
                Task::CopyText {
                    text: originals.join("\r\n"),
                    paths: originals.len(),
                },
            )
            .node(),
        ),
        Some(separator()),
        Some(
            Entry::command(t!("Delete for good"), IconName::Trash, Command::Delete)
                .danger(true)
                .node(),
        ),
    ]
}

/// "Open in": each editor, and each terminal (a file's folder in it).
pub(crate) fn open_in_menu(path: &Path, data: &MenuData) -> Node {
    Node::menu(
        t!("Open in"),
        IconName::AppWindow,
        data.openers
            .iter()
            .map(|o| {
                Some(
                    Entry::task(
                        SharedString::from(o.name),
                        if o.terminal {
                            IconName::SquareTerminal
                        } else {
                            IconName::Code
                        },
                        Task::OpenIn {
                            opener: o.id.to_string(),
                            name: o.name.to_string(),
                            path: path.to_path_buf(),
                        },
                    )
                    .node(),
                )
            })
            .collect(),
    )
}

/// The labels' dots: one entry a label, in the settings' order, checked when every item is
/// shown with it (a 0.16 color tag counts), then "No label". Pressing a dot only says which label: the workspace
/// takes it off when every item has it. An item whose marks aren't read yet counts as having none.
pub(super) fn swatches(paths: &[String], data: &MenuData) -> Node {
    let has = |path: &String, name: &str| {
        data.marks
            .get(&path.to_lowercase())
            .is_some_and(|marks| shown(&data.labels, marks).label.as_deref() == Some(name))
    };
    let mut dots: Vec<Entry> = data
        .labels
        .iter()
        .map(|label| {
            let all = paths.iter().all(|p| has(p, &label.name));
            Entry::ask(
                label.name.clone().into(),
                IconName::Circle,
                MenuEvent::SetLabel {
                    paths: paths.to_vec(),
                    label: Some(label.name.clone()),
                },
            )
            .toned(label.color)
            .checked(all)
        })
        .collect();
    dots.push(Entry::ask(
        t!("No label"),
        IconName::Circle,
        MenuEvent::SetLabel {
            paths: paths.to_vec(),
            label: None,
        },
    ));
    Node::Swatches(dots)
}

/// The Marks submenu: Tags… and Comment…, then Copy, Paste and Clear marks. The rows are always there; Copy and
/// Clear are greyed out when no item of the menu is known to have a mark. The workspace handles the events.
pub(super) fn marks_menu(paths: &[String], data: &MenuData) -> Node {
    let marked = paths
        .iter()
        .any(|p| data.marks.get(&p.to_lowercase()).is_some_and(|marks| !marks.is_empty()));
    let why = Some(t!("Nothing here is marked"));
    let items = vec![
        Some(
            Entry::ask(
                t!("Tags…"),
                IconName::Tag,
                MenuEvent::EditTags { paths: paths.to_vec() },
            )
            .node(),
        ),
        Some(
            Entry::ask(
                t!("Comment…"),
                IconName::MessageSquare,
                MenuEvent::EditComment { paths: paths.to_vec() },
            )
            .node(),
        ),
        Some(separator()),
        paths.first().map(|first| {
            Entry::ask(
                t!("Copy marks"),
                IconName::Copy,
                MenuEvent::CopyMarks { path: first.clone() },
            )
            .disabled_because(!marked, why.as_ref())
            .node()
        }),
        Some(
            Entry::ask(
                t!("Paste marks"),
                IconName::ClipboardPaste,
                MenuEvent::PasteMarks { paths: paths.to_vec() },
            )
            .node(),
        ),
        Some(
            Entry::ask(
                t!("Clear marks"),
                IconName::Eraser,
                MenuEvent::ClearMarks { paths: paths.to_vec() },
            )
            .disabled_because(!marked, why.as_ref())
            .node(),
        ),
    ];
    Node::menu(t!("Marks"), IconName::Tag, items)
}
