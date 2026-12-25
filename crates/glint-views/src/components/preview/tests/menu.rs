//! The menu of the item previewed: how it opens in the pane and in Quick Look, and what its rows do. (What it offers for
//! each kind of item is in `frame/menu.rs`.)

use super::frame::at;
use super::*;
use crate::explorer::OpenHow;
use gpui_kit::MouseButton;

/// What both places offer for a file on disk.
const FILE: [&str; 7] = [
    "Open",
    "Open with…",
    "Show in File Explorer",
    "Copy path",
    "Copy name",
    "File X-Ray",
    "Properties",
];

impl Env {
    /// Presses the right button in the middle of `element`, and lets it go.
    pub(super) fn right_click_on(&mut self, element: &ElementSnapshot) {
        let at = element.bounds().center();
        self.visual
            .simulate_mouse_down(at, MouseButton::Right, Modifiers::default());
        self.visual
            .simulate_mouse_up(at, MouseButton::Right, Modifiers::default());
        self.visual.run_until_parked();
    }

    /// [`Env::right_click_on`] the element with this id.
    pub(super) fn right_click(&mut self, id: &'static str) {
        let element = testing::by_id(&mut self.visual, id);
        self.right_click_on(&element);
    }

    /// The rows of the menu open in the pane. None when it is closed.
    pub(super) fn rows(&mut self) -> Vec<String> {
        let view = self.entry_view().expect("an item is shown");
        view.read_with(&self.visual, EntryView::menu_labels)
    }

    /// The rows of the menu open in Quick Look.
    fn looked_rows(&mut self) -> Vec<String> {
        let view = self.looked();
        view.read_with(&self.visual, EntryView::menu_labels)
    }

    /// Clicks the row of the open menu with this label.
    pub(super) fn choose(&mut self, label: &str) {
        let row = self.visual.update(|window, cx| {
            window.render_frame(cx);
            let rows = window.find_all_by_label(label);
            let row = rows.into_iter().find(|row| row.role() == Some(Role::MenuItem));
            row.unwrap_or_else(|| panic!("“{label}” is in the menu")).bounds()
        });
        self.visual.simulate_click(row.center(), Modifiers::default());
        self.visual.run_until_parked();
    }

    /// Opens the menu of the item in the pane and clicks the row with this label.
    pub(super) fn choose_from_menu(&mut self, label: &str) {
        self.click("preview-more");
        self.choose(label);
    }

    /// Gives the keyboard to the first control there is.
    pub(crate) fn focus_first(&mut self) -> FocusHandle {
        self.visual.update(|window, cx| {
            window.focus_next(cx);
            window.focused(cx).expect("there is a control")
        })
    }
}

#[gpui_kit::test]
fn the_menu_opens_from_its_button_with_the_right_button_and_by_key(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.select("notes.txt");
    let rows = [&FILE[..], &["Find", "Quick Look"]].concat();
    assert_eq!(env.more_rows(), rows);
    env.right_click("preview-name");
    assert_eq!(env.rows(), rows);
    env.press("escape");
    assert!(env.rows().is_empty(), "Escape puts it away");
    // From the keyboard, which goes back to what had it.
    let had = env.focus_first();
    for key in ["shift-f10", "menu"] {
        env.press(key);
        assert_eq!(env.rows(), rows, "{key}");
        env.press("escape");
        assert!(env.rows().is_empty(), "{key}");
        assert!(env.visual.update(|window, _| had.is_focused(window)), "{key}");
    }
}

#[gpui_kit::test]
fn quick_look_has_the_same_menu_with_its_own_size_and_closing(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.select("notes.txt");
    env.look();
    let rows = |size: &'static str| [&FILE[..], &["Find", size, "Close"]].concat();
    // The box has the keyboard.
    env.press("menu");
    assert_eq!(env.looked_rows(), rows("Maximize preview"));
    env.press("escape");
    assert!(env.looked_rows().is_empty(), "Escape closed the menu");
    assert!(env.dialog_open(), "and the menu alone");
    env.right_click("quick-look-name");
    env.choose("Maximize preview");
    env.click("quick-look-more");
    assert_eq!(env.looked_rows(), rows("Restore size"));
    env.choose("Close");
    assert!(!env.dialog_open());
}

#[gpui_kit::test]
fn the_menu_opens_the_item_as_a_double_click_on_its_row_does(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    let (home, zip) = (env.folder.clone(), env.path("pack.zip"));
    env.disk.folder(&zip, vec![]);
    // An archive opens in Glint, not with the app Windows has for it.
    for from in ["the menu", "the button", "Quick Look"] {
        env.select("pack.zip");
        match from {
            "the menu" => env.choose_from_menu("Open"),
            "the button" => env.click("preview-open"),
            _ => {
                env.look();
                env.click("quick-look-open");
            }
        }
        env.visual.run_until_parked();
        assert_eq!(at(&env).0, zip, "{from}");
        assert!(!env.dialog_open(), "Quick Look would be over it");
        env.explorer.update(&mut env.visual, |e, cx| {
            e.navigate(Location::from_path(PathBuf::from(&home)), NavOptions::default(), cx);
        });
        env.settle();
    }
}

#[gpui_kit::test]
fn the_menu_opens_with_a_picked_app_and_shows_where_the_file_is(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    let notes = PathBuf::from(env.path("notes.txt"));
    env.select("notes.txt");
    env.choose_from_menu("Open with…");
    assert_eq!(env.disk.opened(), [(notes.clone(), OpenHow::Picker)]);
    env.choose_from_menu("Show in File Explorer");
    assert_eq!(env.disk.revealed(), [vec![notes]]);
}

