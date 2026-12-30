//! Glint's window in the place of the dialog box in which Windows asks before another program deletes files.
//!
//! What it says is Windows'. The dialog box is still there, shows nothing and has the keyboard
//! ([`glint_core::operation_window::Question`]), so nothing here takes the keyboard. The button that has it there is drawn as
//! the one that does, and what is pressed here is pressed there.

mod window;

#[cfg(test)]
mod tests;

pub(super) use window::{close, is_one, show};

use super::{TITLE, first_row, frame_button, program_icon};
use crate::components::file_grid::thumbnail::Face;
use crate::kit::isolate_name;
use crate::kit::prelude::*;
use crate::theme::{self, Region};
use glint_core::operation_window::Question;
use glint_model::file_dialog::Label;
use glint_model::file_types::folder_kind;
use glint_win::delete_question::{About, Answer};
use glint_win::window::Hwnd;
use gpui_kit::{WindowControlArea, canvas};
use std::cell::Cell;
use std::rc::Rc;

/// How large the picture of the item is, and how wide a button is at the least.
const PICTURE: f32 = 10.;
const BUTTON: f32 = 22.;

/// What the window shows: one question.
pub(super) struct DeleteQuestion {
    question: Question,
    /// How high what is in it was when it was last drawn, in [`space`]'s units. The window is made as high as that.
    height: Rc<Cell<f32>>,
    /// Where an answer goes: core, and a list of the test's in tests.
    send: Box<dyn Fn(Hwnd, Answer)>,
}

impl DeleteQuestion {
    fn new(question: Question, send: impl Fn(Hwnd, Answer) + 'static) -> Self {
        Self {
            question,
            height: Rc::default(),
            send: Box::new(send),
        }
    }

    /// Takes the question as it is now.
    fn apply(&mut self, question: &Question, cx: &mut Context<Self>) {
        if self.question != *question {
            self.question = question.clone();
            cx.notify();
        }
    }

    /// The first row: what Windows calls the question, and the button that says No to it, as closing the dialog box does.
    fn first_row(&self, cx: &App) -> impl IntoElement + use<> {
        Region::Window.within(|| {
            let t = theme::tokens(cx);
            let title = isolate(self.question.title.clone());
            first_row("delete-question-title", t)
                .test_support()
                .child(
                    row_start()
                        .flex_1()
                        .min_w_0()
                        .ps(3.)
                        .gap(space(1.5))
                        .text_size(theme::size::XS)
                        .child(icon(IconName::Trash).size_4().flex_none().text_color(t.destructive))
                        .child(div().min_w_0().truncate().font_weight(FontWeight::MEDIUM).child(title)),
                )
                .child(frame_button(
                    "delete-question-close",
                    IconName::X,
                    WindowControlArea::Close,
                    (t.destructive, t.destructive_foreground),
                ))
        })
    }

    /// The one item that is to be deleted: its picture, its name, and what Windows knows of it.
    fn item(&self, rem: Pixels, cx: &App) -> Option<Div> {
        let question = &self.question;
        if question.item.is_empty() {
            return None;
        }
        let t = theme::tokens(cx);
        let across = space(PICTURE).to_pixels(rem);
        let picture = match question.about {
            About::Folder => crate::art::kind(folder_kind(), across, cx),
            About::File | About::Item | About::Several => {
                Face::named(&question.item, across, cx).drawn(across, false, cx)
            }
        };
        let details = question.details.iter().map(|line| {
            div()
                .max_w_full()
                .truncate()
                .text_size(theme::size::XS)
                .text_color(t.muted_foreground)
                .child(isolate(line.clone()))
        });
        // Whoever answers has to see which file it is.
        let name = div()
            .max_w_full()
            .text_ellipsis()
            .line_clamp(3)
            .font_weight(FontWeight::MEDIUM)
            .child(isolate_name(question.item.clone()));
        Some(
            row_start()
                .items_start()
                .gap(space(3.))
                .p(space(2.5))
                .rounded(theme::size::RADIUS)
                .border_1()
                .border_color(t.border)
                .child(div().flex_none().child(picture))
                .child(col().flex_1().min_w_0().align_start().child(name).children(details)),
        )
    }

    /// The button of `answer`, with a ring where the dialog box has the keyboard on it.
    fn button(&self, answer: Answer, t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (id, label) = match answer {
            Answer::Yes => ("delete-question-yes", &self.question.yes),
            Answer::No => ("delete-question-no", &self.question.no),
        };
        let has_keyboard = self.question.keyboard_on == Some(answer);
        let button = Button::new(id)
            .label(Label::read(label).text)
            .min_w(space(BUTTON))
            .on_click(cx.listener(move |this, _, _, _| (this.send)(this.question.window, answer)));
        div()
            .relative()
            .child(match answer {
                Answer::Yes => button.danger(),
                Answer::No => button.outline(),
            })
            .when(has_keyboard, |button| {
                button.child(
                    div()
                        .id("delete-question-keyboard")
                        .test_support()
                        .absolute()
                        .inset(px(-3.))
                        .rounded(theme::size::RADIUS)
                        .border_2()
                        .border_color(t.ring),
                )
            })
    }

    /// Everything under the first row.
    fn content(&self, rem: Pixels, cx: &mut Context<Self>) -> Div {
        let t = theme::tokens(cx).clone();
        let question = &self.question;
        let across = space(4.).to_pixels(rem);
        let program = row_start()
            .flex_1()
            .min_w_0()
            .gap(space(1.5))
            .text_size(theme::size::XS)
            .text_color(t.muted_foreground)
            .children(program_icon(question.program.as_deref(), across, cx))
            .child(div().min_w_0().truncate().child(isolate(question.called.clone())));
        col()
            .gap(space(3.))
            .p(space(4.))
            .child(div().child(isolate(question.text.clone())))
            .children(self.item(rem, cx))
            .child(
                row_start()
                    .gap(space(2.5))
                    .child(program)
                    .children([Answer::No, Answer::Yes].map(|answer| self.button(answer, &t, cx).into_any_element())),
            )
    }
}

impl Render for DeleteQuestion {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rem = window.rem_size();
        let t = theme::tokens(cx).clone();
        let height = self.height.clone();
        let measured = canvas(
            move |drawn, _, _| height.set(TITLE + drawn.size.height / space(1.).to_pixels(rem)),
            |_, (), _, _| {},
        );
        col()
            .id("delete-question")
            .role(Role::AlertDialog)
            .aria_label(SharedString::from(self.question.title.clone()))
            .aria_description(SharedString::from(self.question.text.clone()))
            .test_support()
            .size_full()
            .overflow_hidden()
            .bg(t.background)
            .text_color(t.foreground)
            .text_size(theme::size::SM)
            .text_start()
            .child(self.first_row(cx))
            .child(
                self.content(rem, cx)
                    .relative()
                    .flex_none()
                    .child(measured.absolute().inset_0()),
            )
    }
}
