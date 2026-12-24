//! Headless tests of several folders in one tab (`sets.rs`): tiled, put away and brought back, closed, taken out, kept.

use super::fake::*;
use super::*;
use crate::testing;
use glint_model::location::Location;
use glint_model::mosaic::{Rect, Room, Side, Spot};
use gpui_kit::{Entity, TestAppContext};

struct Harness {
    explorer: Entity<Explorer>,
}

impl ExplorerRig for Harness {
    fn explorer(&self) -> &Entity<Explorer> {
        &self.explorer
    }
}

/// A room of 1200 by 600 with nothing between the panes.
const ROOM: Room = Room {
    rect: Rect {
        x: 0.0,
        y: 0.0,
        w: 1200.0,
        h: 600.0,
    },
    gap: 0.0,
    least: 50.0,
    rtl: false,
};

impl Harness {
    /// The folders on screen in reading order, each by its last letter: `ab`.
    fn seen(&self, cx: &TestAppContext) -> String {
        self.read(cx, |e| {
            let name = |pane: usize| e.pane_tab(pane).map(|tab| tab.location.text().into_owned());
            let panes = e.mosaic().panes().into_iter();
            panes.filter_map(name).filter_map(|name| name.chars().last()).collect()
        })
    }

    /// The first list's tabs, those with a set by all of its folders: `a [bc] d`.
    fn listed(&self, cx: &TestAppContext) -> String {
        self.read(cx, |e| {
            let letter = |id: &TabId| e.tab(*id).and_then(|tab| tab.location.text().chars().last());
            let tabs = e
                .panes()
                .get(e.lists()[0])
                .map(|pane| pane.tabs.clone())
                .unwrap_or_default();
            let words = tabs.iter().map(|id| match e.set_of(*id) {
                Some(set) => format!("[{}]", set.laid.panes().iter().filter_map(letter).collect::<String>()),
                None => letter(id).map(String::from).unwrap_or_default(),
            });
            words.collect::<Vec<_>>().join(" ")
        })
    }

    /// The folder with the keyboard, by its last letter.
    fn keyboard(&self, cx: &TestAppContext) -> char {
        self.path(cx).chars().last().unwrap_or('?')
    }

    fn tab_on(&self, cx: &TestAppContext, letter: char) -> TabId {
        self.read(cx, |e| {
            let on = |tab: &&Tab| tab.location.text().ends_with(letter);
            e.tabs().find(on).map(|tab| tab.id).expect("a tab on that folder")
        })
    }

    /// The number of the pane that shows that folder.
    fn pane_on(&self, cx: &TestAppContext, letter: char) -> usize {
        let id = self.tab_on(cx, letter);
        self.read(cx, |e| e.pane_showing(id)).expect("it is on screen")
    }

    fn tile(&self, cx: &mut TestAppContext, letter: char, spot: &Spot<usize>) {
        let id = self.tab_on(cx, letter);
        self.run(cx, |e, cx| e.tile_tab(id, spot, cx));
        self.assert_sound(cx);
    }

    fn act(&self, cx: &mut TestAppContext, f: impl FnOnce(&mut Explorer, &mut gpui_kit::Context<Explorer>)) {
        self.run(cx, f);
        self.assert_sound(cx);
    }

    /// Every tab is in one list or in one set, what is on screen is laid out, and the keyboard is there.
    fn assert_sound(&self, cx: &TestAppContext) {
        self.read(cx, |e| {
            let mut shown = e.on_screen();
            let mut laid = e.mosaic().panes();
            shown.sort_unstable();
            laid.sort_unstable();
            assert_eq!(shown, laid, "what is on screen is laid out");
            assert!(shown.contains(&e.active_pane()), "{} of {shown:?}", e.active_pane());
            let listed = e.lists.iter().flat_map(|&list| e.panes[list].tabs.iter().copied());
            let mut held: Vec<TabId> = Vec::new();
            for lead in listed {
                match e.sets.get(&lead) {
                    Some(set) => {
                        assert!(set.laid.count() > 1 && set.laid.has(lead) && set.laid.has(set.active));
                        held.extend(set.laid.panes());
                    }
                    None => held.push(lead),
                }
            }
            held.sort_unstable();
            let mut all: Vec<TabId> = e.tabs().map(|tab| tab.id).collect();
            all.sort_unstable();
            assert_eq!(held, all, "each tab is in one place, and none is lost");
            for &pane in &shown {
                assert!(e.pane_tab(pane).is_some());
            }
        });
    }
}

