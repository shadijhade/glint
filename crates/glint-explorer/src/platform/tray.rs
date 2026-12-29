//! The tray icon, the global hotkey and Start with Windows, as Settings → Quick search turns them on.
//!
//! [`init`] makes a hidden window on the UI thread, whose procedure handles the tray's messages and shows its menu, so
//! that modal loop runs from the message pump, never inside a GPUI callback. The hotkey's thread only posts to that
//! window, so every callback runs on the UI thread. On `TaskbarCreated`, which Explorer sends when it restarts, the
//! icon is added again.
//!
//! A secondary window (`platform::secondary`) has none of this, and isn't kept running in the tray when closed. The
//! icon is Glint.exe's resource 1, or a stock icon in a build without it.

use crate::t;
use crate::unheard::{Unheard, unheard};
use glint_core::portable::looked_after;
use glint_win::CallError;
use glint_win::hotkey::{Hotkey, Stopper};
use glint_win::icon::SharedIcon;
use glint_win::menu::PopupMenu;
use glint_win::message::{AppMessage, Poster, Procedure, Window};
use glint_win::tray::{Click, Refused, TrayIcon};
use glint_win::window::{Hwnd, Point};
use gpui_kit::SharedString;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND, WIN32_ERROR};
use windows::Win32::System::Registry::KEY_SET_VALUE;
use windows_registry::CURRENT_USER;

/// What the tray and the hotkey ask the app to do. Each runs on the UI thread, from the message pump (never
/// inside a GPUI callback), so a callback should hand its work to GPUI (an `AsyncApp`, a `Window` update) and
/// return.
#[derive(Clone)]
pub struct Callbacks {
    /// Show and focus the main window (a click on the icon, the menu's Open Glint).
    pub open_main: Arc<dyn Fn() + Send + Sync>,
    /// Show (or put away) the Quick Search window (the hotkey, the menu's Quick search).
    pub quick_search: Arc<dyn Fn() + Send + Sync>,
    /// Quit Glint for real (the menu's Quit Glint).
    pub quit: Arc<dyn Fn() + Send + Sync>,
}

/// Why the tray icon couldn't be shown.
#[derive(Debug, thiserror::Error)]
pub enum TrayError {
    /// The hidden window that holds the icon wasn't made.
    #[error("{}", t!("The tray isn't ready"))]
    NotReady,
    /// Explorer wouldn't show the icon.
    #[error("{}", t!("Windows wouldn't add Glint's icon to the tray"))]
    Refused(#[from] Refused),
}

/// Why the quick search shortcut couldn't be set. Each reads as what to tell the person.
#[derive(Debug, thiserror::Error)]
pub enum HotkeyError {
    /// The text isn't a shortcut [`parse`] accepts.
    #[error("{}", t!("“{shortcut}” isn't a shortcut Glint knows", shortcut = shortcut))]
    Unknown {
        /// The text that was given.
        shortcut: String,
    },
    /// Windows wouldn't register the shortcut, so another app has it. No source when the listener thread ended
    /// without answering.
    #[error(
        "{}",
        t!(
            "{shortcut} is already used by another app: choose another one in Settings → Quick search",
            shortcut = shortcut
        )
    )]
    Taken {
        /// The shortcut that is taken, as it was given.
        shortcut: String,
        /// Windows' error from registering it, or `None` when the listener thread ended without answering.
        #[source]
        source: Option<CallError>,
    },
}

/// Why Start with Windows couldn't be changed.
#[derive(Debug, thiserror::Error)]
pub enum StartupError {
    /// Glint isn't installed and this program's own path is unknown.
    #[error("{}", t!("Couldn't tell where Glint is"))]
    NoExe(#[source] std::io::Error),
    /// The Run key couldn't be written, or its value deleted. It reads as the system words the error.
    #[error(transparent)]
    Registry(std::io::Error),
    /// The Store's startup task couldn't be found, enabled or disabled. It reads as Windows' description.
    #[error("{}", .0.message())]
    Task(#[source] windows::core::Error),
    /// The person turned Glint off in Windows' Startup apps, which alone can turn it on again.
    #[error("{}", t!("Glint is turned off in Windows' Startup apps (Settings → Apps → Startup)"))]
    TurnedOff,
    /// Windows won't let Glint start for another reason, such as a policy.
    #[error("{}", t!("Windows doesn't let Glint start when you sign in"))]
    Refused,
}

/// The wired callbacks, once [`init`] has run.
static CALLBACKS: Mutex<Option<Callbacks>> = Mutex::new(None);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    // A callback that panicked must not turn the tray off for good.
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Runs one of the wired callbacks, outside the lock so it may call back into this module.
fn call(pick: impl Fn(&Callbacks) -> Arc<dyn Fn() + Send + Sync>) {
    let callback = lock(&CALLBACKS).as_ref().map(pick);
    if let Some(callback) = callback
        && std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| callback())).is_err()
    {
        glint_core::crash::note(format_args!("a tray callback panicked"));
    }
}

