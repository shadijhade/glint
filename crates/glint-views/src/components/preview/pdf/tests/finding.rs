//! Finding words on the pages, as the find bar asks for it.

use super::*;
use crate::components::preview::find::FindCommand;
use crate::components::preview::pdf::draw::{found_tone, match_tone};
use crate::components::preview::previewer::Previewer;
use gpui_kit::Modifiers;

/// Looking for `words`.
fn look(words: &'static str) -> FindCommand {
    FindCommand::Look(words.into())
}

/// Has the view do what the find bar asks.
fn ask(view: &Entity<PdfView>, visual: &mut VisualTestContext, command: FindCommand) {
    view.update_in(visual, |v, window, cx| v.find_with(command, window, cx));
    frames(visual);
}

/// What the find bar says.
fn said(view: &Entity<PdfView>, visual: &VisualTestContext) -> String {
    let status = view.read_with(visual, Previewer::find_status);
    status.map(|status| status.text.to_string()).unwrap_or_default()
}

/// [`ask`], and what the bar says once the search is over.
fn find(view: &Entity<PdfView>, visual: &mut VisualTestContext, command: FindCommand) -> String {
    ask(view, visual, command);
    until(visual, "the search is over", |cx| {
        view.read_with(cx, |v, cx| !v.find_status(cx).is_some_and(|status| status.searching))
    });
    frames(visual);
    said(view, visual)
}

/// The marks on the pages, from the top down: where each is, and whether it is of the match gone to.
fn marks(visual: &mut VisualTestContext) -> Vec<(Bounds<Pixels>, bool)> {
    visual.update(|window, cx| {
        window.render_frame(cx);
        let scale = window.scale_factor();
        let (others, found) = (match_tone().into(), found_tone().into());
        let mut marks: Vec<_> = window
            .painted_quads()
            .into_iter()
            .filter(|quad| quad.background == others || quad.background == found)
            .map(|quad| {
                let place = |length: f32| px(length / scale);
                let corner = point(place(quad.bounds.origin.x.0), place(quad.bounds.origin.y.0));
                let extent = size(place(quad.bounds.size.width.0), place(quad.bounds.size.height.0));
                (Bounds::new(corner, extent), quad.background == found)
            })
            .collect();
        marks.sort_by(|(a, _), (b, _)| {
            a.top()
                .partial_cmp(&b.top())
                .expect("a place")
                .then(a.left().partial_cmp(&b.left()).expect("a place"))
        });
        marks
    })
}

fn page(view: &Entity<PdfView>, visual: &VisualTestContext) -> Option<usize> {
    view.read_with(visual, |v, _| v.current_page())
}

#[gpui_kit::test]
fn matches_are_marked_on_the_pages_and_gone_through_round_the_ends(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let pages = [
        "Quarterly\nreport alpha",
        "none",
        "beta ALPHA gamma alpha",
        "تقرير ربع سنوي",
    ];
    let (view, mut visual) = open_named(cx, "report.pdf", 1000, Fake::letter(4), texts(&pages));
    ready(&view, &mut visual);
    assert_eq!(find(&view, &mut visual, look("alpha")), "1 of 3");
    assert_eq!(page(&view, &visual), Some(1), "the first is in view already");
    let on_first = marks(&mut visual);
    assert_eq!(on_first.iter().map(|(_, gone_to)| *gone_to).collect::<Vec<_>>(), [true]);
    // It is on the word: "report alpha" is one line, and five of its twelve characters are the match.
    let line = visual.update(|window, _| window.find_by_label("report alpha").bounds());
    let mark = on_first[0].0;
    assert!((mark.right() - line.right()).abs() < px(1.), "{mark:?} in {line:?}");
    assert!(
        (mark.size.width - line.size.width * (5. / 12.)).abs() < px(1.),
        "{mark:?} in {line:?}"
    );
    assert!((mark.top() - line.top()).abs() < px(1.) && (mark.bottom() - line.bottom()).abs() < px(1.));
    // The next ones are on page 3, which comes into view.
    assert_eq!(find(&view, &mut visual, FindCommand::Next), "2 of 3");
    assert_eq!(page(&view, &visual), Some(3));
    let gone_to = |visual: &mut VisualTestContext| {
        marks(visual)
            .into_iter()
            .map(|(_, gone_to)| gone_to)
            .collect::<Vec<_>>()
    };
    assert_eq!(gone_to(&mut visual), [true, false]);
    assert_eq!(find(&view, &mut visual, FindCommand::Next), "3 of 3");
    assert_eq!(gone_to(&mut visual), [false, true]);
    assert_eq!(
        find(&view, &mut visual, FindCommand::Next),
        "1 of 3",
        "round to the first"
    );
    assert_eq!(page(&view, &visual), Some(1));
    assert_eq!(
        find(&view, &mut visual, FindCommand::Previous),
        "3 of 3",
        "and back round to the last"
    );
    assert_eq!(page(&view, &visual), Some(3));
    // Words that a line's end is between are found too, with a mark on each line, and Arabic ones as Arabic.
    assert_eq!(find(&view, &mut visual, look("quarterly report")), "1 of 1");
    assert_eq!(page(&view, &visual), Some(1));
    assert_eq!(gone_to(&mut visual), [true, true]);
    assert_eq!(find(&view, &mut visual, look("ربع")), "1 of 1");
    assert_eq!(page(&view, &visual), Some(4));
    assert_eq!(find(&view, &mut visual, look("zzz")), "No matches");
    assert_eq!(marks(&mut visual).len(), 0);
    assert_eq!(
        find(&view, &mut visual, look(" ")),
        "",
        "blanks alone aren't looked for"
    );
}

