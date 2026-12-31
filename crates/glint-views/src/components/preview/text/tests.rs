use super::*;
use crate::components::preview::sources::{TEXT_BYTES, Unread, fake};
use crate::testing::{self, entry_of, has, read_of};
use glint_core::fsx::TextPreview as TextRead;
use glint_model::cut::Cut as _;
use gpui_kit::base::ScrollbarMode;
use gpui_kit::component::Theme;
use gpui_kit::test::{ElementSnapshot, TestWindowExt};
use gpui_kit::{TestAppContext, VisualTestContext};

mod converting;
mod editing;
mod going;
mod reading;
mod status;
mod wrong;

/// The error a read of a file this account may not open gives.
fn denied() -> Unread {
    Unread::Read(std::io::Error::new(std::io::ErrorKind::PermissionDenied, "Access is denied. (os error 5)").into())
}

/// Opens a previewer for the file at `path`, which starts with `read`, in a window of its own.
fn preview(cx: &mut TestAppContext, path: &str, read: TextRead) -> (Entity<TextPreview>, VisualTestContext) {
    preview_of(cx, entry_of(path), read)
}

/// [`preview`] for an entry as its listing has it.
fn preview_of(cx: &mut TestAppContext, entry: FileEntry, read: TextRead) -> (Entity<TextPreview>, VisualTestContext) {
    cx.update(testing::init);
    preview_start(cx, entry, Start::of(read, Extent::START))
}

/// Opens a previewer for what was read of `entry`, in a window of its own.
fn preview_start(cx: &mut TestAppContext, entry: FileEntry, start: Start) -> (Entity<TextPreview>, VisualTestContext) {
    let (visual, view) = testing::open_window(cx, move |window, cx| {
        cx.new(|cx| TextPreview::new(&entry, start, window, cx).showing_lines(Place::Pane, window, cx))
    });
    (view, visual)
}

/// Opens a previewer for a file that holds `text`, which is read from it from then on.
fn preview_file(cx: &mut TestAppContext, path: &str, text: &str) -> (Entity<TextPreview>, VisualTestContext) {
    let (view, mut visual) = preview(cx, path, first(text, TEXT_BYTES));
    holds(&mut visual, text);
    (view, visual)
}

/// The file holds `text` from now on.
fn holds(visual: &mut VisualTestContext, text: &str) -> fake::Asked {
    let text = text.to_owned();
    visual.update(|_, cx| fake::texts_of(cx, move |bytes, _| Ok(first(&text, bytes))))
}

/// What the first `bytes` of a file that holds `text` read as.
fn first(text: &str, bytes: usize) -> TextRead {
    let end = text.floor_char_boundary(bytes);
    TextRead {
        truncated: end < text.len(),
        ..read_of(text.cut(..end))
    }
}

/// The listing's entry for the file at `path` with `attrs` set, which put it in an archive, the Recycle Bin or a closed
/// folder.
fn marked(path: &str, attrs: u32) -> FileEntry {
    let mut entry = entry_of(path);
    entry.attrs |= attrs;
    entry
}

/// Where the Recycle Bin keeps a recycled file, as core lists it.
const RECYCLED: &str = r"C:\$Recycle.Bin\S-1-5-21-1-2-3-1001\$R8K2J1Q.txt";

/// "Hello" in Arabic, written in the encoding Windows had for it, which was a guess.
fn old_arabic_read() -> TextRead {
    TextRead {
        encoding: Some("windows-1256".into()),
        guessed: true,
        ..read_of("مرحبا")
    }
}

/// `n` lines of text, the first one "line 1".
fn lines(n: usize) -> String {
    (1..=n)
        .flat_map(|n| ["line ".to_owned(), n.to_string(), "\n".to_owned()])
        .collect()
}

fn settle(cx: &mut VisualTestContext, done: impl FnMut(&mut VisualTestContext) -> bool) {
    testing::settle(cx, "the text", done);
}

/// Draws until what one frame leaves to the next is done.
fn frames(visual: &mut VisualTestContext) {
    for _ in 0..3 {
        visual.update(|window, _| window.refresh());
        visual.run_until_parked();
    }
}

