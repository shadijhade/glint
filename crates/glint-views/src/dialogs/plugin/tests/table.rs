//! The tables of a page: how they are sorted, ticked and opened, and what the plugin is told of its rows.

use super::*;
use crate::testing::{by_id, click, element, frames, has_id, press, press_at};
use gpui_kit::Role;
use gpui_kit::test::TestQueryExt as _;

const FILES: &str = r#"[
    {"id": "files", "table": {
        "columns": ["Name", {"title": "Size", "kind": "size"}],
        "rows": [["b.txt", 2048], ["c.txt", null], ["a.txt", 512]],
        "pick": "many", "open": "look"
    }},
    {"buttons": [{"label": "Take", "press": "take", "kind": "main"}]}
]"#;

const TAKE: &str = "plugin-button-1-0";

/// Where the cell is that says `name`. The box to tick in its row is called that too.
fn cell(cx: &mut VisualTestContext, name: &str) -> Bounds<Pixels> {
    let called_so = cx.update(|window, cx| {
        window.render_frame(cx);
        window.find_all_by_label(name)
    });
    let mut cells = called_so
        .iter()
        .filter(|element| element.role() != Some(Role::CheckBox));
    cells.next().expect("the row is there").bounds()
}

/// The names in the first column from the top.
fn names(cx: &mut VisualTestContext) -> Vec<&'static str> {
    let mut names = ["a.txt", "b.txt", "c.txt"].map(|name| (cell(cx, name).top(), name));
    names.sort_by_key(|&(top, _)| top);
    names.map(|(_, name)| name).to_vec()
}

/// Presses the head of the column called `name`.
fn sort_by(cx: &mut VisualTestContext, name: &str) {
    let head = element(cx, name).expect("the column is there").bounds().center();
    press_at(cx, head, 1);
    frames(cx);
}

/// Whether something is called `name`.
fn is_there(cx: &mut VisualTestContext, name: &str) -> bool {
    frames(cx);
    cx.update(|window, _| !window.find_all_by_label(name).is_empty())
}

/// The rows of the table that were ticked at the last press.
fn picked(code: &Code) -> Vec<usize> {
    code.last().picked.remove("files").expect("rows can be ticked")
}

/// Such a head would be called "Sort by" and nothing else.
#[gpui_kit::test]
fn a_column_without_a_title_has_nothing_to_press(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let rows = r#"[{"table": {"columns": ["Name", " "], "rows": [["a.txt", "here"]]}}]"#;
    let (mut visual, _) = page(cx, rows);
    let has = [0_usize, 1].map(|ix| has_id(&mut visual, ("plugin-sort", ix)));
    assert_eq!(has, [true, false]);
    assert!(is_there(&mut visual, "here"));
}

#[gpui_kit::test]
fn a_press_on_a_columns_name_sorts_by_it_with_nothing_last(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, code) = page(cx, FILES);
    assert_eq!(
        names(&mut visual),
        ["b.txt", "c.txt", "a.txt"],
        "as the plugin has them"
    );
    let sorts = by_id(&mut visual, ("plugin-sort", 1_usize));
    assert_eq!((sorts.label(), sorts.description()), (Some("Sort by Size"), None));
    sort_by(&mut visual, "Size");
    assert_eq!(names(&mut visual), ["b.txt", "a.txt", "c.txt"], "the largest first");
    let sorts = by_id(&mut visual, ("plugin-sort", 1_usize));
    assert_eq!(sorts.description(), Some("Descending"));
    // The same columns, and another value.
    code.shows(
        &FILES.replace(r#", ["a.txt", 512]"#, r#", ["a.txt", 4096]"#),
        &mut visual,
    );
    assert_eq!(names(&mut visual), ["a.txt", "b.txt", "c.txt"], "it stays sorted");
    sort_by(&mut visual, "Size");
    assert_eq!(names(&mut visual), ["b.txt", "a.txt", "c.txt"], "the smallest first");
    sort_by(&mut visual, "Size");
    assert_eq!(
        names(&mut visual),
        ["b.txt", "c.txt", "a.txt"],
        "as the plugin has them"
    );
    sort_by(&mut visual, "Name");
    assert_eq!(names(&mut visual), ["a.txt", "b.txt", "c.txt"], "a name from A on");
}

