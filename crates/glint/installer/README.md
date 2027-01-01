# The GPUI Glint installer

An NSIS script for the GPUI build's `Glint.exe` (`crates/glint`). It is the installer the Tauri build had
(`src-tauri/installer` until 0.10, itself Tauri's NSIS template with Glint's pages) turned into a plain script, so
`makensis` is all that builds it: no Tauri bundler, no `tauri-cli`, no plugin beyond NSIS's own. It installs
over the Tauri build in place: same folder, same registry keys, same shortcuts, same switches.

## Build it

```
npm run installer                           # cargo build --release -p glint, gather, makensis
node scripts/gpui-installer.mjs --dry-run   # check what it packs and print the makensis command; builds nothing
```

The setup is written to `<target>/release/bundle/Glint-setup.exe` (`target/ui/release/bundle` with
`CARGO_TARGET_DIR=target/ui`, which is the default here). The script needs `makensis.exe` (NSIS 3): it looks
at `MAKENSIS`, the `PATH`, `%LOCALAPPDATA%\tauri\NSIS` (where Tauri's bundler keeps one) and
`Program Files\NSIS`. Options are listed at the top of the script: `--exe <Glint.exe>` packs a Glint.exe you
already have (a debug build, say) instead of building one; `--service <glint-index.exe>` and
`--service-sig <file>` say which instant search service to carry; `--out <file>` moves the output.

Running the script never installs, runs or signs anything. The setup is not run by it either.

## What it installs

Per user, with no administrator rights, into `%LOCALAPPDATA%\Glint` (or the folder an earlier install used). In a folder
that only an administrator can change, such as Program Files, it asks Windows for the approval and has an administrator put
these files there (`admin.nsh`). All the rest is still done as the user, and Glint starts as the user:

| File | Where it comes from |
| :--- | :--- |
| `Glint.exe` | `cargo build --release -p glint` |
| `rg.exe`, `fd.exe` | next to the built `Glint.exe` (`crates/glint/build.rs` puts them there from `crates/glint/binaries`), else `crates/glint/binaries` |
| `LICENSE.txt`, `THIRD_PARTY_LICENSES.md`, `THIRD_PARTY_CRATES.md` | the repository root |
| `glint-index.exe`, `glint-index.exe.sig`, `shadui-index.exe.sig` | the instant search service (`cargo build --release -p glint-index`) and its update signatures, for a service under its current names and for one still under its former names, **when found** |
| `uninstall.exe` | made by the installer |

Pages, as before: Welcome, the reinstall question (only when Glint is installed), the folder, the Extra tools
page (`tools.nsh`), then the install and a finish page with "Create desktop shortcut" and "Run Glint". The
look is `look.nsh` and `art/` (the pictures `scripts/installer-art.mjs` draws from `logo.svg`).

Switches (all as in the Tauri build, which is what the updater relies on): `/S` silent, `/P` passive (no pages,
closes itself), `/UPDATE` (install over the running version without asking, keep the shortcuts as they are),
`/NS` (no shortcuts), `/R` and `/ARGS <args>` (start Glint when a silent or passive install is done),
`/D=<folder>` (install folder), `/TOOLS=difftastic,jaq` and `/INSTANTSEARCH` (tools.nsh). One came later: `/UNPACK`
(`portable.nsh`) updates the portable copy in the folder above the one that `/D=` names, and changes nothing else on
the PC. With `/UNINSTALLER` beside it, which only the setup itself passes (`admin.nsh`), it writes `uninstall.exe` too. A
silent run asks nothing: in a folder that only an administrator can change it changes nothing and ends with the code 2,
unless it was started as administrator. The updater's
passive mode passes `/P /UPDATE /R /ARGS <the arguments Glint was started with>` (compatible with
`tauri-plugin-updater` 2.14's `updater_parameters` from pre-0.10 installs: `/P`, then `/UPDATE`, then, when it restarts
the app, `/R` and `/ARGS`, in that order); the app's `updater/installer.rs` builds and tests the same line, and `installer.nsi` reads each of the
flags with `GetOptions`, so it finds them wherever they are. `/S` is NSIS's own silent switch (winget's `Silent`; `/P` is
its `SilentWithProgress`). Nothing else has to agree.

## What it changes in the registry and the Start menu

All under the current user:

- `HKCU\Software\shado\Glint` (default value = the install folder; `Installer Language`).
- `HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\Glint`: `DisplayName`, `DisplayIcon`,
  `DisplayVersion`, `Publisher` (`shado`), `InstallLocation`, `UninstallString`, `NoModify`, `NoRepair`,
  `EstimatedSize`, `MainBinaryName` (`Glint.exe`).