/// The tray icon's message: a click on it.
const WM_TRAY: AppMessage = AppMessage::app(0x20);
/// Posted by the hotkey thread: the shortcut was pressed.
const WM_SHORTCUT: AppMessage = AppMessage::app(0x21);
/// Glint.exe's icon resource id.
const ICON_RESOURCE: u16 = 1;
/// The menu's commands.
const CMD_OPEN: usize = 1;
const CMD_SEARCH: usize = 2;
const CMD_QUIT: usize = 3;

/// The hidden window and its icon. The icon comes first, so it is taken away before the window closes.
struct Tray {
    icon: TrayIcon,
    window: Window,
}

thread_local! {
    /// The tray, which [`init`] makes on the UI thread and [`shutdown`] closes there. It is shared rather than
    /// borrowed while in use, as the window's procedure can run again inside a call that uses it.
    static TRAY: RefCell<Option<Rc<Tray>>> = const { RefCell::new(None) };
}

/// What posts to the hidden window from the hotkey thread (None before [`init`] and after [`shutdown`]).
static POSTER: Mutex<Option<Poster>> = Mutex::new(None);
/// Windows' `TaskbarCreated` message (Explorer restarted), registered by [`init`].
static TASKBAR_CREATED: OnceLock<AppMessage> = OnceLock::new();
/// Whether the icon is wanted, as Settings says: Glint keeps running in the tray and its icon isn't hidden.
static TRAY_WANTED: AtomicBool = AtomicBool::new(false);
/// Whether closing the main window hides it in the tray instead of quitting.
static KEEP_RUNNING: AtomicBool = AtomicBool::new(false);
/// Whether the shell accepted version 4 callbacks (otherwise the older format is read).
static VERSION4: AtomicBool = AtomicBool::new(true);
/// How many times `TaskbarCreated` made the icon come back (for tests).
static READDED: AtomicU32 = AtomicU32::new(0);

/// The tray, on the UI thread once [`init`] has made it. None while the thread's locals are torn down.
fn tray() -> Option<Rc<Tray>> {
    TRAY.try_with(|tray| tray.borrow().clone()).ok().flatten()
}

fn poster() -> Option<Poster> {
    *lock(&POSTER)
}

/// Makes the hidden window and wires the callbacks. Call once, on the UI thread, at start (`run()`), after
/// `core_bridge::init`. A second call only replaces the callbacks. `false` if Windows refused the window
/// (the tray and the hotkey then do nothing).
pub fn init(callbacks: Callbacks) -> bool {
    if crate::platform::secondary::is_secondary() {
        return false;
    }
    *lock(&CALLBACKS) = Some(callbacks);
    if tray().is_some() {
        return true;
    }
    let Ok(window) = Window::hidden::<TrayProcedure>("GlintTrayWindow", "Glint tray") else {
        return false;
    };
    if let Ok(message) = AppMessage::registered("TaskbarCreated") {
        let _ = TASKBAR_CREATED.set(message);
    }
    // A bare build has no icon resource, and then Windows' stock icon stands in.
    let picture = SharedIcon::small_resource(ICON_RESOURCE)
        .or_else(|_| SharedIcon::application())
        .ok();
    let icon = TrayIcon::new(&window, WM_TRAY, picture);
    *lock(&POSTER) = Some(window.poster());
    TRAY.with(|tray| *tray.borrow_mut() = Some(Rc::new(Tray { icon, window })));
    true
}

/// Takes the icon and the hotkey away and closes the hidden window. Call when the app quits (otherwise Explorer
/// keeps a dead icon until the pointer passes over it). Safe to call twice.
pub fn shutdown() {
    if let Some(listener) = lock(&LISTENER).take() {
        stop(listener);
    }
    TRAY_WANTED.store(false, Ordering::SeqCst);
    *lock(&POSTER) = None;
    // Taken out before it is dropped, as closing the window runs its procedure.
    let tray = TRAY.with(|tray| tray.borrow_mut().take());
    drop(tray);
}

