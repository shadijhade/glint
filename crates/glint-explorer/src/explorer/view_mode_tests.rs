//! Headless tests of list, grid, photos and columns (`view_mode.rs`): all but the columns are the folder's while each
//! folder keeps its own view, and the tab's otherwise.

use super::fake::*;
use super::*;
use crate::testing;
use glint_model::grid::TileSize;
use glint_model::location::Location;
use glint_model::paths::{GALLERY, THIS_PC};
use glint_model::store::{AppState, Session, SessionPane, Workspace};
use gpui_kit::{Entity, TestAppContext};
use std::cell::RefCell;
use std::rc::Rc;

const A: &str = "C:\\a";
const B: &str = "C:\\b";
const C: &str = "C:\\c";

struct Rig {
    explorer: Entity<Explorer>,
    events: Rc<RefCell<Vec<ExplorerEvent>>>,
}

impl ExplorerRig for Rig {
    fn explorer(&self) -> &Entity<Explorer> {
        &self.explorer
    }
}

impl EventRig for Rig {
    fn event_log(&self) -> &Rc<RefCell<Vec<ExplorerEvent>>> {
        &self.events
    }
}

impl GoAsserts for Rig {}

/// `C:\` with the folders `a`, `b` and `c`, a file in each, and a Gallery with one picture.
fn rig(cx: &mut TestAppContext) -> Rig {
    let (explorer, disk, events) = explorer_on_disk(cx);
    disk.folder(
        "C:\\",
        vec![folder("C:\\", "a"), folder("C:\\", "b"), folder("C:\\", "c")],
    );
    disk.folder(A, vec![file(A, "one.txt", 1, 1)]);
    disk.folder(B, vec![file(B, "two.txt", 1, 1)]);
    disk.folder(C, vec![file(C, "three.txt", 1, 1)]);
    disk.folder(GALLERY, vec![file(A, "photo.jpg", 1, 1)]);
    Rig { explorer, events }
}

/// [`rig`], its window opened again on last time's tabs: one pane with a tab on each of `tabs`, shown so.
fn rig_restored(cx: &mut TestAppContext, tabs: &[(&str, ViewMode)]) -> Rig {
    let r = rig(cx);
    let session = Session {
        dual: false,
        active_pane: 0,
        mosaic: None,
        panes: vec![SessionPane {
            paths: tabs.iter().map(|(path, _)| Location::parse(path)).collect(),
            active: 0,
            views: Some(tabs.iter().map(|(_, view)| *view).collect()),
            tiles: None,
            sets: None,
        }],
        closed: Vec::new(),
    };
    r.run(cx, |e, cx| {
        let saved = AppState {
            session: Some(session),
            ..Default::default()
        };
        e.set_memory(Memory::from_app_state(saved), cx);
    });
    r.task(cx, |e, cx| e.init_explorer(Vec::new(), cx));
    r
}

impl Rig {
    fn choose(&self, cx: &mut TestAppContext, view: ViewMode) {
        self.run(cx, |e, cx| e.set_view(view, None, cx));
    }

    /// How the active tab shows its items.
    fn shown(&self, cx: &TestAppContext) -> ViewMode {
        self.read(cx, |e| e.active_tab().expect("a tab").view)
    }

    /// Opens `path` in the active tab, and says how it is shown.
    fn opened(&self, cx: &mut TestAppContext, path: &str) -> ViewMode {
        self.go(cx, path);
        self.shown(cx)
    }

    /// Goes a place back, and says how it is shown.
    fn back(&self, cx: &mut TestAppContext) -> ViewMode {
        assert!(self.task(cx, Explorer::go_back));
        self.shown(cx)
    }

    /// The list or grid kept for `path`.
    fn kept(&self, cx: &TestAppContext, path: &str) -> Option<ViewMode> {
        self.read(cx, |e| {
            e.memory().folder_view(&Location::parse(path)).and_then(|own| own.view)
        })
    }

