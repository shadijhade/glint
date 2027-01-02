//! The sidebar that opens on hover: what is in its strip, and that nothing moves as it opens.

use super::order::full;
use super::*;
use crate::components::preview;
use crate::components::slim::{STRIP, Slim};

/// The room beside a row, on both sides.
const BESIDE: Pixels = px(16.);

impl World {
    /// Has the sidebar be that far open, from its strip (0) to all of it (1), at the side that reading starts from or at
    /// the other.
    fn opens(&mut self, open: f32, at_start: bool) {
        let whole = self.cx.update(|window, _| window.viewport_size().width);
        let strip = STRIP.to_pixels(px(16.));
        let slim = Slim {
            whole,
            now: strip + (whole - strip) * open,
            open,
            at_start,
        };
        self.sidebar.update(&mut self.cx, |sidebar, cx| {
            sidebar.slim().set(Some(slim));
            cx.notify();
        });
        self.frame();
    }

    /// Turns on the setting that the sidebar opens on hover.
    fn opens_on_hover(&mut self) {
        self.cx
            .update(|_, cx| state::update(cx, |s| s.rail.opens_on_hover = true));
        self.cx.run_until_parked();
        self.frame();
    }

    /// Where the rows are that are icons with words beside them: their keys and their places.
    fn icon_rows(&mut self) -> Vec<(String, Bounds<Pixels>)> {
        let rows = self.rows();
        let kinds = rows.iter().enumerate().filter_map(|(ix, row)| {
            let kind = match row {
                Row::Place(_) => "place",
                Row::Folder(_) => "folder",
                Row::Search(_) => "search",
                _ => return None,
            };
            Some((kind, ix, row.key()))
        });
        let kinds: Vec<_> = kinds.collect();
        kinds
            .into_iter()
            .map(|(kind, ix, key)| (key, self.bounds_of((kind, ix))))
            .collect()
    }
}

#[gpui_kit::test]
fn every_row_keeps_its_place_as_the_sidebar_opens_and_only_its_end_goes_with_the_edge(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut w = full(cx);
    w.opens_on_hover();
    w.cursor_on(&format!("p:{HOME}"));
    w.press("right");
    w.settle(|w| w.names().contains(&"> Documents".to_string()));
    for at_start in [true, false] {
        w.opens(0., at_start);
        let strip = w.icon_rows();
        assert!(strip.len() > 8, "{strip:?}");
        for (key, row) in &strip {
            assert_eq!(row.size.width, px(48.) - BESIDE, "{key} is an icon wide");
        }
        for open in [0.5, 1.] {
            w.opens(open, at_start);
            for ((key, before), (_, now)) in strip.iter().zip(w.icon_rows()) {
                assert_eq!(
                    (now.origin, now.size.height),
                    (before.origin, before.size.height),
                    "{key} at {open}"
                );
                assert!(now.size.width > before.size.width, "{key} at {open}");
            }
        }
        let whole = w.cx.update(|window, _| window.viewport_size().width);
        for (key, row) in w.icon_rows() {
            assert_eq!(row.size.width, whole - BESIDE, "{key} once it is open");
        }
    }
}

#[gpui_kit::test]
fn the_strip_offers_the_places_and_nothing_that_is_beside_them(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut w = full(cx);
    w.cx.update(|_, cx| state::update(cx, |s| s.labels = vec![mark_label("Urgent", 0xef_44_44, &[])]));
    w.opens_on_hover();
    // What is pressed in the places' rows and beside the titles, and the labels' dots, each with what the pointer is on.
    let buttons = [
        ("Fold Quick access", ("heading", w.row_of("h:Quick access"))),
        ("Eject Photos (E:)", ("place", w.row_of("p:E:\\"))),
        ("Remove the saved search “invoice”", ("search", w.row_of("s:\ninvoice"))),
        ("Label Urgent", ("label", w.row_of("l:Urgent"))),
    ];
    for (open, seen) in [(1., true), (0.5, true), (0., false)] {
        w.opens(open, true);
        for (button, on) in buttons {
            let at = w.bounds_of(on).center();
            w.cx.simulate_mouse_move(at, None, Modifiers::default());
            let shows = testing::element(&mut w.cx, button).is_some_and(|button| button.visible());
            assert_eq!(shows, seen, "{button} at {open}");
        }
    }
    // The places are there, by their names, and a press opens them.
    let documents = w.row_of(&format!("p:{DOCS}"));
    w.cx.update(|window, cx| window.click(("place", documents), cx));
    w.settle(|w| w.path() == DOCS && !w.tab_loading());
}

