//! What [`crate::run`] starts once the shared services are up, and the glue between the app's services.
//!
//! Each service knows nothing of the others: it exposes calls and events, and the wiring between them lives here.
//! A secondary window (a second Glint.exe) goes through the same [`start`] and brings up what [`services`] says. A
//! Glint that answers another program's file dialog has a start of its own (`dialog`).
//! Win32 calls on the main window go through [`core_bridge::post_to_ui`]: `ShowWindow`, `SetWindowPlacement` and
//! `SetForegroundWindow` send GPUI's window procedure messages at once, and its handlers take the app, which every
//! GPUI callback already holds, so called from one they panic. A posted job runs from the message pump, outside them.

use crate::components::preview::text::unsaved;
use crate::components::quick_search;
use crate::components::settings::tools::describe_progress;
use crate::components::settings::{CoreBackend, Fetch, Fut as SettingsFut};
use crate::core_bridge::CallError;
use crate::dialogs::plugin::market;
use crate::explorer::Explorer;
use crate::kit::prelude::*;
use crate::notices::{corner, name_of};
use crate::platform::window_state::ProgressState;
use crate::platform::{file_dialog, launch, preview_host, secondary, tray, window_state};
use crate::unheard::{Unheard, unheard};
use crate::{core_bridge, explorer, persistence, state, t, workspace};
use glint_model::location::Location;
use glint_model::paths::into_text;
use glint_win::window::{Hwnd, Show};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::OnceLock;

mod dialog;
mod jump_list;
mod rest;
mod toasts;
mod tray_settings;

use jump_list::{keep_jump_list, keep_thumb_buttons};
use toasts::{archive_reading, show_notice};
use tray_settings::start_tray;

/// The main window waits this long for its first folder before it is shown without it.
const SHOWN_EMPTY_AFTER: std::time::Duration = std::time::Duration::from_millis(120);
/// The engine's background work starts this long after the first folder, clear of the first frames.
const BACKGROUND_AFTER: std::time::Duration = std::time::Duration::from_secs(1);

/// A window that waits for its copies to end looks this often whether they have.
const COPIES_ASKED_EVERY: std::time::Duration = std::time::Duration::from_millis(500);

/// The main window's handle, once it exists: posted jobs and the tray's callbacks can't hold a `Window`.
static MAIN_HWND: OnceLock<Hwnd> = OnceLock::new();

fn main_hwnd() -> Option<Hwnd> {
    MAIN_HWND.get().copied()
}

/// The main window, for notices raised outside it (the explorer's, the tray's, start-up's).
struct MainWindow(AnyWindowHandle);

/// The main window's content, for what quitting asks (a copy still queued).
struct MainWorkspace(Entity<workspace::Workspace>);

impl Global for MainWorkspace {}

impl Global for MainWindow {}

/// Start-up after `core_bridge::init`: the services that need core, then the main window, then the first
/// folders. `request` is what this copy was started with (folders, `--tray`, `--quick-search`).
pub(crate) fn start(cx: &mut App, request: launch::Request) {
    persistence::on_save_failed(cx, notify_save_failed);
    match file_dialog::read() {
        file_dialog::Read::NoDialog => {}
        file_dialog::Read::Asked(asked) => return dialog::start(cx, *asked),
        // It is Windows' again once this Glint ends.
        file_dialog::Read::Gone => return cx.quit(),
    }
    let secondary_window = secondary::current();
    let services = services(secondary_window.is_some());
    start_shared_services(cx, secondary_window.is_none(), request.tray);
    // Starting in the tray needs the tray icon immediately; normal starts defer tray & Jump List
    // setup until after the first folder is revealed so COM / Shell_NotifyIcon don't delay first paint.
    if services.contains(&Service::Tray) && request.tray {
        start_tray(cx, true);
    }

    glint_core::startup::mark("services");
    if !open_window(cx, secondary_window.as_ref(), services.contains(&Service::ThumbButtons)) {
        return;
    }
    glint_core::startup::mark("window placed");
    notify_settings_trouble(cx);
    if let Some(main) = main_window(cx) {
        main.update(cx, |_, window, cx| crate::data_folder::tell(window, cx))
            .ok();
    }

    // The first folders (last time's tabs, or what Glint was started with), then later launches: those wait
    // for the first ones, since the restored session would replace tabs placed before it. (A secondary window has
    // no session to restore: its one folder is its one tab.)
    let targets = first_targets(secondary_window.as_ref(), request.open);
    let first = explorer::explorer(cx).update(cx, |explorer, cx| explorer.init_explorer(targets, cx));
    glint_core::startup::mark("first folders asked for");
    let reveal = reveal_after_a_moment(cx, secondary_window.is_none() && !request.tray);
    // The main Glint ending ends this window (Quit; a main window hidden in the tray is still running).
    secondary::follow_main_process(cx, go_with_the_main_one);
    start_after_first_folder(cx, first, reveal, services, request.tray);

    if request.quick_search && services.contains(&Service::QuickSearchWindow) {
        quick_search(cx);
    }
}

