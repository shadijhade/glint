//! Tests of Move or copy to.

use super::tests::*;
use super::*;
use crate::explorer::JobKind;
use glint_model::entries::attr;

fn paths() -> std::sync::Arc<[PathBuf]> {
    [PathBuf::from(r"C:\x\a.pdf")].into()
}

fn menu_items() -> Vec<Node> {
    match send_to::menu(&paths(), None) {
        Node::Menu { items, .. } => items,
        other => panic!("not a submenu: {other:?}"),
    }
}

/// The rows (not the headings) of one section of the submenu: `0` is Move to, `1` is Copy to.
fn section(items: &[Node], which: usize) -> Vec<&Entry> {
    let mut at = 0;
    let mut rows = Vec::new();
    for node in items {
        match node {
            Node::Heading(_) => at += 1,
            Node::Item(entry) if at == which + 1 => rows.push(entry),
            _ => {}
        }
    }
    rows
}

#[test]
fn a_folder_is_found_by_its_name_or_chosen_under_each_heading() {
    let _guard = english();
    let items = menu_items();
    assert_eq!(
        labels(&items),
        [
            "Move or copy to a folder",
            "# Move to",
            "Choose a folder…",
            "# Copy to",
            "Choose a folder…"
        ]
    );
    let by_name = find(&items, "Move or copy to a folder").expect("the first row");
    assert_eq!(by_name.run, Run::Command(Command::SendToFolder));
    assert_eq!(by_name.hint.as_deref(), Some("Ctrl+Shift+S"));
    assert_eq!(
        section(&items, 0)[0].run,
        Run::Ask(MenuEvent::ChooseSendTo {
            paths: paths(),
            kind: JobKind::Move
        })
    );
    assert_eq!(
        section(&items, 1)[0].run,
        Run::Ask(MenuEvent::ChooseSendTo {
            paths: paths(),
            kind: JobKind::Copy
        })
    );
}

#[test]
fn an_item_inside_an_archive_has_no_move_or_copy_to() {
    let _guard = english();
    let inside = with_attrs(text("a.txt"), attr::IN_ARCHIVE);
    let mut c = ctx();
    c.archive = Some(an_archive());
    let menu = item_menu(&[inside], &c);
    let all = labels(&menu);
    assert!(!all.contains(&"Move or copy to>".to_string()), "{all:?}");
}
