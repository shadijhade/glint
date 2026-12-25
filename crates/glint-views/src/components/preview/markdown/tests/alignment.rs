//! Where a document's HTML sets its text and its pictures: `align` and `<center>`, as GitHub shows them.

use super::direction::{self, ARABIC_WORDS, SLACK, area, ends_at_right, starts_at_left, underlined};
use super::*;
use crate::components::preview::tests::bmp;
use crate::testing::Scratch;
use glint_model::paths::into_text;
use gpui_kit::{Bounds, Modifiers, MouseButton, Pixels, Point, point, px};

/// The document `text` on screen with all of it selected, which marks its text. No highlight does that for HTML, whose
/// text has no place in the file.
fn show(cx: &mut TestAppContext, text: &str, rtl: bool) -> (Entity<MarkdownPreview>, VisualTestContext) {
    let (view, mut visual) = direction::show(cx, text, rtl);
    select_all(&view, &mut visual);
    (view, visual)
}

fn select_all(view: &Entity<MarkdownPreview>, visual: &mut VisualTestContext) {
    view.update(visual, |view, cx| view.shown.select_all(cx));
    testing::frames(visual);
}

/// The marks of what is selected, in the order they are painted in.
fn marked(visual: &mut VisualTestContext) -> Vec<Bounds<Pixels>> {
    let color = visual.update(|_, cx| base::Theme::global(cx).tokens.colors.selection);
    direction::painted_in(visual, color)
}

/// The rows of what is selected, from the top down.
fn rows(visual: &mut VisualTestContext) -> Vec<Bounds<Pixels>> {
    direction::joined(marked(visual))
}

/// Where `row` is in `area`: at its left `<`, in its middle `|` or at its right `>`.
fn side(row: Bounds<Pixels>, area: Bounds<Pixels>) -> char {
    if (row.center().x - area.center().x).abs() <= px(SLACK) {
        '|'
    } else if starts_at_left(row, area) {
        '<'
    } else if ends_at_right(row, area) {
        '>'
    } else {
        '?'
    }
}

/// The [`side`] of each row on screen, from the top down.
fn sides(visual: &mut VisualTestContext) -> String {
    let area = area(visual);
    rows(visual).into_iter().map(|row| side(row, area)).collect()
}

/// The [`sides`] of the document `text` in an English window.
fn sides_of(cx: &mut TestAppContext, text: &str) -> String {
    let (_view, mut visual) = show(cx, text, false);
    sides(&mut visual)
}

/// The document `text`, with pictures of 200 x 100 (`logo.bmp`) and 90 x 20 (`badge.bmp`) beside it that have been read.
pub(super) fn show_with_pictures(
    cx: &mut TestAppContext,
    text: &str,
) -> (Scratch, Entity<MarkdownPreview>, VisualTestContext) {
    let dir = Scratch::new("alignment");
    std::fs::write(dir.join("logo.bmp"), bmp(200, 100, [0, 0, 255])).expect("the picture is written");
    std::fs::write(dir.join("badge.bmp"), bmp(90, 20, [0, 128, 0])).expect("the picture is written");
    let (view, mut visual) = open(cx, &into_text(dir.join("README.md")), text);
    settle(&mut visual, |cx| view.read_with(cx, Previewer::is_ready));
    testing::until(&mut visual, "the pictures are read", testing::frames, |visual| {
        let pictures = pictures(visual);
        !pictures.is_empty() && pictures.iter().all(|(_, _, at)| at.size.width > px(1.))
    });
    (dir, view, visual)
}

/// The pictures on screen as they are told of: what each is, its words, and its place.
pub(super) fn pictures(visual: &mut VisualTestContext) -> Vec<(Role, String, Bounds<Pixels>)> {
    visual.update(|window, cx| {
        window.render_frame(cx);
        let elements = window.elements().into_iter();
        let told = elements.filter_map(|e| Some((e.role()?, e.label()?.to_owned(), e.bounds())));
        told.filter(|(role, ..)| matches!(role, Role::Image | Role::Link))
            .collect()
    })
}