#[gpui_kit::test]
fn the_menu_copies_the_path_and_the_name_and_says_so(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.select("notes.txt");
    env.choose_from_menu("Copy path");
    let path = env.path("notes.txt");
    assert_eq!(testing::clipboard_text(&mut env.visual), Some(path));
    assert_eq!(testing::notices(&mut env.visual), 1);
    env.choose_from_menu("Copy name");
    assert_eq!(testing::clipboard_text(&mut env.visual).as_deref(), Some("notes.txt"));
    assert_eq!(testing::notices(&mut env.visual), 2);
    // In the Recycle Bin the path is the one it had, not that of the file Windows keeps.
    env.select("gone.txt");
    env.choose_from_menu("Copy original path");
    assert_eq!(
        testing::clipboard_text(&mut env.visual).as_deref(),
        Some(r"C:\Users\a\Documents\gone.txt")
    );
}

#[gpui_kit::test]
fn an_item_in_the_recycle_bin_goes_back_or_shows_where_it_was(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.disk.folder(r"C:\Users\a\Documents", vec![]);
    env.select("gone.txt");
    env.choose_from_menu("Open the folder it was deleted from");
    env.visual.run_until_parked();
    assert_eq!(at(&env).0, r"C:\Users\a\Documents");
}

#[gpui_kit::test]
fn selected_text_is_copied_from_the_menu_over_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    // A click in the text gives it the keyboard.
    for (name, id) in [("notes.txt", "text-preview"), ("readme.md", "markdown-document")] {
        env.select(name);
        assert_eq!(
            env.more_rows()[0],
            "Open",
            "{name}: nothing selected, and the text wasn't asked"
        );
        env.right_click(id);
        assert_eq!(env.rows()[..2], ["Copy", "Select all"], "{name}");
        assert_eq!(
            env.element("Copy").disabled(),
            Some(true),
            "{name}: nothing is selected yet"
        );
        env.choose("Select all");
        env.right_click(id);
        env.choose("Copy");
        assert_eq!(
            testing::clipboard_text(&mut env.visual).as_deref(),
            Some("text"),
            "{name}"
        );
    }
}

#[gpui_kit::test]
fn the_text_of_a_table_is_copied_as_any_other(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.open_files("rows", &[("table.csv", b"a,b\n1,2\n")]);
    env.select("table.csv");
    assert_eq!(env.more_rows()[0], "Open", "the rows have no text to select");
    env.click("table-raw");
    env.settle();
    env.right_click("text-preview");
    env.choose("Select all");
    env.right_click("text-preview");
    env.choose("Copy");
    assert_eq!(testing::clipboard_text(&mut env.visual).as_deref(), Some("text"));
}

/// The right button selects the cell it is on, unless that is selected already, for the menu that opens there.
#[gpui_kit::test]
fn the_cells_of_a_table_are_copied_from_the_menu_over_them(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.open_files("rows", &[("table.csv", b"a,b\n1,2\n3,4\n")]);
    env.select("table.csv");
    env.right_click("table-cell-0:1");
    assert_eq!(env.rows()[..3], ["Copy", "Select all", "Open"]);
    env.choose("Copy");
    assert_eq!(testing::clipboard_text(&mut env.visual).as_deref(), Some("2"));
    env.right_click("table-cell-1:0");
    env.choose("Select all");
    env.right_click("table-cell-0:0");
    env.choose("Copy");
    let all = "a\tb\r\n1\t2\r\n3\t4";
    assert_eq!(testing::clipboard_text(&mut env.visual).as_deref(), Some(all));
    assert_eq!(
        testing::notices(&mut env.visual),
        0,
        "what is selected shows what was copied"
    );
}

#[gpui_kit::test]
fn the_colors_lens_offers_the_color_it_is_over(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.select("photo.bmp");
    env.click("preview-colors");
    env.visual.update(|window, cx| {
        window.render_frame(cx);
        window.hover("preview-picture", cx);
    });
    env.visual.run_until_parked();
    env.right_click("preview-picture");
    assert_eq!(env.rows()[0], "Copy #336699");
    env.choose("Copy #336699");
    assert_eq!(testing::clipboard_text(&mut env.visual).as_deref(), Some("#336699"));
    assert_eq!(testing::notices(&mut env.visual), 1);
}

/// The keyboard stays in the files for a press on the picture, with either button: the arrows go on from there.
#[gpui_kit::test]
fn a_right_click_on_a_picture_leaves_the_keyboard_where_it_was(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.select("photo.bmp");
    let picture = env.picture();
    env.right_click("preview-picture");
    assert_eq!(env.rows()[0], "Open");
    env.press("escape");
    let focused = env
        .visual
        .update(|window, cx| picture.focus_handle(cx).contains_focused(window, cx));
    assert!(!focused);
}

/// A text box has a menu of its own, Windows' one for text: the item's doesn't open with it.
#[gpui_kit::test]
fn a_right_click_in_a_text_box_of_the_preview_is_the_boxs_own(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.select("notes.txt");
    env.click("preview-marks-add-tag");
    let tag_box = env.element("Add a tag");
    assert_eq!(tag_box.role(), Some(Role::EditableComboBox));
    env.right_click_on(&tag_box);
    assert!(env.rows().is_empty(), "the item's menu stays closed");
}
