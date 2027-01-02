//! Glint's dialog in place of Windows' Open, Save As and folder dialogs, for every program on the PC, and of the ones
//! that Windows had before those and still shows: the Open and Save As dialogs of a program that listens in on its
//! dialog or has controls of its own in it, and the Browse For Folder dialog of older programs and installers.
//!
//! Nothing is loaded into the other program and nothing is changed in Windows. The dialog the program asked for stays the
//! real one: the main Glint hears it come to the front (`noticed`), makes it invisible where it is and starts another
//! Glint, whose window stands in its place. That one reads what the program asks for ([`Asked`]), and what is chosen in
//! its window is typed into the dialog, whose button is then pressed ([`Dialog::give`]). So the program hears of it as
//! it always does, and what it checks itself still counts.
//!
//! An invisible dialog with nothing in its place would leave the program stuck. So a thread of the main Glint stays with
//! each one until the other Glint has ended, and shows Windows' dialog again when that one is late, fails, or ends
//! without an answer. Each dialog is marked with the process that stands in for it: a Glint that starts later finds the
//! ones that an earlier one left behind ([`watch`]).

use crate::host::{AppHandle, Event};
use crate::{crash, dialogs};
use glint_model::file_dialog::{FileDialogSettings, program_name};
use glint_win::dialogs::is_dialog_box;
use glint_win::file_dialog::{Look, look};
use glint_win::process::image_path;
use glint_win::sync::NamedMutex;
use glint_win::window::{Hwnd, each_top_level};
use std::ffi::OsString;
use std::io::{self, BufRead as _, BufReader, Read};
use std::ops::ControlFlow;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread::ScopedJoinHandle;
use std::time::{Duration, Instant};

mod answer;
mod asked;
mod follow;
mod old;
mod said;
#[cfg(test)]
mod tests;
mod tree;

pub use answer::{Dialog, Outcome, Stands, Use, beside, read};
pub use asked::Asked;
pub use follow::{Heard, follow};
pub use said::Said;

/// The mark on a dialog that a Glint stands in for: the id of its process, or [`LEFT`].
const MARK: &str = "Glint.StandsInFor";
/// The mark on a dialog that is left to Windows. No process has this id.
const LEFT: usize = 1;

/// How long a dialog box has to show that it is a file dialog: a folder's takes a quarter of a second here.
const TOLD_WITHIN: Duration = Duration::from_millis(1500);
/// How often a dialog is looked at while something is expected of it.
const LOOK_EVERY: Duration = Duration::from_millis(4);
/// How long the other Glint has to show its window before Windows' dialog is shown again.
const SHOWN_WITHIN: Duration = Duration::from_secs(4);
/// How long the other Glint waits to hear that the dialog is its own ([`is_handed_over`]). The dialog's program can
/// take a while to let the dialog be hidden and to say what it is.
const HANDED_OVER_WITHIN: Duration = Duration::from_secs(5);

/// The command line, without the program, of a Glint that stands in for this dialog.
pub type CommandLine = fn(Hwnd) -> Vec<OsString>;

/// What the main Glint goes by when a dialog comes.
struct Watch {
    /// Whom to tell what is to be remembered, and how the other Glint is started. `None` in a Glint that isn't the main
    /// one, which takes no dialog.
    started: Option<(AppHandle, CommandLine)>,
    settings: FileDialogSettings,
    /// The dialog boxes that a thread looks at or stays with.
    in_hand: Vec<Hwnd>,
    /// The processes that stand in for a dialog now. Their own dialogs are Windows'.
    stand_ins: Vec<u32>,
}

/// Process-wide, as the thread that hears dialogs come is started apart from the window, whose settings it goes by.
static WATCH: Mutex<Watch> = Mutex::new(Watch {
    started: None,
    settings: FileDialogSettings {
        on: false,
        left_to_windows: Vec::new(),
    },
    in_hand: Vec::new(),
    stand_ins: Vec::new(),
});

fn watching() -> MutexGuard<'static, Watch> {
    WATCH.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Takes the dialogs that come from now on, as [`set_settings`] says, and shows those again that an earlier Glint left
