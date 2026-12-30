//! What Windows asks about another program's operation, such as what to do with files whose names are taken, asked in the
//! operation's card in the place of Windows' window.
//!
//! What it says is Windows', and an answer goes there ([`glint_core::shell::progress::answer`]). Core has Windows' window
//! ask it after all when this one doesn't say soon that it does ([`glint_core::operation_window::is_asked_in`]).

use super::{CARD, Command, Operations, key};
use crate::components::file_grid::thumbnail::Face;
use crate::kit::isolate_name;
use crate::kit::prelude::*;
use crate::t;
use crate::theme;
use glint_core::shell::progress::{Answer, Asked, Operation, Stage, What};
use glint_model::file_types::folder_kind;
use gpui_kit::canvas;
use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;

/// How large the picture of the item is, in [`space`]'s units.
const PICTURE: f32 = 8.;

/// What is asked about `operation` in its card.
pub(super) fn question_of(operation: &Operation) -> Option<&Asked> {
    match &operation.what {
        What::Theirs(theirs) => theirs.question.as_ref(),
        What::Own(_) => None,
    }
}

/// The questions that the window asks, by their numbers.
#[derive(Default)]
pub(super) struct Questions(HashMap<u64, Open>);

/// What only this window knows of a question.
struct Open {
    /// The operation that it is about.
    operation: u64,
    /// Whether the answer is to be for everything that the same is asked about.
    for_all: bool,
    /// Whether it has had its answer, which takes Windows a moment to take.
    is_answered: bool,
    /// How high its card was when it was last drawn, in [`space`]'s units. Until then as high as the one before, as the
    /// same is often asked again, and zero for the first.
    height: Rc<Cell<f32>>,
    focus: FocusHandle,
}

impl Open {
    fn new(operation: u64, height: f32, cx: &App) -> Self {
        Self {
            operation,
            for_all: false,
            is_answered: false,
            height: Rc::new(Cell::new(height)),
            focus: cx.focus_handle(),
        }
    }
}

impl Questions {
    /// Takes up those about `operations`, and forgets the others.
    pub(super) fn are_about(&mut self, operations: &[Operation], cx: &App) {
        let mut before = std::mem::take(&mut self.0);
        for (operation, asked) in operations.iter().filter_map(|one| Some((one.id, question_of(one)?))) {
            let open = before.remove(&asked.id).unwrap_or_else(|| {
                let last = before.values().find(|open| open.operation == operation);
                Open::new(operation, last.map_or(0., |open| open.height.get()), cx)
            });
            self.0.insert(asked.id, open);
        }
    }

    /// How high the card of `operation` is, in [`space`]'s units.
    pub(super) fn card_height(&self, operation: &Operation) -> f32 {
        let open = question_of(operation).and_then(|asked| self.0.get(&asked.id));
        open.map_or(CARD, |open| open.height.get().max(CARD))
    }

    /// What is laid over the card in which the question `id` is, to measure it. The window is made as high as that is in the
    /// frame after.
    pub(super) fn measures(&self, id: u64, rem: Pixels, cx: &Context<Operations>) -> Option<impl IntoElement + use<>> {
        let (height, view) = (self.0.get(&id)?.height.clone(), cx.entity_id());
        let measured = canvas(
            move |card, window, _| {
                let high = card.size.height / space(1.).to_pixels(rem);
                if (height.replace(high) - high).abs() > 0.01 {
                    window.on_next_frame(move |_, cx| cx.notify(view));
                }
            },
            |_, (), _, _| {},
        );
        Some(measured.absolute().inset_0())
    }
}

/// What is on the button of `answer`.
fn label(answer: Answer) -> SharedString {
    match answer {
        Answer::Replace => t!("Replace"),
        // For translators: a button that leaves out a file whose name is taken, or that another program has open.
        Answer::Skip => t!("Skip"),
        Answer::Compare => t!("Compare"),
        Answer::TryAgain => t!("Try again"),
        Answer::Cancel => t!("Cancel"),
    }
}

impl Operations {
    /// Puts the keyboard on `question` for someone who comes to the window, unless something in it has it. The answers are a
    /// Tab away, so that no key that was meant for another window gives one.
    pub(super) fn turns_to(&self, question: u64, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(open) = self.questions.0.get(&question)
            && window.focused(cx).is_none()
        {
            open.focus.focus(window, cx);
        }
    }

