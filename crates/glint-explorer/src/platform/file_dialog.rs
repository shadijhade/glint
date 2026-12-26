//! A window that answers another program's Open, Save As or folder dialog ([`glint_core::file_dialog`]).
//!
//! The main Glint starts a process for each dialog ([`serve`], [`command_line`]). That process is a secondary window in
//! all that it leaves to the main one (`secondary`): it has no tray and no updater, and it writes no saved state. Two
//! things are its own. It reads what the program asks for while its window is made (`begin`, [`read`]), and it
//! stays when the main Glint ends, as the program still waits for an answer.
//!
//! Views ask [`asked`] whether their window is such a one. It says nothing in every other window, so what is drawn and
//! done for a dialog alone hangs on it.

use super::launch::{Request, Startup};
use super::secondary::{self, MAIN, SecondaryWindow};
use crate::core_bridge::{Core, CoreEvent};
use crate::{persistence, state};
use glint_core::crash;
use glint_core::file_dialog::{Asked, Said, set_settings, watch};
use glint_model::file_dialog::{Offered, program_name};
use glint_model::location::{Location, Place};
use glint_win::window::Hwnd;
use gpui_kit::{App, Global};
use std::cell::RefCell;
use std::ffi::OsString;
use std::rc::Rc;
use std::sync::{Mutex, PoisonError};
use std::thread::JoinHandle;

mod window;

pub use window::{place, size};

/// The window of the dialog that this process answers.
const DIALOG: &str = "--file-dialog";

/// The command line, without the program, of the Glint that answers `dialog`. `parse` reads it back.
#[must_use]
pub fn command_line(dialog: Hwnd) -> Vec<OsString> {
    vec![
        DIALOG.into(),
        dialog.raw().to_string().into(),
        MAIN.into(),
        std::process::id().to_string().into(),
    ]
}

/// The dialog and the main Glint that a command line of [`command_line`]'s names. `None` for any other; an error for
/// one that starts like it and isn't.
///
/// # Errors
///
/// What was given in place of the two numbers.
fn parse(args: &[OsString]) -> Result<Option<(Hwnd, u32)>, String> {
    let text: Vec<&str> = args.iter().map(|arg| arg.to_str().unwrap_or_default()).collect();
    match text.as_slice() {
        [DIALOG, dialog, MAIN, main] => match (dialog.parse(), main.parse()) {
            (Ok(dialog), Ok(main)) => Ok(Some((Hwnd::from_raw(dialog), main))),
            _ => Err(format!("{dialog:?} and {main:?}")),
        },
        [DIALOG, rest @ ..] => Err(format!("{rest:?}")),
        _ => Ok(None),
    }
}

/// What the program asks for, as a thread of its own reads it from the dialog since the process began.
static READING: Mutex<Option<JoinHandle<Option<Asked>>>> = Mutex::new(None);

/// How this process starts when its command line names a dialog to answer, and `None` when it doesn't. Reading the
/// dialog begins here, as its program can take a moment to say everything. The main Glint starts this one before it
/// knows that the dialog can be answered, so what was read counts only once that one hands the dialog over.
pub(super) fn begin(args: &[OsString]) -> Option<Startup> {
    let (dialog, main) = match parse(args) {
        Ok(named) => named?,
        Err(wrong) => {
            crash::note(format_args!("{DIALOG} can't take {wrong}"));
            return Some(Startup::Exit);
        }
    };
    let reading = glint_core::named_thread("file-dialog-read", move || {
        let asked = Asked::read(dialog)?;
        glint_core::file_dialog::is_handed_over(dialog, main).then_some(asked)
    });
    *READING.lock().unwrap_or_else(PoisonError::into_inner) = Some(reading);
    secondary::enter(SecondaryWindow {
        // Until it is known where the program is ([`first_folder`]).
        folder: Location::Place(Place::ThisPc),
        at: None,
        size: None,
        main: Some(main),
    });
    Some(Startup::Run(Request::default()))
}