fn click(visual: &mut VisualTestContext, id: &'static str) {
    visual.update(|window, cx| window.click(id, cx));
    visual.run_until_parked();
}

fn press(visual: &mut VisualTestContext, key: &'static str) {
    visual.update(|window, cx| window.press(key, cx));
    visual.run_until_parked();
}

/// The element with the id `id`, if it is there.
fn element(visual: &mut VisualTestContext, id: &'static str) -> Option<ElementSnapshot> {
    visual.update(|window, cx| {
        window.render_frame(cx);
        window.try_find(id)
    })
}

/// The text that is selected in the editor.
fn selected(visual: &VisualTestContext, view: &Entity<TextPreview>) -> String {
    view.read_with(visual, |v, cx| v.editor.read(cx).selected_text().to_string())
}

/// The lines in view, counted from 0.
fn in_view(visual: &mut VisualTestContext, view: &Entity<TextPreview>) -> Range<usize> {
    frames(visual);
    let rows = view.read_with(visual, |v, cx| v.editor.read(cx).visible_row_range());
    rows.expect("the text is laid out")
}

/// How far the text is scrolled.
fn scrolled(visual: &mut VisualTestContext, view: &Entity<TextPreview>) -> Point<Pixels> {
    frames(visual);
    view.read_with(visual, |v, cx| v.editor.read(cx).scroll_offset())
}

#[gpui_kit::test]
fn the_text_shows_in_a_read_only_editor_named_for_the_file(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let code = "fn main() {\n    println!(\"hi\");\n}\n";
    let (view, mut visual) = preview(cx, "C:\\src\\main.rs", read_of(code));
    assert!(has(&mut visual, "main.rs"), "the editor is named for the file");
    assert_eq!(view.read_with(&visual, TextPreview::shown_text), code);
    let language = view.read_with(&visual, |v, cx| v.editor.read(cx).language_name());
    assert_eq!(language, "Rust");
    // The toolbar's buttons are named.
    for label in ["Wrap long lines", "Copy text to clipboard"] {
        assert!(has(&mut visual, label), "{label}");
    }
    // The line numbers follow the setting, and the view keeps drawing.
    for show in [false, true] {
        visual.update(|_, cx| state::update(cx, |settings| settings.text_search.show_line_numbers = show));
        visual.run_until_parked();
        assert!(has(&mut visual, "main.rs"));
    }
}

#[gpui_kit::test]
fn arabic_text_shows_in_the_arabic_interface(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let arabic = "# تقرير الربع الأول\nمرحبا بالعالم\n";
    let (view, mut visual) = preview(cx, "C:\\مستندات\\ملاحظات.md", read_of(arabic));
    testing::set_rtl(true);
    frames(&mut visual);
    let named = has(&mut visual, "ملاحظات.md");
    testing::set_rtl(false);
    assert!(named);
    assert_eq!(view.read_with(&visual, TextPreview::shown_text), arabic);
}

/// A preview is for reading: there is nothing to type on a line after the last one.
#[gpui_kit::test]
fn a_text_scrolls_no_further_than_its_last_line(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (view, mut visual) = preview(cx, "C:\\t\\b.txt", read_of(lines(500).trim_end()));
    frames(&mut visual);
    let pages = (0..500).take_while(|_| {
        let moved = view.update(&mut visual, |v, cx| v.page(Page::Down, cx));
        frames(&mut visual);
        moved
    });
    assert!(
        (10..50).contains(&pages.count()),
        "a page at a time, until there is no more"
    );
    let (end, line) = view.read_with(&visual, |v, cx| {
        let editor = v.editor.read(cx);
        let end = editor.input_bounds().size.height - editor.scroll_offset().y;
        (end, editor.line_height().expect("the text is laid out"))
    });
    let lines = end / line;
    assert!((500. ..502.).contains(&lines), "{lines} lines are above the view's end");
}