/// What a start opens first: a secondary window's one folder, read whole from its command line, or the folders and
/// items a launch names.
fn first_targets(
    secondary_window: Option<&secondary::SecondaryWindow>,
    open: Vec<launch::Target>,
) -> Vec<explorer::LaunchTarget> {
    match secondary_window {
        Some(secondary_window) => vec![explorer::LaunchTarget {
            path: secondary_window.folder.clone(),
            select: None,
        }],
        // A launch names its folders and items as text.
        None => open
            .into_iter()
            .map(|target| explorer::LaunchTarget {
                path: Location::parse(&target.path),
                select: target.select.map(PathBuf::from),
            })
            .collect(),
    }
}

/// The services every window starts before its window opens. Only the main window settles the labels.
fn start_shared_services(cx: &mut App, main: bool, started_in_tray: bool) {
    preview_host::init();
    // Instant search's state for the status bar (it polls core's index service in the background).
    crate::components::status_bar::init(cx);
    start_quick_search(cx);
    glint_core::startup::mark("quick search");
    start_explorer(cx);
    crate::components::operations::init(main, cx);
    glint_core::startup::mark("explorer");
    // The disk usage maps, reading glint-core (after the explorer, whose tabs they follow).
    crate::components::disk_usage::init(cx);
    // Early, before the saved state is first written: the updater tells a first start after an update by it. (A
    // secondary window's stays idle; see `Updater::start`.)
    start_updater(cx, started_in_tray);
    if main {
        market::watch(notify, cx);
        glint_views::plugins::making::follow(main_window, cx);
    }
    // The rows' marks, read whole only while a filter, a sort or a group is by a mark.
    crate::components::marked::init(cx);
    crate::components::shown_name::init(cx);
    // XYplorer's tag.dat, followed once it was brought in and the setting says so.
    crate::marks_follow::init(cx);
    // The PC's labels, so a write settles a 0.16 color tag into its label; and, once after the update, the files
    // instant search lists with one. A secondary window leaves both to the main one.
    if main {
        hand_labels_to_core(cx);
        // Not in the build Glint is measured with (Cargo.toml's `profiling`) either: core, which starts it in a release
        // build alone, is built as for a release there.
        if !cfg!(debug_assertions) {
            glint_core::marks::settle::start();
        }
        cx.on_app_quit(|_| async { glint_core::marks::settle::stop() }).detach();
    }
    // The saved remote connections, handed to core so their folders open.
    crate::dialogs::remote::push_to_core(cx);
}

/// Opens the main window and puts it where it was last time (or where a secondary window's command line says),
/// hidden until its first folder is in. False when it can't be opened, which quits.
fn open_window(cx: &mut App, secondary_window: Option<&secondary::SecondaryWindow>, thumb_buttons: bool) -> bool {
    if !open_main(cx, close_to_tray) {
        return false;
    }
    match secondary_window {
        // Opened hidden: put where its command line says, then shown.
        Some(secondary_window) => place_secondary_window(secondary_window),
        // Opened hidden: put where it was last time. It is shown once its first folder is in (below), unless
        // it starts in the tray.
        None => place_main_window(cx, false),
    }
    // However Glint ends: Windows signing out closes no window first. A hidden one's place was kept as it hid.
    cx.on_app_quit(|_| {
        if let Some(hwnd) = main_hwnd() {
            window_state::save_hwnd(hwnd);
        }
        async {}
    })
    .detach();
    if thumb_buttons {
        keep_thumb_buttons(cx);
    }
    true
}

/// Opens the main window, hidden, and keeps it as this process's main window: `on_close` says what closing it does. False
/// when it can't be opened, which quits.
fn open_main(cx: &mut App, on_close: fn(&mut Window, &mut App)) -> bool {
    let (window, main_workspace) = match workspace::open_main_window(cx) {
        Ok(opened) => opened,
        Err(error) => {
            glint_core::crash::note(format_args!("couldn't open the main window: {error:#}"));
            cx.quit();
            return false;
        }
    };
    glint_core::startup::mark("window opened");
    cx.set_global(MainWindow(window));
    unsaved::ask_in(window, cx);
    cx.set_global(MainWorkspace(main_workspace));
    let set_up = window.update(cx, |_, window, cx| {
        launch::set_main_window(window);
        if let Some(hwnd) = core_bridge::hwnd_of(window) {
            MAIN_HWND.get_or_init(|| hwnd);
        }
        on_close(window, cx);
    });
    if let Err(error) = set_up {
        // The window is gone only as Glint quits: there is nothing left to set up, but say what was missed.
        glint_core::crash::note(format_args!("couldn't set up the main window: {error}"));
    }
    true
}

