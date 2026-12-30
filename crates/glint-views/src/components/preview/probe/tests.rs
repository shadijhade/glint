//! Headless tests of how a file that may be text is read: what each answer shows, and that something is on screen from
//! the first frame to the last.

use super::*;
use crate::components::preview::sources::fake::{self, Asked};
use crate::components::preview::sources::{self, Ask, Sources};
use crate::t;
use crate::testing::{self, Scratch, entry_of, has, read_of};
use glint_core::doctext::{self, Reading};
use glint_model::entries::attr;
use glint_model::i18n::{Language, speaking};
use glint_model::paths::into_text;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{TestAppContext, VisualTestContext};
use std::fmt::Write as _;
use std::rc::Rc;
use std::time::Duration;

/// A Markdown document longer than the view parses at once.
fn long_document() -> String {
    (0..400).fold("# Title\n".to_string(), |mut text, i| {
        let _ = writeln!(text, "\nParagraph {i} of a *long* document.");
        text
    })
}

/// Opens `entry` to be shown as `kind` in a window of its own, with every text read as `read`, once the returned sender
/// is closed.
fn open(
    cx: &mut TestAppContext,
    entry: FileEntry,
    kind: As,
    read: Result<TextRead, fn() -> Unread>,
) -> (Entity<TextProbe>, VisualTestContext, Asked, async_channel::Sender<()>) {
    cx.update(testing::init);
    let asked = cx.update(|cx| fake::texts(cx, move || read.clone().map_err(|failure| failure())));
    let release = cx.update(fake::hold_texts);
    let (visual, view) = testing::open_window(cx, move |window, cx| {
        cx.new(|cx| TextProbe::new(&entry, kind, None, window, cx))
    });
    (view, visual, asked, release)
}

/// [`open`], read already.
fn opened(
    cx: &mut TestAppContext,
    path: &str,
    kind: As,
    read: Result<TextRead, fn() -> Unread>,
) -> (Entity<TextProbe>, VisualTestContext) {
    let (view, mut visual, _, release) = open(cx, entry_of(path), kind, read);
    release.close();
    testing::settle(&mut visual, "the file is read", |cx| {
        view.read_with(cx, Previewer::is_ready)
    });
    (view, visual)
}

/// The view the file is shown in, if it is a `V`.
fn shown_as<V: 'static + Render>(view: &Entity<TextProbe>, visual: &VisualTestContext) -> Option<Entity<V>> {
    let shown = view.read_with(visual, |v, _| v.previewer().map(AnyPreviewer::view))?;
    shown.downcast().ok()
}

/// The error a read of a file this account may not open gives.
fn denied() -> Unread {
    Unread::Read(std::io::Error::from_raw_os_error(5).into())
}

/// The picture of the kind and the words of the loading card, in one look at the window: its role and its name.
fn waiting(visual: &mut VisualTestContext) -> Option<(Option<Role>, String)> {
    visual.update(|window, cx| {
        window.render_frame(cx);
        window
            .try_find("preview-waiting")
            .map(|card| (card.role(), card.label().unwrap_or_default().to_string()))
    })
}

/// Whether the spinner is on screen: it alone turns, so it alone asks for frames.
fn spins(view: &Entity<TextProbe>, visual: &VisualTestContext) -> bool {
    view.read_with(visual, |v, cx| v.waiting.read(cx).is_late())
}

/// Tells the probe that its file was written since. Returns whether it can show it in place.
fn written(view: &Entity<TextProbe>, visual: &mut VisualTestContext) -> bool {
    let mut entry = view.read_with(visual, |v, _| v.entry.clone());
    entry.modified += 1000;
    let renews = view.update_in(visual, |v, window, cx| v.renew(&entry, window, cx));
    visual.run_until_parked();
    renews
}

/// Opens a file that holds text and writes it anew, after which a read of it gives `answer`: it is shown as that,
/// which `is_shown` tells, once it is known.
fn becomes(cx: &mut TestAppContext, kind: As, answer: fn() -> Result<TextRead, Unread>, is_shown: fn(&Probed) -> bool) {
    let (view, mut visual) = opened(cx, "C:\\docs\\a.md", kind, Ok(read_of("one two\n")));
    view.update_in(&mut visual, |v, window, cx| {
        v.find_with(FindCommand::Look("two".into()), window, cx);
    });
    visual.update(|_, cx| fake::texts(cx, answer));
    let release = visual.update(|_, cx| fake::hold_texts(cx));
    assert!(written(&view, &mut visual));
    assert!(
        view.read_with(&visual, |v, _| matches!(v.state, Probed::Text(_))),
        "the text stays until something else is known"
    );
    release.close();
    testing::settle(&mut visual, "the file is read", |cx| {
        view.read_with(cx, |v, _| is_shown(&v.state))
    });
    // The words looked for are kept for what comes next.
    assert_eq!(view.read_with(&visual, |v, _| v.words.clone()), "two");
    assert!(!written(&view, &mut visual), "and what isn't text is made anew");
}

