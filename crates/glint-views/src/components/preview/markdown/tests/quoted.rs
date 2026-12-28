//! A line that the list's search found in a Word document or a presentation, pressed there: where the preview goes, and
//! what it marks.

use super::trail::in_pane;
use super::*;
use crate::components::preview::tests::{Env, setup};
use crate::components::preview::{Found, FoundAt, Quoted, Spot, spot};
use crate::kit::{TextView, TextViewState};
use glint_core::doctext::Reading;
use glint_model::cut::Cut as _;
use glint_model::quote::Quote;
use glint_model::text::Segment;
use gpui_kit::ListOffset;
use std::fmt::Write as _;

/// What the documents here are read as.
const NAME: &str = "a.docx";

/// The pane on a document.
struct Shown {
    env: Env,
    view: Entity<MarkdownPreview>,
}

/// The line `before`, `words` and `after`, of which the search found the words. As many lines as `same_before` say the
/// same before it.
fn line(before: &str, words: &str, after: &str, same_before: usize) -> Quote {
    let part = |text: &str, hit| Segment {
        text: text.to_owned(),
        hit,
    };
    let parts = [part(before, false), part(words, true), part(after, false)];
    Quote::new(&parts, same_before).expect("there are words in it")
}

/// A document that is read as `text`.
fn written(text: &str) -> Reading {
    Reading {
        text: text.to_owned(),
        ..Reading::default()
    }
}

/// `count` paragraphs, each of which says which one it is.
fn paragraphs(count: usize) -> String {
    let mut text = String::new();
    for n in 1..=count {
        write!(text, "Paragraph {n} of the film.\n\n").expect("a text takes all");
    }
    text
}

impl Shown {
    fn open(cx: &mut TestAppContext, reading: Reading) -> Self {
        let mut env = setup(cx);
        testing::set_rtl(false);
        env.open_files("docs", &[(NAME, b"PK")]);
        let path = env.path(NAME);
        env.fake.documents.borrow_mut().insert(path, Ok(reading));
        env.select(NAME);
        let view = in_pane(&mut env);
        Self { env, view }
    }

    /// `quote` is pressed in the list, a line of the slide with this number if it is of a presentation.
    fn press(&mut self, slide: Option<usize>, quote: Quote) {
        let at = FoundAt::Quote(Quoted { slide, line: quote });
        let path = self.env.path(NAME);
        self.env.visual.update(|_, cx| spot(cx, Found { path, at }));
        self.env.settle();
    }

    /// The text up to the end of what the list's search found, from the beginning of its line on.
    fn found(&self) -> Option<String> {
        self.view.read_with(&self.env.visual, |v, cx| {
            let text = v.shown.text(cx);
            let place = v.shown.found()?;
            let start = text.as_str().cut(..place.start).rfind('\n').map_or(0, |end| end + 1);
            Some(text.as_str().cut(start..place.end).to_owned())
        })
    }

    /// How far below the top of the document the mark of what was gone to is, as a share of its height. None when it
    /// isn't in view.
    fn mark(&mut self) -> Option<f32> {
        let view = testing::by_id(&mut self.env.visual, "markdown-document").bounds();
        self.env.visual.update(|window, cx| {
            window.render_frame(cx);
            let found = theme::found_tone(theme::tokens(cx)).into();
            let quads = window.painted_quads();
            let quad = quads.iter().find(|quad| quad.background == found)?;
            let middle = px(quad.bounds.center().y.0 / window.scale_factor());
            Some((middle - view.top()) / view.size.height).filter(|share| (0. ..=1.).contains(share))
        })
    }

    fn scrolled_to(&self) -> ListOffset {
        self.view.read_with(&self.env.visual, |v, cx| {
            v.shown.state().read(cx).list_state().logical_scroll_top()
        })
    }
}

