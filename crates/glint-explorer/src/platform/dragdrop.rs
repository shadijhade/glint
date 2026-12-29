//! Glint's own drop target and drag-out on GPUI windows.
//!
//! It takes the place of GPUI's own target, through glint-win's drop target (`glint_win::window::drop`).
//! GPUI's own target only hands over paths and always copies; Glint's decides the effect itself, by File Explorer's rule
//! ([`effect_for`]), shows the words on the dragged picture ("Move to Documents") as File Explorer does, and tells the UI.
//!
//! OLE calls the target on the UI thread and needs an answer at once, for where the pointer is now: files that are let go
//! before the next call go nowhere when the last answer was "nothing", as OLE then calls no drop. So the views are asked
//! within the call:
//!
//! - The target puts typed [`DropEvent`]s (paths, the pointer in the window's *logical* pixels, how the files were dragged)
//!   in a line, and has the views hear an `Enter` or an `Over` before it answers ([`register`]).
//! - The views decide what is under the pointer (a folder row, a tab, the address bar) and say so through
//!   [`DropAnswers::set`]. What a drop does is worked out again for the folder that takes it, from the same rule.
//! - While GPUI is busy, as when OLE calls from inside one of its callbacks, the events wait for a GPUI task and the last
//!   [`Answer`] stands.
//!
//! Drag-out is [`start_drag_out`]. It hands glint-core's `shell::start_drag` (the shell's data object, the drag
//! picture, `SHDoDragDrop`) to the UI thread through `core_bridge::post_to_ui`, so its modal loop runs from
//! the message pump and never inside a GPUI callback.

use crate::explorer::is_bin;
use crate::kit::prelude::{Notification, WindowExt as _};
use crate::unheard::{Unheard, unheard};
use crate::{core_bridge, interface_size, t};
use glint_core::host::async_runtime::{self, JoinError};
use glint_core::shell::DragOutcome;
use glint_model::paths::{into_text, volume_of};
use glint_win::CallError;
use glint_win::clipboard::Promised;
use glint_win::shell::device::is_on_device;
use glint_win::shell::drag::DropEffect as Effects;
use glint_win::window::drop::{Description, Drag, DropHandler, DropIcon, DropTarget as Registration, Keys, Reply};
use glint_win::window::{Hwnd, Point};
use gpui_kit::{App, Window};
use std::borrow::BorrowMut;
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex, PoisonError};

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
    /// The kind of place it is, which decides what a drop does there.
    pub place: DropPlace,
}

/// The kind of place a drop goes into, as far as it decides what the drop does ([`effect_for`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum DropPlace {
    /// No folder: the files stay where they are (the basket, the sidebar's pins, a File Lego recipe).
    #[default]
    Aside,
    /// A folder.
    Folder {
        /// The drive ("C:") or share it is on, "" for neither.
        drive: String,
    },
    /// An archive that files can be added to, or a folder in one.
    Archive {
        /// Whether a drop moves the files there when nothing else says what it does. Otherwise it copies them.
        moves: bool,
    },
    /// The Recycle Bin, where a drop always moves.
    RecycleBin,
}

impl DropPlace {
    /// What the folder `dest` is to a drop, unless it is in an archive
    /// ([`Explorer::drop_place`](crate::explorer::Explorer::drop_place)).
    #[must_use]
    pub fn of(dest: &Path) -> Self {
        if is_bin(dest) {
            Self::RecycleBin
        } else {
            Self::Folder { drive: drive_of(dest) }
        }
    }
}

/// The drive ("C:") or share `path` is on, "" for neither.
fn drive_of(path: &Path) -> String {
    volume_of(&into_text(path)).to_owned()
}

/// The drive or share that all of `files` are on. `None` when they are on several, as a search's results can be.
#[must_use]
pub fn drive_of_all(files: &[PathBuf]) -> Option<String> {
    let (first, rest) = files.split_first()?;
    let drive = drive_of(first);
    let on_it = |file: &PathBuf| volume_of(&into_text(file)).eq_ignore_ascii_case(&drive);
    (!drive.is_empty() && rest.iter().all(on_it)).then_some(drive)
}

/// Whether `files`, which are dragged over a window, have yet to be made by the program that they are dragged out of, as a
/// picture in a web page or an attachment of a mail. Such files have a name and no folder. What is on a phone has one,
/// which only Windows' shell finds.
#[must_use]
pub fn are_promised(files: &[PathBuf]) -> bool {
    files.iter().any(|file| file.is_relative() && !is_on_device(file))
}