/// An explorer with a tab on each of `C:\a`, `C:\b`…, the first in front.
fn harness(cx: &mut TestAppContext, tabs: usize) -> Harness {
    let (explorer, disk, _) = explorer_on_disk(cx);
    for letter in ['a', 'b', 'c', 'd', 'e', 'f'] {
        let path = format!("C:\\{letter}");
        disk.folder(&path, vec![file(&path, "one.png", 1, 1)]);
    }
    let h = Harness { explorer };
    assert!(h.task(cx, |e, cx| {
        e.navigate_task(Location::parse("C:\\a"), NavOptions::default(), cx)
    }));
    for letter in ['b', 'c', 'd', 'e', 'f'].into_iter().take(tabs - 1) {
        h.run(cx, |e, cx| {
            e.new_tab(Some(Location::parse(&format!("C:\\{letter}"))), cx);
        });
    }
    h.act(cx, |e, cx| e.select_tab(1, cx));
    h
}

fn edge(side: Side) -> Spot<usize> {
    Spot::Edge(side)
}

#[gpui_kit::test]
fn a_tab_is_tiled_beside_the_one_in_front(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx, 3);
    h.tile(cx, 'c', &edge(Side::End));
    assert_eq!(
        (h.listed(cx), h.seen(cx), h.keyboard(cx)),
        ("[ac] b".into(), "ac".into(), 'c')
    );
    assert!(h.read(cx, |e| e.is_split() && !e.is_dual()), "one list still");
    // The one beside another pane, and one along a whole side.
    let c = h.pane_on(cx, 'c');
    h.tile(cx, 'b', &Spot::Beside(c, Side::Bottom));
    assert_eq!((h.listed(cx), h.seen(cx)), ("[acb]".into(), "acb".into()));
    let laid = h.read(cx, |e| e.mosaic().laid(&ROOM));
    let b = h.pane_on(cx, 'b');
    assert_eq!(laid.rect_of(b), Some(Rect::new(600.0, 300.0, 600.0, 300.0)));
    // A folder from anywhere is one more.
    h.act(cx, |e, cx| {
        e.tile_folder(Location::parse("C:\\d"), &Spot::Edge(Side::Top), cx);
    });
    assert_eq!((h.listed(cx), h.keyboard(cx)), ("[dacb]".into(), 'd'));
}

#[gpui_kit::test]
fn the_tab_in_front_gives_its_place_to_the_next_and_the_only_one_is_copied(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx, 2);
    h.tile(cx, 'a', &edge(Side::Start));
    assert_eq!(
        (h.listed(cx), h.seen(cx), h.keyboard(cx)),
        ("[ab]".into(), "ab".into(), 'a')
    );
    // The tab of the set over its own folders goes nowhere.
    let lead = h.read(cx, |e| e.lead_of(e.active_tab_id()));
    h.act(cx, |e, cx| e.tile_tab(lead, &Spot::Edge(Side::Top), cx));
    assert_eq!(h.seen(cx), "ab");

    let h = harness(cx, 1);
    h.tile(cx, 'a', &edge(Side::End));
    assert_eq!((h.listed(cx), h.seen(cx)), ("[aa]".into(), "aa".into()));
}

#[gpui_kit::test]
fn a_set_is_put_away_behind_another_tab_and_comes_back_as_it_was(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx, 4);
    h.tile(cx, 'b', &edge(Side::Bottom));
    h.tile(cx, 'c', &edge(Side::End));
    let was = h.read(cx, |e| e.mosaic().laid(&ROOM));
    let b = h.pane_on(cx, 'b');
    h.act(cx, |e, cx| e.focus_pane(b, cx));
    h.act(cx, |e, cx| e.cycle_tab(1, cx));
    assert_eq!((h.seen(cx), h.keyboard(cx)), ("d".into(), 'd'));
    assert!(!h.read(cx, Explorer::is_split));
    h.act(cx, |e, cx| e.cycle_tab(1, cx));
    assert_eq!(
        (h.seen(cx), h.keyboard(cx)),
        ("abc".into(), 'b'),
        "the keyboard is where it was"
    );
    let now = h.read(cx, |e| e.mosaic().laid(&ROOM));
    let rects = |laid: &glint_model::mosaic::Laid<usize>| laid.panes.iter().map(|(_, rect)| *rect).collect::<Vec<_>>();
    assert_eq!(rects(&now), rects(&was));
    // A folder of it is shown with all the others.
    h.act(cx, |e, cx| e.select_tab(2, cx));
    let c = h.tab_on(cx, 'c');
    h.act(cx, |e, cx| e.activate_tab(c, cx));
    assert_eq!((h.seen(cx), h.keyboard(cx)), ("abc".into(), 'c'));
}