/// Tells the person that the settings couldn't be saved, with why; the crash log keeps the cause in English. [`start`]
/// hands it to `persistence`, which calls it when a write fails.
fn notify_save_failed(cx: &mut App, why: &persistence::SaveError) {
    glint_core::crash::note(format_args!("couldn't save the settings: {why}"));
    notify(
        cx,
        Notification::error(save_failed_words(why)).title(t!("Couldn't save your settings")),
    );
}

/// Why the settings couldn't be saved, as the notice says it.
fn save_failed_words(why: &persistence::SaveError) -> SharedString {
    match why {
        persistence::SaveError::Encode(_) => t!("Glint couldn't write them out as text."),
        persistence::SaveError::Write(error) => match (error.folder(), crate::i18n::os_reason(why)) {
            // The folder is the person's to look after in a portable copy, on a stick that may be full or unplugged.
            (Some(folder), Some(reason)) => t!(
                "Couldn't write in {folder}: {reason}",
                folder = into_text(folder),
                reason = reason
            ),
            _ => t!("Couldn't write the settings file."),
        },
        persistence::SaveError::NoWorker(_) => {
            t!("Glint couldn't start saving them as they change. They will be saved when Glint quits.")
        }
    }
}

/// Tells the person when this run saves nothing, and why, and when what was saved couldn't be read and was set aside.
fn notify_settings_trouble(cx: &mut App) {
    for why in persistence::unsaved(cx).to_vec() {
        // The start asks what to do without the folder instead (`crate::data_folder::tell`).
        let Some((title, text)) = unsaved_words(why) else {
            continue;
        };
        // It is so until Glint ends, so the notice goes when it is closed.
        notify(cx, Notification::warning(text).title(title).autohide(false));
    }
    if let Some(aside) = persistence::corrupt_file_set_aside(cx) {
        #[expect(
            clippy::disallowed_methods,
            reason = "the set-aside file's name is shown in a notification"
        )]
        let name = aside
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        notify(
            cx,
            Notification::warning(t!(
                "Glint started with its defaults and kept the old file as {name}.",
                name = name
            ))
            .title(t!("Your saved settings couldn't be read")),
        );
    }
}

/// What the person is told when this run saves nothing: a title, and why. None when the folder isn't there, which is a
/// question.
fn unsaved_words(why: persistence::Unsaved) -> Option<(SharedString, SharedString)> {
    let title = match why {
        persistence::Unsaved::Missing => return None,
        persistence::Unsaved::Unreadable => t!("Your saved settings couldn't be read"),
        persistence::Unsaved::InUse | persistence::Unsaved::ReadOnly => t!("Changes won't be saved"),
    };
    let text = match why {
        persistence::Unsaved::Missing => return None,
        persistence::Unsaved::Unreadable => {
            t!("Glint started with its defaults and left the file as it is. What you change now won't be saved.")
        }
        // On another PC, in another session of Windows, or one here that no longer answers.
        persistence::Unsaved::InUse => t!(
            "Another Glint has the same data folder open, on this PC or on another one, and that one does the saving. To save here, close it there and start Glint again."
        ),
        persistence::Unsaved::ReadOnly => {
            let folder = glint_core::host::PathResolver.app_data_dir().unwrap_or_default();
            t!("Glint can't write in {folder}.", folder = into_text(folder))
        }
    };
    Some((title, text))
}

/// The function that shows the main window once (when `wanted`), also called by a timer. The main window comes up
/// with its first folder in it: shown empty, it was filled a moment later, and a start seen in two steps looks
/// slower than it is. A folder that takes its time (a sleeping drive, a network share) doesn't hold the window
/// back: it is shown after a moment whatever is in it.
fn reveal_after_a_moment(cx: &mut App, wanted: bool) -> Rc<dyn Fn()> {
    let shown = Rc::new(std::cell::Cell::new(!wanted));
    let reveal: Rc<dyn Fn()> = Rc::new(move || {
        if !shown.replace(true) {
            glint_core::startup::mark("window shown");
            core_bridge::post_to_ui(|| {
                if let Some(hwnd) = main_hwnd() {
                    window_state::show_hwnd(hwnd);
                }
            });
        }
    });
    let on_timer = reveal.clone();
    cx.spawn(async move |cx| {
        cx.background_executor().timer(SHOWN_EMPTY_AFTER).await;
        on_timer();
    })
    .detach();
    reveal
}