/// The tray window's messages: clicks on the icon, the global shortcut, and Explorer starting again.
struct TrayProcedure;

impl Procedure for TrayProcedure {
    fn handle(_: Hwnd, message: AppMessage, wparam: usize, lparam: isize) -> Option<isize> {
        if Some(&message) == TASKBAR_CREATED.get() {
            // Explorer restarted and lost every icon, so ours goes back.
            if TRAY_WANTED.load(Ordering::SeqCst) {
                READDED.fetch_add(1, Ordering::SeqCst);
                if let Some(tray) = tray() {
                    // Explorer gives no reason, and there is no one to tell: the setting stays on for next time.
                    let _ = add_icon(&tray);
                }
            }
        } else if message == WM_TRAY {
            match glint_win::tray::click(VERSION4.load(Ordering::SeqCst), wparam, lparam) {
                Some(Click::Open) => call(|c| c.open_main.clone()),
                Some(Click::Menu(at)) => show_menu(at),
                None => {}
            }
        } else if message == WM_SHORTCUT {
            call(|c| c.quick_search.clone());
        } else {
            return None;
        }
        Some(0)
    }
}

/// What the icon says under the pointer: which Glint it is, as a portable one can run beside the PC's own.
#[must_use]
pub fn tip() -> SharedString {
    if glint_core::portable::is_portable() {
        t!("Glint (portable)")
    } else {
        t!("Glint")
    }
}

/// Puts the icon in the tray. Used on turning it on and on `TaskbarCreated`.
///
/// # Errors
///
/// When Explorer won't show the icon.
fn add_icon(tray: &Tray) -> Result<(), Refused> {
    let version4 = tray.icon.show(&tip())?;
    VERSION4.store(version4, Ordering::SeqCst);
    Ok(())
}

/// The menu at `at`, or at the pointer: Open Glint, Quick search, Quit Glint. Its modal loop runs here, in the
/// window's procedure, from the message pump.
fn show_menu(at: Option<Point>) {
    let chosen = {
        let Some(tray) = tray() else { return };
        let Ok(mut menu) = PopupMenu::new() else { return };
        for (command, text) in [
            (CMD_OPEN, t!("Open Glint")),
            (CMD_SEARCH, t!("Quick search")),
            (CMD_QUIT, t!("Quit Glint")),
        ] {
            // An item Windows refuses is left out of the menu.
            let _ = menu.append(command, &text);
        }
        menu.choose(&tray.window, at, crate::i18n::is_rtl())
    };
    match chosen {
        Some(CMD_OPEN) => call(|c| c.open_main.clone()),
        Some(CMD_SEARCH) => call(|c| c.quick_search.clone()),
        Some(CMD_QUIT) => call(|c| c.quit.clone()),
        _ => {}
    }
}

/// Shows or removes the icon, as Settings → Quick search says. Whether Glint keeps running is apart from it
/// ([`set_keep_running`]), as the icon can be hidden. UI thread. An error if the window or the icon couldn't be made.
///
/// # Errors
///
/// When the tray's window or its icon can't be made.
pub fn set_tray(on: bool) -> Result<(), TrayError> {
    if crate::platform::secondary::is_secondary() {
        return Ok(());
    }
    TRAY_WANTED.store(on, Ordering::SeqCst);
    let tray = tray();
    if !on {
        if let Some(tray) = tray {
            tray.icon.hide();
        }
        return Ok(());
    }
    let tray = tray.ok_or(TrayError::NotReady)?;
    add_icon(&tray)?;
    Ok(())
}

/// Whether closing the main window hides it in the tray (set by [`set_keep_running`]).
pub fn keep_running() -> bool {
    !crate::platform::secondary::is_secondary() && KEEP_RUNNING.load(Ordering::SeqCst)
}

/// Sets what [`keep_running`] answers, without touching the icon (a start with `--tray` before Settings loads).
pub fn set_keep_running(on: bool) {
    if crate::platform::secondary::is_secondary() {
        return;
    }
    KEEP_RUNNING.store(on, Ordering::SeqCst);
}