/// What the UI last said about the region under the pointer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Answer {
    /// Nothing said yet about this drag: a drop is let through.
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
        /// The dragged items' paths, or the names of files that have none yet ([`are_promised`]).
        paths: Vec<PathBuf>,
        /// The pointer's distance from the window's left edge, in logical pixels.
        x: f32,
        /// The pointer's distance from the window's top edge, in logical pixels.
        y: f32,
    },
    /// The pointer moved with the drag over the window.
    Over {
        /// The pointer's distance from the window's left edge, in logical pixels.
        x: f32,
        /// The pointer's distance from the window's top edge, in logical pixels.
        y: f32,
    },
    /// The drag left the window, was cancelled, or was dropped where nothing takes it (the last answer was
    /// [`Answer::Refuse`]).
    Leave,
    /// The files were dropped.
    Drop {
        /// The dropped items' paths.
        paths: Vec<PathBuf>,
        /// The pointer's distance from the window's left edge, in logical pixels.
        x: f32,
        /// The pointer's distance from the window's top edge, in logical pixels.
        y: f32,
        /// How they were dragged, which [`effect_for`] turns into what the drop does.
        drag: Drag,
    },
}

/// What a drop into `place` does, by File Explorer's rule: files that are all on the folder's drive move there, and any
/// others are copied. `from` is the drive all of them are on ([`drive_of_all`]). Ctrl copies and Shift moves whatever the
/// drives, and Alt or both of them make shortcuts. The Recycle Bin always moves, and an archive takes no shortcuts: it gets
/// the files.
///
/// A source that doesn't allow that gets what it does allow, a copy before anything else.
#[must_use]
pub fn effect_for(drag: &Drag, from: Option<&str>, place: &DropPlace) -> DropEffect {
    let Keys { shift, control, alt } = drag.keys;
    let links = !matches!(place, DropPlace::Archive { .. });
    let wanted = if *place == DropPlace::RecycleBin {
        DropEffect::Move
    } else if alt || (control && shift) {
        if links { DropEffect::Link } else { DropEffect::Copy }
    } else if shift {
        DropEffect::Move
    } else if control {
        DropEffect::Copy
    } else {
        plain_effect(drag, from, place)
    };
    [wanted, DropEffect::Copy, DropEffect::Move, DropEffect::Link]
        .into_iter()
        .filter(|effect| links || *effect != DropEffect::Link)
        .find(|effect| drag.allowed.contains(effect.to_win()))
        .unwrap_or_default()
}

/// [`effect_for`] with no key held: what the source asks for, else what the drives say, or Settings for an archive. With
/// the right button File Explorer asks with a menu, which Glint doesn't have, so there it copies: that loses nothing.
fn plain_effect(drag: &Drag, from: Option<&str>, place: &DropPlace) -> DropEffect {
    let asked = [DropEffect::Copy, DropEffect::Move, DropEffect::Link]
        .into_iter()
        .find(|effect| drag.preferred.contains(effect.to_win()));
    asked.unwrap_or_else(|| {
        let moves = match place {
            DropPlace::Folder { drive } => from.is_some_and(|from| from.eq_ignore_ascii_case(drive)),
            DropPlace::Archive { moves } => *moves,
            DropPlace::Aside | DropPlace::RecycleBin => false,
        };
        if moves && !drag.right_button {
            DropEffect::Move
        } else {
            DropEffect::Copy
        }
    })
}

/// A pixel position in logical pixels, for a window at `scale` ([`interface_size::scale_at`]).
#[must_use]
pub fn to_logical(physical: i32, scale: f32) -> f32 {
    glint_model::num::nearest_f32(physical) / scale
}