    /// Searches the active tab's folder by name.
    fn find(&self, cx: &mut TestAppContext, query: &str) {
        self.task(cx, |e, cx| {
            e.set_filter(query, None, cx);
            e.run_find(query, &Wider::default(), cx)
        });
        assert!(self.run_of(cx).is_some(), "the results are shown");
    }

    /// What the session keeps of how each tab of the first pane shows folders.
    fn session(&self, cx: &TestAppContext) -> Vec<ViewMode> {
        self.read(cx, |e| e.workspace_layout().0.panes[0].views.clone())
            .expect("the tabs' views")
    }
}

fn per_folder(cx: &mut TestAppContext, on: bool) {
    cx.update(|cx| crate::state::update(cx, |settings| settings.folder.per_folder_views = on));
    cx.run_until_parked();
}

/// Settings → "Folders open as".
fn open_as(cx: &mut TestAppContext, view: ViewMode) {
    cx.update(|cx| crate::state::update(cx, |settings| settings.view = view));
    cx.run_until_parked();
}

/// Issue 57: choosing a grid or a list changed the tab, so the last choice was how every folder showed.
#[gpui_kit::test]
fn a_folder_keeps_the_list_or_grid_chosen_in_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.go(cx, A);
    r.choose(cx, ViewMode::Grid);
    assert_eq!(r.kept(cx, A), Some(ViewMode::Grid));
    assert_eq!(
        r.opened(cx, B),
        ViewMode::List,
        "a grid in one folder is not one in the next"
    );
    r.choose(cx, ViewMode::List);
    assert_eq!(r.opened(cx, A), ViewMode::Grid);
    assert_eq!(r.opened(cx, B), ViewMode::List);
    assert_eq!(r.back(cx), ViewMode::Grid);
    assert_eq!(r.opened(cx, C), ViewMode::List, "one that was never set");
    assert_eq!(r.kept(cx, C), None, "opening it chooses nothing");
    // In any tab.
    r.run(cx, |e, cx| e.new_tab(Some(Location::parse(A)), cx));
    assert_eq!(r.shown(cx), ViewMode::Grid);
    r.choose(cx, ViewMode::List);
    assert_eq!(r.opened(cx, B), ViewMode::List);
    assert_eq!(r.opened(cx, A), ViewMode::List, "as last chosen");
}

#[gpui_kit::test]
fn a_choice_is_told_once_and_one_that_stands_already_not_at_all(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.go(cx, A);
    let told = |r: &Rig, event: &ExplorerEvent| r.events().iter().filter(|e| *e == event).count();
    r.event_log().borrow_mut().clear();
    r.choose(cx, ViewMode::Grid);
    let tab = r.read(cx, Explorer::active_tab_id);
    assert_eq!(told(&r, &ExplorerEvent::MemoryChanged), 1);
    assert_eq!(told(&r, &ExplorerEvent::ViewChanged(tab)), 1);
    r.event_log().borrow_mut().clear();
    r.choose(cx, ViewMode::Grid);
    assert!(r.events().is_empty(), "{:?}", r.events());
}

/// The other pane on the folder stays as it is, whichever way its files are read again.
#[gpui_kit::test]
fn a_folder_shown_in_both_panes_changes_only_where_it_was_chosen(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.go(cx, A);
    r.run(cx, Explorer::toggle_dual);
    let panes = |r: &Rig, cx: &TestAppContext| r.read(cx, |e| [0, 1].map(|pane| e.pane_tab(pane).expect("a tab").view));
    r.choose(cx, ViewMode::Grid);
    assert_eq!(panes(&r, cx), [ViewMode::List, ViewMode::Grid]);
    let left = r.read(cx, |e| e.pane_tab_id(0));
    r.task(cx, |e, cx| e.reload(Some(left), cx));
    assert_eq!(panes(&r, cx), [ViewMode::List, ViewMode::Grid]);
    // Opened there again, it is as it is kept.
    r.run(cx, |e, cx| e.focus_pane(0, cx));
    r.go(cx, B);
    r.go(cx, A);
    assert_eq!(panes(&r, cx), [ViewMode::Grid, ViewMode::Grid]);
}