/// The place of the picture with the words `words`.
pub(super) fn picture(visual: &mut VisualTestContext, words: &str) -> Bounds<Pixels> {
    let pictures = pictures(visual);
    let found = pictures.iter().find(|(_, label, _)| label == words);
    found.unwrap_or_else(|| panic!("{words} in {pictures:?}")).2
}

/// The pictures that are `width` wide, from the top down. Those in a text are no elements for a screen reader.
fn wide(visual: &mut VisualTestContext, width: f32) -> Vec<Bounds<Pixels>> {
    let mut found: Vec<_> = visual.update(|window, cx| {
        window.render_frame(cx);
        let elements = window.elements().into_iter().map(|element| element.bounds());
        elements
            .filter(|at| (at.size.width - px(width)).abs() < px(1.))
            .collect()
    });
    found.sort_by(|a, b| f32::from(a.top()).total_cmp(&f32::from(b.top())));
    found
}

/// All of `parts` in one.
fn around(parts: &[Bounds<Pixels>]) -> Bounds<Pixels> {
    let mut parts = parts.iter().copied();
    let first = parts.next().expect("there is something");
    parts.fold(first, |all, part| all.union(&part))
}

#[gpui_kit::test]
fn an_element_sets_its_text_where_it_says(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let text = "<p align=\"center\">Centered</p>\n\n<p align=\"right\">Right</p>\n\n<p align=\"left\">Left</p>\n\n\
                <div align=\"center\">Centered</div>\n\n<DIV ALIGN=RIGHT>Right</DIV>\n\n<center>Centered</center>\n\n\
                <p align=\"middle\">Centered</p>\n\n<p align=\"justify\">Neither</p>\n\nMarkdown\n";
    assert_eq!(sides_of(cx, text), "|><|>||<<");
    let text = "<h1 align=\"center\">One</h1>\n<h2 align=\"center\">Two</h2>\n<h3 align=\"center\">Three</h3>\n\
                <h4 align=\"center\">Four</h4>\n<h5 align=\"center\">Five</h5>\n<h6 align=\"center\">Six</h6>\n\
                <h2 align=\"right\">Right</h2>\n<h2>Left</h2>\n";
    assert_eq!(sides_of(cx, text), "||||||><");
}

#[gpui_kit::test]
fn an_element_further_inside_comes_first(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let text = "<div align=\"center\">\n<p align=\"left\">Left</p>\nCentered\n<p align=\"right\">Right</p>\n\
                <h2>Centered</h2>\n<h2 align=\"left\">Left</h2>\n</div>\n\n<h1><center>Centered</center></h1>\n\n\
                # <center>Centered</center>\n\n## <p align=\"right\">Right</p>\n\n## Left\n";
    assert_eq!(sides_of(cx, text), "<|>|<||><");
}

#[gpui_kit::test]
fn markdown_in_an_element_is_set_with_it_up_to_its_end(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let text = "Before\n\n<div align=\"center\">\n\n# Title\n\nSome **bold** text.\n\nSome `code`.\n\n<h3>More</h3>\n\n\
                <p>And <b>more</b></p>\n\n</div>\n\nAfter\n";
    assert_eq!(sides_of(cx, text), "<|||||<");
    // The end tag and what is after it can be one piece, and an element can begin in another.
    let text = "<div align=\"center\">\n<div align=\"right\">\n\nRight\n\n</div>\n\nCentered\n\n</div>\n<p>After</p>\n\nAfter\n";
    assert_eq!(sides_of(cx, text), ">|<<");
    // A paragraph ends where the next one begins, and a heading where the next heading does.
    let text = "<p align=\"center\">\n\nAfter\n\n<h1 align=\"center\">\n\nCentered\n\n# After\n\nAfter\n";
    assert_eq!(sides_of(cx, text), "<|<<");
    // An element that isn't closed goes on to the end.
    assert_eq!(sides_of(cx, "<center>\n\nOne\n\nTwo\n"), "||");
}