/// Once the first folders are in: shows the window, then brings up the services that wait for it.
fn start_after_first_folder(
    cx: &mut App,
    first: impl Future<Output = ()> + 'static,
    reveal: Rc<dyn Fn()>,
    services: &'static [Service],
    started_in_tray: bool,
) {
    cx.spawn(async move |cx| {
        first.await;
        reveal();
        cx.update(|cx| {
            if services.contains(&Service::Tray) && !started_in_tray {
                start_tray(cx, false);
            }
            if services.contains(&Service::JumpList) {
                keep_jump_list(cx);
            }
            if services.contains(&Service::LaterLaunches) {
                hear_later_launches(cx);
            }
            // The Quick Search window is made ahead of time now, so the shortcut shows it at once.
            if services.contains(&Service::QuickSearchWindow) {
                quick_search::warm(cx);
                crate::components::menus::sheet::warm(cx);
            }
            // Debug builds: GLINT_SELFTEST drives the real app through file operations (selftest.rs).
            if services.contains(&Service::Selftest) {
                crate::selftest::start(cx);
            }
            // After the app updated, instant search's service follows (once per start, quietly if it can).
            if services.contains(&Service::SearchServiceUpdate)
                && let Some(main) = main_window(cx)
            {
                // The main window is gone only as Glint quits, and the next start looks at the service again.
                main.update(cx, |_, window, cx| crate::notices::service_update(window, cx))
                    .ok();
            }
            if services.contains(&Service::Background) {
                start_background(cx);
            }
            // Other programs' file dialogs, as Settings says. Off, nothing is done when one comes.
            if services.contains(&Service::FileDialogs) {
                file_dialog::serve(cx);
            }
            // The file dialog jump's keys follow which window is in front, from a thread of their own, which also
            // hears the file dialogs come.
            if services.contains(&Service::DialogJump) {
                glint_core::dialogs::listen();
            }
            // Out of sight for a while, this process's memory rests: a secondary window's too.
            rest::start(cx);
        });
    })
    .detach();
}

/// One of the things [`start`] brings up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Service {
    /// The tray icon, the global shortcut and Start with Windows.
    Tray,
    /// The taskbar's Jump List.
    JumpList,
    /// Back, Forward and Up under the taskbar button's preview.
    ThumbButtons,
    /// Folders handed over by later launches, and Settings asked for by a secondary window.
    LaterLaunches,
    /// The hidden Quick Search window made ahead of time (and `--quick-search`).
    QuickSearchWindow,
    /// The debug self-test.
    Selftest,
    /// The instant search service following the app's update.
    SearchServiceUpdate,
    /// The engine's background work: cleaning up after removed features and old tools.
    Background,
    /// Other programs' Open, Save As and folder dialogs, answered in a window of Glint's when Settings says so.
    FileDialogs,
    /// The file dialog jump's keys (Ctrl+Alt+G, Ctrl+G), to this window's folder: a secondary window's too.
    DialogJump,
}

impl Service {
    /// Every service: what the main window has.
    const ALL: &'static [Self] = &[
        Self::Tray,
        Self::JumpList,
        Self::ThumbButtons,
        Self::LaterLaunches,
        Self::QuickSearchWindow,
        Self::Selftest,
        Self::SearchServiceUpdate,
        Self::Background,
        Self::FileDialogs,
        Self::DialogJump,
    ];
}

/// What [`start`] brings up. The main window has all of it; a secondary window only the file dialog jump, for its
/// own folder (the main process keeps the tray and the shortcut, the Jump List, the later launches and the service;
/// the self-test is the main window's too).
fn services(secondary: bool) -> &'static [Service] {
    if secondary {
        &[Service::DialogJump]
    } else {
        Service::ALL
    }
}

/// What runs once per process, on a thread of its own, a moment after the first folder is shown: what removed
/// features, old tools and earlier versions' plugins left behind is deleted (`retired::sweep`, `tools::sweep`,
/// `plugins::sweep`).
fn start_background(cx: &mut App) {
    if !cx.has_global::<core_bridge::Core>() {
        return;
    }
    cx.spawn(async move |cx| {
        cx.background_executor().timer(BACKGROUND_AFTER).await;
        glint_core::named_thread("glint-background", move || {
            glint_core::retired::sweep();
            glint_core::tools::sweep();
            glint_core::plugins::sweep();
        });
    })
    .detach();
}

/// Puts the hidden main window where it was last time (or fits it to the screen), then shows it when `show`.
fn place_main_window(cx: &App, show: bool) {
    let data = window_state::data_dir(&cx.global::<core_bridge::Core>().app);
    core_bridge::post_to_ui(move || {
        let Some(hwnd) = main_hwnd() else { return };
        if let Some(data) = &data {
            window_state::restore_hwnd(hwnd, data);
        }
        if show {
            window_state::show_hwnd(hwnd);
        }
    });
}

