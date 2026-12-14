use super::*;
use crate::components::preview::sources::{Unread, fake};
use crate::testing::{self, Host, entry_of, has, read_of};
use glint_model::entries::attr;
use gpui_kit::test::TestWindowExt;
use gpui_kit::{TestAppContext, VisualTestContext};
use std::fmt::Write as _;
use std::sync::Mutex;

/// The note under a text that goes on past what is shown.
const ONLY_THE_START: &str = "Preview shows the beginning of the file. Open it to see the rest.";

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
    let (visual, view) = testing::open_window(cx, move |window, cx| {
        cx.new(|cx| TextPreview::new(&entry, Start::of(read), window, cx))
    });
    (view, visual)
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

fn settle(cx: &mut VisualTestContext, done: impl FnMut(&mut VisualTestContext) -> bool) {
    testing::settle(cx, "the text", done);
}

#[test]
fn languages_follow_the_extension_table() {
    for (ext, language) in [
        ("rs", "rust"),
        ("ts", "typescript"),
        ("mts", "typescript"),
        ("tsx", "tsx"),
        ("jsx", "jsx"),
        ("js", "javascript"),
        ("mjs", "javascript"),
        ("cjs", "javascript"),
        ("py", "python"),
        ("sh", "bash"),
        ("ps1", "powershell"),
        ("html", "markup"),
        ("svg", "markup"),
        ("csproj", "markup"),
        ("vue", "markup"),
        ("scss", "css"),
        ("cs", "csharp"),
        ("hpp", "cpp"),
        ("h", "c"),
        ("yml", "yaml"),
        ("md", "markdown"),
        ("toml", "toml"),
        ("sql", "sql"),
        ("txt", "text"),
        ("", "text"),
        ("RS", "text"),
    ] {
        assert_eq!(language_for(ext), language, "{ext}");
    }
    // Every language in the list has a grammar name; plain text has none.
    for name in LANGUAGE_NAMES {
        assert!(editor_language(name).is_some(), "{name}");
    }
    assert_eq!(editor_language("text"), None);
}

#[test]
fn encodings_are_named_as_people_call_them() {
    assert_eq!(encoding_name("windows-1256"), "Arabic (Windows-1256)");
    assert_eq!(encoding_name("WINDOWS-1256"), "Arabic (Windows-1256)");
    assert_eq!(encoding_name("UTF-16LE"), "Unicode (UTF-16)");
    assert_eq!(encoding_name("x-unknown"), "x-unknown");
    assert_eq!(ENCODINGS.len(), 22);
}

/// `n` lines of text, each ended by `end`.
fn lines(n: usize, end: &str) -> String {
    (0..n).fold(String::new(), |mut text, i| {
        let _ = write!(text, "line {i}{end}");
        text
    })
}

#[test]
fn a_text_is_cut_only_when_lines_follow_the_last_one_shown() {
    // The last line shown ends the file, with a line break or without one: nothing is left out.
    let whole = Start::of(read_of(&lines(TEXT_LINES, "\n")));
    assert_eq!(whole.lines, whole.text);
    assert!(!whole.more);
    let whole = Start::of(read_of(lines(TEXT_LINES, "\n").trim_end()));
    assert_eq!(whole.lines, whole.text);
    assert!(!whole.more);
    // One line more is left out, however short.
    for next in ["x", "\n"] {
        let start = Start::of(read_of(&format!("{}{next}", lines(TEXT_LINES, "\n"))));
        assert!(start.more, "{next:?}");
        assert_eq!(start.lines.split('\n').count(), TEXT_LINES, "{next:?}");
        assert!(start.lines.ends_with("line 1999"), "{next:?}");
        assert!(start.text.ends_with(next), "all that was read is kept to be copied");
    }
    // A read that stopped before the end of the file says so, however few its lines.
    let mut stopped = read_of("a\nb\n");
    stopped.truncated = true;
    assert!(Start::of(stopped).more);
}