#[gpui_kit::test]
fn there_are_no_tiles_while_the_sidebar_opens_on_hover(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut w = world(cx);
    w.pin("D:\\Work");
    w.cx.update(|_, cx| state::update(cx, |s| s.pinned.tiles = true));
    w.tiles(true);
    for place in ["Home", "Work"] {
        assert_eq!(w.expanded(place), None, "{place} is a tile");
    }
    w.opens_on_hover();
    w.opens(1., true);
    for place in ["Home", "Work"] {
        assert_eq!(
            w.expanded(place),
            Some(false),
            "{place} is a row, which opens its folders"
        );
    }
    assert!(!w.has("Show Quick access as a list") && !w.has("Show Quick access as tiles"));
    assert!(!w.has("Show Pinned as a list") && !w.has("Show Pinned as tiles"));
    // The setting is kept for a sidebar that stays open.
    w.cx.update(|_, cx| state::update(cx, |s| s.rail.opens_on_hover = false));
    w.cx.run_until_parked();
    w.sidebar.update(&mut w.cx, |sidebar, _| sidebar.slim().set(None));
    w.frame();
    assert_eq!(w.expanded("Home"), None);
}

#[gpui_kit::test]
fn in_arabic_the_strip_is_the_right_end_of_the_sidebar(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = full(cx);
    testing::set_rtl(true);
    w.opens_on_hover();
    let whole = w.cx.update(|window, _| window.viewport_size().width);
    for at_start in [true, false] {
        for open in [0., 0.5, 1.] {
            w.opens(open, at_start);
            for (key, row) in w.icon_rows() {
                assert_eq!(row.right(), whole - BESIDE / 2., "{key} at {open}");
            }
            let workspaces = w.bounds_of("workspaces");
            assert_eq!(workspaces.right(), whole - BESIDE / 2., "at {open}");
        }
    }
    testing::set_rtl(false);
}

/// The preview was moved to the sidebar's foot before: it is beside the files now, and nothing offers to move it.
#[gpui_kit::test]
fn the_preview_has_one_place_to_be_while_the_sidebar_opens_on_hover(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut w = world(cx);
    w.cx.update(|_, cx| preview::move_pane(cx));
    assert!(w.cx.update(|_, cx| preview::is_in_sidebar(cx)));
    w.opens_on_hover();
    let kept = w.cx.update(|_, cx| state::settings(cx).clone());
    assert!(!w.cx.update(|_, cx| preview::is_in_sidebar(cx)));
    w.cx.update(|_, cx| preview::move_pane(cx));
    assert_eq!(w.cx.update(|_, cx| state::settings(cx).clone()), kept);
    w.opens(1., true);
    let places = w.bounds_of("places");
    let below = point(places.center().x, places.bottom() - px(4.));
    w.cx.simulate_mouse_down(below, MouseButton::Right, Modifiers::default());
    w.cx.simulate_mouse_up(below, MouseButton::Right, Modifiers::default());
    w.frame();
    let names: Vec<String> = w.title_rows().into_iter().map(|(_, name, _)| name).collect();
    let on_hover = "Expand the sidebar on hover";
    let pins = "Add File Explorer's pins";
    assert_eq!(names, ["Edit sidebar", on_hover, pins, "Add a connection"]);
}
