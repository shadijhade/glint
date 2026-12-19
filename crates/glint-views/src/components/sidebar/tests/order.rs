//! The sidebar's order: sections and pinned places dragged to another's place, and moved from their menus.

use super::*;
use crate::components::menus::SidebarSeat;
use glint_model::store::SavedSearch;

const PHOTOS: &str = r"\\nas\photos";
const MUSIC: &str = r"\\nas\music";
const WORK: &str = r"D:\Work";

impl World {
    /// The sections, top to bottom.
    pub(super) fn titles(&mut self) -> Vec<String> {
        let names = self.names().into_iter();
        names
            .filter_map(|name| name.strip_prefix("# ").map(str::to_owned))
            .collect()
    }

    /// The order of the sections as the settings keep it.
    pub(super) fn order(&mut self) -> Vec<String> {
        self.cx.update(|_, cx| state::settings(cx).sidebar_order.clone())
    }

    /// The pinned places, in the order they are kept.
    pub(super) fn pinned(&mut self) -> Vec<String> {
        let pinned = self
            .cx
            .update(|_, cx| persistence::app(cx).expect("a saved state").pinned.clone());
        pinned.iter().map(|place| place.text().into_owned()).collect()
    }

    /// Drags the title or the place with the key `from` to the middle of the one with the key `to`.
    fn drag_to(&mut self, from: &str, to: &str) {
        let kind = |key: &str| if key.starts_with("h:") { "heading" } else { "place" };
        let (from, to) = (self.drawn(kind(from), from), self.drawn(kind(to), to));
        self.cx.update(|window, cx| window.drag(from.center(), to.center(), cx));
        self.cx.run_until_parked();
        self.frame();
    }

    /// Where the place with the key `key` is in the sidebar, as its menu is told.
    fn seat_of(&mut self, key: &str) -> SidebarSeat {
        let ix = self.row_of(key);
        self.right_click(("place", ix));
        let Some(SidebarRequest::ContextMenu { seat, .. }) = self.requests.borrow().last().cloned() else {
            panic!("no menu was asked for");
        };
        seat
    }
}

/// The world with something in Pinned, Network and Searches too.
pub(super) fn full(cx: &mut TestAppContext) -> World {
    let mut w = world(cx);
    for place in [DOCS, WORK, PHOTOS, MUSIC] {
        w.pin(place);
    }
    w.cx.update(|_, cx| {
        persistence::update_app(cx, |app| {
            app.toggle_saved_search(SavedSearch {
                query: "invoice".into(),
                folder: Location::default(),
            });
        });
    });
    w.tiles(true);
    w.frame();
    assert_eq!(w.titles(), ["Quick access", "Pinned", "This PC", "Network", "Searches"]);
    w
}

#[gpui_kit::test]
fn a_section_dragged_by_its_title_takes_the_place_of_the_one_it_is_dropped_on(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut w = full(cx);
    // From above it goes below, wherever in the section it is dropped.
    w.drag_to("h:Pinned", "p:C:\\");
    assert_eq!(w.titles(), ["Quick access", "This PC", "Pinned", "Network", "Searches"]);
    assert_eq!(
        w.order()[..3],
        ["quickAccess", "thisPc", "pinned"],
        "the settings keep it"
    );
    // From below it goes above.
    w.drag_to("h:Searches", "h:Quick access");
    assert_eq!(w.titles(), ["Searches", "Quick access", "This PC", "Pinned", "Network"]);
    // Below them all is the end.
    let (from, end) = (w.drawn("heading", "h:Searches").center(), w.bounds_of("places"));
    let below = point(from.x, end.bottom() - px(2.));
    w.cx.update(|window, cx| window.drag(from, below, cx));
    w.cx.run_until_parked();
    assert_eq!(w.titles(), ["Quick access", "This PC", "Pinned", "Network", "Searches"]);
    w.drag_to("h:Pinned", "h:This PC");
    assert_eq!(w.titles(), ["Quick access", "Pinned", "This PC", "Network", "Searches"]);
    // A press that moves no further than a press does folds the section, as ever.
    w.click("Pinned");
    assert_eq!(w.folded(), ["Pinned"]);
}

#[gpui_kit::test]
fn a_title_dropped_on_its_own_section_or_outside_stays_where_it_is(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut w = full(cx);
    w.drag_to("h:This PC", "p:C:\\");
    let from = w.drawn("heading", "h:This PC").center();
    w.cx.update(|window, cx| window.drag(from, point(px(-20.), px(-20.)), cx));
    w.cx.run_until_parked();
    assert_eq!(w.order(), Vec::<String>::new());
    assert_eq!(w.path(), HOME, "and what it names isn't opened");
}

