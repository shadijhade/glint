# Plugins

A plugin is a folder with a `plugin.json` in it. It adds commands to the right-click menus and to `Ctrl+K`, and brings the scripts or programs they run along with it. A command you want for yourself alone needs no plugin: **Settings → Right-click menu** takes one as it is ([features.md](features.md)). A plugin is for a command that comes with files of its own, or that you want to give to somebody.

Commands are all a plugin adds. It has no previews, columns or folders of its own.

## The smallest one

[`plugins/picture-tools`](plugins/picture-tools) is a whole plugin: two files, which put **Resize to half** in the menu of pictures.

```json
{
  "name": "Picture tools",
  "commands": [
    {
      "label": "Resize to half",
      "types": ["png", "jpg", "jpeg", "bmp"],
      "run": "powershell.exe -NoProfile -ExecutionPolicy Bypass -File {plugin}/half.ps1 {paths}"
    }
  ]
}
```

To try it:

1. Open the plugins folder: **Settings → Right-click menu → Plugins folder → Open**. It is `%APPDATA%\com.shado.shadui-ripgrep\plugins`, or `data\plugins` in the folder of a portable Glint ([portable.md](portable.md)), and Glint makes it when it isn't there. The Microsoft Store's copy of Glint has its data elsewhere, and **Open** is meant to take you there too (*not yet tried with the Store's copy*).
2. Copy the folder `picture-tools` into it.
3. Right-click a picture. A menu has the plugins as they were read last, which happens for each menu and each time you come back to the window: if a new one isn't there yet, open the menu again.

A plugin with one command for what you right-clicked adds a row, and one with several adds a submenu with the plugin's name. Settings lists the folders there, up to 100 of them by name, each with its commands or with what is wrong in its `plugin.json`.

## `plugin.json`

UTF-8, at most 256 KB. A plugin has these keys:

| Key | |
| :--- | :--- |
| `name` | What it is called. Without it, as its folder is |
| `commands` | Its commands, 1 to 50, in the order the menu has them |

And a command these. `label` and `run` have to be there:

| Key | |
| :--- | :--- |
| `label` | What its row says: up to 80 characters, and no other command of the plugin has the same |
| `run` | The command line, below |
| `types` | The extensions it is for, such as `["png", "jpg"]`: what comes after the last dot of a name, so `gz` and not `tar.gz`. A name whose only dot is its first character, such as `.gitignore`, has none. It is in the menu when all the items are files with one of them |
| `scope` | `items` for the menu of files and folders, `folders` for the menu of a folder itself (its empty space, or its place in the sidebar), `both` for both. Without it, `both`, and `items` for a command with `types` |
| `kinds` | `files`, `folders` or `any`: which items it is for. Without it, `any`. A command with `types` is for files alone, whatever this says |
| `repeat` | `once` starts the program once for everything selected, `each` once for each item, up to 100. Without it, `once` |
| `icon` | `terminal`, `code`, `folder`, `file`, `play`, `wrench`, `git`, `globe`, `archive` or `star`. Without it, `terminal` |

Glint passes over keys it doesn't know.

## The command line

`run` is written as a command in Settings is: a program, then up to 32 arguments with spaces between them, and quotes around one with a space in it. In JSON a quote is `\"` and a backslash `\\`. Glint starts the program itself, with no shell in between, in the folder the command is for.

| Token | What it becomes |
| :--- | :--- |
| `{plugin}` | the plugin's folder |
| `{path}` | the first item |
| `{paths}` | every item, an argument each |
| `{folder}` | the folder itself, when the command is for one, or the folder the items are in |
| `{parent}` | the folder the first item is in |
| `{name}` | the first item's name |
| `{names}` | every item's name, an argument each. An item from another folder, as in search results, has its whole path, and so has a folder the command is for |

A token needs no quotes: `{plugin}/half.ps1` is one argument, whatever spaces are in the folder's path. `{{` and `}}` are a brace each.

Whoever allows a plugin has to see all of what it runs. So `run` can have no characters that don't show, such as a non-breaking space, no more than 8 spaces in a row, and no more than 2,000 characters. Nor can it name what Glint doesn't read in the plugin's folder before each run: the folder's `.git`, and a second stream of a file (`{plugin}/notes.txt:pack.exe`).

-   **The plugin's own files** are at `{plugin}/…`, with forward slashes, which need no doubling in JSON. The program can be one of them: `{plugin}/pack.exe {paths}`, or a script of Command Prompt's, `{plugin}/pack.cmd {paths}`. Any other program is found on the `PATH`, or by its whole path.
-   **PowerShell** gets a script and its arguments with `-File`, as above. After `-Command` it would read a `'` or a `$` in a name as a part of the script. `-ExecutionPolicy Bypass` is there because Windows PowerShell runs no scripts until it is told to.
-   **Command Prompt** reads all that follows `cmd.exe /C` by rules of its own. The way to a script needs backslashes there, and quotes when the script's own name has a space in it: `"cmd.exe /C \"{plugin}\\make list.cmd\" {folder}"`. In a network folder (`\\…`) it starts in Windows' own folder instead, for a `.cmd` file too, and Glint doesn't start a line there that has none of `{path}`, `{paths}`, `{folder}` and `{parent}`. Give the script `{folder}`, and let it begin with `pushd "%~1"`.

A console program has a window of its own, which closes when the program ends, and Glint shows nothing of what it says. A script that has something to say waits for a key before it ends, as the example does when a picture can't be read.

## What you are asked

A program that a plugin starts can do whatever you can: change and delete your files, and use the internet. **Asking is not a sandbox.** Nothing holds a plugin back once it is allowed, so allow one only when you trust where it comes from.

The first time you choose a command of a plugin, Glint shows every line the plugin can run and where its files are, and says when some of them came from the internet. It goes by the mark Windows puts on downloads, which files that Glint itself took out of an archive don't have. **Look at its files** opens the folder. **Allow and run** allows the whole plugin, as it is then: before each run Glint reads every file in the folder, and when one was changed, added, renamed or removed, it asks again.

For whoever writes one, that means:

-   **Write nothing into the plugin's folder.** A log or a cache there has Glint ask each time. Python puts a `__pycache__` beside the modules a script imports: start it with `-B`.
-   **Keep it small.** A folder with more than 2,000 files and folders or 512 MB in it doesn't run. A Node tool is best made into one file, without its `node_modules`.
-   **It can be a repository.** The `.git` in the plugin's folder isn't read. A folder in the plugins folder whose name starts with a dot is no plugin.
-   **It can be a link** to the folder you write it in. Take the link away before you uninstall Glint with **Delete the application data** ticked: that empties the folder it leads to.

What you allowed is kept on this PC, or in the folder of a portable Glint, which takes it along to another PC. It isn't in the settings you export. In a window from **Open in new window** it holds until that window closes. Plugins don't run while Glint runs as administrator, since what they start would be one too.

## Sharing one

A plugin is its folder: zip it, or put it in a repository. Glint has no list of plugins and doesn't download any. Whoever gets one from you copies it into their plugins folder, and is asked as you were.