#[gpui_kit::test]
fn a_title_in_an_element_begins_where_the_page_does(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut top = |text: &str| {
        let (_view, mut visual) = show(cx, text, false);
        rows(&mut visual).first().map(Bounds::top)
    };
    let alone = top("# Title\n");
    assert!(alone.is_some());
    assert_eq!(top("<div align=\"center\">\n\n# Title\n\n</div>\n"), alone);
}

#[gpui_kit::test]
fn an_element_ends_with_the_quote_or_the_item_that_it_begins_in(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    for text in [
        "> <div align=\"center\">\n>\n> Centered\n\nAfter\n",
        "> [!NOTE]\n> <div align=\"center\">\n>\n> Centered\n\nAfter\n",
        "- <div align=\"center\">\n\n  Centered\n\nAfter\n",
    ] {
        let (_view, mut visual) = show(cx, text, false);
        let area = area(&mut visual);
        let rows = rows(&mut visual);
        let [.., centered, after] = rows.as_slice() else {
            panic!("{rows:?}");
        };
        // The bar or the marker is beside it.
        let off = centered.center().x - area.center().x;
        assert!(off > px(0.) && off < px(30.), "{centered:?} in {area:?}: {text}");
        assert!(starts_at_left(*after, area), "{after:?} in {area:?}: {text}");
    }
}

#[gpui_kit::test]
fn each_row_of_a_text_that_wraps_is_set_for_itself(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    // The line under a link ends with the last word of each row, and not with the space behind it.
    let words = ["some words that go on"; 20].join(" ");
    let long = format!("<a href=\"https://example.com\">{words}</a>");
    for (align, mark) in [("center", '|'), ("right", '>')] {
        // Code makes a text a flow of pieces, which are placed one by one.
        for text in [long.clone(), format!("{long} <code>code</code> {long}")] {
            let (_view, mut visual) = show(cx, &format!("<p align=\"{align}\">{text}</p>\n"), false);
            let area = area(&mut visual);
            let rows = underlined(&mut visual);
            assert!(
                rows.len() >= 3 && rows.iter().all(|row| side(*row, area) == mark),
                "{align}: {rows:?} in {area:?}"
            );
        }
        // And where the document breaks the row.
        assert_eq!(
            sides_of(cx, &format!("<p align=\"{align}\">One<br>Two <code>2</code> two</p>\n")),
            format!("{mark}{mark}")
        );
    }
}

#[gpui_kit::test]
fn badges_are_a_row_that_is_centered_and_wraps(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let linked =
        |words: &str| format!("<a href=\"https://example.com/{words}\"><img src=\"badge.bmp\" alt=\"{words}\"></a>");
    let few = format!(
        "<p align=\"center\">\n  {}\n  <a href=\"https://example.com/b\">\n    <img src=\"badge.bmp\" alt=\"B\">\n  </a>\n  \
         <img src=\"badge.bmp\" alt=\"C\">\n</p>\n",
        linked("A")
    );
    let markdown = "<div align=\"center\">\n\n[![A](badge.bmp)](https://example.com/a) [![B](badge.bmp)](https://example.com/b)\n\
                    ![C](badge.bmp)\n\n</div>\n";
    for text in [few.as_str(), markdown] {
        let (_dir, _view, mut visual) = show_with_pictures(cx, text);
        let area = area(&mut visual);
        let badges = ["A", "B", "C"].map(|words| picture(&mut visual, words));
        assert_eq!(side(around(&badges), area), '|', "{badges:?} in {area:?}");
        // One beside the other, with a space between them.
        for pair in badges.windows(2) {
            assert_eq!(pair[0].top(), pair[1].top(), "{badges:?}");
            let gap = pair[1].left() - pair[0].right();
            assert!(gap > px(1.) && gap < px(10.), "{gap:?} in {badges:?}");
        }
        // They are told one by one, those that lead somewhere as links.
        let told = pictures(&mut visual).into_iter().map(|(role, words, _)| (role, words));
        let expected = [(Role::Link, "A"), (Role::Link, "B"), (Role::Image, "C")];
        assert_eq!(
            told.collect::<Vec<_>>(),
            expected.map(|(role, words)| (role, words.to_owned()))
        );
    }
    let names: Vec<String> = (0..14).map(|n| format!("badge{n}")).collect();
    let many = names.iter().map(|name| linked(name)).collect::<Vec<_>>().join("\n");
    let (_dir, _view, mut visual) = show_with_pictures(cx, &format!("<p align=\"center\">\n{many}\n</p>\n"));
    let area = area(&mut visual);
    let badges: Vec<_> = names.iter().map(|name| picture(&mut visual, name)).collect();
    let rows: Vec<_> = badges.chunk_by(|a, b| a.top() == b.top()).map(around).collect();
    assert!(rows.len() == 2 && rows[1].size.width < rows[0].size.width, "{rows:?}");
    assert!(rows.iter().all(|row| side(*row, area) == '|'), "{rows:?} in {area:?}");
    assert!(rows[1].top() >= rows[0].bottom(), "{rows:?}");
}