#[gpui_kit::test]
fn the_others_go_on_in_their_panes_when_the_tab_of_the_set_is_closed(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx, 4);
    h.tile(cx, 'b', &edge(Side::End));
    h.tile(cx, 'c', &edge(Side::End));
    let (a, b, c) = (h.pane_on(cx, 'a'), h.pane_on(cx, 'b'), h.pane_on(cx, 'c'));
    h.act(cx, |e, cx| e.focus_pane(a, cx));
    h.act(cx, |e, cx| e.close_tab(None, cx));
    assert_eq!(
        (h.listed(cx), h.seen(cx), h.keyboard(cx)),
        ("[bc] d".into(), "bc".into(), 'b')
    );
    assert_eq!(
        (h.pane_on(cx, 'b'), h.pane_on(cx, 'c')),
        (b, c),
        "each keeps its number"
    );
    assert_eq!(h.read(cx, |e| e.lists().to_vec()), [b], "and the list is in b's pane");
    // The last folder of a set is a tab like any other.
    h.act(cx, |e, cx| e.close_pane(c, cx));
    assert_eq!((h.listed(cx), h.seen(cx)), ("b d".into(), "b".into()));
    assert!(!h.read(cx, Explorer::is_split));
    // Both come back where they were.
    h.act(cx, Explorer::reopen_closed_tab);
    assert_eq!((h.listed(cx), h.keyboard(cx)), ("[bc] d".into(), 'c'));
    h.act(cx, Explorer::reopen_closed_tab);
    assert_eq!(
        (h.listed(cx), h.seen(cx), h.keyboard(cx)),
        ("[abc] d".into(), "abc".into(), 'a')
    );
    // Other tabs and new ones go after the set, from any of its panes.
    h.act(cx, |e, cx| e.new_tab(None, cx));
    assert_eq!((h.listed(cx), h.seen(cx)), ("[abc] a d".into(), "a".into()));
}

#[gpui_kit::test]
fn a_set_closes_and_comes_back_as_one_tab(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx, 3);
    h.tile(cx, 'b', &edge(Side::Bottom));
    let lead = h.read(cx, |e| e.lead_of(e.active_tab_id()));
    h.act(cx, |e, cx| e.close_tab(Some(lead), cx));
    assert_eq!((h.listed(cx), h.seen(cx)), ("c".into(), "c".into()));
    h.act(cx, Explorer::reopen_closed_tab);
    assert_eq!(
        (h.listed(cx), h.seen(cx), h.keyboard(cx)),
        ("[ab] c".into(), "ab".into(), 'b')
    );
    // A copy of it has copies of its folders.
    let lead = h.read(cx, |e| e.lead_of(e.active_tab_id()));
    h.act(cx, |e, cx| e.duplicate_tab(lead, cx));
    assert_eq!((h.listed(cx), h.seen(cx)), ("[ab] [ab] c".into(), "ab".into()));
    // The last tab of all stays, a set too.
    for _ in 0..2 {
        h.act(cx, |e, cx| e.close_other_tabs(e.lead_of(e.active_tab_id()), cx));
        let lead = h.read(cx, |e| e.lead_of(e.active_tab_id()));
        h.act(cx, |e, cx| e.close_tab(Some(lead), cx));
        assert_eq!(h.listed(cx), "[ab]");
    }
}

#[gpui_kit::test]
fn a_folder_gets_a_tab_of_its_own_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx, 4);
    h.tile(cx, 'b', &edge(Side::End));
    h.tile(cx, 'c', &edge(Side::End));
    let a = h.pane_on(cx, 'a');
    h.act(cx, |e, cx| e.untile(a, Some(2), cx));
    assert_eq!((h.listed(cx), h.seen(cx)), ("[bc] d a".into(), "bc".into()));
    h.act(cx, |e, cx| {
        e.tile_folder(Location::parse("C:\\e"), &Spot::Edge(Side::Start), cx);
    });
    assert_eq!(h.listed(cx), "[ebc] d a");
    // All of them, in the order they read in, and the one with the keyboard stays.
    let lead = h.read(cx, |e| e.lead_of(e.active_tab_id()));
    h.act(cx, |e, cx| e.split_up(lead, cx));
    assert_eq!(
        (h.listed(cx), h.seen(cx), h.keyboard(cx)),
        ("e b c d a".into(), "e".into(), 'e')
    );
}