#[gpui_kit::test]
fn the_gallery_is_a_grid_until_it_is_made_a_list_and_leaves_other_folders_alone(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.go(cx, A);
    assert_eq!(r.opened(cx, GALLERY), ViewMode::Grid);
    assert_eq!(
        r.opened(cx, B),
        ViewMode::List,
        "the folder after it is no grid for that"
    );
    r.go(cx, GALLERY);
    r.choose(cx, ViewMode::List);
    r.go(cx, B);
    assert_eq!(r.opened(cx, GALLERY), ViewMode::List);
}

#[gpui_kit::test]
fn columns_stay_from_folder_to_folder_until_a_list_or_a_grid_is_chosen(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.go(cx, B);
    r.choose(cx, ViewMode::Grid);
    r.go(cx, A);
    r.choose(cx, ViewMode::Columns);
    assert_eq!(r.kept(cx, A), None, "they are the tab's");
    assert_eq!(r.opened(cx, C), ViewMode::Columns);
    assert_eq!(r.opened(cx, B), ViewMode::Columns, "a folder kept as a grid too");
    assert_eq!(r.opened(cx, GALLERY), ViewMode::Grid, "a wall of pictures");
    assert_eq!(r.opened(cx, C), ViewMode::Columns, "and on in columns after it");
    assert_eq!(r.session(cx), [ViewMode::Columns]);
    r.run(cx, |e, cx| e.new_tab(Some(Location::parse(A)), cx));
    assert_eq!(r.shown(cx), ViewMode::Columns, "a tab made from it");
    // A list in one folder ends them for the tab.
    r.choose(cx, ViewMode::List);
    assert_eq!(r.kept(cx, A), Some(ViewMode::List));
    assert_eq!(r.opened(cx, C), ViewMode::List);
    assert_eq!(r.opened(cx, B), ViewMode::Grid, "kept all along");
    assert_eq!(r.session(cx), [ViewMode::Columns, ViewMode::List]);
}

/// What a tab showed was every folder's until now: one that was all grids goes on so.
#[gpui_kit::test]
fn a_tab_of_grids_from_before_goes_on_with_them_until_a_list_is_chosen(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig_restored(cx, &[(A, ViewMode::Grid), (B, ViewMode::List)]);
    assert_eq!(r.shown(cx), ViewMode::Grid);
    assert_eq!(r.opened(cx, B), ViewMode::Grid);
    r.choose(cx, ViewMode::Grid);
    assert_eq!(r.opened(cx, C), ViewMode::Grid, "a grid chosen here is no end of them");
    assert_eq!(r.session(cx), [ViewMode::Grid, ViewMode::List]);
    // Neither are columns.
    r.choose(cx, ViewMode::Columns);
    r.choose(cx, ViewMode::Grid);
    assert_eq!(r.opened(cx, A), ViewMode::Grid);
    r.run(cx, |e, cx| e.new_tab(Some(Location::parse("C:\\")), cx));
    assert_eq!(r.shown(cx), ViewMode::Grid, "a tab made from it");
    r.choose(cx, ViewMode::List);
    assert_eq!(r.opened(cx, A), ViewMode::List);
    assert_eq!(r.opened(cx, B), ViewMode::Grid, "kept for it");
    // The first tab has its grids still.
    r.run(cx, |e, cx| {
        let first = e.panes()[0].tabs[0];
        e.activate_tab(first, cx);
    });
    assert_eq!(r.shown(cx), ViewMode::Grid);
    // A list ends them there too, and the folder before it comes back as it was left.
    r.go(cx, "C:\\");
    r.choose(cx, ViewMode::List);
    assert_eq!(r.back(cx), ViewMode::Grid);
    assert_eq!(r.kept(cx, A), None);
    r.go(cx, B);
    assert_eq!(r.opened(cx, A), ViewMode::List, "opened anew, it is like the others");
}