/// hidden. `command_line` starts the Glint that stands in for one. What is to be remembered goes to `app` as
/// [`Event::FileDialog`].
pub fn watch(app: &AppHandle, command_line: CommandLine) {
    watching().started = Some((app.clone(), command_line));
    crate::spawn_or_note("file-dialog-heal", heal);
}

/// What the person chose, at start and whenever it changes. A dialog that Glint stands in for already stays as it is.
pub fn set_settings(settings: &FileDialogSettings) {
    watching().settings = settings.clone();
}

/// Another window came to the front: when it is a dialog box Glint may stand in for, a thread takes it from here. Called
/// for every window that comes there, on the thread that hears it, so it never waits.
pub(crate) fn noticed(front: Hwnd) {
    if !watching().settings.on || !is_dialog_box(front) || front.mark(MARK).is_some() {
        return;
    }
    let Some(turn) = InHand::take(front) else { return };
    crate::spawn_or_note("file-dialog", move || {
        if let Some((program, command_line, told)) = wanted(turn.0) {
            stand_in(turn.0, &program, told, SHOWN_WITHIN, |dialog| {
                start(command_line(dialog))
            });
        }
    });
}

/// A dialog box that one thread has in hand: no other takes it until this is dropped.
struct InHand(Hwnd);

impl InHand {
    fn take(window: Hwnd) -> Option<Self> {
        let mut watch = watching();
        if watch.in_hand.contains(&window) {
            return None;
        }
        watch.in_hand.push(window);
        Some(Self(window))
    }
}

impl Drop for InHand {
    fn drop(&mut self) {
        watching().in_hand.retain(|window| *window != self.0);
    }
}

/// Whether Glint is to stand in for `window`: the program that asks, how the other Glint is started, and what the
/// dialog box looks to be. It waits for a dialog box to show what it is, which takes one a moment after it came to the
/// front.
fn wanted(window: Hwnd) -> Option<(String, CommandLine, Look)> {
    let since = Instant::now();
    let told = loop {
        match look(window) {
            Look::Untold if since.elapsed() < TOLD_WITHIN => std::thread::sleep(LOOK_EVERY),
            Look::Other | Look::Untold => return None,
            told => break told,
        }
    };
    let program = program_name(&asking_program(window)?);
    let command_line = {
        let watch = watching();
        let (_, command_line) = watch.started.as_ref()?;
        let ours = watch.stand_ins.contains(&window.process_id());
        (watch.settings.opens_for(&program) && !ours).then_some(*command_line)?
    };
    Some((program, command_line, told))
}

/// Whether the dialog at `window`, which looks to be `told`, is one that Glint can answer. One of the looks from before
/// Vista says so only once Windows shows it.
fn answers(window: Hwnd, told: Look) -> bool {
    match told {
        Look::TreeDialog => tree::takes_paths(window),
        Look::OldDialog => old::is_told(window),
        Look::FileDialog => true,
        Look::Other | Look::Untold => false,
    }
}

/// The program that asks with `dialog`: the one whose window the dialog belongs to. A browser and a Store app have a
/// process of their own show it.
#[must_use]
pub fn asking_program(dialog: Hwnd) -> Option<PathBuf> {
    let window = dialog.owner().unwrap_or(dialog);
    let shows = window.process_id();
    let program = image_path(shows)?;
    if !program
        .file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case("ApplicationFrameHost.exe"))
    {
        return Some(program);
    }
    // A Store app's window is in a frame that Windows draws for all of them.
    let mut app = None;
    window.each_child(|child| {
        let process = child.process_id();
        if process == shows || process == 0 {
            return ControlFlow::Continue(());
        }
        app = Some(process);
        ControlFlow::Break(())
    });
    app.and_then(image_path).or(Some(program))
}

/// Starts this program again with `arguments`.
///
/// # Errors
///
/// When it can't be started.
fn start(arguments: Vec<OsString>) -> io::Result<Child> {
    Command::new(std::env::current_exe()?)
        .args(arguments)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
}