#[test]
fn a_windows_files_line_ends_are_shown_as_line_ends_alone() {
    let start = Start::of(read_of("one\r\ntwo\r\n\r\nfour"));
    assert_eq!(start.lines.as_ref(), "one\ntwo\n\nfour");
    assert_eq!(start.text.as_ref(), "one\r\ntwo\r\n\r\nfour", "copied as it is written");
    // The last line shown of a cut file keeps nothing of its line end.
    let start = Start::of(read_of(&lines(TEXT_LINES + 1, "\r\n")));
    assert!(start.more);
    assert!(start.lines.ends_with("line 1999"));
    assert!(!start.lines.contains('\r'));
    // A \r that ends no line is a character like another.
    assert_eq!(Start::of(read_of("a\rb\r\n")).lines.as_ref(), "a\rb\n");
}

#[gpui_kit::test]
fn the_text_shows_in_a_read_only_editor_named_for_the_file(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (view, mut visual) = preview(
        cx,
        "C:\\src\\main.rs",
        read_of("fn main() {\n    println!(\"hi\");\n}\n"),
    );
    assert!(has(&mut visual, "main.rs"), "the editor is named for the file");
    let (text, language) = view.read_with(&visual, |v, cx| {
        let editor = v.editor.read(cx);
        (editor.value(), editor.language_name())
    });
    assert_eq!(text.as_ref(), "fn main() {\n    println!(\"hi\");\n}\n");
    assert_eq!(language.as_ref(), "rs", "highlighted as Rust");
    assert!(!has(&mut visual, ONLY_THE_START));
    // The toolbar's buttons are named.
    for label in ["Wrap long lines", "Copy text to clipboard"] {
        assert!(has(&mut visual, label), "{label}");
    }
    // No encoding button for plain UTF-8.
    assert!(view.read_with(&visual, |v, _| v.encoding_read().is_none()));
    // The line numbers follow the setting, and the view keeps drawing.
    visual.update(|_, cx| state::update(cx, |settings| settings.text_search.show_line_numbers = false));
    visual.run_until_parked();
    assert!(has(&mut visual, "main.rs"));
    visual.update(|_, cx| state::update(cx, |settings| settings.text_search.show_line_numbers = true));
    visual.run_until_parked();
    assert!(has(&mut visual, "main.rs"));
}

#[gpui_kit::test]
fn a_search_line_pressed_in_the_list_is_shown_in_the_open_preview(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (view, mut visual) = preview(cx, "C:\\src\\main.rs", read_of("one\ntwo\nthree\nfour\n"));
    let selected = |view: &Entity<TextPreview>, visual: &VisualTestContext| {
        view.read_with(visual, |v, cx| v.editor.read(cx).selected_text().to_string())
    };
    assert_eq!(selected(&view, &visual), "");
    // Another file's line is not this one's.
    visual.update(|_, cx| crate::components::preview::spot(cx, "C:\\src\\other.rs", 2));
    visual.run_until_parked();
    assert_eq!(selected(&view, &visual), "");
    // Its own line is selected.
    visual.update(|_, cx| crate::components::preview::spot(cx, "C:\\src\\main.rs", 3));
    visual.run_until_parked();
    assert_eq!(selected(&view, &visual), "three");
}

#[gpui_kit::test]
fn a_big_file_shows_its_first_lines_and_says_so(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let text = lines(3000, "\n");
    let (view, mut visual) = preview(cx, "C:\\logs\\big.log", read_of(&text));
    let shown = view.read_with(&visual, TextPreview::shown_text);
    // 2,000 lines, not 3,000 (the 2,001st would be "line 2000").
    assert_eq!(shown.split('\n').count(), TEXT_LINES);
    assert!(shown.ends_with("line 1999"));
    assert!(has(&mut visual, ONLY_THE_START));
    // Copy has everything that was read.
    visual.update(|window, cx| window.click("text-copy", cx));
    visual.run_until_parked();
    let copied = visual.read_from_clipboard().and_then(|item| item.text());
    assert_eq!(copied.as_deref(), Some(text.as_str()));
}