#[gpui_kit::test]
fn results_are_shown_as_chosen_for_them_and_the_folder_as_before(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.go(cx, "C:\\");
    r.go(cx, A);
    r.find(cx, "one");
    assert_eq!(r.shown(cx), ViewMode::List, "as the folder was");
    r.choose(cx, ViewMode::Grid);
    assert_eq!(r.shown(cx), ViewMode::Grid);
    assert_eq!(r.kept(cx, A), None, "the results are not the folder");
    // Left for a folder and back: as they were left, and so is the folder before them.
    assert_eq!(r.opened(cx, B), ViewMode::List);
    assert_eq!(r.back(cx), ViewMode::Grid);
    assert!(r.run_of(cx).is_some());
    assert_eq!(r.back(cx), ViewMode::List);
    assert!(r.run_of(cx).is_none());
    assert!(r.task(cx, Explorer::go_forward));
    assert_eq!(r.shown(cx), ViewMode::Grid);
    // Escape.
    r.run(cx, Explorer::clear_find);
    assert_eq!(r.shown(cx), ViewMode::List);
    // A folder that is a grid shows what is found in it as one.
    r.choose(cx, ViewMode::Grid);
    r.find(cx, "one");
    assert_eq!(r.shown(cx), ViewMode::Grid);
}

/// New folder leaves the results for the folder too, and by a way of its own.
#[gpui_kit::test]
fn a_new_folder_made_from_the_results_is_seen_in_the_folder_as_it_is_kept(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.go(cx, A);
    r.find(cx, "one");
    r.choose(cx, ViewMode::Grid);
    r.task(cx, |e, cx| e.new_item(NewItem::Folder, cx));
    assert!(r.run_of(cx).is_none(), "the results are left");
    assert_eq!(r.shown(cx), ViewMode::List);
}

#[gpui_kit::test]
fn a_folder_made_like_the_others_again_is_shown_as_they_are_at_once(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.go(cx, A);
    r.choose(cx, ViewMode::Grid);
    r.run(cx, Explorer::toggle_dual);
    let shown = |r: &Rig, cx: &TestAppContext| r.read(cx, |e| [0, 1].map(|pane| e.pane_tab(pane).expect("a tab").view));
    assert_eq!(
        shown(&r, cx),
        [ViewMode::Grid, ViewMode::Grid],
        "a second pane on it too"
    );
    r.run(cx, |e, cx| e.reset_folder_view(&Location::parse(A), cx));
    assert_eq!(shown(&r, cx), [ViewMode::List, ViewMode::List]);
    assert_eq!(r.kept(cx, A), None);
}

#[gpui_kit::test]
fn without_the_setting_a_tab_shows_every_folder_one_way(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    per_folder(cx, false);
    r.go(cx, A);
    r.choose(cx, ViewMode::Grid);
    assert_eq!(r.kept(cx, A), None);
    assert_eq!(r.opened(cx, B), ViewMode::Grid);
    assert_eq!(r.session(cx), [ViewMode::Grid]);
    r.run(cx, |e, cx| e.new_tab(Some(Location::parse(C)), cx));
    assert_eq!(r.shown(cx), ViewMode::Grid, "a tab made from it");
    r.choose(cx, ViewMode::List);
    assert_eq!(r.opened(cx, GALLERY), ViewMode::List);
    // Results are the tab's too.
    r.go(cx, A);
    r.find(cx, "one");
    r.choose(cx, ViewMode::Grid);
    r.run(cx, Explorer::clear_find);
    assert_eq!(r.shown(cx), ViewMode::Grid);
    r.run(cx, |e, cx| {
        let first = e.panes()[0].tabs[0];
        e.activate_tab(first, cx);
    });
    assert_eq!(r.shown(cx), ViewMode::Grid, "each tab its own way");
}

