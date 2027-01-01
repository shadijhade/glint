# How Glint updates itself

Glint updates itself the way a browser does, so that nobody has to think about it. The code is `crates/glint-ui/src/updater.rs` and the modules under `crates/glint-ui/src/updater/`. How a release is made is in [CONTRIBUTING.md](../../CONTRIBUTING.md#releases).

## Finding a new version

Glint checks at start and then every hour by the wall clock (`CHECK_EVERY`). After a failed check it tries again sooner (`RETRY_AFTER`), and it checks again when a window comes back after half an hour away (`LOOK_AGAIN_AFTER_AWAY`). A short timer reads the clock every few minutes (`TICK`) instead of one long timer, because Windows' timers don't count time asleep.

At start Glint first reads `updater.json` and takes back the checked installer a run before kept. A check that answers before then waits, is weighed against the kept installer like any later answer, and counts as the check at start. Acted on at once, it could save over `updater.json` before the file was read, and lose the record of an install that didn't take.

A check reads the latest release's `latest.json` (`MANIFEST_URL`). When that can't be read, it asks GitHub's API for the latest release (`LATEST_RELEASE_API`). Only the setup program's copy and a [portable one](../portable.md) take the installer's address and signature from `latest.json`. Glint keeps checking after it has found a version. What it finds replaces the version offered so far when it is newer, or when it is the same version with another installer, as when the feed answers after GitHub's API did, or when the release's installer was signed or uploaded again. An answer without an installer never replaces an offer that has one, so a newer version that only GitHub's API knows waits for a check that reads the feed. A version that is installing keeps its place until Glint has quit or the install didn't start, and so does a version the person is asked about installing, until they answer. A replaced offer's download stops, and its files are removed on a background thread before the next download starts.

## Downloading and installing

Such a copy downloads the installer in the background as soon as it finds one, except on a metered connection. An interrupted download resumes where it stopped, with an HTTP range request. When a server answers that request with another part of the file, or the part can't be flushed to disk, the part is dropped and the next try downloads the whole file. The installer's minisign signature is checked with `PUBLIC_KEY`, together with the version it was signed for, before anything runs it and again right before it runs. The checked installer waits in the updates folder, so a later start still has it.

Glint then says once that the version is ready, with Restart now. Restart now asks the questions that quitting asks (a running file operation ends first, and a copy still in the queue asks), saves, stops the tools and runs the installer with its progress showing (`/P /UPDATE /R /ARGS`, which the installer in `crates/glint/installer` reads), and the installer starts Glint again. Until the person answers, the version asked about keeps its place, so a yes installs that version, or says why it couldn't. After a no, a newer version is offered at the next check.

When updates install by themselves (Settings → About), a checked update otherwise installs silently when Glint quits (`/S /UPDATE`), or, after a start in the tray, before anyone opens the window (`/S /UPDATE /R /ARGS --tray`), once start-up has settled (`SETTLE`) and nothing is going on that a restart would cut short. Nothing installs by itself while Windows signs out or shuts down, or while another Glint process runs that this one didn't start. One that an agent, such as Claude Code, runs as its MCP server doesn't count: the update ends it, and the agent has to be connected to it again.

A portable copy is updated by the same installer. With `/UNPACK` in its command line, right after `/UPDATE`, and `/D=<the copy's folder>\glint-update` at the very end, it changes only the program's files in that folder: no entry in the registry, no shortcut, no uninstaller. It unpacks the new files into `glint-update` first. Once all are there, it closes Glint and renames each into its place, `Glint.exe` last, so the version that was there stays whole when the drive is full or is taken out. NSIS refuses the top of a drive as a program's folder, where a copy on a stick can be, so the folder inside it is the one that is named. The installer doesn't know the program under another name, so a portable copy that was renamed only links to the release page.

A Glint that was installed in a folder that only an administrator can change, such as Program Files, is updated in the same way, but the files are put there by the installer run once more as administrator, with `/UNPACK`. Windows asks for that approval in the update that Restart now starts. Nobody is there to answer when an update installs silently, so the installer then changes nothing and ends with the code 2. The next start finds that the version didn't take and offers Restart now.

On a stick, an update always waits for Restart now, because a stick can be taken out as soon as Glint has quit. It waits as well when the updates folder is on another computer, because Windows can ask before it starts a program from there (`waits_for_restart`).

Right before an installer starts, `updater.json` records the version it was started for. A start that finds an older version still running knows that the install didn't take, and that version never installs by itself again. It waits for Restart now, which shows what goes wrong. When the record can't be saved, nothing starts by itself, and the version waits for Restart now for the rest of the run. An install the person asked for goes ahead without the record. When the installer doesn't start, the record goes back to what it was, and the checked installer waits again unless it was refused or is gone.

Other copies update differently:

- A copy that Scoop installed for this user updates through Scoop. After Glint quits, a PowerShell helper runs `scoop update glint` and starts Glint again, so Scoop and the tools that read it, such as UniGetUI, know the new version. A Scoop copy installed beside the setup program's copy is updated the same way after the setup program's copy updated itself.
- The Microsoft Store updates its own copy, and a debug build never updates.
- Any other copy, such as one that Scoop installed for all users, says that a new version exists and links to its release page.

## The files the updater keeps

The updates folder is `updates` in Glint's local app data folder, or in the [data folder that the person chose](../data-folder.md), as `updater.json` is. While the installer downloads it is `<name>.part`. Once checked it is renamed to `<name>`, and `ready.json` beside it records its version, address and signature. The Scoop helper's script, its jobs and their results are in the same folder. `updater.json`, in the roaming app data folder, records the version that ran last, the version last announced, the version an install was last started for, the version a Scoop copy beside this one was last brought to and when, and the version whose failed update through Scoop was last told about. Versions before 0.14 downloaded into `glint-update-…` folders in `%TEMP%`, which a start removes after a day.

A file the updater couldn't remove, which a later start may find, `updater.json` when it can't be written, and tools that didn't stop before an install are noted in the crash log.

Copies that are already installed rely on the feed, `PUBLIC_KEY`, the installer's command line and these files. A change to any of them must keep those copies updating, and must still handle what an older version left in the updates folder.

## What every release carries

Every installed copy, back to the Tauri builds of 0.9, finds and installs its updates through these. `scripts/release.mjs` makes them, and `scripts/verify-update.mjs` checks them the way the app does.

- **The feed**, at `https://github.com/shadijhade/glint/releases/latest/download/latest.json`. It holds `version`, `notes`, `pub_date` and `platforms."windows-x86_64"`, with a `signature` and a `url`.
- **The installer under two names.** The feed and the winget and Scoop manifests download `Glint_<version>_x64-setup.exe`. The Download links ask the latest release for `Glint-setup.exe`, the same file.
- **The update signature**, in minisign's format as Tauri wrote it: the `.sig` file and the feed's `signature` are the base64 of the whole minisign box. The trusted comment ends in `file:Glint_<version>_x64-setup.exe` and `version:<version>`, separated by tabs, and Glint refuses an installer whose signed version isn't the one announced.
- **The installer's switches**, above all `/P /UPDATE /R /ARGS` and `/S /UPDATE`, and `/UNPACK` for portable copies from 1.1 on. The [installer's page](../../crates/glint/installer/README.md#what-it-installs) lists them.
- **The service's signatures.** The installer carries `glint-index.exe.sig`, and `shadui-index.exe.sig` for services from 0.21 or before, which only take a build signed under that name ([instant-search.md](../instant-search.md#security-model)). `scripts/sign-service.mjs` makes both.

A release also has `Glint-portable.zip`, for a [portable Glint](../portable.md). The release workflow makes it from the installer with `scripts/portable.mjs`. A portable copy from before 1.1 is updated by unpacking it over the old one, and later ones update themselves from the installer.

## The update key

One minisign key signs the installer and the service. Its public half is in two places that must hold the same text: `PUBLIC_KEY` in `crates/glint-ui/src/updater.rs`, for the app, and `crates/glint-index/update-pubkey.txt`, for the service. The private half is never in the repository: the release workflow signs with it from an encrypted Actions secret. Nobody can read a secret back from GitHub, so a copy of the key and its password has to be kept elsewhere, in a password manager.

If the key is lost or leaks, the next release needs a new one, and everyone has to download that release by hand, because an installed copy trusts only the key it was built with.

`scripts/lib/minisign.mjs` does the signing with Node's own crypto. `npm run test:signing` compares what it writes with signatures that Tauri's signer made.

## Notices

Notices go to the main window. While that window is hidden in the tray or minimized, they wait until it comes back, and a Windows notification says the same in the meantime. Only the setup program's copy sends Windows notifications, because only it has the app identity that its shortcuts carry. The header's button appears once there is something to do, as Update, or as Restart to update once the download is in.

A notice says what a ready update waits for. That is Glint quitting when the update installs by itself, and Restart now otherwise, as when updates don't install by themselves or the version didn't install last time. After a start in the tray, an update about to install isn't announced. Its notice shows when the window opens first, or once start-up has settled and the install can't go ahead.

When an update can't be downloaded or installed, the notice says why in the window's language, with Windows' own words for an error Windows reported, and the crash log keeps the cause in English. A download Glint started by itself fails quietly, and the clock tries it again.

A secondary window never checks, installs or writes `updater.json`, and it doesn't show the notice after an update. Its model exists, because Settings → About reads it, and stays idle.

## Testing and wiring

The model takes the network as a `Source`, its calls into Windows as a `Launcher` (starting the installer or the Scoop helper, finding other Glint processes, whether the session is ending), and quitting with the questions before it as `Hooks`. The tests give it fakes of all three and a clock of their own, and each test works in a folder of its own under `%TEMP%` (`Scratch`), removed when the test ends, pass or fail. The real source is `HttpSource`, which uses reqwest over rustls on glint-core's runtime and never on the UI thread.

In a debug build, `GLINT_UPDATE_DRY_RUN=<version>` makes the updater act as a copy of that version that updates itself, with the real feed, download, signature check and notices. It starts nothing, and prints what it would have run.

`startup.rs` calls `init` before the first state write, hands the model's events to `show` in the main window, calls `on_quit` from `on_app_quit` and `Updater::set_auto` when the setting changes. Its `confirm_quit_for_update` is `Hooks::confirm_quit`, which runs the model's callback on yes and drops it on no. The version asked about keeps its place until one of the two happens. The workspace calls `window_active` when a window comes to the front, and the toolbar draws `update_button`.