/// Puts the hidden secondary window where its command line says (its corner at `--at`, else centred; `--size`
/// else the size it opened with), then shows it. Nothing is kept for next time.
fn place_secondary_window(window: &secondary::SecondaryWindow) {
    let (size, at) = (window.size, window.at);
    core_bridge::post_to_ui(move || {
        let Some(hwnd) = main_hwnd() else { return };
        window_state::place_secondary(hwnd, size, at);
        window_state::show_hwnd(hwnd);
    });
}

/// Out of the tray, or from behind other windows: shown as it was kept (maximized, the first time, if it
/// was) and brought forward. Only from outside GPUI's callbacks: the tray's window procedure, a posted job.
pub(crate) fn reveal_main() {
    if let Some(hwnd) = main_hwnd() {
        window_state::show_hwnd(hwnd);
    }
    launch::bring_to_front();
}

/// Closing the main window keeps its place, then hides it in the tray when the tray keeps Glint running, and
/// otherwise lets it close (the last window closing quits; see `run`). Quitting asks first when it would cut a
/// copy or move short; hidden in the tray, that goes on, but what plays pauses and what is measured stops, and the
/// tabs close where Settings don't have them reopened.
fn close_to_tray(window: &mut Window, cx: &mut App) {
    window.on_window_should_close(cx, closes);
}

/// Whether the main window, which was asked to close, does: [`close_to_tray`].
fn closes(window: &mut Window, cx: &mut App) -> bool {
    let Some(hwnd) = core_bridge::hwnd_of(window) else {
        return true;
    };
    // GetWindowPlacement sends the window nothing, so this is safe inside the callback.
    window_state::save_hwnd(hwnd);
    // What was typed in a preview is asked about first.
    if unsaved::is_any(cx) {
        let again: AfterYes = Rc::new(|window, cx| {
            if closes(window, cx) {
                window.remove_window();
            }
        });
        unsaved::ask_before(window, cx, again);
        return false;
    }
    if !tray::keep_running() {
        if copying(cx) {
            ask_before_quitting(window, cx, Rc::new(quit_now));
            return false;
        }
        // Quitting: the hidden windows of Quick Search and of the menus go too, or they would keep the app alive.
        quick_search::close(cx);
        crate::components::menus::sheet::close(cx);
        return true;
    }
    // Nothing plays on, or keeps the disk busy, where nobody could stop it.
    if let Some(main) = main_workspace(cx) {
        main.update(cx, |main, cx| main.put_away(cx));
    }
    let (hidden, is_hidden) = async_channel::bounded(1);
    core_bridge::post_to_ui(move || {
        hwnd.show(Show::Hidden);
        unheard(hidden.try_send(()), Unheard::Left);
    });
    cx.spawn(async move |cx| {
        if is_hidden.recv().await.is_ok() {
            cx.update(|cx| explorer::explorer(cx).update(cx, Explorer::start_over));
        }
    })
    .detach();
    false
}

/// Quits. What was typed in a preview and isn't saved is asked about first, in the main window.
fn quit_asking_first(cx: &mut App) {
    match main_window(cx) {
        Some(main) if unsaved::is_any(cx) => {
            core_bridge::post_to_ui(reveal_main);
            main.update(cx, |_, window, cx| {
                unsaved::ask_before(window, cx, Rc::new(|_, cx| cx.quit()));
            })
            .ok();
        }
        _ => cx.quit(),
    }
}

/// A copy, move or other file operation is running, here or in the copy queue.
fn copying(cx: &App) -> bool {
    explorer::try_explorer(cx).is_some_and(|e| e.read(cx).busy_count() > 0)
        || cx
            .try_global::<MainWorkspace>()
            .is_some_and(|main| main.0.read(cx).copy_queue_running(cx))
}

/// Runs `then` once no copy or move is running, here or in the copy queue.
fn once_nothing_copies(cx: &mut App, then: impl FnOnce(&mut App) + 'static) {
    cx.spawn(async move |cx| {
        while cx.update(|cx| copying(cx)) {
            cx.background_executor().timer(COPIES_ASKED_EVERY).await;
        }
        cx.update(then);
    })
    .detach();
}

/// A second window goes as the main Glint ends: once what is copied or moved in it is done, and as the person says when
/// something that was typed in it isn't saved.
fn go_with_the_main_one(cx: &mut App) {
    once_nothing_copies(cx, quit_asking_first);
}

/// The question before quitting while a copy is still running: the window closes (and Glint quits) only on yes. What
/// runs once it is answered yes (the window closes, or the updater quits to install).
type AfterYes = Rc<dyn Fn(&mut Window, &mut App)>;

