//! The tabs in Ctrl+K: the open ones, those that were closed, and a folder opened in a new one.

use super::commands::{OtherTab, OtherTabIs};
use super::*;
use crate::explorer::{Choosing, TabId};
use std::path::PathBuf;

fn tab(id: u32, name: &str, path: &str, is: OtherTabIs) -> OtherTab {
    OtherTab {
        id: TabId(id),
        name: name.to_owned(),
        place: Location::from_path(path),
        is_folder: true,
        is,
    }
}

/// The ids of what is listed for `query`.
fn listed(inputs: &Inputs, query: &str) -> Vec<String> {
    let found = commands::rank(&commands::all(inputs), query);
    found.into_iter().map(|command| command.id).collect()
}

#[test]
fn a_tab_stands_above_its_folder_and_only_the_one_somebody_came_from_waits_for_no_letter() {
    let _guard = testing::lock();
    let project = "C:\\work\\project";
    let mut search = tab(5, "report", project, OtherTabIs::Open);
    search.is_folder = false;
    let inputs = Inputs {
        other_tabs: vec![
            tab(2, "Docs", DOCUMENTS, OtherTabIs::CameFrom),
            tab(3, "project", project, OtherTabIs::Open),
            // The same folder again, which was used before that one.
            tab(4, "project", project, OtherTabIs::Open),
            search,
            tab(6, "archive", "C:\\old\\archive", OtherTabIs::Closed),
            tab(7, "archive", "C:\\old\\archive", OtherTabIs::Closed),
        ],
        ..inputs()
    };
    let empty = listed(&inputs, "");
    assert_eq!(empty[0], listed(&super::inputs(), "")[0], "Enter does what it did");
    assert_eq!(empty[1], "tab:2");
    assert_eq!(empty.iter().filter(|id| id.starts_with("tab:")).count(), 1);
    assert_eq!(listed(&inputs, "project")[..2], ["tab:3", "folder:c:\\work\\project"]);
    // By the name that the folder's own row has.
    let documents = "folder:c:\\users\\me\\documents";
    assert_eq!(listed(&inputs, "documents")[..2], ["tab:2", documents]);
    assert_eq!(
        listed(&inputs, "report")[0],
        "tab:5",
        "a search is told from its folder"
    );
    assert_eq!(listed(&inputs, "archive")[..2], ["folder:c:\\old\\archive", "tab:6"]);
    assert!(!listed(&inputs, "archive").contains(&"tab:7".to_owned()));
}

impl World {
    /// The tab in front, and how many there are.
    fn tabs(&mut self) -> (TabId, usize) {
        self.explorer
            .read_with(&self.cx, |e, _| (e.active_tab_id(), e.tabs().count()))
    }

    fn new_tab(&mut self, path: &str) {
        let explorer = self.explorer.clone();
        explorer.update(&mut self.cx, |e, cx| e.new_tab(Some(Location::from_path(path)), cx));
        self.settle(|w| w.path() == path);
    }

    /// The description of the first row, as a screen reader says it.
    pub(super) fn first_is(&mut self) -> Option<String> {
        self.cx.update(|window, cx| {
            window.render_frame(cx);
            let row = window.find(("palette-item", 0usize));
            row.description().map(ToOwned::to_owned)
        })
    }
}

#[gpui_kit::test]
fn enter_goes_to_the_tab_that_has_the_folder_with_what_was_selected_in_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    w.new_tab(DOWNLOADS);
    let explorer = w.explorer.clone();
    let zip = PathBuf::from(format!("{DOWNLOADS}\\a.zip"));
    explorer.update(&mut w.cx, |e, cx| e.select_only(Some(&zip), cx));
    let (downloads, _) = w.tabs();
    w.new_tab(DOCUMENTS);
    w.open();
    w.type_text("dl");
    assert_eq!(w.results()[..2], ["Downloads", "Downloads"]);
    let said = w.first_is();
    assert_eq!(said, Some(format!("{DOWNLOADS} · Open in a tab")));
    w.press("enter");
    w.settle(|w| w.path() == DOWNLOADS);
    assert_eq!(w.tabs(), (downloads, 3));
    assert_eq!(explorer.read_with(&w.cx, |e, _| e.selected_paths()), [zip]);
    // The one somebody came from is two keys away, with nothing typed.
    w.open();
    w.press("down");
    w.press("enter");
    w.settle(|w| w.path() == DOCUMENTS);
    assert_eq!(w.tabs().1, 3);
}

#[gpui_kit::test]
fn a_closed_tab_comes_back_and_ctrl_enter_opens_a_folder_in_a_new_one(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    w.new_tab(DOCUMENTS);
    w.new_tab(DOWNLOADS);
    let explorer = w.explorer.clone();
    for _ in 0..2 {
        explorer.update(&mut w.cx, |e, cx| e.close_tab(None, cx));
    }
    w.settle(|w| w.path() == HOME);
    w.open();
    w.type_text("documents");
    assert_eq!(w.results()[..2], ["Documents", "Documents"]);
    // The folder's own row is first, as ever.
    w.press("down");
    w.press("enter");
    w.settle(|w| w.path() == DOCUMENTS);
    assert_eq!(w.tabs().1, 2);

    w.open();
    w.type_text("downloads");
    w.press("ctrl-enter");
    assert!(!w.is_open());
    assert_eq!((w.path().as_str(), w.tabs().1), (DOCUMENTS, 3), "behind this one");
    // It is Enter for what is no folder.
    w.open();
    w.type_text("new tab");
    w.press("ctrl-enter");
    assert_eq!(*w.got.borrow(), ["new-tab"]);
}

#[gpui_kit::test]
fn a_window_that_answers_a_programs_dialog_knows_no_other_tab(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    w.new_tab(DOCUMENTS);
    w.new_tab(DOWNLOADS);
    let explorer = w.explorer.clone();
    explorer.update(&mut w.cx, |e, cx| e.close_tab(None, cx));
    let known = |w: &mut World| w.cx.update(|_, cx| read_inputs(cx).other_tabs.len());
    assert_eq!(known(&mut w), 2);
    explorer.update(&mut w.cx, |e, cx| e.set_choosing(Choosing::Folder, cx));
    assert_eq!(known(&mut w), 0);
}