#[gpui_kit::test]
fn switching_the_setting_is_seen_at_once(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.go(cx, A);
    r.choose(cx, ViewMode::Grid);
    // Off: the tab goes on as it is, now everywhere.
    per_folder(cx, false);
    assert_eq!(r.shown(cx), ViewMode::Grid);
    assert_eq!(r.opened(cx, B), ViewMode::Grid);
    r.choose(cx, ViewMode::List);
    assert_eq!(r.opened(cx, A), ViewMode::List);
    // On: the folder is as it was kept.
    per_folder(cx, true);
    assert_eq!(r.shown(cx), ViewMode::Grid);
    assert_eq!(r.opened(cx, B), ViewMode::List);
}

/// This PC keeps no view, so what is chosen there is for the folders that have none.
#[gpui_kit::test]
fn a_choice_on_this_pc_is_the_tabs(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.go(cx, A);
    r.choose(cx, ViewMode::List);
    r.go(cx, THIS_PC);
    r.choose(cx, ViewMode::Grid);
    assert_eq!(r.opened(cx, B), ViewMode::Grid);
    assert_eq!(r.opened(cx, A), ViewMode::List, "kept for it");
}

/// What a tab hands on is how it shows folders, not the view that the one it is in keeps.
#[gpui_kit::test]
fn a_tab_made_from_another_takes_over_its_way_and_not_its_folders(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.go(cx, A);
    r.choose(cx, ViewMode::Grid);
    assert_eq!(r.session(cx), [ViewMode::List]);
    r.run(cx, |e, cx| e.new_tab(Some(Location::parse(B)), cx));
    assert_eq!(r.shown(cx), ViewMode::List);
    let first = r.read(cx, |e| e.panes()[0].tabs[0]);
    r.run(cx, |e, cx| e.duplicate_tab(first, cx));
    assert_eq!((r.path(cx).as_str(), r.shown(cx)), (A, ViewMode::Grid));
    r.run(cx, |e, cx| e.close_tab(None, cx));
    r.run(cx, Explorer::reopen_closed_tab);
    assert_eq!((r.path(cx).as_str(), r.shown(cx)), (A, ViewMode::Grid), "brought back");
    assert_eq!(r.opened(cx, C), ViewMode::List);
}

/// A tab that opens on a folder kept as a grid is one from its first frame, not an empty list until it is read.
#[gpui_kit::test]
fn a_new_tab_is_shown_as_its_folder_is_kept_before_that_is_read(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.go(cx, A);
    r.choose(cx, ViewMode::Grid);
    r.go(cx, B);
    let before = |r: &Rig, cx: &mut TestAppContext, path: &str| {
        let shown = r.explorer.update(cx, |e, cx| {
            e.new_tab(Some(Location::parse(path)), cx);
            let tab = e.active_tab().expect("a tab");
            assert!(tab.listing.is_none());
            tab.view
        });
        cx.run_until_parked();
        shown
    };
    assert_eq!(before(&r, cx, A), ViewMode::Grid);
    assert_eq!(before(&r, cx, GALLERY), ViewMode::Grid);
    assert_eq!(before(&r, cx, C), ViewMode::List);
}