#[gpui_kit::test]
fn a_text_written_since_that_is_none_any_more_is_shown_as_what_it_is(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let bytes = || {
        Ok(TextRead {
            binary: true,
            ..read_of("")
        })
    };
    for kind in [As::Text, As::Markdown] {
        becomes(cx, kind, bytes, |state| matches!(state, Probed::Binary(_)));
        becomes(cx, kind, || Ok(read_of(" \n")), |state| matches!(state, Probed::Empty));
        becomes(cx, kind, || Err(denied()), |state| matches!(state, Probed::Failed(_)));
    }
}

/// A short recording has a name of TypeScript's, and what is in it tells.
#[gpui_kit::test]
fn a_file_of_typescripts_name_that_is_not_text_is_a_video(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let bytes = || TextRead {
        binary: true,
        ..read_of("")
    };
    for name in ["show.ts", "00001.MTS"] {
        let (view, visual) = opened(cx, &format!("C:\\videos\\{name}"), As::Text, Ok(bytes()));
        assert!(shown_as::<PlayerView>(&view, &visual).is_some(), "{name}");
    }
    let (view, visual) = opened(cx, "C:\\videos\\show.js", As::Text, Ok(bytes()));
    assert!(shown_as::<HexPreview>(&view, &visual).is_some());
    let (view, visual) = opened(cx, "C:\\src\\main.ts", As::Text, Ok(read_of("let a = 1;")));
    assert!(shown_as::<TextPreview>(&view, &visual).is_some());
}

#[gpui_kit::test]
fn the_name_and_the_kind_are_up_at_once_and_a_spinner_after_a_moment(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    for (kind, path) in [(As::Text, "C:\\src\\main.rs"), (As::Markdown, "C:\\docs\\README.md")] {
        let entry = entry_of(path);
        let name = entry.name.clone();
        let (view, mut visual, asked, release) = open(cx, entry, kind, Ok(read_of(&long_document())));
        // The first frame: the read is under way, and the UI thread didn't wait for it.
        let card = Some((Some(Role::Status), format!("Loading {name}")));
        assert_eq!(waiting(&mut visual), card);
        assert!(!spins(&view, &visual), "no spinner for what takes no time");
        assert!(!view.read_with(&visual, Previewer::is_ready));
        visual.executor().advance_clock(Duration::from_millis(290));
        visual.run_until_parked();
        assert!(!spins(&view, &visual));
        visual.executor().advance_clock(Duration::from_millis(20));
        visual.run_until_parked();
        assert!(spins(&view, &visual), "a read that takes a while says so");
        assert_eq!(waiting(&mut visual), card);
        // Frame by frame from here, the file is either on screen or still being waited for.
        release.close();
        let mut shown = false;
        for frame in 0..60 {
            visual.executor().advance_clock(Duration::from_millis(16));
            visual.run_until_parked();
            let ready = view.read_with(&visual, Previewer::is_ready);
            assert_eq!(waiting(&mut visual).is_none(), ready, "frame {frame} of {name}");
            assert!(ready || !shown, "what is shown stays");
            shown |= ready;
            if ready {
                assert!(has(&mut visual, &name), "frame {frame}: the file itself");
            }
        }
        assert!(shown);
        assert_eq!(asked.borrow().len(), 1, "the file is read once");
    }
}

#[gpui_kit::test]
fn a_long_document_keeps_the_loading_card_until_it_is_parsed(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (view, mut visual, _, release) = open(
        cx,
        entry_of("C:\\docs\\README.md"),
        As::Markdown,
        Ok(read_of(&long_document())),
    );
    release.close();
    // One step of the app at a time: the document is there before it is parsed, and the card stays up for it.
    let mut unparsed = 0;
    while !view.read_with(&visual, Previewer::is_ready) {
        if view.read_with(&visual, |v, _| matches!(v.state, Probed::Text(_))) {
            unparsed += 1;
            assert!(waiting(&mut visual).is_some());
        }
        assert!(visual.executor().tick(), "there is work left until it is parsed");
    }
    assert!(unparsed > 0, "the parsing takes a step of its own");
    assert!(waiting(&mut visual).is_none());
    assert!(has(&mut visual, "README.md"));
}

