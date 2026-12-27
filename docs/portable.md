# Portable mode

A portable Glint keeps everything in its own folder and registers nothing with Windows. Copy the folder to back Glint up, or to take it to another PC with its settings, pinned folders, tabs and tools. It runs beside an installed Glint, and neither touches the other's settings.

## Getting it

Download `Glint-portable.zip` from the [latest release](https://github.com/shadijhade/glint/releases/latest), unpack it into a folder of its own and start `Glint.exe`. Glint has to be able to write in that folder, so `C:\Program Files` isn't the place for it. The programs in the zip are the setup program's own.

**What makes a copy portable** is a file named `.portable` beside `Glint.exe`. What is in the file doesn't matter. `.portable.txt` counts too, which is what comes out when Windows hides extensions, and so does `data\glint.lock`, which the first start leaves there, so that your settings don't seem gone when the file is.

**The file does nothing beside a Glint that an installer looks after**: the setup program's, Scoop's and the Microsoft Store's. File Explorer's entries and Start with Windows would go on running such a copy, and Scoop puts every version in a new folder, which would leave `data` behind in the old one. Settings → About says so there.

**To bring over what an installed Glint has**, use **Export…** in its Settings → About, then **Import…** in the portable one's. That takes along its settings with your own commands, pinned folders, saved searches, connections, history and each folder's view, but not the open tabs, the plugins or what is in `marks.jsonl`. Four settings stay as they are, because they reach outside Glint's window: the quick search shortcut, **Use Glint in Open and Save dialogs**, **Keep running in the tray** and **Start with Windows**.

## What is in `data`

| Name | Holds |
| :--- | :--- |
| `state.json` | the settings, pinned folders, tabs, saved searches, the commands you added to the right-click menus, the plugins you allowed, and connections without their passwords |
| `marks.jsonl` | labels, tags and comments that can be written neither in their files nor beside them ([marks.md](marks.md)) |
| `tools\` | the tools Glint downloaded ([tools.md](tools.md)) |
| `plugins\` | the plugins you installed, made or put there ([plugins.md](plugins.md)) |
| `plugin-data\` | what plugins keep, such as the folders you picked for them |
| `imports\`, `xyplorer.json`, `marks-settled.json` | XYplorer import undo journals and following state, and the one-time 0.16 color-tag migration marker |
| `window.json`, `startup.json`, `updater.json` | where the window was, and other small things Glint remembers |
| `gallery-meta.bin`, `shares.json`, `themes.json`, `themes.tag`, `themes-whole\`, `plugin-market\`, `plugin-thumbnails\`, `plugin-engine\`, `plugin-agents\` | caches, made again when they are gone: the gallery dates, sleeping-NAS addresses, cached community themes, the plugin marketplace as it was seen last, the thumbnails that plugins drew, what Glint writes for the program that runs plugins, and the folders in which your own agents work for plugins |
| `panics.log` | the crash log |
| `glint.lock` | nothing: the Glint that saves here holds it open |

**Settings → About** shows where this folder is and opens it. You can copy it while Glint runs. The setup program's and Scoop's Glint show `%APPDATA%\com.shado.shadui-ripgrep` there, with `state.json`, `updater.json`, `plugins\` and `plugin-data\`. The rest of what they keep is in `%LOCALAPPDATA%\com.shado.shadui-ripgrep`. The Microsoft Store copy uses its own `com.shado.glint.store` folders instead ([msix/README.md](../crates/glint/msix/README.md)).

## Folders on another PC

A stick is `E:` on one PC and `F:` on the next, and your own folder has another name there. So a portable Glint saves a folder by what both PCs have:

-   **in Glint's folder**, wherever that is on the next PC;
-   **on the drive Glint is on**, whatever its letter is there. The drive is known by its serial number, and a network drive by its share. When you copy Glint's folder to another drive, these stay the old drive's, unless the old one was a stick and the new one has its letter;
-   **in your own folder**, such as `C:\Users\Alice`: the one of whoever is signed in there.

Pinned folders, tabs, history, saved searches, each folder's own view and the programs of your commands all follow. Any other folder stays as it is, on a PC that doesn't have it too. When the stick is `D:` at work, and you pinned both its `Work` and `D:\Work` of the PC at home, the two are one folder there, and Glint keeps the stick's.
A path inside a longer argument of a command is left as it is. **Export…** writes every path as this PC has it.

## What is different

-   **Start with Windows, File Explorer's *Open in Glint*, opening folders in Glint and Win+E** are greyed out. What an installed Glint set there stays as it is.
-   **Instant search** answers when an installed Glint has turned it on for your account ([instant-search.md](instant-search.md)). A portable Glint can't turn it on, update it or turn it off: the service runs from Program Files and starts with Windows, so it would stay on the PC when the folder is gone. Without it, fd finds the names and pdu measures the folders.
-   **Passwords of network shares, and those that plugins keep,** stay in Windows Credential Manager until you sign out of Windows, and are never in the folder. On another PC you type them again.
-   **Tools** are downloaded into `data\tools`. When a download fails, Glint doesn't turn to winget, which would install the tool on the PC.
-   **The quick search shortcut** is off until you choose one.
-   **Files opened from an archive**, and what Glint converts to show it, are in a folder of their own in `%TEMP%`, which Glint removes when it quits. A copy that you can still paste, that another program has open, or that Glint gave to a program's Open dialog after you quit it, stays until Glint quits there the next time.
-   **Updates**: Glint says when a new version is out. Quit it, and unpack the new `Glint-portable.zip` over its folder. `data` isn't in the zip, so it stays.

Windows still remembers the files and folders you opened, in its recent items and in Glint's Jump List, as it does for any program.

## Two at once

-   **Beside an installed Glint**, each has its own window, settings and tray icon. The portable one's says *Glint (portable)*.
-   **Windows has one sign-in to a server for all programs.** When you remove or change a network connection in one Glint, the other one is signed out too, until you start it again.
-   **The same folder opened twice**, from another PC or another Windows session: the Glint that started first saves. The other one says that its changes won't be saved, and leaves the settings, tabs and pinned folders as they are. Labels, tags and comments are kept from both. What it put in `%TEMP%` goes the next time Glint quits there.
-   **In OneDrive, Dropbox or another folder that syncs**, two PCs can't see that Glint is open on both, and the settings saved last win. Quit Glint on one PC before you start it on the other.
-   **To eject the drive Glint runs from**, quit Glint first.
