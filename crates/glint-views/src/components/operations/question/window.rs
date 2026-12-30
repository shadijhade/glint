//! The windows of the questions, one for each: made over Windows' dialog box as soon as core tells of it, and closed once it
//! has gone. Core keeps each right by its dialog box, and has Windows' seen again when a window isn't there soon.

use super::DeleteQuestion;
use crate::components::operations::WIDTH;
use crate::components::operations::window::{options, over_the_middle};
use crate::frame::Frame;
use crate::kit::prelude::*;
use crate::{core_bridge, interface_size};
use glint_core::fsx::{Unreported, unreported};
use glint_core::operation_window::{self, Question};
use glint_win::delete_question::Answer;
use glint_win::popup;
use glint_win::window::Hwnd;

struct Made {
    /// The dialog box that it is there for.
    question: Hwnd,
    handle: AnyWindowHandle,
    view: Entity<DeleteQuestion>,
}

/// The windows of the questions that wait for an answer.
#[derive(Default)]
struct Questions(Vec<Made>);

impl Global for Questions {}

/// Has a window for each of the `questions`, which are all that wait for an answer now.
pub(in crate::components::operations) fn show(questions: &[Question], cx: &mut App) {
    let is_asked = |made: &Made| questions.iter().any(|question| question.window == made.question);
    let made = &mut cx.default_global::<Questions>().0;
    let gone: Vec<Made> = made.extract_if(.., |made| !is_asked(made)).collect();
    for made in gone {
        // It fails only for one that has gone.
        made.handle.update(cx, |_, window, _| window.remove_window()).ok();
    }
    for question in questions {
        let made = &cx.default_global::<Questions>().0;
        let there = made.iter().find(|made| made.question == question.window);
        if let Some(view) = there.map(|made| made.view.clone()) {
            view.update(cx, |view, cx| view.apply(question, cx));
        } else {
            let made = make(question, cx);
            cx.default_global::<Questions>().0.extend(made);
        }
    }
}

/// Closes them all, for the end of the app. Windows' dialog boxes are seen again then.
pub(in crate::components::operations) fn close(cx: &mut App) {
    if cx.has_global::<Questions>() {
        show(&[], cx);
    }
}

/// Whether `handle` is one of these windows.
pub(in crate::components::operations) fn is_one(cx: &App, handle: AnyWindowHandle) -> bool {
    let questions = cx.try_global::<Questions>();
    questions.is_some_and(|questions| questions.0.iter().any(|made| made.handle == handle))
}

/// Opens the window of `question`, hidden, and has it placed and shown. None where that fails, which the crash log says.
fn make(question: &Question, cx: &mut App) -> Option<Made> {
    let of = question.window;
    let options = options(question.title.clone().into(), cx);
    let opened = open_window(options, cx, |window, cx| {
        interface_size::apply(window, cx);
        cx.new(|_| DeleteQuestion::new(question.clone(), operation_window::answer))
    });
    let opened = opened.and_then(|(handle, view)| {
        let hwnd = handle.update(cx, |_, window, cx| {
            window.on_window_should_close(cx, move |_, _| {
                operation_window::answer(of, Answer::No);
                false
            });
            core_bridge::hwnd_of(window)
        })?;
        Ok((handle, view, hwnd))
    });
    let (handle, view, hwnd) = match opened {
        Ok(opened) => opened,
        Err(error) => {
            glint_core::crash::note(format_args!("couldn't make the window of a question: {error:#}"));
            return None;
        }
    };
    let hwnd = hwnd?;
    Frame::of(cx).give(hwnd);
    let height = view.read(cx).height.get() * 4.;
    core_bridge::post_to_ui(move || place(hwnd, height, of));
    Some(Made {
        question: of,
        handle,
        view,
    })
}

/// Shows the window, `height` logical pixels high, over the middle of the dialog box `of`, which keeps the keyboard.
fn place(hwnd: Hwnd, height: f32, of: Hwnd) {
    // One that has gone has had its answer.
    let Ok(over) = of.rect() else { return };
    if popup::keep_passive(hwnd).is_err() {
        return;
    }
    if let Some(place) = over_the_middle(hwnd, (WIDTH * 4., height), over) {
        unreported(hwnd.show_in(place), Unreported::Cosmetic);
        operation_window::stands_in(of, hwnd);
    }
}