#[gpui_kit::test]
fn a_titles_menu_moves_its_section_past_the_next_one_that_is_there(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut w = full(cx);
    let moves = |w: &mut World| -> Vec<String> {
        let rows = w.title_rows().into_iter().map(|(_, name, _)| name);
        rows.filter(|name| name.starts_with("Move")).collect()
    };
    w.cursor_on("h:Network");
    w.press("menu");
    w.frame();
    assert_eq!(moves(&mut w), ["Move up", "Move down"]);
    // Linux, the labels and the tags would follow, but they aren't there.
    w.choose("Move down");
    assert_eq!(w.titles(), ["Quick access", "Pinned", "This PC", "Searches", "Network"]);
    // The keyboard goes along, and what can't be isn't offered.
    assert_eq!(w.cursor_row().as_deref(), Some("h:Network"));
    w.press("menu");
    w.frame();
    assert_eq!(moves(&mut w), ["Move up"]);
    w.choose("Move up");
    assert_eq!(w.titles(), ["Quick access", "Pinned", "This PC", "Network", "Searches"]);
    w.cursor_on("h:Quick access");
    w.press("menu");
    w.frame();
    assert_eq!(moves(&mut w), ["Move down"]);
}

/// Word moves a paragraph with the same keys.
#[gpui_kit::test]
fn alt_shift_and_an_arrow_put_the_row_the_keyboard_is_on_elsewhere(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut w = full(cx);
    w.cursor_on("h:This PC");
    w.press("alt-shift-down");
    w.press("alt-shift-down");
    w.press("alt-shift-down");
    assert_eq!(
        w.titles(),
        ["Quick access", "Pinned", "Network", "Searches", "This PC"],
        "and no further than the end"
    );
    assert_eq!(w.cursor_row().as_deref(), Some("h:This PC"), "the keyboard goes along");
    w.press("alt-shift-up");
    assert_eq!(w.titles().last().map(String::as_str), Some("Searches"));
    w.cursor_on(&format!("p:{WORK}"));
    w.press("alt-shift-up");
    assert_eq!(w.pinned()[..2], [WORK, DOCS]);
    assert_eq!(w.cursor_row(), Some(format!("p:{WORK}")));
    // A drive stays where it is.
    w.cursor_on("p:C:\\");
    let before = w.names();
    w.press("alt-shift-down");
    assert_eq!(w.names(), before);
}

/// The keyboard doesn't land on the labels' title, as there is nothing to fold.
#[gpui_kit::test]
fn a_labels_menu_is_its_titles(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut w = full(cx);
    w.set_labels(vec![mark_label("Important", 0x00ef_4444, &[])]);
    w.cursor_on("l:Important");
    w.press("menu");
    w.frame();
    w.choose("Move up");
    assert_eq!(
        w.titles(),
        ["Quick access", "Pinned", "This PC", "Labels", "Network", "Searches"]
    );
}

#[gpui_kit::test]
fn a_pinned_place_is_put_elsewhere_among_those_of_its_section(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut w = full(cx);
    let pin = |path: &str| format!("p:{path}");
    let place = |path: &str| Some(Location::parse(path));
    // Its menu is told what is next to it: the pinned places of this PC, and those of others apart.
    let documents = w.rows().iter().rposition(|r| r.key() == pin(DOCS)).expect("a row");
    w.right_click(("place", documents));
    assert!(matches!(
        w.requests.borrow().last(),
        Some(SidebarRequest::ContextMenu { seat, .. }) if seat.above.is_none() && seat.below == place(WORK)
    ));
    let seat = w.seat_of(&pin(WORK));
    assert_eq!((seat.above, seat.below), (place(DOCS), None));
    let seat = w.seat_of(&pin(PHOTOS));
    assert_eq!((seat.above, seat.below), (None, place(MUSIC)));
    let seat = w.seat_of("p:C:\\");
    assert_eq!((seat.above, seat.below), (None, None), "a drive stands where it stands");

    w.drag_to(&pin(MUSIC), &pin(PHOTOS));
    assert_eq!(w.pinned(), [DOCS, WORK, MUSIC, PHOTOS]);
    // Not among those of another section, and a place that nobody pinned isn't dragged at all.
    w.drag_to(&pin(WORK), &pin(PHOTOS));
    w.drag_to("p:C:\\", "p:E:\\");
    assert_eq!(w.pinned(), [DOCS, WORK, MUSIC, PHOTOS]);
    assert_eq!(w.order(), Vec::<String>::new());
}

/// A drag that is under way shows where it would land, and nothing is left of that after it.
#[gpui_kit::test]
fn a_line_shows_where_a_dragged_title_would_land(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut w = full(cx);
    let (from, over) = (
        w.drawn("heading", "h:Pinned").center(),
        w.drawn("place", "p:C:\\").center(),
    );
    let mark = |w: &mut World| {
        w.sidebar.update(&mut w.cx, |sidebar, cx| {
            let t = theme::tokens(cx).clone();
            sidebar.landing_mark(&t, cx).is_some()
        })
    };
    assert!(!mark(&mut w));
    w.cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
    for at in [from + point(px(0.), px(8.)), over, over + point(px(1.), px(0.))] {
        w.cx.simulate_mouse_move(at, Some(MouseButton::Left), Modifiers::default());
        w.frame();
    }
    assert!(mark(&mut w));
    w.cx.simulate_mouse_up(point(px(-20.), px(-20.)), MouseButton::Left, Modifiers::default());
    w.frame();
    assert!(!mark(&mut w));
    assert_eq!(w.order(), Vec::<String>::new());
}
