//! Tests of Move or copy to.

use super::tests::*;
use super::*;
use glint_model::entries::attr;

fn paths() -> Vec<String> {
    vec![r"C:\x\a.pdf".into()]
}

fn menu_items() -> Vec<Node> {
    match send_to::menu(&paths()) {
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

// ---- The submenu as data ---------------------------------------------------------------------------------

#[test]
fn each_heading_has_only_choose_a_folder() {
    let _guard = english();
    let items = menu_items();
    assert_eq!(
        labels(&items),
        ["# Move to", "Choose a folder…", "# Copy to", "Choose a folder…"]
    );
    assert_eq!(
        section(&items, 0)[0].run,
        Run::Ask(MenuEvent::ChooseSendTo {
            paths: paths(),
            moving: true
        })
    );
    assert_eq!(
        section(&items, 1)[0].run,
        Run::Ask(MenuEvent::ChooseSendTo {
            paths: paths(),
            moving: false
        })
    );
}

// ---- In the item menu ----------------------------------------------------------------------------------------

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
