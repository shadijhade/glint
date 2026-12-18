//! Tests of how wide a menu is and what fits in it: its rows decide, and the head, the badges and the labels' dots take what
//! they are given.

use super::spec::{Entry, Head, Node, Run, Tone};
use super::tests_view::{Rig, badge, entry, head, item, menu_with, rig};
use crate::kit::menu_max_height;
use crate::kit::prelude::*;
use crate::testing;
use gpui_kit::TestAppContext;
use gpui_kit::test::{TestQueryExt as _, TestWindowExt};

impl Rig {
    fn place_of(&mut self, label: &str) -> Bounds<Pixels> {
        self.visual.update(|window, _| window.find_by_label(label).bounds())
    }

    fn menu(&mut self) -> Bounds<Pixels> {
        self.place_of("Item menu")
    }
}

/// A head that says more than any menu has room for.
fn wordy() -> Head {
    Head {
        title: "A name that is so long that it would fill the whole window if it were let.txt".into(),
        facts: vec![
            "Folder".into(),
            "404 files".into(),
            "149 MB".into(),
            "2.1 GB of developer junk".into(),
        ],
        badges: vec![
            badge("In use by a program with a long name", Tone::Warn, Run::Nothing),
            badge("From a.very.long.host.name.example.com", Tone::Warn, Run::Nothing),
            badge("Signed by somebody else entirely", Tone::Good, Run::Nothing),
        ],
        changed: Some("Changed Dec 2, 2026 5:51 PM".into()),
        ..head(vec![])
    }
}

#[gpui_kit::test]
fn what_the_head_says_never_makes_the_menu_wider(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut short = rig(cx, menu_with(head(vec![])));
    let width = short.menu().size.width;
    // What is found out while it is open changes nothing either.
    short
        .view
        .update(&mut short.visual, |view, cx| view.set_head(wordy(), cx));
    short.frame();
    assert_eq!(short.menu().size.width, width);
    drop(short);
    let mut long = rig(cx, menu_with(wordy()));
    let menu = long.menu();
    assert_eq!(menu.size.width, width);
    // The badges it draws are inside it, the last one cut or standing for the rest.
    for drawn in ["In use by a program with a long name", "+2"] {
        let badge = long.place_of(drawn);
        assert!(
            badge.left() >= menu.left() && badge.right() <= menu.right(),
            "{drawn}: {badge:?}"
        );
    }
}

#[gpui_kit::test]
fn the_rows_make_it_as_wide_as_they_need_up_to_a_limit_and_a_flyout_changes_nothing(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let nodes = |words: &str| {
        let mut nodes = menu_with(head(vec![]));
        nodes.push(item(words));
        nodes.push(Node::Menu {
            label: "More".into(),
            icon: None,
            disabled: false,
            items: vec![item("A row of the flyout that is longer than every row of its menu")],
        });
        nodes
    };
    let mut narrow = rig(cx, nodes("Open"));
    let narrowest = narrow.menu().size.width;
    narrow.press("end");
    narrow.press("right");
    assert!(narrow.place_of("More ›").size.width > narrowest);
    assert_eq!(narrow.menu().size.width, narrowest);
    drop(narrow);
    let mut long = rig(cx, nodes("Verschieben oder kopieren nach"));
    let wide = long.menu().size.width;
    assert!(wide > narrowest, "{wide:?}");
    drop(long);
    let mut endless = rig(cx, nodes(&"no end ".repeat(30)));
    let widest = endless.menu().size.width;
    assert!(widest > wide && widest < px(400.), "{widest:?}");
}

#[gpui_kit::test]
fn dots_that_dont_fit_in_a_line_go_on_in_the_next(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let dots = |count: usize| {
        let mut nodes = menu_with(head(vec![]));
        let dots = (0..count).map(|i| entry(&format!("Label {i}"))).collect();
        nodes.insert(2, Node::Swatches(dots));
        nodes
    };
    let mut few = rig(cx, dots(8));
    let (first, last) = (few.place_of("Label 0"), few.place_of("Label 7"));
    assert_eq!(first.top(), last.top(), "eight are one line");
    let width = few.menu().size.width;
    drop(few);
    // As many as Settings lets a person have, and "No label".
    let mut many = rig(cx, dots(33));
    let menu = many.menu();
    assert_eq!(menu.size.width, width);
    for i in 0..33 {
        let dot = many.place_of(&format!("Label {i}"));
        assert!(dot.left() >= menu.left() && dot.right() <= menu.right(), "{i}: {dot:?}");
        assert!(dot.bottom() <= many.place_of("Open").top(), "{i} is above the rows");
    }
}

#[gpui_kit::test]
fn at_every_text_size_and_in_small_windows_it_keeps_its_height_and_its_rows(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut nodes = menu_with(wordy());
    nodes.insert(
        2,
        Node::Swatches((0..8).map(|i| entry(&format!("Label {i}"))).collect()),
    );
    nodes.extend((0..20).map(|i| item(&format!("Row {i}"))));
    let mut rig = rig(cx, nodes);
    // The last is what a small window has left with the interface at 200%.
    for (width, height) in [(1000., 700.), (613., 385.), (416., 180.)] {
        for rem in [14., 16., 18.] {
            rig.visual.simulate_resize(size(px(width), px(height)));
            rig.visual.update(|window, _| window.set_rem_size(px(rem)));
            rig.press("home");
            rig.frame();
            let cap = rig.visual.update(|window, _| menu_max_height(window));
            let menu = rig.menu();
            assert!(
                menu.size.height <= cap + px(1.),
                "{width}x{height} at {rem}: {menu:?}, at most {cap:?}"
            );
            rig.press("end");
            rig.frame();
            let row = rig.place_of("Row 19");
            assert!(
                row.top() >= menu.top() && row.bottom() <= menu.bottom(),
                "{width}x{height} at {rem}: {row:?} in {menu:?}"
            );
            assert_eq!(
                rig.drawn(&wordy().title),
                height > 300.,
                "{width}x{height}: the head gives way to the rows"
            );
        }
    }
}

#[gpui_kit::test]
fn a_name_shortened_in_a_row_is_said_and_found_in_full(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let full = "Copy to “Northern Lights Festival” in the other pane";
    let row: Entry = Entry {
        label: "Copy to “Northern Li…estival” in the other pane".into(),
        ..entry("Copy")
    }
    .in_full(full.into());
    let mut rig = rig(cx, vec![item("Open"), Node::Item(row)]);
    assert!(rig.drawn(full), "a screen reader says all of it");
    rig.type_text("lights fest");
    assert_eq!(rig.found().len(), 1, "{:?}", rig.found());
    assert!(rig.drawn(full));
}

#[gpui_kit::test]
fn a_frame_of_the_menu_draws_what_the_one_before_drew(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, menu_with(wordy()));
    let first = rig.menu();
    rig.visual.update(TestWindowExt::render_frame);
    assert_eq!(rig.menu(), first, "nothing settles later");
}
