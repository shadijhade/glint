//! The strip at the foot of a window that answers another program's Open, Save As or folder dialog
//! ([`file_dialog`](crate::platform::file_dialog)), where every other window has its dock.
//!
//! It has the name box with the kinds of file beside it (`kinds`), the controls that the program put in its dialog
//! (`controls`), and the buttons that end it. The box and the list are kept in step (`naming`), so what is highlighted
//! is what the main button takes. The answer goes to the program's own dialog, which waits out of sight behind this
//! window (`answering`). Once it is done with, the strip says how ([`AnswerBarEvent::Done`]), and the window closes.

mod answering;
mod asking;
mod controls;
mod draw;
mod kinds;
mod naming;
#[cfg(test)]
mod tests;

use crate::components::menus::Dropdown;
use crate::explorer::{Explorer, ExplorerEvent, Request, explorer};
use crate::kit::prelude::*;
use crate::state::UiState;
pub use asking::Asking;
pub use draw::title_of;

use answering::{Aside, Step};
use controls::Controls;
use glint_core::file_dialog::Asked;
use glint_model::file_dialog::{Answer, Wants};
use kinds::Kinds;
use naming::Naming;
use std::cell::Cell;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::rc::Rc;

actions!(
    glint_answer,
    [
        /// Down in the name box: the files take the keyboard.
        ToFiles,
        /// Escape: back to the name from a question, and otherwise the dialog is cancelled.
        GiveUp,
        /// The name box takes the keyboard, from anywhere in the window.
        FocusName,
    ]
);

/// How a dialog ends.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Done {
    /// The program has its answer.
    Answered {
        /// The folder the answer is in. `None` for a web address.
        folder: Option<PathBuf>,
    },
    /// Nothing was chosen.
    Cancelled,
    /// Windows' own dialog is used in its place.
    Left {
        /// From now on as well, whenever this program asks.
        always: bool,
    },
}

/// What the strip asks of its window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AnswerBarEvent {
    /// The dialog is done with: the window closes.
    Done(Done),
    /// The files take the keyboard.
    FocusFiles,
    /// The settings of file dialogs are to open.
    Settings,
}

/// The strip.
pub struct AnswerBar {
    explorer: Entity<Explorer>,
    asked: Asked,
    naming: Naming,
    kinds: Kinds,
    controls: Controls,
    step: Step,
    /// What the dialog is to be told yet.
    asides: VecDeque<Aside>,
    /// The answer that the dialog was given last, which it may still take.
    given: Option<Answer>,
    /// The folder that the dialog itself shows, as far as it is known.
    dialog_in: Option<PathBuf>,
    /// The menu under the three dots.
    more: Dropdown,
    /// The button of the question that changes nothing, where the keyboard starts.
    no: FocusHandle,
    /// How high the lines of the strip were drawn, for the question that takes their place.
    height: Rc<Cell<Pixels>>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<AnswerBarEvent> for AnswerBar {}

impl AnswerBar {
    /// The strip for what a program `asked`. The explorer lists what the dialog asks for from now on.
    pub fn new(asked: Asked, window: &mut Window, cx: &mut Context<Self>) -> Self {
        bind_keys(cx);
        let explorer = explorer(cx);
        let kinds = Kinds::new(&asked, window, cx);
        explorer.update(cx, |explorer, cx| {
            explorer.set_choosing(kinds.choosing(asked.wants), cx);
        });
        let naming = Naming::new(&asked, window, cx);
        let subscriptions = vec![
            cx.subscribe_in(&naming.input, window, Self::on_name),
            cx.observe_in(&naming.input, window, |this, _, _, cx| this.naming.caret_moved(cx)),
            cx.subscribe_in(&kinds.list, window, Self::on_kind),
            cx.subscribe_in(&explorer, window, Self::on_explorer),
            // The preview pane is one of the settings.
            cx.observe_global::<UiState>(|_, cx| cx.notify()),
        ];
        let mut this = Self {
            explorer,
            naming,
            kinds,
            controls: Controls::default(),
            step: Step::Naming,
            asides: VecDeque::new(),
            given: None,
            dialog_in: asked.folder.clone(),
            more: Dropdown::default(),
            no: cx.focus_handle().tab_stop(true),
            height: Rc::new(Cell::new(px(0.))),
            asked,
            _subscriptions: subscriptions,
        };
        let controls = this.asked.controls.clone();
        this.controls.show(controls, window, cx);
        this.follow(window, cx);
        this
    }

