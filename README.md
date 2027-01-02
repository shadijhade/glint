<div align="center">

<img src="crates/glint/installer/logo.svg" width="112" alt="Glint logo">

# Glint

**The file explorer for Windows that doesn't make you wait.**

Folders open in milliseconds, every folder shows its size, and any file on any drive turns up as you type.<br>
A native Windows app written in Rust. Free, open source, and no account.

[![Latest release](https://img.shields.io/github/v/release/shadijhade/glint?label=release&color=ffb900)](https://github.com/shadijhade/glint/releases/latest)
[![CI](https://github.com/shadijhade/glint/actions/workflows/ci.yml/badge.svg)](https://github.com/shadijhade/glint/actions/workflows/ci.yml)
[![Downloads](https://img.shields.io/github/downloads/shadijhade/glint/total?color=e3008c)](https://github.com/shadijhade/glint/releases)
[![winget](https://img.shields.io/winget/v/shadijhade.Glint?label=winget&color=0078d4)](#install)
[![Windows 10 and 11](https://img.shields.io/badge/Windows-10%20%7C%2011-0078d4)](#install)
[![Rust and GPUI](https://img.shields.io/badge/Rust-GPUI-b7410e?logo=rust)](#how-it-works)
[![License: MIT](https://img.shields.io/badge/license-MIT-2ea44f)](LICENSE)

<a href="https://apps.microsoft.com/detail/9NQLRJ3HF1C9"><img src="https://get.microsoft.com/images/en-us%20dark.svg" width="200" alt="Get Glint from the Microsoft Store"></a>

**[Download the installer](https://github.com/shadijhade/glint/releases/latest/download/Glint-setup.exe)** · [Website](https://glint.rafd.tech/) · [What's new](#whats-new) · [Features](#features) · [Benchmarks](#benchmarks) · [Shortcuts](#keyboard-shortcuts) · [简体中文](README.zh-CN.md)

<picture><source media="(prefers-reduced-motion: reduce)" srcset="screenshots/demo-still.webp"><source type="image/avif" srcset="screenshots/demo.avif"><img src="screenshots/demo-still.webp" alt="A click through Glint 1.0: the wheel turns a list of photos into tiles that grow, an archive shows the size of every folder and then a map of them, a search finds files as it is typed, Quick Look shows a PDF, a spreadsheet, code, a picture and a video on Space, two more folders join the first in one tab, the window wears six of the 92 themes, and three of the 13 plugins turn a 3D model, arrange the pages of a PDF and edit a photo" width="100%"></picture>

</div>

## Why Glint

-   **Folders open in milliseconds.** System32's 5,133 items are on screen 9.4 ms after you press Enter, and a folder of 100,000 files in 53 ms (9 ms if the pointer rested on it first). Glint itself is up, with your folder in it, about a fifth of a second after you start it.
-   **Every folder shows its size.** File Explorer keeps folder sizes in Properties. Glint puts them in the list as the folder opens (all of `C:\Windows` in 0.4 ms from the index), and draws any folder as a map of what fills it, like WizTree.
-   **Any file on any drive, as you type.** Turn on instant search and a small service reads each NTFS drive's Master File Table once, the way Everything does, then follows every change: every `kernel32.dll` on three drives, among 3 million names, in 7.7 ms. Without it, fd streams results as it finds them.
-   **One search for names and contents.** ripgrep reads inside the files from the same box, and a file found by what it holds is a row like any other, with the lines that matched under it. PDFs, Office documents and the text in pictures too.
-   **Labels, tags and comments that stay with the file.** A colored label that says a status, tags, and a note on any file or folder, kept in the file itself, so they survive any program's renames, moves and copies. `label:`, `tag:` and `comment:` find them as you type, and XYplorer's come along.
-   **A preview for nearly every file.** `Space` shows it full size: code, Markdown, PDFs, spreadsheets, videos, and every file's bytes.
-   **More to do with files.** Rename hundreds of files at once (by pattern or by example), and take it all back with `Ctrl+Z`.
-   **Folders with a past.** **Time Machine** (`Ctrl+Shift+H`) lays a folder's history out from Windows' shadow copies and the drive's change journal, and restores from it.
-   **Tabs and two panes.** Each pane has its own tabs, and two folders compare and sync down through every subfolder.
-   **Still Windows.** Copies and moves that take a while or need an answer go through Windows' own file engine, with its *Replace or Skip* and UAC, and a window of Glint's own shows how far they are. Glint does the quick ones itself, several times faster. Deletes go to the Recycle Bin. The clipboard, drag and drop and Windows' own context menu work with File Explorer and every other app.

## Install

| Where | What you get |
| :--- | :--- |
| **[Microsoft Store](https://apps.microsoft.com/detail/9NQLRJ3HF1C9)** | Signed by Microsoft, so Windows installs it without a warning, even with Smart App Control on. The Store keeps it up to date. |
| **[Installer](https://github.com/shadijhade/glint/releases/latest/download/Glint-setup.exe)** | Installs for your account in a few seconds, without administrator rights, with ripgrep and fd inside, and updates itself. Its **Extra tools** page offers instant search and the free tools some features use ([which ones](docs/tools.md)). |
| **winget** | The installer's copy, or the Store's (commands below). |
| **[Scoop](https://scoop.sh/)** | Checked against its hash, no SmartScreen prompt; `scoop update glint` keeps it current. |
| **[Portable zip](https://github.com/shadijhade/glint/releases/latest/download/Glint-portable.zip)** | Unpack it into any folder and start `Glint.exe`: its settings and tools stay in that folder ([more](docs/portable.md)). |

```powershell
# winget: the installer's copy, which updates itself
winget install shadijhade.Glint
# winget: the Microsoft Store's copy
winget install 9NQLRJ3HF1C9 --source msstore
# Scoop
scoop bucket add shadijhade https://github.com/shadijhade/scoop-bucket
scoop install shadijhade/glint
```

Glint needs Windows 10 or 11, 64-bit, and nothing else: it draws its own window, so it doesn't need WebView2. The installer's copy updates itself: when a new version is out it says so, and **Install** (in that notice or in **Settings → About**) downloads it, checks its signature and restarts into it in a few seconds. The Store's copy can't change File Explorer's settings (Windows doesn't let Store apps), so *Open in Glint* on File Explorer's menu, *Open folders in Glint by default* and *Win+E opens Glint* need the installer's copy. The two keep their settings apart, and **Settings → About → Settings file** moves them across.

> [!NOTE]
> The installer isn't code-signed yet, so Windows may say *Windows protected your PC*: choose **More info**, then **Run anyway** ([why](SECURITY.md#code-signing-and-privacy-policy)). If your browser holds the download back, choose **Keep**. With Smart App Control on, Windows doesn't run it at all: get Glint from the Microsoft Store there.

**[Code signing policy](SECURITY.md#code-signing-and-privacy-policy):** Free code signing provided by [SignPath.io](https://about.signpath.io), certificate by [SignPath Foundation](https://signpath.org). Glint is applying for this; releases up to 1.3.2 aren't signed yet.

## What's new

**1.3.2** (January 2, 2027) brings the first of your wishes since 1.3: `Alt+S` collapses the sidebar to a strip of icons ([#210](https://github.com/shadijhade/glint/issues/210)), folders can stay shut under files that you drag ([#202](https://github.com/shadijhade/glint/issues/202)), the status bar shows just the dates and buttons that you want ([#208](https://github.com/shadijhade/glint/issues/208), [#209](https://github.com/shadijhade/glint/issues/209)), the box for renaming has room for long names ([#211](https://github.com/shadijhade/glint/issues/211)), and Glint speaks Ukrainian, translated by VoronUA1 ([#227](https://github.com/shadijhade/glint/pull/227)). Your browser stays in front when Glint's file dialog closes ([#224](https://github.com/shadijhade/glint/issues/224)), and 10-bit films, such as HDR videos from an iPhone, play in the preview on a PC with an NVIDIA card too. Seven of Glint's own plugins have new, faster versions that no longer need Deno: **Plugins → Updates** has them.

**1.3.1** (January 1, 2027) makes the minimize and close buttons of Properties and of the window for copies and moves work ([#203](https://github.com/shadijhade/glint/issues/203), [#204](https://github.com/shadijhade/glint/issues/204)), and `Alt+Enter` opens Properties from the sidebar too ([#212](https://github.com/shadijhade/glint/issues/212)). A Glint in Program Files can be updated again, with an administrator's approval ([#207](https://github.com/shadijhade/glint/issues/207)).

**1.3.0** (January 1, 2027) is what you asked for after 1.2, and themes that can do far more than before.

-   **Themes that live with you:** a theme can change with the time of day and with the kind of folder, move as you scroll, and shape the corners, the glass and the colors of code. **Deep Dive**, in the gallery, shows what that can be: scroll down your files, and you dive into the sea.
-   **Properties at once:** `Alt+Enter` opens them in a window of Glint's own. It says where an item is, its size and its size on disk, its dates, what opens it, who may do what with it, and all that Windows tells of a photo, a video, a song or a document. A folder is counted while you look ([#73](https://github.com/shadijhade/glint/issues/73)).
-   **Edit a text where you read it:** with **Settings → Preview → Edit text files in the preview** on, an **Edit** button is over the text, and `Ctrl+S` saves. Its encoding and its line endings stay as they are, and Glint asks before a change is lost ([#151](https://github.com/shadijhade/glint/issues/151)).
-   **An icon for one folder:** **More → Folder icon…** in its right-click menu has twelve colors and more than a thousand signs, or takes an icon of yours. File Explorer shows it too, and it goes along when the folder is moved ([#91](https://github.com/shadijhade/glint/issues/91)).
-   **The right-click menu, your way:** hide the rows that you don't need and drag the others where you want them, in **Settings → Right-click menu** ([#176](https://github.com/shadijhade/glint/issues/176)). Or have Windows' own menu open first, made by [Rafaelh9siX](https://github.com/Rafaelh9siX) ([#181](https://github.com/shadijhade/glint/pull/181)).
-   **Groups that fold:** the arrow before a group's title folds it, and tiles, Photos and the Columns view have groups too. **Settings → Files → Group Downloads by date** puts Downloads into Today, Yesterday, Earlier this week and so on ([#195](https://github.com/shadijhade/glint/issues/195)).
-   **Columns in your order:** drag a column by its head, made by [Rafaelh9siX](https://github.com/Rafaelh9siX) too ([#197](https://github.com/shadijhade/glint/pull/197)). Width and Height are columns now, and a list can keep all of its columns and scroll sideways ([#189](https://github.com/shadijhade/glint/issues/189)).
-   **What files take up:** with **Settings → Files → Size on disk** on, files and folders say what they really take up on the disk, in the list, the preview and the disk usage map ([#167](https://github.com/shadijhade/glint/issues/167)).
-   **More room for your files:** the address and the toolbar in one row ([#180](https://github.com/shadijhade/glint/issues/180)), notices in the status bar ([#193](https://github.com/shadijhade/glint/issues/193)), and Quick Look and right-click menus that go past the window's edges ([#166](https://github.com/shadijhade/glint/issues/166)). Each has its switch in Settings.
-   **With Everything, if you have it:** names and folder sizes can come from an [Everything](https://www.voidtools.com) 1.5 that runs, with no administrator, in the portable copy too: **Settings → Instant search → Search with Everything** ([#126](https://github.com/shadijhade/glint/issues/126)).
-   **And:** Eject for USB hard disks and SSDs, `.wmf` and `.emf` files as pictures, file extensions that can be hidden ([#190](https://github.com/shadijhade/glint/issues/190)), a start folder of your own ([#188](https://github.com/shadijhade/glint/issues/188)), **Disk usage** in the right-click menus ([#177](https://github.com/shadijhade/glint/issues/177)), Windows' icons for folders ([#183](https://github.com/shadijhade/glint/issues/183)), and labels that you drag onto files ([#170](https://github.com/shadijhade/glint/issues/170)).
-   **Fixes:** **Clean up** no longer offers parts of installed programs when it looks through a whole drive. Folders show their sizes without a search first ([#192](https://github.com/shadijhade/glint/issues/192)), pointing at videos no longer fills the processor and the memory ([#163](https://github.com/shadijhade/glint/issues/163)), and labels, tags and comments go along to USB sticks inside folders too ([#29](https://github.com/shadijhade/glint/issues/29)).

**Different after the update:** `Alt+Enter` opens Glint's own Properties, and **Settings → Preview** brings Windows' back. Tiles, Photos and the Columns view show the groups that you chose for a folder. Almost everything else that changes how Glint looks or works is off until you turn it on.

**1.2** brought archives that take files, copies and deletes in a window of Glint's own, and the interface in the language you choose ([release notes](https://github.com/shadijhade/glint/releases/tag/v1.2.0)). The window is solid since then: if you like Mica, turn it on in **Settings → Appearance → Backdrop**.

**1.1** brought a view for photos, shortcuts of your own, and a portable Glint that can do what an installed one can ([release notes](https://github.com/shadijhade/glint/releases/tag/v1.1.0)). **Did you make a 7z file with a password in Glint 1.0 or older? Make it again.** The password of the old one is much easier to guess than it should be.

**1.0** brought themes that change the whole window, and plugins with a marketplace of their own ([release notes](https://github.com/shadijhade/glint/releases/tag/v1.0.0)). There are [118 themes](https://shadijhade.github.io/glint-themes/) and [17 plugins](https://shadijhade.github.io/glint-plugins/) now.

<p align="center"><a href="https://shadijhade.github.io/glint-themes/"><img src="screenshots/themes.webp" alt="Nine of the themes, each on Glint's window" width="100%"></a></p>

<p align="center"><a href="https://shadijhade.github.io/glint-plugins/"><img src="screenshots/plugins.webp" alt="Nine of the plugins at work in Glint, in its light and its dark look" width="100%"></a></p>

Glint speaks twelve languages. 1.3.2 brings **Ukrainian** (translated by VoronUA1), and 1.3 brought **Vietnamese**, as a first draft that no native speaker has read yet: [corrections are welcome](https://github.com/shadijhade/glint/issues/68). 1.0 brought **Brazilian Portuguese** (translated by PortgasDev) and **Hebrew** (translated by Amlaach). 0.18 brought **Chinese** (translated by Helius), **German** and **Arabic**, 0.24 **Russian** and **Spanish**, and 0.25 **Turkish** and **Polish**. Glint uses your Windows display language, or the one you choose in Settings, and English for anything that isn't translated yet. Want to add a language or fix a translation? [Here's how](docs/translating.md).

<p align="center"><picture><source media="(prefers-reduced-motion: reduce)" srcset="screenshots/languages-still.webp"><source type="image/avif" srcset="screenshots/languages.avif"><img src="screenshots/languages-still.webp" alt="The same folder in ten windows that stand one behind the other and are drawn up one by one, each in another language: English, Turkish, German, Arabic, Russian, Spanish, Polish, Chinese, Brazilian Portuguese and Hebrew, the Arabic and the Hebrew one mirrored from right to left" width="100%"></picture></p>

Release notes: [1.3.2](https://github.com/shadijhade/glint/releases/tag/v1.3.2) · [1.3.1](https://github.com/shadijhade/glint/releases/tag/v1.3.1) · [1.3.0](https://github.com/shadijhade/glint/releases/tag/v1.3.0) · [Every release](https://github.com/shadijhade/glint/releases) · 1.2 let [archives take files](https://github.com/shadijhade/glint/releases/tag/v1.2.0), 1.1 brought [photos, shortcuts and a full portable Glint](https://github.com/shadijhade/glint/releases/tag/v1.1.0), 1.0 [themes and plugins](https://github.com/shadijhade/glint/releases/tag/v1.0.0), 0.27 put [several folders in one tab](https://github.com/shadijhade/glint/releases/tag/v0.27.0), 0.26 showed [Glint in other programs' dialogs](https://github.com/shadijhade/glint/releases/tag/v0.26.0), 0.25 made [deleting and undoing much faster](https://github.com/shadijhade/glint/releases/tag/v0.25.0), 0.24 added [larger text and a sidebar you arrange](https://github.com/shadijhade/glint/releases/tag/v0.24.0), 0.23 made [the preview a place to work](https://github.com/shadijhade/glint/releases/tag/v0.23.0), 0.22 [added to archives and opened odd names](https://github.com/shadijhade/glint/releases/tag/v0.22.0), 0.21 made [the right-click menu tell you more](https://github.com/shadijhade/glint/releases/tag/v0.21.0), 0.20 made [everyday moves easier](https://github.com/shadijhade/glint/releases/tag/v0.20.0), 0.19 made Glint [smaller and simpler](https://github.com/shadijhade/glint/releases/tag/v0.19.0), 0.18 [speaks Chinese, German and Arabic](https://github.com/shadijhade/glint/releases/tag/v0.18.0), 0.17 gave files [a label, tags and a comment that stay with them](https://github.com/shadijhade/glint/releases/tag/v0.17.0), 0.16 made Glint [calmer and quicker to get around](https://github.com/shadijhade/glint/releases/tag/v0.16.0), 0.15 gave files [a past, a place on the map and links that follow them](https://github.com/shadijhade/glint/releases/tag/v0.15.0), 0.14 made Glint [quicker, sharper and lighter](https://github.com/shadijhade/glint/releases/tag/v0.14.0), 0.13 made it [pay attention](https://github.com/shadijhade/glint/releases/tag/v0.13.0), 0.12 made it [smaller and quieter](https://github.com/shadijhade/glint/releases/tag/v0.12.0), 0.11 gave it [a window of its own](https://github.com/shadijhade/glint/releases/tag/v0.11.0), and 0.10 made it [a native app](https://github.com/shadijhade/glint/releases/tag/v0.10.0).

## Benchmarks

| Task | Where | Found | Time |
| :--- | :--- | ---: | ---: |
| Start Glint ¹ | to its window with `C:\Windows\System32` in it | 5,133 items | 200 ms |
| Open a folder | `C:\Windows` | 114 items | 6.8 ms |
| | `C:\Windows\System32` | 5,133 items | 9.4 ms |
| | `C:\Windows\WinSxS` | 21,629 items | 29 ms |
| | a test folder | 100,000 files | 53 ms |
| | the same folder, read ahead ² | 100,000 files | 9.0 ms |
| Size every folder ³ | `C:\Windows` | 56 GB | 0.4 ms |
| Map disk usage ³ | all of `C:\`, six levels down | 20,000 biggest of 464 GB | 53 ms |
| Find files by name ³ | `kernel32.dll` on all three drives | 18 files | 7.7 ms |
| | `*.dll` in System32 and its subfolders | 5,015 files | 36 ms |
| Search inside files | `DriverVer` in `C:\Windows\INF` (81 MB) | 1,313 matches in 838 files | 39 ms |
| Open a folder in the grid | 1,200 photos | 1,200 items | 9.3 ms |
| Show its thumbnails ⁴ | from Windows' thumbnail cache | the 30 on screen | 71 ms |
| | photos Windows hasn't seen yet | the 30 on screen | 242 ms |
| | `C:\Windows\Web\touchkeyboard` | 8 wallpapers | 15 ms |
| Open an archive ⁵ | a zip of 50,000 files | 54,001 items | 57 ms |
| | the same files in a solid 7z | 54,001 items | 60 ms |
| | a folder in the zip after that | 500 items | 8.9 ms |

Each time runs from pressing Enter until everything is on screen, as the app's status bar reports it: the median of 5 to 7 runs, with the files already in Windows' cache (as when you browse back and forth). Intel Core Ultra 7 265K, NVMe SSD, Windows 11, release build. The status bar shows the time for every folder and search, so you can check these numbers on your own PC; built from source, `npm run bench` measures folders, search, copies and start-up for you.

<sub>¹ From the moment Windows makes the process to the folder painted in its window, the median of 7 starts. Most of it is Windows loading the display driver (about 140 ms), which Glint does on a thread of its own while the rest of it starts.</sub>

<sub>² A folder is read ahead while the pointer or the keyboard rests on it, and its row says what is in it meanwhile. Opening it then only has to draw it.</sub>

<sub>³ With [instant search](docs/instant-search.md) on. Without it, fd and pdu do the work: fd on its own lists the same 5,015 DLLs in 0.1–0.3 s, and takes 8 s for a name search across a 219 GB home folder.</sub>

<sub>⁴ From the first thumbnail asked for to the last one in, each run a fresh start of the app, so none came from its own memory. Asked for all at once, 1,200 photos come 1,100 a second from Windows' cache, and are made at 220 a second when Windows hasn't seen them.</sub>

<sub>⁵ Its list of entries read (47 ms of that), nothing extracted, each run a fresh start of the app. After that, every folder in it is read from memory in 0.2 ms. See [docs/archives.md](docs/archives.md).</sub>

## Features

A tour of what Glint does. **Every feature, in detail: [docs/features.md](docs/features.md).**

### Folders and their sizes

<table>
<tr>
<td colspan="2"><picture><source media="(prefers-reduced-motion: reduce)" srcset="screenshots/sizes-still.webp"><source type="image/avif" srcset="screenshots/sizes.avif"><img src="screenshots/sizes-still.webp" alt="A studio's archive of past projects: every folder's size is in the list as it opens, a press on Size puts the biggest first, then the disk usage map draws all 437 GB as blocks sized by the space they take" width="100%"></picture></td>
</tr>
<tr>
<td colspan="2" align="center">The size of every folder, in the list, then <b>Disk usage</b>: what fills it</td>
</tr>
<tr>
<td width="50%"><img src="screenshots/hero.webp" alt="A project folder in the dark theme: its head with chips for the kinds of files in it, labeled files washed in their colors, and the preview pane showing a picture"></td>
<td width="50%"><img src="screenshots/light.webp" alt="The same folder in the light theme"></td>
</tr>
<tr>
<td align="center">A head on every folder, and a preview beside the files</td>
<td align="center">Light or dark, as Windows is</td>
</tr>
</table>

-   **Instant folders.** One Win32 pass reads every name, size, date and attribute, Rust sorts them in natural order (`img9` before `img10`), and only the rows on screen are drawn.
-   **A size for every folder**, in the list as it opens with instant search on, or one click away with pdu, with a bar showing how each compares with the biggest.
-   **Disk usage map.** A treemap like WizTree's, six levels deep, colored by kind of file, by age, or by what grew in the last day, week or month.
-   **A head on every folder.** What's in it (*6 folders · 15 files · 13 MB*), a chip for each kind of file to show only those, **History** when it would show something, and a soft wash of light behind the window in the color of the place you're in.
-   **It answers before you ask.** Rest the pointer on a folder and its row says what's in it: Glint has read it by then, so opening it takes a frame.
-   **List, grid, photos, columns and gallery.** Windows' own thumbnails in seven tile sizes, a Photos view that crops nothing (`Ctrl+Shift+1`), a Columns view (`Ctrl+Shift+9`), **Group by** kind, date, size, type or label, and a Gallery of your photos and videos by month.

[More about browsing →](docs/features.md#browsing)

### A menu and a dock that pay attention

<p align="center"><img src="screenshots/smart-menu.webp" alt="The right-click menu of a downloaded program: where it came from and who signed it, and the commands used most in a strip" width="100%"></p>

-   **Sorted by importance.** Under the item's head, a strip of what's done most (Cut, Copy, Rename, Copy path, Share, Delete), what opens it, a short section for its kind, and everything rare under **More**. Submenus open beside the menu, and no menu is taller than three quarters of the window.
-   **The menu starts with the item.** Its picture, name and what is true about it: a download's site, a program's signer (or that it has none), identical copies, the program that has it open, a video's length, a folder's weight.
-   **Type to find a row**, in submenus too, and `Enter` runs the first. A greyed row says why.
-   **The dock knows the selection.** **Paste** that says what it holds (*Paste 3 files*), and what the selection weighs: *2 selected · 68 B · 4 lines*, *1 selected · 600 MB · 3 files inside*. It says **Changing now** while the folder is being written to (press it for a live list of the files, and **Freeze order**, `Alt+F`, to keep the rows where they are meanwhile), and when its drive is nearly full.
-   **The basket's drawer.** Gather files from any folder (`Ctrl+Shift+B`), then `Alt+B` shows what the basket holds, with thumbnails: batch rename, compare, zip, move or copy here, or drag it all out.
-   **Nothing leaves the PC, and nothing waits.** Glint looks while the pointer rests, on threads Windows runs in efficiency mode; what isn't known yet isn't said.

[More about the menu and the dock →](docs/features.md#the-menu-and-the-dock)

### Search

<table>
<tr>
<td width="50%"><img src="screenshots/text-search.webp" alt="A search for one word: four files with it in their names and the lines that matched under two of them, then 25 lines in 9 files with it inside them"></td>
<td width="50%"><img src="screenshots/instant-search.webp" alt="48 files and folders with night in their names, found in a studio's folders and their subfolders in 2.6 ms, from the index"></td>
</tr>
<tr>
<td align="center">One search: names, and what the files hold</td>
<td align="center">Instant search over every NTFS drive</td>
</tr>
<tr>
<td colspan="2"><picture><source media="(prefers-reduced-motion: reduce)" srcset="screenshots/search-still.webp"><source type="image/avif" srcset="screenshots/search.avif"><img src="screenshots/search-still.webp" alt="A word typed in the search box: the files with it in their names come up as it is typed, and Enter adds the lines with it inside the files" width="100%"></picture></td>
</tr>
<tr>
<td colspan="2" align="center">Names turn up as you type, <b>Enter</b> looks inside the files</td>
</tr>
</table>

-   **One box for names and contents.** Typing filters the folder; `Enter` searches below it, names by the index or fd and contents by ripgrep, in one list.
-   **Instant search**, when you turn it on: an index of every NTFS drive, kept current from the change journal, so names, folder sizes and maps answer from memory in milliseconds ([how it works, and its security model](docs/instant-search.md)).
-   **Filters, or plain words.** `ext:pdf size:>10mb dm:7d`, `taken:2024 camera:canon`, `artist:`, `tag:work`, `label:important`, `comment:lacp`… or type `pdfs from last week over 5 mb` and Glint shows the filters it read. Typos are forgiven: `reprot` finds *Q3 Report.pdf*.
-   **Inside documents and pictures.** The text in PDFs, Word, Excel, PowerPoint, OpenDocument and EPUB files without Office, and in screenshots and scans through Windows' OCR.
-   **Quick search from anywhere.** `Ctrl+Alt+F` in any app opens a search box over every drive, answered by the index as you type.

[More about search →](docs/features.md#search)

### Labels, tags and comments

<table>
<tr>
<td width="50%"><img src="screenshots/marks.webp" alt="A project folder with Label, Tags and Comment columns: Approved, Final, In progress and Urgent rows washed in their colors, tags as chips, and each comment's first line"></td>
<td width="50%"><picture><source media="(prefers-reduced-motion: reduce)" srcset="screenshots/marks-clip-still.webp"><source type="image/avif" srcset="screenshots/marks-clip.avif"><img src="screenshots/marks-clip-still.webp" alt="The theme song gets the Final label with Alt+5, a launch tag with Alt+T and a comment with Alt+N, then label:final finds the two files labeled Final"></picture></td>
</tr>
<tr>
<td align="center">Label, tags and comment, as columns that sort</td>
<td align="center"><b>Alt+5</b>, <b>Alt+T</b>, <b>Alt+N</b>, then <code>label:final</code></td>
</tr>
</table>

-   **Three marks on any file or folder.** A **label** is one named color that says a status (*Important*, *Waiting*, *Done*: the names and colors are yours, in **Settings → Labels**), **tags** are words, and a **comment** is free text.
-   **One key each.** `Alt+1`…`Alt+9` give the selection a label and `Alt+0` takes it off; `Alt+T` edits the tags (suggesting the ones you use) and `Alt+N` the comment. The right-click menu has a row of the labels' dots, and the preview pane and Quick Look show them in a slim strip under the preview. Every change is one **Undo**.
-   **Seen where you work.** **Label**, **Tags** and **Comment** are columns that sort, **Group by → Label** groups, a labeled row is washed in its color, and a row with a comment has a small note whose tooltip is the comment. The sidebar has the labels as a line of dots and the tags as chips: a press finds everything that has one, on every drive.
-   **Found at once.** `label:important`, `tag:netplan`, `comment:lacp`, `has:comment` and `!` for not, in the open folder as you type and on every drive; with instant search, a plain word finds comments too. A Chinese keyboard's `：` and `；` work as typed, and `label:红色` finds the label called Red.
-   **Kept in the file.** On NTFS and ReFS the marks are streams of the file itself: renamed in a terminal, moved by another program or copied to another PC, it keeps them, and PowerShell reads and writes them. Other drives keep them in a hidden `.glint-marks` beside the files.
-   **XYplorer comes along.** **Import marks…** brings in the labels, tags and comments of XYplorer's `tag.dat`, with a preview and one Undo. Glint can keep following it while you use both, and exports to its format. XYplorer's files are only read.

[How marks are kept, PowerShell and XYplorer →](docs/marks.md)

### Tabs, two panes and the grid

<table>
<tr>
<td colspan="2"><picture><source media="(prefers-reduced-motion: reduce)" srcset="screenshots/several-folders-still.webp"><source type="image/avif" srcset="screenshots/several-folders.avif"><img src="screenshots/several-folders-still.webp" alt="Two folders of the sidebar are dropped onto a folder of photos, one after the other, and share its tab: the button at the start of the address bar makes the photos large with the others beside them, and Pin group puts the three in the sidebar as one" width="100%"></picture></td>
</tr>
<tr>
<td colspan="2" align="center">Several folders in one tab: drag folders from the sidebar onto the files</td>
</tr>
<tr>
<td width="50%"><img src="screenshots/dual-pane.webp" alt="Two panes side by side, each with its own list of tabs in the rail: a project folder as a list, and its photos as a grid"></td>
<td width="50%"><img src="screenshots/grid-view.webp" alt="A folder of 24 photos as a grid of thumbnails"></td>
</tr>
<tr>
<td align="center"><b>Ctrl+Shift+D</b>: two panes, each with its tabs</td>
<td align="center"><b>Ctrl+Shift+2</b>: the grid, with Windows' thumbnails</td>
</tr>
<tr>
<td colspan="2"><picture><source media="(prefers-reduced-motion: reduce)" srcset="screenshots/hop-still.webp"><source type="image/avif" srcset="screenshots/hop.avif"><img src="screenshots/hop-still.webp" alt="Alt+J puts a letter on every tab, place and file; typing one goes there" width="100%"></picture></td>
</tr>
<tr>
<td colspan="2" align="center"><b>Alt+J</b>: Hop mode, letters on everything in sight</td>
</tr>
</table>

-   **A sidebar that is all in sight.** Quick access as tiles, two to a line, the drives right under your pinned folders, the labels as a line of dots and the tags as chips. Every section folds to its title.
-   **Tabs** in each pane, listed whole in the side rail and back when you start Glint again. Rest the pointer on a background tab, or on a parent folder in the address bar, and a card says what's in it.
-   **Named workspaces.** Save the window's tabs, panes, split, views and scroll places under a name, and switch between them from the sidebar or `Ctrl+K`.
-   **Hop mode.** `Alt+J` puts letters on every tab, crumb, place and visible file in both panes: type them to go there, as a click would.
-   **Two panes.** Drag between them, compare them down through every subfolder and by contents, and **Sync**.
-   **Compare two files** (`Ctrl+M`): text side by side with the words that changed marked, code by its structure with Difftastic, pictures with a swipe, an onion skin or a pixel diff, anything else byte by byte.
-   **Thumbnails that never hold up the folder**, from Windows' own cache (30 in 71 ms), and made on several threads when Windows hasn't seen a photo yet.
-   **`Ctrl+K` for everything else.** Every command, the folders you use most (ranked by frecency, like zoxide), and paths.

[More about tabs and panes →](docs/features.md#tabs-and-two-panes)

### Previews and Quick Look

<table>
<tr>
<td colspan="2"><picture><source media="(prefers-reduced-motion: reduce)" srcset="screenshots/preview-still.webp"><source type="image/avif" srcset="screenshots/preview.avif"><img src="screenshots/preview-still.webp" alt="Quick Look on Space, then a file further with each press of the arrow: a PDF, a table, a spreadsheet, code, a picture, a film and a Markdown plan with a picture in it, and a search inside that one with Ctrl+F" width="100%"></picture></td>
</tr>
<tr>
<td colspan="2" align="center"><b>Space</b>, then the arrows: a PDF, a spreadsheet, code, a film, a page of Markdown</td>
</tr>
<tr>
<td width="50%"><img src="screenshots/quick-look.webp" alt="Quick Look showing a photo of the northern lights full size, its tools under it, and one slim strip with its label, tags and comment to set, its size and when it was taken"></td>
<td width="50%"><img src="screenshots/command-palette.webp" alt="The command palette with fo typed: the folder and the commands that match"></td>
</tr>
<tr>
<td align="center"><b>Space</b>: Quick Look</td>
<td align="center"><b>Ctrl+K</b>: the folders you use, and every command</td>
</tr>
</table>

-   **Code and text** with syntax colors, **Markdown** formatted, and **JSON, YAML and TOML** as trees you can filter with jq.
-   **Tables.** CSV, Excel and OpenDocument files.
-   **Photos, songs and videos** with where and when they were taken, covers and waveforms.
-   **Every file's bytes** in a Hex view, and Windows' own previewers for the rest, as in File Explorer.

[More about previews →](docs/features.md#previews-and-quick-look)

### More to do with files

-   **File Lego.** Drop one file onto another for what the two make together: files packed into an archive, two files compared, a checksum checked.
-   **Archives and disk images open like folders.** Zip, 7z, RAR, tar and the rest, ISO, VHDX and WIM images and installers, with nothing extracted until a file's bytes are needed. A zip or a 7z takes files too: drop or paste them in. Compress to zip, 7z or tar.zst, a zip or a 7z with a password.
-   **Batch rename** with a live preview, by pattern or by example.

[More about media →](docs/features.md#media) · [Archives →](docs/features.md#archives-and-disk-images)

### Tools

<table>
<tr>
<td width="50%"><img src="screenshots/file-xray.webp" alt="The File X-Ray of a downloaded program: its SHA-256 matches the checksum pasted in"></td>
<td width="50%"><img src="screenshots/batch-rename.webp" alt="Batch rename of ten photos to a name, the date each was taken and a number, with each new name previewed"></td>
</tr>
<tr>
<td align="center"><b>File X-Ray</b>: check a download against its published SHA-256</td>
<td align="center"><b>F2</b> on several items: rename them all, with a preview</td>
</tr>
</table>

-   **Clean up** the build output and package caches of projects you've left alone, empty folders, programs' leftovers and big files.
-   **Where did a file go?** 30 days of renames, moves and deletes, read from each drive's change journal.
-   **File X-Ray.** Checksums, compared with one you paste.

[More about the tools →](docs/features.md#tools)

### Files in other places

-   **Windows shares.** A NAS's or another PC's share, signed in to by Glint with Windows' own SMB client: no drive letter, the password in Credential Manager.
-   **Share.** Files through Windows' own Share.
-   **Time Machine** (`Ctrl+Shift+H`): a folder's past on one timeline, from shadow copies and the drive's change journal, with what was deleted, changed or added since, and **Restore**.
-   **A copy queue** with pause and resume, where each copy is read back and compared with its original.

[More about files in other places →](docs/features.md#files-in-other-places)

### For developers

-   **Open in** VS Code, Cursor, Zed, Antigravity, Windows Terminal, WezTerm or yazi.

[More for developers →](docs/features.md#for-developers)

### At home on Windows

-   **Windows' own file engine** for big copies, moves to another drive and name conflicts. Glint does the quick work itself, several times faster, and `Ctrl+Z` works either way.
-   **Windows' own menu** on `Shift`+right-click, Properties and Open with, and OneDrive's sync marks.
-   **Your accent color**, Mica if you like it (**Settings → Appearance → Backdrop**), the Recycle Bin as a place, and the taskbar button's jump list.
-   **Open in Glint** from File Explorer, `Win+E` and folders that open in Glint by default (installer copy), and `Ctrl+G` or `Ctrl+Alt+G` to take any file dialog to Glint's folder.
-   **A touchpad that taps back**, on haptic Precision Touchpads: light taps for zoom steps, the end of a list and a matching checksum.
-   **Settings that find themselves.** An Overview of how Glint is set up, and a search box for any setting.

[More about Windows integration →](docs/features.md#at-home-on-windows)

## Compared with File Explorer

| | File Explorer | Glint |
| :--- | :--- | :--- |
| Folder sizes | In Properties or a tooltip | In the list, for every folder |
| What fills a drive | Not shown (Storage settings has categories) | A treemap of any folder, like WizTree's |
| Find a file by name | Windows Search where it indexes, otherwise a walk through every folder | An index of every NTFS drive (opt-in), otherwise fd |
| Search inside files | Indexed places and file types | ripgrep in any folder, with regex; the text in PDFs, Office documents and pictures too |
| Labels, tags and comments | Tags, ratings and comments for some kinds of file (photos, Office documents), inside the file's own format | A label, tags and a comment on any file or folder, kept with it, found as you type with `label:`, `tag:` and `comment:` |
| Preview | Preview pane | The same previewers, and Glint's own: Markdown, JSON and YAML trees with jq, tables, every file's bytes; Quick Look on `Space` |
| Compare two folders | Not available | Side by side, down through subfolders and by contents, with Sync |
| Compare two files | Not available (`fc` in a terminal) | Side by side: code by its structure, pictures with a pixel diff, any file byte by byte |
| A search from anywhere | Windows Search in the Start menu | `Ctrl+Alt+F`: every drive's names, answered by the index as you type |
| Tabs and panes | Tabs (Windows 11) | Tabs in each pane, and two panes side by side |
| Space to free | Disk Cleanup: Windows' own temporary files and caches | Below any folder: build output and package caches, empty folders, leftovers and big files |
| A file in use | *The action can't be completed*, sometimes naming the program | Its menu names the program that has it open |
| Where did a file go? | Not shown | What was renamed, moved and deleted in the last 30 days, with where it is now |
| A folder's past | Previous versions, one item at a time | Time Machine: shadow copies and the change journal on one timeline, with Restore |
| Renaming many files | One name for all, numbered (1), (2)… | Patterns, numbering, dates, find and replace, or by example, with a preview and Undo |
| Checksums | Not shown (PowerShell's `Get-FileHash`) | SHA-256, BLAKE3 and CRC32 in the File X-Ray, compared with one you paste |
| Timing | Not shown | In the status bar, for every folder and search |

## Keyboard shortcuts

`F1` (or `Ctrl+/`) shows every shortcut on one sheet, and `Ctrl+,` opens Settings. The ones to know:

| Key | Action |
| :--- | :--- |
| `Enter` · `Space` | Open (an archive opens like a folder) · Quick Look |
| `Ctrl+K` | Command palette: folders you use, paths and every command |
| `Ctrl+F` | Search: typing filters the folder, `Enter` searches below it |
| `Ctrl+Alt+F` | Quick search over every drive, from any app |
| `Ctrl+T` · `Ctrl+W` · `Ctrl+Shift+T` | New tab · close it · bring the last one back |
| `Ctrl+Shift+D` · `F6` / `Tab` | Two panes · switch between them |
| `F2` | Rename (several selected: batch rename) |
| `Alt+1`…`Alt+9` · `Alt+T` · `Alt+N` | A label (`Alt+0`: none) · the tags · the comment |
| `Ctrl+Z` · `Ctrl+Y` | Undo the last copy, move, rename, delete or new item · Redo it |
| `Ctrl+Shift+H` | Time Machine for the folder |
| `Alt+J` | Hop mode: letters on everything in sight, type them to go there |

<details>
<summary><b>Every shortcut</b></summary>

#### Files

| Key | Action |
| :--- | :--- |
| `Enter` | Open the selection (an archive opens like a folder) |
| `Space` | Quick Look: the focused item full size. Arrows move through the folder, `PageUp`/`PageDown` scroll it; `Space` or `Esc` closes |
| `Ctrl+F` · `Ctrl+G` in a preview | Find in what's previewed (in a table or a tree, filter its rows) · Go to a line of a text, a page of a PDF or an offset in hex |
| `Shift+F10` / `Menu` | Open the right-click menu for the selection (or what's previewed) |
| `Ctrl+K` / `Ctrl+P` | Command palette: folders you use, paths and every command |
| `Shift`+right-click | Windows' own context menu (also **Show more options** in Glint's); the two change places in **Settings → Right-click menu** |
| `Tab` in the search box | Put in the filters the plain words stand for (`pdfs over 5 mb` → `ext:pdf size:>5mb`) |
| `Ctrl+T` / `Ctrl+W` | New tab on this folder / close the tab |
| `Ctrl+Tab` / `Ctrl+Shift+Tab` · `Ctrl+1`…`Ctrl+9` | Next / previous tab · go to a tab (`Ctrl+9`: the last one) |
| `Ctrl+Shift+T` | Reopen the last closed tab |
| Middle-click a folder / `Ctrl+Enter` | Open it in a new tab |
| Middle button, held and moved | Scroll the list, the grid or the columns, as in a web browser |
| `Ctrl+N` | A new window on the folder shown |
| `Ctrl+Shift+D` | Dual pane on or off |
| `Ctrl+Shift+M` | Compare the two panes |
| `Ctrl+Shift+U` | Swap the panes |
| `Ctrl+Shift+O` | Show this folder in the other pane too (with one pane: beside itself) |
| `Ctrl+Alt+← → ↑ ↓` · `Ctrl+Alt+Shift+← → ↑ ↓` | Go to the tiled pane on that side · move the current pane there |
| `Ctrl+Shift+Enter` · `Ctrl+Shift+G` | Zoom one tiled pane to fill the tab (again: put it back) · cycle pane layouts |
| `Ctrl+M` | Compare two selected files (or one selected in each pane) |
| `F6` / `Tab` | Switch to the other pane (`Tab` from the list, grid or disk usage map) |
| `Alt+Left` / `Backspace` / mouse button 4 · `Alt+Right` / mouse button 5 · `Alt+Up` / `Ctrl+Backspace` | Back · Forward · Up, a folder a press as far as This PC |
| `Alt+Down` | Back down, toward the folder you came out of |
| `Ctrl+L` / `Alt+D` / `F4` | Type a path in the address bar |
| `Ctrl+Shift+L` | Go to the path you copied, in File Explorer's address bar or with its **Copy as path** |
| `Ctrl+F` / `Ctrl+E` / `F3` | Search: typing filters (and searches subfolders, where instant search covers them), `Enter` searches subfolders, `Esc` clears |
| `Esc` | Back out of one thing a press: a menu, a dialog, a rename, the selection, the search. With nothing left, it minimizes the window |
| `Ctrl+Shift+F` | Search this folder and below: names, and inside the files |
| `Ctrl+Shift+1` / `Ctrl+Shift+2` / `Ctrl+Shift+6` / `Ctrl+Shift+9` | Photos view / grid view (thumbnails) / list view / columns view |
| `Ctrl+=` / `Ctrl+-` · `Ctrl`+wheel | In the grid: bigger / smaller tiles (`Ctrl+0`: medium) |
| `Ctrl`+wheel · pinch | Zoom the folder's layout: in from the list to the grid's smallest tiles and on to bigger ones, out the same way back |
| `Arrows`, `Home`, `End`, `PageUp/Down` | Move: in the grid, `Left` and `Right` too (`Shift` extends the selection, `Ctrl` moves without selecting) |
| `Ctrl+Space` | Add the focused item to the selection, or take it out |
| Letters | Jump to the next name starting with them |
| `Ctrl+A` | Select all |
| `Ctrl+Shift+A` | Bring back a selection that a stray click undid |
| `Ctrl+J` | Go to the newest item, and with each further press to the one before it |
| `Ctrl+C` / `Ctrl+X` / `Ctrl+V` | Copy / cut / paste (works with File Explorer too; a copied picture or text pastes as a new file) |
| `Ctrl+Shift+C` | Copy path |
| `F2` | Rename (several selected: batch rename) |
| `Ctrl+D` | After two renames with `F2`: rename the files like them the same way |
| `Ctrl+Shift+R` | Batch rename the selection, or every item in the folder |
| `Ctrl+Shift+K` | Clean up the folder shown: build output, empty folders, leftovers and big files |
| `Delete` / `Shift+Delete` | Move to the Recycle Bin / delete permanently (in the Recycle Bin, `Delete` deletes for good, once asked) |
| `Ctrl+Z` | Undo the last copy, move, rename, delete, new item or batch rename |
| `Ctrl+Y` / `Ctrl+Shift+Z` | Redo what Undo took back |
| `Ctrl+Shift+N` | New folder |
| `F7` | Put the selection in a new folder |
| `Ctrl+Shift+S` | Move the selection to a folder you use, by a few letters of that folder's name (`Ctrl+Enter` copies it there) |
| `Alt+Enter` | Properties |
| `F5` / `Ctrl+R` | Refresh |
| `Ctrl+H` | Show or hide hidden items |
| `Ctrl+B` | Flat view: every file in this folder and its subfolders as one list (with a Folder column), until you press it again |
| `Ctrl+Shift+H` | Time Machine: the folder's past, from shadow copies and the change journal |
| `Alt+P` | Show or hide the preview pane |
| `Alt+J` | Hop mode: letters on every tab, crumb, place and visible file in both panes; type them to go there (`Backspace` takes a letter back, `Esc` leaves) |
| `Ctrl+Shift+B` · `Alt+B` | Add the selection to the basket · open the basket's drawer |
| `Alt+F` | Freeze order: keep the folder's rows where they are while files change (again: sort once) |
| `Alt+1`…`Alt+9` · `Alt+0` | Give the selection the first nine labels (on items that all have it already: take it off) · no label |
| `Alt+T` · `Alt+N` | Edit the selection's tags · its comment (`Ctrl+Enter` saves) |
| `Shift+Alt+↑` / `Shift+Alt+↓` | Move a section or a pin in the sidebar |

#### Quick Look

| Key | Action |
| :--- | :--- |
| `Space` (tap / hold) · `Esc` | Close Quick Look (hold `Space` to peek while held) · leave a box or view, then close |
| `Enter` | Open the item |
| `Arrows`, `Home`, `End` · `PageUp`/`PageDown` | Move through the folder (or selection) · scroll the preview |
| `Ctrl+←` / `Ctrl+→` | Seek backward / forward in a video or song |
| `Ctrl+C` · `Delete` · `Ctrl+Z` | Copy · move to the Recycle Bin and advance to the next item · undo |
| `Alt+1`…`Alt+9` · `Alt+0` | Label the item · clear its label |
| `Ctrl+F` · `Ctrl+G` · `Shift+F10` / `Menu` | Find · go to a line, page or offset · item's menu |

#### Compare two files

| Key | Action |
| :--- | :--- |
| `Alt+↑` / `Alt+↓` | Previous / next change |
| `Ctrl+F` | Find text in both files |

#### Disk usage map

| Key | Action |
| :--- | :--- |
| Click | Go into a folder; on a file, go to its folder with the file selected |
| `Backspace` / `Alt+Up` | Back out to the folder above |
| `Alt+Left` · `Alt+Right` | Back · Forward, as in the list |
| `Enter` / double-click | Open the selected item (a folder is mapped) |
| `Space` | Quick Look the selected item |
| Right-click | The item's menu, as in the list |
| `F5` | Map the folder again (measures it again when pdu drew it) |
| `T` | Color by kind of file, by age, or by what grew |

#### The search box

| Key | Action |
| :--- | :--- |
| `Enter` | Search below the folder: names, and inside the files |
| `Tab` | Take the filters read from plain words ("pdfs from last week") |
| `Arrow Down` | On to the results |
| `Alt+C` / `Alt+W` / `Alt+R` | Match case / whole words / regular expression, inside files |
| `Esc` | Clear the search and stay in the box; with nothing to clear, minimize the window |

#### From any app

| Key | Action |
| :--- | :--- |
| `Ctrl+Alt+F` | Quick search over every drive (**Settings → Quick search** picks another shortcut, or none) |
| `Ctrl+G` / `Ctrl+Alt+G` | In an Open or Save dialog: go to the folder shown in Glint (`Ctrl+G` while no File Explorer window is in front of Glint's) |

</details>

## How it works

Glint is Rust from end to end. [GPUI](https://www.gpui.rs/), the UI framework of the Zed editor, draws the window, and the [windows](https://github.com/microsoft/windows-rs) crate talks to Windows itself. There is no web view, no HTML and no JavaScript engine in the app: until 0.10 its interface was a web page in WebView2 (Tauri and React). Glint builds with a patched copy of GPUI, in `vendor/` ([docs/gpui/VENDOR.md](docs/gpui/VENDOR.md)).

| Crate | What it is |
| :--- | :--- |
| [`crates/glint`](crates/glint) | `Glint.exe`: a thin `main.rs`, worker entry points, resources, bundled tools and the installer |
| [`crates/glint-ui`](crates/glint-ui) | The app shell on GPUI: startup, windows, workspace chrome and updater |
| [`crates/glint-views`](crates/glint-views) | Every view on screen: panes, bars, file lists, previews, settings, dialogs and notices |
| [`crates/glint-explorer`](crates/glint-explorer) | Window state and services with no views: panes, tabs, listings, selection, live settings and saved state |
| [`crates/glint-kit`](crates/glint-kit) | Lowest UI layer with no app state: controls, layout helpers, theme tokens, icons, i18n (`t!`) and actions |
| [`crates/glint-core`](crates/glint-core) | The engine, with no window: file operations, search, archives, media, previews, plugins and tools |
| [`crates/glint-win`](crates/glint-win) | Safe Rust wrappers over Win32, COM, shell, GDI, clipboard, credentials and memory hygiene |
| [`crates/glint-model`](crates/glint-model) | Pure logic with no GPUI or engine: entries, sorting and grouping, paths, marks, saved state and formatting |
| [`crates/glint-query`](crates/glint-query) | Search query syntax (`ext:`, `size:`, `dm:`, media and mark filters) shared across the index, window and engine |
| [`crates/glint-num`](crates/glint-num) | Checked and saturating number conversions shared across every crate |
| [`crates/glint-index`](crates/glint-index) | The instant search service (`glint-index.exe`): each NTFS drive's Master File Table and USN journal, for name search, folder sizes and disk-usage maps |

<details>
<summary><b>Under the hood, part by part</b></summary>

-   **Folders**: one `FindFirstFileExW` pass (basic info, large fetch) gets every name, size, date and attribute at once. Rust sorts them in the window's own process, and the list draws only the rows on screen.
-   **Name search**: the instant-search service when it covers the folder, otherwise fd, with results streamed into the list as they arrive.
-   **Folder sizes**: the index's per-folder totals, otherwise pdu. It took over from dust, giving the same totals 14–30% faster: the subfolders of `C:\Windows` are sized in 4.9 s instead of 6.9 s, and its map is measured in 4.7 s instead of 6.7 s (warm cache, the median of 5).
-   **Thumbnails**: Windows' thumbnail cache through `IShellItemImageFactory` (thumbnails only, from the cache only: about a millisecond each), on worker threads that are each a COM apartment of their own. What the cache doesn't have is made by the file type's thumbnail handler: Windows' photo provider runs on Glint's own threads with `IThumbnailCache` and `WTS_EXTRACTINPROC` (220 a second with 8 threads, where the isolated process Windows uses for other handlers makes about 50 however many ask), and Windows caches each one as if Explorer had made it. Requests wait in their tab's queue, shared between panes showing the same file, and are dropped when the tiles asking for them scroll away. Each tile asks at its size in screen pixels; when the cache answers with a smaller size it has (it keeps 16 to 2,560 px versions), the thumbnail is made at the size asked, and the smaller one is the answer only for online-only files or when making fails. Each answer reaches the window as pixels, and both sides keep the latest ones in memory.
-   **Disk usage map**: one request to the index returns the biggest files and folders six levels down (folders are walked biggest first, so nothing too small to draw is looked at), or pdu's JSON tree when the index doesn't have the folder. Either way it goes straight to the window and is drawn as a squarified treemap. For all of C: here (464 GB, 2.9 million MFT records) the service answers in 19 ms for the 20,000 biggest items six levels down, and the map is on screen 53 ms after the click; on a synthetic index of 2.86 million records it takes 9–17 ms, whether the map goes 4 or 32 levels down.
-   **Archives**: [zip](https://github.com/zip-rs/zip2) reads a zip's central directory, served from memory in one read of the file's end (13 ms for 50,000 entries, where reading it from the file takes 150 ms), and [sevenz-rust2](https://github.com/hasenbanck/sevenz-rust2) reads a 7z's header, once Glint has checked how big it unpacks to. Tars and cabinets are read by Glint's own readers, and gzip, xz, bzip2, Zstandard, LZ4 and LZX by pure Rust decoders. RAR is read with [rars](https://github.com/bitplane/rars), in a process of its own that can't change your files. All of it is pure Rust. The entries become a tree of folders kept in memory, with safe Windows names and folder totals, and each listing reaches the list the same way as a folder's. A file is extracted only when it's previewed, opened or copied, cut off at its declared size, and what's copied out goes to a staging folder first, then on like any other copy. See [docs/archives.md](docs/archives.md).
-   **Inside files**: ripgrep's JSON output, streamed in batches, each file it names read once for its size and date so it is a row like any other. Documents are read by worker processes of Glint's own (pdf-extract for PDFs, their XML for the rest), each held to 1 GB and 30 seconds.
-   **Previews of its own**: Markdown through [markdown-rs](https://github.com/wooorm/markdown-rs), drawn by the window itself with no HTML made from it; JSON, YAML and TOML read with [jaq](https://github.com/01mf02/jaq)'s readers by a worker process of Glint's own, and jq filters run in jaq, both held to 1 GB and 10 seconds; workbooks through [calamine](https://github.com/tafia/calamine).
-   **Windows shares**: Windows' own SMB client (`WNetAddConnection2`, with no drive letter), signed in to once a session with the connection's user name and the password Credential Manager keeps. See [docs/remote.md](docs/remote.md).
-   **Previews from Windows**: the file type's preview handler (`IPreviewHandler`), the one File Explorer uses, created out of process (Office's run in Word, Excel and PowerPoint; others in `prevhost.exe`) and drawing in a window over the preview pane. A thread of Glint's with its own COM apartment owns that window and talks to the handler, so the UI never waits on one, and a watchdog cancels a call that hangs. GPUI's window is a DirectComposition window that a handler's child window can't draw over, so the handler is hosted in an owned pop-up kept over the pane's rectangle, and Glint hides it while a menu, dialog or toast covers the pane.
-   **Comparing folders**: Rust walks both trees side by side and answers with each top-level item's status and what Sync copies each way; files compare by date and size, or byte for byte when asked, reading both until they differ.
-   **Quick search**: `RegisterHotKey` on a thread of its own, and a second, borderless window of the app that searches as Files does.
-   **File operations**: Windows' `IFileOperation` (the engine Explorer uses), the clipboard formats Explorer reads, and OLE drag and drop. What that engine would do without asking, Glint does itself where it's faster: small copies on SSDs with several threads, moves of files within a drive by a rename, and deletes by a rename into the Recycle Bin's folder, beside the `$I` record Explorer reads.
-   **Live folders**: [notify](https://github.com/notify-rs/notify) watches the folders on screen (one per pane).
-   **Tabs and panes**: every tab keeps its own state, and its name searches and pdu runs go in a lane of their own in Rust, so tabs and panes never stop each other's work.
-   **Opening folders from Windows**: per-user shell verbs under `HKEY_CURRENT_USER\Software\Classes` (no administrator rights) run `Glint.exe "%V"`, and a later launch hands its folders to the window that's open (a named mutex decides which copy is first; the later one sends its folders to the first's hidden message window as `WM_COPYDATA` and ends). What Glint can't open goes back to File Explorer before any window shows. See [docs/explorer-integration.md](docs/explorer-integration.md).
-   **Instant search**: a Windows service in Rust ([`crates/glint-index`](crates/glint-index), built as `glint-index.exe`) that reads each NTFS volume's Master File Table in one sequential pass and follows its USN journal. See [docs/instant-search.md](docs/instant-search.md).
-   **Time Machine**: the folder's shadow copies (as Previous versions finds them) and the drive's change journal, merged into one timeline and compared with the folder as it is now. A file a restore would replace goes to the Recycle Bin first.

</details>

The tools that ship inside Glint:

| Tool | Version | Used for | License |
| :--- | :--- | :--- | :--- |
| [ripgrep](https://github.com/BurntSushi/ripgrep) | 15.2.0 | Searching inside files | MIT or Unlicense |
| [fd](https://github.com/sharkdp/fd) | 10.5.2 | Finding files by name | MIT or Apache-2.0 |
| [pdu](https://github.com/KSXGitHub/parallel-disk-usage) | 0.24.0 | Folder sizes and disk-usage maps (its engine, built into `Glint.exe`) | Apache-2.0 |

The others, from FFmpeg to 7-Zip, install with one click when a feature needs them: [docs/tools.md](docs/tools.md).

## Build from source

You need Windows 10 or 11 and [Rust](https://www.rust-lang.org/tools/install) (stable, MSVC toolchain, with the Visual Studio C++ build tools). [Node.js](https://nodejs.org/) 22 or newer runs `scripts/fetch-tools.mjs` and the release scripts (they use nothing from npm), and [NSIS](https://nsis.sourceforge.io/) 3 only to pack an installer.

```bash
git clone https://github.com/shadijhade/glint.git
cd glint
node scripts/fetch-tools.mjs
cargo run -p glint
```

The first build compiles GPUI and all the other dependencies, which takes several minutes; later ones take seconds. Everything builds into `target\ui` (set in `.cargo/config.toml`). `cargo build --release -p glint -p glint-index` makes `Glint.exe` and the instant search service in `target\ui\release`, and `npm run installer` packs them into `Glint-setup.exe`. `node scripts/fetch-tools.mjs` downloads the official Windows x64 builds of ripgrep and fd into `crates/glint/binaries/` and verifies them against the SHA-256 digests in `pinned.json` there; `crates/glint/build.rs` copies them next to the built `Glint.exe`. The release workflow builds a release on top of that: the update package the app installs, code signing, and the winget and Scoop manifests ([CONTRIBUTING.md](CONTRIBUTING.md#releases)).

Run the formatting, lint, test, and script checks listed in [CONTRIBUTING.md](CONTRIBUTING.md#checks) before committing.

`powershell -STA -File tests\e2e\run.ps1` drives a debug `Glint.exe` the way a person does, with real clicks and keys ([tests/e2e/README.md](tests/e2e/README.md)). A release build hands its folders to an installed Glint that's running, so try one under a name and identifier of its own ([how](docs/explorer-integration.md#trying-it-without-touching-your-glint)). The index's tests (MFT record parsing, queries, disk-usage maps, folder totals under random changes, snapshots, the wire format, and a real named-pipe round trip with its ACL) run without administrator rights.

## Roadmap

Glint 1.0 made it a fast, native explorer with themes and plugins on Windows x64. Looking ahead, the goal is to grow Glint into a trusted, cross-platform file platform — still pure Rust on GPUI, still local-first, and still without accounts or telemetry.

### Platforms & trust

-   [ ] **Code-signed installers** — free open-source code signing through [SignPath Foundation](https://signpath.org) (application in progress) so `Glint-setup.exe` installs without SmartScreen warnings and works under Smart App Control, alongside GitHub build attestations.
-   [ ] **Windows on ARM64** — native `aarch64` builds of `Glint.exe`, the instant search service, bundled `rg`/`fd`, installer, portable zip, and Microsoft Store package for Snapdragon X and Windows ARM devices.
-   [ ] **Linux** — native GPUI build for Wayland and X11, building on Glint's platform-neutral core (`glint-model`, `glint-query`, GPUI): `fanotify`/`inotify` watching and fast local indexing, FreeDesktop Trash, extended attributes (`xattr`) so labels, tags, and comments stay with files, and native packaging (`AppImage`, Flatpak, distro packages).
-   [ ] **macOS** — native GPUI build for Apple Silicon and Intel Macs: FSEvents/Spotlight-backed search, APFS instant clones, extended attributes for marks, Quick Look parity, and native drag-and-drop and Services integration.

### Files, search & everyday power

-   [ ] **Keyboard shortcut presets** — switchable sets for people coming from Total Commander, Directory Opus, or Vim.
-   [ ] **HEIC photos** ([#108](https://github.com/shadijhade/glint/issues/108)) — built-in decoding without needing external Store codecs.
-   [ ] **Duplicate finder & zero-copy deduplication** — fast size → partial-hash → BLAKE3 duplicate discovery across folders or whole indexed drives, with side-by-side preview and optional hard-link or ReFS/APFS block-clone deduplication to reclaim space safely.
-   [ ] **Live smart folders & local rules** — saved searches in the sidebar that stay live as files change, plus optional user-approved folder rules (auto-label, auto-tag, sort downloads, or clean stale artifacts on demand).
-   [ ] **Faster network & ReFS** ([#28](https://github.com/shadijhade/glint/issues/28)) — smarter directory and thumbnail caching for SMB/NAS shares, and full ReFS/Dev Drive verification.
-   [ ] **Pinyin initial search, plus more languages** ([#30](https://github.com/shadijhade/glint/issues/30)) — initial-letter matching for Chinese names, and more languages beside the 11 the interface has.

### Ecosystem & workflows

-   [ ] **Virtual filesystems & richer Plugin SDK** — let plugins mount remote and virtual locations (SFTP, S3, WebDAV, cloud drives) as native browsable folders with full preview, search, and copy-queue support, plus richer sidebar widgets and batch actions.
-   [ ] **Encrypted vaults & local setup sync** — browse encrypted containers natively using the same zero-pagefile memory hygiene built for archive passwords, and optionally sync themes, workspaces, labels, and settings across your own machines through a synced folder or local peer — no cloud account required.
-   [ ] **First-class CLI & workspace automation** — script Glint from terminals and tools: open named workspaces or tiled pane groups, query the instant search index, inspect or edit marks, and run reproducible batch operations.

<details>
<summary><b>Shipped (0.10 – 1.3)</b></summary>

-   [x] **1.3**: Properties in Glint's own window, editing text in the preview, icons for single folders, a right-click menu you arrange, groups that fold, columns in your order, size on disk, names and folder sizes from Everything, themes that change with the time of day and the place, and Vietnamese
-   [x] **1.2**: files into open zip and 7z archives, Glint's own window for copies and deletes, the interface's language in Settings, the sound of videos that Windows can't play, AVIF without extensions, Windows' own menu for a folder's empty space, and names in the order of your region
-   [x] **1.1**: a Photos view, shortcuts of your own, folders with their Windows icons, phones and cameras over USB, and a portable Glint with instant search, `Win+E` and updates
-   [x] **1.0**: whole-window themes with a 92-theme gallery, plugins that say first what they may do, with a marketplace, Quick Look photo sorting and animated GIFs, `F7` / `Ctrl+Shift+S` / `Ctrl+Y` / `Ctrl+J`, smart `F2` rename suggestions, sidebar program pins and hover-expand, Brazilian Portuguese and Hebrew
-   [x] **0.27**: several folders tiled in one tab (mosaic & pinned groups), portable mode (`Glint-portable.zip`), rebuilt Settings
-   [x] **0.26**: Glint standing in for other programs' Open and Save dialogs
-   [x] **0.25**: fast native delete-by-rename and restore, Turkish and Polish
-   [x] **0.24**: larger text and interface scaling for 4K/5K, custom fonts and text weight, folder cover previews, offline Office/PSD/AI previews, customizable sidebar, Russian and Spanish
-   [x] **0.23**: interactive previews (search, go to line, table cell selection, Markdown outlines, native PDF text & OCR)
-   [x] **0.22**: compress to 7z / tar.zst with passwords, drop to add to zip/7z, unpaired-surrogate path safety, and `GlintIndex` service rename
-   [x] **0.21**: richer smart right-click menu and Windows' menu on hover beside Glint's
-   [x] **0.20**: everyday moves made easier (faster copies/moves, improved SMB shares, copy queue polish)
-   [x] **0.19**: smaller and simpler core
-   [x] **0.18**: localization framework with Chinese, German, and right-to-left Arabic
-   [x] **0.17**: a label, tags and a comment on every file and folder, XYplorer's brought along, and a sidebar that is all in sight
-   [x] **0.16**: a quieter window, right-click menus by importance, Hop mode, named workspaces, the basket's drawer, and a faster Time Machine
-   [x] **0.15**: Time Machine, rename by example, and File Lego
-   [x] **0.14**: quicker, sharper and lighter: Back that remembers searches, Flat view, matched checksums, and 11 MB less
-   [x] **0.13**: a right-click menu and a dock that know what you picked, and Settings reworked
-   [x] **0.12**: smaller and quieter, with what the move to a native window had stopped running again
-   [x] **0.11**: a window of its own (one bar, tabs in a rail, a dock) and one search for names and contents
-   [x] **0.10**: a native app in Rust and GPUI, with no web view

</details>

<details>
<summary><b>Shipped before 0.10</b></summary>

-   [x] Tabs and a dual-pane view
-   [x] A disk-usage map (treemap) from the index
-   [x] Thumbnails and a grid view
-   [x] Auto-update, with signed update packages
-   [x] Scoop and winget packages
-   [x] [The Microsoft Store](https://apps.microsoft.com/detail/9NQLRJ3HF1C9), signed by Microsoft
-   [x] Zip, 7z, RAR, cabinet and tar archives (compressed too) opened like folders, with their passwords
-   [x] Undo (`Ctrl+Z`) for copies, moves, renames, deletes and new items
-   [x] Quick search from anywhere (`Ctrl+Alt+F`), the tray, and starting with Windows
-   [x] Word, Excel, PowerPoint and font previews through Windows' previewers
-   [x] Comparing folders down through subfolders and by contents, with Sync
-   [x] The Recycle Bin as a place: restore with Undo, delete for good, empty
-   [x] Previews of Markdown, JSON and YAML trees with jq, workbooks, and every file's bytes
-   [x] Searching inside PDFs and Office documents
-   [x] Clean up
-   [x] Windows 11's Mica and your accent color, Windows' own context menu, marquee selection
-   [x] Plain words read as filters, and name searches ranked across every drive
-   [x] Previous versions, from Windows' shadow copies
-   [x] Tags

</details>

Missing something? [Open an issue](https://github.com/shadijhade/glint/issues/new/choose). If Glint saves you time, a star helps other people find it.

## Contributing

Bug reports, ideas and pull requests are welcome. [CONTRIBUTING.md](CONTRIBUTING.md) covers the setup, where things are in the code, and the checks. To report a security issue, see [SECURITY.md](SECURITY.md).

## Acknowledgments

-   [fd](https://github.com/sharkdp/fd), [pdu](https://github.com/KSXGitHub/parallel-disk-usage) and [ripgrep](https://github.com/BurntSushi/ripgrep), which do the heavy lifting and ship inside the app.
-   [GPUI](https://www.gpui.rs/) and [gpui-component](https://github.com/longbridge/gpui-kit), which draw Glint's window.
-   The tools Glint installs when a feature needs them, from FFmpeg and Difftastic to jaq and 7-Zip ([docs/tools.md](docs/tools.md)), and the crates it's built from ([THIRD_PARTY_CRATES.md](THIRD_PARTY_CRATES.md)).
-   [Everything](https://www.voidtools.com/) and [WizTree](https://diskanalyzer.com/), which showed that reading the MFT directly is the fast way, and [goz](https://github.com/mustafaahci/goz) and [everyfind](https://github.com/kyo5uke/everyfind), whose ideas the index service borrows.
-   [zoxide](https://github.com/ajeetdsouza/zoxide) for frecency, and macOS for Quick Look.

## License

MIT, see [LICENSE](LICENSE). The bundled ripgrep and fd, pdu's engine inside Glint, and the crates that read archives, keep their own licenses; see [THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md), and [THIRD_PARTY_CRATES.md](THIRD_PARTY_CRATES.md) for every crate in the app.