#[gpui_kit::test]
fn arabic_text_shows_in_the_arabic_interface(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(true);
    let arabic = "# تقرير الربع الأول\nمرحبا بالعالم\n";
    let (view, mut visual) = preview(cx, "C:\\مستندات\\ملاحظات.md", read_of(arabic));
    assert!(has(&mut visual, "ملاحظات.md"));
    assert_eq!(view.read_with(&visual, TextPreview::shown_text).as_ref(), arabic);
    // The toolbar is named in Arabic and still there (placed at the end edge, which is the left).
    assert!(has(&mut visual, &t!("Wrap long lines")));
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn another_encoding_reads_the_file_again_and_wrap_toggles(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (view, mut visual) = preview(cx, "C:\\old\\a.txt", old_arabic_read());
    assert_eq!(
        view.read_with(&visual, |v, _| v.encoding_read().map(|(e, g)| (e.to_string(), g))),
        Some(("windows-1256".into(), true))
    );
    // The encoding button says what it was detected as.
    assert!(has(&mut visual, "Detected as Arabic (Windows-1256): choose another"));
    // The button opens the encodings to choose from.
    visual.update(|window, cx| window.click("text-encoding", cx));
    visual.run_until_parked();
    assert!(
        view.read_with(&visual, |v, _| v.menu.is_some()),
        "the encoding menu is open"
    );
    assert_eq!(testing::by_id(&mut visual, "text-encoding").expanded(), Some(true));
    // The wrap button flips, and says that it is on.
    visual.update(|window, cx| window.press("escape", cx));
    visual.run_until_parked();
    let on = |visual: &mut VisualTestContext| {
        testing::element(visual, "Wrap long lines").and_then(|button| button.checked())
    };
    assert_eq!(on(&mut visual), Some(false));
    visual.update(|window, cx| window.click("text-wrap", cx));
    visual.run_until_parked();
    assert!(view.read_with(&visual, |v, _| v.wrapping()));
    assert_eq!(on(&mut visual), Some(true));
    // Choosing an encoding reads the file again, asking for it. The text on screen stays until the new one is in.
    let asked = visual.update(|_, cx| {
        fake::texts(cx, || {
            let mut read = read_of("other letters");
            read.encoding = Some("ISO-8859-6".into());
            Ok(read)
        })
    });
    let release = visual.update(|_, cx| fake::hold_texts(cx));
    visual.update(|window, cx| view.update(cx, |v, cx| v.read_as(Some("ISO-8859-6".into()), window, cx)));
    visual.run_until_parked();
    assert_eq!(
        *asked.borrow(),
        [(PathBuf::from("C:\\old\\a.txt"), Some("ISO-8859-6".to_string()))]
    );
    assert_eq!(view.read_with(&visual, TextPreview::shown_text).as_ref(), "مرحبا");
    release.close();
    visual.run_until_parked();
    assert_eq!(
        view.read_with(&visual, TextPreview::shown_text).as_ref(),
        "other letters"
    );
    assert_eq!(
        view.read_with(&visual, |v, _| v.encoding_read().map(|(e, g)| (e.to_string(), g))),
        Some(("ISO-8859-6".into(), false))
    );
    assert!(view.read_with(&visual, |v, _| v.wrapping()), "it is still wrapped");
}

#[gpui_kit::test]
fn a_text_that_cannot_be_read_again_stays_as_it_was_and_says_why(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (view, mut visual) = preview(cx, "C:\\old\\a.txt", old_arabic_read());
    let mut read_as = |encoding: &str, answer: fn() -> Result<TextRead, Unread>| {
        visual.update(|window, cx| {
            fake::texts(cx, answer);
            view.update(cx, |v, cx| v.read_as(Some(encoding.into()), window, cx));
        });
        visual.run_until_parked();
        assert_eq!(view.read_with(&visual, TextPreview::shown_text).as_ref(), "مرحبا");
        assert_eq!(
            view.read_with(&visual, |v, _| v.encoding_read().map(|(e, _)| e.to_string())),
            Some("windows-1256".into())
        );
        visual.update(|window, cx| window.notifications(cx).len())
    };
    assert_eq!(read_as("ISO-8859-6", || Err(denied())), 1, "a notice says why");
    let binary = || {
        Ok(TextRead {
            binary: true,
            ..read_of("")
        })
    };
    assert_eq!(read_as("UTF-16LE", binary), 2, "and that it isn't text any more");
}

#[test]
fn convert_to_utf8_is_for_files_on_disk_that_are_not_utf8() {
    // Read as an old encoding, on disk: offered.
    let on_disk = entry_of("C:\\old\\a.txt");
    assert!(can_convert_to_utf8(&on_disk, Some("windows-1256")));
    assert!(can_convert_to_utf8(&on_disk, Some("UTF-16LE")));
    // Plain UTF-8 (no encoding noted, or named as such in any case): nothing to convert.
    assert!(!can_convert_to_utf8(&on_disk, None));
    assert!(!can_convert_to_utf8(&on_disk, Some("UTF-8")));
    assert!(!can_convert_to_utf8(&on_disk, Some("utf-8")));
    // A file in an archive, the Recycle Bin or a closed folder is read, never rewritten where it is.
    let inside = marked("C:\\old\\bundle.zip\\a.txt", attr::IN_ARCHIVE);
    assert!(!can_convert_to_utf8(&inside, Some("windows-1256")));
    assert!(!can_convert_to_utf8(
        &marked(RECYCLED, attr::RECYCLED),
        Some("windows-1256")
    ));
    let closed = marked("C:\\Users\\Other\\a.txt", attr::CLOSED);
    assert!(!can_convert_to_utf8(&closed, Some("windows-1256")));
}

/// What a fake conversion was asked: the files, and the encoding.
type Asked = Arc<Mutex<Vec<(String, Option<String>)>>>;

/// A conversion that answers `report` and remembers what it was asked.
fn fake_convert(cx: &mut VisualTestContext, report: Report) -> Asked {
    let asked: Asked = Arc::new(Mutex::new(Vec::new()));
    let log = asked.clone();
    let convert: Convert = Arc::new(move |files, encoding| {
        if let Ok(mut log) = log.lock() {
            log.push((files.join("|"), encoding));
        }
        let report = report.clone();
        Box::pin(async move { Ok(report) })
    });
    cx.update(|_, cx| init_convert_with(cx, convert));
    asked
}

fn made(path: &str) -> Report {
    Report {
        made: vec![path.to_string()],
        recycled: vec![glint_core::actions::Recycled {
            path: path.to_string(),
            bin: "C:\\$Recycle.Bin\\S-1\\$R1.txt".to_string(),
        }],
        ..Default::default()
    }
}

/// The explorer Ctrl+Z reaches, on a fake disk.
fn with_explorer(cx: &mut VisualTestContext) -> Entity<crate::explorer::Explorer> {
    let disk = crate::explorer::fake::FakeDisk::new();
    disk.folder("C:\\", Vec::new());
    let source = disk.source();
    cx.update(|_, cx| {
        crate::explorer::init_with(cx, source);
        crate::explorer::explorer(cx)
    })
}

fn next_undo(cx: &VisualTestContext, explorer: &Entity<crate::explorer::Explorer>) -> Option<UndoWhat> {
    explorer.read_with(cx, |e, _| e.next_undo().map(|(_, what)| what.clone()))
}

fn old_arabic_read() -> TextRead {
    let mut read = read_of("مرحبا");
    read.encoding = Some("windows-1256".into());
    read.guessed = true;
    read
}

/// Whether the open encoding menu has a heading with these words.
fn has_heading(view: &Entity<TextPreview>, visual: &VisualTestContext, words: &str) -> bool {
    view.read_with(visual, |v, cx| {
        v.menu.as_ref().is_some_and(|open| {
            open.view()
                .read(cx)
                .nodes()
                .iter()
                .any(|node| matches!(node, Node::Heading(text) if text.as_ref() == words))
        })
    })
}

#[gpui_kit::test]
fn the_encoding_menu_offers_convert_only_for_a_file_that_is_not_utf8(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    // An old Arabic file: the item is there, above "Read as".
    let (view, mut visual) = preview(cx, "C:\\old\\a.txt", old_arabic_read());
    visual.update(|window, cx| window.click("text-encoding", cx));
    visual.run_until_parked();
    assert!(has(&mut visual, "Convert to UTF-8"));
    assert!(has_heading(&view, &visual, "Read as"));

    // A UTF-8 file: the menu has the encodings only.
    let (view, mut visual) = preview(cx, "C:\\old\\b.txt", read_of("plain"));
    assert!(view.read_with(&visual, |v, _| v.encoding_read().is_none()));
    visual.update(|window, cx| view.update(cx, |v, cx| v.open_encoding_menu(point(px(10.), px(10.)), window, cx)));
    visual.run_until_parked();
    assert!(has_heading(&view, &visual, "Read as"));
    assert!(!has(&mut visual, "Convert to UTF-8"));

    // A file in an archive or the Recycle Bin is read, never rewritten.
    let inside = marked("C:\\old\\bundle.zip\\a.txt", attr::IN_ARCHIVE);
    for entry in [inside, marked(RECYCLED, attr::RECYCLED)] {
        let (view, mut visual) = preview_of(cx, entry, old_arabic_read());
        visual.update(|window, cx| view.update(cx, |v, cx| v.open_encoding_menu(point(px(10.), px(10.)), window, cx)));
        visual.run_until_parked();
        assert!(has_heading(&view, &visual, "Read as"));
        assert!(!has(&mut visual, "Convert to UTF-8"));
    }
}

#[gpui_kit::test]
fn the_encoding_menu_is_a_menu_view_and_choosing_a_row_reads_the_file_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (view, mut visual) = preview(cx, r"C:\old\a.txt", old_arabic_read());
    let asked = visual.update(|_, cx| fake::texts(cx, || Ok(read_of("again"))));
    visual.update(|window, cx| window.click("text-encoding", cx));
    visual.run_until_parked();
    // The rows: Convert, a line, the heading, then every encoding, the one it was read as checked.
    let labels = view.read_with(&visual, |v, cx| {
        let menu = v.menu.as_ref().expect("the menu is open").view().read(cx);
        menu.nodes()
            .iter()
            .filter_map(|node| match node {
                Node::Item(entry) => Some((entry.label.to_string(), entry.check)),
                _ => None,
            })
            .collect::<Vec<_>>()
    });
    assert_eq!(labels[0].0, "Convert to UTF-8");
    assert_eq!(labels.len(), 1 + ENCODINGS.len());
    assert_eq!(
        labels.iter().filter(|(_, check)| *check == Some(true)).count(),
        1,
        "one encoding is the one it was read as"
    );
    assert!(
        labels
            .iter()
            .any(|(label, check)| label == "Arabic (Windows-1256)" && *check == Some(true))
    );
    // Choosing "Arabic (ISO-8859-6)" reads it again as that, and the menu is gone.
    let index = view.read_with(&visual, |v, cx| {
        v.menu
            .as_ref()
            .expect("open")
            .view()
            .read(cx)
            .nodes()
            .iter()
            .position(|node| matches!(node, Node::Item(e) if e.label == "Arabic (ISO-8859-6)"))
            .expect("the row")
    });
    visual.update(|window, cx| window.click(("menu-row", index), cx));
    visual.run_until_parked();
    assert_eq!(
        *asked.borrow(),
        [(PathBuf::from(r"C:\old\a.txt"), Some("ISO-8859-6".to_string()))]
    );
    assert!(view.read_with(&visual, |v, _| v.menu.is_none()));
}