#[gpui_kit::test]
fn words_looked_for_while_a_file_is_read_are_found_once_it_is_there(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let read = Ok(read_of("one two\nONE three\n"));
    let (view, mut visual, _, release) = open(cx, entry_of("C:\\docs\\a.txt"), As::Text, read);
    view.update_in(&mut visual, |v, window, cx| {
        assert!(matches!(v.searched(cx), Some(Searched::ByBar)));
        v.find_with(FindCommand::Look("one".into()), window, cx);
        v.find_with(FindCommand::Next, window, cx);
        assert!(v.find_status(cx).is_none(), "nothing is said before there is a text");
    });
    release.close();
    testing::settle(&mut visual, "the file is read", |cx| {
        view.read_with(cx, Previewer::is_ready)
    });
    let status = view.read_with(&visual, Previewer::find_status);
    assert_eq!(status.expect("the words are looked for").text, "1 of 2");
}

#[gpui_kit::test]
fn the_start_of_the_file_says_what_is_shown(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    // Text and Markdown go to their own views.
    let (view, visual) = opened(cx, "C:\\src\\main.rs", As::Text, Ok(read_of("fn main() {}")));
    assert!(shown_as::<TextPreview>(&view, &visual).is_some());
    let (view, visual) = opened(cx, "C:\\docs\\README.md", As::Markdown, Ok(read_of("# Title")));
    assert!(shown_as::<MarkdownPreview>(&view, &visual).is_some());
    for (kind, path) in [(As::Text, "C:\\src\\a.txt"), (As::Markdown, "C:\\docs\\a.md")] {
        // Nothing, or blanks alone.
        for empty in ["", "  \n\n"] {
            let (_view, mut visual) = opened(cx, path, kind, Ok(read_of(empty)));
            assert!(has(&mut visual, "This file is empty."), "{empty:?}");
        }
        // Couldn't be read: why, and another try that reads it.
        let (view, mut visual) = opened(cx, path, kind, Err(denied));
        assert!(has(
            &mut visual,
            "Can't show this file · You don't have permission to read this file."
        ));
        visual.update(|_, cx| fake::texts(cx, || Ok(read_of("words"))));
        visual.update(|window, cx| window.click("preview-try-again", cx));
        testing::settle(&mut visual, "the file is read", |cx| {
            view.read_with(cx, |probe, _| matches!(probe.state(), Probed::Text(_)))
        });
        // Not text: its bytes, as nothing was said of Windows' previewers.
        let bytes = TextRead {
            binary: true,
            ..read_of("")
        };
        let (view, visual) = opened(cx, path, kind, Ok(bytes));
        let hex = shown_as::<HexPreview>(&view, &visual).expect("the bytes are shown");
        hex.read_with(&visual, |hex, _| assert_eq!(hex.entry().path.as_os_str(), path));
    }
}

/// Opens a document of `size` bytes that reads as `read`, once it is read.
fn opened_document(
    cx: &mut TestAppContext,
    size: u64,
    read: fn() -> Result<Reading, Unread>,
) -> (Entity<TextProbe>, VisualTestContext) {
    cx.update(testing::init);
    cx.update(|cx| {
        let document: Ask<Result<Reading, Unread>> = Rc::new(move |_| Box::pin(async move { read() }));
        let sources = sources::sources(cx);
        sources::init_with(cx, Sources { document, ..sources });
    });
    let mut entry = entry_of("C:\\docs\\letter.docx");
    entry.size = size;
    let (mut visual, view) = testing::open_window(cx, move |window, cx| {
        cx.new(|cx| TextProbe::new(&entry, As::Document, None, window, cx))
    });
    testing::settle(&mut visual, "the document is read", |cx| {
        view.read_with(cx, Previewer::is_ready)
    });
    (view, visual)
}

