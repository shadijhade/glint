//! The menu of what stands on a page: of rows, of tiles and of files among the facts.

use super::*;
use crate::plugins::fake::GONE;
use crate::testing::{by_id, click, click_label, element, frames, notices, press};
use glint_core::plugins::Act;
use glint_model::location::Location;
use gpui_kit::test::TestQueryExt as _;
use gpui_kit::{Modifiers, MouseButton, Role};

const FILES: &str = r#"[{"id": "files", "table": {
    "columns": ["Name", {"title": "Size", "kind": "size"}],
    "rows": [
        [{"file": "b.txt", "path": "C:\\Data\\b.txt"}, 2048],
        [{"file": "Old", "isFolder": true, "path": "C:\\Data\\Old"}, null],
        [{"file": "setup.exe", "path": "C:\\Data\\setup.exe"}, 512],
        [{"file": "win.ini", "path": "C:\\Windows\\win.ini"}, 92]
    ],
    "menu": [
        {"label": "Compare", "press": "compare", "icon": "scale", "without": [1]},
        {"label": "Throw away", "press": "throw", "danger": true}
    ]
}}]"#;

const TILES: &str = r#"[{"id": "pictures", "tiles": {
    "each": [{"title": "a.png"}, {"title": "Page 2"}, {"title": "c.png"}],
    "items": [{"path": "C:\\Data\\a.png"}, null, {"path": "C:\\Data\\c.png"}],
    "menu": [{"label": "Turn", "press": "turn", "without": [0]}]
}}, {"buttons": [{"label": "Save", "press": "save"}]}]"#;

const FACTS: &str = r#"[{"id": "about", "facts": [
    ["Kind", "A scene"], ["Colors", {"file": "knot.mtl", "path": "C:\\Data\\knot.mtl"}]
]}]"#;

/// What Glint has for every file.
const OF_A_FILE: [&str; 4] = ["Open", "Open file location", "Copy path", "Copy name"];

/// Presses the right button `at` a point, and lets it go.
fn right_click(cx: &mut VisualTestContext, at: Point<Pixels>) {
    cx.simulate_mouse_down(at, MouseButton::Right, Modifiers::default());
    cx.simulate_mouse_up(at, MouseButton::Right, Modifiers::default());
    frames(cx);
}

/// The names in the menu that is open.
fn menu(cx: &mut VisualTestContext) -> Vec<String> {
    let entries = cx.update(|window, cx| {
        window.render_frame(cx);
        window.find_all_by_role(Role::MenuItem)
    });
    let names = entries.iter().filter_map(|entry| entry.label().map(str::to_owned));
    names.collect()
}

/// The middle of what is called `name`. A row is called like its cell when there is nothing in the others.
fn middle_of(cx: &mut VisualTestContext, name: &str) -> Point<Pixels> {
    let called = cx.update(|window, cx| {
        window.render_frame(cx);
        window.find_all_by_label(name)
    });
    let each = called.iter().map(ElementSnapshot::bounds);
    let smallest = each.min_by(|one, other| one.size.width.as_f32().total_cmp(&other.size.width.as_f32()));
    smallest.expect("it is on the page").center()
}

/// What the menu has after a right click on what is called `name`.
fn menu_of(cx: &mut VisualTestContext, name: &str) -> Vec<String> {
    let at = middle_of(cx, name);
    right_click(cx, at);
    menu(cx)
}

/// Chooses `entry` in the menu of what is called `name`.
fn choose_in_menu(cx: &mut VisualTestContext, name: &str, entry: &str) {
    assert_ne!(menu_of(cx, name), Vec::<String>::new());
    click_label(cx, entry);
    frames(cx);
}

/// Whether the keyboard is on the table of the page.
fn is_on_table(cx: &mut VisualTestContext) -> bool {
    by_id(cx, "table").focused() == Some(true)
}

#[gpui_kit::test]
fn a_row_has_what_its_plugin_and_glint_have_for_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _) = page(cx, FILES);
    let mut entries = |name: &str| {
        let entries = menu_of(&mut visual, name);
        press(&mut visual, "escape");
        assert_eq!(menu(&mut visual), Vec::<String>::new());
        assert!(is_open(&mut visual), "Escape is for the menu alone");
        entries
    };
    let own = ["Compare", "Throw away"];
    assert_eq!(entries("b.txt"), [&own[..], &OF_A_FILE].concat());
    assert_eq!(
        entries("2.0 KB"),
        [&own[..], &OF_A_FILE[..3], &["Copy “2.0 KB”"]].concat()
    );
    assert_eq!(entries("Old"), [&own[1..], &OF_A_FILE].concat());
    let program = entries("setup.exe");
    assert_eq!(program, [&own[..], &OF_A_FILE[1..]].concat(), "to open it is to run it");
    let elsewhere = entries("win.ini");
    let no_right = "the plugin only says that it is there";
    assert_eq!(elsewhere, [&own[..], &OF_A_FILE[2..]].concat(), "{no_right}");
}

