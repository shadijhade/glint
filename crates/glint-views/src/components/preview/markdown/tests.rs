mod alignment;
mod blocks;
mod direction;
mod nesting;
mod quoted;
mod references;
mod spoken;
mod trail;
mod words;

use super::*;
use crate::components::menus::Node;
use crate::testing::{self, entry_of, has, read_of};
use crate::theme;
use glint_model::i18n::{Language, speaking};
use gpui_kit::test::{TestQueryExt as _, TestWindowExt};
use gpui_kit::{TestAppContext, VisualTestContext};

/// The document `text`, the whole of the file at `path`, in a window of its own.
fn open(cx: &mut TestAppContext, path: &str, text: &str) -> (Entity<MarkdownPreview>, VisualTestContext) {
    open_read(cx, path, read_of(text))
}

/// [`open`] for a file that starts with `read`.
fn open_read(cx: &mut TestAppContext, path: &str, read: TextRead) -> (Entity<MarkdownPreview>, VisualTestContext) {
    cx.update(testing::init);
    let entry = entry_of(path);
    let (visual, view) = testing::open_window(cx, move |_, cx| {
        cx.new(|cx| MarkdownPreview::new(&entry, &Document::of(read), cx))
    });
    (view, visual)
}

fn settle(cx: &mut VisualTestContext, done: impl FnMut(&mut VisualTestContext) -> bool) {
    testing::settle(cx, "the Markdown", done);
}

#[gpui_kit::test]
fn the_document_renders_and_is_named_for_the_file(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (view, mut visual) = open(
        cx,
        "C:\\docs\\README.md",
        "# Title\n\nSome **bold** text and a [link](https://example.com).\n\n```rust\nfn main() {}\n```\n\n```mermaid\ngraph TD;\n```\n",
    );
    settle(&mut visual, |cx| view.read_with(cx, Previewer::is_ready));
    assert!(has(&mut visual, "README.md"));
    // The text the view draws is the document without its marks.
    let drawn = view.read_with(&visual, MarkdownPreview::rendered_text);
    assert!(
        drawn.contains("Title") && drawn.contains("Some bold text and a link."),
        "{drawn}"
    );
    // Code is drawn as code, the Mermaid diagram too.
    assert!(drawn.contains("fn main() {}") && drawn.contains("graph TD;"), "{drawn}");
    assert!(!drawn.contains("**") && !drawn.contains("```"), "no marks: {drawn}");
    // A page down on a short document goes nowhere harmful.
    visual.update(|_, cx| {
        view.update(cx, |v, cx| {
            v.page(Page::Down, cx);
        });
    });
    assert!(!has(
        &mut visual,
        "Preview shows the beginning of the file. Open it to see the rest."
    ));
}

