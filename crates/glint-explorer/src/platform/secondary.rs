//! More windows: "Open in new window" and a tab dragged out of its strip.
//!
//! The explorer is one global entity per process, so a window with folders and tabs of its own is another `Glint.exe`
//! process, in secondary mode, started with `--window <folder>` and the other options [`parse`] reads.
//!
//! A secondary window keeps nothing past its own life. It takes no single-instance name, tray, hotkey or updater, never
//! saves the session or writes `state.json`, follows the main window's settings ([`watch_file`]), and asks the main
//! window to open Settings ([`open_main_settings`]). It doesn't change what the main window keeps, such as the pinned
//! folders, and what it sets for itself, such as a quick setting, lasts as long as it does (`persistence`). The gates
//! are checks of [`is_secondary`] where something is written or started, and tests set secondary mode for their own
//! thread only (`as_secondary`).

use crate::kit::prelude::*;
use crate::t;
use glint_model::location::Location;
use glint_model::num::saturating_i32;
use std::ffi::{OsStr, OsString};
use std::fmt;
use std::os::windows::ffi::{OsStrExt as _, OsStringExt as _};
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

mod follow;

pub use follow::{FileWatch, follow_main_process, watch_file};

/// The folder the window opens on (and starts secondary mode).
pub const WINDOW: &str = "--window";
/// Where the window's top-left corner goes: `x,y` in screen pixels.
pub const AT: &str = "--at";
/// The window's size: `WxH` in pixels.
pub const SIZE: &str = "--size";
/// The main Glint process's id.
pub const MAIN: &str = "--main";

/// The biggest size accepted: far past any screen, small enough to keep every sum in range.
const MAX_SIZE: i32 = 32_768;

/// A secondary window as the command line describes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SecondaryWindow {
    /// The folder it opens on.
    pub folder: Location,
    /// Its top-left corner on the screen, when it was given.
    pub at: Option<(i32, i32)>,
    /// Its size in pixels, when it was given.
    pub size: Option<(i32, i32)>,
    /// The main Glint process, whose end closes this window.
    pub main: Option<u32>,
}

/// Why a command line isn't a secondary window's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ArgError {
    /// An option with no value after it.
    MissingValue(&'static str),
    /// An option whose value isn't one.
    BadValue {
        /// The option, with its dashes.
        option: &'static str,
        /// The value it was given, as text for the log.
        value: String,
    },
    /// An option given twice.
    Twice(&'static str),
    /// `--at`, `--size` or `--main` without `--window`.
    NeedsWindow(&'static str),
    /// Something a secondary window doesn't take, as text for the log.
    Unexpected(String),
}

impl fmt::Display for ArgError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ArgError::MissingValue(option) => write!(f, "{option} needs a value"),
            ArgError::BadValue { option, value } => write!(f, "{option} can't take {value:?}"),
            ArgError::Twice(option) => write!(f, "{option} was given twice"),
            ArgError::NeedsWindow(option) => write!(f, "{option} only goes with {WINDOW} <folder>"),
            ArgError::Unexpected(arg) => write!(f, "a window opened with {WINDOW} takes no {arg:?}"),
        }
    }
}

/// `--name=value` as (`--name`, Some(`value`)), `--name` as (`--name`, None).
fn split_option(arg: &OsStr) -> (OsString, Option<OsString>) {
    let units: Vec<u16> = arg.encode_wide().collect();
    let equals = units.iter().position(|&unit| unit == u16::from(b'='));
    match equals.and_then(|at| units.split_at_checked(at)) {
        Some((name, value)) if is_option(arg) => (
            OsString::from_wide(name),
            Some(OsString::from_wide(value.get(1..).unwrap_or_default())),
        ),
        _ => (arg.to_owned(), None),
    }
}

/// Whether `arg` starts with `--`, as an option does.
fn is_option(arg: &OsStr) -> bool {
    arg.as_encoded_bytes().starts_with(b"--")
}

