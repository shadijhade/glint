# Opening folders from File Explorer

Glint can open folders for the rest of Windows. These options are off until you turn them on in **Settings → Windows**, and none needs administrator rights. A portable Glint has them only while it runs ([below](#a-portable-glint)).

-   **Use Glint as the main file explorer** is one switch for all of it: the menu entry, the default and Win+E below, [Glint in Open and Save dialogs](features.md), and *Keep running in the tray* with *Start with Windows*, so that Glint is there for them from sign-in on. Turned off, File Explorer and Windows' dialogs are back; Glint stays in the tray and on File Explorer's menu.
-   **Open in Glint from File Explorer** adds *Open in Glint* to the right-click menu of folders, drives, network shares and the empty space in a folder or on the desktop. On Windows 11 it's under **Show more options** (or Shift+right-click): Windows 11's shorter menu only lists apps that ship as packages.
-   **Open folders in Glint by default** makes that entry what a double-click runs. Double-clicking a folder in File Explorer or on the desktop opens it in Glint, and so does anything else that opens a folder the default way, such as `start C:\Projects` in a terminal. Apps that ask Windows to *explore* a folder instead (Chromium and Electron apps do, for their *Open folder*) get Glint too: the option takes the folders' `explore` verb, which is on no menu. Turning it on turns the menu entry on too (the bold entry at the top of a folder's menu is the default), and turning the menu entry off turns it off.
-   **Folders that programs open too** is for the programs that name the `open` verb when they show a folder, as WinRAR seems to do after extracting ([#182](https://github.com/shadijhade/glint/issues/182)). They get File Explorer even with the default above, because `open` is its verb. With this on, the folders have an `open` that runs Glint, which is on no menu either. It needs the default, and goes off with it. **Use Glint as the main file explorer** leaves it as it is.
-   **Win+E opens Glint** makes Win+E open This PC in Glint instead of File Explorer, through the key Windows reads for that shortcut. Newer builds of Windows 11 may not read it, and there it works while Glint is running ([below](#wine-on-newer-builds-of-windows-11)). It turns the menu entry on too, and turning the menu entry off turns it off.

**What stays with File Explorer.** Only plain file-system folders change. Drives keep opening in File Explorer when double-clicked (their menu has *Open in Glint*), and so do This PC (Win+E aside, when it opens Glint), Home, the Recycle Bin, Control Panel, libraries, Network, phones and special folders such as Fonts. File Explorer's own *Open* stays on every folder's menu, also while programs' `open` goes to Glint, `explorer.exe C:\Projects` still opens File Explorer, and the Open and Save dialogs of other apps still go into folders.

**Show in folder.** Apps that show a file in its folder (a browser's *Show in folder*, Obsidian's *Show in system explorer*, VS Code's *Reveal in File Explorer*, *Open file location*) mostly ask Windows for a window of the folder with the file selected (`SHOpenFolderAndSelectItems`). With folders opening in Glint by default, Windows opens the folder in Glint, then looks among File Explorer's windows for one showing it, to tell it the file. So for 5 seconds after Glint is handed a folder, a stand-in for it waits there, a hidden window Windows can tell the file to (`platform/shell_window.rs`), and the file is selected in the folder's tab as soon as Windows names it ([#13](https://github.com/shadijhade/glint/issues/13)). Windows knows a folder in your profile by two names, one under Documents, Downloads or the profile itself and one down from the drive, and looks for the one the app gave it, so the stand-in waits under both. A launch that hands its folder to the running Glint stays that long, or until a moment after it has passed the file on, without a window.

**Anything Glint can't open goes to File Explorer.** Before a window shows, Glint checks what it was given. This PC and the Recycle Bin (by their `::{CLSID}` or `shell:` names), the usual known folders (`shell:Downloads`, `shell:Desktop`, `shell:My Pictures`…) and `file:///` URLs open in Glint. Other `shell:` and `::{CLSID}` locations, other URLs, a missing path, a folder it may not list and a drive with no disc are handed to File Explorer's own *Open*, which shows them as it always did (a folder you may not open gets File Explorer's *You don't currently have permission* prompt). That *Open* never comes back to Glint, whatever opens in Glint: for a folder, Glint names the class whose `open` is File Explorer's (`Folder`), and not the folders' own (`Directory`).

## Win+E on newer builds of Windows 11

Since an update of late 2026, Windows 11 24H2 and later (builds 26100 and up) may start File Explorer for Win+E without reading the registry key, whichever file manager wrote it ([#62](https://github.com/shadijhade/glint/issues/62)). Microsoft turns this on PC by PC. On those builds a running Glint therefore takes Win+E itself, while the switch is on, with a low-level keyboard hook (`crates/glint-win/src/hotkey/taken.rs`). The hook looks only for E with a Windows key down, and passes every other key on.

Two cases stay with Windows, which then reads the key or opens File Explorer: Glint isn't running, and the window in front runs as administrator (Windows keeps its keys from programs with fewer rights). *Keep running in the tray* and *Start with Windows*, in **Settings → Quick search**, keep Glint there.

## A portable Glint

A [portable Glint](portable.md) can be gone tomorrow, with its folder or its stick, so it never leaves an entry behind that names it for good:

-   **It adds the entries when it starts and takes them out when it quits**, on the PCs where you turned them on. They are its own, named `Glint.portable-<digest of its folder>`, and stand beside an installed Glint's. On the menu it says *Open in Glint (portable)*.
-   **They are keys that Windows drops when you sign out** (volatile ones), in case Glint is ended before it can take them out.
-   **The folders' default names two verbs**, its own and then the one that was there before (`Glint.portable-…,Glint`). When the first isn't there any more, Windows takes the next, and File Explorer after the last. The next Glint that starts, of either kind, tidies up what is left of that name. An `explore` or `open` that an installed Glint or another app has stays theirs.
-   **Win+E has no entry.** A running portable Glint takes the keys itself on every version of Windows, as an installed one does on [newer builds](#wine-on-newer-builds-of-windows-11).

File Explorer sees the entries come and go by itself. Glint doesn't tell it that the associations changed, which would make it draw the desktop's icons again at every start.

## The command line

`Glint.exe [folder or file]…` opens each folder in a tab, the one that shows it already or a new one; a file opens its folder with the file selected. Relative paths are relative to the current folder. `this-pc:` opens This PC, and File Explorer's own switches are understood: `/select,<path>` opens the folder the item is in with the item selected, and `/e`, `/n` and `/root` are passed over. `--quick-search` brings up quick search (the taskbar button's Jump List starts Glint with it); anything else starting with `-` is ignored.

Glint runs once per user. Starting it again, from the Start menu or with folders, brings the open window to the front (restored if it was minimized) and opens those folders, leaving Settings: a folder that a tab shows already, in either pane or in a group, is shown there, and each of the others gets a new tab at the end of the active pane. A tab with a search or words in its search box stays as it is. A second launch hands over its folders and quits in about 80 ms. The restored tabs count at start too, since an update restarts the app with the folders it was first started with.

## What it changes

Everything is per user, under `HKEY_CURRENT_USER\Software\Classes`, where `<exe>` is the installed `Glint.exe` (for Scoop, `<scoop>\apps\glint\current\Glint.exe`):

| Key | Values |
| :--- | :--- |
| `Directory\shell\Glint` | `(Default)` = `Open in Glint`, `Icon` = `<exe>,0` |
| `Directory\shell\Glint\command` | `(Default)` = `"<exe>" "%V"` |
| `Directory\Background\shell\Glint` and its `command` | the same |
| `Drive\shell\Glint` and its `command` | the same |
| `Directory\shell\explore` and its `command`, while folders open in Glint by default | `ProgrammaticAccessOnly` = empty, and the `command`'s `(Default)` = `"<exe>" "%V"` |
| `Directory\shell\open` and its `command`, while the folders that programs open do too | the same |
| `CLSID\{52205fd8-5dfb-447d-801a-d0b52f2e83e1}\shell\opennewwindow\command` (Win+E) | `(Default)` = `"<exe>" "this-pc:"`, `DelegateExecute` = empty |

`%V` is the folder, the folder whose empty space was clicked, or the drive. Opening folders by default sets `Directory\shell` `(Default)` = `Glint`, and keeps what was there before in `Directory\shell\Glint`, `PreviousDefault` (with its type), or nothing if there was no value. Windows' own default for folders lives in `HKEY_LOCAL_MACHINE` and isn't touched, and neither are its `explore` and `open` (under `Folder\shell`, which folders fall back to once Glint's are gone). An `explore` or `open` another app put there is left as it is. Where a version from before this set the default, Glint adds `explore` when it next starts.

Turning the options off puts the previous default back (unless something else has changed it since), deletes `explore` and `open` where they run a Glint, deletes the three `Glint` keys, deletes `Directory\shell`, `Directory\Background\shell`, `Drive\shell` and the keys above them only if nothing else is in them, and tells File Explorer the associations changed. Turning Win+E off deletes its `CLSID` key when it runs a Glint; another app's (Files has the same option) is left as it is. The registry is then as it was before.

## Never a missing program

The entries run the exe where it is, so a copy that moved or was deleted would leave File Explorer unable to open folders. To prevent that:

-   **Only an installed copy can turn them on for good**: one the setup program installed, or one Scoop installed for your account. A Scoop copy's entries run it through the app's `current` link, which `scoop update` points at each new version, even if Glint was started from the version's own folder. In a copy that was only unpacked or a dev build the switches are greyed out, and so they are in an app Scoop installed for all users (`scoop install --global`, whose uninstall couldn't reach other accounts' entries), in an older version an update left in Scoop's folder, and with Scoop's `no_junction` setting, which has no `current` link.
-   **The uninstaller removes them** (`crates/glint/installer/hooks.nsh`, before uninstalling but not when updating), if they run the copy being uninstalled, and puts back what folders opened with. Win+E's key goes too, so Win+E opens File Explorer again.
-   **So does `scoop uninstall`.** The manifest's uninstaller script (`scripts/package-manifests.mjs`) runs for `scoop update` too, but only acts when Scoop's `$cmd` is `uninstall`. It removes the entries (and Win+E's key) that run that app's `current\Glint.exe` and puts back what folders opened with. If it can't, the uninstall stops there, so Glint stays where the entries run it.
-   **Every start checks them.** If they run an exe that's gone, the installed copy points them at itself, and any other copy removes them, except a portable one, which leaves them alone: the drive with that program may only be unplugged. Win+E counts when its command runs a `Glint.exe`.

Glint knows Scoop installed it when its folder is `<scoop>\apps\<app>\<version>` with Scoop's record of the install in it (`scoop-install.json`, or `install.json` before Scoop 0.6), the app's `current` link leads to that folder, and Scoop itself is in the same `<scoop>` folder (`apps\scoop\current`), which makes it a user's own Scoop rather than the one for all users.

## Where it is in the code

-   `crates/glint-explorer/src/platform/launch.rs`: sorting the command line out, handing what Glint can't open to File Explorer, and later launches (a named mutex decides which copy is first; a later copy sends its folders to the first one's hidden message window as `WM_COPYDATA`, which lets the window come to the front without pressing keys for it). Until 0.10 this was `src-tauri/src/launch.rs` and Tauri's single-instance plugin.
-   `crates/glint-core/src/verbs.rs`: the registry entries, their tests (on a scratch key, compared before and after), telling a Scoop copy apart, and the check at start. A test also runs the Scoop manifest's uninstaller script on the scratch key, as Scoop runs it.
-   `crates/glint-core/src/win_e.rs`: when a running Glint takes Win+E itself, following the registry entry.
-   `scripts/package-manifests.mjs`: the Scoop manifest, whose uninstaller script (`removeExplorerVerbs`) does what `GLINT_REMOVE_EXPLORER_VERBS` in `crates/glint/installer/hooks.nsh` does for the setup's copies.
-   `crates/glint-explorer/src/explorer/requested.rs`: `open_requested` puts the folders in tabs. `crates/glint-views/src/components/settings/integration.rs`: the master switch and the four File Explorer switches (`file_dialogs.rs` beside it has the Open and Save dialogs switch).

## Trying it without touching your Glint

A release build runs once per session, under one name that every release build shares, so it hands its folders to your installed Glint if that's running, and the entries it adds have the installed Glint's name. A debug build (`cargo run -p glint`) has an instance name of its own and starts next to an installed Glint, but it is not an installed copy, so the switches are greyed out in it and it cannot write the entries. Glint has no build-time identifier to change any more (until 0.10 a Tauri config overlay made a stand-in with its own name), so try changes to the entries and the uninstaller like this:

1.  Use a machine or a Windows account you can lose: the setup always installs to `%LOCALAPPDATA%\Glint` and uses the same registry keys, so a test setup would replace your own install. Build it with `npm run installer`.
2.  Install it with `/S /NS` (silent, no shortcuts).
3.  Turning the options on changes File Explorer for your account while they're on. Before you do, export `HKCU\Software\Classes\Directory` and `HKCU\Software\Classes\Drive` with `reg export`, and compare afterwards.
4.  Uninstall it with its `uninstall.exe /S`.

To try a Scoop copy the same way, make the manifest from that setup with `node scripts/package-manifests.mjs <version> <setup.exe> --out <scratch>`, point the `url` in `<scratch>/scoop/glint.json` at the local setup (`file:///C:/…/Glint_<version>_x64-setup.exe#/dl.7z`) and install it with `scoop install --no-update-scoop`. Scoop extracts the setup with 7-Zip and never runs it, so its hooks don't matter; the entries then run `<scoop>\apps\glint\current\Glint.exe`. `scoop uninstall glint` takes them out (compare the exports). Think twice before removing the 7-Zip Scoop may install first: its uninstaller deletes `HKEY_CURRENT_USER\Software\7-Zip`. Until 0.10 a stand-in with another name and identifier could be built beside the real Glint (`glint-shelltest`); the GPUI build has no such switch, which is why this needs a spare account.

Run these from an ordinary terminal. A packaged app that virtualizes the registry (some Microsoft Store apps do) keeps what the programs it starts write to `HKEY_CURRENT_USER` to itself, so File Explorer would never see the entries; start the installer from File Explorer instead.