/// Has `start` start the Glint whose window takes the place of `dialog`, which looks to be `told`, hides the dialog, and
/// stays until that Glint has ended. One that doesn't say within `shown_within` that its window is up is stopped. A
/// dialog that Glint can't answer after all is seen again and left to Windows, and the Glint that was started for it is
/// stopped: it shows nothing before the dialog is its own ([`is_handed_over`]).
///
/// The other Glint is started at once, on a thread of its own. The dialog's program is still laying the dialog out
/// and answers nothing meanwhile, so hiding the dialog and asking it wait for that, for 40 to 150 ms here, which
/// the other Glint needs to start as well.
fn stand_in(
    dialog: Hwnd,
    program: &str,
    told: Look,
    shown_within: Duration,
    start: impl FnOnce(Hwnd) -> io::Result<Child> + Send,
) {
    let Some(mut hidden) = Hidden::take(dialog) else { return };
    let (ours, started) = std::thread::scope(|scope| {
        let starting = std::thread::Builder::new()
            .name("file-dialog-start".to_owned())
            .spawn_scoped(scope, || start(dialog));
        // Asked of a dialog that shows nothing any more. Windows tells that it comes to the front a moment before it
        // shows it, and one that is asked first is seen until it has answered, before Glint's window is.
        let ours = hidden.fade() && answers(dialog, told);
        (ours, starting.map(ScopedJoinHandle::join))
    });
    let mut child = match started {
        Ok(Ok(Ok(child))) => child,
        Ok(Ok(Err(error))) | Err(error) => {
            crash::note(format_args!("couldn't start Glint for a file dialog: {error}"));
            return;
        }
        Ok(Err(panic)) => std::panic::resume_unwind(panic),
    };
    let process = StandIn::of(&child);
    if !ours {
        // Both fail only for one that has ended.
        let _ = child.kill();
        let _ = child.wait();
        return;
    }
    hidden.is_for(process.0);
    let said = child.stdout.take().map_or_else(|| channel().1, heard);
    match said.recv_timeout(shown_within) {
        Ok(first) => std::iter::once(first).chain(said).for_each(|said| {
            hidden.is_over |= matches!(said, Said::Closes { .. });
            tell(program, said);
        }),
        // It ended before it said anything.
        Err(RecvTimeoutError::Disconnected) => {}
        Err(RecvTimeoutError::Timeout) => {
            crash::note(format_args!("Glint took too long to stand in for a file dialog"));
            // It fails only for one that has ended.
            let _ = child.kill();
        }
    }
    // What it said ends with it, so this doesn't wait.
    let _ = child.wait();
}

/// Has the window remember what the Glint that stood in for a dialog of `program` said.
fn tell(program: &str, said: Said) {
    let app = watching().started.as_ref().map(|(app, _)| app.clone());
    if let Some(app) = app
        && said != Said::Shown
    {
        app.emit(Event::FileDialog {
            program: program.to_owned(),
            said,
        });
    }
}

/// What a Glint that stands in for a dialog says on `output`, until it ends. A line that says nothing this one knows is
/// passed over.
fn heard(output: impl Read + Send + 'static) -> Receiver<Said> {
    let (say, hear) = channel();
    crate::spawn_or_note("file-dialog-lines", move || {
        for line in BufReader::new(output).lines().map_while(Result::ok) {
            if let Some(said) = Said::read(&line)
                && say.send(said).is_err()
            {
                return;
            }
        }
    });
    hear
}

/// A process that stands in for a dialog, known as one until this is dropped.
struct StandIn(u32);

impl StandIn {
    fn of(child: &Child) -> Self {
        watching().stand_ins.push(child.id());
        Self(child.id())
    }
}

impl Drop for StandIn {
    fn drop(&mut self) {
        watching().stand_ins.retain(|process| *process != self.0);
    }
}