fn ask_before_quitting(window: &mut Window, cx: &mut App, then: AfterYes) {
    if unsaved::is_any(cx) {
        let then: AfterYes = Rc::new(move |window, cx| ask_before_quitting(window, cx, then.clone()));
        unsaved::ask_before(window, cx, then);
    } else if copying(cx) {
        crate::dialogs::confirm(
            window,
            cx,
            t!("Close Glint?"),
            t!("A copy or move is still running, and closing Glint stops it where it is."),
            t!("Close anyway"),
            crate::dialogs::Question::Danger,
            move |window, cx| then(window, cx),
        );
    } else {
        then(window, cx);
    }
}

/// Has Glint start again, after the question that quitting asks.
pub(crate) fn start_again(window: &mut Window, cx: &mut App) {
    let again: AfterYes = Rc::new(|_, cx| {
        crate::platform::restart::ask();
        cx.quit();
    });
    ask_before_quitting(window, cx, again);
}

/// Closes the main window after the questions: the hidden windows of Quick Search and of the menus and that of the copies go
/// too, and the app quits.
fn quit_now(window: &mut Window, cx: &mut App) {
    quick_search::close(cx);
    crate::components::menus::sheet::close(cx);
    crate::components::operations::close(cx);
    window.remove_window();
}

/// The notice that an update waits for a file operation to end.
struct UpdateWaitingToast;

/// What runs once no file operation is running.
type AfterOperations = Box<dyn FnOnce(&mut App)>;

/// What waits in [`when_operations_done`] for the file operations to end, and the subscription that hears them end.
/// It is removed as it runs, which drops the subscription.
struct OperationsWait {
    then: Vec<AfterOperations>,
    _ended: Subscription,
}

impl Global for OperationsWait {}

/// Runs `then` once no file operation is running: at once when none is, else after the last one ends, with a notice
/// saying so. Closing the app would cut a copy or move short.
fn when_operations_done(cx: &mut App, then: AfterOperations) {
    let Some(explorer) = explorer::try_explorer(cx).filter(|e| e.read(cx).busy_count() > 0) else {
        return then(cx);
    };
    if let Some(main) = main_window(cx) {
        let waiting = Notification::info(t!("Installing once the file operation finishes…")).id::<UpdateWaitingToast>();
        main.update(cx, |_, window, cx| corner::show_under_way(waiting, window, cx))
            .ok();
    }
    if cx.has_global::<OperationsWait>() {
        cx.global_mut::<OperationsWait>().then.push(then);
        return;
    }
    let ended = cx.subscribe(&explorer, |explorer, _: &explorer::ExplorerEvent, cx| {
        if explorer.read(cx).busy_count() != 0 || !cx.has_global::<OperationsWait>() {
            return;
        }
        let wait = cx.remove_global::<OperationsWait>();
        if let Some(main) = main_window(cx) {
            // A window that is gone took its notices with it.
            main.update(cx, |_, window, cx| window.remove_notification::<UpdateWaitingToast>(cx))
                .ok();
        }
        for then in wait.then {
            then(cx);
        }
    });
    cx.set_global(OperationsWait {
        then: vec![then],
        _ended: ended,
    });
}

/// The updater's go-ahead while it waits for the file operations to end ([`confirm_quit_for_update`]).
struct UpdateWaiting(Box<dyn FnOnce(&mut App)>);

impl Global for UpdateWaiting {}

/// The updater's question before it quits to install: file operations end first, then the questions before quitting,
/// then `go` only on yes (at once when nothing is in the way). Asked again while the operations run (Restart now
/// pressed twice), `go` takes the waiting one's place, so the questions come once.
fn confirm_quit_for_update(cx: &mut App, go: Box<dyn FnOnce(&mut App)>) {
    let waiting = cx.has_global::<UpdateWaiting>();
    cx.set_global(UpdateWaiting(go));
    if waiting {
        return;
    }
    when_operations_done(
        cx,
        Box::new(|cx| {
            if cx.has_global::<UpdateWaiting>() {
                let UpdateWaiting(go) = cx.remove_global::<UpdateWaiting>();
                ask_quit_for_update(cx, go);
            }
        }),
    );
}

/// [`confirm_quit_for_update`] once no operation runs: a text that isn't saved and a copy still in the queue ask first.
fn ask_quit_for_update(cx: &mut App, go: Box<dyn FnOnce(&mut App)>) {
    let go = Rc::new(std::cell::RefCell::new(Some(go)));
    let run = {
        let go = go.clone();
        move |cx: &mut App| {
            if let Some(go) = go.borrow_mut().take() {
                go(cx);
            }
        }
    };
    match main_window(cx) {
        Some(main) if copying(cx) || unsaved::is_any(cx) => {
            // The main window is gone only as Glint quits. `go` is then dropped unasked, as on no.
            main.update(cx, move |_, window, cx| {
                ask_before_quitting(window, cx, Rc::new(move |_, cx| run(cx)));
            })
            .ok();
        }
        _ => run(cx),
    }
}

