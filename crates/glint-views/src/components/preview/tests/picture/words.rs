//! Selecting the words that Windows' OCR read in a picture.

use super::*;
use crate::components::preview::previewer::{Copyable, Previewer as _};
use crate::testing::written::{before, marked, sign};
use gpui_kit::MouseButton;

const LINES: [&str; 2] = ["some words here", "and below them"];

/// A photo in Quick Look, large enough to point at its letters, in which there are these `lines`.
fn looked_at(cx: &mut TestAppContext, lines: &[&str]) -> Picture {
    let Picture { mut env, .. } = Picture::photo(cx);
    env.visual.simulate_resize(size(px(1600.), px(1200.)));
    env.look();
    *env.fake.lines.borrow_mut() = lines.iter().map(ToString::to_string).collect();
    let view = env.looked_as::<PictureView>();
    Picture { env, view }
}

impl Picture {
    /// Copy text, until all of the text is on the clipboard.
    fn read_text(&mut self) {
        let all = self.env.fake.lines.borrow().join("\n");
        self.env.click_in_look("preview-copy-text");
        self.until_copied(&all);
        self.rest();
    }

    fn until_copied(&mut self, text: &str) {
        let copied = |env: &mut Env| testing::clipboard_text(&mut env.visual).as_deref() == Some(text);
        self.env.until("it is copied", copied);
    }

    /// The words selected. None while the picture has no words to select.
    fn selected(&mut self) -> Option<String> {
        let view = &self.view;
        let copyable = self
            .env
            .visual
            .update(|window, cx| view.read(cx).copyable(window, cx))?;
        match copyable {
            Copyable::Text(text) => Some(text.to_string()),
            other => panic!("{other:?}"),
        }
    }

    fn drag(&mut self, from: Point<Pixels>, to: Point<Pixels>) {
        self.env.visual.update(|window, cx| window.drag(from, to, cx));
        self.rest();
    }

    /// Presses `times` in a row at `at`.
    fn press_times(&mut self, at: Point<Pixels>, times: usize) {
        for nth in 1..=times {
            testing::press_at(&mut self.env.visual, at, nth);
        }
        self.rest();
    }
}

#[gpui_kit::test]
fn words_are_selected_by_a_drag_and_stay_selected_as_the_picture_is_zoomed_and_moved(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut picture = looked_at(cx, &LINES);
    let middle = picture.space().center();
    picture.drag(middle, middle + point(px(30.), px(0.)));
    assert_eq!((picture.selected(), picture.env.fake.count("ocr")), (None, 0));
    picture.read_text();
    assert_eq!(picture.selected().as_deref(), Some(""));

    let visual = &mut picture.env.visual;
    let (from, to) = (before(visual, LINES[0], 5), before(visual, LINES[1], 3));
    picture.drag(from, to);
    assert_eq!(picture.selected().as_deref(), Some("words here\nand"));
    picture.press("ctrl-c");
    picture.until_copied("words here\nand");
    let on_picture = |picture: &mut Picture| {
        let (placed, marks) = (picture.placed(), marked(&mut picture.env.visual));
        assert_eq!(marks.len(), 2, "a mark on each line");
        part_of(placed, marks[0].origin)
    };
    let (x, y) = on_picture(&mut picture);
    let fitted = picture.placed();
    // Beside the words two presses zoom, and one takes hold of the picture.
    picture.press_times(middle, 2);
    let zoomed = picture.placed();
    assert!(zoomed.size.width > fitted.size.width);
    picture.drag(middle, middle + point(px(0.), px(30.)));
    assert_eq!(picture.placed().origin, zoomed.origin + point(px(0.), px(30.)));
    let (now_x, now_y) = on_picture(&mut picture);
    assert!((now_x - x).abs() < 0.002 && (now_y - y).abs() < 0.002);
    assert_eq!(picture.selected().as_deref(), Some("words here\nand"));
    // Escape lets go of them, and then of Quick Look.
    picture.press("escape");
    assert_eq!(picture.selected().as_deref(), Some(""));
    assert!(picture.env.dialog_open());
    picture.press("escape");
    assert!(!picture.env.dialog_open());
}