#[gpui_kit::test]
fn a_picture_is_as_wide_as_the_document_says(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let text = "<p align=\"center\"><img src=\"logo.bmp\" width=\"60\" alt=\"Small\"></p>\n\n\
                <p align=\"right\"><img src=\"logo.bmp\" width=\"25%\" alt=\"Part\"></p>\n\n\
                <h1 align=\"center\"><img src=\"logo.bmp\" alt=\"Own\"></h1>\n\n\
                <img src=\"logo.bmp\" width=\"10%\" alt=\"Left\">\n";
    let (_dir, _view, mut visual) = show_with_pictures(cx, text);
    let area = area(&mut visual);
    for (words, mark, width) in [
        ("Small", '|', px(60.)),
        ("Part", '>', area.size.width / 4.),
        ("Own", '|', px(200.)),
        ("Left", '<', area.size.width / 10.),
    ] {
        let at = picture(&mut visual, words);
        assert_eq!(side(at, area), mark, "{words}: {at:?} in {area:?}");
        // The file is twice as wide as it is high.
        for (is, expected) in [(at.size.width, width), (at.size.height, width / 2.)] {
            assert!(
                (is - expected).abs() <= px(SLACK),
                "{words}: {at:?}, not {width:?} wide"
            );
        }
    }
    // One that is wider than the document is as wide as it, and as high as that makes it.
    let text = "<p align=\"center\"><img src=\"logo.bmp\" width=\"3000\" alt=\"Wide\"></p>\n";
    let (_dir, _view, mut visual) = show_with_pictures(cx, text);
    let at = picture(&mut visual, "Wide");
    assert!(
        (at.size.width - area.size.width).abs() <= px(SLACK),
        "{at:?} in {area:?}"
    );
    assert!(
        (at.size.height - area.size.width / 2.).abs() <= px(SLACK),
        "{at:?} in {area:?}"
    );
}

/// Nobody sees the space that a row was broken at: at the left, where a row of Arabic ends, it is outside of the text.
#[gpui_kit::test]
fn rows_of_arabic_at_the_left_end_there_with_their_last_words(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let long = [ARABIC_WORDS; 20].join(" ");
    let text = format!("<p align=\"left\"><a href=\"https://example.com\">{long}</a> <code>code</code></p>\n");
    let (_view, mut visual) = show(cx, &text, false);
    let area = area(&mut visual);
    // A test's text is laid out from the left whatever it is read in, so the space is after the words.
    let rows = underlined(&mut visual);
    let (_, wrapped) = rows.split_last().expect("the text has rows");
    assert!(wrapped.len() >= 2, "{rows:?}");
    for row in wrapped {
        let space = area.left() - row.left();
        assert!(space > px(SLACK) && space < px(16.), "{row:?} in {area:?}");
    }
}