/// Glint keeps itself up to date (never the Store copy or a debug build): latest.json checked at start and every
/// hour by the clock, the setup's signature checked before it runs, downloaded and installed by itself as Settings →
/// About says (`in_tray`: a start with Windows, where an update installs before anyone opens the window); what it
/// says goes to the main window, and installing on the way out happens as Glint quits.
fn start_updater(cx: &mut App, in_tray: bool) {
    let hooks = crate::updater::Hooks {
        confirm_quit: Rc::new(confirm_quit_for_update),
        quit: Rc::new(|cx| cx.quit()),
        // A restart nobody asked for waits for these.
        busy: Rc::new(|cx| copying(cx) || unsaved::is_any(cx)),
    };
    let source = crate::updater::http_source(glint_core::tools::install_tls_provider);
    let auto = state::settings(cx).app.auto_update;
    let updater = crate::updater::init(cx, source, hooks, in_tray, auto);
    cx.subscribe(&updater, |_, event, cx| {
        if let Some(main) = main_window(cx) {
            // The main window is gone only as Glint quits, with no one left to tell.
            main.update(cx, |_, window, cx| crate::updater::show(event, window, cx))
                .ok();
        }
    })
    .detach();
    // Settings → About's switch, whenever the settings change.
    let following = updater.clone();
    cx.observe_global::<state::UiState>(move |cx| {
        let auto = state::settings(cx).app.auto_update;
        following.update(cx, |updater, cx| updater.set_auto(auto, cx));
    })
    .detach();
    cx.on_app_quit(|cx| {
        // The setup program closes the Glint that it finds, which is the one that starts now. The update waits for the
        // next time that Glint quits.
        if !crate::platform::restart::is_asked() {
            crate::updater::on_quit(cx);
        }
        async {}
    })
    .detach();
}

/// The main window's content, once it exists.
pub(crate) fn main_workspace(cx: &App) -> Option<Entity<workspace::Workspace>> {
    cx.try_global::<MainWorkspace>().map(|main| main.0.clone())
}

/// The main window, once it exists.
pub(crate) fn main_window(cx: &App) -> Option<AnyWindowHandle> {
    cx.try_global::<MainWindow>().map(|main| main.0)
}

/// A notice in the main window (nothing before it exists).
fn notify(cx: &mut App, notification: Notification) {
    if let Some(main) = cx.try_global::<MainWindow>().map(|m| m.0) {
        main.update(cx, |_, window, cx| window.push_notification(notification, cx))
            .ok();
    }
}

/// Later launches (File Explorer's "Open in Glint", a double-click, the taskbar's Quick search task) reach the
/// running copy here, once the first folders are open.
fn hear_later_launches(cx: &mut App) {
    let hub = launch::init(cx);
    cx.subscribe(&hub, |_, event: &launch::LaunchEvent, cx| match event {
        launch::LaunchEvent::Open { folders, from_tray } => go_to(&handed_over(folders), *from_tray, cx),
        // The item an app's "Show in folder" asks for in a folder that a launch opened just before (#13).
        launch::LaunchEvent::Reveal(targets) => go_to(&handed_over(targets), false, cx),
        launch::LaunchEvent::QuickSearch => quick_search(cx),
        // A secondary window's Settings are opened here, where they are kept (`open-settings`).
        launch::LaunchEvent::Settings { section } => {
            open_settings_in_main(cx, section.as_deref());
            core_bridge::post_to_ui(reveal_main);
        }
    })
    .detach();
    launch::hear_win_e();
}

/// The folders and items of a launch, which names them as text.
fn handed_over(targets: &[launch::Target]) -> Vec<explorer::LaunchTarget> {
    let target = |target: &launch::Target| explorer::LaunchTarget {
        path: Location::parse(&target.path),
        select: target.select.as_ref().map(PathBuf::from),
    };
    targets.iter().map(target).collect()
}

/// Opens `targets` in the main window and brings it forward, `from_tray` if that is where it was as they were asked for.
fn go_to(targets: &[explorer::LaunchTarget], from_tray: bool, cx: &mut App) {
    explorer::explorer(cx).update(cx, |explorer, cx| {
        if from_tray {
            explorer.open_from_tray(targets, cx)
        } else {
            explorer.open_requested(targets, cx)
        }
    });
    uncover_files(cx);
    // For a launch it is in front already. This maximizes it where it starts in the tray maximized.
    core_bridge::post_to_ui(reveal_main);
}

