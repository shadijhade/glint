//! The menus of a window that answers a program's dialog: the same ones, without what takes another tab, pane or window
//! and without what only Glint's own window keeps. A file there is chosen, not opened.

use super::event::MenuEvent;
use super::spec::{Command, Entry, Node, Run, Task, visible_items};
use crate::kit::prelude::IconName;
use crate::t;

/// What is left of `nodes` in such a window. `files` says that a file is among what the menu is for.
pub(super) fn fitted(nodes: Vec<Node>, files: bool) -> Vec<Node> {
    visible_items(nodes.into_iter().filter_map(|node| fit(node, files)).collect())
}

fn fit(node: Node, files: bool) -> Option<Node> {
    let kept = |entries: Vec<Entry>| entries.into_iter().filter(|entry| works(&entry.run)).collect();
    match node {
        Node::Item(entry) if files && entry.run == Run::Command(Command::Open) => {
            Some(Entry::command(t!("Choose"), IconName::Check, Command::Open).node())
        }
        Node::Item(entry) => works(&entry.run).then_some(Node::Item(entry)),
        Node::Strip(entries) => Some(Node::Strip(kept(entries))),
        Node::Swatches(entries) => Some(Node::Swatches(kept(entries))),
        Node::Menu {
            label,
            icon,
            disabled,
            items,
        } => Some(Node::Menu {
            label,
            icon,
            disabled,
            items: fitted(items, files),
        }),
        Node::Heading(_) | Node::Separator | Node::Head(_) => Some(node),
    }
}

/// Whether the window can do what a row is for.
fn works(run: &Run) -> bool {
    match run {
        Run::Command(command) => !matches!(
            command,
            Command::OpenInNewTab
                | Command::ColumnsView
                | Command::CompareFiles
                | Command::SendToFolder
                | Command::DiskUsage
        ),
        Run::Do(task) => !matches!(
            task,
            Task::OpenInNewTabs(_)
                | Task::OpenInOtherPane { .. }
                | Task::OpenSideBySide { .. }
                | Task::TogglePin(_)
                | Task::PinItems { .. }
                | Task::NamePin(_)
                | Task::MovePin { .. }
                | Task::PutPin { .. }
                | Task::HideInSidebar(_)
        ),
        Run::Ask(event) => !matches!(
            event,
            MenuEvent::OpenInNewWindow { .. }
                | MenuEvent::CopyToOtherPane { .. }
                | MenuEvent::Compare { .. }
                | MenuEvent::BasketAdd { .. }
                | MenuEvent::OpenTimeMachine { .. }
                | MenuEvent::DiskUsage { .. }
                | MenuEvent::EditQuickNames
                | MenuEvent::EditMenuRows
                | MenuEvent::EditConnection { .. }
                | MenuEvent::RemoveConnection { .. }
                | MenuEvent::ImportMarks { .. }
                | MenuEvent::ExportMarks { .. }
        ),
        Run::Pick(_) | Run::Toggle(_) | Run::Nothing => true,
    }
}

#[cfg(test)]
mod tests {
    use super::super::folder::folder_menu;
    use super::super::item::item_menu;
    use super::super::tests::{ctx, english, find, has_submenu, labels, text};
    use super::super::{FolderCtx, SidebarSeat};
    use super::*;
    use crate::explorer::fake::folder;
    use glint_model::aware::Probed;
    use glint_model::location::Location;

    /// Every row of `nodes`, those of the strip and of the submenus too.
    fn runs(nodes: &[Node]) -> Vec<&Run> {
        let mut all = Vec::new();
        for node in nodes {
            match node {
                Node::Item(entry) => all.push(&entry.run),
                Node::Strip(entries) | Node::Swatches(entries) => all.extend(entries.iter().map(|entry| &entry.run)),
                Node::Menu { items, .. } => all.extend(runs(items)),
                Node::Heading(_) | Node::Separator | Node::Head(_) => {}
            }
        }
        all
    }

    #[test]
    fn a_file_is_chosen_in_place_of_opened() {
        let _guard = english();
        let menu = item_menu(&[text("a.txt")], &ctx());
        assert!(find(&menu, "Open").is_some());
        let fitted = fitted(menu, true);
        assert!(find(&fitted, "Open").is_none());
        let choose = find(&fitted, "Choose").expect("the first row");
        assert_eq!(choose.run, Run::Command(Command::Open));
        assert_eq!(choose.hint.as_deref(), Some("Enter"));
        assert_eq!(labels(&fitted)[1], "Choose", "it stands where Open did");
    }

    #[test]
    fn a_file_whose_program_is_known_is_chosen_too() {
        let _guard = english();
        let mut c = ctx();
        c.probed = Some(Probed {
            opens_with: Some("Notepad".into()),
            ..Probed::default()
        });
        let menu = item_menu(&[text("a.txt")], &c);
        assert!(find(&menu, "Open in Notepad").is_some(), "{:?}", labels(&menu));
        let fitted = fitted(menu, true);
        assert!(find(&fitted, "Choose").is_some() && find(&fitted, "Open in Notepad").is_none());
    }

    #[test]
    fn a_folder_opens_there_and_nowhere_else() {
        let _guard = english();
        let menu = item_menu(&[folder("C:\\x", "docs")], &ctx());
        let before = runs(&menu).len();
        let fitted = fitted(menu, false);
        assert!(find(&fitted, "Open").is_some());
        for gone in ["Open in new tab", "Open side by side", "Open in new window"] {
            assert!(find(&fitted, gone).is_none(), "{gone}");
        }
        assert!(has_submenu(&fitted, "Move or copy to"));
        assert!(runs(&fitted).len() < before && runs(&fitted).into_iter().all(works));
    }

    #[test]
    fn the_folders_own_menu_keeps_what_works_in_one_tab() {
        let _guard = english();
        let place = Location::from_path("C:\\x");
        let own = folder_menu(&place, true, &FolderCtx::default());
        let seat = SidebarSeat::default();
        let beside = folder_menu(
            &place,
            false,
            &FolderCtx {
                seat,
                ..FolderCtx::default()
            },
        );
        for (menu, files) in [(own, false), (beside, false)] {
            let before = labels(&menu);
            let fitted = fitted(menu, files);
            assert!(
                !fitted.is_empty() && runs(&fitted).into_iter().all(works),
                "{before:?} became {:?}",
                labels(&fitted)
            );
            assert!(
                find(&fitted, "Disk usage").is_none(),
                "a map has no files to choose from"
            );
        }
    }
}
