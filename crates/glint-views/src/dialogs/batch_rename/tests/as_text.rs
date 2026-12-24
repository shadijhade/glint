//! Tests of the names as text: one on each line, typed or pasted, or two columns of a table.

use super::super::engine::{Lines, names_as_text, names_from};
use super::super::model::RenameMode;
use super::*;
use gpui_kit::ClipboardItem;

fn photo(name: &str) -> Item {
    item("C:\\Photos", name)
}

/// The dialog on [`photos`], with the names as text.
fn as_text(cx: &mut VisualTestContext, fake: &Fake, existing: &[&str]) -> Entity<BatchRenameDialog> {
    let view = open_items(cx, fake, photos(), existing);
    choose(cx, "batch-rename-mode-2");
    view
}

fn choose(cx: &mut VisualTestContext, id: &'static str) {
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.click(id, cx);
    });
    frame(cx);
}

fn frame(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(TestWindowExt::render_frame);
    cx.run_until_parked();
}

fn press(cx: &mut VisualTestContext, keys: &[&str]) {
    for key in keys {
        cx.update(|window, cx| window.press(key, cx));
        frame(cx);
    }
}

fn paste(cx: &mut VisualTestContext, text: &str) {
    cx.write_to_clipboard(ClipboardItem::new_string(text.to_string()));
    press(cx, &["ctrl-v"]);
}

fn text_of(cx: &mut VisualTestContext, view: &Entity<BatchRenameDialog>) -> String {
    view.read_with(cx, |v, cx| v.names.read(cx).value().to_string())
}

fn names_in(cx: &mut VisualTestContext, view: &Entity<BatchRenameDialog>) -> Vec<String> {
    let model = model_of(cx, view);
    new_names(cx, &model)
}

fn says(cx: &mut VisualTestContext, status: &str) -> bool {
    role_of(cx, status) == Some(Role::Status)
}

#[test]
fn each_line_is_the_name_of_one_item_and_files_keep_their_extension() {
    let mut album = photo("Album.2024");
    album.dir = true;
    let items = [photo("a.jpg"), photo("backup.tar.gz"), photo("Makefile"), album];
    assert_eq!(names_as_text(&items), "a\nbackup\nMakefile\nAlbum.2024");
    let names = |text: &str| names_from(text, &items);
    let same = ["a.jpg", "backup.tar.gz", "Makefile", "Album.2024"];
    for (text, expected, lines) in [
        // As it stands, also with other line ends and with empty lines at the end.
        ("a\nbackup\nMakefile\nAlbum.2024", same, 4),
        ("a\r\nbackup\r\nMakefile\r\nAlbum.2024\r\n\r\n", same, 4),
        // The extension may be there or not, in whatever letters. A dot in a name doesn't start one.
        (
            "Sea.JPG\nold.tar.gz\nnotes.txt\nBest of 2024.5",
            ["Sea.JPG", "old.tar.gz", "notes.txt", "Best of 2024.5"],
            4,
        ),
        (
            "v1.2\nold.tar\nلقاء\nAlbum",
            ["v1.2.jpg", "old.tar.tar.gz", "لقاء", "Album"],
            4,
        ),
        // The blanks around a name aren't part of it.
        ("  Sea \n\told\n b \nAlbum", ["Sea.jpg", "old.tar.gz", "b", "Album"], 4),
        // Too few or too many: they are laid beside the items as far as they go.
        ("Sea", ["Sea.jpg", "backup.tar.gz", "Makefile", "Album.2024"], 1),
        ("b\nc\nd\ne\nf", ["b.jpg", "c.tar.gz", "d", "e"], 5),
        ("", same, 0),
        // An empty line among them is a name that is missing, and moves none of the others.
        ("b\n\nd\ne", ["b.jpg", "", "d", "e"], 4),
    ] {
        assert_eq!(
            names(text),
            (expected.map(String::from).to_vec(), Lines::InOrder(lines)),
            "{text:?}"
        );
    }
}

#[test]
fn two_columns_are_matched_by_the_old_name_in_any_order() {
    let items = [photo("a.jpg"), photo("a.png"), photo("b.jpg"), photo("c.jpg")];
    // With a heading, other letters, the extension or without it, a third column, and nothing beside one name.
    let text = "Old\tNew\r\nB.JPG\tSea\tgood\r\na\tShore.jpg\r\nc\t\r\nnot here\tx\r\n";
    let (names, lines) = names_from(text, &items);
    assert_eq!(names, ["Shore.jpg", "Shore.jpg.png", "Sea.jpg", "c.jpg"]);
    assert_eq!(lines, Lines::Table(4));
    let (names, lines) = names_from("x\ty\nz\tw", &items);
    assert_eq!(names, ["a.jpg", "a.png", "b.jpg", "c.jpg"]);
    assert_eq!((lines, lines.fit(4)), (Lines::Table(0), false));
    // A tab in only some lines doesn't make a table.
    assert_eq!(names_from("a\tb\nc\nd\ne", &items).1, Lines::InOrder(4));
}