/// What [`read`] found.
pub enum Read {
    /// This process answers no dialog.
    NoDialog,
    /// What the program asks for.
    Asked(Box<Asked>),
    /// The dialog has gone, says too little to be answered, or was left to Windows by the main Glint: it is Windows'
    /// again once this process ends.
    Gone,
}

/// Waits for what the program asks for, once and at start: no window is there yet to be kept waiting.
#[must_use]
pub fn read() -> Read {
    let Some(reading) = READING.lock().unwrap_or_else(PoisonError::into_inner).take() else {
        return Read::NoDialog;
    };
    // One that panicked is in the crash log.
    match reading.join().ok().flatten() {
        Some(asked) => Read::Asked(Box::new(asked)),
        None => Read::Gone,
    }
}

/// What the program asks for, in the window that answers it.
struct Answering(Asked);

impl Global for Answering {}

/// Has this window answer the dialog of `asked`.
pub fn answer(cx: &mut App, asked: Asked) {
    cx.set_global(Answering(asked));
}

/// What the program asks for in the dialog that this window answers. `None` in every other window.
#[must_use]
pub fn asked(cx: &App) -> Option<&Asked> {
    cx.try_global::<Answering>().map(|answering| &answering.0)
}

/// Whether this window answers a dialog.
#[must_use]
pub fn is_one(cx: &App) -> bool {
    cx.has_global::<Answering>()
}

/// The folders to offer beside the dialog: the ones that are open in Glint, and the ones the program used.
#[must_use]
pub fn offered(cx: &App) -> Offered {
    let used = asked(cx)
        .and_then(|asked| asked.program.as_deref())
        .zip(persistence::app(cx))
        .map_or(&[][..], |(program, app)| {
            app.file_dialogs.folders(&program_name(program))
        });
    Offered::of(persistence::main_session(cx), used)
}

/// The folder the window opens on: the one the dialog shows, else the one the program used last, else the one in front
/// in Glint. `None` leaves it to the explorer, which has the home folder.
#[must_use]
pub fn first_folder(cx: &App) -> Option<Location> {
    let shown = asked(cx)
        .and_then(|asked| asked.folder.clone())
        .map(Location::from_path);
    shown.or_else(|| {
        let Offered { open, used } = offered(cx);
        used.into_iter().chain(open).next()
    })
}

/// In the main Glint: its dialogs open in place of Windows' as Settings says, now and after each change, and what is to
/// be remembered of them is kept.
pub fn serve(cx: &mut App) {
    let Some(app) = cx.try_global::<Core>().map(|core| core.app.clone()) else {
        return;
    };
    follow(cx);
    watch(&app, command_line);
}

/// [`serve`] without taking the dialogs.
fn follow(cx: &mut App) {
    let events = cx.global::<Core>().events.clone();
    let handed = Rc::new(RefCell::new(state::settings(cx).file_dialogs.clone()));
    set_settings(&handed.borrow());
    cx.observe_global::<state::UiState>(move |cx| {
        let settings = &state::settings(cx).file_dialogs;
        if *handed.borrow() != *settings {
            handed.borrow_mut().clone_from(settings);
            set_settings(settings);
        }
    })
    .detach();
    cx.subscribe(&events, |_, event: &CoreEvent, cx| {
        if let CoreEvent::FileDialog { program, said } = event {
            keep(program, said, cx);
        }
    })
    .detach();
}

/// Keeps what a window that answered a dialog of `program` said.
fn keep(program: &str, said: &Said, cx: &mut App) {
    match said {
        Said::Shown => {}
        Said::Answered { folder } => persistence::update_app(cx, |app| app.file_dialogs.used(program, folder)),
        Said::Closes { width, height, preview } => persistence::update_app(cx, |app| {
            app.file_dialogs.size = Some((*width, *height));
            app.file_dialogs.preview = *preview;
        }),
        Said::LeaveProgram => state::update(cx, |settings| settings.file_dialogs.leave_to_windows(program)),
    }
}

#[cfg(any(test, feature = "test-support"))]
pub mod testing;
#[cfg(test)]
mod tests;
