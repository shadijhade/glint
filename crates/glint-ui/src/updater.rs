//! Glint keeping itself up to date: latest.json, the signed installer, the Update button. Since 0.14 it updates the way
//! browsers do, so that nobody has to think about it.
//!
//! **Finding a new version**
//!
//! - Looks at start, then every hour by the wall clock ([`CHECK_EVERY`]), sooner after a look that failed
//!   ([`RETRY_AFTER`]), and again when the window comes back after a while away ([`LOOK_AGAIN_AFTER_AWAY`]). The
//!   clock is read every few minutes ([`TICK`]) instead of trusting one long timer: Windows' timers don't count
//!   time asleep, so the 12-hour timer before 0.14 hardly ever fired in a Glint that lived in the tray, and a new
//!   version waited for the next start.
//! - Keeps looking once it has found one: a newer release takes the place of the one offered so far.
//! - Reads the latest release's `latest.json` ([`MANIFEST_URL`]); if that can't be read, GitHub's latest-release API.
//!   Only the setup program's copy takes the installer from it.
//!
//! **Getting it, by itself** (Settings → About → Install updates automatically, on by default)
//!
//! - The setup program's copy downloads the setup program in the background as soon as it finds it, picking up
//!   where an interrupted download stopped (HTTP ranges), and not on a metered connection. Its minisign signature
//!   is checked with the key the releases are signed with ([`PUBLIC_KEY`], the version it was signed for included)
//!   **before anything runs it**, and again right before it runs. It waits, checked, in Glint's own folder
//!   (`ready.json` beside it), so a later start still has it.
//! - Then it says "Update ready" once, with Restart now. Otherwise it installs **when Glint quits** (silently, no
//!   restart), or, after a start in the tray (with Windows), **before anyone opens the window** (silently, back in
//!   the tray). Restart now asks what quitting asks (a copy running), saves, stops the tools and
//!   runs the setup program with its progress showing, which starts Glint again (`/P /UPDATE /R`, read by the
//!   installer: crates/glint/installer).
//! - Nothing installs by itself while another Glint process is running that this one didn't start, or while
//!   Windows signs out or shuts down.
//! - A copy Scoop installed updates through Scoop (`scoop update glint` once Glint has quit, then Glint starts
//!   again: [`scoop`]), so Scoop and what reads it (UniGetUI) know the new version. A Scoop copy beside the setup
//!   program's copy is brought along after the setup's copy updated itself.
//! - The Microsoft Store's copy never updates itself (the Store does), and neither does a debug build ([`Policy`]).
//!   A portable copy says a new version exists and links to it.
//!
//! **Telling the person.** Notices go to the main window. While it is hidden (in the tray, or minimized) they wait
//! and show when it is back, and Windows' own notification says it meanwhile (for the setup program's copy, which
//! has the app identity its shortcuts carry). The header's button shows once there is something to do: Update, or
//! Restart to update once the download is in.
//!
//! **A secondary window** (`platform::secondary`) never looks, greets, installs or writes the marks: the main
//! process updates Glint. The model exists there (Settings → About reads it) and stays idle.
//!
//! **Testing without a network.** The network is a [`Source`], what the updater asks of Windows (starting the
//! installer or the Scoop helper, other Glint processes, a session ending) is a [`Launcher`], and quitting and the
//! questions before it are [`Hooks`]; the tests give the model fakes of all three, and a clock of their own.
//! [`HttpSource`] is the real source (reqwest over rustls, only ever on core's runtime, never the UI thread).
//!
//! **How it is wired** (startup.rs): [`init`] early, before the first state write; a subscription
//! that hands every [`UpdaterEvent`] to [`show`] in the main window; [`window_active`] from the workspace when a
//! window comes to the front; [`on_quit`] from `on_app_quit`; [`Updater::set_auto`] when the setting changes; and
//! [`update_button`] in the toolbar.

mod feed;
mod files;
mod installer;
mod model;
mod scoop;
mod signature;
mod source;
mod view;

pub use feed::{Available, notes_text};
pub use model::{Hooks, Install, Policy, Status, Updater};
pub use source::{http_source, looks_offline};
pub use view::{show, update_button, window_active};

use crate::kit::prelude::*;
use feed::parse_version;
use installer::{Launcher, Windows};
use model::Config;
use source::Source;
use std::ffi::OsString;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

// ---- The feed and the key ---------------------------------------------------------------------------------

/// The update manifest of the latest release.
pub const MANIFEST_URL: &str = "https://github.com/shadijhade/glint/releases/latest/download/latest.json";

/// GitHub's latest-release answer, asked when the manifest can't be used (`LATEST_RELEASE_API`).
pub const LATEST_RELEASE_API: &str = "https://api.github.com/repos/shadijhade/glint/releases/latest";

