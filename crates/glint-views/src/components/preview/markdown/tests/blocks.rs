//! What GitHub has beside plain Markdown: properties before the text, alerts, and code and tables that can be copied.

use super::*;
use crate::testing::clipboard_text;
use gpui_kit::base::text::TextViewDefaults;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

/// One of each.
const NOTES: &str = "\
---
title: Field notes
tags: [rust, gpui]
---

# Notes

> [!WARNING]
> Mind the gap.

```rust
fn main() {}
```

| Name | Size |
| --- | ---: |
| a | 1 |
| `b` | **2** |
";

/// The document `text`, parsed and on screen.
fn opened(cx: &mut TestAppContext, text: &str) -> (Entity<MarkdownPreview>, VisualTestContext) {
    let (view, mut visual) = open(cx, "C:\\docs\\notes.md", text);
    settle(&mut visual, |cx| view.read_with(cx, Previewer::is_ready));
    testing::frames(&mut visual);
    (view, visual)
}

/// What each of the buttons called `button` copies, from the top down.
fn copied(visual: &mut VisualTestContext, button: &str) -> Vec<String> {
    let buttons = visual.update(|window, cx| {
        window.render_frame(cx);
        window.find_all_by_label(button)
    });
    let places: Vec<_> = buttons.iter().map(|button| button.bounds().center()).collect();
    let each = places.into_iter().map(|place| {
        visual.simulate_click(place, Modifiers::none());
        visual.run_until_parked();
        clipboard_text(visual).unwrap_or_default()
    });
    each.collect()
}

/// The names of the elements with the role `role`, in the order they are drawn in.
fn names_of(visual: &mut VisualTestContext, role: Role) -> Vec<String> {
    visual.update(|window, cx| {
        window.render_frame(cx);
        let found = window.elements().into_iter().filter(|e| e.role() == Some(role));
        found.filter_map(|e| e.label().map(str::to_owned)).collect()
    })
}

#[gpui_kit::test]
fn a_document_of_github_is_drawn_as_github_draws_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (view, mut visual) = opened(cx, NOTES);
    // The properties are neither a rule with a heading under it nor the first thing in the outline.
    assert_eq!(names_of(&mut visual, Role::Heading), ["Notes"]);
    let headings = view.read_with(&visual, |v, _| v.shown.links.headings.len());
    assert_eq!(headings, 1);
    for (row, says) in [(0_usize, "title: Field notes"), (1, "tags: rust, gpui")] {
        let row = testing::by_id(&mut visual, ("property", row));
        assert_eq!((row.role(), row.label()), (Some(Role::Group), Some(says)));
    }
    let title = testing::by_id(&mut visual, "alert-title");
    assert_eq!(title.label(), Some("Warning"));
    let drawn = view.read_with(&visual, MarkdownPreview::rendered_text);
    assert!(drawn.contains("Mind the gap.") && !drawn.contains("[!"), "{drawn}");
    assert!(!drawn.contains("---"), "{drawn}");

    assert_eq!(copied(&mut visual, "Copy code"), ["fn main() {}"]);
    assert_eq!(copied(&mut visual, "Copy table"), ["Name\tSize\r\na\t1\r\nb\t2"]);
}

#[gpui_kit::test]
fn each_code_block_and_each_table_is_copied_by_its_own_button(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let text = "```\none\n```\n\n- item\n\n  ```sh\n  two  \n    three\n  ```\n\n| a |\n| - |\n\n| b |\n| - |\n| c |\n";
    let (_view, mut visual) = opened(cx, text);
    assert_eq!(copied(&mut visual, "Copy code"), ["one", "two  \n  three"]);
    assert_eq!(copied(&mut visual, "Copy table"), ["a", "b\r\nc"]);
}

/// Each by itself, also with another one like it in the document.
#[gpui_kit::test]
fn the_buttons_of_code_and_tables_come_with_the_keyboard_too(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let text = "```\none\n```\n\n```\ntwo\n```\n\n| a |\n| - |\n\n";
    let (_view, mut visual) = opened(cx, text);
    for (button, nth) in [("Copy code", 0), ("Copy code", 1), ("Copy table", 0)] {
        testing::assert_comes_with_tab(&mut visual, &format!("{button} ({nth})"), |cx| {
            cx.update(|window, cx| {
                window.render_frame(cx);
                window.find_all_by_label(button).swap_remove(nth)
            })
        });
    }
}