#[gpui_kit::test]
fn converting_asks_core_for_the_file_as_read_offers_undo_and_reads_it_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (view, mut visual) = preview(cx, "C:\\old\\a.txt", old_arabic_read());
    let explorer = with_explorer(&mut visual);
    let convert_asked = fake_convert(&mut visual, made("C:\\old\\a.txt"));
    let read_asked = visual.update(|_, cx| fake::texts(cx, || Ok(read_of("مرحبا"))));

    visual.update(|window, cx| view.update(cx, |v, cx| v.convert("windows-1256".into(), window, cx)));
    settle(&mut visual, |_| !read_asked.borrow().is_empty());

    // Core was asked for that one file, read as the encoding on screen.
    assert_eq!(
        convert_asked.lock().ok().map(|a| a.clone()),
        Some(vec![("C:\\old\\a.txt".to_string(), Some("windows-1256".to_string()))])
    );
    // Ctrl+Z (and the notification's Undo) take it back.
    assert_eq!(next_undo(&visual, &explorer), Some(UndoWhat::ConvertToUtf8(1)));
    // The file is read again as detected, not as the old encoding.
    assert_eq!(*read_asked.borrow(), [(PathBuf::from("C:\\old\\a.txt"), None)]);
    // The notification offers Undo.
    let offered = visual.update(|window, cx| {
        window.render_frame(cx);
        window.try_find("action-undo").is_some()
    });
    assert!(offered, "the notification has an Undo button");
}