#[gpui_kit::test]
fn a_workspace_keeps_each_tabs_way_and_the_folders_keep_theirs(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.go(cx, A);
    r.choose(cx, ViewMode::Grid);
    r.run(cx, |e, cx| e.new_tab(Some(Location::parse(B)), cx));
    r.choose(cx, ViewMode::Columns);
    assert_eq!(r.session(cx), [ViewMode::List, ViewMode::Columns]);
    let (session, scrolls) = r.read(cx, Explorer::workspace_layout);
    let kept = Workspace {
        session,
        scrolls,
        ..Workspace::default()
    };
    r.choose(cx, ViewMode::List);
    r.run(cx, |e, cx| e.set_tile_size(TileSize::Huge, None, cx));
    // The tab that is on the folder already is the one that stays, in columns again.
    assert!(r.run(cx, |e, cx| e.apply_workspace(&kept, cx)));
    assert_eq!((r.path(cx).as_str(), r.shown(cx)), (B, ViewMode::Columns));
    r.run(cx, |e, cx| e.select_tab(1, cx));
    assert_eq!((r.path(cx).as_str(), r.shown(cx)), (A, ViewMode::Grid));
}

/// Issue 121: a folder with no view of its own was always a list.
#[gpui_kit::test]
fn folders_open_as_settings_says_until_another_view_is_chosen(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.go(cx, A);
    r.choose(cx, ViewMode::Grid);
    r.go(cx, B);
    open_as(cx, ViewMode::Photos);
    assert_eq!(r.shown(cx), ViewMode::Photos, "seen at once");
    assert_eq!(r.kept(cx, B), None);
    assert_eq!(r.opened(cx, A), ViewMode::Grid, "kept for it");
    assert_eq!(r.opened(cx, GALLERY), ViewMode::Photos, "pictures as pictures are");
    // A list in one folder is that one's.
    r.go(cx, B);
    r.choose(cx, ViewMode::List);
    assert_eq!(r.opened(cx, C), ViewMode::Photos);
    assert_eq!(r.opened(cx, B), ViewMode::List);
    r.run(cx, |e, cx| e.new_tab(Some(Location::parse("C:\\")), cx));
    assert_eq!(r.shown(cx), ViewMode::Photos, "in a new tab too");
    assert_eq!(r.session(cx), [ViewMode::Photos, ViewMode::Photos]);
}

/// The ones chosen in a tab are for all it shows. Those of Settings are only where a folder has no view of its own.
#[gpui_kit::test]
fn columns_as_the_way_folders_open_leave_the_ones_with_a_view_of_their_own(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    open_as(cx, ViewMode::Columns);
    assert_eq!(r.opened(cx, A), ViewMode::Columns);
    r.choose(cx, ViewMode::Photos);
    assert_eq!(r.opened(cx, B), ViewMode::Columns);
    assert_eq!(r.opened(cx, A), ViewMode::Photos);
    r.choose(cx, ViewMode::Columns);
    assert_eq!(r.opened(cx, B), ViewMode::Columns);
    assert_eq!(r.opened(cx, A), ViewMode::Columns, "chosen in the tab");
    // A window that answers a program's dialog has no columns.
    r.run(cx, |e, cx| e.set_choosing(Choosing::Folder, cx));
    assert_eq!(r.opened(cx, C), ViewMode::List);
}

#[gpui_kit::test]
fn another_way_for_folders_to_open_is_every_tabs(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig_restored(cx, &[(A, ViewMode::Columns), (B, ViewMode::Grid)]);
    per_folder(cx, false);
    assert_eq!(r.session(cx), [ViewMode::Columns, ViewMode::Grid]);
    open_as(cx, ViewMode::Photos);
    assert_eq!(r.shown(cx), ViewMode::Photos);
    assert_eq!(r.session(cx), [ViewMode::Photos, ViewMode::Photos]);
    // What is chosen after that is the tab's, and Settings' way stays.
    r.choose(cx, ViewMode::List);
    assert_eq!(r.opened(cx, C), ViewMode::List);
    assert_eq!(r.session(cx), [ViewMode::List, ViewMode::Photos]);
    // Each on its own again, folders open as Settings says where a tab says nothing else.
    r.run(cx, |e, cx| e.select_tab(2, cx));
    per_folder(cx, true);
    assert_eq!(r.shown(cx), ViewMode::Photos);
    assert_eq!(r.opened(cx, A), ViewMode::Photos);
}