#[gpui_kit::test]
fn two_presses_take_a_word_three_a_line_and_ctrl_a_all_of_them(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut picture = looked_at(cx, &LINES);
    picture.read_text();
    let fitted = picture.placed();
    let words = sign(&mut picture.env.visual, LINES[0], 6);
    picture.press_times(words, 2);
    assert_eq!(picture.selected().as_deref(), Some("words"));
    // With Shift it goes on, a word at a time as it was begun.
    let below = sign(&mut picture.env.visual, LINES[1], 5);
    let shift_press = |picture: &mut Picture, at: Point<Pixels>| {
        let visual = &mut picture.env.visual;
        visual.simulate_mouse_down(at, MouseButton::Left, Modifiers::shift());
        visual.simulate_mouse_up(at, MouseButton::Left, Modifiers::shift());
    };
    shift_press(&mut picture, below);
    assert_eq!(picture.selected().as_deref(), Some("words here\nand below"));
    picture.press_times(words, 3);
    assert_eq!(picture.selected().as_deref(), Some(LINES[0]));
    assert_eq!(picture.placed(), fitted, "nothing is zoomed on a word");
    picture.press("ctrl-a");
    assert_eq!(picture.selected(), Some(LINES.join("\n")));
    let and = before(&mut picture.env.visual, LINES[1], 3);
    shift_press(&mut picture, and);
    assert_eq!(picture.selected().as_deref(), Some("some words here\nand"));
    // Copy text copies all of them again, without Windows reading the picture again.
    picture.read_text();
    assert_eq!(picture.env.fake.count("ocr"), 1);
}

/// A press on a word gives the picture the keyboard. While all of it shows, Quick Look's keys go on as before; zoomed in,
/// the arrows move it.
#[gpui_kit::test]
fn quick_looks_keys_work_after_a_press_on_a_word(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut env = setup(cx);
    env.visual.simulate_resize(size(px(1600.), px(1200.)));
    env.open_files("pictures", &[("a.png", &PHOTO), ("b.png", &PHOTO)]);
    env.select("a.png");
    env.look();
    *env.fake.lines.borrow_mut() = vec![LINES[0].into()];
    for name in ["a.png", "b.png"] {
        let view = env.looked_as::<PictureView>();
        let mut picture = Picture { env, view };
        picture.read_text();
        let word = sign(&mut picture.env.visual, LINES[0], 6);
        picture.press_times(word, 2);
        assert_eq!(picture.selected().as_deref(), Some("words"));
        if name == "a.png" {
            picture.press("ctrl-=");
            let zoomed = picture.placed();
            picture.press("down");
            assert!(picture.placed().top() < zoomed.top());
            picture.press("ctrl-0");
        }
        env = picture.env;
        assert_eq!(env.looked_at().as_deref(), Some(name));
        env.press(if name == "a.png" { "right" } else { "space" });
        env.settle();
    }
    assert!(!env.dialog_open(), "Space closed it");
}

#[gpui_kit::test]
fn arabic_in_a_picture_is_selected_from_the_right(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let line = "تقرير ربع سنوي";
    let mut picture = looked_at(cx, &[line]);
    testing::set_rtl(true);
    picture.read_text();
    let visual = &mut picture.env.visual;
    let (from, to) = (before(visual, line, 0), before(visual, line, 5));
    picture.drag(from, to);
    let (selected, marks) = (picture.selected(), marked(&mut picture.env.visual));
    testing::set_rtl(false);
    assert!(from.x > to.x);
    assert_eq!(selected.as_deref(), Some("تقرير"));
    assert!(marks[0].left() < from.x && marks[0].right() > to.x, "{marks:?}");
}

/// The words are forgotten with the picture they were read in, also when Windows is done with them only after that.
#[gpui_kit::test]
fn a_turned_photo_has_no_words_until_it_is_read_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut picture = Picture::photo(cx);
    *picture.env.fake.lines.borrow_mut() = vec!["Invoice".into()];
    let (release, gate) = async_channel::bounded(1);
    for late in [false, true] {
        if late {
            *picture.env.fake.ocr_gate.borrow_mut() = Some(gate.clone());
        }
        picture.click("preview-copy-text");
        assert_eq!(picture.selected().is_some(), !late);
        picture.click("preview-rotate");
        picture
            .env
            .until("it is turned", |env| env.fake.count("rotate") == 1 + usize::from(late));
        picture.env.settle();
        assert_eq!(picture.selected(), None);
    }
    release.try_send(()).expect("the gate opens");
    picture.until_copied("Invoice");
    picture.rest();
    assert_eq!(picture.selected(), None);
}
