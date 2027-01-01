//! The window of the copies, moves and deletes that Windows does for Glint, and for other programs where Settings says so:
//! how far each is, with buttons that pause and cancel it. It stands in for Windows' own progress window, and comes and goes
//! by itself (`window.rs`).
//!
//! [`Operations`] is what is in it: a row that the window is moved by, and a card for each operation. Core tells them all
//! at most every 150 ms ([`glint_core::shell::progress`]), and each time replaces the last. What Windows asks about another
//! program's operation is asked in the card (`asked`), and what it asks before one deletes files in a window of its own
//! (`question`).

mod asked;
mod question;
pub(in crate::components) mod window;
mod words;

#[cfg(test)]
mod tests;

pub use window::{close, init, is_operations_window};

use crate::components::sliding_bar::{Ids, Slide, sliding_bar};
use crate::kit::prelude::*;
use crate::t;
use crate::theme::{self, Region};
use asked::{Questions, question_of};
use glint_core::shell::progress::{self, Answer, Doing, Operation, Own, Progress, Stage, What};
use glint_model::num::nearest_f32;
use gpui_kit::{FocusHandle, KeyDownEvent, WindowControlArea};
use std::collections::HashMap;
use std::path::Path;

/// How wide the window is, and how high its rows are, in [`space`]'s units.
const WIDTH: f32 = 110.;
const TITLE: f32 = 9.;
const CARD: f32 = 24.;
const QUESTION: f32 = 12.;
/// The most cards that the window has room for at once. More are scrolled to. Those with a question are higher, and come
/// first then.
const MOST_CARDS: usize = 5;

/// What a button asks of an operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Command {
    Pause(u64),
    Resume(u64),
    Cancel(u64),
    /// This answer to a question about it, and with `for_all` to everything that the same will be asked about.
    Answer {
        id: u64,
        question: u64,
        answer: Answer,
        for_all: bool,
    },
}

impl Command {
    /// Tells core.
    fn send(self) {
        match self {
            Command::Pause(id) => progress::pause(id, true),
            Command::Resume(id) => progress::pause(id, false),
            Command::Cancel(id) => progress::cancel(id),
            Command::Answer {
                id,
                question,
                answer,
                for_all,
            } => progress::answer(id, question, answer, for_all),
        }
    }
}

/// What the window shows: the operations that go on.
pub struct Operations {
    all: Vec<Operation>,
    /// How far each one's bar is.
    slides: HashMap<u64, Slide>,
    /// What is asked about them.
    questions: Questions,
    /// Whether they have all ended. The window shows them for a moment more.
    over: bool,
    /// Whether it asks if all of them are to be cancelled.
    asks: bool,
    /// Where the buttons' commands go: core, and a list of the test's in tests.
    send: Box<dyn Fn(Command)>,
    focus: FocusHandle,
}

impl Operations {
    fn new(send: impl Fn(Command) + 'static, cx: &mut Context<Self>) -> Self {
        Self {
            all: Vec::new(),
            slides: HashMap::new(),
            questions: Questions::default(),
            over: false,
            asks: false,
            send: Box::new(send),
            focus: cx.focus_handle(),
        }
    }

    /// Has the window show core's list of the operations that go on ([`take`](Self::take)).
    fn apply(&mut self, operations: &[Operation], cx: &mut Context<Self>) {
        self.take(operations, cx);
        cx.notify();
    }

    /// Takes core's list of the operations that go on, which nobody hears of. With none, the last ones stay as they were,
    /// all of them done that nobody stopped.
    fn take(&mut self, operations: &[Operation], cx: &App) {
        self.over = operations.is_empty();
        if self.over {
            for one in self.all.iter_mut().filter(|one| one.stage == Stage::Going) {
                let Progress { points, bytes, items } = &mut one.progress;
                for (done, all) in [points, bytes, items] {
                    *done = *all;
                }
                (one.speed, one.left) = (0.0, None);
                if let What::Theirs(theirs) = &mut one.what {
                    theirs.time.clear();
                    theirs.items.clear();
                }
            }
        } else {
            self.all = operations.to_vec();
            if operations.len() > MOST_CARDS {
                // Nobody scrolls to a question that isn't known of.
                self.all.sort_by_key(|one| question_of(one).is_none());
            }
            self.slides.retain(|id, _| operations.iter().any(|one| one.id == *id));
            self.questions.are_about(operations, cx);
        }
        for operation in &self.all {
            let share = nearest_f32(words::share(operation.progress.points).unwrap_or(0.0));
            let slide = self.slides.entry(operation.id).or_insert_with(|| Slide::at(share));
            slide.go_to(share);
        }
        self.asks &= operations.len() > 1;
    }