#[gpui_kit::test]
fn a_plugin_hears_of_its_own_entry_with_the_row_that_it_was_for(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, code) = page(cx, FILES);
    click(&mut visual, ("plugin-sort", 1_usize));
    choose_in_menu(&mut visual, "win.ini", "Compare");
    let pressed = code.last();
    assert_eq!((pressed.press.as_str(), pressed.row), ("compare", Some(3)));
    assert!(!pressed.in_passing);
    // While that goes on for long there is nothing to press.
    visual.executor().advance_clock(SETTLES);
    choose_in_menu(&mut visual, "b.txt", "Throw away");
    assert_eq!(code.pressed(), ["compare"]);
    press(&mut visual, "escape");
    code.ends(Ok(()), &mut visual);
    choose_in_menu(&mut visual, "b.txt", "Throw away");
    assert_eq!(code.pressed(), ["compare", "throw"]);
}

#[gpui_kit::test]
fn glint_opens_and_copies_what_is_in_a_row(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, fake) = window(cx, false);
    let explorer = explorer_at(&mut visual, r"C:\Data");
    choose_of(&mut visual, "pages", "Show");
    let code = fake.code();
    code.shows_first(&FILES.replace("setup.exe", "gone.txt"), &mut visual);
    choose_in_menu(&mut visual, "b.txt", "Open file location");
    let shown = explorer.read_with(&visual, |explorer, _| explorer.current_location().clone());
    assert_eq!(shown, Location::from_path(r"C:\Data"));
    let tabs = |cx: &VisualTestContext| explorer.read_with(cx, |explorer, _| explorer.tabs().count());
    let before = tabs(&visual);
    choose_in_menu(&mut visual, "Old", "Open");
    assert_eq!(tabs(&visual), before + 1, "a folder is opened beside what there is");
    assert_eq!(notices(&mut visual), 0);
    choose_in_menu(&mut visual, "gone.txt", "Open");
    assert_eq!(notices(&mut visual), 1);
    let acts = [
        (Act::Reveal, r"C:\Data\b.txt"),
        (Act::Open, r"C:\Data\Old"),
        (Act::Open, GONE),
    ];
    assert_eq!(code.acts(), acts.map(|(act, path)| (act, path.to_owned())));
    assert!(is_open(&mut visual), "there can be more to do on it");
    for (name, entry, copied) in [
        ("b.txt", "Copy path", r"C:\Data\b.txt"),
        ("Old", "Copy name", "Old"),
        ("2.0 KB", "Copy “2.0 KB”", "2.0 KB"),
    ] {
        choose_in_menu(&mut visual, name, entry);
        assert_eq!(testing::clipboard_text(&mut visual).as_deref(), Some(copied));
    }
    assert_eq!(code.pressed(), Vec::<String>::new());
}

#[gpui_kit::test]
fn a_long_text_is_copied_whole_though_the_menu_shows_little_of_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let text = "The first line of it\n    and a second one, which is long";
    let table = format!(r#"[{{"table": {{"rows": [[{text:?}]]}}}}]"#);
    let (mut visual, _) = page(cx, &table);
    press(&mut visual, "down");
    press(&mut visual, "menu");
    assert_eq!(menu(&mut visual), ["Copy “The first line of i…hich is long”"]);
    click_label(&mut visual, "Copy “The first line of i…hich is long”");
    assert_eq!(testing::clipboard_text(&mut visual).as_deref(), Some(text));
}

#[gpui_kit::test]
fn the_menu_key_opens_the_menu_of_the_row_with_the_keyboard(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, code) = page(cx, FILES);
    press(&mut visual, "menu");
    assert_eq!(menu(&mut visual), Vec::<String>::new(), "it is on no row yet");
    press(&mut visual, "down");
    press(&mut visual, "menu");
    assert_eq!(menu(&mut visual).len(), 6);
    let opened = visual.update(|window, _| window.find_all_by_role(Role::Menu)[0].bounds());
    let row = element(&mut visual, "b.txt").expect("the row is there").bounds();
    let below = opened.top() - row.bottom();
    assert!(below > px(-8.) && below < px(16.), "{opened:?} is under {row:?}");
    // The other keys for it close it too, and the keyboard is where it was.
    press(&mut visual, "shift-f10");
    assert_eq!(menu(&mut visual), Vec::<String>::new());
    assert!(is_on_table(&mut visual));
    press(&mut visual, "down");
    press(&mut visual, "shift-f10");
    assert_eq!(menu(&mut visual)[0], "Throw away", "the folder isn't compared");
    press(&mut visual, "home");
    press(&mut visual, "enter");
    let pressed = code.last();
    assert_eq!((pressed.press.as_str(), pressed.row), ("throw", Some(1)));
    assert!(is_on_table(&mut visual));
}

