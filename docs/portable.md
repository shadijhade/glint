# Portable mode

A portable Glint keeps everything in its own folder and leaves the PC as it is, unless you turn on something there that needs more ([below](#on-each-pc)). It can do what an installed Glint can. Copy the folder to back Glint up, or to take it to another PC with its settings, pinned folders, tabs and tools. It runs beside an installed Glint, and neither touches the other's settings.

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
| `recent.jsonl` | the files you used lately, by the paths they have on that PC, for Recent, while Settings → History → *Remember recent files* is on |
| `tools\` | the tools Glint downloaded ([tools.md](tools.md)) |
| `plugins\` | the plugins you installed, made or put there ([plugins.md](plugins.md)) |
| `plugin-data\` | what plugins keep, such as the folders you picked for them |
| `imports\`, `xyplorer.json`, `marks-settled.json` | XYplorer import undo journals and following state, and the one-time 0.16 color-tag migration marker |
| `window.json`, `startup.json`, `updater.json` | where the window was, and other small things Glint remembers |
| `gallery-meta.bin`, `shares.json`, `themes.json`, `themes.tag`, `themes-whole\`, `plugin-market\`, `plugin-thumbnails\`, `plugin-engine\`, `plugin-agents\` | caches, made again when they are gone: the gallery dates, sleeping-NAS addresses, cached community themes, the plugin marketplace as it was seen last, the thumbnails that plugins drew, what Glint writes for the program that runs plugins, and the folders in which your own agents work for plugins |
| `panics.log` | the crash log |
| `pcs.json` | what you turned on for each PC ([below](#on-each-pc)). The PCs are in it as digests, not by name |
| `glint.lock` | nothing: the Glint that saves here holds it open |

**Settings → About** shows where this folder is and opens it. You can copy it while Glint runs. [data-folder.md](data-folder.md) says where the other copies of Glint have theirs, and how to move it.

## Folders on another PC

A stick is `E:` on one PC and `F:` on the next, and your own folder has another name there. So a portable Glint saves a folder by what both PCs have:

-   **in Glint's folder**, wherever that is on the next PC;
-   **on the drive Glint is on**, whatever its letter is there. The drive is known by its serial number, and a network drive by its share. When you copy Glint's folder to another drive, these stay the old drive's, unless the old one was a stick and the new one has its letter;
-   **in your own folder**, such as `C:\Users\Alice`: the one of whoever is signed in there.

Pinned folders, tabs, history, saved searches, each folder's own view and the programs of your commands all follow. Any other folder stays as it is, on a PC that doesn't have it too. When the stick is `D:` at work, and you pinned both its `Work` and `D:\Work` of the PC at home, the two are one folder there, and Glint keeps the stick's.
A path inside a longer argument of a command is left as it is. **Export…** writes every path as this PC has it.

## On each PC

These reach outside Glint's folder. Glint remembers them for each PC and each account there, so what you turn on at home changes nothing at work.

-   ***Open in Glint* on File Explorer's menu, opening folders in Glint, and Win+E** ([explorer-integration.md](explorer-integration.md)) work while Glint runs. It adds its entries when it starts and takes them out when it quits, and folders then open as they did before. If Glint can't quit properly, because its process is ended or the drive is pulled out, the entries stay until you sign out of Windows or start Glint there again.
-   **Start with Windows** starts Glint from where it is. When the folder has moved, start it once from the new place. Of several portable copies with it on, the one that ran last starts.
-   **Instant search** is a service that Glint puts in Program Files, with your approval as administrator ([instant-search.md](instant-search.md)). It removes itself about two hours after Glint's folder is deleted. Where the folder is on a USB stick or a network drive, which the service can't look into, it goes after a week in which Glint didn't use it. When an installed Glint has turned it on already, the portable one uses it and leaves turning it off to the installed one.
-   **Everything**, where it runs on a PC, can stand in for that service: **Settings → Instant search → Search with Everything** needs no administrator and leaves nothing behind ([more](instant-search.md#with-everything)).
-   **Keep passwords on this PC**, in Settings → About, is for the passwords of network shares and those that plugins keep. They are in Windows Credential Manager, never in the folder. Without this, Windows forgets them when you sign out. On another PC you type them again.

**To leave a PC**, turn off *Start with Windows* and *Keep passwords on this PC*, turn off instant search where Glint turned it on, and quit Glint. If you only delete the folder, the service removes itself, and the entry for *Start with Windows* stays, with nothing left to start.

## What is different

-   **Tools** are downloaded into `data\tools`. When a download fails, Glint doesn't turn to winget, which would install the tool on the PC.
-   **The quick search shortcut** is off until you choose one.
-   **Files opened from an archive**, and what Glint converts to show it, are in a folder of their own in `%TEMP%`, which Glint removes when it quits. A copy that you can still paste, that another program has open, or that Glint gave to a program's Open dialog after you quit it, stays until Glint quits there the next time.
-   **Updates** come in by themselves, as in an installed Glint, and only the program's own files in Glint's folder change. On a stick or a network drive they wait for **Restart now**, so that nothing is being written when you quit Glint to take the stick out. You can always update by hand as well: quit Glint, and unpack the new `Glint-portable.zip` over its folder. `data` isn't in the zip, so it stays. A portable Glint from before 1.1 is updated only that way.

Windows still remembers the files and folders you opened, in its recent items and in Glint's Jump List, as it does for any program.

## Two at once

-   **Beside an installed Glint**, each has its own window, settings and tray icon. The portable one's says *Glint (portable)*. When both open the folders of File Explorer, the portable one does while it runs.
-   **Windows has one sign-in to a server for all programs.** When you remove or change a network connection in one Glint, the other one is signed out too, until you start it again.
-   **The same folder opened twice**, from another PC or another Windows session: the Glint that started first saves. The other one says that its changes won't be saved, and leaves the settings, tabs and pinned folders as they are. Labels, tags and comments are kept from both. What it put in `%TEMP%` goes the next time Glint quits there.
-   **In OneDrive, Dropbox or another folder that syncs**, two PCs can't see that Glint is open on both, and the settings saved last win. Quit Glint on one PC before you start it on the other.
-   **To eject the drive Glint runs from**, quit Glint first.