/// The thread listening for the shortcut, and what stops it.
type Listener = (Stopper, std::thread::JoinHandle<()>);
/// The process's one shortcut listener. [`set_hotkey`] replaces it and [`shutdown`] ends it, from any thread, so it
/// sits behind a lock.
static LISTENER: Mutex<Option<Listener>> = Mutex::new(None);

/// "Ctrl+Alt+Space" as `RegisterHotKey`'s modifiers and virtual key. A key alone is refused (it would be swallowed
/// everywhere). Letters, digits, Space and F1 to F12; modifiers Ctrl, Alt, Shift and Win.
pub fn parse(shortcut: &str) -> Option<(u32, u32)> {
    let (mut modifiers, mut key) = (0, None);
    for part in shortcut.split('+').map(str::trim) {
        match part.to_ascii_lowercase().as_str() {
            "ctrl" => modifiers |= 0x2,
            "alt" => modifiers |= 0x1,
            "shift" => modifiers |= 0x4,
            "win" => modifiers |= 0x8,
            "space" => key = Some(0x20),
            other if other.len() == 1 && other.as_bytes()[0].is_ascii_alphanumeric() => {
                key = Some(u32::from(other.as_bytes()[0].to_ascii_uppercase()));
            }
            other => {
                key = Some(
                    0x6F + other
                        .strip_prefix('f')?
                        .parse::<u32>()
                        .ok()
                        .filter(|n| (1..=12).contains(n))?,
                );
            }
        }
    }
    Some((modifiers, key?)).filter(|&(modifiers, _)| modifiers != 0)
}

/// Listens for the shortcut on a thread of its own (Windows sends it to the thread that registered it). A press
/// posts [`WM_SHORTCUT`] to the hidden window, so the callback runs on the UI thread.
///
/// # Errors
///
/// Why Windows wouldn't register the shortcut, or `None` when the thread ended without answering.
fn listen(modifiers: u32, key: u32) -> Result<Listener, Option<CallError>> {
    let (tx, rx) = std::sync::mpsc::channel();
    let thread = glint_core::named_thread("glint-shortcut", move || {
        let hotkey = match Hotkey::register(modifiers, key) {
            Ok(hotkey) => hotkey,
            // `listen` waits for this answer, so it is always heard.
            Err(error) => {
                unheard(tx.send(Err(error)), Unheard::Left);
                return;
            }
        };
        unheard(tx.send(Ok(hotkey.stopper())), Unheard::Left);
        hotkey.listen(|| {
            if let Some(poster) = poster() {
                let _ = poster.post(WM_SHORTCUT, 0, 0);
            }
        });
    });
    let stopper = rx.recv().map_err(|_| None)?.map_err(Some)?;
    Ok((stopper, thread))
}

/// Stops the listener and waits until it has let the shortcut go, so it can be taken again at once.
fn stop((stopper, thread): Listener) {
    // A thread that has already ended has nothing left to stop.
    let _ = stopper.stop();
    let _ = thread.join();
}

/// Turns the global shortcut on (`Some("Ctrl+Alt+Space")`) or off (`None` or blank), letting the old one go
/// first. Errors say what to tell the person (an unknown shortcut, or one another app has). Blocks briefly
/// while the listener thread starts or stops, so the window calls it off the UI thread.
///
/// # Errors
///
/// When the shortcut is unknown, or another app has it.
pub fn set_hotkey(shortcut: Option<&str>) -> Result<(), HotkeyError> {
    if crate::platform::secondary::is_secondary() {
        return Ok(());
    }
    // One change at a time: the old shortcut is let go before it's taken again.
    let mut listener = lock(&LISTENER);
    if let Some(old) = listener.take() {
        stop(old);
    }
    let Some(shortcut) = shortcut.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(());
    };
    let (modifiers, key) = parse(shortcut).ok_or_else(|| HotkeyError::Unknown {
        shortcut: shortcut.to_owned(),
    })?;
    let started = listen(modifiers, key).map_err(|source| HotkeyError::Taken {
        shortcut: shortcut.to_owned(),
        source,
    })?;
    *listener = Some(started);
    Ok(())
}

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
/// The Run value's name (the app's name, which the uninstallers expect to take out).
const RUN_NAME: &str = "Glint";
/// The Run value of a portable copy. All of them have one name, so that a copy whose folder has moved takes its own
/// over.
const RUN_PORTABLE: &str = "Glint (portable)";
/// The Store package's startup task (`AppxManifest`), which starts Glint with --tray.
const STARTUP_TASK: &str = "GlintTray";

