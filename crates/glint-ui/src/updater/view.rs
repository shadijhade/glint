use super::feed::Available;
use super::model::{InstallError, Offer, UpdaterEvent};
use super::{Install, Updater, Waits, try_shared};
use crate::kit::prelude::*;
use crate::notices::corner;
use crate::{core_bridge, t, theme};

/// The "Update available" or "Update ready" notice (one at a time: a later one takes its place).
struct OfferToast;
/// The download's progress notice (an info notice with an id).
struct ProgressToast;
/// Windows' own notification, while the window is hidden.
struct SystemToast;

/// Notices that came while the main window was hidden (in the tray, or minimized), shown when it is back.
#[derive(Default)]
struct Held(Vec<UpdaterEvent>);

impl Global for Held {}

#[cfg(test)]
thread_local! {
    /// Tests' windows have no Windows window to ask: this says whether they count as hidden.
    static HIDDEN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Makes the tests' windows count as hidden (in the tray), or not.
#[cfg(test)]
fn pretend_hidden(hidden: bool) {
    HIDDEN.with(|cell| cell.set(hidden));
}

/// Whether `window` is where the person can see it: shown, and not minimized.
fn on_screen(window: &Window) -> bool {
    #[cfg(test)]
    if HIDDEN.with(std::cell::Cell::get) {
        return false;
    }
    core_bridge::hwnd_of(window).is_none_or(|hwnd| hwnd.is_visible() && !hwnd.is_minimized())
}

/// Words an event as a notice in `window`, the main window. Call it from the subscription to the model. While the
/// window is hidden the notice waits for it ([`window_active`]), and an offer is said by Windows meanwhile. A progress
/// notice that ends goes at once, shown or not.
pub(crate) fn show(event: &UpdaterEvent, window: &mut Window, cx: &mut App) {
    let ends_progress = matches!(event, UpdaterEvent::Ready { waits: None, .. } | UpdaterEvent::Replaced);
    if ends_progress || on_screen(window) {
        push(event, window, cx);
    } else {
        hold(event, window, cx);
    }
}

/// From the workspace, when a window comes to the front: the model hears that someone is looking (and looks again
/// after a long time away), and the main window shows the notices that came while it was hidden.
pub(crate) fn window_active(window: &mut Window, cx: &mut App) {
    if !window.is_window_active() {
        return;
    }
    if let Some(updater) = try_shared(cx) {
        updater.update(cx, Updater::window_shown);
    }
    if crate::startup::main_window(cx).is_none_or(|main| main == window.window_handle()) {
        show_held(window, cx);
    }
}

/// Shows the notices that waited for the main window, once it is on screen; Windows' own one goes.
fn show_held(window: &mut Window, cx: &mut App) {
    if !on_screen(window) {
        return;
    }
    let held = cx.try_global::<Held>().map(|held| held.0.clone()).unwrap_or_default();
    if held.is_empty() {
        return;
    }
    cx.set_global(Held::default());
    window.remove_notification::<SystemToast>(cx);
    for event in &held {
        push(event, window, cx);
    }
}

/// Keeps a notice for when the window is back: offers (the latest one only), the greeting and a failure. Progress
/// and "Installing" only matter while they happen.
fn hold(event: &UpdaterEvent, window: &mut Window, cx: &mut App) {
    let is_offer = |event: &UpdaterEvent| {
        matches!(
            event,
            UpdaterEvent::Found { .. } | UpdaterEvent::Ready { waits: Some(_), .. }
        )
    };
    let offer = is_offer(event);
    if !offer && !matches!(event, UpdaterEvent::Updated { .. } | UpdaterEvent::Failed { .. }) {
        return;
    }
    let held = &mut cx.default_global::<Held>().0;
    held.retain(|old| {
        if offer {
            !is_offer(old)
        } else {
            std::mem::discriminant(old) != std::mem::discriminant(event)
        }
    });
    held.push(event.clone());
    if offer {
        tell_windows(event, window, cx);
    }
}

/// An offer said by Windows itself (a toast in its notification center) while the window is hidden; a click brings
/// the window back, where the notice with its button waits. It takes the app identity the setup program's
/// shortcuts carry (startup.rs sets it); without one, Windows shows nothing.
fn tell_windows(event: &UpdaterEvent, window: &mut Window, cx: &mut App) {
    let (title, body) = match event {
        UpdaterEvent::Ready {
            version,
            waits: Some(waits),
        } => (
            t!("Glint {version} is ready", version = version.clone()),
            match waits {
                Waits::Quit => t!("It installs when you quit Glint. Open Glint to restart now."),
                Waits::Restart => t!("Open Glint to install it."),
                Waits::Retry => t!("It didn't install last time. Open Glint to try again."),
            },
        ),
        UpdaterEvent::Found { version, offer } => (
            t!("Glint {version} is available", version = version.clone()),
            match offer {
                Offer::Install => t!("Open Glint to install it."),
                Offer::Scoop => t!("Open Glint to update it through Scoop."),
                Offer::Download => t!("Open Glint to download it."),
            },
        ),
        _ => return,
    };
    window.push_notification(
        Notification::info(body)
            .title(title)
            .id::<SystemToast>()
            .system()
            .on_click(|_, _, _| core_bridge::post_to_ui(crate::startup::reveal_main)),
        cx,
    );
}

/// The in-app notice for an event.
fn push(event: &UpdaterEvent, window: &mut Window, cx: &mut App) {
    match event {
        UpdaterEvent::Found { version, offer } => push_found(version, *offer, window, cx),
        UpdaterEvent::Ready {
            version,
            waits: Some(waits),
        } => push_waiting(version, *waits, window, cx),
        UpdaterEvent::Ready { waits: None, .. } | UpdaterEvent::Replaced => {
            window.remove_notification::<ProgressToast>(cx);
        }
        UpdaterEvent::Updated { version } => {
            let version = version.clone();
            window.push_notification(
                Notification::success(t!("See what's new in this version."))
                    .title(t!("Updated to Glint {version}", version = version.clone()))
                    .action(move |_, _, _| {
                        let url = Available::release_page(&version);
                        Button::new("update-whats-new")
                            .label(t!("What's new"))
                            .on_click(move |_, _, cx| cx.open_url(&url))
                    }),
                cx,
            );
        }
        UpdaterEvent::Downloading { version, percent } => {
            let message = match percent {
                Some(percent) => t!(
                    "Downloading version {version}… {percent}%",
                    version = version.clone(),
                    percent = *percent
                ),
                None => t!("Downloading version {version}…", version = version.clone()),
            };
            corner::show_under_way(Notification::info(message).id::<ProgressToast>(), window, cx);
        }
        UpdaterEvent::Installing { version } => corner::show_under_way(
            Notification::info(t!("Installing version {version}…", version = version.clone())).id::<ProgressToast>(),
            window,
            cx,
        ),
        UpdaterEvent::Failed { error, url } => push_failed(error, url, window, cx),
    }
}

/// The notice that a newer version is out, with the button its install path calls for.
fn push_found(version: &str, offer: Offer, window: &mut Window, cx: &mut App) {
    let (message, label) = match offer {
        Offer::Install => (
            t!(
                "Version {version} is ready. Installing it restarts the app.",
                version = version.to_owned()
            ),
            t!("Install"),
        ),
        Offer::Scoop => (
            t!(
                "Version {version} is out. Scoop updates Glint, then it starts again.",
                version = version.to_owned()
            ),
            t!("Update"),
        ),
        Offer::Download => (
            t!("Version {version} is out.", version = version.to_owned()),
            t!("Download"),
        ),
    };
    window.push_notification(
        Notification::info(message)
            .title(t!("Update available"))
            .id::<OfferToast>()
            .action(move |_, _, _| {
                Button::new("update-found-install")
                    .label(label.clone())
                    .on_click(|_, window, cx| {
                        window.remove_notification::<OfferToast>(cx);
                        if let Some(updater) = try_shared(cx) {
                            updater.update(cx, Updater::install);
                        }
                    })
            }),
        cx,
    );
}

/// The notice that the download is in and what it waits for, with a button to restart now.
fn push_waiting(version: &str, waits: Waits, window: &mut Window, cx: &mut App) {
    let body = match waits {
        Waits::Quit => t!("It installs when you quit Glint, or restart now."),
        Waits::Restart => t!("Restart Glint to install it."),
        Waits::Retry => t!("It didn't install last time. Restart now to try again."),
    };
    window.push_notification(
        Notification::success(body)
            .title(t!("Glint {version} is ready", version = version.to_owned()))
            .id::<OfferToast>()
            .action(move |_, _, _| {
                Button::new("update-restart")
                    .label(t!("Restart now"))
                    .on_click(|_, window, cx| {
                        window.remove_notification::<OfferToast>(cx);
                        if let Some(updater) = try_shared(cx) {
                            updater.update(cx, Updater::install);
                        }
                    })
            }),
        cx,
    );
}

/// The notice that installing failed, with a button to the page to download from.
fn push_failed(error: &InstallError, url: &str, window: &mut Window, cx: &mut App) {
    let url = url.to_owned();
    window.remove_notification::<ProgressToast>(cx);
    window.push_notification(
        Notification::error(error.message())
            .title(t!("Couldn't install the update"))
            .action(move |_, _, _| {
                let url = url.clone();
                Button::new("update-failed-download")
                    .label(t!("Download"))
                    .on_click(move |_, _, cx| cx.open_url(&url))
            }),
        cx,
    );
}

/// The header's Update button: there once there is something to do (not while an update comes in by itself), a
/// spinner while it installs. Update opens Settings at About; Restart to update (the download is in) restarts.
/// The workspace puts it before the Settings button and observes the model to redraw.
pub(crate) fn update_button(cx: &App) -> Option<AnyElement> {
    let updater = try_shared(cx)?;
    let updater = updater.read(cx);
    let available = updater.available()?;
    if updater.fetching_quietly() {
        return None;
    }
    let install = updater.install_state();
    let ready = install == Install::Ready;
    let working = install.working();
    let t = theme::tokens(cx).clone();
    let (label, tip) = if ready {
        (
            t!("Restart to update"),
            t!(
                "Version {version} is ready: Glint restarts into it",
                version = available.version.clone()
            ),
        )
    } else {
        (
            t!("Update"),
            t!("Version {version} is available", version = available.version.clone()),
        )
    };
    Some(
        Button::new("update")
            .custom(
                ButtonCustomVariant::new(cx)
                    .color(t.primary.opacity(0.))
                    .foreground(t.primary)
                    .hover(t.accent)
                    .active(t.accent),
            )
            .small()
            .icon(IconName::Sparkles)
            .label(label)
            .loading(working)
            .tooltip(tip)
            .on_click(move |_, window, cx| {
                if ready {
                    if let Some(updater) = try_shared(cx) {
                        updater.update(cx, Updater::install);
                    }
                } else {
                    crate::components::settings::open_at(window, cx, Some(crate::components::settings::ABOUT));
                }
            })
            .into_any_element(),
    )
}

#[cfg(test)]
mod tests;