#[gpui_kit::test]
fn a_line_found_in_a_document_comes_to_the_middle_of_the_preview_and_is_marked(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = Shown::open(cx, written(&paragraphs(200)));
    assert_eq!((shown.found(), shown.mark()), (None, None));
    let paragraph = |n: usize| line(&format!("Paragraph {n} of the "), "film", ".", 0);
    // Down to one, and up to another.
    for n in [150, 60] {
        shown.press(None, paragraph(n));
        assert_eq!(shown.found(), Some(format!("Paragraph {n} of the film")));
        let mark = shown.mark().expect("it is in view");
        assert!((0.4..0.6).contains(&mark), "{n}: {mark}");
    }
    // One that is in view already is marked where it is.
    let before = shown.scrolled_to();
    shown.press(None, paragraph(62));
    assert_eq!(shown.found().as_deref(), Some("Paragraph 62 of the film"));
    assert_eq!(shown.scrolled_to().item_ix, before.item_ix);
    assert_eq!(shown.scrolled_to().offset_in_item, before.offset_in_item);
    // The first and the last ones can't come to the middle.
    shown.press(None, paragraph(1));
    assert!(shown.mark().is_some_and(|mark| mark < 0.2));
    shown.press(None, paragraph(200));
    assert!(shown.mark().is_some_and(|mark| mark > 0.6));
    // One that the document doesn't have any more is shown nowhere, and the mark of the last one goes.
    let before = shown.scrolled_to();
    shown.press(None, line("Another ", "film", " by then", 0));
    assert_eq!((shown.found(), shown.mark()), (None, None));
    assert_eq!(shown.scrolled_to().item_ix, before.item_ix);
}

/// A document as the kit draws it, without the preview around it.
struct Page(Entity<TextViewState>);

impl Render for Page {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(TextView::new(&self.0).scrollable(true))
    }
}

/// Its beginning would be seen for a moment otherwise.
#[gpui_kit::test]
fn a_document_that_was_not_drawn_yet_goes_to_a_line_at_once(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    cx.update(testing::init);
    // Short enough to be parsed at once.
    let text = format!("{}The film\n\n{}", "Lights\n\n".repeat(100), "Sound\n\n".repeat(100));
    let (visual, page) = testing::open_window(cx, move |_, cx| {
        let state = cx.new(|cx| TextViewState::markdown(&text, cx));
        state.update(cx, |state, cx| {
            let found = state.rendered_text().as_str().find("film").expect("it is in the text");
            let shown = state.reveal_range_in_middle(found..found + 4, cx);
            shown.expect("it is a place in the text");
            assert_eq!(state.list_state().logical_scroll_top().item_ix, 100);
        });
        cx.new(|_| Page(state))
    });
    let (view, line) = page.read_with(&visual, |page, cx| {
        let list = page.0.read(cx).list_state();
        (list.viewport_bounds(), list.bounds_for_item(100).expect("it is drawn"))
    });
    assert!(
        (line.center().y - view.center().y).abs() < px(20.),
        "{line:?} in {view:?}"
    );
}

#[gpui_kit::test]
fn a_document_that_is_opened_by_a_line_found_in_it_begins_there(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = Shown::open(cx, written("Short.\n"));
    shown.env.open_files("more", &[("b.docx", b"PK"), (NAME, b"PK")]);
    let path = shown.env.path(NAME);
    let reading = written(&paragraphs(300));
    shown.env.fake.documents.borrow_mut().insert(path.clone(), Ok(reading));
    let at = FoundAt::Quote(Quoted {
        slide: None,
        line: line("Paragraph 250 of the ", "film", ".", 0),
    });
    shown.env.select(NAME);
    shown.env.visual.update(|_, cx| spot(cx, Found { path, at }));
    shown.env.settle();
    shown.view = in_pane(&mut shown.env);
    assert_eq!(shown.found().as_deref(), Some("Paragraph 250 of the film"));
    assert!(shown.mark().is_some_and(|mark| (0.4..0.6).contains(&mark)));
}

#[gpui_kit::test]
fn of_cells_that_say_the_same_the_one_pressed_is_marked(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let table =
        "Open questions\n\n| Task | State |\n| --- | --- |\n| Script | Open |\n| Music | Done |\n| Sound | Open |\n";
    let mut shown = Shown::open(cx, written(table));
    for (same_before, row) in [(0, "Script Open"), (1, "Sound Open")] {
        shown.press(None, line("", "Open", "", same_before));
        assert_eq!(shown.found().as_deref(), Some(row));
    }
}

/// A cell sees only its own part of the view.
#[gpui_kit::test]
fn a_cell_of_a_long_table_comes_to_the_middle_too(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut table = "| Shot | Place |\n| --- | --- |\n".to_owned();
    for n in 1..=100 {
        writeln!(table, "| {n} | The film, part {n} |").expect("a text takes all");
    }
    let mut shown = Shown::open(cx, written(&table));
    // The document isn't drawn yet for the first, and is for the rest.
    for n in [70, 20, 45] {
        shown.press(None, line("The ", "film", &format!(", part {n}"), 0));
        assert_eq!(shown.found(), Some(format!("{n} The film")));
        let mark = shown.mark().expect("it is in view");
        assert!((0.4..0.6).contains(&mark), "{n}: {mark}");
    }
}

