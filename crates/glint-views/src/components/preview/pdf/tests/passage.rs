//! What the list's search found on a page.

use super::*;
use crate::components::preview::{Found, FoundAt, Passage, Place, spot};

/// The PDF of three pages that `text` is written on, in the preview pane.
fn open_in_pane(cx: &mut TestAppContext, text: FakeText) -> (Entity<PdfView>, VisualTestContext) {
    cx.update(testing::init);
    let entry = file("C:\\docs", "report.pdf", 1000, 1);
    testing::set_rtl(false);
    let (visual, view) = testing::open_window(cx, move |window, cx| {
        cx.new(|cx| {
            let (engine, text) = (Arc::new(Fake::letter(3)), Arc::new(text));
            PdfView::with_engine(entry, engine, text, None, window, cx).at(Place::Pane, cx)
        })
    });
    (view, visual)
}

/// `words`, found first in line `line` of page `page`, `at` bytes into it.
fn passage(page: usize, line: u64, at: usize, words: &str) -> Passage {
    Passage {
        page,
        line,
        first: at..at + words.len(),
        words: words.into(),
    }
}

/// A press in the list on the line that has `passage` of the file at `path`.
fn press_line(visual: &mut VisualTestContext, path: &str, passage: Passage) {
    let found = Found {
        path: path.into(),
        at: FoundAt::Page(passage),
    };
    visual.update(|_, cx| spot(cx, found));
    frames(visual);
}

const REPORT: &str = "C:\\docs\\report.pdf";

/// The page, and the bytes selected on it.
fn selection(view: &Entity<PdfView>, visual: &VisualTestContext) -> Option<(usize, Range<usize>)> {
    view.read_with(visual, |view, _| {
        let Range { start, end } = view.selected()?.range();
        Some((start.page + 1, start.at..end.at))
    })
}

fn current_page(view: &Entity<PdfView>, visual: &VisualTestContext) -> Option<usize> {
    view.read_with(visual, |view, _| view.current_page())
}

#[gpui_kit::test]
fn what_the_lists_search_found_on_a_page_is_gone_to_and_selected(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (view, mut visual) = open_in_pane(cx, texts(&["one", "total 1\ntotal 2\ntotal 2", "a total"]));
    ready(&view, &mut visual);
    let list = visual.update(|window, cx| {
        let list = cx.focus_handle();
        window.focus(&list, cx);
        list
    });
    press_line(&mut visual, "C:\\docs\\other.pdf", passage(3, 1, 2, "total"));
    assert_eq!(current_page(&view, &visual), Some(1), "that is another file's");

    press_line(&mut visual, REPORT, passage(3, 1, 2, "total"));
    until(&mut visual, "it is selected", |cx| selection(&view, cx).is_some());
    assert_eq!(selection(&view, &visual), Some((3, 2..7)));
    assert_eq!(current_page(&view, &visual), Some(3));
    assert!(visual.update(|window, _| list.is_focused(window)));

    // The very line that was pressed, though the one above it has the same words.
    press_line(&mut visual, REPORT, passage(2, 3, 0, "total"));
    until(&mut visual, "the other is selected", |cx| {
        selection(&view, cx) == Some((2, 16..21))
    });
    assert_eq!(current_page(&view, &visual), Some(2));
}

#[gpui_kit::test]
fn a_pdf_opens_at_the_page_of_what_was_found_and_stays_where_it_is_scrolled_to_then(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let text = texts(&["one", "two", "a total"]);
    let held = text.held.clone();
    let holding = lock(&held);
    cx.update(|cx| {
        let at = FoundAt::Page(passage(3, 1, 2, "total"));
        spot(
            cx,
            Found {
                path: REPORT.into(),
                at,
            },
        );
    });
    let (view, mut visual) = open_in_pane(cx, text);
    until(&mut visual, "page 3 is in view", |cx| {
        current_page(&view, cx) == Some(3)
    });
    assert_eq!(selection(&view, &visual), None, "its text isn't read yet");
    focus(&view, &mut visual);
    press(&mut visual, "home");
    assert_eq!(current_page(&view, &visual), Some(1));
    drop(holding);
    until(&mut visual, "the text in view is read", |cx| {
        view.read_with(cx, |view, _| view.known_text(0).is_some())
    });
    frames(&mut visual);
    assert_eq!(current_page(&view, &visual), Some(1));
    press(&mut visual, "end");
    until(&mut visual, "it is selected", |cx| {
        selection(&view, cx) == Some((3, 2..7))
    });
    assert_eq!(current_page(&view, &visual), Some(3));
}

/// The file was written since it was searched, or the line is so long that a part of it was searched.
#[gpui_kit::test]
fn a_page_with_other_words_than_were_found_is_gone_to_with_nothing_selected(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (view, mut visual) = open_in_pane(cx, texts(&["one", "two", "a sum"]));
    ready(&view, &mut visual);
    for found in [
        passage(3, 1, 2, "total"),
        passage(3, 9, 2, "sum"),
        passage(3, 0, 2, "sum"),
        passage(3, 1, 90, "sum"),
    ] {
        press_line(&mut visual, REPORT, passage(1, 1, 0, "one"));
        until(&mut visual, "page 1 is gone to", |cx| {
            selection(&view, cx) == Some((1, 0..3))
        });
        press_line(&mut visual, REPORT, found);
        until(&mut visual, "nothing is waited for", |cx| {
            view.read_with(cx, |view, _| view.wanted.is_none())
        });
        assert_eq!(current_page(&view, &visual), Some(3));
        assert_eq!(selection(&view, &visual), None);
    }
    // A page that isn't there any more.
    for page in [0, 4] {
        press_line(&mut visual, REPORT, passage(page, 1, 0, "one"));
        assert_eq!(current_page(&view, &visual), Some(3));
    }
}
