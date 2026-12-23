//! Tests of the palette with the wrong keyboard on: when nothing matches what was typed, the same keys are read as the
//! person's other keyboard types them.

use super::super::Sources;
use super::{World, world};
use crate::i18n::translate;
use crate::kit::prelude::*;
use crate::kit::{menu_max_height, spoken};
use crate::{t, testing};
use glint_model::i18n::{Language, speaking};
use gpui_kit::TestAppContext;
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};

impl World {
    /// Opens the palette for a person with an English and an Arabic keyboard, and types `text`.
    fn look_for(&mut self, text: &str) {
        self.open_with(Sources {
            keyboards: testing::english_and_arabic,
            ..Sources::none()
        });
        self.type_text(text);
    }

    fn read_as(&mut self) -> Option<SharedString> {
        self.palette().read_with(&self.cx, |palette, _| palette.read_as.clone())
    }
}

#[gpui_kit::test]
fn settings_is_found_and_opened_with_the_arabic_keyboard_on(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    w.look_for("سثففهىلس");
    assert_eq!(w.results()[0], "Settings");
    // A line between the box and the names says how it was read.
    assert_eq!(w.role_of("Read as “settings”"), Some(Role::Status));
    w.cx.update(|window, cx| {
        window.render_frame(cx);
        let input = window.find_by_label("Command or folder").bounds();
        let line = window.find("read-as").bounds();
        let first = window.find(("palette-item", 0usize)).bounds();
        assert!(input.bottom() <= line.top() && line.bottom() <= first.top());
    });
    w.press("enter");
    assert_eq!(*w.got.borrow(), ["settings"]);
}

#[gpui_kit::test]
fn in_arabic_each_keyboard_finds_what_was_meant_for_the_other(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    speaking(Language::Ar, || {
        let mut w = world(cx);
        // The English one is on, and a folder with an Arabic name is meant.
        w.look_for("jrhvdv");
        assert_eq!(w.results()[0], "تقارير");
        let line = spoken(t!("Read as “{text}”", text = "تقارير"));
        assert_eq!(w.role_of(&line), Some(Role::Status));
        w.press("escape");
        // The Arabic one is on, and a command's English name is meant: it shows beside the Arabic one.
        w.look_for("سثففهىلس");
        assert_eq!(w.results()[0], translate("Settings").to_string());
        w.cx.update(|window, cx| {
            window.render_frame(cx);
            assert!(window.try_find(("palette-english", 0usize)).is_some());
        });
        w.press("escape");
    });
}

#[gpui_kit::test]
fn what_was_typed_wins_over_any_other_reading(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    // Typed over a text that was read as something else.
    w.look_for("سثففهىلس");
    w.press("ctrl-a");
    w.type_text("settings");
    assert_eq!((w.results()[0].as_str(), w.read_as()), ("Settings", None));
    w.press("escape");
    // A path is one, whatever its letters are on the other keyboard.
    w.look_for("C:\\سثففهىلس");
    assert_eq!(
        (w.results(), w.read_as()),
        (vec!["Go to C:\\سثففهىلس".to_string()], None)
    );
    w.press("escape");
    // No key types what an input method makes, and the next text's keys ("zzzzzz") find nothing either. The signs are
    // the English keyboard's, which is on, and no L and F typed with the Arabic one.
    for text in ["设置", "ئئئئئئ", "/", "["] {
        w.look_for(text);
        assert!(w.has(&format!("Nothing matches “{text}”")));
        assert_eq!(w.read_as(), None);
        w.press("escape");
    }
}

#[gpui_kit::test]
fn of_several_readings_the_one_that_a_name_has_is_listed(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    // The Arabic لا is B, and G and H. "libt" and "ghoth" have their letters only here and there in a name.
    let compare = "Compare panes: highlight differences between both panes";
    for (typed, read) in [("مهلاف", "light"), ("لاخفا", "both"), ("لا", "b")] {
        w.look_for(typed);
        assert_eq!(w.read_as().as_deref(), Some(read));
        assert!(w.results().iter().any(|name| name == compare), "{read}");
        w.press("escape");
    }
    // No name has either of these in one piece: the first that finds something.
    w.look_for("ؤةحلا");
    assert_eq!(w.read_as().as_deref(), Some("cmpb"));
}

#[gpui_kit::test]
fn a_reading_that_looks_like_a_path_is_not_one_to_go_to(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    w.open_with(Sources {
        keyboards: || {
            ["c : \\", "ؤ : \\"]
                .map(|keys| keys.split(' ').map(str::to_owned).collect())
                .into()
        },
        ..Sources::none()
    });
    w.type_text("ؤ:\\");
    assert_eq!(w.read_as().as_deref(), Some("c:\\"));
    // The folders that have it in their paths are listed, and no "Go to c:\": that is for a path somebody typed.
    let results = w.results();
    assert!(results.iter().any(|name| name == "Downloads"), "{results:?}");
    assert!(!results.iter().any(|name| name.starts_with("Go to")), "{results:?}");
}

#[gpui_kit::test]
fn the_palette_is_no_taller_than_a_menu_with_the_line_in_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    w.cx.simulate_resize(size(px(900.), px(420.)));
    w.look_for("ف");
    assert_eq!(w.read_as().as_deref(), Some("t"));
    w.cx.update(|window, cx| {
        window.render_frame(cx);
        let (palette, cap) = (window.find("palette").bounds().size.height, menu_max_height(window));
        assert!(palette <= cap, "the palette is {palette:?}, a menu may be {cap:?}");
    });
}