/// The plugin knows its rows by where it put them.
#[gpui_kit::test]
fn the_columns_fill_the_table_from_where_a_line_begins(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for is_rtl in [false, true] {
        let (mut visual, code) = chosen(cx);
        testing::set_rtl(is_rtl);
        code.shows_first(FILES, &mut visual);
        for rows in [
            r#"[["b.txt", 2048]]"#,
            r#"[["b.txt", 2048], ["a much longer name.txt", 1]]"#,
        ] {
            let table = by_id(&mut visual, "plugin-block-files").bounds();
            let heads = ["Sort by Name", "Sort by Size"];
            let [name, size] = heads.map(|head| element(&mut visual, head).expect("it is there").bounds());
            let (left, right) = if is_rtl { (size, name) } else { (name, size) };
            assert!(left.right() < right.left());
            let beside = if is_rtl {
                left.left() - table.left()
            } else {
                table.right() - right.right()
            };
            assert!(beside < px(32.), "{beside:?} are left beside the last column");
            assert!(name.size.width > size.size.width * 4.);
            code.shows(
                &FILES.replace(r#"[["b.txt", 2048], ["c.txt", null], ["a.txt", 512]]"#, rows),
                &mut visual,
            );
        }
        press(&mut visual, "escape");
    }
    testing::set_rtl(false);
}

/// One column with long texts doesn't hide that there are others.
#[gpui_kit::test]
fn a_table_without_room_for_all_shows_more_than_its_first_column(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let long = "a text that needs all the room that a column can have";
    let wide = format!(
        r#"[{{"id": "files", "table": {{
            "columns": ["One", "Two", "Three", "Four"],
            "rows": [["{long}", "{long}", "{long}", "{long}"]]
        }}}}]"#
    );
    let (mut visual, _) = page(cx, &wide);
    visual.simulate_resize(size(px(420.), px(700.)));
    frames(&mut visual);
    let table = by_id(&mut visual, "plugin-block-files").bounds();
    let two = element(&mut visual, "Sort by Two").expect("it is there").bounds();
    assert!(two.left() < table.center().x + px(8.), "{two:?} in {table:?}");
}

/// A long subject is cut so that no other column is.
#[gpui_kit::test]
fn long_texts_make_room_for_the_columns_beside_them(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mail = r#"[{"id": "mail", "table": {
        "columns": ["From", "Subject", "Sent", "Attached", "Size", "Labels"],
        "rows": [[
            "Northline Ferries", "We would love to open the festival with your new film", "Dec 20, 2026 12:27 PM",
            1, 362, "Inbox, Aurora, Starred"
        ]]
    }}]"#;
    let (mut visual, _) = page(cx, mail);
    let table = by_id(&mut visual, "plugin-block-mail").bounds();
    let mut head = |head| element(&mut visual, head).expect("it is there").bounds();
    let (subject, labels) = (head("Sort by Subject"), head("Sort by Labels"));
    assert!(labels.right() <= table.right(), "{labels:?} in {table:?}");
    assert!(subject.size.width >= px(148.), "{subject:?} still says something");
}

/// A plugin shows what it has found so far, and then more. With each letter in a search there are fewer rows.
#[gpui_kit::test]
fn columns_come_to_be_wider_with_what_is_in_them_but_not_narrower(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let table = |sent: &str| {
        format!(
            r#"[{{"id": "mail", "table": {{"columns": ["Subject", "Sent"], "rows": [["Crew schedule", "{sent}"]]}}}}]"#
        )
    };
    let (mut visual, code) = page(cx, &table("Now"));
    let width = |cx: &mut VisualTestContext| {
        let head = element(cx, "Sort by Sent").expect("it is there");
        head.bounds().size.width
    };
    let short = width(&mut visual);
    code.shows(&table("December 24, 2026 11:45 PM"), &mut visual);
    let long = width(&mut visual);
    assert!(long >= px(26. * 7.2) && short < long, "{short:?}, then {long:?}");
    code.shows(&table("Now"), &mut visual);
    assert_eq!(width(&mut visual), long);
}