/// A registered drop target on one Glint window. Keep it for as long as the window lives: dropping it
/// takes the target off the window.
pub struct DropTarget {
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
    #[error("{}", t!("Glint's window isn't open"))]
    NoWindow,
    /// The task that started the drag panicked or was stopped.
    #[error(transparent)]
    Task(#[from] JoinError),
    /// The shell's drag didn't start.
    #[error(transparent)]
    Shell(#[from] glint_core::shell::Error),
}

/// What a drag out of the window lets the place it is dropped on do with the items.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Offer {
    /// A copy, a move or shortcuts, as the keys held at the drop say.
    Any,
    /// Only a copy, for items that are copies already (extracted from an archive).
    CopyOnly,
}

impl Offer {
    /// The effects the shell's drag allows for the offer.
    fn allowed(self) -> Effects {
        match self {
            Offer::Any => Effects::COPY | Effects::MOVE | Effects::LINK,
            Offer::CopyOnly => Effects::COPY,
        }
    }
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
    /// Whether the dragged items may have left their folder, so that a view of it must read it again. A move into a
    /// folder on the same drive comes back as no effect.
    #[must_use]
    pub fn may_have_moved(self) -> bool {
        matches!(self, Self::Dropped(DropEffect::Move | DropEffect::None))
    }
}

impl From<DragOutcome> for DragEnd {
    fn from(outcome: DragOutcome) -> Self {
        match outcome {
            DragOutcome::Copied => Self::Dropped(DropEffect::Copy),
            DragOutcome::Moved => Self::Dropped(DropEffect::Move),
            DragOutcome::Linked => Self::Dropped(DropEffect::Link),
            DragOutcome::NoEffect => Self::Dropped(DropEffect::None),
            DragOutcome::Released => Self::Released,
        }
    }
}

/// Takes over drops on `window`, whose handle is `hwnd` (what `core_bridge::hwnd_of` gives for it): revokes GPUI's
/// target and registers Glint's, which hands what it is told to `hear`. Call on the UI thread, once per window, after its
/// first frame. OLE must be initialized there (GPUI does it).
///
/// `hear` runs outside any entity update, and says what is under the pointer through the [`DropAnswers`] it gets.
///
/// # Errors
///
/// When Windows refuses to register the drop target on the window.
pub fn register(
    hwnd: Hwnd,
    hear: impl Fn(DropEvent, &DropAnswers, &mut Window, &mut App) + 'static,
    window: &Window,
    cx: &App,
) -> Result<DropTarget, RegisterError> {
    let (sender, events) = async_channel::unbounded();
    let answers = DropAnswers::default();
    let heard = listen(events, answers.clone(), hear, window, cx);
    let registration = Registration::register(hwnd, Handler::new(hwnd, sender, answers, heard))?;
    Ok(DropTarget {
        _registration: registration,
    })
}

/// Has `hear` hear the `events` in `window`, in order: all that wait whenever the returned function is called, or from a
/// GPUI task once GPUI is no longer busy.
fn listen(
    events: async_channel::Receiver<DropEvent>,
    answers: DropAnswers,
    hear: impl Fn(DropEvent, &DropAnswers, &mut Window, &mut App) + 'static,
    window: &Window,
    cx: &App,
) -> Box<dyn Fn()> {
    let hear = Rc::new(move |event, window: &mut Window, cx: &mut App| hear(event, &answers, window, cx));
    let now = window.to_async(cx);
    let (waiting, later) = (events.clone(), hear.clone());
    window
        .spawn(cx, async move |cx| {
            while let Ok(event) = waiting.recv().await {
                if cx.update(|window, cx| later(event, window, cx)).is_err() {
                    break;
                }
            }
            // A drop that nothing hears any more isn't one for the next drag to make.
            waiting.close();
        })
        .detach();
    Box::new(move || {
        while !events.is_empty() {
            let heard = now.clone().update(|window, cx| {
                if let Ok(event) = events.try_recv() {
                    hear(event, window, cx);
                }
            });
            // GPUI is busy: they stay in the line, for the task.
            if heard.is_err() {
                break;
            }
        }
    })
}

/// What is dragged over a window.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Carried {
    /// No files, so nothing takes it.
    #[default]
    Nothing,
    /// Files on a disk.
    Files,
    /// Files that have no path yet ([`are_promised`]): they can only be copied, and only into a folder or an archive.
    Promised,
}

/// Glint's side of the drop target, which the target calls on the UI thread: the key rules, what the UI said is under
/// the pointer, and the events for the UI.
struct Handler {
    /// The window the target is on, which the pointer is measured from.
    window: Hwnd,
    sender: async_channel::Sender<DropEvent>,
    /// Has the UI hear what it was sent, unless GPUI is busy ([`listen`]).
    heard: Box<dyn Fn()>,
    answers: DropAnswers,
    carried: Cell<Carried>,
    /// The drive or share that all of those files are on.
    from: RefCell<Option<String>>,
    /// Where the UI was last told the pointer is.
    sent: Cell<Option<(i32, i32)>>,
}

impl Handler {
    /// The handler of a target on `window` that sends its events to `sender`, has the UI hear them with `heard` and reads
    /// its `answers`.
    fn new(window: Hwnd, sender: async_channel::Sender<DropEvent>, answers: DropAnswers, heard: Box<dyn Fn()>) -> Self {
        Self {
            window,
            sender,
            heard,
            answers,
            carried: Cell::default(),
            from: RefCell::new(None),
            sent: Cell::new(None),
        }
    }