#[gpui_kit::test]
fn arabic_is_set_where_the_document_says_and_read_from_the_right(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let long = [ARABIC_WORDS; 20].join(" ");
    let text = format!(
        "<div align=\"center\">\n\nمرحبا بالعالم\n\nHello world\n\nמִלִּים `code` עוד\n\n</div>\n\n<p align=\"left\">مرحبا</p>\n\n\
         <p align=\"right\">Hello</p>\n\nمرحبا\n\nHello\n\n<p align=\"center\">{long}</p>\n"
    );
    for rtl in [false, true] {
        let (_view, mut visual) = show(cx, &text, rtl);
        let sides = sides(&mut visual);
        let long = sides
            .strip_prefix("|||<>><")
            .unwrap_or_else(|| panic!("{sides}, rtl: {rtl}"));
        assert!(
            long.len() >= 2 && long.chars().all(|side| side == '|'),
            "{sides}, rtl: {rtl}"
        );
    }
    testing::set_rtl(false);
    // What comes first in the text is at the side that it is read from, wherever its row is.
    let (first, last) = ("<img src=\"badge.bmp\">", "<img src=\"logo.bmp\" width=\"40\">");
    let text = format!(
        "<p align=\"center\">{first} مرحبا {last}</p>\n\n<p align=\"left\">{first} مرحبا {last}</p>\n\n\
         <p align=\"right\">{first} Hello {last}</p>\n\n<p align=\"center\"><img src=\"badge.bmp\" alt=\"Alone\"></p>\n"
    );
    let (_dir, _view, mut visual) = show_with_pictures(cx, &text);
    let area = area(&mut visual);
    let (first, last) = (wide(&mut visual, 90.), wide(&mut visual, 40.));
    let expected = [('|', true), ('<', true), ('>', false)];
    assert_eq!(last.len(), expected.len(), "{last:?}");
    for ((first, last), (mark, from_the_right)) in first.into_iter().zip(last).zip(expected) {
        assert_eq!(
            side(around(&[first, last]), area),
            mark,
            "{first:?} {last:?} in {area:?}"
        );
        assert_eq!(first.left() > last.right(), from_the_right, "{first:?} {last:?}");
    }
}

#[gpui_kit::test]
fn a_table_in_an_element_keeps_the_columns_that_are_aligned(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut cells = |text: &str| {
        let (_view, mut visual) = show(cx, text, false);
        let cells = marked(&mut visual);
        cells
            .into_iter()
            .map(|cell| (cell.left(), cell.right()))
            .collect::<Vec<_>>()
    };
    let body = "| Name | One | Two |\n| COLUMNS |\n| a | b | c |\n";
    let table = |columns| body.replace("COLUMNS", columns);
    let plain = cells(&table("--- | :-- | --:"));
    assert_eq!(plain.len(), 6, "{plain:?}");
    let centered = cells(&format!(
        "<div align=\"center\">\n\n{}\n</div>\n",
        table("--- | :-- | --:")
    ));
    assert_ne!(centered, plain);
    assert_eq!(centered, cells(&table(":-: | :-- | --:")));
    // A cell of an HTML table is set by its own element, and before that by the one around the table.
    let html = "<div align=\"center\"><table><tr><td>Name</td><td align=\"left\">One</td><td align=\"right\">Two</td></tr>\
                <tr><td>a</td><td align=\"left\">b</td><td align=\"right\">c</td></tr></table></div>\n";
    assert_eq!(cells(html), centered);
}

#[gpui_kit::test]
fn a_list_in_an_element_has_its_markers_at_the_side(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (_view, mut visual) = show(cx, "<div align=\"center\">\n\n- One\n- Two\n\n</div>\n", false);
    let area = area(&mut visual);
    let (markers, rows) = (underlined(&mut visual), rows(&mut visual));
    assert_eq!((markers.len(), rows.len()), (2, 2), "{markers:?} {rows:?}");
    for (marker, row) in markers.into_iter().zip(rows) {
        assert!(marker.right() < area.left() + px(40.), "{marker:?} in {area:?}");
        let off = row.center().x - area.center().x;
        assert!(off >= px(0.) && off < px(30.), "{row:?} in {area:?}");
    }
}

