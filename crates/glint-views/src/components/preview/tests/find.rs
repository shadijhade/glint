//! Finding in what is previewed, with Ctrl+F: the bar over it, or the previewer's own box.

use super::*;
use crate::components::preview::MIN_WIDTH;
use crate::components::preview::hex::HexPreview;
use crate::components::preview::text::TextPreview;
use crate::kit::EditorState;
use crate::t;

impl Env {
    /// The box in the find bar.
    fn find_box(&mut self) -> ElementSnapshot {
        let found = self.visual.update(|window, cx| {
            window.render_frame(cx);
            let named = window.find_all_by_label("Find");
            named.into_iter().find(|e| e.role() != Some(Role::Button))
        });
        found.expect("the find bar is open")
    }

    /// The words in it.
    pub(crate) fn words(&mut self) -> String {
        self.find_box().value().unwrap_or_default().to_owned()
    }

    /// What the find bar over `view`, its ids beginning with `prefix`, says of them once the search is over.
    fn found_in(&mut self, view: &Entity<EntryView>, prefix: &str) -> String {
        self.until("the search is over", |env| {
            let status = view.read_with(&env.visual, EntryView::find_status);
            !status.is_some_and(|status| status.searching)
        });
        let status = testing::by_id(&mut self.visual, format!("{prefix}-find-status"));
        status.label().unwrap_or_default().to_owned()
    }

    /// [`Env::found_in`] Quick Look.
    fn looked_for(&mut self) -> String {
        let view = self.looked();
        self.found_in(&view, "quick-look")
    }

    /// The editor of the text that `probe` read.
    fn editor_of(&self, probe: &Entity<TextProbe>) -> Entity<EditorState> {
        let text = probe.read_with(&self.visual, |probe, _| match probe.state() {
            Probed::Text(previewer) => previewer.view().downcast::<TextPreview>().ok(),
            _ => None,
        });
        let text = text.expect("the text is shown");
        text.read_with(&self.visual, |text, _| text.editor().clone())
    }

    /// Opens Quick Look on a text file of its own, `a.txt`, that holds `text`. The next one is `b.txt`.
    fn look_at_text(&mut self, text: &str) {
        self.open_files("texts", &[("a.txt", text.as_bytes()), ("b.txt", b"b")]);
        let path = self.path("a.txt");
        self.fake.texts.borrow_mut().insert(path, Ok(read_of(text)));
        self.select("a.txt");
        self.look();
    }

    /// Whether a text box with this name has the keyboard. The pane under Quick Look may have one by the same name.
    fn is_typed_in(&mut self, label: &str) -> bool {
        self.visual.update(|window, cx| {
            window.render_frame(cx);
            let mut named = window.find_all_by_label(label).into_iter();
            named.any(|e| e.focused() == Some(true))
        })
    }
}

#[gpui_kit::test]
fn words_typed_in_the_bar_are_found_and_gone_through(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.look_at_text("one two\nONE three\nstone\n");
    env.press("ctrl-f");
    assert!(env.has("Find in preview"));
    assert_eq!(env.words(), "");
    env.type_in("one");
    assert_eq!(env.looked_for(), "1 of 3");
    env.press("enter");
    assert_eq!(env.looked_for(), "2 of 3");
    env.press("shift-enter");
    env.press("shift-enter");
    assert_eq!(env.looked_for(), "3 of 3", "round the ends");
    env.click("quick-look-find-next");
    assert_eq!(env.looked_for(), "1 of 3");
    env.click("quick-look-find-previous");
    assert_eq!(env.looked_for(), "3 of 3");
    // The buttons leave the keyboard in the box.
    env.type_in(" x");
    assert_eq!(env.words(), "one x");
    assert_eq!(env.looked_for(), "No matches");
    let next = testing::by_id(&mut env.visual, "quick-look-find-next");
    assert_eq!(next.disabled(), Some(true));
}

#[gpui_kit::test]
fn escape_closes_the_bar_and_then_quick_look(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.look_at_text("one two");
    env.press("ctrl-f");
    env.type_in("two");
    // The arrows are the box's while it has the keyboard.
    env.press("right");
    assert_eq!(env.looked_at().as_deref(), Some("a.txt"));
    env.press("escape");
    assert!(!env.has("Find in preview"));
    // And then they go to the next file again.
    env.press("right");
    env.settle();
    assert_eq!(env.looked_at().as_deref(), Some("b.txt"));
    assert!(!env.has("Find in preview"), "another file begins without the bar");
    env.press("escape");
    assert_eq!(env.looked_at(), None);
}

#[gpui_kit::test]
fn escape_on_the_box_takes_the_bar_away_before_it_closes(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.look_at_text("one two");
    let look = env
        .visual
        .update(|window, cx| window.focused(cx).expect("the box has the keyboard"));
    env.press("ctrl-f");
    env.type_in("two");
    env.visual.update(|window, cx| window.focus(&look, cx));
    env.press("escape");
    assert_eq!(env.looked_at().as_deref(), Some("a.txt"));
    assert!(!env.has("Find in preview"));
    env.press("escape");
    assert_eq!(env.looked_at(), None);
}

#[gpui_kit::test]
fn in_the_pane_the_bar_gives_the_keyboard_back_to_the_text(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.select("notes.txt");
    let probe = env.body_as::<TextProbe>().expect("a text is read");
    let editor = env.editor_of(&probe);
    env.focus(&editor);
    let has_keyboard = |env: &mut Env| {
        let focus = env.visual.update(|_, cx| editor.focus_handle(cx));
        env.visual.update(|window, _| focus.is_focused(window))
    };
    env.press("ctrl-f");
    assert!(env.has_id("preview-find"));
    assert!(!has_keyboard(&mut env));
    env.press("escape");
    assert!(!env.has_id("preview-find"));
    assert!(has_keyboard(&mut env));
    // Closed with its button, it gives it back too; and when the text has it already, it stays there.
    env.press("ctrl-f");
    env.click("preview-find-close");
    assert!(has_keyboard(&mut env));
    env.press("ctrl-f");
    env.focus(&editor);
    env.press("escape");
    assert!(!env.has_id("preview-find"));
    assert!(has_keyboard(&mut env));
}