/// A dialog that this Glint has taken, and that shows nothing while a window of Glint's is in its place. When this is
/// dropped it is shown again, unless it has its answer or has gone by then, or was left to Windows before.
struct Hidden {
    dialog: Hwnd,
    /// The process it is hidden for, as it is marked.
    by: usize,
    /// Whether the window in its place has said that it closes: the dialog was given its answer, or cancelled.
    is_over: bool,
    /// Tells the other Glint that this one has the dialog.
    _taken: NamedMutex,
}

impl Hidden {
    /// Marks `dialog` as this Glint's. `None` when another Glint has it, as a portable one beside the installed one may,
    /// and when Windows doesn't let this Glint mark it.
    fn take(dialog: Hwnd) -> Option<Self> {
        // The mark alone isn't enough: both Glints hear of the dialog at the same moment.
        let taken = NamedMutex::create(&taken_name(dialog)).ok()?;
        if taken.existed() || dialog.mark(MARK).is_some() {
            return None;
        }
        let by = std::process::id() as usize;
        // Marked first: a dialog that is hidden and not marked would never be found again.
        dialog.set_mark(MARK, Some(by)).ok()?;
        Some(Self {
            dialog,
            by,
            is_over: false,
            _taken: taken,
        })
    }

    /// Hides it. `false` when Windows doesn't let this Glint do that, as with a program that runs with more rights.
    fn fade(&self) -> bool {
        self.dialog.set_faded(true).is_ok()
    }

    /// It is hidden for process `process` from now on.
    fn is_for(&mut self, process: u32) {
        let by = process as usize;
        if self.dialog.set_mark(MARK, Some(by)).is_ok() {
            self.by = by;
        }
    }
}

impl Drop for Hidden {
    fn drop(&mut self) {
        // One that has its answer goes from the screen first, and its window a moment later. In front it would take the
        // front away from its program then, and with it from a browser whose window still waits for it (#224). One that no
        // window has answered may not be on the screen yet, and has to be seen once it is.
        let goes = self.is_over && !self.dialog.is_visible();
        if self.dialog.mark(MARK) == Some(self.by) && !goes {
            leave(self.dialog);
        }
    }
}

/// Whether this process is to stand in for `dialog`, for which the main Glint, process `main`, started it. That one
/// starts it before it knows that Glint can answer the dialog (`stand_in`), and marks the dialog as this process's
/// own once it does: this waits for that. `false` when the main Glint leaves the dialog to Windows instead, when it
/// says nothing for too long, and when the dialog has gone. A dialog that no Glint has marked was named to this
/// process by hand, and is taken as it is.
#[must_use]
pub fn is_handed_over(dialog: Hwnd, main: u32) -> bool {
    let (ours, main) = (std::process::id() as usize, main as usize);
    let since = Instant::now();
    loop {
        match dialog.mark(MARK) {
            Some(by) if by == ours => return true,
            Some(by) if by == main && since.elapsed() < HANDED_OVER_WITHIN => std::thread::sleep(LOOK_EVERY),
            Some(_) => return false,
            None => return dialog.is_window(),
        }
    }
}

/// The mutex that the Glint which hides `dialog` has.
fn taken_name(dialog: Hwnd) -> String {
    format!(r"Local\{MARK}.{:x}", dialog.raw())
}

/// Leaves `dialog` to Windows: it is seen again, and no Glint stands in for it any more.
fn leave(dialog: Hwnd) {
    // Both fail only for a dialog that has gone. The mark is first, as the dialog may come to the front once it is seen.
    let _ = dialog.set_mark(MARK, Some(LEFT));
    let _ = dialog.set_faded(false);
    dialog.bring_to_front();
}

/// Shows the dialogs again that are hidden for a Glint that has ended, as after a crash.
fn heal() {
    let mut forgotten = Vec::new();
    each_top_level(|window| {
        let by = window.mark(MARK).filter(|&by| by != LEFT);
        // Another program may have the id of one that has ended.
        if by.is_some_and(|by| !u32::try_from(by).is_ok_and(dialogs::is_glint)) {
            forgotten.push(window);
        }
        ControlFlow::Continue(())
    });
    forgotten.into_iter().for_each(leave);
}