- `Glint.lnk` in the Start menu's Programs (not when updating or with `/NS`), and on the desktop (silent and
  passive installs, or the finish page's check box), both with the app's user model id
  `com.shado.shadui-ripgrep`.
- The Extra tools page and `/INSTANTSEARCH` install what was picked after Glint is in place, with
  `Glint.exe tools install <id>` (and the service's own `install` verb, which asks Windows for approval).
- First install over an app still called `shadui-ripgrep` (before 0.3.1) removes that app's files, shortcuts
  and Uninstall entry, as `hooks.nsh` did.
- The uninstaller (not when updating) removes the files above, the shortcuts, Glint's "Open in Glint" entries
  in File Explorer (`HKCU\Software\Classes\Directory\shell\Glint` and the Background and Drive ones, and Win+E's
  `CLSID\{52205fd8-...}` key) where they run this copy, the `Run` value that starts Glint with Windows, and the
  instant search service. What Glint saved stays, unless the person clears "Keep my Glint data" on the first page. Then
  it also removes `%APPDATA%\com.shado.shadui-ripgrep`, `%LOCALAPPDATA%\com.shado.shadui-ripgrep` and the keys under
  `HKCU\Software\shado`, and `Glint.exe data-folder remove` deletes the data in a folder that the person chose for it
  and the passwords in Windows Credential Manager (`data_folder/uninstall.rs` in glint-core). A silent or passive
  uninstall (`/S`, `/P`) always keeps the data.
- In a folder that only an administrator can change, the uninstaller asks Windows for the approval before it changes
  anything, in a silent run too. An administrator's run of it, with `/ONLYFILES`, which only the uninstaller itself
  passes (`admin.nsh`), then deletes the files and the instant search service, and all the rest is still done as the
  user. When it isn't approved, everything stays as it was, Windows still lists Glint, and it ends with the code 2.

No file associations or deep links are registered at install time: the Tauri build registered none either.
File Explorer's entries and the default-folder-handler are written by the app from its settings
(`glint-core/src/verbs.rs`).

What is **not** done any more: no WebView2 step (the GPUI build draws everything itself), no
`nsis_tauri_utils` plugin (`GlintSemverCompare` uses NSIS's `VersionCompare`, and `Exec` starts Glint, which is
right because the installer runs as the user), no per-machine or "both" install mode, no license page (as
before), and no language chooser (English only, as before).

## Files

| File | What it is |
| :--- | :--- |
| `installer.nsi` | the script (Tauri's template without the handlebars, the WebView2 section or the plugin) |
| `hooks.nsh` | Glint's install and uninstall steps: the old-name migration, Explorer entries, the service, the tools |
| `look.nsh` | font, welcome and finish words, artwork picked for the screen's scaling |
| `portable.nsh` | `/UNPACK`, the update of a portable copy |
| `admin.nsh` | the files in a folder that only an administrator can change |
| `tools.nsh` | the Extra tools page (a test in `crates/glint-core/src/tools.rs` checks it against the tool list) |
| `logo.svg` | the logo `scripts/installer-art.mjs` draws the pictures from |
| `utils.nsh` | Tauri's helper macros (shortcuts, the "close it first" check) minus the plugin call |
| `strings.nsh` | the installer's English words |
| `art/` | 16 bitmaps: `header-` and `sidebar-` at 100% to 300% |

## Signing (a hook, not done here)

The script never signs. Set `GLINT_SIGN_COMMAND` to a command line with `%1` for a file's path (for example
`signtool sign /fd SHA256 /a "%1"`, or the release pipeline's Artifact Signing command): the script then runs
it on `Glint.exe`, `rg.exe`, `fd.exe` and the service before packing, on the uninstaller
(`!uninstfinalize`) and on the finished setup. The updater's signature (`Glint-setup.exe.sig`, `latest.json`)
and the service's (`glint-index.exe.sig`, `shadui-index.exe.sig`) are made by the release pipeline with the
maintainer's key (`scripts/release.mjs`, `scripts/sign-service.mjs`); signing the service after its signatures
were made invalidates them, so the script then leaves them out.

## What the release workflow does around it

The release workflow ([CONTRIBUTING.md](../../../CONTRIBUTING.md#releases)) builds Glint.exe and the service, signs the
service for the instant search self-update, and runs this script with both and that signature. Then
`scripts/release.mjs` signs the setup for the in-app updater and writes `latest.json`. Once the release is published,
the packages workflow writes the winget and Scoop manifests and packs the Store's package from the released setup
([crates/glint/msix](../msix/README.md)). The artwork comes from `npm run installer-art`.