#[gpui_kit::test]
fn the_bar_opens_with_the_words_selected_or_else_the_last_ones(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.look_at_text("one two\nthree two\n");
    env.press("ctrl-f");
    env.type_in("three");
    env.press("escape");
    // Nothing is selected by the person, but the match gone to is.
    env.press("ctrl-f");
    assert_eq!(env.words(), "three");
    assert_eq!(env.looked_for(), "1 of 1");
    env.press("escape");
    // The second "two", selected with the keyboard.
    let probe = env.looked_as::<TextProbe>();
    let editor = env.editor_of(&probe);
    editor.update(&mut env.visual, |editor, cx| editor.set_selected_range(14..17, cx));
    env.press("ctrl-f");
    assert_eq!(env.words(), "two");
    assert_eq!(env.looked_for(), "2 of 2", "the search begins where it is selected");
    // Typing goes over what is there.
    env.type_in("o");
    assert_eq!(env.words(), "o");
    // Lines that are selected aren't words: the last ones are there again.
    env.press("escape");
    editor.update(&mut env.visual, |editor, cx| editor.set_selected_range(0..12, cx));
    env.press("ctrl-f");
    assert_eq!(env.words(), "o");
}

#[gpui_kit::test]
fn another_view_of_the_file_is_searched_for_the_same_words(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.look_at_text("one two three two");
    env.press("ctrl-f");
    env.type_in("two");
    assert_eq!(env.looked_for(), "1 of 2");
    env.show_as(View::Hex);
    assert_eq!(env.looked_for(), "1 of 2");
    let hex = env.looked_as::<HexPreview>();
    assert_eq!(hex.read_with(&env.visual, |hex, _| hex.selected()), Some(4));
    env.show_as(View::File);
    assert_eq!(env.looked_for(), "1 of 2");
    assert_eq!(env.words(), "two");
}

#[gpui_kit::test]
fn ctrl_f_goes_to_the_box_of_a_previewer_that_has_one(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.open_files(
        "rows",
        &[("table.csv", b"a,b\n1,2\n3,4\n"), ("tree.json", br#"{"a": 1}"#)],
    );
    for (name, label) in [("table.csv", "Filter rows…"), ("tree.json", "jq filter")] {
        env.select(name);
        env.look();
        env.press("ctrl-f");
        assert!(!env.has("Find in preview"), "{name}");
        assert!(env.is_typed_in(label), "{name}");
        env.press("escape");
        env.press("escape");
        assert_eq!(env.looked_at(), None, "{name}");
    }
    // The file's text in place of the table is searched with the bar.
    env.select("table.csv");
    env.click("table-raw");
    env.settle();
    let view = env.entry_view().expect("an item is shown");
    view.update_in(&mut env.visual, EntryView::find);
    env.type_in("te");
    assert_eq!(
        env.found_in(&view, "preview"),
        "1 of 1",
        "the fake reads every file as “text”"
    );
}

#[gpui_kit::test]
fn a_picture_has_nothing_to_find(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.select("photo.bmp");
    let view = env.entry_view().expect("an item is shown");
    assert!(!view.update_in(&mut env.visual, EntryView::find));
    assert!(!env.has("Find in preview"));
    env.look();
    env.press("ctrl-f");
    assert!(!env.has("Find in preview"));
    assert_eq!(env.looked_at().as_deref(), Some("photo.bmp"));
}

#[gpui_kit::test]
fn the_bar_reads_from_the_right_in_arabic(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    testing::set_rtl(true);
    env.look_at_text("one");
    env.press("ctrl-f");
    let [bar, status, next, close] = [
        "quick-look-find",
        "quick-look-find-status",
        "quick-look-find-next",
        "quick-look-find-close",
    ]
    .map(|id| testing::by_id(&mut env.visual, id).bounds());
    let typed_in = env.find_box().bounds();
    testing::set_rtl(false);
    assert!(close.left() < next.left() && next.left() < status.left() && status.left() < typed_in.left());
    assert!(bar.right() - typed_in.right() < px(24.), "{typed_in:?} in {bar:?}");
}

#[gpui_kit::test]
fn the_bar_fits_a_narrow_pane(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.visual.simulate_resize(size(px(MIN_WIDTH), px(600.)));
    env.select("notes.txt");
    let view = env.entry_view().expect("an item is shown");
    view.update_in(&mut env.visual, EntryView::find);
    env.type_in("no such words");
    let [bar, status, previous, close] = [
        "preview-find",
        "preview-find-status",
        "preview-find-previous",
        "preview-find-close",
    ]
    .map(|id| testing::by_id(&mut env.visual, id).bounds());
    assert!(close.right() <= bar.right(), "{close:?} in {bar:?}");
    assert!(status.right() <= previous.left(), "{status:?} before {previous:?}");
    assert!(status.left() - bar.left() >= px(64.), "the box keeps room to type in");
}

#[gpui_kit::test]
fn the_bar_speaks_the_language(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.look_at_text("one");
    env.press("ctrl-f");
    for text in [
        || t!("Find in preview"),
        || t!("Find"),
        || t!("Previous match"),
        || t!("Next match"),
        || t!("Close find"),
    ] {
        pseudo_has(&mut env, || text().to_string());
    }
    env.type_in("zzz");
    pseudo_has(&mut env, || t!("No matches").to_string());
}