#[gpui_kit::test]
fn tiles_have_menus_too_and_are_reached_for_them_with_the_keyboard(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, code) = page(cx, TILES);
    let is_reached = |cx: &mut VisualTestContext| by_id(cx, "plugin-tiles").focused() == Some(true);
    assert!(!is_reached(&mut visual), "nobody came for their menus");
    let of_a_file = &OF_A_FILE[..3];
    let tile = by_id(&mut visual, ("plugin-tile", 2_usize)).bounds().center();
    right_click(&mut visual, tile);
    assert_eq!(menu(&mut visual), [&["Turn"], of_a_file].concat());
    press(&mut visual, "escape");
    let reaches = (0..5).any(|_| {
        press(&mut visual, "tab");
        is_reached(&mut visual)
    });
    assert!(reaches);
    press(&mut visual, "menu");
    assert_eq!(menu(&mut visual), of_a_file);
    press(&mut visual, "escape");
    assert!(is_reached(&mut visual));
    press(&mut visual, "right");
    press(&mut visual, "menu");
    assert_eq!(menu(&mut visual), ["Turn"]);
    click_label(&mut visual, "Turn");
    let pressed = code.last();
    assert_eq!((pressed.press.as_str(), pressed.row), ("turn", Some(1)));
}

#[gpui_kit::test]
fn a_file_among_the_facts_has_a_menu(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _) = page(cx, FACTS);
    for (fact, entries) in [("plugin-fact-about-0", &[][..]), ("plugin-fact-about-1", &OF_A_FILE)] {
        let at = by_id(&mut visual, fact).bounds().center();
        right_click(&mut visual, at);
        assert_eq!(menu(&mut visual), entries, "{fact}");
    }
    press(&mut visual, "escape");
    assert_eq!(menu(&mut visual), Vec::<String>::new());
    // With the keyboard on the button that copies the name.
    let opens = (0..5).any(|_| {
        press(&mut visual, "tab");
        press(&mut visual, "menu");
        !menu(&mut visual).is_empty()
    });
    assert!(opens);
    assert_eq!(menu(&mut visual), OF_A_FILE);
    let opened = visual.update(|window, _| window.find_all_by_role(Role::Menu)[0].bounds());
    let fact = by_id(&mut visual, "plugin-fact-about-1").bounds();
    let below = opened.top() - fact.bottom();
    assert!(below > px(-8.) && below < px(16.), "{opened:?} is under {fact:?}");
    press(&mut visual, "escape");
    press(&mut visual, "menu");
    assert_eq!(menu(&mut visual), OF_A_FILE, "the keyboard is on the button again");
}

/// Plugins show a page anew for all that they find.
#[gpui_kit::test]
fn an_open_menu_goes_along_with_what_it_is_of(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, code) = page(cx, FILES);
    let first = r#"[{"file": "b.txt", "path": "C:\\Data\\b.txt"}, 2048],"#;
    let more = FILES.replace(first, &format!(r#"["a.txt", 5], {first}"#));
    let more = more.replace("[1]", "[2]");
    assert_eq!(menu_of(&mut visual, "win.ini").len(), 4);
    code.shows(&more, &mut visual);
    assert_eq!(menu(&mut visual).len(), 4);
    click_label(&mut visual, "Compare");
    assert_eq!(code.last().row, Some(4));
    code.ends(Ok(()), &mut visual);
    // What it is of is gone, and then all of the code.
    assert_eq!(menu_of(&mut visual, "b.txt").len(), 6);
    code.shows(&more.replace(first, ""), &mut visual);
    assert_eq!(menu(&mut visual), Vec::<String>::new());
    assert_ne!(menu_of(&mut visual, "win.ini"), Vec::<String>::new());
    code.says(Event::Over(Err(Stopped::Ended)), &mut visual);
    assert_eq!(menu(&mut visual), Vec::<String>::new());
}

/// The next one opens at once, and the keyboard goes back to where it was before both.
#[gpui_kit::test]
fn a_right_click_beside_an_open_menu_opens_another(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _) = page(cx, FILES);
    press(&mut visual, "down");
    assert!(is_on_table(&mut visual));
    assert_eq!(menu_of(&mut visual, "win.ini").len(), 4);
    assert_eq!(menu_of(&mut visual, "b.txt").len(), 6);
    press(&mut visual, "escape");
    assert_eq!(menu(&mut visual), Vec::<String>::new());
    assert!(is_on_table(&mut visual));
}

#[gpui_kit::test]
fn a_menu_is_of_the_column_under_the_pointer_from_the_right_too(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, code) = chosen(cx);
    testing::set_rtl(true);
    code.shows_first(FILES, &mut visual);
    for (name, copies) in [("b.txt", "Copy name"), ("2.0 KB", "Copy “2.0 KB”")] {
        let entries = menu_of(&mut visual, name);
        assert_eq!(entries.last().map(String::as_str), Some(copies));
        press(&mut visual, "escape");
    }
    testing::set_rtl(false);
}