/// A presentation of three slides, two of which say the same.
fn slides() -> Reading {
    let mut reading = Reading::default();
    for (n, title) in [(1, "Costs"), (2, "Script"), (3, "Costs")] {
        if n > 1 {
            reading.text.push_str("\n\n---\n\n");
        }
        reading.slides.push(reading.text.len());
        write!(reading.text, "## {n}\\. {title}\n\n{}", paragraphs(40).trim_end()).expect("a text takes all");
    }
    reading
}

#[gpui_kit::test]
fn a_line_found_on_a_slide_is_shown_on_that_slide(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = Shown::open(cx, slides());
    let place = |shown: &Shown| shown.view.read_with(&shown.env.visual, |v, _| v.shown.found());
    shown.press(Some(1), line("", "Costs", "", 0));
    assert_eq!(shown.found().as_deref(), Some("1. Costs"));
    shown.press(Some(3), line("", "Costs", "", 0));
    assert_eq!(shown.found().as_deref(), Some("3. Costs"));
    let paragraph = || line("Paragraph 30 of the ", "film", ".", 0);
    shown.press(Some(2), paragraph());
    let second = place(&shown).expect("the second slide has it");
    shown.press(Some(3), paragraph());
    let third = place(&shown).expect("the third slide has it too");
    assert!(second.end < third.start, "{second:?}, {third:?}");
    // A line of its notes isn't shown: the slide is gone to, which is after the title, 40 paragraphs and the line
    // between the two.
    shown.press(Some(2), line("Ask ", "Nova", " first", 0));
    assert_eq!((shown.found(), shown.mark()), (None, None));
    assert_eq!(top_block(&shown.view, &mut shown.env.visual), 42);
    // Nor is a slide that there isn't.
    shown.press(Some(9), line("", "Costs", "", 0));
    assert_eq!(shown.found(), None);
}

#[gpui_kit::test]
fn the_search_in_the_document_goes_on_from_the_line_pressed(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = Shown::open(cx, written(&paragraphs(200)));
    let (view, visual) = (shown.view.clone(), &mut shown.env.visual);
    assert_eq!(find(visual, &view, look("film")), "1 of 200");
    shown.press(None, line("Paragraph 150 of the ", "film", ".", 0));
    let status = shown.view.read_with(&shown.env.visual, Previewer::find_status);
    assert_eq!(
        status.map(|status| status.text.to_string()).as_deref(),
        Some("150 of 200")
    );
    let visual = &mut shown.env.visual;
    assert_eq!(find(visual, &view, FindCommand::Next), "151 of 200");
    assert_eq!(shown.found(), None, "the match is what is gone to");
    assert!(shown.mark().is_some());
    // Words that are typed then are looked for from the line on.
    shown.press(None, line("Paragraph 99 of the ", "film", ".", 0));
    assert_eq!(find(&mut shown.env.visual, &view, look("paragraph")), "100 of 200");
    assert_eq!(find(&mut shown.env.visual, &view, look("")), "");
    assert_eq!((shown.found(), shown.mark()), (None, None));
}

#[gpui_kit::test]
fn a_line_pressed_after_a_link_led_on_brings_its_document_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = Shown::open(cx, written("The film crew\n\n[Go on](next.md)\n"));
    let next = shown.env.path("next.md");
    std::fs::write(&next, "# The next one\n").expect("the file is written");
    shown
        .env
        .fake
        .texts
        .borrow_mut()
        .insert(next, Ok(read_of("# The next one\n")));
    let name = |shown: &Shown| shown.view.read_with(&shown.env.visual, |v, _| v.shown.name.to_string());
    shown.view.update_in(&mut shown.env.visual, |v, window, cx| {
        let link = v.shown.links.action("next.md");
        v.follow(&link, window, cx);
    });
    let view = shown.view.clone();
    shown.env.until("the link has led on", |env| {
        view.read_with(&env.visual, |v, _| v.shown.name == "next.md")
    });
    shown.press(None, line("The ", "film", " crew", 0));
    assert_eq!(
        (name(&shown).as_str(), shown.found().as_deref()),
        (NAME, Some("The film"))
    );
    assert!(!shown.env.has_id("markdown-back"), "there is nothing to go back to");
    assert!(
        shown.env.visual.update(|_, cx| cx.has_global::<Spot>()),
        "Quick Look shows it too"
    );
}
