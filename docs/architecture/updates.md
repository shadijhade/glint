# How Glint updates itself

Glint updates itself the way a browser does, so that nobody has to think about it. The code is `crates/glint-ui/src/updater.rs` and the modules under `crates/glint-ui/src/updater/`. How a release is made and signed is in [releasing.md](../releasing.md).

## Finding a new version

Glint checks at start and then every hour by the wall clock (`CHECK_EVERY`). After a failed check it tries again sooner (`RETRY_AFTER`), and it checks again when a window comes back after half an hour away (`LOOK_AGAIN_AFTER_AWAY`). A short timer reads the clock every few minutes (`TICK`) instead of one long timer, because Windows' timers don't count time asleep.

A check reads the latest release's `latest.json` (`MANIFEST_URL`). When that can't be read, it asks GitHub's API for the latest release (`LATEST_RELEASE_API`). Only the setup program's copy takes the installer's address and signature from `latest.json`. Glint keeps checking after it has found a version, and a newer release replaces the one offered so far.

## Downloading and installing

The setup program's copy downloads the installer in the background as soon as it finds one, except on a metered connection. An interrupted download resumes where it stopped, with an HTTP range request. The installer's minisign signature is checked with `PUBLIC_KEY`, together with the version it was signed for, before anything runs it and again right before it runs. The checked installer waits in the updates folder, so a later start still has it.

Glint then shows "Update ready" once, with Restart now. Restart now asks the questions that quitting asks, saves, stops the tools and runs the installer with its progress showing (`/P /UPDATE /R`, which the installer in `crates/glint/installer` reads), and the installer starts Glint again. Otherwise the update installs silently when Glint quits, or, after a start in the tray, before anyone opens the window. Nothing installs by itself while Windows signs out or shuts down, or while another Glint process runs that this one didn't start.

Other copies update differently:

- A copy that Scoop installed for this user updates through Scoop. After Glint quits, a PowerShell helper runs `scoop update glint` and starts Glint again, so Scoop and the tools that read it, such as UniGetUI, know the new version. A Scoop copy installed beside the setup program's copy is updated the same way after the setup program's copy updated itself.
- The Microsoft Store updates its own copy, and a debug build never updates.
- A portable copy, or one that Scoop installed for all users, says that a new version exists and links to its release page.

## The files the updater keeps

The updates folder is `updates` in Glint's local app data folder. While the installer downloads it is `<name>.part`. Once checked it is renamed to `<name>`, and `ready.json` beside it records its version, address and signature. The Scoop helper's script, its jobs and their results are in the same folder. `updater.json`, in the roaming app data folder, records the version that ran last, the version last announced and the version an install was last started for. Versions before 0.14 downloaded into `glint-update-…` folders in `%TEMP%`, which a start removes after a day.

Copies that are already installed rely on the feed, `PUBLIC_KEY`, the installer's command line and these files. A change to any of them must keep those copies updating, and must still handle what an older version left in the updates folder.

## Notices

Notices go to the main window. While that window is hidden in the tray or minimized, they wait until it comes back, and a Windows notification says the same in the meantime. Only the setup program's copy sends Windows notifications, because only it has the app identity that its shortcuts carry. The header's button appears once there is something to do, as Update, or as Restart to update once the download is in.

A secondary window never checks, installs or writes `updater.json`, and it doesn't show the notice after an update. Its model exists, because Settings → About reads it, and stays idle.

## Testing and wiring

The model takes the network as a `Source`, its calls into Windows as a `Launcher` (starting the installer or the Scoop helper, finding other Glint processes, whether the session is ending), and quitting with the questions before it as `Hooks`. The tests give it fakes of all three and a clock of their own. The real source is `HttpSource`, which uses reqwest over rustls on glint-core's runtime and never on the UI thread.

In a debug build, `GLINT_UPDATE_DRY_RUN=<version>` makes the updater act as the setup program's copy of that version, with the real feed, download, signature check and notices. It starts nothing, and prints what it would have run.

`startup.rs` calls `init` before the first state write, hands the model's events to `show` in the main window, calls `on_quit` from `on_app_quit` and `Updater::set_auto` when the setting changes. The workspace calls `window_active` when a window comes to the front, and the toolbar draws `update_button`.
