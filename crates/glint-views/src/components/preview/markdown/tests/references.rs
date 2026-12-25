//! Links by reference: `[text][name]`, `[name][]` and `[name]`, which lead where `[name]: address` says that stands
//! elsewhere in the document.

use super::alignment::{picture, pictures, show_with_pictures};
use super::direction::underlined;
use super::*;
use gpui_kit::{point, px};

/// Where the links of `visual`, each in a row of its own, lead when they are clicked, from the top down. Of one that
/// leads nowhere it is "".
fn led_to(visual: &mut VisualTestContext) -> Vec<String> {
    let rows = underlined(visual);
    let mut before = visual.opened_url();
    rows.into_iter()
        .map(|row| {
            // The underline is the lowest line of the link's own row.
            testing::press_at(visual, point(row.left() + px(4.), row.top() - px(4.)), 1);
            let after = visual.opened_url();
            let leads = if after == before {
                String::new()
            } else {
                after.clone().unwrap_or_default()
            };
            before = after;
            leads
        })
        .collect()
}

fn shown(cx: &mut TestAppContext, text: &str) -> (Entity<MarkdownPreview>, VisualTestContext) {
    let (view, mut visual) = open(cx, "C:\\docs\\README.md", text);
    settle(&mut visual, |cx| view.read_with(cx, Previewer::is_ready));
    testing::frames(&mut visual);
    (view, visual)
}

/// The addresses in `led_to` for `names`, which are all pages of one site.
fn pages(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| format!("https://example.com/{name}")).collect()
}

#[gpui_kit::test]
fn a_link_leads_where_its_definition_says(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let text = "[Before]: https://example.com/before\n\n[A link][before]\n\n[A link][The\tGuide]\n\n[guide 2][]\n\n[guide 3]\n\n\
                ## [A title][4]\n\n- [An item][5]\n\n> [A quote][6]\n>\n> [quoted]: https://example.com/quoted\n\n\
                [A link][quoted]\n\nWith `code` a [link][7]\n\n**A [link][8]**\n\nIt costs $5, [a link][9] and $6\n\n\
                [the guide]: <https://example.com/1> \"The guide\"\n[guide 2]: https://example.com/2\n\
                [Guide 3]: https://example.com/3\n[4]: https://example.com/4\n[5]: https://example.com/5\n\
                [6]: https://example.com/6\n[7]: https://example.com/7\n[8]: https://example.com/8\n\
                [9]: https://example.com/9\n[9]: https://example.com/not-the-first\n";
    let (_view, mut visual) = shown(cx, text);
    let expected = pages(&["before", "1", "2", "3", "4", "5", "6", "quoted", "7", "8", "9"]);
    assert_eq!(led_to(&mut visual), expected);
}

#[gpui_kit::test]
fn only_safe_addresses_are_followed(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let text = "[A script][1]\n\n[A file][2]\n\n[A page][3]\n\n[Not defined][4]\n\n\
                [1]: javascript:alert(1)\n[2]: file:///C:/Windows/notepad.exe\n[3]: https://example.com/3\n";
    let (view, mut visual) = shown(cx, text);
    assert_eq!(led_to(&mut visual), ["", "", "https://example.com/3"]);
    let drawn = view.read_with(&visual, MarkdownPreview::rendered_text);
    assert!(drawn.contains("[Not defined][4]"), "{drawn}");
}

#[gpui_kit::test]
fn a_picture_in_a_link_leads_where_its_definition_says(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    // On its own, in a row with others, and in a text.
    let text = "[![Alone][badge]][1]\n\n[![First][badge]][2] [![Second](badge.bmp)][3]\n\n\
                [badge]: badge.bmp\n[1]: https://example.com/1\n[2]: https://example.com/2\n[3]: https://example.com/3\n";
    let (_dir, _view, mut visual) = show_with_pictures(cx, text);
    let told = pictures(&mut visual);
    assert!(told.iter().all(|(role, ..)| *role == Role::Link), "{told:?}");
    for (words, page) in [("Alone", "1"), ("First", "2"), ("Second", "3")] {
        let at = picture(&mut visual, words).center();
        testing::press_at(&mut visual, at, 1);
        assert_eq!(visual.opened_url(), pages(&[page]).pop(), "{words}");
    }
}

#[gpui_kit::test]
fn the_words_of_a_picture_that_isnt_shown_lead_along_its_link(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    // The preview loads no pictures from the web.
    let text = "[![Build][picture]][page]\n\n\
                [picture]: https://example.com/build.svg\n[page]: https://example.com/builds\n";
    let (_view, mut visual) = shown(cx, text);
    let at = picture(&mut visual, "Build").center();
    testing::press_at(&mut visual, at, 1);
    assert_eq!(visual.opened_url(), pages(&["builds"]).pop());
}

#[gpui_kit::test]
fn text_that_is_added_may_refer_to_what_was_defined_before(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (view, mut visual) = shown(cx, "[One][1]\n\n[1]: https://example.com/1\n\nText\n");
    let mut add = |more: &str| {
        let state = view.read_with(&visual, |view, _| view.shown.state().clone());
        state.update(&mut visual, |state, cx| state.push_str(more, cx));
        settle(&mut visual, |cx| view.read_with(cx, Previewer::is_ready));
        testing::frames(&mut visual);
        led_to(&mut visual)
    };
    // The first definition of a name counts.
    let more = "\n[Two][2]\n\n[1]: https://example.com/not-the-first\n[2]: https://example.com/2\n";
    assert_eq!(add(more), pages(&["1", "2"]));
    assert_eq!(add("\n[1]\n\n[Three][2] and `code`\n"), pages(&["1", "2", "1", "2"]));
    // The last block is read again: a definition that wasn't all there is the whole one then.
    add("\n[4]: https://example.com/fo");
    assert_eq!(add("ur\n\n[Four][4]\n"), pages(&["1", "2", "1", "2", "four"]));
    let drawn = view.read_with(&visual, MarkdownPreview::rendered_text);
    assert_eq!(
        drawn.split_whitespace().collect::<Vec<_>>().join(" "),
        "One Text Two 1 Three and code Four"
    );
}