#[gpui_kit::test]
fn what_is_read_of_a_document_is_shown_as_one(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let written = || {
        Ok(Reading {
            text: "# A letter\n\nDear **all**".to_owned(),
            more: true,
            ..Reading::default()
        })
    };
    let (view, mut visual) = opened_document(cx, 10, written);
    let document = shown_as::<MarkdownPreview>(&view, &visual).expect("it is drawn as a document");
    let drawn = document.read_with(&visual, MarkdownPreview::rendered_text);
    assert!(drawn.contains("A letter") && drawn.contains("Dear all"), "{drawn}");
    assert!(has(
        &mut visual,
        "Preview shows the beginning of the file. Open it to see the rest."
    ));
    // A file without a byte, as Office's New menu makes them, and a page with nothing on it.
    for (size, words) in [(0, "This file is empty."), (9000, "There is no text or picture in it.")] {
        let (_view, mut visual) = opened_document(cx, size, || Ok(Reading::default()));
        assert!(has(&mut visual, words), "{words}");
        assert!(!testing::has_id(&mut visual, "preview-trouble"), "nothing went wrong");
    }
    let (_view, mut visual) = opened_document(cx, 10, || Err(doctext::Error::Locked.into()));
    assert!(has(
        &mut visual,
        "Can't show this file · The document is locked with a password, or in an older format of Office."
    ));
}

/// What can be told without a look into a document is told here. The process that looks into one is this program
/// started again, which a test is not.
#[gpui_kit::test]
fn the_real_core_says_that_a_document_is_locked(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let dir = Scratch::new("document-preview");
    let file = dir.join("رسالة.docx");
    std::fs::write(&file, [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1, 0, 0]).expect("the temp file");
    cx.update(testing::init);
    let entry = entry_of(&into_text(&file));
    let (mut visual, view) = testing::open_window(cx, move |window, cx| {
        cx.new(|cx| TextProbe::new(&entry, As::Document, None, window, cx))
    });
    testing::settle(&mut visual, "the document is refused", |cx| {
        view.read_with(cx, Previewer::is_ready)
    });
    assert!(has(
        &mut visual,
        "Can't show this file · The document is locked with a password, or in an older format of Office."
    ));
}

#[gpui_kit::test]
fn blanks_at_the_start_of_a_long_file_are_not_an_empty_file(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut read = read_of("\n\n\n");
    read.truncated = true;
    let (_view, mut visual) = opened(cx, "C:\\logs\\a.log", As::Text, Ok(read));
    assert!(!has(&mut visual, "This file is empty."));
    assert!(has(&mut visual, "Show more"));
}

#[gpui_kit::test]
fn a_file_in_an_archive_takes_the_password_where_the_reason_is(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let locked: fn() -> Unread = || Unread::Read(glint_core::archive::Failure::Encrypted.into());
    for (attrs, asks) in [(attr::IN_ARCHIVE, true), (0, false)] {
        let mut entry = entry_of("C:\\files\\a.zip\\notes.txt");
        entry.attrs = attrs;
        let (view, mut visual, _, release) = open(cx, entry, As::Text, Err(locked));
        release.close();
        testing::settle(&mut visual, "the file is read", |cx| {
            view.read_with(cx, Previewer::is_ready)
        });
        assert_eq!(has(&mut visual, "Password"), asks);
    }
}

#[gpui_kit::test]
fn the_loading_card_speaks_the_interfaces_language(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (_view, mut visual, _, _release) =
        open(cx, entry_of("C:\\docs\\تقرير.md"), As::Markdown, Ok(read_of("# عنوان")));
    speaking(Language::Pseudo, || {
        visual.update(|window, _| window.refresh());
        let name = waiting(&mut visual).map(|(_, name)| name);
        assert_eq!(name, Some(t!("Loading {name}", name = "تقرير.md").to_string()));
    });
}

#[gpui_kit::test]
fn the_real_core_reads_a_file_from_disk(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let dir = Scratch::new("text-preview");
    let file = dir.join("ملف.txt");
    std::fs::write(&file, "سطر أول\r\nline two\r\n").expect("the temp file");
    cx.update(testing::init);
    let entry = entry_of(&into_text(&file));
    let (mut visual, view) = testing::open_window(cx, move |window, cx| {
        cx.new(|cx| TextProbe::new(&entry, As::Text, None, window, cx))
    });
    testing::settle(&mut visual, "the file is read", |cx| {
        view.read_with(cx, Previewer::is_ready)
    });
    let text = shown_as::<TextPreview>(&view, &visual).expect("it is text");
    assert_eq!(
        text.read_with(&visual, TextPreview::shown_text).as_ref(),
        "سطر أول\nline two\n"
    );
}