#[gpui_kit::test]
fn a_folder_of_a_set_that_is_opened_from_outside_comes_with_the_others(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx, 3);
    h.tile(cx, 'b', &edge(Side::End));
    h.act(cx, |e, cx| e.cycle_tab(1, cx));
    assert_eq!((h.listed(cx), h.seen(cx)), ("[ab] c".into(), "c".into()));
    let folder = LaunchTarget {
        path: Location::parse("C:\\a"),
        select: None,
    };
    h.act(cx, |e, cx| {
        e.open_requested(&[folder], cx);
    });
    assert_eq!(
        (h.listed(cx), h.seen(cx), h.keyboard(cx)),
        ("[ab] c".into(), "ab".into(), 'a')
    );
}

#[gpui_kit::test]
fn a_set_is_tiled_into_another_with_all_of_its_folders(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx, 4);
    h.tile(cx, 'b', &edge(Side::Bottom));
    let set = h.read(cx, |e| e.lead_of(e.active_tab_id()));
    h.act(cx, |e, cx| e.cycle_tab(1, cx));
    assert_eq!((h.listed(cx), h.seen(cx)), ("[ab] c d".into(), "c".into()));
    h.act(cx, |e, cx| e.tile_tab(set, &Spot::Edge(Side::End), cx));
    assert_eq!((h.listed(cx), h.seen(cx)), ("[cab] d".into(), "cab".into()));
}

#[gpui_kit::test]
fn a_second_list_stays_beside_a_set(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx, 3);
    h.act(cx, Explorer::toggle_dual);
    let second = h.read(cx, Explorer::active_pane);
    assert!(h.task(cx, |e, cx| e.navigate_task(
        Location::parse("C:\\f"),
        NavOptions::default(),
        cx
    )));
    assert_eq!(h.seen(cx), "af");
    let a = h.pane_on(cx, 'a');
    h.tile(cx, 'b', &Spot::Beside(a, Side::Bottom));
    assert_eq!((h.listed(cx), h.seen(cx)), ("[ab] c".into(), "abf".into()));
    assert_eq!(h.read(cx, |e| e.lists().to_vec()), [a, second]);
    // Another tab of the first list: the second pane is still where it was.
    h.act(cx, |e, cx| e.cycle_tab(1, cx));
    assert_eq!(h.seen(cx), "cf");
    let half = h.read(cx, |e| e.mosaic().laid(&ROOM)).rect_of(second);
    assert_eq!(half, Some(Rect::new(600.0, 0.0, 600.0, 600.0)));
    h.act(cx, |e, cx| e.cycle_tab(1, cx));
    assert_eq!(h.seen(cx), "abf");
    // The second pane goes and comes back with its tab, and closes with it.
    h.act(cx, Explorer::toggle_dual);
    assert_eq!(h.seen(cx), "ab");
    h.act(cx, Explorer::toggle_dual);
    assert_eq!((h.seen(cx), h.keyboard(cx)), ("abf".into(), 'f'));
    // Its only tab is tiled with the others: the second list is gone.
    let f = h.tab_on(cx, 'f');
    let b = h.pane_on(cx, 'b');
    h.act(cx, |e, cx| e.tile_tab(f, &Spot::Beside(b, Side::End), cx));
    assert_eq!((h.listed(cx), h.seen(cx)), ("[abf] c".into(), "abf".into()));
    assert!(!h.read(cx, Explorer::is_dual));
}

#[gpui_kit::test]
fn the_other_pane_is_the_one_used_before(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx, 3);
    h.tile(cx, 'b', &edge(Side::End));
    h.tile(cx, 'c', &edge(Side::End));
    let (a, b, c) = (h.pane_on(cx, 'a'), h.pane_on(cx, 'b'), h.pane_on(cx, 'c'));
    let other = |cx: &TestAppContext| h.read(cx, |e| e.other_pane(e.active_pane()));
    h.act(cx, |e, cx| e.focus_pane(a, cx));
    assert_eq!(other(cx), Some(c));
    h.act(cx, |e, cx| e.focus_pane(b, cx));
    assert_eq!(other(cx), Some(a));
    h.act(cx, |e, cx| e.close_pane(a, cx));
    assert_eq!(other(cx), Some(c));
    // F6 goes round them in reading order.
    h.act(cx, Explorer::switch_pane);
    assert_eq!(h.keyboard(cx), 'c');
    h.act(cx, Explorer::switch_pane);
    assert_eq!(h.keyboard(cx), 'b');
}