    /// Someone closes the window: the operation in it is cancelled, as Windows does. Of several it asks first. Says whether
    /// the window may go now. Else it goes once they have ended.
    fn closes(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        match self.all.as_slice() {
            _ if self.over => return true,
            [_, _, ..] => {
                self.asks = true;
                // For the key that takes the question back.
                self.focus.focus(window, cx);
            }
            all => all.iter().for_each(|one| (self.send)(Command::Cancel(one.id))),
        }
        cx.notify();
        false
    }

    fn cancel_all(&mut self, cx: &mut Context<Self>) {
        self.asks = false;
        for operation in &self.all {
            (self.send)(Command::Cancel(operation.id));
        }
        cx.notify();
    }

    fn keep_going(&mut self, cx: &mut Context<Self>) {
        self.asks = false;
        cx.notify();
    }

    /// How high what is in it is, in [`space`]'s units.
    fn height(&self) -> f32 {
        let cards: f32 = self
            .all
            .iter()
            .take(MOST_CARDS)
            .map(|one| self.questions.card_height(one))
            .sum();
        TITLE + cards.max(CARD) + if self.asks { QUESTION } else { 0. }
    }

    /// The row that the window is moved by, and its two buttons.
    fn title_row(&self, cx: &App) -> impl IntoElement + use<> {
        let percent = words::percent(&self.all);
        Region::Window.within(|| {
            let t = theme::tokens(cx);
            first_row("operations-title", t)
                .test_support()
                .window_control_area(WindowControlArea::Drag)
                .child(
                    row_start()
                        .flex_1()
                        .min_w_0()
                        .ps(3.)
                        .gap(space(1.5))
                        .text_size(theme::size::XS)
                        .child(div().font_weight(FontWeight::MEDIUM).child("Glint"))
                        .children(percent.map(|n| div().text_color(t.muted_foreground).child(t!("{n}%", n = n)))),
                )
                .child(frame_button(
                    "operations-minimize",
                    IconName::Minus,
                    WindowControlArea::Min,
                    (t.accent, t.foreground),
                ))
                .child(frame_button(
                    "operations-close",
                    IconName::X,
                    WindowControlArea::Close,
                    (t.destructive, t.destructive_foreground),
                ))
        })
    }

    /// Pause or resume, and cancel.
    fn buttons(&self, operation: &Operation, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (id, key) = (operation.id, key(operation.id));
        // What another program does isn't known but for Windows' words.
        let copies = matches!(&operation.what, What::Own(own) if matches!(own.doing, Doing::Copying | Doing::Moving));
        let waits = self.over || matches!(operation.stage, Stage::Asking | Stage::Stopping);
        // A question that Windows' window asks is answered there.
        let is_asked = operation.stage == Stage::Asking && question_of(operation).is_some();
        let has_cancel = !waits || is_asked && !self.over;
        let toggle = if operation.stage == Stage::Paused {
            Button::new(("operation-resume", key))
                .icon(IconName::Play)
                .accessibility_label(t!("Resume"))
                .tooltip(t!("Resume"))
                .on_click(cx.listener(move |this, _, _, _| (this.send)(Command::Resume(id))))
        } else {
            Button::new(("operation-pause", key))
                .icon(IconName::Pause)
                .accessibility_label(t!("Pause"))
                .tooltip(if copies {
                    t!("Pause: a file half-copied waits where it is")
                } else {
                    t!("Pause")
                })
                .on_click(cx.listener(move |this, _, _, _| (this.send)(Command::Pause(id))))
        };
        let cancel = Button::new(("operation-cancel", key))
            .icon(IconName::X)
            .accessibility_label(t!("Cancel"))
            .tooltip(if copies {
                t!("Cancel: what's copied stays, a file half-copied goes")
            } else {
                t!("Cancel")
            })
            .on_click(cx.listener(move |this, _, _, _| (this.send)(Command::Cancel(id))));
        row_start()
            .flex_none()
            .gap(space(0.5))
            .children([(toggle, !waits), (cancel, has_cancel)].map(|(button, on)| button.ghost().small().disabled(!on)))
    }