    fn tell(&self, event: DropEvent) {
        // Unbounded: never blocks OLE's callback. It only fails once the UI has stopped listening.
        unheard(self.sender.try_send(event), Unheard::Left);
    }

    /// Tells the UI where the pointer is now, and has it say what is there.
    fn ask(&self, event: DropEvent) {
        self.tell(event);
        (self.heard)();
    }

    /// What OLE is told of a drop here, as far as the UI has said.
    fn reply(&self, drag: Drag) -> Reply {
        let (effect, into) = self.effect(drag);
        Reply {
            effect: effect.to_win(),
            description: description(effect, into.as_ref()),
        }
    }

    /// What a drop here does now, and into what, as far as the UI has said.
    fn effect(&self, drag: Drag) -> (DropEffect, Option<Under>) {
        let refused = (DropEffect::None, None);
        let into = match self.answers.get() {
            Answer::Refuse => return refused,
            Answer::Accept(into) => Some(into),
            Answer::Unknown => None,
        };
        let place = into.as_ref().map(|into| &into.place);
        let effect = match self.carried.get() {
            Carried::Nothing => return refused,
            Carried::Files => {
                let from = self.from.borrow();
                effect_for(&drag, from.as_deref(), place.unwrap_or(&DropPlace::Aside))
            }
            Carried::Promised => {
                let taken = place.is_none_or(|place| match place {
                    DropPlace::Folder { .. } | DropPlace::Archive { .. } => true,
                    DropPlace::Aside | DropPlace::RecycleBin => false,
                });
                if !taken || !drag.allowed.contains(Effects::COPY) {
                    return refused;
                }
                DropEffect::Copy
            }
        };
        (effect, into)
    }

    /// The pointer in logical pixels from the window's corner, and in physical ones.
    fn point(&self, at: Point) -> (f32, f32, (i32, i32)) {
        // A window that has gone leaves the point as it was.
        let p = self.window.screen_to_client(at).unwrap_or(at);
        let scale = interface_size::scale_at(self.window.dpi());
        (to_logical(p.x, scale), to_logical(p.y, scale), (p.x, p.y))
    }

    fn done(&self) {
        self.sent.set(None);
        self.carried.take();
        self.from.replace(None);
        self.answers.set(Answer::Unknown);
    }
}

impl DropHandler for Handler {
    fn enter(&self, files: Vec<PathBuf>, drag: Drag) -> Reply {
        // The UI says anew what is under the pointer.
        self.done();
        self.carried.set(if files.is_empty() {
            Carried::Nothing
        } else if are_promised(&files) {
            Carried::Promised
        } else {
            Carried::Files
        });
        self.from.replace(drive_of_all(&files));
        if !files.is_empty() {
            let (x, y, physical) = self.point(drag.at);
            self.sent.set(Some(physical));
            self.ask(DropEvent::Enter { paths: files, x, y });
        }
        self.reply(drag)
    }

    fn over(&self, drag: Drag) -> Reply {
        if self.carried.get() != Carried::Nothing {
            let (x, y, physical) = self.point(drag.at);
            if self.sent.get() != Some(physical) {
                self.sent.set(Some(physical));
                self.ask(DropEvent::Over { x, y });
            }
        }
        self.reply(drag)
    }

    fn leave(&self) {
        if self.carried.get() != Carried::Nothing {
            self.tell(DropEvent::Leave);
        }
        self.done();
    }

