//! A document that nests without end. Each level takes some of the stack, so one that nests a few hundred deep would
//! end the app.

use super::*;

/// What is drawn of the document `text`.
fn drawn(cx: &mut TestAppContext, text: &str) -> String {
    let (view, mut visual) = open(cx, "C:\\docs\\deep.md", text);
    settle(&mut visual, |cx| view.read_with(cx, Previewer::is_ready));
    testing::frames(&mut visual);
    view.read_with(&visual, MarkdownPreview::rendered_text)
}

#[gpui_kit::test]
fn twenty_levels_are_drawn_and_the_next_stays_as_it_is_written(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    for mark in ["> ", "- ", "1. ", "<b>"] {
        let nested = |levels: usize| format!("{}x", mark.repeat(levels));
        assert_eq!(drawn(cx, &nested(20)).trim(), "x", "{mark:?}");
        assert_eq!(drawn(cx, &nested(21)).trim(), nested(1), "{mark:?}");
    }
    let emphases = |levels: usize| format!("{}x{}", "*a ".repeat(levels), " a*".repeat(levels));
    assert!(!drawn(cx, &emphases(20)).contains('*'));
    assert!(drawn(cx, &emphases(21)).contains("*a x a*"));
}

#[gpui_kit::test]
fn a_thousand_levels_are_drawn(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let around = |open: &str, close: &str| format!("{}word{}", open.repeat(1_000), close.repeat(1_000));
    let indented = (0..200)
        .flat_map(|level| ["  ".repeat(level), "- word\n".to_owned()])
        .collect();
    for text in [
        around(">", ""),
        around("> ", ""),
        around("- ", ""),
        around("+\t", ""),
        around("1) ", ""),
        around("> - 1. ", ""),
        around("[^a]: ", ""),
        indented,
        around("*a ", " a*"),
        around("**a ", " a**"),
        around("~~a ", " a~~"),
        // Tags in a line, and tags that are a block of their own.
        around("a <b>", "</b>"),
        around("a <b>b <i>", "</i></b>"),
        around("<b>", "</b>"),
        around("<div>", "</div>"),
        around("<ul><li>", "</li></ul>"),
        around("<blockquote>", "</blockquote>"),
    ] {
        let drawn = drawn(cx, &text);
        assert!(drawn.contains("word"), "{:?}: {drawn:?}", text.get(..20));
    }
}

#[gpui_kit::test]
fn only_the_words_of_html_that_nests_too_deeply_are_drawn(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let deep = "<div>".repeat(100);
    let text = format!("{deep}one <b>two</b><style>p {{ color: red }}</style> three</div>");
    assert_eq!(drawn(cx, &text).trim(), "one two three");
}

#[gpui_kit::test]
fn a_line_across_the_page_opens_nothing(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let text = format!("Above\n\n{}\n\n{}\n\nBelow", "- ".repeat(100), "*".repeat(100));
    let drawn = drawn(cx, &text);
    assert!(drawn.contains("Above") && drawn.contains("Below"), "{drawn:?}");
    assert!(!drawn.contains('-') && !drawn.contains('*'), "{drawn:?}");
}
