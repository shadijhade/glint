//! Glint's interface on GPUI. How it is built, and the rules its views keep to: docs/architecture/ui.md.
//!
//! **Read in this order** before writing a component:
//!
//! 1. `kit`: the controls and layout helpers every view uses (and the only place gpui-component is touched).
//! 2. `theme` and `i18n`: colors/sizes as tokens, and `t!` for every string; right to left.
//! 3. `core_bridge`: how a view calls glint-core without waiting, and hears its events.
//! 4. `actions`: commands and their keys.
//! 5. `dialogs::timeline`: the exemplar, a whole dialog with model, view, states, accessibility and test.
//! 6. `workspace`: the main window the components plug into.
//!
//! **Start-up order** (in [`run`]): one copy per session (`platform::launch::begin`), the language
//! (`i18n::init`), then `gpui_kit::init`, `state::init`, `persistence::init`, `theme::init`, `actions::init`,
//! `core_bridge::init`;
//! then `startup::start`: the preview host, the explorer and its saved share, the tray, the Jump List, the
//! main window (hidden, placed, shown), the first folders and later launches. startup.rs is where the
//! services meet.

// A test panics when it fails. clippy.toml's check-private-items, there so that private unsafe functions document
// their safety, also makes missing_panics_doc ask every test function for a section saying so.
#![cfg_attr(test, allow(clippy::missing_panics_doc))]

mod actions;
/// Glint's own pictures: folders, pages, chips, and the light behind the window.
mod art;
/// What Glint knows about what the pointer rests on and what is selected, kept ready.
mod aware;
mod components;
mod core_bridge;
mod dialogs;
mod drops;
mod explorer;
mod i18n;
mod keep;
mod kit;
/// Marking what is selected, from the keys, the menus and the palette.
mod marking;
/// Following XYplorer's `tag.dat` once it was brought in.
mod marks_follow;
mod notices;
/// Timings for measuring, among the frame log's lines (`GLINT_FRAME_LOG`).
mod perf;
mod persistence;
mod platform;
mod selftest;
/// A pane's view, flown into and out of: opening a folder zooms into it.
mod stage;
mod startup;
mod state;
mod theme;
/// Glint keeping itself up to date: latest.json, the signed installer, the Update button.
pub mod updater;
mod workspace;

/// Every reachable control named, and the bars mirrored in Arabic, across the main views.
#[cfg(test)]
mod a11y_tests;
/// Wrapped right-to-left paragraphs on the real DirectWrite (the vendored GPUI's line layout).
#[cfg(test)]
mod rtl_wrap_tests;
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
    // The last session's folders are read now, on a thread of their own, while GPUI and the GPU are made (that
    // takes 85-155 ms): a tab's first listing is then waiting for it. A secondary window leaves it to the main one.
    if !platform::secondary::is_secondary() {
        glint_core::startup::begin();
    }
    // The language before anything says a word: Windows' display language, or GLINT_LANGUAGE.
    i18n::init();
    // The assets are the icons: without them every icon, the title bar's buttons included, is invisible.
    // `AllAssets`, not `Assets`: the default set embeds only gpui-component's own 101 icons, and any other
    // Lucide icon (HeartPulse, ShieldAlert, file types…) would silently draw nothing. All of them add about
    // 1 MiB to the binary and nothing to memory until an icon is drawn.
    glint_core::startup::mark("single instance");
    let app = gpui_kit::application().with_assets(gpui_kit::assets::AllAssets);
    glint_core::startup::mark("gpui application");
    app.run(move |cx| {
        glint_core::startup::mark("gpui running");
        gpui_kit::init(cx);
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
        actions::init(cx);
        glint_core::startup::mark("theme, language, actions");
        core_bridge::init(cx);
        glint_core::startup::mark("core");

        // Closing the last window quits. With the tray keeping Glint running, closing only hides the window
        // (startup.rs), so this doesn't come.
        cx.on_window_closed(|cx, _| {
            // The Quick Search window, made ahead of time and only ever hidden, doesn't keep the app open.
            let windows = cx.windows();
            if windows
                .iter()
                .all(|window| components::quick_search::is_quick_window(cx, *window))
            {
                components::quick_search::close(cx);
                cx.quit();
            }
        })
        .detach();

        startup::start(cx, request);
        cx.activate(true);
    });
    // The tray icon and the shortcut go with the app.
    platform::tray::shutdown();
    core_bridge::exit_code()
}