#[gpui_kit::test]
fn code_is_colored_before_it_is_drawn_and_only_once(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    cx.update(testing::init);
    let colored = Arc::new(AtomicUsize::new(0));
    let count = colored.clone();
    cx.update(|cx| {
        let defaults = TextViewDefaults::global(cx).clone();
        cx.set_global(defaults.with_code_block_highlighter(move |_| {
            count.fetch_add(1, Ordering::Relaxed);
            Vec::new()
        }));
    });
    let text = "```rust\nfn main() {}\n```\n\n> ```\n> quoted\n> ```\n\n1. ```js\n   let a;\n   ```\n";
    let (mut visual, view) = testing::open_window(cx, move |_, cx| {
        let document = Document::of(read_of(text));
        let when_parsed = colored.clone();
        cx.new(|cx| {
            let view = MarkdownPreview::new(&entry_of("C:\\docs\\code.md"), &document, cx);
            cx.observe(view.shown.state(), move |_, state, cx| {
                if state.read(cx).is_parsed() {
                    assert_eq!(
                        when_parsed.load(Ordering::Relaxed),
                        3,
                        "nothing is left for the first frame"
                    );
                }
            })
            .detach();
            view
        })
    });
    settle(&mut visual, |cx| view.read_with(cx, Previewer::is_ready));
    testing::frames(&mut visual);
    view.update(&mut visual, |_, cx| cx.notify());
    testing::frames(&mut visual);
}

#[gpui_kit::test]
fn every_kind_of_alert_is_called_what_it_is(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let text = "> [!NOTE]\n> one\n\n> [!tip]\n> two\n\n> [!IMPORTANT]\n> three\n\n> [!Warning]\n> four\n\n> [!CAUTION]\n> five\n\n> [!HINT]\n> six\n";
    let (view, mut visual) = opened(cx, text);
    let titles = |visual: &mut VisualTestContext| {
        visual.update(|window, cx| {
            window.render_frame(cx);
            let titles = window.find_all("alert-title").into_iter();
            titles
                .filter_map(|title| title.label().map(str::to_owned))
                .collect::<Vec<_>>()
        })
    };
    assert_eq!(titles(&mut visual), ["Note", "Tip", "Important", "Warning", "Caution"]);
    let drawn = view.read_with(&visual, MarkdownPreview::rendered_text);
    assert!(
        drawn.contains("[!HINT]"),
        "no kind of GitHub's, so it is a quote: {drawn}"
    );
    speaking(Language::Pseudo, || {
        visual.update(|window, _| window.refresh());
        assert_eq!(
            titles(&mut visual),
            alerts::Alert::ALL.map(|alert| alert.title().to_string())
        );
    });
}

#[gpui_kit::test]
fn an_alert_starts_at_the_side_its_text_does(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let text = "> [!NOTE]\n> An English text\n\n> [!NOTE]\n> نص عربي\n";
    for rtl in [false, true] {
        let (view, mut visual) = open(cx, "C:\\docs\\README.md", text);
        // After `open`: starting the app's services puts the language back to English.
        testing::set_rtl(rtl);
        view.update(&mut visual, |_, cx| cx.notify());
        settle(&mut visual, |cx| view.read_with(cx, Previewer::is_ready));
        let bars = direction::quote_bars(&mut visual);
        testing::set_rtl(false);
        assert_eq!(bars, [(true, false), (false, true)], "rtl window: {rtl}");
    }
}

#[gpui_kit::test]
fn words_are_found_and_marked_in_the_properties_too(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let text = "---\ntitle: Rust notes\ntags: [rust, gpui]\n---\n\nAbout rust.\n";
    let (view, mut visual) = opened(cx, text);
    assert_eq!(find(&mut visual, &view, look("rust")), "1 of 3");
    assert_eq!(marks(&mut visual), [true, false, false], "in the title");
    assert_eq!(find(&mut visual, &view, FindCommand::Next), "2 of 3");
    assert_eq!(marks(&mut visual), [false, true, false], "in the tags");
    assert_eq!(find(&mut visual, &view, FindCommand::Next), "3 of 3");
    assert_eq!(
        marks(&mut visual),
        [false, false, false, true],
        "in the text, which is marked over"
    );
    assert_eq!(find(&mut visual, &view, look("")), "");
    assert!(marks(&mut visual).is_empty(), "no mark is left");
}

#[gpui_kit::test]
fn what_no_properties_can_be_read_from_is_shown_as_it_is_written(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let many = format!("tags: [{}]\n", ["a"; 300].join(", "));
    for (text, code) in [
        (format!("---\n{many}---\n\n# Title\n"), many.trim_end().to_owned()),
        (
            "+++\ntitle = \"TOML\"\n+++\n\n# Title\n".to_owned(),
            "title = \"TOML\"".to_owned(),
        ),
    ] {
        let (_view, mut visual) = opened(cx, &text);
        assert_eq!(names_of(&mut visual, Role::Code), [code]);
        assert_eq!(names_of(&mut visual, Role::Heading), ["Title"]);
        assert!(!testing::has_id(&mut visual, ("property", 0_usize)));
    }
}

#[gpui_kit::test]
fn marks_with_nothing_between_them_arent_shown(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (view, visual) = opened(cx, "---\n---\n\n# Title\n");
    let drawn = view.read_with(&visual, MarkdownPreview::rendered_text);
    assert!(drawn.starts_with("Title"), "{drawn:?}");
}