#[gpui_kit::test]
fn sets_are_kept_with_the_session(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx, 4);
    h.tile(cx, 'b', &edge(Side::Bottom));
    h.tile(cx, 'c', &edge(Side::End));
    let session = h.read(cx, Explorer::session_now);
    let list = &session.panes[0];
    assert_eq!(list.paths.len(), 2, "the list has the tab of the set and d");
    assert_eq!(list.sets.as_ref().map(Vec::len), Some(1));
    let was = h.read(cx, |e| {
        e.mosaic()
            .laid(&ROOM)
            .panes
            .iter()
            .map(|(_, rect)| *rect)
            .collect::<Vec<_>>()
    });

    let other = harness(cx, 1);
    assert!(other.run(cx, |e, _| e.restore_session(&session)));
    other.assert_sound(cx);
    assert_eq!(
        (other.listed(cx), other.seen(cx), other.keyboard(cx)),
        ("[abc] d".into(), "abc".into(), 'c')
    );
    let now = other.read(cx, |e| {
        e.mosaic()
            .laid(&ROOM)
            .panes
            .iter()
            .map(|(_, rect)| *rect)
            .collect::<Vec<_>>()
    });
    assert_eq!(now, was);
    assert_eq!(other.read(cx, Explorer::session_now), session);
    // In a workspace as well.
    let (session, scrolls) = h.read(cx, Explorer::workspace_layout);
    let workspace = glint_model::store::Workspace {
        session,
        scrolls,
        ..Default::default()
    };
    let third = harness(cx, 2);
    assert!(third.run(cx, |e, cx| e.apply_workspace(&workspace, cx)));
    third.assert_sound(cx);
    assert_eq!((third.listed(cx), third.seen(cx)), ("[abc] d".into(), "abc".into()));
}

/// Bug: the tabs that a workspace had no place for were gone for good.
#[gpui_kit::test]
fn tabs_that_a_workspace_closes_can_come_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx, 1);
    let (session, scrolls) = h.read(cx, Explorer::workspace_layout);
    let workspace = glint_model::store::Workspace {
        session,
        scrolls,
        ..Default::default()
    };
    let h = harness(cx, 4);
    h.act(cx, |e, cx| e.select_tab(3, cx));
    h.tile(cx, 'd', &edge(Side::End));
    assert_eq!(h.listed(cx), "a b [cd]");
    h.act(cx, |e, cx| assert!(e.apply_workspace(&workspace, cx)));
    assert_eq!(h.listed(cx), "a");
    h.act(cx, Explorer::reopen_closed_tab);
    assert_eq!((h.listed(cx), h.seen(cx)), ("a [cd]".into(), "cd".into()));
    h.act(cx, Explorer::reopen_closed_tab);
    assert_eq!((h.listed(cx), h.keyboard(cx)), ("a b [cd]".into(), 'b'));

    // Of a group that the workspace takes one folder of, the other one can.
    let h = harness(cx, 2);
    h.tile(cx, 'b', &edge(Side::End));
    assert_eq!(h.listed(cx), "[ab]");
    h.act(cx, |e, cx| assert!(e.apply_workspace(&workspace, cx)));
    assert_eq!(h.listed(cx), "a");
    h.act(cx, Explorer::reopen_closed_tab);
    assert_eq!((h.listed(cx), h.keyboard(cx)), ("b a".into(), 'b'));
}