/// Typing on looks again from the match gone to, and not from the first page.
#[gpui_kit::test]
fn a_search_begins_at_the_page_in_view(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let pages = ["one", "word", "two", "words", "word"];
    let (view, mut visual) = open_named(cx, "report.pdf", 1000, Fake::letter(5), texts(&pages));
    ready(&view, &mut visual);
    view.update(&mut visual, |v, cx| assert!(v.go_to_page(3, cx)));
    frames(&mut visual);
    assert_eq!(find(&view, &mut visual, look("wor")), "2 of 3");
    assert_eq!(page(&view, &visual), Some(4));
    assert_eq!(
        find(&view, &mut visual, look("word")),
        "2 of 3",
        "the same one, a letter longer"
    );
    assert_eq!(find(&view, &mut visual, look("words")), "1 of 1");
    assert_eq!(page(&view, &visual), Some(4));
    // With none from here on, the first of all is gone to.
    view.update(&mut visual, |v, cx| assert!(v.go_to_page(5, cx)));
    frames(&mut visual);
    assert_eq!(find(&view, &mut visual, look("one")), "1 of 1");
    assert_eq!(page(&view, &visual), Some(1));
}

/// Once the text in view is known, what is above the box on the same page isn't where a search begins.
#[gpui_kit::test]
fn a_search_begins_at_the_first_line_in_view(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let page = "alpha\n2\n3\n4\n5\n6\n7\n8\n9\n10\n11\n12\nalpha\n14\n15\n16\n17\n18\n19\n20";
    let (view, mut visual) = open_named(cx, "report.pdf", 1000, Fake::letter(2), texts(&[page, "alpha"]));
    ready(&view, &mut visual);
    visual.simulate_mouse_move(point(px(500.), px(20.)), None, Modifiers::none());
    until(&mut visual, "the text of page 1 is read", |cx| {
        view.read_with(cx, |v, _| v.known_text(0).is_some())
    });
    let scroll = |visual: &mut VisualTestContext, down: f32| {
        visual.update(|window, cx| window.scroll("pdf-pages", ScrollDelta::Pixels(point(px(0.), px(-down))), cx));
        frames(visual);
    };
    scroll(&mut visual, 300.);
    assert_eq!(find(&view, &mut visual, look("alpha")), "2 of 3");
    assert_eq!(view.read_with(&visual, |v, _| v.scrolled()), 300., "it is in view");
    // Past the last line of the page, a search begins on the next one.
    ask(&view, &mut visual, look(" "));
    scroll(&mut visual, 850.);
    assert_eq!(
        view.read_with(&visual, |v, _| v.layout.as_ref().map(|l| l.page_at(v.scrolled()))),
        Some(0)
    );
    assert_eq!(find(&view, &mut visual, look("alpha")), "3 of 3");
}

