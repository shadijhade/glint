//! The tray icon, the quick search shortcut and Start with Windows, as Settings says.

use super::{
    App, AppContext as _, Arc, Global, Notification, SharedString, notify, quick_search, quit_asking_first,
    reveal_main, state, t, tray,
};
use crate::unheard::{Unheard, unheard};
use async_channel::Sender;

/// What the tray's menu and the shortcut ask of GPUI (opening the window happens in the callback itself).
enum TrayAsk {
    QuickSearch,
    Quit,
}

/// The tray settings last applied.
#[derive(PartialEq)]
struct TrayApplied {
    shortcut: Option<String>,
    /// Closing the window leaves Glint running.
    keep: bool,
    /// The icon is in the tray.
    icon: bool,
    /// What it says under the pointer, in the language spoken.
    tip: SharedString,
}

impl Global for TrayApplied {}

/// A change of the quick search shortcut.
#[derive(Clone)]
pub(super) struct ShortcutAsk {
    /// The shortcut, or None for none.
    pub(super) keys: Option<String>,
    /// It is the one Glint starts with, not one chosen in Settings.
    pub(super) at_start: bool,
}

/// Where changes of the quick search shortcut are asked for ([`one_at_a_time`]).
struct ShortcutAsks(Sender<ShortcutAsk>);

impl Global for ShortcutAsks {}

/// Start with Windows as last asked of Windows, and where its changes are asked for ([`one_at_a_time`]).
struct StartupAsks {
    asked: Option<bool>,
    asks: Sender<bool>,
}

impl Global for StartupAsks {}

/// The tray icon and the shortcut, as Settings → Quick search says, at start and whenever they change.
/// `in_tray` (a `--tray` start) keeps the icon for the session even with Keep running in the tray off, when nothing
/// else says that Glint runs. With it on, the icon can be hidden: starting Glint again brings the window back.
pub(super) fn start_tray(cx: &mut App, in_tray: bool) {
    let (asks, heard) = async_channel::unbounded::<TrayAsk>();
    let quick = asks.clone();
    let ready = tray::init(tray::Callbacks {
        // From the tray's own window procedure, outside GPUI: the window comes forward right here, while the
        // click still allows this process to (a posted job could lose that).
        open_main: Arc::new(reveal_main),
        // The channel is unbounded, so a send fails only once the loop below has ended, as Glint quits.
        quick_search: Arc::new(move || unheard(quick.try_send(TrayAsk::QuickSearch), Unheard::Left)),
        quit: Arc::new(move || unheard(asks.try_send(TrayAsk::Quit), Unheard::Left)),
    });
    if !ready {
        glint_core::crash::note(format_args!(
            "Windows refused the tray's window; the tray and the shortcut are off"
        ));
    }
    cx.spawn(async move |cx| {
        while let Ok(ask) = heard.recv().await {
            match ask {
                TrayAsk::QuickSearch => cx.update(quick_search),
                TrayAsk::Quit => cx.update(quit_asking_first),
            }
        }
    })
    .detach();

    // The shortcut's listener thread is started and stopped off the UI thread: it waits for it.
    let shortcut = one_at_a_time(
        cx,
        |ask: ShortcutAsk| tray::set_hotkey(ask.keys.as_deref()),
        shortcut_set,
    );
    cx.set_global(ShortcutAsks(shortcut));
    configure_tray(cx, in_tray);
    cx.observe_global::<state::UiState>(move |cx| configure_tray(cx, in_tray))
        .detach();
    follow_start_with_windows(cx, tray::set_start_with_windows);
}

/// Applies the tray settings when they differ from what was applied last (every settings change lands here).
pub(super) fn configure_tray(cx: &mut App, in_tray: bool) {
    let settings = state::settings(cx);
    let shortcut = settings.quick_shortcut.clone();
    let hidden = settings.startup.keep_in_tray && settings.tray.hide_icon;
    let keep = settings.startup.keep_in_tray || in_tray;
    let wanted = TrayApplied {
        shortcut: shortcut.clone(),
        keep,
        icon: keep && !hidden,
        tip: tray::tip(),
    };
    let applied = cx.try_global::<TrayApplied>();
    if applied == Some(&wanted) {
        return;
    }
    let at_start = applied.is_none();
    let shortcut_changed = applied.is_none_or(|applied| applied.shortcut != shortcut);
    let icon = wanted.icon;
    cx.set_global(wanted);

    tray::set_keep_running(keep);
    if let Err(error) = tray::set_tray(icon) {
        glint_core::crash::note(format_args!("the tray icon wasn't made: {error}"));
        // The person counts on the icon to find a hidden window again: closing it quits, as it would with
        // Keep running off, and they are told instead of finding the window gone.
        tray::set_keep_running(false);
        notify(
            cx,
            Notification::error(error.to_string()).title(t!("Couldn't show Glint in the tray")),
        );
    }
    if shortcut_changed
        && let Some(asks) = cx.try_global::<ShortcutAsks>()
        && asks
            .0
            .try_send(ShortcutAsk {
                keys: shortcut,
                at_start,
            })
            .is_err()
    {
        glint_core::crash::note(format_args!(
            "the quick search shortcut wasn't changed: nothing takes the change"
        ));
    }
}