/// After a start, only the tabs on screen have opened their folder.
#[gpui_kit::test]
fn a_workspace_closes_no_tab_that_it_has_too(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx, 4);
    h.act(cx, |e, cx| e.select_tab(3, cx));
    h.tile(cx, 'd', &edge(Side::End));
    h.act(cx, |e, cx| e.select_tab(1, cx));
    let (session, scrolls) = h.read(cx, Explorer::workspace_layout);
    let workspace = glint_model::store::Workspace {
        session,
        scrolls,
        ..Default::default()
    };
    let h = harness(cx, 1);
    assert!(h.run(cx, |e, _| e.restore_session(&workspace.session)));
    h.act(cx, |e, cx| assert!(e.apply_workspace(&workspace, cx)));
    assert_eq!(h.listed(cx), "a b [cd]");
    assert!(!h.read(cx, Explorer::can_reopen_tab), "nothing closed");
    // The one on screen had not opened its folder either, and does now.
    assert!(h.read(cx, |e| e.active_tab().is_some_and(|tab| tab.ready)));
}

#[gpui_kit::test]
fn a_set_closed_before_a_restart_comes_back_as_it_was(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx, 4);
    h.tile(cx, 'b', &edge(Side::Bottom));
    h.tile(cx, 'c', &edge(Side::End));
    let laid = h.read(cx, |e| {
        e.mosaic()
            .laid(&ROOM)
            .panes
            .iter()
            .map(|(_, rect)| *rect)
            .collect::<Vec<_>>()
    });
    // First a folder of it, which has no set to go back to after a restart, then what is left of it.
    h.act(cx, |e, cx| e.close_tab(None, cx));
    let lead = h.read(cx, |e| e.lead_of(e.active_tab_id()));
    h.act(cx, |e, cx| e.close_tab(Some(lead), cx));
    assert_eq!(h.listed(cx), "d");
    let closed = h.read(cx, Explorer::closed_kept);

    let other = harness(cx, 1);
    other.act(cx, |e, cx| e.remember_closed_tabs(&closed, cx));
    other.act(cx, Explorer::reopen_closed_tab);
    assert_eq!((other.listed(cx), other.seen(cx)), ("[ab] a".into(), "ab".into()));
    other.act(cx, Explorer::reopen_closed_tab);
    // At the place it had, which is right after the set here.
    assert_eq!((other.listed(cx), other.seen(cx)), ("[ab] c a".into(), "c".into()));
    // One closed whole is laid out as it was.
    h.act(cx, Explorer::reopen_closed_tab);
    h.act(cx, Explorer::reopen_closed_tab);
    assert_eq!(h.listed(cx), "[abc] d");
    let lead = h.read(cx, |e| e.lead_of(e.active_tab_id()));
    h.act(cx, |e, cx| e.close_tab(Some(lead), cx));
    let closed = h.read(cx, Explorer::closed_kept);
    other.act(cx, |e, cx| e.remember_closed_tabs(&closed, cx));
    other.act(cx, Explorer::reopen_closed_tab);
    assert_eq!((other.seen(cx), other.keyboard(cx)), ("abc".into(), 'c'));
    let again = other.read(cx, |e| {
        e.mosaic()
            .laid(&ROOM)
            .panes
            .iter()
            .map(|(_, rect)| *rect)
            .collect::<Vec<_>>()
    });
    assert_eq!(again, laid);
}

/// Whatever is done, no tab is lost or shown twice, and what is on screen is laid out.
#[gpui_kit::test]
fn nothing_done_to_sets_loses_a_tab(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for seed in 0..12 {
        do_at_random(cx, seed);
    }
}