/// The first column doesn't stand wide open beside texts that are cut off.
#[gpui_kit::test]
fn what_room_is_left_is_for_the_longest_texts(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let long = "a text that needs more room than most columns have ".repeat(3);
    let rows = format!(
        r#"[{{"id": "files", "table": {{"columns": ["Name", "About", "Size"], "rows": [["a.txt", "{long}", 5]]}}}}]"#
    );
    let (mut visual, _) = page(cx, &rows);
    let width = |cx: &mut VisualTestContext, head| element(cx, head).expect("it is there").bounds().size.width;
    let [name, about] = ["Sort by Name", "Sort by About"].map(|head| width(&mut visual, head));
    assert!(about > name * 4., "{about:?} beside {name:?}");
}

/// Each letter is 7.2 px wide in tests. A pill has 28 px at its ends and for its dot, and a file 20 px for its sign.
#[gpui_kit::test]
fn a_column_has_room_for_what_is_in_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, code) = page(cx, "[]");
    for (value, beside, letters) in [
        (r#""a few words""#, 0., 11.),
        (r#"{"file": "one.png"}"#, 20., 7.),
        (r#"{"chip": "New", "tone": "good"}"#, 28., 3.),
        (r#"{"chip": "השמטה", "tone": "warn"}"#, 28., 5.),
        (r#"{"code": "\tif (isMore) return;"}"#, 0., 23.),
    ] {
        // Each is a table of its own, as one keeps its widths when other rows are in it.
        let rows = format!(
            r#"[{{"id": "with {letters}", "table": {{"columns": ["Name", "Is"], "rows": [["a.txt", {value}]]}}}}]"#
        );
        code.shows(&rows, &mut visual);
        let room = element(&mut visual, "Sort by Is")
            .expect("it is there")
            .bounds()
            .size
            .width;
        let need = px(beside + letters * 7.2);
        assert!(room >= need, "{value} has {room:?} of {need:?}");
    }
}

#[gpui_kit::test]
fn a_row_is_opened_by_a_double_click_or_enter(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, code) = page(cx, FILES);
    sort_by(&mut visual, "Name");
    let at = cell(&mut visual, "a.txt").center();
    for count in 1..3 {
        press_at(&mut visual, at, count);
    }
    assert_eq!((code.pressed(), code.last().row), (vec!["look".into()], Some(2)));
    code.ends(Ok(()), &mut visual);
    press(&mut visual, "down");
    press(&mut visual, "enter");
    assert_eq!((code.pressed().len(), code.last().row), (2, Some(0)));
}

#[gpui_kit::test]
fn rows_are_ticked_by_mouse_and_by_keys(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, code) = page(cx, FILES);
    let take = |cx: &mut VisualTestContext| {
        click(cx, TAKE);
        code.ends(Ok(()), cx);
        picked(&code)
    };
    assert_eq!(take(&mut visual), [0; 0]);
    click(&mut visual, ("plugin-tick", 2_usize));
    assert_eq!(take(&mut visual), [2]);
    assert_eq!(label_of(&mut visual, "plugin-rows").as_deref(), Some("1 of 3 ticked"));
    click(&mut visual, "plugin-tick-all");
    assert_eq!(take(&mut visual), [0, 1, 2]);
    click(&mut visual, "plugin-tick-all");
    assert_eq!(take(&mut visual), [0; 0]);
    let row = cell(&mut visual, "c.txt").center();
    press_at(&mut visual, row, 1);
    press(&mut visual, "space");
    press(&mut visual, "down");
    press(&mut visual, "space");
    assert_eq!(take(&mut visual), [1, 2]);
}

#[gpui_kit::test]
fn a_tick_stays_with_a_row_that_is_the_same_as_before(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, code) = page(cx, FILES);
    click(&mut visual, "plugin-tick-all");
    code.shows(&FILES.replace(r#"["c.txt", null]"#, r#"["c.txt", 1]"#), &mut visual);
    click(&mut visual, TAKE);
    assert_eq!(picked(&code), [0, 2]);
}

/// The row called `name` is selected.
fn is_selected(cx: &mut VisualTestContext, name: &str) -> bool {
    let row = element(cx, name).expect("the row is there");
    row.selected() == Some(true)
}

/// `FILES` with `count` rows, which are called after their `folder`.
fn folder(folder: &str, count: usize) -> String {
    let rows = Vec::from_iter((0..count).map(|number| format!(r#"["{folder} {number}", {number}]"#)));
    FILES.replace(r#"["b.txt", 2048], ["c.txt", null], ["a.txt", 512]"#, &rows.join(", "))
}

/// The way from a list to what is behind a row of it, and back again.
#[gpui_kit::test]
fn who_opens_a_row_and_goes_back_is_where_they_were(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, code) = page(cx, &folder("Music", 300));
    let opens = |cx: &mut VisualTestContext| {
        press(cx, "enter");
        code.last().row
    };
    sort_by(&mut visual, "Size");
    for key in ["down", "pagedown", "pagedown", "down", "space"] {
        press(&mut visual, key);
    }
    let row = opens(&mut visual).expect("it is a row");
    assert!((100..290).contains(&row), "{row} isn't far down from the largest");
    let at = cell(&mut visual, &format!("Music {row}")).top();
    let inside = folder("Songs", 200).replace("Take", "Back");
    code.shows(&inside, &mut visual);
    code.ends(Ok(()), &mut visual);
    visual.executor().advance_clock(SETTLES);
    // What is behind it begins at its top, sorted like that too, and has the keyboard.
    press(&mut visual, "down");
    assert_eq!(opens(&mut visual), Some(199));
    code.ends(Ok(()), &mut visual);
    click(&mut visual, TAKE);
    code.shows(&folder("Music", 300), &mut visual);
    code.ends(Ok(()), &mut visual);
    visual.executor().advance_clock(SETTLES);
    assert_eq!(cell(&mut visual, &format!("Music {row}")).top(), at, "as far down");
    assert_eq!(label_of(&mut visual, "plugin-rows").as_deref(), Some("1 of 300 ticked"));
    assert_eq!(opens(&mut visual), Some(row), "with the keyboard");
}

/// A press for the next ones begins at their top, and one for more doesn't.
#[gpui_kit::test]
fn a_press_begins_at_the_top_only_of_other_rows(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, code) = page(cx, &folder("Music", 100));
    for key in ["pagedown", "pagedown"] {
        press(&mut visual, key);
    }
    assert!(!is_there(&mut visual, "Music 0"));
    for (count, name, is_at_top) in [(300, "Music", false), (100, "Songs", true)] {
        click(&mut visual, TAKE);
        code.shows(&folder(name, count), &mut visual);
        code.ends(Ok(()), &mut visual);
        assert_eq!(
            is_there(&mut visual, &format!("{name} 0")),
            is_at_top,
            "{count} of {name}"
        );
    }
}

/// Another would be opened by Enter otherwise.
#[gpui_kit::test]
fn the_selected_row_is_the_same_one_where_others_come_and_go(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, code) = page(cx, FILES);
    let row = cell(&mut visual, "a.txt").center();
    press_at(&mut visual, row, 1);
    let opens = |cx: &mut VisualTestContext| {
        press(cx, "enter");
        code.ends(Ok(()), cx);
        code.last().row
    };
    let more = FILES.replace(r#"["b.txt""#, r#"["d.txt", 1], ["b.txt""#);
    code.shows(&more, &mut visual);
    assert_eq!(opens(&mut visual), Some(3));
    sort_by(&mut visual, "Name");
    assert!(is_selected(&mut visual, "a.txt, 512 B"));
    assert_eq!(opens(&mut visual), Some(3));
    // What comes after it takes its place.
    code.shows(&more.replace(r#", ["a.txt", 512]"#, ""), &mut visual);
    assert_eq!(opens(&mut visual), Some(1), "b.txt");
}

/// One row is picked as in a list of files: it is the one that is selected, with no box to tick.
#[gpui_kit::test]
fn where_one_row_can_be_picked_it_is_the_selected_one(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let one = FILES.replace(r#""many""#, r#""one", "picked": [0]"#);
    let (mut visual, code) = page(cx, &one);
    assert!(!has_id(&mut visual, "plugin-tick-all"));
    assert!(!has_id(&mut visual, ("plugin-tick", 0_usize)));
    assert!(is_selected(&mut visual, "b.txt, 2.0 KB"), "the plugin picks it");
    let row = cell(&mut visual, "a.txt").center();
    press_at(&mut visual, row, 1);
    click(&mut visual, TAKE);
    code.ends(Ok(()), &mut visual);
    assert_eq!(picked(&code), [2]);
    // It is the same one once it stands elsewhere.
    sort_by(&mut visual, "Name");
    assert!(is_selected(&mut visual, "a.txt, 512 B"));
    let more = one.replace(r#"["b.txt""#, r#"["d.txt", 1], ["b.txt""#);
    code.shows(&more.replace("[0]", "[1]"), &mut visual);
    assert!(is_selected(&mut visual, "a.txt, 512 B"));
    click(&mut visual, TAKE);
    assert_eq!(picked(&code), [3]);
}

/// As one of a few buttons of a radio: the mouse and the arrows pick what they go to.
#[gpui_kit::test]
fn where_one_row_can_be_picked_to_go_to_it_is_to_pick_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let changes = FILES.replace(r#""many""#, r#""one", "change": "change""#);
    let (mut visual, code) = page(cx, &changes);
    let row = cell(&mut visual, "c.txt").center();
    press_at(&mut visual, row, 1);
    assert_eq!((code.pressed(), picked(&code)), (vec!["change".into()], vec![1]));
    press_at(&mut visual, row, 1);
    code.ends(Ok(()), &mut visual);
    assert_eq!(code.pressed().len(), 1, "it is picked already");
    press(&mut visual, "down");
    assert_eq!((code.pressed().len(), picked(&code)), (2, vec![2]));
}

#[gpui_kit::test]
fn the_plugin_ticks_rows_and_hears_when_others_are(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let ticked = FILES.replace(r#""many""#, r#""many", "picked": [0, 2], "change": "change""#);
    let (mut visual, code) = page(cx, &ticked);
    assert_eq!(label_of(&mut visual, "plugin-rows").as_deref(), Some("2 of 3 ticked"));
    assert_eq!(code.pressed(), [""; 0], "that was no person");
    click(&mut visual, ("plugin-tick", 1_usize));
    assert_eq!((code.pressed(), picked(&code)), (vec!["change".into()], vec![0, 1, 2]));
    code.ends(Ok(()), &mut visual);
    click(&mut visual, "plugin-tick-all");
    assert_eq!((code.pressed().len(), picked(&code).len()), (2, 0));
}

const GROUPS: &str = r#"[{"id": "files", "table": {
    "columns": ["Name", {"title": "Size", "kind": "size"}],
    "rows": [["b.txt", 1], ["a.txt", 2], ["c.txt", 3]],
    "groups": [[0, "Pictures"], [2, "Music"]],
    "pick": "many", "open": "look"
}}]"#;

#[gpui_kit::test]
fn rows_that_belong_together_stay_under_their_head(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, code) = page(cx, GROUPS);
    let tops =
        |cx: &mut VisualTestContext| ["Pictures", "b.txt", "a.txt", "Music", "c.txt"].map(|name| cell(cx, name).top());
    assert!(tops(&mut visual).is_sorted());
    sort_by(&mut visual, "Size");
    assert!(!tops(&mut visual).is_sorted(), "the larger one first");
    let [pictures, first, second, music, last] = tops(&mut visual);
    assert!([pictures, second, first, music, last].is_sorted());
    // The keyboard goes over a head to the next row, either way.
    let at = cell(&mut visual, "b.txt").center();
    press_at(&mut visual, at, 1);
    for (key, row) in [("down", 2), ("up", 0)] {
        press(&mut visual, key);
        press(&mut visual, "enter");
        assert_eq!(code.last().row, Some(row), "{key}");
        code.ends(Ok(()), &mut visual);
    }
}

#[gpui_kit::test]
fn a_cell_with_a_sign_or_a_color_has_words_too(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let rows = r#"[{"table": {
        "columns": ["Name", "State", "Kept", {"title": "Made by", "kind": "code"}],
        "rows": [[{"file": "a.png"}, {"chip": "New", "tone": "good"}, true, "make -B"]]
    }}]"#;
    let (mut visual, _) = page(cx, rows);
    let row = element(&mut visual, "a.png, New, Yes, make -B");
    assert_eq!(row.and_then(|row| row.role()), Some(Role::Row));
}

/// With a row selected or picked too, which isn't let go of first.
#[gpui_kit::test]
fn escape_closes_the_dialog_from_a_table(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for pick in ["many", "one"] {
        let (mut visual, _) = page(cx, &FILES.replace("many", pick));
        let row = cell(&mut visual, "c.txt").center();
        press_at(&mut visual, row, 1);
        press(&mut visual, "escape");
        visual.executor().advance_clock(Duration::from_secs(1));
        assert!(!is_open(&mut visual), "{pick}");
    }
}

/// The first thing on the page that takes keys.
#[gpui_kit::test]
fn the_keyboard_begins_in_the_table(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _) = page(cx, FILES);
    assert_eq!(by_id(&mut visual, "table").focused(), Some(true));
}

#[gpui_kit::test]
fn a_table_ends_with_its_last_row_unless_it_scrolls_sideways(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let table = |columns: usize| {
        let columns: Vec<_> = (0..columns)
            .map(|number| format!(r#""A longer name {number}""#))
            .collect();
        let columns = columns.join(", ");
        format!(r#"[{{"id": "files", "table": {{"columns": [{columns}], "rows": [["first"], ["last"]]}}}}]"#)
    };
    let below = |cx: &mut VisualTestContext| {
        frames(cx);
        by_id(cx, "plugin-block-files").bounds().bottom() - cell(cx, "last").bottom()
    };
    let (mut visual, code) = page(cx, &table(2));
    let [few, many, few_again] = [2, 40, 2].map(|columns| {
        code.shows(&table(columns), &mut visual);
        below(&mut visual)
    });
    assert!(few < px(8.), "{few:?} are left below the last row");
    assert!(many - few >= px(12.), "the bar has no room: {many:?}");
    assert_eq!(few_again, few);
}

#[gpui_kit::test]
fn a_part_of_a_long_table_says_of_how_many_it_is(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let part = r#"[{"table": {"columns": ["Name"], "rows": [["a"], ["b"]], "total": 1200}}]"#;
    let (mut visual, _) = page(cx, part);
    assert_eq!(label_of(&mut visual, "plugin-rows").as_deref(), Some("2 of 1,200 rows"));
}

#[gpui_kit::test]
fn a_table_without_rows_says_so(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _) = page(cx, r#"[{"table": {"columns": ["Name"], "rows": []}}]"#);
    assert_eq!(label_of(&mut visual, "plugin-no-rows").as_deref(), Some("No rows"));
}