/// Pages that are pictures are read after the ones that have text, as that takes a while. What is found on them has its
/// place among the others.
#[gpui_kit::test]
fn the_words_on_scanned_pages_are_found_last(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut text = texts(&["", "", "alpha", ""]);
    text.pictures = vec![(1, "beta alpha"), (3, "alpha")];
    let fake = Fake::letter(4);
    let (view, mut visual) = open_named(cx, "scan.pdf", 1000, fake.clone(), text);
    ready(&view, &mut visual);
    let scanning = lock(&fake.scans);
    ask(&view, &mut visual, look("alpha"));
    until(&mut visual, "the page with text is looked through", |cx| {
        said(&view, cx) == "1 of 1 so far"
    });
    assert_eq!(
        page(&view, &visual),
        Some(3),
        "what is found is gone to while the rest is read"
    );
    drop(scanning);
    until(&mut visual, "all pages are looked through", |cx| {
        said(&view, cx) == "2 of 3"
    });
    assert_eq!(fake.scanned(), [0, 1, 3]);
    assert_eq!(page(&view, &visual), Some(3), "the one gone to stays");
    assert_eq!(find(&view, &mut visual, FindCommand::Previous), "1 of 3");
    assert_eq!(page(&view, &visual), Some(2));
    assert_eq!(marks(&mut visual).len(), 1, "on the page's picture");
    // The pages are known now: nothing is drawn for the next search.
    assert_eq!(find(&view, &mut visual, look("beta")), "1 of 1");
    assert_eq!(fake.scanned(), [0, 1, 3]);
}

#[gpui_kit::test]
fn what_the_bar_says_while_pictures_are_read_and_when_they_cannot_be(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    for no_language in [false, true] {
        let mut text = texts(&["", "words"]);
        text.no_language = no_language;
        let fake = Fake::letter(2);
        let (view, mut visual) = open_named(cx, "scan.pdf", 1000, fake.clone(), text);
        ready(&view, &mut visual);
        let scanning = lock(&fake.scans);
        ask(&view, &mut visual, look("alpha"));
        until(&mut visual, "the picture is read", |cx| {
            said(&view, cx) == "Reading page 1 of 2…"
        });
        drop(scanning);
        until(&mut visual, "the search is over", |cx| {
            view.read_with(cx, |v, cx| v.find_status(cx).is_some_and(|status| !status.searching))
        });
        let expected = if no_language {
            ocr::Error::NoLanguage.to_string()
        } else {
            "No matches".into()
        };
        assert_eq!(said(&view, &visual), expected);
        // Words on the pages that have text are found all the same.
        assert_eq!(find(&view, &mut visual, look("words")), "1 of 1");
    }
}

#[gpui_kit::test]
fn words_typed_before_the_pdf_is_open_are_looked_for_then(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut fake = Fake::letter(3);
    fake.slow = Duration::from_millis(200);
    let (view, mut visual) = open_named(cx, "report.pdf", 1000, fake, texts(&["one", "two", "alpha"]));
    assert_eq!(view.read_with(&visual, |v, _| v.state().clone()), State::Opening);
    ask(&view, &mut visual, look("alpha"));
    assert_eq!(said(&view, &visual), "Searching…");
    until(&mut visual, "they are found", |cx| said(&view, cx) == "1 of 1");
    frames(&mut visual);
    assert_eq!(page(&view, &visual), Some(3));
}

/// A match is brought into view in both directions, with some of the page before it, and not moved when it is there.
#[gpui_kit::test]
fn the_match_gone_to_is_brought_into_view(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let text =
        "alpha\n2\n3\n4\n5\n6\n7\n8\n9\n10\n11\n12\n13\n14\n15\n16\n17\n18\n19\n20\n21\n22\nbeta and then a word alpha";
    let (view, mut visual) = open_named(cx, "report.pdf", 1000, Fake::letter(1), texts(&[text]));
    ready(&view, &mut visual);
    for _ in 0..7 {
        click(&mut visual, "pdf-zoom-in");
    }
    assert_eq!(view.read_with(&visual, |v, _| v.zoom()), 4.);
    let (vw, vh) = viewport(&view, &visual);
    let area = visual.update(|window, _| window.find("pdf-pages").bounds());
    assert_eq!(find(&view, &mut visual, look("alpha")), "1 of 2");
    for said in ["2 of 2", "1 of 2"] {
        assert_eq!(find(&view, &mut visual, FindCommand::Next), said);
        let marks = marks(&mut visual);
        let (mark, _) = marks.iter().find(|(_, gone_to)| *gone_to).expect("the match is marked");
        assert!(
            mark.left() >= area.left() && mark.right() <= area.right(),
            "{said}: {mark:?} across {vw}"
        );
        assert!(
            mark.top() >= area.top() && mark.bottom() <= area.bottom(),
            "{said}: {mark:?} down {vh}"
        );
    }
    // One in view already leaves the page where it is.
    let scrolled = |view: &Entity<PdfView>, visual: &VisualTestContext| {
        view.read_with(visual, |v, _| (v.scroll.get().x, v.scrolled()))
    };
    let before = scrolled(&view, &visual);
    assert_eq!(find(&view, &mut visual, look("alph")), "1 of 2");
    assert_eq!(scrolled(&view, &visual), before);
}