/// Starts Glint in the tray when this user signs in, or stops doing so. The Microsoft Store copy uses its
/// package's startup task; every other copy the Run key, under the app's name, running the exe File Explorer's
/// entries run, as the uninstallers expect. A portable copy has a value of its own there, which starts nothing once
/// the copy is gone. Blocking (the Store's task waits on Windows): call it off the UI thread, as with
/// `async_runtime::spawn_blocking(move || tray::set_start_with_windows(on))`.
///
/// # Errors
///
/// When the Run key or the Store's startup task can't be changed, or a portable copy can't write down that it is to
/// start.
pub fn set_start_with_windows(enabled: bool) -> Result<(), StartupError> {
    // What starts with Windows is the main process's to decide.
    if crate::platform::secondary::is_secondary() {
        return Ok(());
    }
    // A debug build runs from a target folder: it must never change what an installed Glint starts with.
    if cfg!(debug_assertions) {
        return Ok(());
    }
    if glint_core::packaged() {
        return startup_task(enabled);
    }
    if glint_core::portable::is_portable() {
        let exe = std::env::current_exe().map_err(StartupError::NoExe)?;
        return start_portable(RUN_KEY, &exe, enabled);
    }
    let changed = if enabled {
        let exe = if let Some(exe) = installed_exe() {
            exe
        } else {
            let exe = std::env::current_exe().map_err(StartupError::NoExe)?;
            // A copy that was only unpacked has the settings of an installed one: the entry stays that one's.
            if !looked_after(&exe) && read_run(RUN_KEY, RUN_NAME).is_some_and(|command| runs_installed(&command)) {
                return Ok(());
            }
            exe
        };
        write_run(RUN_KEY, RUN_NAME, &run_command(&exe))
    } else {
        delete_run(RUN_KEY, RUN_NAME)
    };
    changed.map_err(|error| StartupError::Registry(error.into()))
}

/// Has Windows start this portable copy, the one at `exe`, when this user signs in, or not, by its value of the Run key
/// `key`. That is written down for this PC first, as the next start does as is written there. The value of another
/// portable copy stays, unless that one is gone.
///
/// # Errors
///
/// When that can't be written down, or the registry refuses the change.
fn start_portable(key: &str, exe: &std::path::Path, enabled: bool) -> Result<(), StartupError> {
    use glint_core::portable::{choices, choose};
    let remember = |on| choose(|choices| choices.start_with_windows = on);
    let before = choices().start_with_windows;
    remember(enabled).map_err(StartupError::Registry)?;
    let command = run_command(exe);
    let is_anothers = |value: String| value != command && runs(&value).is_some_and(std::path::Path::exists);
    let changed = if enabled {
        write_run(key, RUN_PORTABLE, &command)
    } else if read_run(key, RUN_PORTABLE).is_some_and(is_anothers) {
        Ok(())
    } else {
        delete_run(key, RUN_PORTABLE)
    };
    changed.map_err(|error| {
        // Nothing more can be done where that fails as well: the error is told.
        let _ = remember(before);
        StartupError::Registry(error.into())
    })
}

/// The Run value: the exe, quoted, and `--tray` so it starts hidden.
fn run_command(exe: &std::path::Path) -> String {
    format!("\"{}\" --tray", exe.display())
}

/// Whether `command`, a Run value as [`run_command`] writes it, starts a Glint that is still there and that an installer
/// looks after.
fn runs_installed(command: &str) -> bool {
    runs(command).is_some_and(|exe| exe.is_file() && looked_after(exe))
}

/// The exe that `command` starts, a Run value as [`run_command`] writes it.
fn runs(command: &str) -> Option<&std::path::Path> {
    let (exe, _) = command.strip_prefix('"')?.split_once('"')?;
    Some(std::path::Path::new(exe))
}

/// The exe File Explorer's entries run: this one when the setup program installed it, or a Scoop copy's `current`
/// link. A portable copy, one that was only unpacked or a dev build has none.
use glint_core::verbs::installed_exe;

/// Writes a string value under `key` in `HKEY_CURRENT_USER` (making the key if needed).
///
/// # Errors
///
/// When the registry refuses the write.
fn write_run(key: &str, name: &str, command: &str) -> windows::core::Result<()> {
    CURRENT_USER
        .options()
        .access(KEY_SET_VALUE.0)
        .create()
        .open(key)
        .and_then(|key| key.set_string(name, command))
}

