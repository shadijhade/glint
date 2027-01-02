//! Tests of what is in the window of a question, headless: no dialog box of Windows' is there.

use super::*;
use crate::components::operations::window::room_for;
use crate::state;
use crate::testing::{self, by_id, click, click_label, has, has_id, role_of};
use glint_model::store::FontSize;
use gpui_kit::{TestAppContext, VisualTestContext};
use std::cell::RefCell;

/// What a program asks before it deletes one file.
fn of_one_file() -> Question {
    Question {
        window: Hwnd::from_raw(0x1234),
        program: None,
        called: "Google Chrome".into(),
        about: About::File,
        title: "Delete File".into(),
        text: "Are you sure you want to permanently delete this file?".into(),
        item: "trip.jpg".into(),
        details: vec!["Type: JPG File".into(), "Size: 195 KB".into()],
        yes: "&Yes".into(),
        no: "&No".into(),
        keyboard_on: Some(Answer::Yes),
    }
}

/// The answers that were given.
type Given = Rc<RefCell<Vec<(isize, Answer)>>>;

fn open(cx: &mut TestAppContext, question: Question) -> (VisualTestContext, Entity<DeleteQuestion>, Given) {
    cx.update(testing::init);
    let given = Given::default();
    let to = given.clone();
    let (visual, view) = testing::open_window(cx, move |_, cx| {
        let give = move |window: Hwnd, answer| to.borrow_mut().push((window.raw(), answer));
        cx.new(|_| DeleteQuestion::new(question, give))
    });
    (visual, view, given)
}

fn tell(visual: &mut VisualTestContext, view: &Entity<DeleteQuestion>, question: &Question) {
    visual.update(|_, cx| view.update(cx, |view, cx| view.apply(question, cx)));
    visual.run_until_parked();
}

#[gpui_kit::test]
fn it_says_what_windows_does_and_an_answer_goes_to_the_dialog_box(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _, given) = open(cx, of_one_file());
    assert_eq!(role_of(&mut visual, "Delete File"), Some(Role::AlertDialog));
    for label in ["Yes", "No"] {
        assert_eq!(role_of(&mut visual, label), Some(Role::Button));
        click_label(&mut visual, label);
    }
    click(&mut visual, "delete-question-close");
    assert!(!has(&mut visual, "&Yes"), "the key is not part of the word");
    let window = of_one_file().window.raw();
    assert_eq!(given.borrow()[..2], [(window, Answer::Yes), (window, Answer::No)]);
}

#[gpui_kit::test]
fn the_ring_is_on_the_button_that_the_dialog_box_has_the_keyboard_on(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, view, _) = open(cx, of_one_file());
    for (keyboard_on, button) in [
        (Some(Answer::Yes), "delete-question-yes"),
        (Some(Answer::No), "delete-question-no"),
    ] {
        let question = Question {
            keyboard_on,
            ..of_one_file()
        };
        tell(&mut visual, &view, &question);
        let ring = by_id(&mut visual, "delete-question-keyboard").bounds();
        let button = by_id(&mut visual, button).bounds();
        assert!(ring.contains(&button.origin) && ring.contains(&button.bottom_right()));
    }
    let nowhere = Question {
        keyboard_on: None,
        ..of_one_file()
    };
    tell(&mut visual, &view, &nowhere);
    assert!(!has_id(&mut visual, "delete-question-keyboard"));
}

#[gpui_kit::test]
fn the_window_is_as_high_as_what_is_in_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let several = Question {
        about: About::Several,
        text: "Are you sure you want to permanently delete these 3 items?".into(),
        item: String::new(),
        details: Vec::new(),
        ..of_one_file()
    };
    let long = Question {
        text: ["Windows or another program may no longer work correctly."; 4].join(" "),
        ..several.clone()
    };
    let long_name = Question {
        item: format!("{}.jpg", "a_name_without_a_space_".repeat(4)),
        ..of_one_file()
    };
    let (mut visual, view, _) = open(cx, several.clone());
    // Bug (#223): the window had the same size at every text size, and a larger text was cut off.
    for text in [FontSize::Medium, FontSize::Small, FontSize::Large, FontSize::ExtraLarge] {
        let (wide, rem) = visual.update(|_, cx| {
            state::update(cx, |settings| settings.font_size = text);
            (room_for(0., cx).0, f32::from(theme::rem_size(cx)))
        });
        visual.simulate_resize(size(px(wide), px(900.)));
        let [several, one, long, long_name] = [&several, &of_one_file(), &long, &long_name].map(|question| {
            tell(&mut visual, &view, question);
            let last = by_id(&mut visual, "delete-question-yes").bounds().bottom_right();
            let (_, high) = view.read_with(&visual, |view, cx| room_for(view.height.get(), cx));
            // There is as much room under the last row as beside it.
            let room = [wide - f32::from(last.x), high - f32::from(last.y)];
            assert!(
                room.iter().all(|room| (room - rem).abs() < 1.),
                "{text:?}: {room:?} of {high}"
            );
            high
        });
        assert!(several < long && several < one, "{several} {one} {long}");
        assert!(
            long_name > one + 10.,
            "{one} {long_name}: its name has more than one row"
        );
    }
}