#[gpui_kit::test]
fn several_files_are_one_undo_step_and_a_failure_is_not_one(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    cx.update(testing::init);
    let (mut visual, _view) = testing::open_window(cx, |_, cx| cx.new(|_| Host));
    let explorer = with_explorer(&mut visual);
    let mut two = made("C:\\old\\a.txt");
    two.made.push("C:\\old\\b.txt".to_string());
    two.recycled.push(glint_core::actions::Recycled {
        path: "C:\\old\\b.txt".to_string(),
        bin: "C:\\$Recycle.Bin\\S-1\\$R2.txt".to_string(),
    });
    let asked = fake_convert(&mut visual, two);
    let task = visual
        .update(|window, cx| convert_to_utf8(vec!["C:\\old\\a.txt".into(), "C:\\old\\b.txt".into()], None, window, cx));
    let done = visual.foreground_executor().block_test(task);
    visual.run_until_parked();
    assert!(done);
    // As detected (no encoding), both files in one call, one step.
    assert_eq!(
        asked.lock().ok().map(|a| a.clone()),
        Some(vec![("C:\\old\\a.txt|C:\\old\\b.txt".to_string(), None)])
    );
    assert_eq!(next_undo(&visual, &explorer), Some(UndoWhat::ConvertToUtf8(2)));

    // A file core couldn't convert makes nothing to undo, and the task says so.
    let failed = Report {
        failed: vec![("C:\\old\\c.txt".to_string(), "It's UTF-8 already".to_string())],
        ..Default::default()
    };
    fake_convert(&mut visual, failed);
    let task = visual.update(|window, cx| convert_to_utf8(vec!["C:\\old\\c.txt".into()], None, window, cx));
    assert!(!visual.foreground_executor().block_test(task));
    visual.run_until_parked();
    assert_eq!(
        next_undo(&visual, &explorer),
        Some(UndoWhat::ConvertToUtf8(2)),
        "nothing new to undo"
    );
}

