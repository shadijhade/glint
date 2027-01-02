# Contributing

Thanks for helping make Glint faster and better! Bug reports, ideas, docs fixes and code are all welcome.

## Before you start

-   **Bugs:** open an issue with the bug template. The app version is in **Settings → About**.
-   **Features:** open an issue first for anything bigger than a small fix, so we can agree on the approach before you spend time on it.
-   **Questions and loose ideas:** use [Discussions](https://github.com/shadijhade/glint/discussions).
-   **Translations:** each language is a gettext file in `locales/`; [docs/translating.md](docs/translating.md) says how to translate one and see it in Glint without building it.
-   **Good first issues** are labelled [`good first issue`](https://github.com/shadijhade/glint/labels/good%20first%20issue). Things to try on a drive or with a program we don't have are labelled [`help wanted`](https://github.com/shadijhade/glint/labels/help%20wanted).

## Set up

You need Windows 10 or 11 and [Rust](https://www.rust-lang.org/tools/install) (stable, MSVC toolchain, with the Visual Studio C++ build tools; minimum supported version is `rust-version` in `Cargo.toml`, currently 1.95). [Node.js](https://nodejs.org/) 22 or newer is needed for `scripts/fetch-tools.mjs`, which downloads the bundled `rg` and `fd` (run it once after cloning), and for the release scripts in `scripts/` (they use Node's own modules, so there is no `npm install`), and [NSIS](https://nsis.sourceforge.io/) 3 only to pack an installer.

```bash
git clone https://github.com/shadijhade/glint.git
cd glint
node scripts/fetch-tools.mjs
cargo run -p glint
```

The first build compiles GPUI and all the other dependencies and takes several minutes; later ones take seconds. Every build goes to `target\ui` (set in `.cargo/config.toml`). Until 0.10 Glint's interface was a web page (Tauri, React); it is now Rust all the way down, on [GPUI](https://www.gpui.rs/) with a patched copy in `vendor/` ([docs/gpui/VENDOR.md](docs/gpui/VENDOR.md)).

## Where things are

Twenty-eight crates make a workspace (`Cargo.toml`): `crates/glint` is `Glint.exe` (a thin `main.rs`, its resources, the bundled tools and the installer), `crates/glint-ui` is the top of the window (start-up, the workspace that places the views, About and the updater), `crates/glint-views` is the views on screen (panes, lists, previews, Settings, dialogs and notices), `crates/glint-explorer` is the model under them (tabs, listings, settings, saved state, and the window's calls into Windows), `crates/glint-kit` is the layer under all three (controls, theme, pictures, text and keys), `crates/glint-core` is the engine (files, search, archives, media… with no window), `crates/glint-model` is the logic that needs neither the window nor the engine (sorting, formatting, paths, settings, text), `crates/glint-query` is the search syntax that the window and the service both read, `crates/glint-num` is the number conversions that `From` can't make, which the other crates share, `crates/glint-win` is Glint's calls into Windows behind safe types, `crates/glint-index` is the instant search service, and `crates/glint-plugin` is what the [plugins](docs/plugins.md) that are programs of their own share: `crates/glint-studio`, the Theme Studio, and a crate each in `crates/plugins`, Data Peek, Font Desk, Git, Mail Desk, Media Desk, Media Info, Models, PDF Desk, Photo Facts, Picture Workshop, Programs, Projects, Servers & Buckets, Tidy and Twins. How the interface is built, and the rules its views keep to, are in [docs/architecture/ui.md](docs/architecture/ui.md), and `crates/glint-ui/src/lib.rs` says in what order to read the crate.

| Path | What it is |
| :--- | :--- |
| `crates/glint-ui/src/workspace/`, `crates/glint-ui/src/startup.rs`, `crates/glint-explorer/src/state.rs`, `crates/glint-explorer/src/persistence/` | The main window and what it holds; start-up, where the services meet; shared state; settings and the session saved to disk |
| `crates/glint-explorer/src/explorer/` | The Files mode's state and actions: tabs and panes (`tabs.rs`, `tab.rs`), navigation (`nav.rs`), selection (`select.rs`), search (`find.rs`), file operations and their undo (`ops.rs`, `undo.rs`, `clipboard.rs`, `rename.rs`), archives and the Recycle Bin as places (`archive.rs`, `recycle.rs`), comparing panes (`compare.rs`) |
| `crates/glint-views/src/components/file_list/`, `crates/glint-views/src/components/file_grid/`, `crates/glint-views/src/components/columns_view/` | The list (details), the grid of tiles and thumbnails, and Miller columns |
| `crates/glint-views/src/components/` (`tab_strip`, `sidebar`, `address_bar`, `command_bar`, `status_bar`, `pane_bars`, `compare_bar`, `palette`, `menus`, `copy_queue`, `this_pc`, `frequent_folders`, `gallery_months`, `readme`) | The chrome around the files: tabs, the sidebar and its folder tree, the address bar, the command bar, the status bar, the compare bar, `Ctrl+K`, context menus, the copy queue, This PC, and a folder's README card |
| `crates/glint-views/src/components/disk_usage/`, `crates/glint-model/src/usage.rs` | Disk-usage maps: the squarified treemap layout, painting, colors by type, age or growth |
| `crates/glint-explorer/src/explorer/inside.rs`, `crates/glint-model/src/text.rs` | Searching inside files as part of the one search (ripgrep, documents): the files found and their matching lines |
| `crates/glint-views/src/components/preview/`, `crates/glint-model/src/hex.rs`, `crates/glint-model/src/json_tree.rs`, `crates/glint-model/src/markdown.rs`, `crates/glint-model/src/file_types.rs` | The preview pane and Quick Look: pictures, the Media Foundation player, PDF pages, Markdown, JSON trees, tables and workbooks, and hex, with Windows' own preview handlers for the rest; and what kind of file is what |
| `crates/glint-model/src/find.rs`, `crates/glint-model/src/lines.rs`, `crates/glint-model/src/delimited.rs`, `crates/glint-model/src/page_text.rs`, `crates/glint-model/src/front_matter.rs` | What the previews work out without a window: the matches of a search, a text's lines and their endings, the fields of delimited text, the reading order of a page's words, and the properties a Markdown document begins with |
| `crates/glint-views/src/components/settings/` | Settings, one file per page |
| `crates/glint-views/src/dialogs/` | The dialogs: Clean up, X-Ray, Compare two files, Remote… (`timeline.rs` is the exemplar) |
| `crates/glint-explorer/src/core_bridge.rs`, `crates/glint-kit/src/actions.rs`, `crates/glint-kit/src/kit.rs`, `crates/glint-kit/src/theme.rs`, `crates/glint-kit/src/i18n.rs` | How a view calls the engine without waiting; commands and their keys; the controls every view uses (the only place gpui-component is touched); colors and sizes as tokens; every string (`t!`), right to left |
| `locales/`, `crates/glint-model/src/i18n.rs`, `crates/glint-model/src/po.rs`, `crates/glint-model/build.rs`, `scripts/i18n.mjs` | The interface's languages: the gettext catalogs, compiling them into Glint, picking Windows' language, and finding every text for the translators ([docs/translating.md](docs/translating.md)) |
| `crates/glint-explorer/src/platform/` | Windows-only code behind the window: one copy at a time and later launches (`launch.rs`), the tray, the window's place, drag and drop, file pickers, Windows' preview handlers (`preview_host.rs`), touchpad haptics |
| `crates/glint-ui/src/updater.rs`, `crates/glint-ui/src/updater/` | Finding and installing updates (latest.json, the signed installer); the flow is in [docs/architecture/updates.md](docs/architecture/updates.md) |
| `crates/glint-model/src/store.rs`, `crates/glint-model/src/paths.rs`, `crates/glint-model/src/entries/`, `crates/glint-model/src/collate.rs`, `crates/glint-model/src/format.rs`, `crates/glint-model/src/rank.rs`, `crates/glint-model/src/plain.rs`, `crates/glint-model/src/grid.rs` | Pure logic: settings and saved things, paths and places (`shell:RecycleBinFolder`), listings, natural sort, how sizes and times read, ranking folders by how often and recently they're opened, plain words in the search box read as filters, the grid's tile sizes |
| `crates/glint-core/src/fsx.rs` | Folder listing (Win32 `FindFirstFileExW`), with cloud files' (OneDrive's) states |
| `crates/glint-core/src/device.rs`, `crates/glint-core/src/device/`, `crates/glint-win/src/shell/device.rs` | Phones, cameras and players, which have no drive letter: listing them through the shell under paths of Glint's own (`shell:Devices\Pixel 8`), copies of their files to preview and to open, and copying to and from them, one transfer at a time |
| `crates/glint-core/src/shell/progress.rs`, `crates/glint-views/src/components/operations/`, `crates/glint-win/src/shell/copy_engine/report.rs` | Glint's window for the copies, moves and deletes that Windows' copy engine does: what the engine tells in the place of its own progress window, held to pause and answered no to cancel, and the cards that show it |
| `crates/glint-core/src/operation_window.rs`, `crates/glint-core/src/operation_window/`, `crates/glint-win/src/operation_window.rs`, `crates/glint-win/src/operation_window/`, `crates/glint-win/src/delete_question.rs`, `crates/glint-views/src/components/operations/asked.rs`, `crates/glint-views/src/components/operations/question/` | The same for other programs, whose windows of Windows' are hidden while Glint's shows what they say and presses their buttons: a thread for each such window, the questions about taken names and files in use in the operation's card, Glint's window over the question before a delete, and the process that gives the windows back when Glint ends |
| `crates/glint-core/src/properties.rs`, `crates/glint-views/src/components/properties/`, `crates/glint-win/src/files/listing.rs`, `crates/glint-win/src/security/rights.rs` | Glint's own Properties window: what a folder holds, what Windows tells of a kind of file, who may do what with it, and the boxes that change it |
| `crates/glint-core/src/queue.rs`, `crates/glint-views/src/components/copy_queue/` | The copy queue: one job at a time with CopyFileEx, paused in its progress routine, names taken asked about, each copy read back past the cache and compared (BLAKE3), moves that rename or copy and then delete |
| `crates/glint-views/src/components/mosaic/`, `crates/glint-model/src/mosaic.rs` | Tiling several folders inside one tab and pinned folder groups |
| `crates/glint-views/src/components/theme_gallery/`, `crates/glint-views/src/components/style/`, `crates/glint-views/src/components/miniature/`, `crates/glint-core/src/themes.rs`, `crates/glint-model/src/style/` | Whole-window themes, the theme gallery, style controls, miniature window previews, and fetching community themes ([docs/themes.md](docs/themes.md)) |
| `crates/glint-studio/`, `crates/glint-views/src/plugins/page/surface/`, `crates/glint-model/src/style/craft/` | The Theme Studio: its program, and what Glint draws on its pages that a look is made with by hand ([docs/themes.md](docs/themes.md#the-theme-studio)) |
| `crates/glint-plugin/`, `crates/plugins/` | The plugins by Glint's own makers that are programs: what all of them share, and a crate for each ([docs/plugins.md](docs/plugins.md#how-plugins-run)) |
| `crates/glint-core/src/file_dialog.rs`, `crates/glint-explorer/src/platform/file_dialog.rs`, `crates/glint-views/src/components/settings/file_dialogs.rs` | Standing in for other programs' Open, Save As and Browse For Folder dialogs |
| `crates/glint-core/src/gallery.rs` | Gallery, a place listed like a folder: the photos and videos below its folders (from the index, else walked), dated by when each was taken, kept in `gallery-meta.bin` |
| `crates/glint-core/src/recent.rs`, `crates/glint-core/src/recent/own.rs` | Recent, a place listed like a folder: Glint's own list of the files used lately (`recent.jsonl`) and Windows' Recent Items, each file once at its own path |
| `crates/glint-core/src/newmenu.rs` | Windows' New menu: the kinds of file the PC's apps registered (`ShellNew`), made from their templates, bytes or commands |
| `crates/glint-core/src/archive/` | Archives opened like folders (zip, 7z, RAR, cabinets, installer packages, tar, compressed files): reading their list of entries, the folder tree, extracting on demand and into staging folders, safety limits ([docs/archives.md](docs/archives.md)) |
| `crates/glint-core/src/find.rs`, `crates/glint-core/src/sizes.rs`, `crates/glint-core/src/usage.rs` | fd name search, folder sizes and disk-usage maps with pdu's engine in a worker copy of Glint (or the index when it's on) |
| `crates/glint-core/src/shell/` | Copy, move, delete, rename (`IFileOperation`, and what Glint does itself, faster: `copy_small.rs`, `move_by_rename.rs`, `../recycle/by_rename.rs`), clipboard, drag and drop (with its drag picture), Properties, and Windows' own Share, Eject and Mount, turning pictures and the desktop background, OneDrive's keep and free up |
| `crates/glint-explorer/src/platform/window_state.rs` | The window's place, kept and put back; the taskbar button's Jump List (tasks, pinned and most-used folders), its progress bar, and Back, Forward and Up under its preview |
| `crates/glint-core/src/recycle.rs` | The Recycle Bin as a place: its items from the shell and their `$I` records, and emptying it ([docs/recycle-bin.md](docs/recycle-bin.md)) |
| `crates/glint-core/src/compare.rs`, `crates/glint-views/src/components/compare_bar/` | Compare panes down through subfolders and by contents, and what Sync copies |
| `crates/glint-core/src/filediff.rs`, `crates/glint-views/src/dialogs/compare_files/` | Compare two files: text side by side (Difftastic's structural diff, or line by line), pictures, and bytes |
| `crates/glint-core/src/jq.rs`, `crates/glint-core/src/sheet.rs`, `crates/glint-core/src/data_lens.rs`, `crates/glint-core/src/media.rs` | Glint's own previews' engines: JSON, YAML and TOML as a tree with jq filters (jaq, in a process of its own), Excel and OpenDocument tables (and a sheet saved as CSV, `sheet/csv.rs`), CSV, TSV and JSON lines, and photo, video and music details |
| `crates/glint-core/src/doctext.rs`, `crates/glint-core/src/ocr.rs` | The search inside files: documents (PDF, Office, OpenDocument, EPUB, read in worker processes) and text in pictures (Windows' OCR) |
| `crates/glint-core/src/cleanup.rs`, `crates/glint-core/src/batch_rename.rs` | Clean up and batch rename |
| `crates/glint-core/src/media_tools.rs`, `crates/glint-core/src/media_tools/` | A copy that plays of a video the preview can't play, and the sound of one that Windows has no decoder for (FFmpeg) |
| `crates/glint-core/src/postscript.rs`, `crates/glint-views/src/components/preview/picture/stet.rs` | EPS drawings: the small picture saved in one, and the drawing itself by stet, in a process of its own with limits; the offer to install it |
| `crates/glint-core/src/avif.rs` | AVIF pictures, read here (heifer) before Windows' codecs are asked, and which of their thumbnails are left to Windows |
| `crates/glint-core/src/xray.rs`, `crates/glint-core/src/sign.rs`, `crates/glint-core/src/locks.rs`, `crates/glint-core/src/timeline.rs` | The File X-Ray's checksums and the download mark, a program's signature, the programs holding a file open (Restart Manager) and recent changes |
| `crates/glint-core/src/remote/` | Windows shares (SMB) as connections, their passwords in Credential Manager ([docs/remote.md](docs/remote.md)) |
| `crates/glint-views/src/components/quick_search/`, `crates/glint-explorer/src/platform/tray.rs` | Quick search from anywhere: the shortcut, its window, the tray and starting with Windows |
| `crates/glint-core/src/thumbs.rs` | Thumbnails from Windows' thumbnail cache (`IShellItemImageFactory`, `IThumbnailCache`) on worker threads, in a queue per tab |
| `crates/glint-core/src/watch.rs` | Live folders: notify watches the folders on screen |
| `crates/glint-core/src/verbs.rs`, `crates/glint-core/src/access.rs`, `crates/glint-explorer/src/platform/launch.rs` | Folders from the command line and later launches (one copy runs at a time), File Explorer's *Open in Glint* entries and Win+E ([docs/explorer-integration.md](docs/explorer-integration.md)), and Get access for folders Windows keeps you out of |
| `crates/glint-core/src/shellmenu.rs`, `crates/glint-core/src/shellmenu/side.rs`, `crates/glint-win/src/menu.rs` | Windows' own context menu (Show more options): the shell's `IContextMenu`, with the messages its submenus need while it's open, alone or on a thread of its own beside Glint's menu |
| `crates/glint-model/src/custom.rs`, `crates/glint-core/src/shell/imp/command.rs`, `crates/glint-views/src/components/settings/custom_menu.rs` | The commands a person adds to the right-click menus: what one can be and how its line is read, starting it, and its boxes in Settings |
| `crates/glint-model/src/plugins/`, `crates/glint-core/src/plugins/`, `crates/glint-core/plugin-sdk/`, `crates/glint-views/src/plugins/`, `crates/glint-views/src/dialogs/plugin/` | Plugins ([docs/plugins.md](docs/plugins.md)): what a `plugin.json` and a page can be, running a plugin's code and giving it what its rights allow, the module `glint` that it imports, drawing its pages, and the marketplace. The plugins themselves are in [glint-plugins](https://github.com/shadijhade/glint-plugins) |
| `crates/glint-kit/src/theme.rs`, `crates/glint-model/src/color.rs` | Windows 11's Mica and the accent color; colors as the theme's tokens |
| `crates/glint-core/src/openers.rs` | Open in… (the editors and terminals found) |
| `crates/glint-core/src/portable.rs`, `crates/glint-core/src/portable/choices.rs`, `scripts/portable.mjs` | The portable Glint, which keeps everything in its own folder ([docs/portable.md](docs/portable.md)); what it does to one PC and not to others; its zip, made from the setup |
| `crates/glint-core/src/data_folder.rs`, `crates/glint-ui/src/data_folder.rs`, `crates/glint-explorer/src/platform/restart.rs` | The folder with Glint's data ([docs/data-folder.md](docs/data-folder.md)): where it is, moving it, its row and dialog in Settings, and Glint starting again by itself |
| `crates/glint-index/`, `crates/glint-core/src/index.rs` | The opt-in instant-search service (NTFS MFT + USN journal): names, folder sizes, maps, what grew and what moved ([docs/instant-search.md](docs/instant-search.md)); turning it on and off from the app |
| `crates/glint/binaries/` | `pinned.json`: the versions and SHA-256 digests of the bundled `rg` and `fd`. `node scripts/fetch-tools.mjs` downloads the programs here; they are not in git |
| `crates/glint/installer/` | The NSIS installer: its pages, hooks, look and artwork, and the **Extra tools** page ([crates/glint/installer/README.md](crates/glint/installer/README.md)) |
| `crates/glint/msix/` | The Microsoft Store package and the app's page in the Store ([crates/glint/msix/README.md](crates/glint/msix/README.md)) |
| `crates/glint-core/src/tools.rs`, `crates/glint-core/src/proc.rs`, `crates/glint-views/src/components/settings/tools.rs` | Every program Glint drives: the bundled ones, and optional ones installed on demand from their GitHub release (pinned by SHA-256) or winget as fallback ([docs/tools.md](docs/tools.md)); finding and running them, a lane per tab; Settings → Tools, and the install card a feature shows when its tool is missing |
| `vendor/` | The patched GPUI crates ([docs/gpui/VENDOR.md](docs/gpui/VENDOR.md)) |
| `tests/e2e/` | End-to-end checks that drive the real debug `Glint.exe` with clicks and keys ([tests/e2e/README.md](tests/e2e/README.md)) |
| `.github/workflows/`, `scripts/` | CI and [releases](#releases), and what they run: the installer, the update's signatures, the Microsoft Store package and the winget and Scoop manifests. Also `npm run notes` (a release's notes, by git-cliff from `cliff.toml`) and `npm run licenses` (`THIRD_PARTY_CRATES.md`, by cargo-about) |
| `site/` | The website, [glint.rafd.tech](https://glint.rafd.tech/): an Astro project of its own (GSAP, a WebGL field), published as a Cloudflare Worker ([site/README.md](site/README.md)) |

## Principles

-   **Speed is the feature.** Measure before and after, and keep the timings the status bar shows honest.
-   **Wrap the best tools.** Fast Rust CLIs run as sidecars, and their arguments are always built in Rust from typed options, never passed through from the UI.
-   **Behave like Windows.** File operations go through the shell, or do only what it would do without asking, so Recycle Bin, conflicts and permissions work the way people expect.
-   **Nothing elevated by default.** Anything that needs administrator rights is opt-in and documented.

## Code style

-   **Formatting and lints.** `cargo fmt --all` formats everything (`rustfmt.toml` at the root sets the width, 120). Clippy runs with `clippy::pedantic` and `-D warnings`; `unwrap_used`, `string_slice`, `unsafe_op_in_unsafe_fn`, `undocumented_unsafe_blocks`, and `missing_safety_doc` are denied, and `std::env::args` is disallowed (`clippy.toml`: use `args_os`). Where a lint is wrong for a case, say so with `#[expect(clippy::…, reason = "…")]`, not `#[allow]`: the reason stays next to the code, and clippy says when the lint no longer fires there.
-   **Never panic on input.** No `unwrap()`, `expect()`, indexing that can go out of bounds, or `as` cast that can truncate, on anything that comes from outside: what a person typed, file names, file contents, settings files, the index service. Return `Option` or `Result`, or clamp. `expect("…")` is for an invariant that is local and obvious, with a message saying why it holds; clippy refuses `unwrap()` everywhere but in tests.
-   **`unsafe` is for Win32 calls.** Every `unsafe` block gets a `// SAFETY:` note that says why it is sound: what it relies on (the buffer is as long as the call is told, the handle is still open, the callback only runs during the call), not what the code does. Every `unsafe fn` gets a `# Safety` section saying what its caller owes it. Clippy refuses either without one.
-   **Where code goes.** `glint-model` is logic: no GPUI, no window, and no I/O beyond reading what it's given and the user's locale (`collate` and `format`, through glint-win), so it builds and tests fast. `glint-core` is the engine and has no window. The window is four crates, and each names only those below it: `glint-kit` (controls, theme, text and keys), `glint-explorer` (the window's model and its calls into Windows), `glint-views` (the views) and `glint-ui` (start-up, the workspace, About and the updater). `glint-query` parses search text and has no Windows code and no I/O. `glint-num` holds the number conversions that `From` can't make and depends on no other Glint crate. `glint-win` wraps calls into Windows in safe types and, of Glint's crates, depends only on `glint-num`. The service in `glint-index` runs as LocalSystem and keeps few dependencies.
-   **Comments** are plain sentences about what something is for and why, written for a newcomer. They don't restate the code. A public item gets a `///` line, and anything surprising (a Windows quirk, "Explorer sorts this way, so we do too") keeps its note.
-   **Tests** live in `#[cfg(test)] mod tests` at the bottom of the file (or a `tests.rs` beside a big module), in plain `#[test]` functions named for what they check.
-   **No `todo!()`, `unimplemented!()` or placeholder logic** in what you send.

## The interface

[docs/architecture/ui.md](docs/architecture/ui.md) is the full guide: the window's parts, depth, states, motion, and what the menus and the marks keep to. The rules that matter most:

-   **Use the kit.** Views build from `crate::kit` and never import `gpui_component`; colors and sizes come from `crate::theme`, never literals.
-   **Every string goes through `t!`**, with English as the key ([docs/translating.md](docs/translating.md)).
-   **Accessibility is required.** Every control has a role and a name, and everything works from the keyboard.
-   **Right to left works.** Use the kit's start/end helpers, never left and right, and try a new view with `GLINT_LANGUAGE=ar` and an Arabic file name.
-   **The UI thread never waits.** Disk, the index service, processes and hashing run on background tasks, and a modal Win32 loop never runs inside a GPUI callback (`core_bridge::post_to_ui`).
-   **File operations go through the explorer** (`crates/glint-explorer/src/explorer/`), which offers Undo and words the result, never straight to `glint-core` from a view.

## Testing

-   **Logic** in `glint-model` and `glint-core` is tested with plain unit tests.
-   **Views** are tested headless on GPUI's test platform: `testing::init(cx)`, `testing::open_window(cx, …)`, `let _guard = testing::lock();` in every test that renders (language and direction are process-wide), and `window.render_frame(cx)` before querying. A model takes its data from a `Source` the test replaces, so no test touches the real engine ([docs/architecture/ui.md](docs/architecture/ui.md#building-a-view)).
-   **The index's parsers** (file records, the change journal, snapshots: whatever the service reads that it did not write) each have a fuzz target, and an input that once broke one is kept as a test: [docs/fuzzing.md](docs/fuzzing.md).
-   **The real app** is driven by `tests\e2e\run.ps1` with real clicks and keys ([tests/e2e/README.md](tests/e2e/README.md)).
-   **A change made for speed is measured** before and after, in the real app where it can be (`GLINT_FRAME_LOG=1`, `GLINT_BENCH_START`, `npm run bench`), and the numbers go in its commit.

## Checks

Run these before you commit or open a pull request:

```bash
cargo fmt --all -- --check
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo clippy --workspace -- -D warnings   # the code as it ships, without the tests' test-support features
cargo rustc -p glint-index --lib --profile check -- --cfg fuzzing -D warnings   # the index as the fuzz targets build it
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --document-private-items   # the docs, as CI builds them
cargo deny check                           # if Cargo.toml or Cargo.lock changed
node scripts/licenses.mjs --check          # if Cargo.toml or Cargo.lock changed
npm run check-imports                      # after cargo build --release -p glint -p glint-index, if Win32 imports or bundled tools changed
npm run test:signing                       # if you touched scripts/lib/minisign.mjs
npm run test:store                         # if you touched scripts/store.mjs or scripts/lib/store-submission.mjs
npm run test:i18n                          # if you touched scripts/i18n.mjs or scripts/lib/i18n.mjs
npm run test:bench                         # if you touched scripts/lib/bench-report.mjs
npm run test:plugins                       # if you touched crates/glint-core/plugin-sdk/, the module of plugins
# With GLINT_PLUGIN_ENGINE set to deno.exe, when touching plugin runtime code (also run in CI):
cargo test -p glint-core --lib --locked -- --ignored plugins::check plugins::make plugins::running::tests::deno
node scripts/i18n.mjs status               # if you touched locales/: the translations Glint can't use
powershell -STA -File tests\e2e\run.ps1    # the real app, driven by real clicks: leave the mouse and keyboard alone while it runs
```

Try UI changes in the app with `cargo run -p glint`, and add a screenshot or GIF to the pull request. Release builds run once per app identifier and hand their folders to a Glint that's already running, so try a release build under its own name and identifier ([how](docs/explorer-integration.md#trying-it-without-touching-your-glint)).

## Commits

The release notes are drafted from commit subjects, so word them for the people who use Glint: `feat(archives): …` for something new, `perf(search): …` for something faster, `fix(sidebar): …` for a bug. `cliff.toml` lists the areas. Every other kind (`refactor`, `docs`, `test`, `build`, `ci`, `chore`) stays out of the notes. The message below the subject says why, what you measured and what you couldn't try.

There is no changelog file. What each version changed is on its [release page](https://github.com/shadijhade/glint/releases), what's planned is in the [issues](https://github.com/shadijhade/glint/issues), and how something works is in `docs/` or beside the code.

## Adding or updating a crate

Prefer crates that are light and pure Rust, and say what one adds to `Glint.exe`'s size. After changing crates, run `npm run licenses` and commit `THIRD_PARTY_CRATES.md` with them, and run `cargo deny check` (both tools: `cargo install --locked cargo-deny cargo-about`). A crate under a license that `deny.toml` doesn't list needs an issue first. So does a new crate in the workspace itself.

## Updating a bundled tool

In `crates/glint/binaries/pinned.json`, set the tool's `version`, the `url` of the `x86_64-pc-windows-msvc` archive in its official GitHub release, `archiveSha256` (the digest GitHub shows for that asset) and `member` (the program's path inside the archive). Run `node scripts/fetch-tools.mjs --pin`: it downloads the archive, verifies it against `archiveSha256`, and writes the program's own digest to `sha256`. Then update the version in `README.md` and `THIRD_PARTY_LICENSES.md`, and run `npm run check-imports -- crates/glint/binaries/<tool>-x86_64-pc-windows-msvc.exe` to see whether the new build imports anything Windows 10 might not have ([why](#calling-a-windows-function)).

## Calling a Windows function

Windows refuses to start a program that imports a DLL or function it doesn't have, so `Glint.exe` imports only what Windows 10 1809 has in every edition, and the installer and MSIX scripts check it (`scripts/lib/windows-imports.mjs`). Before using a function from the `windows` crate, check its Microsoft Learn page's Minimum supported client. One from Windows 11 (or later than Windows 10 1809) is looked up at run time with `GetProcAddress`, as `crates/glint-win/src/files/ring.rs` does, and Media Foundation's functions go through `crates/glint-win/src/media.rs` (Windows' N editions have none). A new import that Windows 10 does have goes into `scripts/windows10-imports.json` with `npm run check-imports -- --update`.

## Releases

Releases are built and signed on GitHub, and only the maintainer makes them.

1.  On `master`, set the new version in `Cargo.toml` and run `cargo update --workspace`. Write what's new in `README.md` and `crates/glint/msix/listing.json`. Commit it as `Release vX.Y.Z` and push.
2.  Run the [Release](.github/workflows/release.yml) workflow. Once CI has passed on that commit, it leaves a draft release with the signed installer, the portable zip made from it ([docs/portable.md](docs/portable.md)) and notes drafted from the commits.
3.  Edit the notes, try the installer, and publish the draft. That creates the tag and offers the update to installed copies, and the [Packages](.github/workflows/packages.yml) workflow sends the release on to Scoop, winget and the Microsoft Store, each once its secret is set.

The workflow's **dry-run** option builds and signs everything without making a release. A published release's files can't be changed, and the updater never installs an older version, so a broken release is fixed by a newer one.

A plugin whose code is a program, as the Theme Studio's is ([docs/plugins.md](docs/plugins.md#how-plugins-run)), is built and signed on GitHub too, by the [Plugins](.github/workflows/plugins.yml) workflow: run it on `master` with the plugin and its new version, `theme-studio@2.0.1`. Then `node scripts/plugin-programs.mjs take <the run's number> <the folder with glint-plugins>` puts the program and its signature into the plugin's folder there, and a push to glint-plugins publishes it.

What installed copies rely on, and so every release has to keep, is in [docs/architecture/updates.md](docs/architecture/updates.md#what-every-release-carries).

## Licensing

By contributing, you agree that your contributions are licensed under the [MIT License](LICENSE).