/// `text` without the white space at either end, as `str::trim` cuts it, with every other unit kept.
fn trim(text: &OsStr) -> OsString {
    let units: Vec<u16> = text.encode_wide().collect();
    // Every white space character is one UTF-16 unit, and an unpaired surrogate isn't one.
    let space = |unit: &u16| char::from_u32(u32::from(*unit)).is_some_and(char::is_whitespace);
    let start = units.iter().position(|unit| !space(unit)).unwrap_or(units.len());
    let end = units
        .iter()
        .rposition(|unit| !space(unit))
        .map_or(start, |last| last + 1);
    OsString::from_wide(units.get(start..end).unwrap_or_default())
}

fn pair(text: &str, separators: &[char]) -> Option<(i32, i32)> {
    let (a, b) = text.split_once(separators)?;
    Some((a.trim().parse().ok()?, b.trim().parse().ok()?))
}

/// Reads a command line (without the program's own path), the folder with every unit kept. `Ok(None)` is a plain
/// Glint start (no `--window`); `Ok(Some(..))` a secondary window; an error says what is wrong, and the window isn't
/// opened.
///
/// # Errors
///
/// An [`ArgError`] when an option has no value or a bad one, is given twice, comes without `--window`, or the command
/// line has something else.
pub fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Option<SecondaryWindow>, ArgError> {
    let args: Vec<OsString> = args.into_iter().collect();
    let mut folder: Option<Location> = None;
    let mut at = None;
    let mut size = None;
    let mut main = None;
    let mut needs_window: Option<&'static str> = None;
    let mut others: Vec<&OsStr> = Vec::new();
    let mut iter = args.iter().map(OsString::as_os_str);
    while let Some(arg) = iter.next() {
        let (name, inline) = split_option(arg);
        let option = [WINDOW, AT, SIZE, MAIN]
            .into_iter()
            .find(|option| name.eq_ignore_ascii_case(option));
        let Some(option) = option else {
            others.push(arg);
            continue;
        };
        let value = match inline {
            Some(value) => value,
            // The next argument is the value, unless it is the next option.
            None => iter
                .next()
                .filter(|next| !is_option(next))
                .ok_or(ArgError::MissingValue(option))?
                .to_owned(),
        };
        let bad = || ArgError::BadValue {
            option,
            value: value.display().to_string(),
        };
        let twice = || ArgError::Twice(option);
        // The numbers are ASCII; a value that isn't text isn't one.
        let text = value.to_str();
        match option {
            WINDOW => {
                let value = trim(&value);
                if value.is_empty() {
                    return Err(bad());
                }
                if folder.replace(Location::from_path(value)).is_some() {
                    return Err(twice());
                }
            }
            AT => {
                let place = text.and_then(|text| pair(text, &[','])).ok_or_else(bad)?;
                if at.replace(place).is_some() {
                    return Err(twice());
                }
                needs_window.get_or_insert(AT);
            }
            SIZE => {
                let (w, h) = text.and_then(|text| pair(text, &['x', 'X'])).ok_or_else(bad)?;
                if !(1..=MAX_SIZE).contains(&w) || !(1..=MAX_SIZE).contains(&h) {
                    return Err(bad());
                }
                if size.replace((w, h)).is_some() {
                    return Err(twice());
                }
                needs_window.get_or_insert(SIZE);
            }
            _ => {
                let pid = text
                    .and_then(|text| text.trim().parse::<u32>().ok())
                    .filter(|pid| *pid > 0)
                    .ok_or_else(bad)?;
                if main.replace(pid).is_some() {
                    return Err(twice());
                }
                needs_window.get_or_insert(MAIN);
            }
        }
    }
    let Some(folder) = folder else {
        return match needs_window {
            Some(option) => Err(ArgError::NeedsWindow(option)),
            None => Ok(None),
        };
    };
    if let Some(other) = others.first() {
        return Err(ArgError::Unexpected(other.display().to_string()));
    }
    Ok(Some(SecondaryWindow { folder, at, size, main }))
}

/// The arguments (without the program's path) that start `window`, its folder with every unit kept; [`parse`] reads
/// them back.
#[must_use]
pub fn command_line(window: &SecondaryWindow) -> Vec<OsString> {
    let mut args = vec![OsString::from(WINDOW), window.folder.os_text().into_owned()];
    if let Some((x, y)) = window.at {
        args.extend([AT.into(), format!("{x},{y}").into()]);
    }
    if let Some((w, h)) = window.size {
        args.extend([SIZE.into(), format!("{w}x{h}").into()]);
    }
    if let Some(pid) = window.main {
        args.extend([MAIN.into(), pid.to_string().into()]);
    }
    args
}

