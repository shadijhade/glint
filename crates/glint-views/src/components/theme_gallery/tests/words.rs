//! Tests of the words that the themes have, over the wall.

use super::*;

#[gpui_kit::test]
fn only_as_many_words_are_there_as_there_is_room_for(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let words: Vec<String> = (0..16).map(|nth| format!("word number {nth}")).collect();
    let mut themes = community();
    for (listed, words) in themes.iter_mut().zip(words.chunks(4)) {
        words.clone_into(&mut listed.theme.tags);
    }
    let mut shown = open(cx, themes);
    shown.press("ctrl-f");
    // Once something is chosen there is a button at the end of them to let go of all of it.
    for has_clear in [false, true] {
        if has_clear {
            shown.click("gallery-dark");
        }
        for rtl in [false, true] {
            testing::set_rtl(rtl);
            let mut last = 0;
            for wide in [520., 1000., 1600.] {
                shown.visual.simulate_resize(size(px(wide), px(500.)));
                frames(&mut shown.visual);
                let (mut first, mut end) = (px(PAD), px(wide - PAD));
                if has_clear {
                    let clear = by_id(&mut shown.visual, "settings-button-gallery-clear").bounds();
                    assert!(clear.left() >= first && clear.right() <= end, "{wide}: {clear:?}");
                    *(if rtl { &mut first } else { &mut end }) = if rtl { clear.right() } else { clear.left() };
                }
                let ids = words.iter().map(|word| format!("gallery-word-{word}"));
                let there: Vec<String> = ids.filter(|id| shown.has_id(id)).collect();
                assert!(there.len() > last, "{wide}: {there:?}");
                last = there.len();
                for id in there {
                    let bounds = by_id(&mut shown.visual, SharedString::from(id.clone())).bounds();
                    let is_whole = bounds.left() >= first && bounds.right() <= end;
                    assert!(is_whole, "{wide}: {id} {bounds:?}");
                }
            }
        }
    }
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn escape_on_a_word_goes_back_to_the_wall(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open(cx, community());
    let is_on_the_wall = |shown: &mut Shown| shown.gallery(|gallery, window, _| gallery.focus.is_focused(window));
    shown.press("ctrl-f");
    shown.press("tab");
    assert!(shown.gallery(|gallery, window, cx| gallery.words.contains_focused(window, cx)));
    shown.press("escape");
    assert_eq!((shown.said(), is_on_the_wall(&mut shown)), (Vec::new(), true));
    // So does a press beside the words.
    shown.press("ctrl-f");
    let beside = shown.middle("gallery-word-warm") + point(px(400.), px(0.));
    shown.press_place(beside, 1);
    assert!(is_on_the_wall(&mut shown));
    shown.press("escape");
    assert_eq!(shown.said(), ["closed"]);
}

#[gpui_kit::test]
fn a_double_click_on_a_word_chooses_it_once(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open(cx, community());
    let chosen = |shown: &mut Shown| shown.gallery(|gallery, _, _| gallery.sought.tag.clone());
    shown.press("ctrl-f");
    let word = shown.middle("gallery-word-warm");
    shown.press_place(word, 1);
    shown.press_place(word, 2);
    assert_eq!(chosen(&mut shown).as_deref(), Some("warm"));
    shown.press_place(word, 1);
    assert_eq!(chosen(&mut shown), None);
}