#[gpui_kit::test]
fn arabic_markdown_renders_in_the_arabic_interface(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (view, mut visual) = open(
        cx,
        "C:\\مستندات\\تقرير.md",
        "# تقرير الربع الأول\n\nمرحبا **بالعالم** و [رابط](#تقرير-الربع-الأول).\n",
    );
    // After `open`: starting the app's services puts the language back to English.
    testing::set_rtl(true);
    view.update(&mut visual, |_, cx| cx.notify());
    settle(&mut visual, |cx| view.read_with(cx, Previewer::is_ready));
    assert!(has(&mut visual, "تقرير.md"));
    let anchors = view.read_with(&visual, |v, _| {
        let headings = v.shown.links.headings.iter();
        headings.map(|heading| heading.slug.clone()).collect::<Vec<_>>()
    });
    assert_eq!(anchors, ["تقرير-الربع-الأول"]);
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn a_document_that_goes_on_past_what_was_read_says_so(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut cut = read_of("# Long\n");
    cut.truncated = true;
    let (_view, mut visual) = open_read(cx, "C:\\docs\\long.md", cut);
    assert!(has(
        &mut visual,
        "Preview shows the beginning of the file. Open it to see the rest."
    ));
}

/// A document of `count` lines, each a word that says which line it is.
fn short_lines(count: usize) -> String {
    let mut text = String::new();
    for line in 1..=count {
        text.push('w');
        text.push_str(&line.to_string());
        text.push('\n');
    }
    text
}

/// Bug: a file of short lines was drawn as far as it is read, 256 KB of it. 33,000 lines of small lists took 340 MB,
/// most of which the process kept once the preview was gone, and 8,700 small tables 17 seconds of a processor.
#[gpui_kit::test]
fn a_document_of_many_short_lines_is_drawn_up_to_a_number_of_them(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let most = document::MOST_LINES;
    let (view, mut visual) = open(cx, "C:\\docs\\lines.md", &short_lines(most + 5));
    settle(&mut visual, |cx| view.read_with(cx, Previewer::is_ready));
    let drawn = view.read_with(&visual, MarkdownPreview::rendered_text);
    assert!(drawn.contains(&format!("w{most}")), "its line {most} is drawn");
    assert!(!drawn.contains(&format!("w{}", most + 1)), "and not the next");
    assert!(has(
        &mut visual,
        "Preview shows the beginning of the file. Open it to see the rest."
    ));
}

#[gpui_kit::test]
fn a_document_of_as_many_lines_as_are_drawn_is_whole(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (_view, mut visual) = open(cx, "C:\\docs\\fits.md", &short_lines(document::MOST_LINES));
    assert!(!has(
        &mut visual,
        "Preview shows the beginning of the file. Open it to see the rest."
    ));
}

/// Has the document do what the find bar asks, and gives what there is to say of it.
fn find(visual: &mut VisualTestContext, view: &Entity<MarkdownPreview>, command: FindCommand) -> String {
    view.update_in(visual, |v, window, cx| v.find_with(command, window, cx));
    visual.run_until_parked();
    let status = view.read_with(visual, Previewer::find_status);
    status.map(|status| status.text.to_string()).unwrap_or_default()
}

/// Looking for `words`.
fn look(words: &'static str) -> FindCommand {
    FindCommand::Look(words.into())
}

/// The marks painted, from the top down: those of the matches, and over them that of the one gone to, which is true.
fn marks(visual: &mut VisualTestContext) -> Vec<bool> {
    visual.update(|window, cx| {
        window.render_frame(cx);
        let t = theme::tokens(cx);
        let (others, found) = (theme::match_tone(t).into(), theme::found_tone(t).into());
        let mut quads = window.painted_quads();
        quads.retain(|quad| quad.background == others || quad.background == found);
        quads.sort_by(|a, b| a.bounds.top().0.total_cmp(&b.bounds.top().0));
        quads.iter().map(|quad| quad.background == found).collect()
    })
}

#[gpui_kit::test]
fn words_are_found_as_the_document_shows_them(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let text = "# A **bold** title\n\nSome BO*ld* [bold](other.md) text\n\n- one\n- `bold`\n";
    let (view, mut visual) = open(cx, "C:\\docs\\a.md", text);
    settle(&mut visual, |cx| view.read_with(cx, Previewer::is_ready));
    assert_eq!(find(&mut visual, &view, look("bold")), "1 of 4");
    assert_eq!(
        find(&mut visual, &view, look("other.md")),
        "No matches",
        "where a link goes isn't shown"
    );
    assert_eq!(find(&mut visual, &view, look("bold t")), "1 of 2");
    assert_eq!(find(&mut visual, &view, FindCommand::Next), "2 of 2");
    assert_eq!(
        marks(&mut visual),
        [false, false, true],
        "the second one is marked over"
    );
    assert_eq!(find(&mut visual, &view, look("")), "");
    assert!(marks(&mut visual).is_empty(), "no mark is left");
}

#[gpui_kit::test]
fn words_handed_over_to_a_long_document_are_gone_to_once_it_is_read(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    cx.update(testing::init);
    let text = format!("{}needle\n", "A paragraph.\n\n".repeat(400));
    let (mut visual, view) = testing::open_window(cx, move |window, cx| {
        cx.new(|cx| {
            let entry = entry_of("C:\\docs\\long.md");
            let mut view = MarkdownPreview::new(&entry, &Document::of(read_of(&text)), cx);
            view.find_with(look("needle"), window, cx);
            assert!(!view.is_ready(cx) && view.find_status(cx).is_none());
            view
        })
    });
    settle(&mut visual, |cx| view.read_with(cx, Previewer::is_ready));
    let status = view.read_with(&visual, Previewer::find_status);
    assert_eq!(status.map(|status| status.text.to_string()).as_deref(), Some("1 of 1"));
    settle(&mut visual, |cx| marks(cx) == [false, true]);
}

#[gpui_kit::test]
fn dot_and_math_blocks_stay_the_text_they_are(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let text = "Area $x^2 + y^2$ here.\n\n$$\n\\sum_{i=1}^{n} i\n$$\n\n```math\n\\frac{a}{b}\n```\n\n```dot\ndigraph G { a -> b; }\n```\n";
    let (view, mut visual) = open(cx, "C:\\docs\\README.md", text);
    settle(&mut visual, |cx| view.read_with(cx, Previewer::is_ready));
    let drawn = view.read_with(&visual, MarkdownPreview::rendered_text);
    assert!(drawn.contains("digraph G"), "{drawn}");
    assert!(drawn.contains("x^2 + y^2"), "{drawn}");
    assert!(drawn.contains("\\sum_{i=1}^{n} i"), "{drawn}");
    assert!(drawn.contains("\\frac{a}{b}"), "{drawn}");
    // None of it was made into a picture.
    let pictures = visual.update(|window, cx| {
        window.render_frame(cx);
        window
            .elements()
            .into_iter()
            .filter(|e| e.role() == Some(Role::Image))
            .count()
    });
    assert_eq!(pictures, 0);
}

/// The words and the depth of each row of the document's outline.
fn outline_of(view: &Entity<MarkdownPreview>, visual: &VisualTestContext) -> Vec<(String, Option<usize>)> {
    view.read_with(visual, |v, cx| {
        let rows = v.shown.outline(cx).into_iter();
        rows.map(|row| match row {
            Node::Item(row) => (row.label.to_string(), row.level),
            other => panic!("only headings are in an outline: {other:?}"),
        })
        .collect()
    })
}

/// The block of the document at the top of the view.
fn top_block(view: &Entity<MarkdownPreview>, visual: &mut VisualTestContext) -> usize {
    for _ in 0..3 {
        visual.update(TestWindowExt::render_frame);
        visual.run_until_parked();
    }
    view.read_with(visual, |v, cx| {
        v.shown.state().read(cx).list_state().logical_scroll_top().item_ix
    })
}

/// A title and 40 sections of a heading and a paragraph.
fn sections() -> String {
    let section = |i| format!("\n## Section {i}\n\nWhat there is to say of it.\n");
    let title = "# Guide\n".to_owned();
    std::iter::once(title).chain((1..=40).map(section)).collect()
}

#[gpui_kit::test]
fn the_outline_has_the_headings_as_the_document_shows_them(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let text = "# The *whole* [guide](x.md)\n\n### 1\\. Too &amp; deep\n\n## Use `fd`\n\n#### Why\n\n# ![Shots](a.png)\n\n## عنوان\n";
    let (view, mut visual) = open(cx, "C:\\docs\\README.md", text);
    settle(&mut visual, |cx| view.read_with(cx, Previewer::is_ready));
    let rows = [
        ("The whole guide", 0),
        ("1. Too & deep", 1),
        ("Use fd", 1),
        ("Why", 2),
        ("Shots", 0),
        ("عنوان", 1),
    ];
    assert_eq!(
        outline_of(&view, &visual),
        rows.map(|(title, depth)| (title.to_owned(), Some(depth)))
    );
}

#[gpui_kit::test]
fn a_heading_chosen_in_the_outline_is_scrolled_to_the_top(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (view, mut visual) = open(cx, "C:\\docs\\README.md", &sections());
    settle(&mut visual, |cx| view.read_with(cx, Previewer::is_ready));
    let button = testing::by_id(&mut visual, "markdown-outline");
    assert_eq!((button.label(), button.expanded()), (Some("Outline"), Some(false)));
    // Section `i` is the document's block 2i - 1: the title is before them, and each is two blocks.
    let mut choose = |section: &str| {
        testing::click(&mut visual, "markdown-outline");
        assert_eq!(testing::by_id(&mut visual, "markdown-outline").expanded(), Some(true));
        // Typing finds a heading, as it finds a row of any menu.
        for digit in section.split_inclusive(|_: char| true) {
            visual.update(|window, cx| window.input(digit, cx));
        }
        testing::press(&mut visual, "enter");
        assert!(view.read_with(&visual, |v, _| v.menu.is_none()));
        top_block(&view, &mut visual)
    };
    assert_eq!(choose("20"), 39);
    assert_eq!(choose("5"), 9, "from below");
    // There is no more under the last ones to fill the view with.
    let last = choose("40");
    assert!((39..79).contains(&last), "{last}");
    // A link to a heading leads to the same place.
    view.update_in(&mut visual, |v, window, cx| {
        let section = v.shown.links.action("#section-7");
        v.follow(&section, window, cx);
    });
    assert_eq!(top_block(&view, &mut visual), 13);
}

#[gpui_kit::test]
fn the_outline_is_offered_where_there_are_headings_to_go_to(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (_, mut visual) = open(cx, "C:\\docs\\a.md", "# Only a title\n\nText\n");
    assert!(!testing::has_id(&mut visual, "markdown-outline"));
    let (_, mut visual) = open(cx, "C:\\docs\\b.md", "# One\n\n# Two\n");
    assert!(testing::by_id(&mut visual, "markdown-outline").bounds().left() > px(900.));
    speaking(Language::Pseudo, || {
        visual.update(|window, _| window.refresh());
        assert!(has(&mut visual, &t!("Outline")));
    });
}
