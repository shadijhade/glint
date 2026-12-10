//! Glint's own drop target and drag-out on GPUI windows.
//!
//! It takes the place of GPUI's own target, through glint-win's drop target (`glint_win::window::drop`).
//! GPUI's own target only hands over paths and always copies; Glint's decides the effect itself (copy by default, Shift
//! moves, Alt or Ctrl+Shift makes a shortcut, the Recycle Bin always moves), shows the words on the dragged picture
//! ("Move to Documents") as File Explorer does, and tells the UI.
//!
//! OLE calls the target on the UI thread and needs an answer at once, so the
//! target never waits for GPUI:
//!
//! - It sends typed [`DropEvent`]s (paths, the effect, the pointer in the window's *logical* pixels) down an
//!   unbounded channel that a GPUI task reads ([`DropTarget::events`]).
//! - The views decide what is under the pointer (a folder row, a tab, the address bar) and say so through
//!   [`DropAnswers::set`] when they handle an `Enter` or `Over`. The target keeps the last [`Answer`] and uses it for
//!   the next callback, so the effect lags the pointer by one step at most.
//!
//! Drag-out is [`start_drag_out`]. It hands glint-core's `shell::start_drag` (the shell's data object, the drag
//! picture, `SHDoDragDrop`) to the UI thread through `core_bridge::post_to_ui`, so its modal loop runs from
//! the message pump and never inside a GPUI callback.

use crate::kit::prelude::{Notification, WindowExt as _};
use crate::unheard::{Unheard, unheard};
use crate::{core_bridge, t};
use glint_core::host::async_runtime::{self, JoinError};
use glint_win::CallError;
use glint_win::shell::drag::DropEffect as Effects;
use glint_win::window::drop::{Description, Drag, DropHandler, DropIcon, DropTarget as Registration, Keys, Reply};
use glint_win::window::{Hwnd, Point};
use gpui_kit::{App, Window};
use std::borrow::BorrowMut;
use std::cell::Cell;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use windows::Win32::Foundation::HWND;

/// What a drop does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DropEffect {
    /// Nothing can be dropped here.
    #[default]
    None,
    /// Copy the files in.
    Copy,
    /// Move the files in.
    Move,
    /// Make shortcuts to the files.
    Link,
}

impl DropEffect {
    /// The effect as glint-win names it.
    fn to_win(self) -> Effects {
        match self {
            DropEffect::None => Effects::NONE,
            DropEffect::Copy => Effects::COPY,
            DropEffect::Move => Effects::MOVE,
            DropEffect::Link => Effects::LINK,
        }
    }
}

/// What the UI says is under the pointer: a place a drop would go into.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Under {
    /// The place's name (a folder, a drive), for the words on the dragged picture.
    pub name: String,
    /// Those words for a copy, in Glint's language, `%1` standing for the name. Empty keeps the source's own picture.
    pub copy: String,
    /// The words for a move.
    pub moves: String,
    /// A drop there always moves, whatever the keys: the Recycle Bin.
    pub always_move: bool,
}

/// What the UI last said about the region under the pointer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Answer {
    /// Nothing said yet about this drag: a drop is let through with Glint's key rules.
    #[default]
    Unknown,
    /// Nothing can be dropped here.
    Refuse,
    /// A drop here goes into this.
    Accept(Under),
}

/// The UI's side of the conversation: cheap to clone, safe from any thread. The target reads it without
/// waiting for anything but a brief lock.
#[derive(Clone, Default)]
pub struct DropAnswers(Arc<Mutex<Answer>>);

impl DropAnswers {
    /// Says what a drop under the pointer would do. Stays in force until the next call or the end of the drag.
    pub fn set(&self, answer: Answer) {
        *self.lock() = answer;
    }