/// This process's window, once [`enter`] made it secondary.
static MODE: OnceLock<SecondaryWindow> = OnceLock::new();

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    /// A test's own secondary mode, for its thread only ([`as_secondary`]).
    static TEST_MODE: std::cell::RefCell<Option<SecondaryWindow>> = const { std::cell::RefCell::new(None) };
}

/// Makes this process a secondary window (once, at start: `launch::begin` does). False if it already was one.
pub fn enter(window: SecondaryWindow) -> bool {
    MODE.set(window).is_ok()
}

/// This process's secondary window, or None in the main Glint.
pub fn current() -> Option<SecondaryWindow> {
    #[cfg(any(test, feature = "test-support"))]
    if let Some(test) = TEST_MODE.with(|mode| mode.borrow().clone()) {
        return Some(test);
    }
    MODE.get().cloned()
}

/// Whether this process is a secondary window: the writers, the updater, the tray and the rest check it.
pub fn is_secondary() -> bool {
    #[cfg(any(test, feature = "test-support"))]
    if TEST_MODE.with(|mode| mode.borrow().is_some()) {
        return true;
    }
    MODE.get().is_some()
}

/// The main Glint's process id: this process's own, or the one a secondary window was started with.
pub fn main_pid() -> u32 {
    current()
        .and_then(|window| window.main)
        .unwrap_or_else(std::process::id)
}

/// Secondary mode for the calling thread until the guard drops (tests; the process-wide switch is left alone).
#[cfg(any(test, feature = "test-support"))]
#[must_use]
pub fn as_secondary(window: SecondaryWindow) -> SecondaryGuard {
    TEST_MODE.with(|mode| *mode.borrow_mut() = Some(window));
    SecondaryGuard
}

/// A plain secondary window on the place `folder` names, read by [`Location::parse`], for tests.
#[cfg(any(test, feature = "test-support"))]
#[must_use]
pub fn window_on(folder: &str) -> SecondaryWindow {
    SecondaryWindow {
        folder: Location::parse(folder),
        at: None,
        size: None,
        main: None,
    }
}

/// Ends [`as_secondary`].
#[cfg(any(test, feature = "test-support"))]
pub struct SecondaryGuard;

#[cfg(any(test, feature = "test-support"))]
impl Drop for SecondaryGuard {
    fn drop(&mut self) {
        TEST_MODE.with(|mode| *mode.borrow_mut() = None);
    }
}

/// A process to start: Glint.exe and the arguments of a secondary window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Spawn {
    /// The program to start.
    pub exe: PathBuf,
    /// Its arguments, one per element.
    pub args: Vec<OsString>,
}

/// How a process is started: [`spawn_process`] in the app, a recorder in tests. Called off the UI thread.
pub type Spawner = Arc<dyn Fn(&Spawn) -> std::io::Result<()> + Send + Sync>;

struct Spawners(Spawner);

impl Global for Spawners {}

/// Makes `spawner` start the windows (tests).
#[cfg(any(test, feature = "test-support"))]
pub fn use_spawner(cx: &mut App, spawner: Spawner) {
    cx.set_global(Spawners(spawner));
}

/// Starts the process and lets it go: the new window outlives nothing of this one.
///
/// # Errors
///
/// When the process can't be started.
pub fn spawn_process(spawn: &Spawn) -> std::io::Result<()> {
    std::process::Command::new(&spawn.exe)
        .args(&spawn.args)
        .spawn()
        .map(|_child| ())
}

fn spawner(cx: &App) -> Spawner {
    cx.try_global::<Spawners>()
        .map_or_else(|| -> Spawner { Arc::new(spawn_process) }, |s| s.0.clone())
}

/// How much of the opener's size a new window gets (`0.85`), and the least it gets (`min_inner_size`).
const SIZE_SHARE: f32 = 0.85;
const MIN_SIZE: (f32, f32) = (500., 360.);
/// Where in a dropped tab's window the pointer sits: the window's corner is this far up and left of the drop.
const GRAB: (f32, f32) = (120., 20.);