    fn dropped(&self, files: Vec<PathBuf>, promised: Option<Promised>, drag: Drag) -> Effects {
        let (effect, _) = self.effect(drag);
        if effect == DropEffect::None {
            self.leave();
        } else {
            // As a window of File Explorer does. A drag that began in this one may have left it behind another.
            self.window.bring_to_front();
            if let Some(promised) = promised {
                glint_core::archive::receive(&promised);
            }
            let (x, y, _) = self.point(drag.at);
            self.tell(DropEvent::Drop {
                paths: files,
                x,
                y,
                drag,
            });
            self.done();
        }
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
/// mail…, with the shell's own drag data and a picture, offering what `offer` says. Call it when the pointer has
/// moved past the drag threshold with the button still down. The modal drag loop runs from the UI thread's message
/// pump (glint-core posts it through `core_bridge::post_to_ui`), never inside the GPUI callback that called this,
/// and the returned future resolves to how the drag ended.
///
/// # Errors
///
/// The future resolves to an error when the window isn't registered with core or the shell's drag fails to start.
pub fn start_drag_out(
    cx: &App,
    label: &str,
    paths: Vec<PathBuf>,
    offer: Offer,
) -> impl Future<Output = Result<DragEnd, DragError>> + 'static + use<> {
    use glint_core::host::Manager as _;
    let window = cx
        .try_global::<core_bridge::Core>()
        .and_then(|core| core.app.window(label));
    let allowed = offer.allowed();
    async move {
        let window = window.ok_or(DragError::NoWindow)?;
        let dragging = async_runtime::spawn(glint_core::shell::start_drag(window, paths, allowed));
        Ok(dragging.await??.into())
    }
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
    use crate::testing::plain_drag;
    use glint_model::paths::RECYCLE_BIN;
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

    /// A drag with the `keys` held, from a source that allows everything and asks for nothing.
    fn holding(keys: Keys) -> Drag {
        Drag { keys, ..plain_drag() }
    }

    /// A folder on `drive`.
    fn folder_on(drive: &str) -> DropPlace {
        DropPlace::Folder { drive: drive.into() }
    }

    /// What dropping files of C: in a folder on `drive` does.
    fn dropped_on(drive: &str, drag: Drag) -> DropEffect {
        effect_for(&drag, Some("C:"), &folder_on(drive))
    }

    #[test]
    fn a_plain_drop_moves_on_the_same_drive_and_copies_from_another() {
        let plain = holding(PLAIN);
        assert_eq!(dropped_on("C:", plain), DropEffect::Move);
        assert_eq!(
            dropped_on("c:", plain),
            DropEffect::Move,
            "the letter's case says nothing"
        );
        assert_eq!(dropped_on("D:", plain), DropEffect::Copy);
        assert_eq!(dropped_on(r"\\nas\photos", plain), DropEffect::Copy);
        // Files on several drives, and a place that keeps no files.
        assert_eq!(effect_for(&plain, None, &folder_on("C:")), DropEffect::Copy);
        assert_eq!(effect_for(&plain, Some("C:"), &DropPlace::Aside), DropEffect::Copy);
    }

    #[test]
    fn ctrl_copies_and_shift_moves_whatever_the_drives() {
        for drive in ["C:", "D:"] {
            assert_eq!(dropped_on(drive, holding(CONTROL)), DropEffect::Copy, "{drive}");
            assert_eq!(dropped_on(drive, holding(SHIFT)), DropEffect::Move, "{drive}");
        }
    }

    #[test]
    fn alt_or_ctrl_shift_makes_a_shortcut() {
        assert_eq!(dropped_on("C:", holding(ALT)), DropEffect::Link);
        assert_eq!(
            dropped_on("C:", holding(Keys { control: true, ..SHIFT })),
            DropEffect::Link
        );
        // From a source that offers no shortcut it is a copy.
        let no_link = Drag {
            allowed: Effects::COPY | Effects::MOVE,
            ..holding(ALT)
        };
        assert_eq!(dropped_on("C:", no_link), DropEffect::Copy);
    }

    #[test]
    fn the_source_limits_what_a_drop_can_do() {
        let from_a_source_of = |allowed, keys| Drag {
            allowed,
            ..holding(keys)
        };
        // Out of an archive the source only copies: neither the drive nor Shift can make it a move.
        for keys in [PLAIN, SHIFT] {
            assert_eq!(
                dropped_on("C:", from_a_source_of(Effects::COPY, keys)),
                DropEffect::Copy
            );
        }
        // Sources that only move, only make shortcuts, or allow nothing.
        for (allowed, does) in [
            (Effects::MOVE, DropEffect::Move),
            (Effects::LINK, DropEffect::Link),
            (Effects::NONE, DropEffect::None),
        ] {
            assert_eq!(dropped_on("D:", from_a_source_of(allowed, PLAIN)), does);
        }
    }

    #[test]
    fn what_the_source_asks_for_is_done_while_no_key_says_otherwise() {
        let asking = |preferred, keys| Drag {
            preferred,
            ..holding(keys)
        };
        assert_eq!(dropped_on("C:", asking(Effects::COPY, PLAIN)), DropEffect::Copy);
        assert_eq!(dropped_on("D:", asking(Effects::MOVE, PLAIN)), DropEffect::Move);
        assert_eq!(dropped_on("C:", asking(Effects::LINK, PLAIN)), DropEffect::Link);
        assert_eq!(dropped_on("C:", asking(Effects::COPY, SHIFT)), DropEffect::Move);
        // One that would take a copy or a move gets the copy.
        let either = Effects::COPY | Effects::MOVE;
        assert_eq!(dropped_on("C:", asking(either, PLAIN)), DropEffect::Copy);
    }

    #[test]
    fn a_drag_with_the_right_button_copies_until_a_key_says_otherwise() {
        let right = |keys| Drag {
            right_button: true,
            ..holding(keys)
        };
        assert_eq!(dropped_on("C:", right(PLAIN)), DropEffect::Copy);
        assert_eq!(dropped_on("C:", right(SHIFT)), DropEffect::Move);
    }

    #[test]
    fn the_recycle_bin_always_moves() {
        for keys in [PLAIN, CONTROL, ALT] {
            let drag = holding(keys);
            assert_eq!(effect_for(&drag, Some("C:"), &DropPlace::RecycleBin), DropEffect::Move);
        }
        // ...unless the source can't move.
        let copies = Drag {
            allowed: Effects::COPY,
            ..holding(PLAIN)
        };
        assert_eq!(
            effect_for(&copies, Some("C:"), &DropPlace::RecycleBin),
            DropEffect::Copy
        );
    }

    /// Issue #148.
    #[test]
    fn an_archive_gets_a_copy_unless_settings_or_a_key_say_a_move_and_never_a_shortcut() {
        let into = |moves, drag: Drag| effect_for(&drag, Some("C:"), &DropPlace::Archive { moves });
        for (keys, copying, moving) in [
            (PLAIN, DropEffect::Copy, DropEffect::Move),
            (CONTROL, DropEffect::Copy, DropEffect::Copy),
            (SHIFT, DropEffect::Move, DropEffect::Move),
            (ALT, DropEffect::Copy, DropEffect::Copy),
            (Keys { control: true, ..SHIFT }, DropEffect::Copy, DropEffect::Copy),
        ] {
            assert_eq!(into(false, holding(keys)), copying, "{keys:?}");
            assert_eq!(into(true, holding(keys)), moving, "{keys:?}");
        }
        // What the source asks for comes before Settings, and the right button copies.
        let asking = |preferred| Drag {
            preferred,
            ..holding(PLAIN)
        };
        assert_eq!(into(true, asking(Effects::COPY)), DropEffect::Copy);
        assert_eq!(into(false, asking(Effects::MOVE)), DropEffect::Move);
        assert_eq!(into(false, asking(Effects::LINK)), DropEffect::Copy);
        let right = Drag {
            right_button: true,
            ..holding(PLAIN)
        };
        assert_eq!(into(true, right), DropEffect::Copy);
        // A source that only makes shortcuts has nothing for it.
        let links = Drag {
            allowed: Effects::LINK,
            ..holding(PLAIN)
        };
        assert_eq!(into(true, links), DropEffect::None);
    }

    #[test]
    fn a_place_is_the_bin_or_a_folder_on_its_drive() {
        let of = |dest: &str| DropPlace::of(Path::new(dest));
        assert_eq!(of(RECYCLE_BIN), DropPlace::RecycleBin);
        assert_eq!(of(r"D:\"), folder_on("D:"));
        assert_eq!(of(r"C:\Users\me\مجلد"), folder_on("C:"));
        assert_eq!(of(r"\\nas\photos\2026"), folder_on(r"\\nas\photos"));
    }

    #[test]
    fn files_are_on_one_drive_only_when_all_of_them_are() {
        let on = |files: &[&str]| drive_of_all(&files.iter().map(PathBuf::from).collect::<Vec<_>>());
        assert_eq!(on(&[r"C:\a.txt", r"c:\Work\ملف.txt"]).as_deref(), Some("C:"));
        assert_eq!(
            on(&[r"\\nas\photos\1.jpg", r"\\NAS\Photos\2.jpg"]).as_deref(),
            Some(r"\\nas\photos")
        );
        assert_eq!(on(&[r"C:\a.txt", r"D:\b.txt"]), None);
        assert_eq!(on(&[r"\\nas\photos\1.jpg", r"\\nas\music\1.mp3"]), None);
        assert_eq!(on(&["a.txt", "b.txt"]), None, "on no drive that can be told");
        assert_eq!(on(&[]), None);
    }

    #[test]
    fn positions_are_logical_pixels_at_any_scale() {
        assert_eq!(to_logical(120, 1.0), 120.0);
        assert_eq!(to_logical(150, 1.5), 100.0);
        assert_eq!(to_logical(-30, 2.0), -15.0);
    }

    #[test]
    fn answers_are_kept_until_replaced() {
        let answers = DropAnswers::default();
        assert_eq!(answers.get(), Answer::Unknown);
        let docs = Under {
            name: "Docs".into(),
            copy: "Copy to %1".into(),
            moves: "Move to %1".into(),
            place: folder_on("C:"),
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
            place: folder_on("C:"),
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

    /// The handler of a target on `window` whose events nothing hears, with those events and the answers it reads.
    fn handler(window: Hwnd) -> (Handler, async_channel::Receiver<DropEvent>, DropAnswers) {
        let (sender, events) = async_channel::unbounded();
        let answers = DropAnswers::default();
        (
            Handler::new(window, sender, answers.clone(), Box::new(|| {})),
            events,
            answers,
        )
    }

    /// A call of the target's with the pointer at `x`, the `keys` held and a source that allows everything.
    fn drag(x: i32, keys: Keys) -> Drag {
        Drag {
            at: Point { x, y: 30 },
            ..holding(keys)
        }
    }

    /// The answer of a view whose place is `place`.
    fn into(place: DropPlace) -> Answer {
        Answer::Accept(Under {
            place,
            ..Under::default()
        })
    }

    #[test]
    fn a_drop_follows_the_keys_and_what_the_ui_says() {
        let window = test_window();
        let (handler, events, answers) = handler(window.handle());
        let file = PathBuf::from(r"C:\Docs\report.txt");
        assert_eq!(handler.enter(vec![file.clone()], drag(20, PLAIN)).effect, Effects::COPY);
        // The UI answers what the pointer is over: a folder on the file's drive, then one on another drive.
        answers.set(into(folder_on("C:")));
        assert_eq!(handler.over(drag(40, PLAIN)).effect, Effects::MOVE);
        assert_eq!(handler.over(drag(40, CONTROL)).effect, Effects::COPY);
        answers.set(into(folder_on("D:")));
        assert_eq!(handler.over(drag(60, PLAIN)).effect, Effects::COPY);
        // The Recycle Bin, where it moves whatever the keys, and a region that takes nothing.
        answers.set(into(DropPlace::RecycleBin));
        assert_eq!(handler.over(drag(60, CONTROL)).effect, Effects::MOVE);
        answers.set(Answer::Refuse);
        assert_eq!(handler.over(drag(60, PLAIN)).effect, Effects::NONE);
        // Back to "not said": Shift moves.
        answers.set(Answer::Unknown);
        let last = drag(20, SHIFT);
        assert_eq!(handler.dropped(vec![file.clone()], None, last), Effects::MOVE);

        let heard: Vec<DropEvent> = std::iter::from_fn(|| events.try_recv().ok()).collect();
        let [
            DropEvent::Enter { paths: entered, .. },
            DropEvent::Over { .. },
            DropEvent::Over { .. },
            DropEvent::Drop {
                paths: dropped,
                drag: told,
                ..
            },
        ] = heard.as_slice()
        else {
            panic!("unexpected events: {heard:?}");
        };
        assert_eq!((entered, dropped), (&vec![file.clone()], &vec![file]));
        assert_eq!(told, &last);
        // The drag ended, so the answer is forgotten.
        assert_eq!(answers.get(), Answer::Unknown);
    }

    /// Bug: each answer was for the place that the pointer had just left. Files that were let go as soon as they came over
    /// a folder stayed where they were, as OLE calls no drop when the last answer was "nothing".
    #[gpui_kit::test]
    fn each_answer_is_for_where_the_pointer_is_now(cx: &mut gpui_kit::TestAppContext) {
        let _guard = crate::testing::lock();
        cx.update(crate::testing::init);
        let (mut visual, _) = crate::testing::open_window(cx, |_, cx| cx.new(|_| glint_kit::testing::Host));
        // A view with a folder in its right part, from x = 50 on.
        let heard = Rc::new(RefCell::new(Vec::new()));
        let hear = {
            let heard = heard.clone();
            move |event: DropEvent, answers: &DropAnswers, _: &mut Window, _: &mut App| {
                let (what, x) = match event {
                    DropEvent::Enter { x, .. } => ("enter", x),
                    DropEvent::Over { x, .. } => ("over", x),
                    DropEvent::Leave => ("leave", 0.),
                    DropEvent::Drop { x, .. } => ("drop", x),
                };
                answers.set(if x < 50. { Answer::Refuse } else { into(folder_on("C:")) });
                RefCell::borrow_mut(&heard).push(what);
            }
        };
        let (sender, events) = async_channel::unbounded();
        let answers = DropAnswers::default();
        let asked = visual.update(|window, cx| listen(events, answers.clone(), hear, window, cx));
        let window = test_window();
        let handler = Handler::new(window.handle(), sender, answers, asked);

        let files = vec![PathBuf::from(r"C:\Docs\report.txt")];
        assert_eq!(handler.enter(files.clone(), drag(20, PLAIN)).effect, Effects::NONE);
        assert_eq!(handler.over(drag(140, PLAIN)).effect, Effects::MOVE);
        assert_eq!(handler.over(drag(30, PLAIN)).effect, Effects::NONE);
        assert_eq!(heard.take(), ["enter", "over", "over"]);

        // From inside one of GPUI's callbacks the views can't be asked: the last answer stands, until they have heard.
        let busy = visual.update(|_, _| handler.over(drag(150, PLAIN)));
        assert_eq!(busy.effect, Effects::NONE);
        assert!(heard.borrow().is_empty());
        visual.run_until_parked();
        assert_eq!(handler.over(drag(150, PLAIN)).effect, Effects::MOVE);

        // They hear of a drop once OLE's call is over, and before whatever is dragged over the window next.
        assert_eq!(handler.dropped(files.clone(), None, drag(150, CONTROL)), Effects::COPY);
        assert_eq!(heard.take(), ["over"]);
        let _ = handler.enter(files, drag(20, PLAIN));
        visual.run_until_parked();
        assert_eq!(heard.take(), ["drop", "enter"]);
    }

    #[test]
    fn files_without_a_path_are_copied_into_a_folder_and_go_nowhere_else() {
        let window = test_window();
        let (handler, _events, answers) = handler(window.handle());
        let over = |answer: Answer, keys: Keys| {
            answers.set(answer);
            handler.over(drag(40, keys)).effect
        };
        handler.enter(vec![PathBuf::from("photo.jpg")], drag(20, PLAIN));
        for keys in [PLAIN, SHIFT, ALT] {
            assert_eq!(over(into(folder_on("C:")), keys), Effects::COPY);
        }
        // The Recycle Bin, and the places that keep where a file is, such as the basket.
        assert_eq!(over(into(DropPlace::RecycleBin), PLAIN), Effects::NONE);
        assert_eq!(over(into(DropPlace::Aside), PLAIN), Effects::NONE);
        answers.set(into(folder_on("C:")));
        let only_links = Drag {
            allowed: Effects::LINK,
            ..drag(40, PLAIN)
        };
        assert_eq!(handler.over(only_links).effect, Effects::NONE);
    }

    #[test]
    fn a_drop_where_nothing_takes_it_is_told_as_a_drag_that_left() {
        let window = test_window();
        let (handler, events, answers) = handler(window.handle());
        let files = vec![PathBuf::from(r"C:\Docs\report.txt")];
        let _ = handler.enter(files.clone(), drag(20, PLAIN));
        answers.set(Answer::Refuse);
        assert_eq!(handler.dropped(files, None, drag(20, PLAIN)), Effects::NONE);
        assert!(matches!(events.try_recv(), Ok(DropEvent::Enter { .. })));
        assert_eq!(events.try_recv(), Ok(DropEvent::Leave));
        assert!(events.try_recv().is_err());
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
        for offer in [Offer::Any, Offer::CopyOnly] {
            let drag = cx.update(|cx| start_drag_out(cx, "nowhere", vec![PathBuf::from(r"C:\Docs\report.txt")], offer));
            let failed = async_runtime::block_on(drag);
            assert!(matches!(failed, Err(DragError::NoWindow)), "{offer:?}: {failed:?}");
        }
    }

    #[test]
    fn each_way_core_ends_a_drag_is_one_end() {
        let ends = [
            DragOutcome::Copied,
            DragOutcome::Moved,
            DragOutcome::Linked,
            DragOutcome::NoEffect,
            DragOutcome::Released,
        ]
        .map(DragEnd::from);
        assert_eq!(
            ends,
            [
                DragEnd::Dropped(DropEffect::Copy),
                DragEnd::Dropped(DropEffect::Move),
                DragEnd::Dropped(DropEffect::Link),
                DragEnd::Dropped(DropEffect::None),
                DragEnd::Released,
            ]
        );
    }

    /// Bug: the notice of a drag that failed said why in English, whatever the interface's language.
    #[test]
    fn a_failed_drag_says_why_in_the_interfaces_language() {
        use glint_model::i18n::{Language, speaking};
        let said = speaking(Language::Pseudo, || {
            [DragError::NoWindow, DragError::Task(JoinError::Stopped)].map(|error| error.to_string())
        });
        for reason in said {
            assert!(reason.starts_with('[') && reason.ends_with(']'), "{reason}");
        }
    }

    #[test]
    fn a_drag_out_allows_what_its_offer_says() {
        assert_eq!(Offer::Any.allowed(), Effects::COPY | Effects::MOVE | Effects::LINK);
        assert_eq!(Offer::CopyOnly.allowed(), Effects::COPY);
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