/// Presses the left button at `from`, moves to `to` and lets it go.
pub(super) fn drag(visual: &mut VisualTestContext, from: Point<Pixels>, to: Point<Pixels>) {
    let (button, keys) = (MouseButton::Left, Modifiers::none());
    visual.simulate_mouse_move(from, None, keys);
    visual.simulate_mouse_down(from, button, keys);
    for at in [from + (to - from) * 0.5, to] {
        visual.simulate_mouse_move(at, button, keys);
        testing::frames(visual);
    }
    visual.simulate_mouse_up(to, button, keys);
    testing::frames(visual);
}

/// What is selected of `view`.
pub(super) fn selected(view: &Entity<MarkdownPreview>, visual: &VisualTestContext) -> String {
    view.read_with(visual, |view, cx| view.shown.selected_text(cx))
}

#[gpui_kit::test]
fn what_is_dragged_over_is_selected_where_it_is_shown(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    // Digits are all of one width.
    let text = "<p align=\"center\">0123456789</p>\n\n<p align=\"right\">0123456789</p>\n\n\
                <p align=\"center\">0123456789<br>01234</p>\n\n<p align=\"right\"><code>x</code><br>0123456789</p>\n\n\
                <div align=\"center\">\n\n| 0123456789 |\n| --- |\n| 01234 |\n\n</div>\n";
    let (view, mut visual) = show(cx, text, false);
    let rows = rows(&mut visual);
    let widest = rows.iter().fold(px(0.), |widest, row| widest.max(row.size.width));
    let digit = widest / 10.;
    let mut seen = 0;
    for row in rows {
        // The row with the code in it is too narrow.
        if row.size.width < digit * 4.5 {
            continue;
        }
        seen += 1;
        let at = |digits: f32| point(row.left() + digit * digits, row.center().y);
        drag(&mut visual, at(1.), at(4.));
        assert_eq!(selected(&view, &visual).trim(), "123", "{row:?}");
        // From the first digit to beside the last.
        drag(&mut visual, at(0.), point(row.right() + px(20.), row.center().y));
        let all = selected(&view, &visual);
        assert!(
            "0123456789".starts_with(all.trim()) && all.trim().len() >= 5,
            "{all:?} of {row:?}"
        );
    }
    assert_eq!(seen, 7);
}

#[gpui_kit::test]
fn a_link_is_followed_where_it_is_shown(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let text = "<p align=\"center\"><a href=\"https://example.com/a\">A link</a></p>\n\n\
                <p align=\"right\"><a href=\"https://example.com/b\">A link</a> <code>b</code></p>\n";
    let (_view, mut visual) = show(cx, text, false);
    let area = area(&mut visual);
    for (row, address) in rows(&mut visual)
        .into_iter()
        .zip(["https://example.com/a", "https://example.com/b"])
    {
        // At the side where it would be without the alignment there is nothing.
        testing::press_at(&mut visual, point(area.left() + px(5.), row.center().y), 1);
        assert_ne!(visual.opened_url().as_deref(), Some(address));
        testing::press_at(&mut visual, point(row.left() + px(5.), row.center().y), 1);
        assert_eq!(visual.opened_url().as_deref(), Some(address));
    }
}

#[gpui_kit::test]
fn text_that_is_added_is_set_by_the_elements_that_are_open(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (view, mut visual) = show(cx, "<div align=\"center\">\n\nOne\n", false);
    let mut add = |more: &str| {
        let state = view.read_with(&visual, |view, _| view.shown.state().clone());
        state.update(&mut visual, |state, cx| state.push_str(more, cx));
        settle(&mut visual, |cx| view.read_with(cx, Previewer::is_ready));
        select_all(&view, &mut visual);
        sides(&mut visual)
    };
    assert_eq!(add("\nTwo\n"), "||");
    assert_eq!(add("\n</div>\n"), "||");
    assert_eq!(add("\nThree\n"), "||<");
    assert_eq!(add("\n<center>\n"), "||<");
    assert_eq!(add("\nFour\n"), "||<|");
}