#[gpui_kit::test]
fn the_box_starts_with_the_names_and_an_edit_changes_its_row_alone(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let view = as_text(&mut visual, &Fake::default(), &[]);
    assert_eq!(
        role_of(&mut visual, "New names, one on each line"),
        Some(Role::MultilineTextInput)
    );
    assert_eq!(text_of(&mut visual, &view), "IMG_0001\nIMG_0002\nتقرير");
    assert!(says(&mut visual, "Edit the names above, or paste a list over them"));
    assert!(disabled(&mut visual, "batch-rename-apply"));

    press(&mut visual, &["left", "down", "end"]);
    assert_eq!(view.read_with(&visual, |v, _| v.row_of_line()), Some(1));
    visual.update(|window, cx| window.input(" sea", cx));
    frame(&mut visual);
    assert_eq!(
        names_in(&mut visual, &view),
        ["IMG_0001.jpg", "IMG_0002 sea.jpg", "تقرير.pdf"]
    );
    assert!(!disabled(&mut visual, "batch-rename-apply"));

    // What was typed is still there after a look at another way.
    choose(&mut visual, "batch-rename-mode-0");
    assert_eq!(
        names_in(&mut visual, &view),
        ["IMG_0001.jpg", "IMG_0002.jpg", "تقرير.pdf"]
    );
    assert_eq!(view.read_with(&visual, |v, _| v.row_of_line()), None);
    choose(&mut visual, "batch-rename-mode-2");
    assert_eq!(text_of(&mut visual, &view), "IMG_0001\nIMG_0002 sea\nتقرير");

    choose(&mut visual, "batch-rename-reset");
    assert_eq!(text_of(&mut visual, &view), "IMG_0001\nIMG_0002\nتقرير");
    assert_eq!(
        view.read_with(&visual, |v, cx| v.model.read(cx).mode()),
        RenameMode::AsText
    );
    assert!(disabled(&mut visual, "batch-rename-apply"));
}

#[gpui_kit::test]
fn a_list_is_pasted_over_the_names_and_ctrl_enter_renames(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let fake = Fake::default();
    let view = as_text(&mut visual, &fake, &[]);
    // The first two change places, which is no clash.
    paste(&mut visual, "IMG_0002\r\nIMG_0001\r\nReport\r\n");
    assert_eq!(
        names_in(&mut visual, &view),
        ["IMG_0002.jpg", "IMG_0001.jpg", "Report.pdf"]
    );
    press(&mut visual, &["ctrl-enter"]);
    settle(&mut visual, "the renames", |_| fake.batches().len() == 1);
    let to: Vec<String> = fake.batches()[0].iter().map(|pair| pair.to.clone()).collect();
    assert_eq!(
        to,
        [
            "C:\\Photos\\IMG_0002.jpg",
            "C:\\Photos\\IMG_0001.jpg",
            "C:\\Photos\\Report.pdf"
        ]
    );
    settle(&mut visual, "the dialog closes", |cx| !is_open(cx));
}

#[gpui_kit::test]
fn a_wrong_number_of_names_is_said_and_renames_nothing(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let fake = Fake::default();
    let view = as_text(&mut visual, &fake, &[]);
    paste(&mut visual, "Sea\nShore");
    assert!(says(
        &mut visual,
        "1 name is missing: each item needs a line of its own"
    ));
    assert!(disabled(&mut visual, "batch-rename-apply"));
    press(&mut visual, &["ctrl-enter"]);
    assert_eq!(text_of(&mut visual, &view), "Sea\nShore");

    // Enter only starts the next line, and closes nothing.
    press(&mut visual, &["enter"]);
    visual.update(|window, cx| window.input("Report", cx));
    frame(&mut visual);
    assert_eq!(names_in(&mut visual, &view), ["Sea.jpg", "Shore.jpg", "Report.pdf"]);
    assert!(!disabled(&mut visual, "batch-rename-apply"));

    press(&mut visual, &["enter"]);
    visual.update(|window, cx| window.input("One more", cx));
    frame(&mut visual);
    assert!(says(&mut visual, "1 name too many: there is one line for each item"));
    assert!(disabled(&mut visual, "batch-rename-apply"));
    assert_eq!(fake.batches().len(), 0);
    assert!(is_open(&mut visual));
}

#[gpui_kit::test]
fn a_table_that_names_none_of_the_items_says_so(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let view = as_text(&mut visual, &Fake::default(), &[]);
    paste(&mut visual, "DSC_1\tSea\nDSC_2\tShore\n");
    assert!(says(&mut visual, "None of the old names is among these items"));
    assert!(disabled(&mut visual, "batch-rename-apply"));

    press(&mut visual, &["ctrl-a"]);
    paste(&mut visual, "تقرير\tReport\nIMG_0002\tShore\n");
    assert_eq!(
        names_in(&mut visual, &view),
        ["IMG_0001.jpg", "Shore.jpg", "Report.pdf"]
    );
    // Which row the caret's line is of isn't known in a table.
    assert_eq!(view.read_with(&visual, |v, _| v.row_of_line()), None);
    assert!(!disabled(&mut visual, "batch-rename-apply"));
}

#[gpui_kit::test]
fn a_name_that_is_taken_is_marked_and_tab_leaves_the_box(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let view = as_text(&mut visual, &Fake::default(), &["sea.jpg"]);
    paste(&mut visual, "Sea\nIMG_0002\nتقرير");
    assert!(has(&mut visual, "IMG_0001.jpg → Sea.jpg: Already exists in folder"));
    assert!(disabled(&mut visual, "batch-rename-apply"));
    press(&mut visual, &["tab"]);
    assert_eq!(text_of(&mut visual, &view), "Sea\nIMG_0002\nتقرير");
    let still_there = visual.update(|window, cx| view.read(cx).names.read(cx).focus_handle(cx).is_focused(window));
    assert!(!still_there);
}