    /// The last answer.
    #[must_use]
    pub fn get(&self) -> Answer {
        self.lock().clone()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Answer> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// What the target tells the UI. Positions are the pointer in the window's logical pixels (physical pixels
/// divided by the window's DPI scale), from the window's top-left corner.
#[derive(Clone, Debug, PartialEq)]
pub enum DropEvent {
    /// Files came over the window. Answer with [`DropAnswers::set`] as the pointer moves.
    Enter {
        /// The dragged items' paths.
        paths: Vec<PathBuf>,
        /// The pointer's distance from the window's left edge, in logical pixels.
        x: f32,
        /// The pointer's distance from the window's top edge, in logical pixels.
        y: f32,
        /// What a drop would do, from the keys held and what the source allows.
        effect: DropEffect,
    },
    /// The pointer moved with the drag over the window.
    Over {
        /// The pointer's distance from the window's left edge, in logical pixels.
        x: f32,
        /// The pointer's distance from the window's top edge, in logical pixels.
        y: f32,
        /// What a drop would do, from the keys held and what the source allows.
        effect: DropEffect,
    },
    /// The drag left the window (or was cancelled).
    Leave,
    /// The files were dropped. `effect` is what the drop does (`Move` with Shift, into the Recycle Bin…).
    /// `effect` [`DropEffect::None`] means the place under the pointer refused it (its last answer was
    /// [`Answer::Refuse`]): do nothing with the files.
    Drop {
        /// The dropped items' paths.
        paths: Vec<PathBuf>,
        /// The pointer's distance from the window's left edge, in logical pixels.
        x: f32,
        /// The pointer's distance from the window's top edge, in logical pixels.
        y: f32,
        /// What the drop does.
        effect: DropEffect,
    },
}

/// The effect Glint's rules give for the `keys` held, what the source `allowed` and whether the place
/// `always_move`s. Copy by default; Shift moves where the source lets it; Alt or Ctrl+Shift makes a shortcut; a source
/// that only moves, or the Recycle Bin, moves.
#[must_use]
pub fn effect_for(keys: Keys, allowed: Effects, always_move: bool) -> DropEffect {
    let (can_copy, can_move, can_link) = (
        allowed.contains(Effects::COPY),
        allowed.contains(Effects::MOVE),
        allowed.contains(Effects::LINK),
    );
    let link_keys = keys.alt || (keys.control && keys.shift);
    if link_keys && can_link && !always_move {
        DropEffect::Link
    } else if can_move && (keys.shift || always_move || !can_copy) {
        DropEffect::Move
    } else if can_copy {
        DropEffect::Copy
    } else if can_link {
        DropEffect::Link
    } else {
        DropEffect::None
    }
}

/// A pixel position in logical pixels, for a window at `dpi` (96 is 100%; 0, which Windows answers for a
/// window it can't find, counts as 96).
#[must_use]
pub fn to_logical(physical: i32, dpi: u32) -> f32 {
    let dpi = if dpi == 0 { 96 } else { dpi };
    glint_model::num::nearest_f32(physical) * 96.0 / glint_model::num::nearest_f32(dpi)
}

/// A registered drop target on one Glint window. Keep it for as long as the window lives: dropping it
/// takes the target off the window.
pub struct DropTarget {
    /// What the target heard, in order. Read it from a GPUI task (`while let Ok(e) = events.recv().await`) and
    /// answer through [`DropTarget::answers`].
    pub events: async_channel::Receiver<DropEvent>,
    /// Where the UI says what is under the pointer.
    pub answers: DropAnswers,
    _registration: Registration,
}

/// Windows wouldn't take Glint's drop target on a window. It reads as Windows' description of the error.
#[derive(Debug, thiserror::Error)]
#[error("{}", .0.message())]
pub struct RegisterError(#[from] CallError);

/// Why a drag out of the window failed.
#[derive(Debug, thiserror::Error)]
pub enum DragError {
    /// No window is registered with core under the label asked for.
    #[error("this window isn't registered with core")]
    NoWindow,
    /// The task that started the drag panicked or was stopped.
    #[error(transparent)]
    Task(#[from] JoinError),
    /// The shell's drag didn't start.
    #[error(transparent)]
    Shell(#[from] glint_core::shell::Error),
    /// glint-core ended the drag with a word that names no [`DragEnd`].
    #[error("the drag ended with an unknown effect, “{0}”")]
    UnknownEnd(String),
}

/// What a drag out of the window lets the place it is dropped on do with the items.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Offer {
    /// A copy, a move or shortcuts, as the keys held at the drop say.
    Any,
    /// Only a copy, for items that are copies already (extracted from an archive).
    CopyOnly,
}

/// How a drag out of the window ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DragEnd {
    /// The items were dropped with this effect. [`DropEffect::None`] is a cancelled drag, or a drop whose place moved
    /// the items itself, as File Explorer does into a folder on the same drive.
    Dropped(DropEffect),
    /// The button was up before the drag could start, so it never did.
    Released,
}

impl DragEnd {
    /// The end that glint-core's drag answers with `word`.
    ///
    /// # Errors
    ///
    /// [`DragError::UnknownEnd`] for a word that names no end.
    fn from_word(word: &str) -> Result<Self, DragError> {
        Ok(match word {
            "copy" => Self::Dropped(DropEffect::Copy),
            "move" => Self::Dropped(DropEffect::Move),
            "link" => Self::Dropped(DropEffect::Link),
            "none" => Self::Dropped(DropEffect::None),
            "released" => Self::Released,
            _ => return Err(DragError::UnknownEnd(word.to_string())),
        })
    }

    /// Whether the dragged items may have left their folder, so that a view of it must read it again. A move into a
    /// folder on the same drive comes back as no effect.
    #[must_use]
    pub fn may_have_moved(self) -> bool {
        matches!(self, Self::Dropped(DropEffect::Move | DropEffect::None))
    }
}

/// Takes over drops on the GPUI window `hwnd` (get it with `core_bridge::hwnd_of(window)`): revokes GPUI's
/// target and registers Glint's. Call on the UI thread, once per window, after its first frame. OLE must be
/// initialized there (GPUI does it).
///
/// # Errors
///
/// When Windows refuses to register the drop target on `hwnd`.
pub fn register(hwnd: HWND) -> Result<DropTarget, RegisterError> {
    let window = Hwnd::from(hwnd);
    let (handler, events, answers) = handler(window);
    let registration = Registration::register(window, handler)?;
    Ok(DropTarget {
        events,
        answers,
        _registration: registration,
    })
}

/// Glint's side of a drop target on `window`, with the events it sends and the answers it reads.
fn handler(window: Hwnd) -> (Handler, async_channel::Receiver<DropEvent>, DropAnswers) {
    let (sender, events) = async_channel::unbounded();
    let answers = DropAnswers::default();
    let handler = Handler {
        window,
        sender,
        answers: answers.clone(),
        files: Cell::new(false),
        sent: Cell::new(None),
    };
    (handler, events, answers)
}

/// Glint's side of the drop target, which the target calls on the UI thread: the key rules, what the UI said is under
/// the pointer, and the events for the UI.
struct Handler {
    /// The window the target is on, which the pointer is measured from.
    window: Hwnd,
    sender: async_channel::Sender<DropEvent>,
    answers: DropAnswers,
    /// Whether what is dragged carries files (only files are taken).
    files: Cell<bool>,
    /// Where the UI was last told the pointer is.
    sent: Cell<Option<(i32, i32)>>,
}

impl Handler {
    fn tell(&self, event: DropEvent) {
        // Unbounded: never blocks OLE's callback. It only fails once the UI has stopped listening.
        unheard(self.sender.try_send(event), Unheard::Left);
    }

    /// What a drop here does now, and into what, as far as the UI has said.
    fn effect(&self, drag: Drag) -> (DropEffect, Option<Under>) {
        if !self.files.get() {
            return (DropEffect::None, None);
        }
        let into = match self.answers.get() {
            Answer::Refuse => return (DropEffect::None, None),
            Answer::Accept(into) => Some(into),
            Answer::Unknown => None,
        };
        let always = into.as_ref().is_some_and(|u| u.always_move);
        (effect_for(drag.keys, drag.allowed, always), into)
    }

    /// The pointer in logical pixels from the window's corner, and in physical ones.
    fn point(&self, at: Point) -> (f32, f32, (i32, i32)) {
        // A window that has gone leaves the point as it was.
        let p = self.window.screen_to_client(at).unwrap_or(at);
        let dpi = self.window.dpi();
        (to_logical(p.x, dpi), to_logical(p.y, dpi), (p.x, p.y))
    }

    fn done(&self) {
        self.sent.set(None);
        self.files.set(false);
        self.answers.set(Answer::Unknown);
    }
}

impl DropHandler for Handler {
    fn enter(&self, files: Vec<PathBuf>, drag: Drag) -> Reply {
        // The UI says anew what is under the pointer.
        self.done();
        self.files.set(!files.is_empty());
        let (effect, into) = self.effect(drag);
        let reply = Reply {
            effect: effect.to_win(),
            description: description(effect, into.as_ref()),
        };
        if !files.is_empty() {
            let (x, y, physical) = self.point(drag.at);
            self.sent.set(Some(physical));
            self.tell(DropEvent::Enter {
                paths: files,
                x,
                y,
                effect,
            });
        }
        reply
    }

    fn over(&self, drag: Drag) -> Reply {
        let (effect, into) = self.effect(drag);
        let reply = Reply {
            effect: effect.to_win(),
            description: description(effect, into.as_ref()),
        };
        if self.files.get() {
            let (x, y, physical) = self.point(drag.at);
            if self.sent.get() != Some(physical) {
                self.sent.set(Some(physical));
                self.tell(DropEvent::Over { x, y, effect });
            }
        }
        reply
    }

    fn leave(&self) {
        if self.files.get() {
            self.tell(DropEvent::Leave);
        }
        self.done();
    }

    fn dropped(&self, files: Vec<PathBuf>, drag: Drag) -> Effects {
        let (effect, _) = self.effect(drag);
        if !files.is_empty() {
            let (x, y, _) = self.point(drag.at);
            self.tell(DropEvent::Drop {
                paths: files,
                x,
                y,
                effect,
            });
        }
        self.done();
        effect.to_win()
    }
}

/// What the dragged picture says a drop doing `effect` into `into` does.
fn description(effect: DropEffect, into: Option<&Under>) -> Description {
    let (icon, message, insert) = match (into, effect) {
        (Some(u), DropEffect::Move) if !u.moves.is_empty() => (DropIcon::Move, u.moves.clone(), u.name.clone()),
        (Some(u), DropEffect::Copy) if !u.copy.is_empty() => (DropIcon::Copy, u.copy.clone(), u.name.clone()),
        (Some(_), DropEffect::Link) => (DropIcon::Link, String::new(), String::new()),
        (_, DropEffect::None) => (DropIcon::None, String::new(), String::new()),
        // Before the UI has said: the source's own picture.
        _ => (DropIcon::Source, String::new(), String::new()),
    };
    Description { icon, message, insert }
}

/// Starts dragging `paths` out of the window registered as `label` ("main"…) into Explorer, the desktop, a
/// mail…, with the shell's own drag data and a picture. Call it when the pointer has moved past the drag
/// threshold with the button still down. `copy_only` offers only a copy (files extracted from an archive). The
/// modal drag loop runs from the UI thread's message pump (glint-core posts it through
/// `core_bridge::post_to_ui`), never inside the GPUI callback that called this; the returned future resolves
/// once it ends with "copy", "move", "link", "none" or "released" (the button was already up).
/// [`start_drag_out`] gives that end as a [`DragEnd`].
///
/// # Errors
///
/// The future resolves to an error when the window isn't registered with core, or the shell's drag fails to start.
pub fn drag_out(
    cx: &App,
    label: &str,
    paths: Vec<PathBuf>,
    copy_only: bool,
) -> impl Future<Output = Result<String, DragError>> + 'static + use<> {
    use glint_core::host::Manager as _;
    let window = cx
        .try_global::<core_bridge::Core>()
        .and_then(|core| core.app.window(label));
    async move {
        let window = window.ok_or(DragError::NoWindow)?;
        let dragging = async_runtime::spawn(glint_core::shell::start_drag(window, paths, Some(copy_only)));
        Ok(dragging.await??)
    }
}

/// Starts dragging `paths` out of the window registered as `label`, as [`drag_out`] does, offering what `offer`
/// says. The returned future resolves to how the drag ended.
///
/// # Errors
///
/// As [`drag_out`]'s, and when glint-core ends the drag with an answer that names no [`DragEnd`].
pub fn start_drag_out(
    cx: &App,
    label: &str,
    paths: Vec<PathBuf>,
    offer: Offer,
) -> impl Future<Output = Result<DragEnd, DragError>> + 'static + use<> {
    let dragging = drag_out(cx, label, paths, offer == Offer::CopyOnly);
    async move { DragEnd::from_word(&dragging.await?) }
}

/// Ends a drag out of a view of the files. `read_again` reads the view's folder again when the items may have left
/// it, and a failed drag gets a notice in `window` that says why.
pub fn finish_drag<C: BorrowMut<App>>(
    ended: Result<DragEnd, DragError>,
    window: &mut Window,
    cx: &mut C,
    read_again: impl FnOnce(&mut C),
) {
    match ended {
        Ok(end) if end.may_have_moved() => read_again(cx),
        Ok(_) => {}
        Err(reason) => window.push_notification(
            Notification::error(reason.to_string()).title(t!("Couldn't drag these items")),
            cx.borrow_mut(),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glint_win::message::{AppMessage, Procedure, Window as MessageWindow};
    use gpui_kit::AppContext as _;

    const PLAIN: Keys = Keys {
        shift: false,
        control: false,
        alt: false,
    };
    const SHIFT: Keys = Keys { shift: true, ..PLAIN };
    const CONTROL: Keys = Keys { control: true, ..PLAIN };
    const ALT: Keys = Keys { alt: true, ..PLAIN };

    fn all() -> Effects {
        Effects::COPY | Effects::MOVE | Effects::LINK
    }

    #[test]
    fn a_plain_drop_copies_and_shift_moves() {
        assert_eq!(effect_for(PLAIN, all(), false), DropEffect::Copy);
        assert_eq!(effect_for(SHIFT, all(), false), DropEffect::Move);
        assert_eq!(effect_for(CONTROL, all(), false), DropEffect::Copy);
    }

    #[test]
    fn alt_or_ctrl_shift_makes_a_shortcut() {
        assert_eq!(effect_for(ALT, all(), false), DropEffect::Link);
        assert_eq!(
            effect_for(Keys { control: true, ..SHIFT }, all(), false),
            DropEffect::Link
        );
        // A source that offers no shortcut falls back to the other rules.
        let no_link = Effects::COPY | Effects::MOVE;
        assert_eq!(effect_for(ALT, no_link, false), DropEffect::Copy);
    }

    #[test]
    fn the_source_limits_what_the_keys_can_do() {
        // Out of an archive the source only copies: Shift can't make it a move.
        assert_eq!(effect_for(SHIFT, Effects::COPY, false), DropEffect::Copy);
        // A source that only moves.
        assert_eq!(effect_for(PLAIN, Effects::MOVE, false), DropEffect::Move);
        assert_eq!(effect_for(PLAIN, Effects::NONE, false), DropEffect::None);
        assert_eq!(effect_for(PLAIN, Effects::LINK, false), DropEffect::Link);
    }

    #[test]
    fn the_recycle_bin_always_moves() {
        assert_eq!(effect_for(PLAIN, all(), true), DropEffect::Move);
        assert_eq!(effect_for(ALT, all(), true), DropEffect::Move);
        // ...unless the source can't move.
        assert_eq!(effect_for(PLAIN, Effects::COPY, true), DropEffect::Copy);
    }

    #[test]
    fn positions_are_logical_pixels_at_any_dpi() {
        assert_eq!(to_logical(120, 96), 120.0);
        assert_eq!(to_logical(150, 144), 100.0);
        assert_eq!(to_logical(48, 0), 48.0);
        assert_eq!(to_logical(-30, 192), -15.0);
    }

    #[test]
    fn answers_are_kept_until_replaced() {
        let answers = DropAnswers::default();
        assert_eq!(answers.get(), Answer::Unknown);
        let docs = Under {
            name: "Docs".into(),
            copy: "Copy to %1".into(),
            moves: "Move to %1".into(),
            always_move: false,
        };
        answers.set(Answer::Accept(docs.clone()));
        assert_eq!(answers.clone().get(), Answer::Accept(docs));
        answers.set(Answer::Refuse);
        assert_eq!(answers.get(), Answer::Refuse);
    }

    #[test]
    fn the_dragged_picture_says_what_a_drop_into_the_place_does() {
        let docs = Under {
            name: "Docs".into(),
            copy: "Copy to %1".into(),
            moves: "Move to %1".into(),
            always_move: false,
        };
        assert_eq!(
            description(DropEffect::Move, Some(&docs)),
            Description {
                icon: DropIcon::Move,
                message: "Move to %1".into(),
                insert: "Docs".into(),
            }
        );
        assert_eq!(
            description(DropEffect::Copy, Some(&docs)),
            Description {
                icon: DropIcon::Copy,
                message: "Copy to %1".into(),
                insert: "Docs".into(),
            }
        );
        assert_eq!(
            description(DropEffect::Link, Some(&docs)),
            Description {
                icon: DropIcon::Link,
                ..Description::default()
            }
        );
        assert_eq!(description(DropEffect::None, None).icon, DropIcon::None);
        // Before the UI has said, or into a place without words: the source's own picture.
        assert_eq!(description(DropEffect::Copy, None), Description::default());
        assert_eq!(
            description(DropEffect::Move, Some(&Under::default())),
            Description::default()
        );
    }

    /// Takes no messages of its own.
    struct Quiet;

    impl Procedure for Quiet {
        fn handle(_: Hwnd, _: AppMessage, _: usize, _: isize) -> Option<isize> {
            None
        }
    }

    /// A window to measure the pointer from.
    fn test_window() -> MessageWindow {
        MessageWindow::message_only::<Quiet>("GlintUiDragDropTest", "dragdrop test").expect("a message-only window")
    }

    /// A call of the target's with the pointer at `x`, the `keys` held and a source that allows everything.
    fn drag(x: i32, keys: Keys) -> Drag {
        Drag {
            at: Point { x, y: 30 },
            keys,
            allowed: all(),
        }
    }

    #[test]
    fn a_drop_follows_the_keys_and_what_the_ui_says() {
        let window = test_window();
        let (handler, events, answers) = handler(window.handle());
        let file = PathBuf::from(r"C:\Docs\report.txt");
        assert_eq!(handler.enter(vec![file.clone()], drag(20, PLAIN)).effect, Effects::COPY);
        // The UI answers that the pointer is over the Recycle Bin: a move, whatever the keys.
        answers.set(Answer::Accept(Under {
            name: "Recycle Bin".into(),
            always_move: true,
            ..Under::default()
        }));
        assert_eq!(handler.over(drag(40, PLAIN)).effect, Effects::MOVE);
        // A region that takes nothing.
        answers.set(Answer::Refuse);
        assert_eq!(handler.over(drag(60, PLAIN)).effect, Effects::NONE);
        // Back to "not said": Shift moves.
        answers.set(Answer::Unknown);
        assert_eq!(handler.dropped(vec![file.clone()], drag(20, SHIFT)), Effects::MOVE);

        let heard: Vec<DropEvent> = std::iter::from_fn(|| events.try_recv().ok()).collect();
        let [
            DropEvent::Enter {
                paths: entered,
                effect: first,
                ..
            },
            DropEvent::Over { effect: second, .. },
            DropEvent::Over { effect: third, .. },
            DropEvent::Drop {
                paths: dropped,
                effect: last,
                ..
            },
        ] = heard.as_slice()
        else {
            panic!("unexpected events: {heard:?}");
        };
        assert_eq!((entered, dropped), (&vec![file.clone()], &vec![file]));
        assert_eq!(
            (*first, *second, *third, *last),
            (DropEffect::Copy, DropEffect::Move, DropEffect::None, DropEffect::Move)
        );
        // The drag ended, so the answer is forgotten.
        assert_eq!(answers.get(), Answer::Unknown);
    }

    #[test]
    fn leaving_tells_the_ui_and_drags_without_files_are_refused() {
        let window = test_window();
        let (handler, events, _answers) = handler(window.handle());
        let _ = handler.enter(vec![PathBuf::from(r"C:\Docs\report.txt")], drag(0, PLAIN));
        handler.leave();
        assert!(matches!(events.try_recv(), Ok(DropEvent::Enter { .. })));
        assert_eq!(events.try_recv(), Ok(DropEvent::Leave));
        assert!(events.try_recv().is_err());
        // What carries no files, or no data at all, which OLE may pass: refused, and the UI hears nothing.
        let refused = handler.enter(Vec::new(), drag(0, PLAIN));
        assert_eq!(refused.effect, Effects::NONE);
        assert_eq!(refused.description.icon, DropIcon::None);
        assert!(events.try_recv().is_err());
    }

    #[gpui_kit::test]
    fn a_drag_out_of_a_window_core_doesnt_know_fails_before_it_starts(cx: &mut gpui_kit::TestAppContext) {
        let drag = cx.update(|cx| drag_out(cx, "nowhere", vec![PathBuf::from(r"C:\Docs\report.txt")], false));
        let failed = async_runtime::block_on(drag);
        assert!(matches!(failed, Err(DragError::NoWindow)), "{failed:?}");
        let drag =
            cx.update(|cx| start_drag_out(cx, "nowhere", vec![PathBuf::from(r"C:\Docs\report.txt")], Offer::Any));
        let failed = async_runtime::block_on(drag);
        assert!(matches!(failed, Err(DragError::NoWindow)), "{failed:?}");
    }

    #[test]
    fn each_word_core_ends_a_drag_with_is_one_end_and_another_word_is_an_error() {
        let ends = ["copy", "move", "link", "none", "released"].map(|word| DragEnd::from_word(word).ok());
        assert_eq!(
            ends,
            [
                Some(DragEnd::Dropped(DropEffect::Copy)),
                Some(DragEnd::Dropped(DropEffect::Move)),
                Some(DragEnd::Dropped(DropEffect::Link)),
                Some(DragEnd::Dropped(DropEffect::None)),
                Some(DragEnd::Released),
            ]
        );
        let unknown = DragEnd::from_word("Move");
        assert!(
            matches!(&unknown, Err(DragError::UnknownEnd(word)) if word == "Move"),
            "{unknown:?}"
        );
    }

    #[test]
    fn only_a_move_or_no_effect_may_have_taken_the_items_away() {
        let moved = [
            DragEnd::Dropped(DropEffect::Move),
            DragEnd::Dropped(DropEffect::None),
            DragEnd::Dropped(DropEffect::Copy),
            DragEnd::Dropped(DropEffect::Link),
            DragEnd::Released,
        ]
        .map(DragEnd::may_have_moved);
        assert_eq!(moved, [true, true, false, false, false]);
    }

    #[gpui_kit::test]
    fn a_finished_drag_reads_the_folder_again_when_the_items_may_have_left_and_says_why_it_failed(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        let _guard = crate::testing::lock();
        cx.update(crate::testing::init);
        let (mut window, _) = crate::testing::open_window(cx, |_, cx| cx.new(|_| glint_kit::testing::Host));
        let mut finish = |ended: Result<DragEnd, DragError>| {
            let read = Cell::new(false);
            window.update(|window, cx| finish_drag(ended, window, cx, |_| read.set(true)));
            let notices = window.update(|window, cx| window.notifications(cx).len());
            (read.get(), notices)
        };
        assert_eq!(finish(Ok(DragEnd::Dropped(DropEffect::Move))), (true, 0));
        assert_eq!(finish(Ok(DragEnd::Dropped(DropEffect::None))), (true, 0));
        assert_eq!(finish(Ok(DragEnd::Dropped(DropEffect::Copy))), (false, 0));
        assert_eq!(finish(Ok(DragEnd::Released)), (false, 0));
        assert_eq!(finish(Err(DragError::NoWindow)), (false, 1));
    }
}
