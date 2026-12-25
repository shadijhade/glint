//! What a double click selects, and a drag that goes on from one.

use super::alignment::selected;
use super::direction::{area, rows, show};
use super::*;
use glint_model::cut::Cut as _;
use gpui_kit::{Modifiers, MouseButton, MouseDownEvent, Pixels, Point, point, px};

/// The words that double clicks along the first row select, from left to right, each with a place on it.
fn words(view: &Entity<MarkdownPreview>, visual: &mut VisualTestContext) -> Vec<(String, Point<Pixels>)> {
    let area = area(visual);
    let row = rows(visual)[0];
    let mut words: Vec<(String, Point<Pixels>)> = Vec::new();
    let mut at = point(area.left() + px(1.), row.center().y);
    while at.x < area.right() {
        testing::press_at(visual, at, 2);
        testing::frames(visual);
        let word = selected(view, visual).trim().to_owned();
        if !word.is_empty() && words.last().is_none_or(|(last, _)| *last != word) {
            words.push((word, at + point(px(1.), px(0.))));
        }
        at.x += px(3.);
    }
    words
}

#[gpui_kit::test]
fn a_double_click_selects_a_word_of_any_script_that_has_words(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for text in [
        "كَلِمَةٌ ١٢٣ مكتبة",
        "שָׁלוֹם עולם",
        "می\u{200C}خواهم",
        "Καλημέρα κόσμε",
        "हिन्दी शब्द",
        "한국어 단어",
        "Plain words été мир",
        "word كلمة word",
    ] {
        let (view, mut visual) = show(cx, text, false);
        let words: Vec<String> = words(&view, &mut visual).into_iter().map(|(word, _)| word).collect();
        assert_eq!(words, text.split(' ').collect::<Vec<_>>());
    }
    // These have no spaces between their words, and a sentence is not a word.
    for text in ["中文字", "ひらが", "カタナ"] {
        let (view, mut visual) = show(cx, text, false);
        let words: Vec<String> = words(&view, &mut visual).into_iter().map(|(word, _)| word).collect();
        assert_eq!(words, text.chars().map(String::from).collect::<Vec<_>>());
    }
}

/// The words from the one that was clicked to the one that is dragged to are selected whole, on whichever side of the
/// first the other one is. Inline code makes the paragraph one of parts, which are at the left of one another in Arabic.
#[gpui_kit::test]
fn a_drag_goes_on_from_a_double_click_by_words(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for text in [
        "واحد اثنان ثلاثة",
        "واحد اثنان `code` ثلاثة word أربعة",
        "كلمة word `code` last خمسة",
        "One two `code` ثلاثة أربعة five",
        "One two `code` three",
    ] {
        let (view, mut visual) = show(cx, text, false);
        let plain = text.replace('`', "");
        let words = words(&view, &mut visual);
        assert_eq!(words.len(), plain.split(' ').count(), "{words:?}");
        for (first, from) in &words {
            for (last, to) in &words {
                let (one, other) = (plain.find(first.as_str()).unwrap(), plain.find(last.as_str()).unwrap());
                let end = (one + first.len()).max(other + last.len());
                let expected = plain.cut(one.min(other)..end);
                let (button, keys) = (MouseButton::Left, Modifiers::none());
                visual.simulate_event(MouseDownEvent {
                    position: *from,
                    button,
                    click_count: 2,
                    ..MouseDownEvent::default()
                });
                visual.simulate_mouse_move(*to, button, keys);
                testing::frames(&mut visual);
                assert_eq!(selected(&view, &visual).trim(), expected, "{first} to {last}");
                visual.simulate_mouse_up(*to, button, keys);
            }
        }
    }
}