    /// Puts the keyboard in the name box, with the name selected: without its extension when a file is saved.
    pub fn focus_name(&self, window: &mut Window, cx: &mut App) {
        self.naming.focus(self.asked.wants, window, cx);
    }

    /// The name box, for the tests of the window that holds the strip.
    #[cfg(any(test, feature = "test-support"))]
    #[must_use]
    pub fn name_input(&self) -> &Entity<InputState> {
        &self.naming.input
    }

    /// Ends it without an answer, as closing the window does.
    pub fn cancel(&mut self, cx: &mut Context<Self>) {
        cx.emit(AnswerBarEvent::Done(Done::Cancelled));
    }

    /// How the dialog ended when it has gone on its own: with the answer it was given, or without one.
    #[must_use]
    pub fn ended(&self) -> Done {
        self.given.as_ref().map_or(Done::Cancelled, |given| Done::Answered {
            folder: given.folder().map(std::path::Path::to_path_buf),
        })
    }

    /// The files that the program has from its answer: the ones it opens, or what the one it saves can be named
    /// ([`Answer::files`]). None before it has an answer, and for a folder or a web address.
    #[must_use]
    pub fn given_files(&self) -> Vec<PathBuf> {
        let kind = self.kinds.of_names(self.asked.wants);
        self.given.as_ref().map_or_else(Vec::new, |given| given.files(kind))
    }

    /// Whether `pressed` is the key of the main button, its underlined letter with Alt, which then is pressed.
    pub fn takes_key(&mut self, pressed: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let alt_alone = pressed.modifiers.alt && pressed.modifiers.number_of_modifiers() == 1;
        let is_its = alt_alone
            && self.asked.button.key.is_some_and(|letter| {
                // On a keyboard with other letters the key is named by a Latin one.
                let typed = pressed.key_char.as_deref().unwrap_or_default();
                [&*pressed.key, typed]
                    .into_iter()
                    .any(|key| key.to_lowercase().chars().eq([letter]))
            });
        if is_its {
            self.press(window, cx);
        }
        is_its
    }

    /// The dialog is done with, but what was started in this window still copies or moves: it stays until that is done,
    /// and says so.
    pub fn wait_to_close(&mut self, cx: &mut Context<Self>) {
        self.step = Step::Closing;
        self.asides.clear();
        cx.notify();
    }

    fn on_explorer(
        &mut self,
        _: &Entity<Explorer>,
        event: &ExplorerEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            ExplorerEvent::SelectionChanged(_)
            | ExplorerEvent::RowsChanged(_)
            | ExplorerEvent::ListingChanged { .. }
            | ExplorerEvent::TabChanged(_)
            | ExplorerEvent::TabsChanged => self.follow(window, cx),
            ExplorerEvent::ViewChanged(_) => cx.notify(),
            ExplorerEvent::Request(Request::Choose { files }) => self.choose(files.clone(), window, cx),
            ExplorerEvent::Request(Request::EveryKind) => self.show_every_file(window, cx),
            _ => {}
        }
    }

    fn on_name(&mut self, _: &Entity<InputState>, event: &InputEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            InputEvent::Change => self.typed(window, cx),
            InputEvent::PressEnter { .. } => self.press(window, cx),
            InputEvent::Focus | InputEvent::Blur => {}
        }
    }

    /// Whether a file is saved, and not one opened or a folder chosen.
    fn saves(&self) -> bool {
        self.asked.wants == Wants::Save
    }
}

/// Marks that the keys are bound in this app.
struct Bound;

impl Global for Bound {}

/// Binds the strip's own keys, once per app. They name the strip's contexts first, so they win over what a text box
/// makes of Down and Escape, and over the list's own Alt+N. `FileDialog` is what the window itself is called.
fn bind_keys(cx: &mut App) {
    if cx.has_global::<Bound>() {
        return;
    }
    cx.set_global(Bound);
    cx.bind_keys([
        KeyBinding::new("down", ToFiles, Some("AnswerName > Input")),
        KeyBinding::new("escape", GiveUp, Some("AnswerBar")),
        KeyBinding::new("escape", GiveUp, Some("AnswerBar > Input")),
        KeyBinding::new("alt-n", FocusName, Some("FileDialog")),
        KeyBinding::new("alt-n", FocusName, Some("FileDialog > FileList")),
    ]);
}