/// The releases page (`RELEASES`): a version's notes are at `…/tag/v<version>`.
pub const RELEASES: &str = "https://github.com/shadijhade/glint/releases";

/// The minisign public key the releases are signed with, in base64 the way Tauri's updater stores it. The instant
/// search service trusts the same key (crates/shadui-index/update-pubkey.txt); a test compares them.
pub const PUBLIC_KEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IENFMzYxRjUwQTI4MTYxQzcKUldUSFlZR2lVQjgyenRlb0tmR1RMMEprZWxKdTNHZVhON0hNU1haSGNUYzdSY0czYkt0dXJLaXgK";

/// How often Glint looks, by the wall clock (time asleep counts).
pub const CHECK_EVERY: Duration = Duration::from_hours(1);

/// After a look that failed (offline, or just woken with the network not back yet), the next one comes sooner.
pub const RETRY_AFTER: Duration = Duration::from_mins(10);

/// How often the clock is read. Windows' timers don't count time asleep (since Windows 8), so one long timer would
/// wait for hours of time awake; a short one wakes nothing that matters.
pub const TICK: Duration = Duration::from_mins(5);

/// Coming back to the window after this long away looks again.
pub const LOOK_AGAIN_AFTER_AWAY: Duration = Duration::from_mins(30);

// ---- The shared model -------------------------------------------------------------------------------------

/// The shared model, in a GPUI `Global`.
struct Shared(Entity<Updater>);

impl Global for Shared {}

/// Makes the shared model and starts checking (see the module notes for what the caller passes). Call it
/// once, early, before the first state write. `started_in_tray`: a `--tray` start; `auto`: the setting.
pub fn init(cx: &mut App, source: Arc<dyn Source>, hooks: Hooks, started_in_tray: bool, auto: bool) -> Entity<Updater> {
    let mut config = Config::for_app(started_in_tray);
    let launcher: Arc<dyn Launcher> = match dry_run() {
        Some(version) => {
            eprintln!("glint: updater dry run as version {version}: nothing is installed");
            config.current = version;
            config.policy = Policy::SelfUpdating;
            config.sibling = None;
            Arc::new(DryRun)
        }
        None => Arc::new(Windows),
    };
    let updater = cx.new(|_| {
        let mut updater = Updater::new(source, launcher, hooks, config);
        updater.auto = auto;
        updater
    });
    cx.set_global(Shared(updater.clone()));
    updater.update(cx, Updater::start);
    updater
}

/// `GLINT_UPDATE_DRY_RUN=<version>`, in a debug build only: the updater behaves as the setup program's copy of
/// that version (the real feed, download, signature check, notices and quitting), but starts nothing, saying on
/// stderr what it would have run. For seeing the whole update in a dev build without touching an installed Glint.
#[must_use]
pub fn dry_run() -> Option<String> {
    if !cfg!(debug_assertions) {
        return None;
    }
    std::env::var("GLINT_UPDATE_DRY_RUN")
        .ok()
        .filter(|version| parse_version(version).is_some())
}

/// The dry run's [`Launcher`]: it says what it would start, and starts nothing.
struct DryRun;

impl Launcher for DryRun {
    fn launch(&self, installer: &Path, parameters: &[u16]) -> Result<(), String> {
        eprintln!(
            "glint: dry run: would run {} {}",
            installer.display(),
            String::from_utf16_lossy(parameters)
        );
        Ok(())
    }

    fn spawn_hidden(&self, program: &Path, args: &[OsString], _dir: &Path) -> Result<(), String> {
        eprintln!("glint: dry run: would start {} {args:?}", program.display());
        Ok(())
    }

    fn others_running(&self) -> bool {
        Windows.others_running()
    }

    fn session_ending(&self) -> bool {
        Windows.session_ending()
    }
}

/// From `on_app_quit`: a checked update installs on the way out ([`Updater::install_on_quit`]).
pub fn on_quit(cx: &mut App) {
    if let Some(updater) = try_shared(cx) {
        updater.update(cx, |updater, _| {
            updater.install_on_quit();
        });
    }
}

/// The shared model. Panics before [`init`]; use [`try_shared`] where it may not exist (tests).
pub fn shared(cx: &App) -> Entity<Updater> {
    cx.global::<Shared>().0.clone()
}

/// The shared model, if [`init`] (or [`set_shared`]) made one.
pub fn try_shared(cx: &App) -> Option<Entity<Updater>> {
    cx.try_global::<Shared>().map(|shared| shared.0.clone())
}

/// Makes `updater` the shared model, without starting it (tests, and a window of its own).
#[cfg(test)]
pub fn set_shared(cx: &mut App, updater: Entity<Updater>) {
    cx.set_global(Shared(updater));
}

// ---- Tests ------------------------------------------------------------------------------------------------

/// The tests, and the fakes Settings' tests borrow to drive About.
#[cfg(test)]
pub(crate) mod tests;