/// The new window's size in pixels: 85% of the opener's (`logical` size in logical pixels, at `scale`), but at
/// least 500 x 360 logical.
#[must_use]
pub fn new_window_size(logical: (f32, f32), scale: f32) -> (i32, i32) {
    let scale = if scale.is_finite() && scale > 0. { scale } else { 1. };
    let one = |size: f32, least: f32| {
        let size = if size.is_finite() { size } else { least };
        let pixels = (size * scale * SIZE_SHARE).max(least * scale).round();
        saturating_i32(pixels.clamp(1., glint_model::num::nearest_f32(MAX_SIZE)))
    };
    (one(logical.0, MIN_SIZE.0), one(logical.1, MIN_SIZE.1))
}

/// The window's corner for a tab dropped at `drop` (screen pixels): up and left of it, so the pointer is on the
/// new window's title bar (`position((x - 120).max(0), (y - 20).max(0))`; here a place left of or above the
/// primary monitor stays, since the monitors can be there).
#[must_use]
pub fn corner_for_drop(drop: (i32, i32), scale: f32) -> (i32, i32) {
    let scale = if scale.is_finite() && scale > 0. { scale } else { 1. };
    let grab = |v: f32| saturating_i32((v * scale).round());
    (drop.0.saturating_sub(grab(GRAB.0)), drop.1.saturating_sub(grab(GRAB.1)))
}

/// A point in `window` (logical pixels) as screen pixels.
#[must_use]
pub fn screen_point(window: &Window, point: Point<Pixels>) -> (i32, i32) {
    let scale = window.scale_factor();
    let origin = window.bounds().origin;
    let at = |v: Pixels| (f32::from(v) * scale).round();
    (
        saturating_i32(at(origin.x) + at(point.x)),
        saturating_i32(at(origin.y) + at(point.y)),
    )
}

/// What starts a window on `folder` from `window`: its 85% size, the corner for a drop at `drop` (centred
/// without one) and the main process to follow.
fn window_for(window: &Window, folder: &Location, drop: Option<(i32, i32)>) -> SecondaryWindow {
    let scale = window.scale_factor();
    let bounds = window.bounds().size;
    SecondaryWindow {
        folder: folder.clone(),
        at: drop.map(|drop| corner_for_drop(drop, scale)),
        size: Some(new_window_size(
            (f32::from(bounds.width), f32::from(bounds.height)),
            scale,
        )),
        main: Some(main_pid()),
    }
}

/// Starts Glint.exe in secondary mode on `folder`: at screen point `drop` when a tab was dropped there, else centred.
/// The process starts off the UI thread; `then` runs once it has started. A failure says so in `window` ("Couldn't open
/// a new window") and `then` doesn't run.
pub fn open_window(
    window: &mut Window,
    cx: &mut App,
    folder: &Location,
    drop: Option<(i32, i32)>,
    then: impl FnOnce(&mut Window, &mut App) + 'static,
) {
    let args = command_line(&window_for(window, folder, drop));
    let spawner = spawner(cx);
    let started = cx.background_spawn(async move {
        let exe = std::env::current_exe()?;
        spawner(&Spawn { exe, args })
    });
    window
        .spawn(cx, async move |cx| match started.await {
            // What follows is for this window: one closed meanwhile has nothing left to follow up.
            Ok(()) => {
                cx.update(then).ok();
            }
            // A window closed meanwhile has no one to tell.
            Err(reason) => {
                cx.update(|window, cx| {
                    window.push_notification(
                        Notification::error(reason.to_string()).title(t!("Couldn't open a new window")),
                        cx,
                    );
                })
                .ok();
            }
        })
        .detach();
}

/// How the main instance is asked to open Settings (true once it took the request): the single-instance listener
/// in the app, a fake in tests. Called off the UI thread.
pub type MainAsk = Arc<dyn Fn(Option<String>) -> bool + Send + Sync>;

struct MainAsks(MainAsk);

impl Global for MainAsks {}

/// Makes `ask` carry the Settings request to the main instance (tests).
#[cfg(any(test, feature = "test-support"))]
pub fn use_main_ask(cx: &mut App, ask: MainAsk) {
    cx.set_global(MainAsks(ask));
}