/// A conversion whose marks couldn't be kept is still a conversion: the marks get a notice of their own, not
/// "not converted".
#[gpui_kit::test]
fn a_conversion_that_couldnt_keep_the_marks_says_so_apart_from_a_failure(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    cx.update(testing::init);
    let (mut visual, _view) = testing::open_window(cx, |_, cx| cx.new(|_| Host));
    with_explorer(&mut visual);
    let mut report = made("C:\\old\\a.txt");
    report
        .failed
        .push(("C:\\old\\b.txt".to_string(), "It's UTF-8 already".to_string()));
    report.marks_left.push((
        "C:\\old\\a.txt".to_string(),
        "Couldn't keep the marks on this PC".to_string(),
    ));
    fake_convert(&mut visual, report);
    let task = visual.update(|window, cx| convert_to_utf8(vec!["C:\\old\\a.txt".into()], None, window, cx));
    assert!(visual.foreground_executor().block_test(task));
    visual.run_until_parked();
    // The conversion with its Undo, the failure, and the marks: three notices.
    assert_eq!(visual.update(|window, cx| window.notifications(cx).len()), 3);
}

/// When some files were converted and others weren't, the title counts the others in the forms the interface's
/// language has for a count, such as Arabic's for two.
#[test]
fn what_wasnt_converted_is_counted_in_the_languages_own_forms() {
    use glint_model::i18n::{Language, speaking};
    let _guard = testing::lock();
    assert_eq!(failure_title(1, 1), "1 file not converted");
    assert_eq!(failure_title(0, 3), "Couldn't convert it to UTF-8");
    let (said, two) = speaking(Language::Ar, || (failure_title(1, 2), plural(2, "file")));
    assert!(said.contains(&two), "{said}");
}