    /// What stands before an operation: a sign for what Glint does, and another program's icon for what that one does.
    fn sign(what: &What, key: usize, rem: Pixels, cx: &App) -> AnyElement {
        let t = theme::tokens(cx);
        let place = || div().flex_none().size_4().mt(space(0.5));
        let glyph = |name| place().child(icon(name).size_4().text_color(t.primary));
        let theirs = match what {
            What::Own(Own { doing, .. }) => {
                let name = match doing {
                    Doing::Copying => IconName::Copy,
                    Doing::Moving => IconName::FolderInput,
                    Doing::Recycling | Doing::Deleting => IconName::Trash,
                    Doing::Restoring => IconName::Undo2,
                };
                return glyph(name).into_any_element();
            }
            What::Theirs(theirs) => theirs,
        };
        let sign = match program_icon(theirs.program.as_deref(), space(4.).to_pixels(rem), cx) {
            Some(own) => place().child(own),
            None => glyph(IconName::AppWindow),
        };
        let called = SharedString::from(theirs.called.clone());
        sign.id(("operation-program", key))
            .test_support()
            .when(!called.is_empty(), |sign| {
                sign.tooltip(move |window, cx| tooltip(called.clone(), window, cx))
            })
            .into_any_element()
    }

    /// One operation: what it is and how far, its buttons, its bar, and the item it is at.
    fn card(&self, operation: &Operation, last: bool, rem: Pixels, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = theme::tokens(cx).clone();
        let key = key(operation.id);
        let title = words::title(operation);
        let status = SharedString::from(words::status(operation));
        let line = |high: f32| div().max_w_full().h(space(high)).truncate();
        let head = align_row(2.)
            .items_start()
            .child(Self::sign(&operation.what, key, rem, cx))
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .align_start()
                    .child(line(5.).font_weight(FontWeight::MEDIUM).child(isolate(title.clone())))
                    .child(
                        line(4.)
                            .text_size(theme::size::XS)
                            .text_color(t.muted_foreground)
                            .child(isolate(status.clone())),
                    ),
            )
            .child(self.buttons(operation, cx));
        let slide = self.slides.get(&operation.id).copied().unwrap_or_default();
        let fill = match operation.stage {
            Stage::Paused | Stage::Asking => t.warning,
            Stage::Counting | Stage::Going | Stage::Stopping => t.primary,
        };
        let ids = Ids("operation-progress", "operation-fill", "operation-slide");
        let percent = f64::from(slide.to) * 100.0;
        let question = question_of(operation).cloned();
        let question = question.map(|asked| (self.asked(operation, &asked, rem, cx), asked.id));
        let measured = question.as_ref().map(|(_, id)| self.questions.measures(*id, rem, cx));
        // Its line is there before it is at an item, so that nothing moves.
        let current = question.is_none().then(|| {
            line(4.)
                .text_size(theme::size::XXS)
                .text_color(t.muted_foreground)
                .children(words::at(operation).map(isolate))
        });
        let said = match &operation.what {
            What::Theirs(theirs) if !theirs.called.is_empty() => format!("{}: {title}. {status}", theirs.called),
            What::Own(_) | What::Theirs(_) => format!("{title}. {status}"),
        };
        col()
            .id(("operation", key))
            .role(Role::ListItem)
            .aria_label(SharedString::from(said))
            .test_support()
            .relative()
            .flex_none()
            .map(|card| {
                if question.is_some() {
                    card.py(space(2.5))
                } else {
                    card.h(space(CARD)).justify_center()
                }
            })
            .gap(space(1.5))
            .px(space(3.))
            .when(!last, |card| card.border_b_1().border_color(t.border))
            .child(head)
            .child(sliding_bar(&ids, key, &title, percent, slide, fill, cx))
            .children(current)
            .children(question.map(|(asked, _)| asked))
            .children(measured.flatten())
    }

    /// Whether all of them are to be cancelled, asked when someone closes the window with several in it.
    fn question(cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = theme::tokens(cx);
        // For translators: asked when someone closes the window that shows several copies, moves and deletes.
        let question = t!("Cancel all of them?");
        row_start()
            .id("operations-question")
            .tells(Role::Alert, question.clone())
            .test_support()
            .flex_none()
            .h(space(QUESTION))
            .gap(space(2.))
            .px(space(3.))
            .border_t_1()
            .border_color(t.border)
            .bg(t.warning.opacity(0.1))
            .child(div().flex_1().min_w_0().truncate().child(question))
            .child(
                Button::new("operations-keep")
                    .outline()
                    .small()
                    // For translators: the other answer to "Cancel all of them?".
                    .label(t!("Keep going"))
                    .on_click(cx.listener(|this, _, _, cx| this.keep_going(cx))),
            )
            .child(
                Button::new("operations-cancel-all")
                    .danger()
                    .small()
                    .label(t!("Cancel all"))
                    .on_click(cx.listener(|this, _, _, cx| this.cancel_all(cx))),
            )
    }
}

