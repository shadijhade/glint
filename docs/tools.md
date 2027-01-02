# Tools

Glint gets much of its speed and reach from command-line tools, most of them from the Rust world. Three come with it. Most of the rest install when a feature first needs one: that feature shows an **Install** card, and **Settings → Tools** lists every tool by what it's for, with its version, what it does in Glint, where it came from, a progress bar while it installs, and **Install**, **Update** (or **Update all**) or **Remove**.

## Bundled

| Tool | In Glint |
| :--- | :--- |
| [ripgrep](https://github.com/BurntSushi/ripgrep) (`rg.exe`) | Searching inside files (the search box, on Enter) |
| [fd](https://github.com/sharkdp/fd) (`fd.exe`) | Finding files by name where instant search doesn't |
| [pdu](https://github.com/KSXGitHub/parallel-disk-usage) (built in) | Folder sizes and disk-usage maps where instant search doesn't |

ripgrep and fd are the official Windows x64 releases, unmodified, installed next to `Glint.exe`. pdu's engine (the parallel-disk-usage crate) is built into `Glint.exe`, which runs it in a copy of itself so a measurement no longer wanted stops at once. If one is missing (a security tool quarantined it, or `Glint.exe` was copied without it), Glint uses one installed on the PC instead, and **Install** puts it back from its official release, the very build Glint ships. The installer checks for them once it has copied them, and puts back one that's gone.

## Installed when a feature needs them

| Tool | In Glint | From (winget only when the release can't be downloaded) |
| :--- | :--- | :--- |
| [FFmpeg](https://ffmpeg.org/) | A video the preview can't play gets a copy that plays (with the PC's hardware encoder when it has one), and one whose sound Windows can't play is heard without a copy | its release, 9.0.2 (with ffprobe); else winget `Gyan.FFmpeg.Essentials` |
| [Difftastic](https://github.com/Wilfred/difftastic) | Compare two files, and a changed file's **Changes**: code compared by its structure | its release, 0.72.0; else winget `Wilfred.difftastic` |
| [jaq](https://github.com/01mf02/jaq) | jq filters over JSON, YAML and TOML in their preview | its GitHub release, v3.1.2 |
| [7-Zip](https://7-zip.org) | Disk images, installers and packages opened like folders: ISO, IMG, VHD(X), VMDK, DMG, WIM, ext4/APFS images, NSIS installers, DEB, RPM | its release's installer, 26.06, whose 7z payload Glint unpacks itself (nothing in it runs); a 7-Zip installed in Program Files is used too |
| [Deno](https://deno.com) | The code of [plugins](plugins.md), each in a process of its own that reaches nothing by itself. It comes with the first plugin that has some, and Glint uses no other copy of it | its GitHub release, 2.9.10 |
| [stet](https://github.com/AndyCappDev/stet) | EPS drawings, Illustrator's among them, in previews and thumbnails: a PostScript interpreter written in Rust, in a process of its own that has limits on its time and memory and reads no file but the drawing and the PC's fonts | its GitHub release, 0.13.0 |

**Or all at once, while installing Glint.** The installer's **Extra tools** page lists them with instant search, grouped by what they're for, each with what it is and what Glint uses it for. The ones you tick install once Glint is in place, the same way as below: Glint installs them (`Glint.exe tools install <id>`), with how each is going on the installer's status line, and the last page says if one didn't. One that's on the PC already is greyed out and left as it is. A silent install picks them with `/TOOLS=difftastic,jaq` (the ids in [`tools.rs`](../crates/glint-core/src/tools.rs)), and turns on instant search with `/INSTANTSEARCH`.

## Where they go

Every tool installs on every PC, with winget or without it: each has its own release pinned, and that comes first.

-   **From its own release** (since 0.13, first for every tool): downloaded over HTTPS from the URL pinned in [`crates/glint-core/src/tools.rs`](../crates/glint-core/src/tools.rs), through the PC's proxy if it has one (a download that can't connect, or breaks off, is tried again over IPv4 alone, which gets through on networks whose IPv6 is broken), checked against the SHA-256 pinned beside it (a download that doesn't match is thrown away), and only the program (and anything it needs beside it) taken out, into `%LOCALAPPDATA%\com.shado.shadui-ripgrep\tools\<tool>\` (a [portable Glint](portable.md)'s are in its own `data\tools\`, and they go along when you [move the data folder](data-folder.md)), for your account alone, with no administrator prompt. Beside it Glint writes `glint-version.txt`, the version it put there, so the version is known without running the program. **Update** in Settings → Tools appears only for a copy Glint downloaded whose version is known and older than the one pinned now; it replaces the copy in place, even while it runs (its files are moved aside, a running program's file can be renamed, and swept at the next start). `cargo test --lib -- --ignored pinned_releases` downloads and unpacks every pinned release, to check new pins.
-   **With winget**, only when the release can't be downloaded (a network that blocks GitHub), never over a copy Glint downloaded and never by a portable Glint: `winget install --id <id> --exact --source winget --scope user`, silently, with its progress in the card and a **Stop**. Until 0.13 winget came first, which made most of the trouble people wrote about: slow source updates, a prompt now and then, a newer version than Glint knew, and an Update button that never went away when the copy Glint downloaded earlier stood in front of winget's.
-   **Already on the PC**: Glint uses a copy it finds on `PATH`, in winget's links and packages, Scoop's shims, Cargo's `bin` or Chocolatey's `bin`, and installs nothing. An FFmpeg counts with its `ffprobe.exe` only: without that, **Settings → Tools** says so and offers **Install**.

Glint builds each tool's arguments itself, from typed options (the UI never passes flags through), runs it without a shell or a window, reads its JSON where it has one, and stops it with **Stop** or when the tab moves on to something else.

## Removing them

-   **Downloaded by Glint**: **Remove** in Settings → Tools deletes its folder.
-   **Installed with winget**: Glint leaves those alone, since you may use them outside Glint too. Remove one with `winget uninstall --id <id>`, or in **Settings → Apps → Installed apps**.
-   **Everything Glint keeps**: its uninstaller without *Keep my Glint data* deletes all that Glint saved, with the tools it downloaded, also in a [data folder of your choice](data-folder.md).