/// Deletes a value; one that isn't there (or a missing key) counts as done.
///
/// # Errors
///
/// When the registry refuses to delete the value.
fn delete_run(key: &str, name: &str) -> windows::core::Result<()> {
    match CURRENT_USER
        .options()
        .access(KEY_SET_VALUE.0)
        .open(key)
        .and_then(|key| key.remove_value(name))
    {
        Err(e)
            if [ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND]
                .map(WIN32_ERROR::to_hresult)
                .contains(&e.code()) =>
        {
            Ok(())
        }
        result => result,
    }
}

/// A string value, if there is one.
fn read_run(key: &str, name: &str) -> Option<String> {
    use windows::Win32::System::Registry::KEY_QUERY_VALUE;
    use windows_registry::Type;
    let key = CURRENT_USER.options().access(KEY_QUERY_VALUE.0).open(key).ok()?;
    if key.get_type(name).ok()? != Type::String {
        return None;
    }
    Some(key.get_hstring(name).ok()?.to_string_lossy())
}

/// The Microsoft Store copy starts at sign-in by its package's startup task (`GlintTray`, which starts it with
/// --tray), as a Run key it wrote would be its own alone. Windows' Startup apps can turn it off, and then only
/// they can turn it on again.
///
/// # Errors
///
/// When the startup task can't be found, enabled or disabled, or Windows won't let it start Glint.
fn startup_task(enabled: bool) -> Result<(), StartupError> {
    use windows::ApplicationModel::{StartupTask, StartupTaskState};
    let task = StartupTask::GetAsync(&STARTUP_TASK.into())
        .and_then(|task| task.join())
        .map_err(StartupError::Task)?;
    if !enabled {
        return task.Disable().map_err(StartupError::Task);
    }
    match task
        .RequestEnableAsync()
        .and_then(|state| state.join())
        .map_err(StartupError::Task)?
    {
        StartupTaskState::Enabled | StartupTaskState::EnabledByPolicy => Ok(()),
        StartupTaskState::DisabledByUser => Err(StartupError::TurnedOff),
        _ => Err(StartupError::Refused),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_shortcuts() {
        assert_eq!(parse("Ctrl+Alt+Space"), Some((0x3, 0x20)));
        assert_eq!(parse("ctrl + shift + f"), Some((0x6, 0x46)));
        assert_eq!(parse("Alt+F12"), Some((0x1, 0x7B)));
        assert_eq!(parse("Win+1"), Some((0x8, 0x31)));
        assert_eq!(parse("Space"), None, "a key alone would swallow it everywhere");
        assert_eq!(parse("Ctrl+F13"), None);
        assert_eq!(parse("Ctrl+F0"), None);
        assert_eq!(parse("Ctrl+Alt"), None);
        assert_eq!(parse(""), None);
        assert_eq!(parse("Ctrl+Enter"), None);
        assert_eq!(parse("Ctrl+ب"), None, "non-ASCII keys aren't shortcuts");
    }

    #[test]
    fn run_command_quotes_the_exe_and_starts_in_the_tray() {
        let exe = std::path::Path::new(r"C:\Program Files\Glint\Glint.exe");
        assert_eq!(run_command(exe), r#""C:\Program Files\Glint\Glint.exe" --tray"#);
    }

    #[test]
    fn the_entry_of_an_installed_glint_is_told_from_every_other() {
        let folder = std::env::temp_dir().join(format!("glint-tray-entry-{}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("a folder");
        let file = |name: &str| {
            let path = folder.join(name);
            std::fs::write(&path, "").expect("a file");
            path
        };
        let exe = file("Glint.exe");
        // An older copy that was only unpacked: the newer one beside it takes the entry over, as it always did.
        assert!(!runs_installed(&run_command(&exe)));
        for installer in ["uninstall.exe", "install.json"] {
            let record = file(installer);
            assert!(runs_installed(&run_command(&exe)), "{installer}");
            assert!(
                !runs_installed(&run_command(&folder.join("gone.exe"))),
                "it isn't there"
            );
            std::fs::remove_file(record).expect("removes");
        }
        // What nobody's Glint wrote.
        for command in ["", "\"", "Glint.exe --tray"] {
            assert!(!runs_installed(command), "{command}");
        }
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_blank_shortcut_turns_the_hotkey_off_without_error() {
        set_hotkey(None).expect("no shortcut is off");
        set_hotkey(Some("   ")).expect("a blank shortcut is off");
        let unknown = set_hotkey(Some("Ctrl+Nope"));
        assert!(
            matches!(&unknown, Err(HotkeyError::Unknown { shortcut }) if shortcut == "Ctrl+Nope"),
            "{unknown:?}"
        );
    }

    #[test]
    fn each_error_reads_as_what_to_tell_the_person() {
        let unknown = HotkeyError::Unknown {
            shortcut: "Ctrl+Nope".into(),
        };
        assert_eq!(unknown.to_string(), "“Ctrl+Nope” isn't a shortcut Glint knows");
        let taken = HotkeyError::Taken {
            shortcut: "Ctrl+Alt+Space".into(),
            source: None,
        };
        assert_eq!(
            taken.to_string(),
            "Ctrl+Alt+Space is already used by another app: choose another one in Settings → Quick search"
        );
        assert_eq!(TrayError::NotReady.to_string(), "The tray isn't ready");
        assert_eq!(
            TrayError::Refused(Refused).to_string(),
            "Windows wouldn't add Glint's icon to the tray"
        );
        assert_eq!(
            StartupError::TurnedOff.to_string(),
            "Glint is turned off in Windows' Startup apps (Settings → Apps → Startup)"
        );
        assert_eq!(
            StartupError::Refused.to_string(),
            "Windows doesn't let Glint start when you sign in"
        );
        let denied = std::io::Error::from(std::io::ErrorKind::PermissionDenied);
        let text = denied.to_string();
        assert_eq!(StartupError::Registry(denied).to_string(), text, "the system's words");
    }

    #[test]
    fn a_secondary_window_has_no_tray_no_shortcut_and_closes_when_asked() {
        let _guard = crate::testing::lock();
        let _secondary = crate::platform::secondary::as_secondary(crate::platform::secondary::window_on("C:\\"));
        let callbacks = Callbacks {
            open_main: Arc::new(|| {}),
            quick_search: Arc::new(|| {}),
            quit: Arc::new(|| {}),
        };
        assert!(!init(callbacks), "no hidden window, so nothing to hear the tray");
        assert!(tray().is_none());
        // Turning the tray, the shortcut, Start with Windows and "keep running" on does nothing.
        set_tray(true).expect("no tray to fail");
        assert!(!TRAY_WANTED.load(Ordering::SeqCst));
        set_hotkey(Some("Ctrl+Alt+Space")).expect("no shortcut to fail");
        assert!(lock(&LISTENER).is_none(), "no listener thread for the shortcut");
        set_start_with_windows(true).expect("nothing starts with Windows");
        set_keep_running(true);
        assert!(!keep_running(), "closing the window closes it");
    }

    #[test]
    fn keep_running_follows_the_setting() {
        let _guard = crate::testing::lock();
        set_keep_running(true);
        assert!(keep_running());
        set_keep_running(false);
        assert!(!keep_running());
    }

    #[test]
    fn the_tray_follows_settings_as_the_app_applies_them() {
        let _guard = crate::testing::lock();
        // As startup/tray_settings.rs applies Settings → Quick search: what closing the window does, the icon, then
        // the shortcut. Before the tray's window is made, the icon can't be shown, and closing still keeps Glint.
        set_keep_running(true);
        let early = set_tray(true);
        assert!(matches!(early, Err(TrayError::NotReady)), "{early:?}");
        assert!(keep_running());
        // Turned off: closing quits, Explorer restarting doesn't bring the icon back, and the shortcut lets go.
        set_keep_running(false);
        set_tray(false).expect("nothing to take away");
        set_hotkey(None).expect("no shortcut is off");
        assert!(!keep_running());
        assert!(!TRAY_WANTED.load(Ordering::SeqCst));
        assert!(lock(&LISTENER).is_none());
    }

    /// A key of our own under HKCU, removed at the end, so the real Run key is never touched.
    struct TestKey(String);

    impl TestKey {
        fn new(tag: &str) -> Self {
            Self(format!(r"Software\GlintUiTests\tray-{tag}-{}", std::process::id()))
        }
    }

    impl Drop for TestKey {
        fn drop(&mut self) {
            let _ = CURRENT_USER.remove_tree(&self.0);
        }
    }

    #[test]
    fn the_run_value_is_written_read_and_removed() {
        let key = TestKey::new("run");
        assert_eq!(read_run(&key.0, "Glint"), None);
        let command = r#""C:\Users\شادي\Glint\Glint.exe" --tray"#;
        assert_eq!(write_run(&key.0, "Glint", command), Ok(()));
        assert_eq!(
            read_run(&key.0, "Glint").as_deref(),
            Some(command),
            "unicode paths survive"
        );
        assert_eq!(write_run(&key.0, "Glint", "other"), Ok(()), "writing again replaces");
        assert_eq!(read_run(&key.0, "Glint").as_deref(), Some("other"));
        assert_eq!(delete_run(&key.0, "Glint"), Ok(()));
        assert_eq!(read_run(&key.0, "Glint"), None);
        assert_eq!(delete_run(&key.0, "Glint"), Ok(()), "removing what isn't there is fine");
        assert_eq!(
            delete_run(&format!("{}\\missing", key.0), "Glint"),
            Ok(()),
            "so is a missing key"
        );
    }

    #[test]
    fn a_portable_copy_starts_with_the_pc_it_was_told_to_start_with() {
        use glint_core::portable::{choices, testing::as_portable};
        let key = TestKey::new("portable");
        let folder = std::env::temp_dir().join(format!("glint-tray-portable-{}", std::process::id()));
        let (here, there) = (folder.join("Glint.exe"), folder.join("other").join("Glint.exe"));
        std::fs::create_dir_all(folder.join("other")).expect("makes");
        let _pretended = as_portable(&folder);
        let value = || read_run(&key.0, RUN_PORTABLE);
        let start = |exe: &std::path::Path, on| start_portable(&key.0, exe, on).expect("the registry takes it");
        write_run(&key.0, RUN_NAME, "the installed one").expect("writes");
        start(&here, false);
        assert_eq!((value(), choices().start_with_windows), (None, false));
        start(&here, true);
        assert_eq!(
            (value(), choices().start_with_windows),
            (Some(run_command(&here)), true)
        );

        // The value of another copy, which is there or isn't.
        std::fs::write(&there, "").expect("writes");
        write_run(&key.0, RUN_PORTABLE, &run_command(&there)).expect("writes");
        start(&here, false);
        assert_eq!(
            (value(), choices().start_with_windows),
            (Some(run_command(&there)), false)
        );
        std::fs::remove_file(&there).expect("deletes");
        start(&here, false);
        assert_eq!(value(), None);
        assert_eq!(read_run(&key.0, RUN_NAME).as_deref(), Some("the installed one"));

        // Refused by the registry: it is off for the next start as well.
        assert!(start_portable("\\0", &here, true).is_err());
        assert!(!choices().start_with_windows);
        std::fs::remove_dir_all(&folder).expect("deletes");
    }

    #[test]
    fn the_tray_window_comes_up_and_goes_away() {
        let _guard = crate::testing::lock();
        let opened = Arc::new(AtomicBool::new(false));
        let seen = opened.clone();
        let nothing: Arc<dyn Fn() + Send + Sync> = Arc::new(|| {});
        assert!(init(Callbacks {
            open_main: Arc::new(move || seen.store(true, Ordering::SeqCst)),
            quick_search: nothing.clone(),
            quit: nothing,
        }));
        assert!(tray().is_some());
        assert!(poster().is_some());
        // A shortcut press arrives on the UI thread's pump as the callback; call the handler the way it would.
        call(|c| c.open_main.clone());
        assert!(opened.load(Ordering::SeqCst));
        shutdown();
        assert!(tray().is_none());
        assert!(poster().is_none());
        shutdown();
    }

    #[test]
    #[ignore = "adds a real icon to this PC's tray for a moment; run with --ignored"]
    fn explorer_restarting_brings_the_icon_back() {
        let _guard = crate::testing::lock();
        let nothing: Arc<dyn Fn() + Send + Sync> = Arc::new(|| {});
        assert!(init(Callbacks {
            open_main: nothing.clone(),
            quick_search: nothing.clone(),
            quit: nothing,
        }));
        let tray = tray().expect("the tray");
        let message = *TASKBAR_CREATED.get().expect("TaskbarCreated is registered");
        TRAY_WANTED.store(true, Ordering::SeqCst);
        let before = READDED.load(Ordering::SeqCst);
        // The window's procedure runs at once, on this thread.
        let _ = tray.window.send(message, 0, 0);
        assert_eq!(READDED.load(Ordering::SeqCst), before + 1);
        drop(tray);
        shutdown();
    }
}