/// The first row of a window, under its `id`.
pub(in crate::components) fn first_row(id: &'static str, t: &theme::Tokens) -> Stateful<Div> {
    row_start()
        .id(id)
        .flex_none()
        .h(space(TITLE))
        .bg(t.chrome)
        .text_color(t.foreground)
        .border_b_1()
        .border_color(t.stroke)
}

/// A button at the end of a window's first row that Windows takes for its own one of that `area`. While the mouse is on it
/// it has the first of the `hovered` colors, and its glyph the second.
pub(in crate::components) fn frame_button(
    id: &'static str,
    glyph: IconName,
    area: WindowControlArea,
    hovered: (Hsla, Hsla),
) -> impl IntoElement {
    div()
        .id(id)
        .test_support()
        .window_control_area(area)
        // The row behind it is the window's caption, which Windows would be told of in the place of the button.
        .block_mouse_except_scroll()
        .flex()
        .flex_none()
        .h_full()
        .w(space(11.))
        .items_center()
        .justify_center()
        .hover(move |button| button.bg(hovered.0).text_color(hovered.1))
        .child(icon(glyph).size_4())
}

/// The icon of `program` in a square `across` wide. None for one without, and until it was read.
pub(in crate::components) fn program_icon(program: Option<&Path>, across: Pixels, cx: &App) -> Option<Div> {
    let own = crate::art::of_program(program?, across, cx)?;
    let picture = img(own.picture).max_w(across).max_h(across);
    Some(
        div()
            .flex()
            .flex_none()
            .size(across)
            .items_center()
            .justify_center()
            .child(picture),
    )
}

/// The ids of what belongs to an operation carry its number.
fn key(id: u64) -> usize {
    usize::try_from(id).unwrap_or(usize::MAX)
}

impl Render for Operations {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let rem = window.rem_size();
        let last = self.all.len().saturating_sub(1);
        let all = std::mem::take(&mut self.all);
        let cards: Vec<_> = all
            .iter()
            .enumerate()
            .map(|(at, operation)| self.card(operation, at == last, rem, cx).into_any_element())
            .collect();
        self.all = all;
        col()
            .id("operations")
            .track_focus(&self.focus)
            .size_full()
            .overflow_hidden()
            .bg(t.background)
            .text_color(t.foreground)
            .text_size(theme::size::SM)
            .text_start()
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if this.asks && event.keystroke.key == "escape" && !event.keystroke.modifiers.modified() {
                    this.keep_going(cx);
                }
            }))
            .child(self.title_row(cx))
            .child(
                col()
                    .id("operations-list")
                    .role(Role::List)
                    .aria_label(t!("Jobs"))
                    .test_support()
                    .flex_1()
                    .min_h_0()
                    .children(cards)
                    .overflow_y_scrollbar(),
            )
            .when(self.asks, |all| all.child(Self::question(cx)))
    }
}