/// Has the main window show its files, where the gallery of themes was over them.
fn uncover_files(cx: &mut App) {
    let (Some(main), Some(workspace)) = (main_window(cx), main_workspace(cx)) else {
        return;
    };
    main.update(cx, |_, window, cx| {
        workspace.update(cx, |workspace, cx| workspace.uncover_files(window, cx));
    })
    .ok();
}

/// Settings in the main window, at `section` when one is named.
fn open_settings_in_main(cx: &mut App, section: Option<&str>) {
    let (Some(main), Some(workspace)) = (main_window(cx), main_workspace(cx)) else {
        return;
    };
    let section = section.map(str::to_string);
    main.update(cx, move |_, window, cx| {
        workspace.update(cx, |_, cx| {
            workspace::Workspace::open_settings_at(section.as_deref(), window, cx);
        });
    })
    .ok();
}

/// The shortcut, the tray menu's Quick search, a launch with `--quick-search`: the Quick Search window comes or goes.
fn quick_search(cx: &mut App) {
    quick_search::toggle(cx);
}

/// The Quick Search window's hub: "show it in Glint" opens the folder (or the file's folder, the file selected)
/// in a tab and brings the main window forward.
fn start_quick_search(cx: &mut App) {
    let hub = quick_search::init(cx);
    cx.subscribe(&hub, |_, event: &quick_search::QuickSearchEvent, cx| {
        if let quick_search::QuickSearchEvent::Reveal { path, dir } = event {
            let target = if *dir {
                explorer::LaunchTarget {
                    path: Location::from_path(path.clone()),
                    select: None,
                }
            } else {
                explorer::LaunchTarget {
                    path: Location::from_path(path.clone()).parent(),
                    select: Some(path.clone()),
                }
            };
            let from_tray = main_hwnd().is_some_and(|window| !window.is_visible());
            go_to(&[target], from_tray, cx);
        }
    })
    .detach();
}

/// Gives core the settings' labels now and again whenever they change (and only then).
fn hand_labels_to_core(cx: &mut App) {
    let handed = Rc::new(std::cell::RefCell::new(state::settings(cx).labels.clone()));
    glint_core::marks::set_labels(handed.borrow().clone());
    cx.observe_global::<state::UiState>(move |cx| {
        let labels = &state::settings(cx).labels;
        if *handed.borrow() != *labels {
            handed.borrow_mut().clone_from(labels);
            glint_core::marks::set_labels(labels.clone());
        }
    })
    .detach();
}

/// The explorer model, given last time's folders and session, keeping its share of the saved state and
/// telling the person what it has to say.
fn start_explorer(cx: &mut App) {
    explorer::init(cx);
    // What Glint knows about what the pointer rests on and what is selected.
    crate::aware::init(cx);
    let explorer = explorer::explorer(cx);
    // Where the known folders are: asked now, so the answer is there when the first folder needs it.
    explorer.update(cx, |explorer, _| explorer.read_ahead_for_start());
    if let Some(saved) = persistence::app(cx).cloned() {
        explorer.update(cx, |explorer, cx| {
            explorer.set_memory(explorer::Memory::from_app_state(saved), cx);
        });
    }
    follow_explorer(cx, &explorer);
}

/// Saves what the explorer keeps between runs, and shows or hands on what it raises.
fn follow_explorer(cx: &mut App, explorer: &Entity<Explorer>) {
    cx.subscribe(explorer, |explorer, event: &explorer::ExplorerEvent, cx| match event {
        explorer::ExplorerEvent::MemoryChanged => {
            // The explorer's four parts of the saved state; the rest of its copy is stale. Settings, which clears
            // and imports folders and folder views, hands its changes to the explorer as well
            // (`settings::update_kept`): this would otherwise save the explorer's old copy over them.
            let kept = explorer.read(cx).memory().app();
            let last_folder = kept.last_folder.clone();
            let session = kept.session.clone();
            let visits = kept.visits.clone();
            let folder_views = kept.folder_views.clone();
            persistence::update_app(cx, move |app| {
                app.last_folder = last_folder;
                app.session = session;
                app.visits = visits;
                app.folder_views = folder_views;
            });
        }
        explorer::ExplorerEvent::Notice(notice) => show_notice(cx, notice),
        explorer::ExplorerEvent::Reading(note) => archive_reading(cx, note.clone()),
        // A previous version, a disk image, a file inside an archive: copied out, mounted or extracted, then opened.
        explorer::ExplorerEvent::Handoff(handoff) => {
            let handoff = handoff.clone();
            explorer.update(cx, |e, cx| e.handoff(handoff, cx).detach());
        }
        _ => {}
    })
    .detach();
}

#[cfg(test)]
mod tests;
