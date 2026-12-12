#![expect(clippy::disallowed_methods, reason = "tests check their own paths as text")]
use super::*;
use crate::testing::{self, Host, has, read_of};
use glint_model::entries::attr;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{TestAppContext, VisualTestContext};
use std::fmt::Write as _;
use std::sync::Mutex;

/// What a fake source was asked: the path and the encoding.
type Asked = Arc<Mutex<Vec<(String, Option<String>)>>>;

/// The error a read of a file this account may not open gives.
fn denied() -> glint_core::fsx::Error {
    std::io::Error::new(std::io::ErrorKind::PermissionDenied, "Access is denied. (os error 5)").into()
}

/// A source answering with `answer` (a failure made afresh for each read), remembering what it was asked.
fn fake(answer: Result<TextRead, fn() -> glint_core::fsx::Error>) -> (TextSource<glint_core::fsx::Error>, Asked) {
    let asked = Arc::new(Mutex::new(Vec::new()));
    let log = asked.clone();
    let source: TextSource<glint_core::fsx::Error> = Arc::new(move |path, encoding| {
        if let Ok(mut log) = log.lock() {
            log.push((path, encoding));
        }
        let answer = match &answer {
            Ok(read) => Ok(TextRead {
                text: read.text.clone(),
                truncated: read.truncated,
                binary: read.binary,
                encoding: read.encoding.clone(),
                guessed: read.guessed,
            }),
            Err(failure) => Err(failure()),
        };
        Box::pin(async move { answer })
    });
    (source, asked)
}

/// `source` with every read held until the returned sender is closed: a read under way is then a state the test
/// looks at for as long as it likes, however soon core's threads would answer.
fn held(source: TextSource<glint_core::fsx::Error>) -> (TextSource<glint_core::fsx::Error>, async_channel::Sender<()>) {
    let (release, released) = async_channel::bounded::<()>(1);
    let held: TextSource<glint_core::fsx::Error> = Arc::new(move |path, encoding| {
        let (read, released) = (source(path, encoding), released.clone());
        Box::pin(async move {
            // Nothing is ever sent: the wait ends when the channel closes.
            released.recv().await.unwrap_or(());
            read.await
        })
    });
    (held, release)
}

/// Opens a previewer for the file at `path` on disk, reading through `source`, in a window of its own.
fn preview(
    cx: &mut TestAppContext,
    path: &str,
    source: TextSource<glint_core::fsx::Error>,
) -> (Entity<TextPreview>, VisualTestContext) {
    preview_of(cx, entry_of(path), source)
}