    /// Someone has answered `question` about the operation `id`. Nothing else is taken for an answer until Windows has it.
    fn answer(&mut self, id: u64, question: u64, answer: Answer, cx: &mut Context<Self>) {
        let Some(open) = self.questions.0.get_mut(&question) else {
            return;
        };
        if !std::mem::replace(&mut open.is_answered, true) {
            let for_all = open.for_all;
            (self.send)(Command::Answer {
                id,
                question,
                answer,
                for_all,
            });
            cx.notify();
        }
    }

    /// What is `asked` about `operation`: Windows' words for it, the item, and a button for each answer.
    pub(super) fn asked(
        &self,
        operation: &Operation,
        asked: &Asked,
        rem: Pixels,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let t = theme::tokens(cx).clone();
        let (id, key, question) = (operation.id, key(operation.id), asked.id);
        let open = self.questions.0.get(&question);
        let waits = !self.over && operation.stage == Stage::Asking;
        let is_answered = !waits || open.is_none_or(|open| open.is_answered);
        let buttons = asked.answers.iter().enumerate().map(|(at, &answer)| {
            let button = Button::new(button_id(answer, key))
                .small()
                .label(label(answer))
                .disabled(is_answered)
                .on_click(cx.listener(move |this, _, _, cx| this.answer(id, question, answer, cx)));
            // The first is the one that the question leans to.
            if at == 0 { button.primary() } else { button.outline() }
        });
        let buttons: Vec<Button> = buttons.collect();
        let for_all = asked.for_all.then(|| {
            Checkbox::new(("operation-for-all", key))
                // For translators: a box to tick beside the answers to a question about a file, such as Skip.
                .label(t!("Do this for all"))
                .checked(open.is_some_and(|open| open.for_all))
                .disabled(is_answered)
                .on_click(cx.listener(move |this, checked: &bool, _, cx| {
                    if let Some(open) = this.questions.0.get_mut(&question) {
                        open.for_all = *checked;
                        cx.notify();
                    }
                }))
        });
        let lines = asked.text.lines().map(str::trim).filter(|line| !line.is_empty());
        let words: Vec<Div> = lines.map(|line| div().child(isolate(line.to_owned()))).collect();
        // Windows' words don't say which file it is where that has a line of its own.
        let said = if asked.item.is_empty() {
            asked.text.clone()
        } else {
            format!("{}\n{}", asked.text, asked.item)
        };
        col()
            .id(("operation-question", key))
            .when_some(open, |question, open| question.track_focus(&open.focus))
            .tells(Role::Alert, said)
            .test_support()
            .gap(space(2.))
            .p(space(2.5))
            .rounded(theme::size::RADIUS)
            .border_1()
            .border_color(t.warning.opacity(0.4))
            .bg(t.warning.opacity(0.1))
            .text_size(theme::size::XS)
            .children(words)
            .children(Self::item(asked, rem, cx))
            .child(
                row_start()
                    .flex_wrap()
                    .gap(space(1.5))
                    .children(buttons)
                    .children(for_all),
            )
    }

    /// The item that is `asked` about: its picture, its name, and what Windows knows of it.
    fn item(asked: &Asked, rem: Pixels, cx: &App) -> Option<Div> {
        if asked.item.is_empty() {
            return None;
        }
        let t = theme::tokens(cx);
        let across = space(PICTURE).to_pixels(rem);
        let picture = if asked.is_folder {
            crate::art::kind(folder_kind(), across, cx)
        } else {
            Face::named(&asked.item, across, cx).drawn(across, false, cx)
        };
        let details = asked.details.iter().map(|line| {
            div()
                .max_w_full()
                .truncate()
                .text_color(t.muted_foreground)
                .child(isolate(line.clone()))
        });
        // Whoever answers has to see which file it is.
        let name = div()
            .max_w_full()
            .text_ellipsis()
            .line_clamp(3)
            .font_weight(FontWeight::MEDIUM)
            .child(isolate_name(asked.item.clone()));
        Some(
            row_start()
                .items_start()
                .gap(space(2.5))
                .child(div().flex_none().child(picture))
                .child(col().flex_1().min_w_0().align_start().child(name).children(details)),
        )
    }
}

/// The id of the button of `answer` in the card with the number `key`.
fn button_id(answer: Answer, key: usize) -> (&'static str, usize) {
    let button = match answer {
        Answer::Replace => "operation-replace",
        Answer::Skip => "operation-skip",
        Answer::Compare => "operation-compare",
        Answer::TryAgain => "operation-try-again",
        Answer::Cancel => "operation-answer-cancel",
    };
    (button, key)
}