/// The lines and their numbers run from the left in every language, so in Arabic they begin beside the scrollbar. The
/// numbers don't scroll sideways, and the bar under the text begins after them.
#[gpui_kit::test]
fn a_text_makes_room_for_a_scrollbar_at_the_left(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let wide = format!("{}\n", "wide ".repeat(200));
    let (view, mut visual) = preview(cx, "C:\\t\\a.rs", read_of(&wide.repeat(500)));
    visual.update(|_, cx| Theme::set_scrollbar_mode(ScrollbarMode::Always, cx));
    let text_begins = |visual: &mut VisualTestContext| {
        frames(visual);
        view.read_with(visual, |v, cx| v.editor.read(cx).input_bounds().left())
    };
    let in_english = text_begins(&mut visual);
    testing::mirror(&mut visual, true);
    let begins = text_begins(&mut visual);
    assert!(
        begins >= in_english + px(8.) && begins <= in_english + px(16.),
        "{begins:?}, {in_english:?}"
    );
    let area = view.read_with(&visual, |v, cx| {
        let text = v.editor.read(cx).input_bounds();
        Bounds::from_corners(point(px(0.), text.top()), text.bottom_right())
    });
    testing::press_at(&mut visual, testing::on_scrollbar(area, area.size.height / 2.), 1);
    let down = scrolled(&mut visual, &view);
    assert!(down.y < px(-1000.) && down.x == px(0.), "{down:?}");
    let below = area.bottom() - px(5.);
    // Its thumb is at the start of its way, right after the numbers.
    testing::press_at(&mut visual, point(area.right() / 2., below), 1);
    let across = scrolled(&mut visual, &view);
    assert!(across.x < px(-1000.) && across.y == down.y, "{across:?}");
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn long_lines_wrap_when_asked_and_in_the_next_file_too(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (view, mut visual) = preview(cx, "C:\\t\\a.txt", read_of("a line\n"));
    let on = |visual: &mut VisualTestContext| {
        testing::element(visual, "Wrap long lines").and_then(|button| button.checked())
    };
    assert_eq!(on(&mut visual), Some(false));
    click(&mut visual, "text-wrap");
    assert!(view.read_with(&visual, |v, _| v.wrapping()));
    assert_eq!(on(&mut visual), Some(true));
    let (next, mut visual) = preview(cx, "C:\\t\\b.txt", read_of("a line\n"));
    assert!(next.read_with(&visual, |v, _| v.wrapping()));
    assert_eq!(on(&mut visual), Some(true));
    click(&mut visual, "text-wrap");
    let (_next, mut visual) = preview(cx, "C:\\t\\c.txt", read_of("a line\n"));
    assert_eq!(on(&mut visual), Some(false));
}

#[gpui_kit::test]
fn copy_has_all_that_was_read_and_says_when_that_is_only_the_beginning(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    // More lines than are shown, with a Windows file's line ends.
    let text = lines(3000).replace('\n', "\r\n");
    let (_view, mut visual) = preview(cx, "C:\\logs\\big.log", read_of(&text));
    assert!(has(&mut visual, "Copy text to clipboard"));
    click(&mut visual, "text-copy");
    assert_eq!(testing::clipboard_text(&mut visual).as_deref(), Some(text.as_str()));

    let (_view, mut visual) = preview(cx, "C:\\logs\\big.log", first(&text, 1000));
    assert!(has(&mut visual, "Copy the beginning of the text to clipboard"));
}

/// Bug: in an Arabic window they lay over the first words, as the lines start at the left there too.
#[gpui_kit::test]
fn the_buttons_are_at_the_end_of_the_first_line_in_every_language(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (view, mut visual) = preview(cx, "C:\\logs\\a.log", read_of("one\ntwo"));
    for rtl in [false, true] {
        testing::set_rtl(rtl);
        view.update(&mut visual, |_, cx| cx.notify());
        let tools = testing::bounds_of(&mut visual, "text-toolbar");
        let view = testing::bounds_of(&mut visual, "text-preview");
        assert!(tools.left() > view.center().x, "{tools:?} in {view:?}, mirrored: {rtl}");
    }
    testing::set_rtl(false);
}

#[test]
fn every_icon_the_previewer_draws_is_embedded() {
    use gpui_kit::AssetSource as _;
    use gpui_kit::assets::AllAssets;
    for name in [IconName::TextWrap, IconName::Copy, IconName::Check, IconName::FileCheck] {
        let path = name.path();
        assert!(matches!(AllAssets.load(&path), Ok(Some(_))), "{path} is not embedded");
    }
}

/// Has the previewer do what the find bar asks, and gives what there is to say of it.
fn find(visual: &mut VisualTestContext, view: &Entity<TextPreview>, command: FindCommand) -> String {
    view.update_in(visual, |v, window, cx| v.find_with(command, window, cx));
    visual.run_until_parked();
    let status = view.read_with(visual, Previewer::find_status);
    status.map(|status| status.text.to_string()).unwrap_or_default()
}

/// Looking for `words`.
fn look(words: &'static str) -> FindCommand {
    FindCommand::Look(words.into())
}

/// The places marked: those of the matches, and that of the one gone to.
fn marks(visual: &VisualTestContext, view: &Entity<TextPreview>) -> (Vec<Range<usize>>, Option<Range<usize>>) {
    view.read_with(visual, |v, cx| (v.marks.get_ranges(cx), v.mark.get_ranges(cx).pop()))
}

/// What is selected in the editor.
fn selection(visual: &VisualTestContext, view: &Entity<TextPreview>) -> Range<usize> {
    view.read_with(visual, |v, cx| v.editor.read(cx).selected_range())
}

#[gpui_kit::test]
fn matches_are_marked_and_the_one_gone_to_is_selected(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (view, mut visual) = preview(cx, "C:\\t\\a.txt", read_of("one two\r\nONE three\r\nstone\r\n"));
    let places = vec![0..3, 8..11, 20..23];
    assert_eq!(find(&mut visual, &view, look("one")), "1 of 3");
    assert_eq!(marks(&visual, &view), (places.clone(), Some(0..3)));
    assert_eq!(selection(&visual, &view), 0..3);
    assert_eq!(find(&mut visual, &view, FindCommand::Next), "2 of 3");
    assert_eq!(marks(&visual, &view), (places, Some(8..11)));
    assert_eq!(selection(&visual, &view), 8..11);
    // Typing on goes on from there.
    assert_eq!(find(&mut visual, &view, look("one t")), "2 of 2");
    assert_eq!(selection(&visual, &view), 8..13);
    assert_eq!(find(&mut visual, &view, look("one x")), "No matches");
    assert_eq!(marks(&visual, &view), (vec![], None));
    // The end of the search leaves the last match selected.
    assert_eq!(find(&mut visual, &view, look("one t")), "2 of 2");
    assert_eq!(find(&mut visual, &view, look("")), "");
    assert_eq!(marks(&visual, &view), (vec![], None));
    assert_eq!(selection(&visual, &view), 8..13);
    assert_eq!(find(&mut visual, &view, FindCommand::Next), "", "nothing is looked for");
}

#[gpui_kit::test]
fn a_search_begins_at_the_line_in_view_and_shows_a_match_further_down(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let text = format!("{}needle\n", lines(600));
    let (view, mut visual) = preview(cx, "C:\\t\\long.txt", read_of(&text));
    assert!(in_view(&mut visual, &view).contains(&0));
    assert_eq!(find(&mut visual, &view, look("needle")), "1 of 1");
    let rows = in_view(&mut visual, &view);
    assert!(rows.contains(&600), "{rows:?}");
    // With nothing selected, the first match looked for from here is in view.
    view.update(&mut visual, |v, cx| {
        v.editor.update(cx, |editor, cx| editor.set_selected_range(0..0, cx));
    });
    visual.run_until_parked();
    let first = in_view(&mut visual, &view).start;
    find(&mut visual, &view, look("line"));
    let place = selection(&visual, &view);
    let line = view.read_with(&visual, |v, _| v.start.lines.cut(..place.start).matches('\n').count());
    assert!(line >= first, "{line} is at or after {first}");
}

#[gpui_kit::test]
fn a_search_of_the_start_of_a_file_says_that_it_is_no_more(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let cut = first("the start of it, and the end", 15);
    let (view, mut visual) = preview(cx, "C:\\t\\big.log", cut);
    assert_eq!(find(&mut visual, &view, look("end")), "No matches in the part shown");
    assert_eq!(find(&mut visual, &view, look("start")), "1 of 1");
}