/// Does all that can be done to tabs and panes, in an order that `seed` gives and that is the same every time.
fn do_at_random(cx: &mut TestAppContext, mut seed: u32) {
    let (first, h) = (seed, harness(cx, 5));
    let mut next = |below: usize| {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        (seed >> 16) as usize % below
    };
    for step in 0..300 {
        let mut ids: Vec<TabId> = h.read(cx, |e| e.tabs().map(|tab| tab.id).collect());
        ids.sort_unstable();
        let shown = h.read(cx, Explorer::on_screen);
        let (id, pane) = (ids[next(ids.len())], shown[next(shown.len())]);
        let side = Side::ALL[next(4)];
        let spot = if next(2) == 0 {
            Spot::Edge(side)
        } else {
            Spot::Beside(pane, side)
        };
        let place = next(4);
        let what = next(14);
        h.run(cx, |e, cx| match what {
            0..=2 => e.tile_tab(id, &spot, cx),
            3 if ids.len() < 12 => e.tile_folder(Location::parse("C:\\f"), &spot, cx),
            4 => e.untile(pane, Some(place), cx),
            5 => e.close_pane(pane, cx),
            6 => e.reopen_closed_tab(cx),
            7 => e.toggle_dual(cx),
            8 => e.cycle_tab(1, cx),
            9 => e.close_tab(None, cx),
            10 => e.split_up(e.lead_of(id), cx),
            11 => e.move_tab_to_other_pane(id, cx),
            12 => e.activate_tab(id, cx),
            13 if step % 5 == 0 => e.close_side(pane, cx),
            _ => {
                let mut mosaic = e.mosaic().clone();
                if mosaic.move_to(pane, &spot) {
                    e.set_mosaic(mosaic, cx);
                }
            }
        });
        let said = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| h.assert_sound(cx)));
        assert!(
            said.is_ok(),
            "{first}, step {step}: {what} with {id}, pane {pane}, {spot:?}"
        );
    }
    // Whatever came of it, the session has it all. (How much room each has is kept to four places, so another rounding
    // can come of it. Folders of the two lists of dual-pane view that were mixed on screen come back each with its list.)
    let session = h.read(cx, Explorer::session_now);
    let other = harness(cx, 1);
    assert!(other.run(cx, |e, _| e.restore_session(&session)));
    other.assert_sound(cx);
    let kept = |h: &Harness, cx: &TestAppContext| {
        let session = h.read(cx, Explorer::session_now);
        let panes = session.panes.iter().map(|pane| (pane.paths.clone(), pane.active));
        let mut on_screen: Vec<char> = h.seen(cx).chars().collect();
        if session.dual {
            on_screen.sort_unstable();
        }
        (h.listed(cx), on_screen, session.active_pane, panes.collect::<Vec<_>>())
    };
    assert_eq!(kept(&other, cx), kept(&h, cx), "{first}");
}

#[gpui_kit::test]
fn the_tab_somebody_came_from_is_the_first_of_the_others(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx, 4);
    let on = |ids: Vec<TabId>, cx: &TestAppContext| {
        let letter = |id: TabId| h.read(cx, |e| e.tab(id).and_then(|tab| tab.location.text().chars().last()));
        ids.into_iter().filter_map(letter).collect::<String>()
    };
    let others = |cx: &TestAppContext| on(h.read(cx, Explorer::other_tabs), cx);
    let came_from = |cx: &TestAppContext| on(h.read(cx, Explorer::came_from).into_iter().collect(), cx);
    for (tab, left) in [(1, "dcb"), (2, "adc"), (4, "bac")] {
        h.act(cx, |e, cx| e.select_tab(tab, cx));
        assert_eq!(others(cx), left);
    }
    // One that is closed is nowhere to go back to: the one before it is.
    let d = h.tab_on(cx, 'd');
    h.act(cx, |e, cx| e.close_tab(Some(d), cx));
    assert_eq!(came_from(cx), "b");
    // Those of a set are each found, but for the set in front.
    h.act(cx, |e, cx| e.select_tab(1, cx));
    h.tile(cx, 'c', &edge(Side::End));
    assert_eq!((h.listed(cx).as_str(), others(cx).as_str()), ("[ac] b", "b"));
    h.act(cx, |e, cx| e.select_tab(2, cx));
    assert_eq!((others(cx).as_str(), came_from(cx).as_str()), ("ca", "c"));
    // The other pane's tabs count while it is on screen.
    h.act(cx, Explorer::toggle_dual);
    h.act(cx, |e, cx| e.focus_pane(e.lists()[0], cx));
    assert_eq!(h.read(cx, |e| e.other_tabs().len()), 3);
    // Going to a pane leaves the tab of the other one. The second pane began on the folder of the first.
    assert_eq!(came_from(cx), "b");
    h.act(cx, Explorer::toggle_dual);
    assert_eq!(h.read(cx, |e| e.other_tabs().len()), 2);
}

#[gpui_kit::test]
fn any_closed_tab_can_come_back_and_the_newest_is_still_the_next(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx, 4);
    for letter in ['a', 'b', 'c'] {
        let id = h.tab_on(cx, letter);
        h.act(cx, |e, cx| e.close_tab(Some(id), cx));
    }
    let oldest = h.read(cx, |e| e.closed_tabs().last().map(|(id, _)| id));
    h.act(cx, |e, cx| e.reopen_closed(oldest.expect("three are closed"), cx));
    assert_eq!((h.listed(cx), h.keyboard(cx)), ("a d".into(), 'a'));
    h.act(cx, Explorer::reopen_closed_tab);
    assert_eq!(h.keyboard(cx), 'c');
}