/// Settings from a secondary window (`open_main_settings`): the main window opens them, at `section` when given,
/// and comes to the front. Says so in `window` when the main instance doesn't answer.
pub fn open_main_settings(window: &mut Window, cx: &mut App, section: Option<&str>) {
    let ask: MainAsk = cx.try_global::<MainAsks>().map_or_else(
        || -> MainAsk {
            Arc::new(|section: Option<String>| crate::platform::launch::ask_main_for_settings(section.as_deref()))
        },
        |a| a.0.clone(),
    );
    let section = section.map(str::to_string);
    let asked = cx.background_spawn(async move { ask(section) });
    window
        .spawn(cx, async move |cx| {
            if !asked.await {
                // A window closed meanwhile has no one to tell.
                cx.update(|window, cx| {
                    window.push_notification(
                        Notification::error(t!(
                            "Settings are kept by the main Glint window, and it isn't answering."
                        ))
                        .title(t!("Couldn't open Settings")),
                        cx,
                    );
                })
                .ok();
            }
        })
        .detach();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::explorer::fake::path_with_unit;
    use std::sync::PoisonError;
    use std::time::Duration;

    fn args(list: &[&str]) -> Vec<OsString> {
        list.iter().map(OsString::from).collect()
    }

    #[test]
    fn a_plain_start_is_not_a_window() {
        assert_eq!(parse(args(&[])), Ok(None));
        assert_eq!(parse(args(&["C:\\Work", "--tray"])), Ok(None));
    }

    #[test]
    fn the_whole_command_line_is_read_and_written_back_the_same() {
        let window = SecondaryWindow {
            folder: Location::from_path("C:\\Users\\Me\\My Files"),
            at: Some((-120, 40)),
            size: Some((1054, 663)),
            main: Some(4242),
        };
        let line = command_line(&window);
        assert_eq!(
            line,
            args(&[
                "--window",
                "C:\\Users\\Me\\My Files",
                "--at",
                "-120,40",
                "--size",
                "1054x663",
                "--main",
                "4242"
            ])
        );
        assert_eq!(parse(line), Ok(Some(window)));
    }

    #[test]
    fn only_the_folder_is_needed_and_the_equals_form_works() {
        let only = parse(args(&["--window", "D:\\"])).expect("parses").expect("a window");
        assert_eq!(only, window_on("D:\\"));
        assert_eq!(command_line(&only), args(&["--window", "D:\\"]));
        let equals = parse(args(&["--WINDOW=D:\\Data", "--at=10,20", "--main=7"]))
            .expect("parses")
            .expect("a window");
        assert_eq!(equals.folder, Location::from_path("D:\\Data"));
        assert_eq!(equals.at, Some((10, 20)));
        assert_eq!(equals.main, Some(7));
        // An Arabic folder name survives the round trip.
        let arabic = SecondaryWindow {
            folder: Location::from_path("C:\\\u{645}\u{631}\u{62d}\u{628}\u{627}"),
            ..window_on("")
        };
        assert_eq!(parse(command_line(&arabic)), Ok(Some(arabic)));
    }

    #[test]
    fn a_folder_whose_name_is_not_valid_unicode_reaches_the_new_window_whole() {
        let folder = Location::from_path(path_with_unit("C:\\Work\\a", 0xD800, "b"));
        let window = SecondaryWindow {
            folder: folder.clone(),
            ..window_on("")
        };
        assert_eq!(parse(command_line(&window)), Ok(Some(window)));
        // In the equals form with a space after it, too.
        let mut equals = OsString::from("--window= ");
        equals.push(folder.os_text());
        assert_eq!(parse([equals]).ok().flatten().map(|w| w.folder), Some(folder));
    }

    #[test]
    fn bad_command_lines_are_refused() {
        let refused = |list: &[&str]| parse(args(list)).expect_err(&list.join(" "));
        assert_eq!(refused(&["--window"]), ArgError::MissingValue(WINDOW));
        assert_eq!(refused(&["--window", "--at", "1,2"]), ArgError::MissingValue(WINDOW));
        assert_eq!(
            refused(&["--window", " "]),
            ArgError::BadValue {
                option: WINDOW,
                value: " ".into()
            }
        );
        assert!(matches!(
            refused(&["--window", "C:\\", "--at", "12"]),
            ArgError::BadValue { option: AT, .. }
        ));
        assert!(matches!(
            refused(&["--window", "C:\\", "--at", "a,b"]),
            ArgError::BadValue { option: AT, .. }
        ));
        assert!(matches!(
            refused(&["--window", "C:\\", "--size", "0x10"]),
            ArgError::BadValue { option: SIZE, .. }
        ));
        assert!(matches!(
            refused(&["--window", "C:\\", "--size", "10x-3"]),
            ArgError::BadValue { option: SIZE, .. }
        ));
        assert!(matches!(
            refused(&["--window", "C:\\", "--size", "99999x10"]),
            ArgError::BadValue { option: SIZE, .. }
        ));
        assert!(matches!(
            refused(&["--window", "C:\\", "--main", "0"]),
            ArgError::BadValue { option: MAIN, .. }
        ));
        assert!(matches!(
            refused(&["--window", "C:\\", "--main", "x"]),
            ArgError::BadValue { option: MAIN, .. }
        ));
        assert_eq!(
            refused(&["--window", "C:\\", "--window", "D:\\"]),
            ArgError::Twice(WINDOW)
        );
        assert_eq!(
            refused(&["--window", "C:\\", "--main", "1", "--main", "2"]),
            ArgError::Twice(MAIN)
        );
        // Options that only mean something for a window.
        assert_eq!(refused(&["--at", "1,2"]), ArgError::NeedsWindow(AT));
        assert_eq!(refused(&["--main", "5"]), ArgError::NeedsWindow(MAIN));
        assert_eq!(refused(&["--size", "9x9"]), ArgError::NeedsWindow(SIZE));
        // Nothing else rides along: not a second folder, not the other launch flags.
        assert_eq!(
            refused(&["--window", "C:\\", "D:\\"]),
            ArgError::Unexpected("D:\\".into())
        );
        assert_eq!(
            refused(&["--window", "C:\\", "--tray"]),
            ArgError::Unexpected("--tray".into())
        );
        assert_ne!(refused(&["--window", "C:\\", "--bogus"]).to_string(), "");
    }

    #[test]
    fn the_new_window_is_85_percent_of_the_opener_but_never_below_the_least() {
        assert_eq!(new_window_size((1240., 780.), 1.), (1054, 663));
        // At 150%: physical pixels.
        assert_eq!(new_window_size((1240., 780.), 1.5), (1581, 995));
        // A small opener still gives a usable window: 500 x 360 logical.
        assert_eq!(new_window_size((520., 360.), 1.), (500, 360));
        assert_eq!(new_window_size((520., 360.), 2.), (1000, 720));
        // Nonsense in, something usable out.
        assert_eq!(new_window_size((f32::NAN, f32::INFINITY), 0.), (500, 360));
    }

    #[test]
    fn a_dropped_tabs_window_has_its_corner_up_and_left_of_the_drop() {
        assert_eq!(corner_for_drop((1000, 500), 1.), (880, 480));
        assert_eq!(corner_for_drop((1000, 500), 2.), (760, 460));
        // A monitor to the left of the primary one has negative places, which stay.
        assert_eq!(corner_for_drop((-1500, 10), 1.), (-1620, -10));
        assert_eq!(corner_for_drop((i32::MIN, i32::MIN), 1.), (i32::MIN, i32::MIN));
    }

    #[test]
    fn secondary_mode_follows_the_test_threads_switch() {
        assert!(!is_secondary());
        assert_eq!(current(), None);
        {
            let _guard = as_secondary(SecondaryWindow {
                main: Some(99),
                ..window_on("C:\\")
            });
            assert!(is_secondary());
            assert_eq!(main_pid(), 99);
        }
        assert!(!is_secondary());
        assert_eq!(main_pid(), std::process::id());
    }

    use crate::testing;
    use gpui_kit::{TestAppContext, VisualTestContext};
    use std::cell::Cell;
    use std::rc::Rc;
    use std::sync::Mutex;

    /// A window with nothing in it but the notification layer.
    struct Blank;

    impl Render for Blank {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
        }
    }

    fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
        mutex.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn settle(window: &mut VisualTestContext) {
        for _ in 0..40 {
            window.run_until_parked();
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// An app whose spawner records what it was asked to start (and answers `answer`), and a window.
    fn rig(
        cx: &mut TestAppContext,
        answer: Result<(), std::io::ErrorKind>,
    ) -> (VisualTestContext, Arc<Mutex<Vec<Spawn>>>) {
        cx.update(testing::init);
        let spawned = Arc::new(Mutex::new(Vec::new()));
        let seen = spawned.clone();
        cx.update(|cx| {
            use_spawner(
                cx,
                Arc::new(move |spawn: &Spawn| {
                    lock(&seen).push(spawn.clone());
                    answer.map_err(std::io::Error::from)
                }),
            );
        });
        let (window, _) = testing::open_window(cx, |_, cx| cx.new(|_| Blank));
        (window, spawned)
    }

    #[gpui_kit::test]
    fn a_new_window_starts_this_program_on_the_folder_at_85_percent_with_the_main_process(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (mut window, spawned) = rig(cx, Ok(()));
        let started = Rc::new(Cell::new(false));
        let (scale, opener) = window.update(|window, _| {
            (
                window.scale_factor(),
                (
                    f32::from(window.bounds().size.width),
                    f32::from(window.bounds().size.height),
                ),
            )
        });
        let flag = started.clone();
        let work = Location::from_path("C:\\Work");
        window.update(|window, cx| open_window(window, cx, &work, None, move |_, _| flag.set(true)));
        settle(&mut window);
        let all = lock(&spawned).clone();
        assert_eq!(all.len(), 1, "one process");
        assert_eq!(all[0].exe, std::env::current_exe().expect("this program"));
        assert_eq!(
            parse(all[0].args.clone()),
            Ok(Some(SecondaryWindow {
                folder: work.clone(),
                at: None,
                size: Some(new_window_size(opener, scale)),
                main: Some(std::process::id()),
            })),
            "centred, 85% of this window, following this process: {:?}",
            all[0].args
        );
        assert!(started.get(), "what follows a started window runs");

        // A tab dropped at a screen point: the corner is up and left of it.
        window.update(|window, cx| open_window(window, cx, &work, Some((1000, 500)), |_, _| {}));
        settle(&mut window);
        let all = lock(&spawned).clone();
        let window_args = parse(all[1].args.clone()).expect("good arguments").expect("a window");
        assert_eq!(window_args.at, Some(corner_for_drop((1000, 500), scale)));
        // An Arabic folder reaches the command line whole.
        let arabic = Location::from_path("C:\\\u{645}\u{631}\u{62d}\u{628}\u{627}");
        window.update(|window, cx| open_window(window, cx, &arabic, None, |_, _| {}));
        settle(&mut window);
        let all = lock(&spawned).clone();
        assert_eq!(all[2].args[1], "C:\\\u{645}\u{631}\u{62d}\u{628}\u{627}");
    }

    #[gpui_kit::test]
    fn a_secondary_window_opening_another_hands_on_the_same_main_process(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (mut window, spawned) = rig(cx, Ok(()));
        let _secondary = as_secondary(SecondaryWindow {
            main: Some(4321),
            ..window_on("C:\\Here")
        });
        window.update(|window, cx| open_window(window, cx, &Location::from_path("C:\\There"), None, |_, _| {}));
        settle(&mut window);
        let all = lock(&spawned).clone();
        assert_eq!(
            parse(all[0].args.clone()).ok().flatten().and_then(|w| w.main),
            Some(4321)
        );
    }

    #[gpui_kit::test]
    fn a_window_that_cannot_start_says_so_and_leaves_what_follows_undone(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (mut window, spawned) = rig(cx, Err(std::io::ErrorKind::PermissionDenied));
        let started = Rc::new(Cell::new(false));
        let flag = started.clone();
        let work = Location::from_path("C:\\Work");
        window.update(|window, cx| open_window(window, cx, &work, None, move |_, _| flag.set(true)));
        settle(&mut window);
        assert_eq!(lock(&spawned).len(), 1);
        assert!(!started.get());
        assert_eq!(window.update(|window, cx| window.notifications(cx).len()), 1);
    }
}
