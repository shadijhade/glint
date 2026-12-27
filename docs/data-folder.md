# Glint's data folder

Glint saves your settings, pinned folders, tabs, plugins, downloaded tools and caches in its data folder. **Settings → About → Data folder** says where that is and opens it.

| Copy | Its data |
| :--- | :--- |
| The setup program's, Scoop's | `%APPDATA%\com.shado.shadui-ripgrep` and `%LOCALAPPDATA%\com.shado.shadui-ripgrep`, or a folder of your choice |
| [Portable](portable.md) | `data` in its own folder, always |
| The Microsoft Store's | its own `com.shado.glint.store` folders, which only it can see ([msix/README.md](../crates/glint/msix/README.md)). There is no row for them in Settings |

[portable.md](portable.md#what-is-in-data) lists the files. Of the two usual folders, the roaming one has `state.json`, `updater.json`, `plugins\` and `plugin-data\`, and the local one has the rest. A folder of your choice has all of it in one, just as a portable Glint's `data` does.

## Another folder

**Change…** in that row asks for a folder, on any drive or on a server. Glint copies its data there, starts again and uses the new folder from then on. When the folder you pick has other things in it, the data goes into a folder named `Glint data` in there.

-   **Until the copy is whole, nothing changes.** Stop it, or pull the drive out, and Glint goes on with the old folder. While Glint starts again, it copies what has changed in the meantime.
-   **The old data stays** until you delete it. Glint offers that once it has started from the new folder, and Settings → About has a row for it. It goes to the Recycle Bin where Windows has one.
-   **When the folder has data of Glint's already**, from before Windows was installed again for example, you choose: use what is there, or replace it with a copy of what this Glint has.
-   **To go back**, press **Change…** and then **Use the usual folder**.

Not every folder will do. Neither the new one nor the old one can be inside the other, a folder that another Glint uses is taken, and Scoop deletes the one it installed Glint in with every update.

## A PC that forgets

Some PCs put drive C: back as it was at every restart, as in schools and internet cafés. A Glint that is installed on another drive, with its data there too, has all of it again: it writes down where its data is in `data-folder.json`, in `%LOCALAPPDATA%\com.shado.shadui-ripgrep`, and also beside `Glint.exe` when that is on another drive. By then Windows has forgotten Glint's shortcuts, Start with Windows and the rest that the setup program told it, so a [portable Glint](portable.md) on that drive does just as well.

## When the folder isn't there

Its drive can be unplugged, or its server off. Glint then starts with its default settings, saves nothing, and asks whether to start again once the folder is there, to use the usual folder, or to go on without it. A start with Windows waits up to a minute and a half for the folder first, as drives and servers can be later than you are.

## Before you choose one

-   **Whoever can write in the folder can change what Glint runs**: your plugins, your own commands and the downloaded tools are in it. A new folder gets the rights of the one it is in, so on a drive that others use too, put it where only you can write. `%APPDATA%` is such a place, the root of a second drive often isn't.
-   **Passwords aren't in it.** They stay in Windows Credential Manager on this PC.
-   **Two PCs can share a folder on a server, one at a time.** The Glint that started first saves. The other one says that its changes won't be saved. In a folder that OneDrive or Dropbox syncs, two PCs can't see each other, and what was saved last wins.
-   **On a server, Windows may ask** before it starts an update of Glint, because the setup program is in the folder too. So an update waits for **Restart now** there.
-   **The uninstaller keeps your data**, wherever it is, unless you clear *Keep my Glint data* on its first page. Then it deletes what is Glint's in the usual folders and in the one you chose, for good, and leaves everything else that is in there.

## Where it is in the code

-   `crates/glint-core/src/data_folder.rs`: what the rest asks, and the order of a move. `data_folder/home.rs`: the usual folders, `data-folder.json` and which names are Glint's. `copying.rs`: the copy, in two goes. `uninstall.rs`: what the uninstaller asks. `lock.rs`: `glint.lock`, which the Glint that saves holds open.
-   `crates/glint-ui/src/data_folder/`: the rows in Settings → About and the dialog.
-   `crates/glint-explorer/src/platform/restart.rs`: starting again.