/// [`preview`] for an entry as its listing has it.
fn preview_of(
    cx: &mut TestAppContext,
    entry: FileEntry,
    source: TextSource<glint_core::fsx::Error>,
) -> (Entity<TextPreview>, VisualTestContext) {
    cx.update(testing::init);
    let (visual, view) = testing::open_window(cx, move |window, cx| {
        cx.new(|cx| TextPreview::with_source(&entry, source, window, cx))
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

#[test]
fn paths_give_their_extension_and_whether_they_are_in_an_archive() {
    assert_eq!(ext_of("C:\\src\\Main.RS"), "rs");
    assert_eq!(ext_of("C:\\src\\.gitignore"), "");
    assert_eq!(ext_of("C:\\src\\Makefile"), "");
    assert_eq!(ext_of("C:\\notes\\تقرير.md"), "md");
    assert!(!is_archived_path("C:\\files\\a.zip"));
    assert!(is_archived_path("C:\\files\\a.zip\\inside\\b.txt"));
}

#[gpui_kit::test]
fn the_text_shows_in_a_read_only_editor_named_for_the_file(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (source, asked) = fake(Ok(read_of("fn main() {\n    println!(\"hi\");\n}\n")));
    let (source, release) = held(source);
    let (view, mut visual) = preview(cx, "C:\\src\\main.rs", source);
    // The read is under way: the UI thread didn't wait for it.
    assert!(view.read_with(&visual, |v, _| matches!(v.state, Load::Waiting)));
    assert!(has(&mut visual, "Loading…"));
    release.close();
    settle(&mut visual, |cx| {
        view.read_with(cx, |v, _| matches!(v.state, Load::Shown(_)))
    });
    assert_eq!(
        asked.lock().map(|a| a.clone()).unwrap_or_default(),
        vec![("C:\\src\\main.rs".to_string(), None)]
    );
    assert!(has(&mut visual, "main.rs"), "the editor is named for the file");
    let (text, language) = view.read_with(&visual, |v, cx| match &v.state {
        Load::Shown(shown) => (shown.editor.read(cx).value(), shown.editor.read(cx).language_name()),
        _ => Default::default(),
    });
    assert_eq!(text.as_ref(), "fn main() {\n    println!(\"hi\");\n}\n");
    assert_eq!(language.as_ref(), "rs", "highlighted as Rust");
    assert!(!has(
        &mut visual,
        "Preview shows the beginning of the file. Open it to see the rest."
    ));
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
    let (source, _) = fake(Ok(read_of("one\ntwo\nthree\nfour\n")));
    let (view, mut visual) = preview(cx, "C:\\src\\main.rs", source);
    settle(&mut visual, |cx| {
        view.read_with(cx, |v, _| matches!(v.state, Load::Shown(_)))
    });
    let selected = |view: &Entity<TextPreview>, visual: &VisualTestContext| {
        view.read_with(visual, |v, cx| match &v.state {
            Load::Shown(shown) => shown.editor.read(cx).selected_text().to_string(),
            _ => String::new(),
        })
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
    let text = (0..3000).fold(String::new(), |mut text, i| {
        let _ = writeln!(text, "line {i}");
        text
    });
    let mut read = read_of(&text);
    read.truncated = true;
    let (source, _) = fake(Ok(read));
    let (view, mut visual) = preview(cx, "C:\\logs\\big.log", source);
    settle(&mut visual, |cx| {
        view.read_with(cx, |v, _| matches!(v.state, Load::Shown(_)))
    });
    let shown = view.read_with(&visual, TextPreview::shown_text).unwrap_or_default();
    // 2,000 lines, not 3,000 (the 2,001st would be "line 2000").
    assert_eq!(shown.split('\n').count(), TEXT_LINES);
    assert!(shown.ends_with("line 1999"));
    assert!(!shown.contains("line 2000"));
    assert!(has(
        &mut visual,
        "Preview shows the beginning of the file. Open it to see the rest."
    ));
    // Copy has everything that was read.
    visual.update(|window, cx| window.click("text-copy", cx));
    visual.run_until_parked();
    let copied = visual.read_from_clipboard().and_then(|item| item.text());
    assert_eq!(copied.as_deref(), Some(text.as_str()));
    assert!(view.read_with(&visual, |v, _| v.copied));
    // With the clipboard held by another program, nothing is copied, the check goes and a notice says so.
    {
        let _held = testing::held_clipboard(&mut visual, "before");
        visual.update(|window, cx| window.click("text-copy", cx));
        visual.run_until_parked();
        assert_eq!(testing::clipboard_text(&mut visual).as_deref(), Some("before"));
        assert!(!view.read_with(&visual, |v, _| v.copied), "no check");
        assert!(testing::take_down_not_copied(&mut visual));
    }
    // A short file that stopped at the byte limit says so too.
    let mut short = read_of("a\nb\n");
    short.truncated = true;
    let (source, _) = fake(Ok(short));
    let (view2, mut visual2) = preview(cx, "C:\\logs\\cut.log", source);
    settle(&mut visual2, |cx| {
        view2.read_with(cx, |v, _| matches!(v.state, Load::Shown(_)))
    });
    assert!(has(
        &mut visual2,
        "Preview shows the beginning of the file. Open it to see the rest."
    ));
}

#[gpui_kit::test]
fn arabic_text_shows_in_the_arabic_interface(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(true);
    let arabic = "# تقرير الربع الأول\nمرحبا بالعالم\n";
    let (source, _) = fake(Ok(read_of(arabic)));
    let (view, mut visual) = preview(cx, "C:\\مستندات\\ملاحظات.md", source);
    settle(&mut visual, |cx| {
        view.read_with(cx, |v, _| matches!(v.state, Load::Shown(_)))
    });
    assert!(has(&mut visual, "ملاحظات.md"));
    assert_eq!(
        view.read_with(&visual, TextPreview::shown_text).as_deref(),
        Some(arabic)
    );
    // The toolbar is named in Arabic and still there (placed at the end edge, which is the left).
    assert!(has(&mut visual, &t!("Wrap long lines")));
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn a_failed_read_a_binary_file_and_an_empty_one_each_say_what_they_are(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    // Failed: the kind's icon and why.
    let (source, _) = fake(Err(denied));
    let (view, mut visual) = preview(cx, "C:\\locked\\a.txt", source);
    settle(&mut visual, |cx| {
        view.read_with(cx, |v, _| matches!(v.state, Load::Failed(_)))
    });
    assert!(has(&mut visual, "Access is denied. (os error 5)"));
    // Empty.
    let (source, _) = fake(Ok(read_of("")));
    let (view, mut visual) = preview(cx, "C:\\empty\\a.txt", source);
    settle(&mut visual, |cx| {
        view.read_with(cx, |v, _| matches!(v.state, Load::Empty))
    });
    assert!(has(&mut visual, "This file is empty."));
    // Binary: the bytes take its place.
    let mut binary = read_of("");
    binary.binary = true;
    let (source, _) = fake(Ok(binary));
    let (view, mut visual) = preview(cx, "C:\\bin\\a.dat", source);
    settle(&mut visual, |cx| {
        view.read_with(cx, |v, _| matches!(v.state, Load::Binary(_)))
    });
    assert_eq!(
        view.read_with(&visual, |v, cx| match &v.state {
            Load::Binary(hex) => hex.read(cx).path().to_string(),
            _ => String::new(),
        }),
        "C:\\bin\\a.dat"
    );
}

#[gpui_kit::test]
fn another_encoding_reads_the_file_again_and_wrap_toggles(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut read = read_of("مرحبا");
    read.encoding = Some("windows-1256".into());
    read.guessed = true;
    let (source, asked) = fake(Ok(read));
    let (view, mut visual) = preview(cx, "C:\\old\\a.txt", source);
    settle(&mut visual, |cx| {
        view.read_with(cx, |v, _| matches!(v.state, Load::Shown(_)))
    });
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
    // Choosing one reads again, asking for it.
    let before = asked.lock().map_or(0, |a| a.len());
    visual.update(|window, cx| view.update(cx, |v, cx| v.set_encoding(Some("ISO-8859-6".into()), window, cx)));
    settle(&mut visual, |_| asked.lock().map_or(0, |a| a.len()) > before);
    assert_eq!(
        asked.lock().ok().and_then(|a| a.last().cloned()),
        Some(("C:\\old\\a.txt".to_string(), Some("ISO-8859-6".to_string())))
    );
    settle(&mut visual, |cx| {
        view.read_with(cx, |v, _| matches!(v.state, Load::Shown(_)))
    });
    // The wrap button flips, and its name with it.
    assert!(has(&mut visual, "Wrap long lines"));
    visual.update(|window, cx| window.click("text-wrap", cx));
    visual.run_until_parked();
    assert!(view.read_with(&visual, |v, _| v.wrapping()));
    assert!(has(&mut visual, "Unwrap lines (scroll horizontally)"));
}

#[gpui_kit::test]
fn the_real_core_reads_a_file_from_disk(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let dir = std::env::temp_dir().join(format!("glint-text-preview-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("the temp folder");
    let file = dir.join("ملف.txt");
    std::fs::write(&file, "سطر أول\nline two\n").expect("the temp file");
    let (mut visual, view) = {
        cx.update(testing::init);
        let path = file.to_string_lossy().into_owned();
        testing::open_window(cx, move |window, cx| {
            cx.new(|cx| TextPreview::new(&entry_of(&path), window, cx))
        })
    };
    settle(&mut visual, |cx| {
        view.read_with(cx, |v, _| matches!(v.state, Load::Shown(_)))
    });
    assert_eq!(
        view.read_with(&visual, TextPreview::shown_text).as_deref(),
        Some("سطر أول\nline two\n")
    );
    let _ = std::fs::remove_dir_all(&dir);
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

/// A conversion that answers `report` and remembers what it was asked (the files, the encoding).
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
    let (source, _) = fake(Ok(old_arabic_read()));
    let (view, mut visual) = preview(cx, "C:\\old\\a.txt", source);
    settle(&mut visual, |cx| {
        view.read_with(cx, |v, _| matches!(v.state, Load::Shown(_)))
    });
    visual.update(|window, cx| window.click("text-encoding", cx));
    visual.run_until_parked();
    assert!(has(&mut visual, "Convert to UTF-8"));
    assert!(has_heading(&view, &visual, "Read as"));

    // A UTF-8 file: the menu has the encodings only.
    let (source, _) = fake(Ok(read_of("plain")));
    let (view, mut visual) = preview(cx, "C:\\old\\b.txt", source);
    settle(&mut visual, |cx| {
        view.read_with(cx, |v, _| matches!(v.state, Load::Shown(_)))
    });
    assert!(view.read_with(&visual, |v, _| v.encoding_read().is_none()));
    visual.update(|window, cx| view.update(cx, |v, cx| v.open_encoding_menu(point(px(10.), px(10.)), window, cx)));
    visual.run_until_parked();
    assert!(has_heading(&view, &visual, "Read as"));
    assert!(!has(&mut visual, "Convert to UTF-8"));

    // A file in an archive or the Recycle Bin is read, never rewritten.
    let inside = marked("C:\\old\\bundle.zip\\a.txt", attr::IN_ARCHIVE);
    for entry in [inside, marked(RECYCLED, attr::RECYCLED)] {
        let (source, _) = fake(Ok(old_arabic_read()));
        let (view, mut visual) = preview_of(cx, entry, source);
        settle(&mut visual, |cx| {
            view.read_with(cx, |v, _| matches!(v.state, Load::Shown(_)))
        });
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
    let (source, asked) = fake(Ok(old_arabic_read()));
    let (view, mut visual) = preview(cx, r"C:\old\a.txt", source);
    settle(&mut visual, |cx| {
        view.read_with(cx, |v, _| matches!(v.state, Load::Shown(_)))
    });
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
    let before = asked.lock().map_or(0, |a| a.len());
    visual.update(|window, cx| window.click(("menu-row", index), cx));
    settle(&mut visual, |_| asked.lock().map_or(0, |a| a.len()) > before);
    assert_eq!(
        asked.lock().ok().and_then(|a| a.last().cloned()),
        Some((r"C:\old\a.txt".to_string(), Some("ISO-8859-6".to_string())))
    );
    assert!(view.read_with(&visual, |v, _| v.menu.is_none()));
}

#[gpui_kit::test]
fn converting_asks_core_for_the_file_as_read_offers_undo_and_reads_it_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (source, read_asked) = fake(Ok(old_arabic_read()));
    let (view, mut visual) = preview(cx, "C:\\old\\a.txt", source);
    let explorer = with_explorer(&mut visual);
    let convert_asked = fake_convert(&mut visual, made("C:\\old\\a.txt"));
    settle(&mut visual, |cx| {
        view.read_with(cx, |v, _| matches!(v.state, Load::Shown(_)))
    });
    let reads = read_asked.lock().map_or(0, |a| a.len());

    visual.update(|window, cx| view.update(cx, |v, cx| v.convert("windows-1256".into(), window, cx)));
    settle(&mut visual, |_| read_asked.lock().map_or(0, |a| a.len()) > reads);

    // Core was asked for that one file, read as the encoding on screen.
    assert_eq!(
        convert_asked.lock().ok().map(|a| a.clone()),
        Some(vec![("C:\\old\\a.txt".to_string(), Some("windows-1256".to_string()))])
    );
    // Ctrl+Z (and the notification's Undo) take it back.
    assert_eq!(next_undo(&visual, &explorer), Some(UndoWhat::ConvertToUtf8(1)));
    // The file is read again as detected, not as the old encoding.
    assert_eq!(
        read_asked.lock().ok().and_then(|a| a.last().cloned()),
        Some(("C:\\old\\a.txt".to_string(), None))
    );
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