/// How the last change of the quick search shortcut went: Settings' Shortcut row hears whether another app holds it. A
/// portable copy starts without a word about it: the PC's own Glint has it, as a rule, and at every start.
pub(super) fn shortcut_set(cx: &mut App, ask: ShortcutAsk, result: Result<(), tray::HotkeyError>) {
    match result {
        Ok(()) => crate::components::settings::tell_quick_taken(None, cx),
        Err(error) => {
            crate::components::settings::tell_quick_taken(ask.keys, cx);
            if ask.at_start && glint_core::portable::is_portable() {
                return;
            }
            notify(
                cx,
                Notification::error(error.to_string()).title(t!("Couldn't set the quick search shortcut")),
            );
        }
    }
}

/// Asks Windows to start Glint at sign-in as Settings says, at start and whenever that changes, through `set`
/// ([`tray::set_start_with_windows`] in the app). The changes are made off the UI thread (the Store's startup
/// task waits on Windows) and one at a time, so quick toggles end where the switch was left.
pub(super) fn follow_start_with_windows(
    cx: &mut App,
    set: impl Fn(bool) -> Result<(), tray::StartupError> + Send + Sync + 'static,
) {
    let asks = one_at_a_time(cx, set, startup_set);
    cx.set_global(StartupAsks { asked: None, asks });
    ask_start_with_windows(cx);
    cx.observe_global::<state::UiState>(ask_start_with_windows).detach();
}

/// Asks for Start with Windows as Settings has it, unless that is what was asked last.
fn ask_start_with_windows(cx: &mut App) {
    let startup = &state::settings(cx).startup;
    // Not without the tray: Glint would start where nothing shows it.
    let wanted = startup.start_with_windows && startup.keep_in_tray;
    let Some(follow) = cx.try_global::<StartupAsks>() else {
        return;
    };
    if follow.asked == Some(wanted) {
        return;
    }
    let asks = follow.asks.clone();
    cx.global_mut::<StartupAsks>().asked = Some(wanted);
    if asks.try_send(wanted).is_err() {
        glint_core::crash::note(format_args!(
            "Start with Windows wasn't changed: nothing takes the change"
        ));
    }
}

/// How the last change of Start with Windows went. Windows refusing it is said, and the switch goes back to what
/// Windows does.
fn startup_set(cx: &mut App, wanted: bool, result: Result<(), tray::StartupError>) {
    let Err(error) = result else { return };
    let (title, reason) = refused_words(wanted, &error);
    notify(cx, Notification::error(reason).title(title));
    let startup = &state::settings(cx).startup;
    // The switch shows Start with Windows on only with Keep running in the tray: turned off by that, it stays off.
    if startup.start_with_windows != wanted || !(wanted || startup.keep_in_tray) {
        return;
    }
    // That is what Windows has, so the switch going back asks nothing more of it.
    if cx.has_global::<StartupAsks>() {
        cx.global_mut::<StartupAsks>().asked = Some(!wanted);
    }
    state::update(cx, |s| s.startup.start_with_windows = !wanted);
}

/// What the person is told when Windows refuses to make Start with Windows `wanted`: a title, and Windows' reason.
pub(super) fn refused_words(wanted: bool, error: &tray::StartupError) -> (SharedString, String) {
    let title = if wanted {
        t!("Couldn't start Glint with Windows")
    } else {
        t!("Couldn't stop Glint starting with Windows")
    };
    (title, error.to_string())
}

/// Makes the changes sent on the channel it returns off the UI thread, one at a time: one sent while another is
/// being made waits for it, and of several waiting only the last is made. `make` makes a change (it may block);
/// `done` hears on the UI thread how the last one made went, once no other waits.
pub(super) fn one_at_a_time<T, E>(
    cx: &mut App,
    make: impl Fn(T) -> Result<(), E> + Send + Sync + 'static,
    done: impl Fn(&mut App, T, Result<(), E>) + 'static,
) -> Sender<T>
where
    T: Clone + Send + 'static,
    E: Send + 'static,
{
    let make = Arc::new(make);
    let (asks, heard) = async_channel::unbounded::<T>();
    cx.spawn(async move |cx| {
        while let Ok(mut wanted) = heard.recv().await {
            // The changes sent meanwhile: only the last counts.
            while let Ok(later) = heard.try_recv() {
                wanted = later;
            }
            let make = make.clone();
            let asked = wanted.clone();
            let result = cx.background_spawn(async move { make(asked) }).await;
            // A change sent while this one was made says how it ends instead.
            if heard.is_empty() {
                cx.update(|cx| done(cx, wanted, result));
            }
        }
    })
    .detach();
    asks
}
