//! Glint's interface on GPUI. How it is built, and the rules its views keep to: docs/architecture/ui.md.
//! [`run`] brings up the shared services in order, then `startup::start` the rest, which is where they meet.
//!
//! Read in this order before writing a component:
//! 1. `kit`: the controls and layout helpers every view uses (and the only place gpui-component is touched).
//! 2. `theme` and `i18n`: colors/sizes as tokens, and `t!` for every string; right to left.
//! 3. `core_bridge`: how a view calls glint-core without waiting, and hears its events.
//! 4. `actions`: commands and their keys.
//! 5. `dialogs::timeline`: the exemplar, a whole dialog with model, view, states, accessibility and test.
//! 6. `workspace`: the main window the components plug into.

#![forbid(unsafe_code)]
#![cfg_attr(test, expect(clippy::missing_panics_doc, reason = "tests panic when they fail"))]

mod about;
mod data_folder;
mod marks_follow;
mod selftest;
mod startup;
pub mod updater;
mod workspace;

// The kit's modules keep their paths here (`crate::kit`, `crate::theme`, `crate::t!`).
pub(crate) use glint_kit::{actions, art, i18n, interface_size, keep, kit, perf, shortcuts, stage, t, theme, unheard};
// So do the explorer's (`crate::explorer`, `crate::core_bridge`, `crate::state`).
pub(crate) use glint_explorer::{aware, core_bridge, explorer, persistence, platform, state};
// So do the views' (`crate::components`, `crate::dialogs`, `crate::notices`).
pub(crate) use glint_views::{clipboard, components, dialogs, drops, frame, marking, notices};

#[cfg(test)]
mod a11y_tests;
#[cfg(test)]
mod language_tests;
#[cfg(test)]
mod rtl_wrap_tests;
#[cfg(test)]
mod settings_tests;
#[cfg(test)]
pub(crate) mod testing;

/// Starts the app and runs until it quits. Returns the exit code core asked for (0 normally); the caller
/// (`Glint.exe`) passes it to the process.
#[must_use]
pub fn run() -> i32 {
    // One Glint per session: a later launch hands its folders to the running copy and ends here, before any
    // window or GPUI. (Glint.exe has already answered as a worker if it was started as one.)
    let request = match platform::launch::begin() {
        platform::launch::Startup::Exit => return 0,
        platform::launch::Startup::Run(request) => request,
    };
    // Windows starts Glint before it has every drive there, and the data can be on one of those.
    if request.tray {
        glint_core::data_folder::wait_for_it(platform::launch::is_called);
    }
    // The last session's folders are read now, on a thread of their own, while GPUI and the GPU are made (that
    // takes 85-155 ms): a tab's first listing is then waiting for it. A secondary window leaves it to the main one.
    if !platform::secondary::is_secondary() {
        glint_core::startup::begin();
    }
    // The language before anything says a word: Windows' display language, or GLINT_LANGUAGE. One chosen in Settings
    // takes its place with the saved state.
    i18n::init();
    // The assets are the icons: without them every icon, the title bar's buttons included, is invisible.
    // The kit's, not gpui-component's: that set embeds only its own 101 icons, and any other Lucide icon
    // (HeartPulse, ShieldAlert, file types…) would silently draw nothing. All of them add about 1 MiB to the
    // binary and nothing to memory until an icon is drawn.
    glint_core::startup::mark("single instance");
    let app = gpui_kit::application().with_assets(art::Assets);
    glint_core::startup::mark("gpui application");
    perf::keep_frames();
    app.run(move |cx| {
        glint_core::startup::mark("gpui running");
        gpui_kit::init(cx);
        kit::init(cx);
        // The setup program's copy takes the app identity its Start menu and desktop shortcuts carry (installer.nsi's
        // SetLnkAppUserModelId), before any window: the taskbar groups every window with the pinned shortcut however
        // Glint was started (with Windows, from File Explorer, by an update), and Windows' own notifications work.
        if glint_core::installed_by_setup() || updater::dry_run().is_some() {
            cx.set_app_identity(glint_core::host::IDENTIFIER, "Glint");
        }
        glint_core::startup::mark("kit");
        state::init(cx);
        // The saved state, its settings first: the theme reads them.
        persistence::init(cx);
        glint_core::startup::mark("saved state");
        theme::init(cx);
        shortcuts::init(cx);
        glint_core::startup::mark("theme, language, shortcuts");
        core_bridge::init(cx);
        glint_core::startup::mark("core");
        about::init(cx);

        // Closing the last window quits. With the tray keeping Glint running, closing only hides the window
        // (startup.rs), so this doesn't come.
        cx.on_window_closed(|cx, _| {
            // The Quick Search window and that of the menus, made ahead of time and only ever hidden, don't keep the app open.
            // Nor does that of the copies, which end with the app, or one with the properties of a file or Quick Look's.
            let windows = cx.windows();
            if windows.iter().all(|window| {
                components::quick_search::is_quick_window(cx, *window)
                    || components::menus::sheet::is_one(cx, *window)
                    || components::operations::is_operations_window(cx, *window)
                    || components::properties::is_one(cx, *window)
                    || components::preview::quick_look::is_its_window(cx, *window)
            }) {
                components::quick_search::close(cx);
                components::menus::sheet::close(cx);
                cx.quit();
            }
        })
        .detach();

        startup::start(cx, request);
        cx.activate(true);
    });
    // The tray icon and the shortcut go with the app, and Windows' previewer lets go of its file.
    platform::tray::shutdown();
    platform::preview_host::shutdown();
    perf::write_kept();
    platform::restart::start_if_asked();
    core_bridge::exit_code()
}