#[gpui_kit::test]
fn a_conversion_with_no_window_to_own_it_says_why_and_makes_nothing(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    cx.update(testing::init);
    let (mut visual, _view) = testing::open_window(cx, |_, cx| cx.new(|_| Host));
    let convert: Convert = Arc::new(|_, _| Box::pin(async { Err(ConvertError::Unavailable(CoreError::NoWindow)) }));
    visual.update(|_, cx| init_convert_with(cx, convert));
    let task = visual.update(|window, cx| convert_to_utf8(vec!["C:\\old\\a.txt".into()], None, window, cx));
    assert!(!visual.foreground_executor().block_test(task));
    visual.run_until_parked();
    assert_eq!(visual.update(|window, cx| window.notifications(cx).len()), 1);
}

#[test]
fn every_icon_the_previewer_draws_is_embedded() {
    use gpui_kit::AssetSource as _;
    use gpui_kit::assets::AllAssets;
    let used = [
        IconName::Languages,
        IconName::TextWrap,
        IconName::Copy,
        IconName::Check,
        IconName::FileCheck,
        IconName::FolderOpen,
    ];
    for name in used {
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
    let mut text = lines(600, "\n");
    text.push_str("needle\n");
    let (view, mut visual) = preview(cx, "C:\\t\\long.txt", read_of(&text));
    let in_view = |visual: &mut VisualTestContext| {
        for _ in 0..3 {
            visual.update(TestWindowExt::render_frame);
            visual.run_until_parked();
        }
        let rows = view.read_with(visual, |v, cx| v.editor.read(cx).visible_row_range());
        rows.expect("the text is laid out")
    };
    assert!(in_view(&mut visual).contains(&0));
    assert_eq!(find(&mut visual, &view, look("needle")), "1 of 1");
    let rows = in_view(&mut visual);
    assert!(rows.contains(&600), "{rows:?}");
    // With nothing selected, the first match looked for from here is in view.
    view.update(&mut visual, |v, cx| {
        v.editor.update(cx, |editor, cx| editor.set_selected_range(0..0, cx));
    });
    visual.run_until_parked();
    let first = in_view(&mut visual).start;
    find(&mut visual, &view, look("line"));
    let place = selection(&visual, &view);
    let line = view.read_with(&visual, |v, _| v.start.lines.cut(..place.start).matches('\n').count());
    assert!(line >= first, "{line} is at or after {first}");
}

#[gpui_kit::test]
fn a_text_read_again_is_searched_for_the_same_words(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (view, mut visual) = preview(cx, "C:\\old\\a.txt", old_arabic_read());
    assert_eq!(find(&mut visual, &view, look("letters")), "No matches");
    visual.update(|window, cx| {
        fake::texts(cx, || Ok(read_of("other letters")));
        view.update(cx, |v, cx| v.read_as(Some("ISO-8859-6".into()), window, cx));
    });
    visual.run_until_parked();
    let status = view
        .read_with(&visual, Previewer::find_status)
        .expect("a search goes on");
    assert_eq!(status.text, "1 of 1");
    assert_eq!(marks(&visual, &view).1, Some(6..13));
}

#[gpui_kit::test]
fn a_search_of_the_start_of_a_file_says_that_it_is_no_more(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut cut = read_of("the start of it");
    cut.truncated = true;
    let (view, mut visual) = preview(cx, "C:\\t\\big.log", cut);
    assert_eq!(find(&mut visual, &view, look("end")), "No matches in the part shown");
    assert_eq!(find(&mut visual, &view, look("start")), "1 of 1");
}
