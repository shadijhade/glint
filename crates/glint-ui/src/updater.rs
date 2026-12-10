//! Finding, downloading and installing Glint's updates.
//!
//! docs/architecture/updates.md describes the flow from a check to the installer. Copies that are already installed
//! rely on the feed, `PUBLIC_KEY`, the installer's command line and the files in the updates folder, so a change to
//! any of them must keep those copies updating.

mod feed;
mod files;
mod installer;
mod model;
mod scoop;
mod signature;
mod source;
mod view;
mod words;

pub(crate) use feed::{Available, notes_text};
pub(crate) use model::{Hooks, Install, Policy, Status, Updater, Waits};
pub(crate) use source::http_source;
pub(crate) use view::{show, update_button, window_active};
pub(crate) use words::os_reason;

use crate::kit::prelude::*;
use feed::parse_version;
use installer::{LaunchError, Launcher, Windows};
use model::Config;
use source::Source;
use std::ffi::OsString;
use std::io;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

/// The update manifest of the latest release.
const MANIFEST_URL: &str = "https://github.com/shadijhade/glint/releases/latest/download/latest.json";

/// GitHub's API for the latest release, asked when the manifest can't be used.
const LATEST_RELEASE_API: &str = "https://api.github.com/repos/shadijhade/glint/releases/latest";

/// The releases page. A version's notes are at `…/tag/v<version>`.
const RELEASES: &str = "https://github.com/shadijhade/glint/releases";

/// The minisign public key the releases are signed with, in base64 as Tauri's updater stores it.
///
/// `crates/shadui-index/update-pubkey.txt` holds the same key for the instant search service, and a test compares
/// the two. `scripts/release.mjs` reads this line with a regular expression, so it stays in this file on one line.
pub const PUBLIC_KEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IENFMzYxRjUwQTI4MTYxQzcKUldUSFlZR2lVQjgyenRlb0tmR1RMMEprZWxKdTNHZVhON0hNU1haSGNUYzdSY0czYkt0dXJLaXgK";

/// How often Glint looks, by the wall clock (time asleep counts).
const CHECK_EVERY: Duration = Duration::from_hours(1);

/// After a look that failed (offline, or just woken with the network not back yet), the next one comes sooner.
const RETRY_AFTER: Duration = Duration::from_mins(10);

/// How often the clock is read. Windows' timers don't count time asleep (since Windows 8), so one long timer would
/// wait for hours of time awake; a short one wakes nothing that matters.
const TICK: Duration = Duration::from_mins(5);

/// Coming back to the window after this long away looks again.
const LOOK_AGAIN_AFTER_AWAY: Duration = Duration::from_mins(30);

/// The shared model, in a GPUI `Global`.
struct Shared(Entity<Updater>);

impl Global for Shared {}

/// Makes the shared model and starts checking.
///
/// Call it once, before the first state write, because whether a saved state exists tells an update from a fresh
/// install. `started_in_tray` is true for a `--tray` start, and `auto` is the setting to install updates by
/// themselves.
pub(crate) fn init(
    cx: &mut App,
    source: Arc<dyn Source>,
    hooks: Hooks,
    started_in_tray: bool,
    auto: bool,
) -> Entity<Updater> {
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

/// The version in `GLINT_UPDATE_DRY_RUN`, read in a debug build only.
///
/// With it the updater acts as the setup program's copy of that version, with the real feed, download, signature
/// check, notices and quitting, but it starts nothing and prints what it would have run.
#[must_use]
pub(crate) fn dry_run() -> Option<String> {
    if !cfg!(debug_assertions) {
        return None;
    }
    std::env::var("GLINT_UPDATE_DRY_RUN")
        .ok()
        .filter(|version| parse_version(version).is_some())
}

/// The dry run's [`Launcher`], which prints what it would start and starts nothing.
struct DryRun;

impl Launcher for DryRun {
    #[expect(
        clippy::disallowed_methods,
        reason = "the dry run prints the parameters it would pass"
    )]
    fn launch(&self, installer: &Path, parameters: &[u16]) -> Result<(), LaunchError> {
        eprintln!(
            "glint: dry run: would run {} {}",
            installer.display(),
            String::from_utf16_lossy(parameters)
        );
        Ok(())
    }

    fn spawn_hidden(&self, program: &Path, args: &[OsString], _dir: &Path) -> io::Result<()> {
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

/// Installs a checked update as the app quits ([`Updater::install_on_quit`]). A failure goes to the crash log, as no
/// window is left to show it.
pub(crate) fn on_quit(cx: &mut App) {
    if let Some(updater) = try_shared(cx) {
        updater.update(cx, |updater, _| {
            if let Err(error) = updater.install_on_quit() {
                glint_core::crash::note(format_args!("couldn't install the update on the way out: {error}"));
            }
        });
    }
}

/// The shared model, if one was made.
pub(crate) fn try_shared(cx: &App) -> Option<Entity<Updater>> {
    cx.try_global::<Shared>().map(|shared| shared.0.clone())
}

/// Makes `updater` the shared model without starting it.
#[cfg(test)]
pub(crate) fn set_shared(cx: &mut App, updater: Entity<Updater>) {
    cx.set_global(Shared(updater));
}

/// The tests, and the fakes that About's tests use.
#[cfg(test)]
pub(crate) mod tests;
