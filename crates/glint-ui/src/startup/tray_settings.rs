//! The tray icon and the quick search shortcut, as Settings says.

use super::{App, AppContext as _, Arc, Global, Notification, notify, quick_search, quit, reveal_main, state, t, tray};

/// What the tray's menu and the shortcut ask of GPUI (opening the window happens in the callback itself).
enum TrayAsk {
    QuickSearch,
    Quit,
}

/// The tray settings last applied: `(shortcut, keep running in the tray, start with Windows)`.
struct TrayApplied(Option<String>, bool, bool);

impl Global for TrayApplied {}

/// The tray icon and the shortcut, as Settings → Quick search says, at start and whenever they change.
/// `in_tray` (a `--tray` start) keeps the icon for the session even with the setting off: it is the only way
/// back to the window.
pub(super) fn start_tray(cx: &mut App, in_tray: bool) {
    let (asks, heard) = async_channel::unbounded::<TrayAsk>();
    let quick = asks.clone();
    let ready = tray::init(tray::Callbacks {
        // From the tray's own window procedure, outside GPUI: the window comes forward right here, while the
        // click still allows this process to (a posted job could lose that).
        open_main: Arc::new(reveal_main),
        quick_search: Arc::new(move || {
            let _ = quick.try_send(TrayAsk::QuickSearch);
        }),
        quit: Arc::new(move || {
            let _ = asks.try_send(TrayAsk::Quit);
        }),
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
                TrayAsk::Quit => cx.update(quit),
            }
        }
    })
    .detach();

    configure_tray(cx, in_tray);
    cx.observe_global::<state::UiState>(move |cx| configure_tray(cx, in_tray))
        .detach();
}

/// Applies the tray settings when they differ from what was applied last (every settings change lands here).
fn configure_tray(cx: &mut App, in_tray: bool) {
    let settings = state::settings(cx);
    let shortcut = settings.quick_shortcut.clone();
    let keep = settings.startup.keep_in_tray || in_tray;
    // Not without the tray: Glint would start where nothing shows it.
    let with_windows = settings.startup.start_with_windows && settings.startup.keep_in_tray;
    if let Some(TrayApplied(s, k, w)) = cx.try_global::<TrayApplied>()
        && *s == shortcut
        && *k == keep
        && *w == with_windows
    {
        return;
    }
    let shortcut_changed = cx
        .try_global::<TrayApplied>()
        .is_none_or(|applied| applied.0 != shortcut);
    let with_windows_changed = cx
        .try_global::<TrayApplied>()
        .is_none_or(|applied| applied.2 != with_windows);
    cx.set_global(TrayApplied(shortcut.clone(), keep, with_windows));

    tray::set_keep_running(keep);
    if let Err(error) = tray::set_tray(keep) {
        glint_core::crash::note(format_args!("{error}"));
    }
    if shortcut_changed {
        // The shortcut's listener thread is started and stopped off the UI thread: it waits for it.
        cx.spawn(async move |cx| {
            let wanted = shortcut.clone();
            let result = cx
                .background_spawn(async move { tray::set_hotkey(shortcut.as_deref()) })
                .await;
            match result {
                Ok(()) => cx.update(|cx| crate::components::settings::tell_quick_taken(None, cx)),
                Err(error) => cx.update(|cx| {
                    crate::components::settings::tell_quick_taken(wanted, cx);
                    notify(
                        cx,
                        Notification::error(error.to_string()).title(t!("Couldn't set the quick search shortcut")),
                    );
                }),
            }
        })
        .detach();
    }
    if with_windows_changed {
        // Blocking (the Store's startup task waits on Windows): off the UI thread, best effort.
        cx.background_spawn(async move {
            if let Err(error) = tray::set_start_with_windows(with_windows) {
                glint_core::crash::note(format_args!("couldn't change starting with Windows: {error}"));
            }
        })
        .detach();
    }
}
