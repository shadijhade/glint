# Plugins

A plugin adds to Glint what Glint doesn't have: commands in the right-click menus, previews and thumbnails of more kinds of files, columns and marks in the list, answers in `Ctrl+K`, and pages of its own in the sidebar. Press `Ctrl+K` and type "plugin marketplace" to see what there is.

This page says how plugins work in Glint. The marketplace, all plugins in it and what whoever makes one needs are in a repository of their own, [glint-plugins](https://github.com/shadijhade/glint-plugins):

-   [The guide](https://github.com/shadijhade/glint-plugins/blob/master/GUIDE.md): from nothing to a plugin in the marketplace, step by step
-   [Recipes](https://github.com/shadijhade/glint-plugins/blob/master/RECIPES.md): small plugins that work, to take parts from
-   [Everything a plugin can do](https://github.com/shadijhade/glint-plugins/blob/master/REFERENCE.md): `plugin.json`, the module `glint`, rights and limits

## The marketplace

**Install** shows what a plugin adds and what it may do, and takes it from the marketplace. **Updates** has the new versions: one that wants no more than before is installed at a press, and one that wants more asks again. Every plugin there is open source, and somebody has read its code. **Community** stands on those that Glint's own makers didn't write.

The marketplace is a list on GitHub Pages, and each version of a plugin is a file of a release at GitHub. Glint checks what it downloads against the SHA-256 in the list, and throws away what doesn't match. It asks for the list when you open the marketplace, and once a day while you have a plugin from there, so that it hears of new versions and of plugins that were taken back. A plugin that does harm is taken back: Glint stops running it and says why. No account is needed, and nothing about you is sent. GitHub counts how often a file was downloaded, which is the number of installs.

## Making one

**Make a plugin** in `Ctrl+K` asks for a name and what it begins with, and writes a small plugin that works. **Open the code** on its page opens it in your editor. Glint takes each change as soon as a file is saved, and says what is wrong with the file and the line. **Send it in…** looks at all of it as the marketplace does, and opens the form that brings it there.

A plugin of your own is a folder in Glint's plugins folder: **Open its folder** on its page leads there. It is `%APPDATA%\com.shado.shadui-ripgrep\plugins`, `data\plugins` in the folder of a portable Glint ([portable.md](portable.md)), or `plugins` in the data folder that you chose ([data-folder.md](data-folder.md)). A folder that you copy there is a plugin too.

## What holds a plugin back

The code of a plugin runs in a process of its own, which can reach no file, no program and no server. It asks Glint for each thing, and Glint gives what the plugin's rights allow. `plugin.json` names them, each with a reason, and you see them before you agree:

-   **Files**: those that you choose the plugin for, those in the folders that you open, those that you pick for it, or a place that it names. Glint opens a file first and then looks where it is, so that no link leads out of what is allowed. Glint's own data is never within it.
-   **What it writes** is a new file beside what you chose, or one that you gave it. It writes no programs, libraries or shortcuts, nor what an agent such as Claude Code reads by itself in every folder below, such as `.env` or `opencode.json`. A script gets Windows' mark for what came from the internet.
-   **Moving, renaming and recycling** are only suggested. Glint shows each step, you agree, and `Ctrl+Z` takes it back.
-   **Servers**: those that it names, by HTTPS, those that you add, or the devices in your network, such as a phone or a printer.
-   **Programs**: those that it names. **A program can do whatever you can**, so nothing holds back a plugin that starts any, and Glint says so. Allow such a one only when you trust who made it.
-   **How Glint looks**: it can change that, and save themes.
-   **Your own agent**: Claude Code, Gemini CLI or opencode can work on the plugin's page. That uses your account, and costs what it costs there. Glint starts an agent only after you have pressed something on the page, ten times at most for one press. The agent gets the tools of the page and none of its own: no files, no programs, nothing from the web. The plugin reads what it answers. An agent that you connect to the page yourself keeps its own tools. opencode's free models can't be used here, as they answer only while opencode has its own tools.

**A plugin that Glint's own makers wrote can have a program for its code**, in place of code that the engine runs. Nothing shuts a program in: it runs as you do, like any program on your PC. So Glint starts none unless Glint's makers signed it, with the key that Glint's updates are signed with, for that plugin and that version of it. A plugin of anybody else that names a program is no plugin to Glint, wherever it came from: its page says so, and nothing of it runs. What Glint does for such a plugin still goes by the rights that you agreed to.

What you agreed to is kept on this PC, or in the folder of a portable Glint. It isn't in the settings you export. When a plugin wants more later, Glint asks again. Passwords that a plugin keeps are in Windows Credential Manager, locked with your sign-in to Windows. Plugins don't run when you start Glint as administrator. Where User Account Control is off, all programs run as administrator, and plugins do run: Glint starts what they run with the rights of an ordinary program.

## A plugin without code

A plugin can also bring scripts or programs along, and only name the lines that start them. A command that you want for yourself alone needs no plugin at all: **Settings → Right-click menu** takes one as it is ([features.md](features.md)).

[`plugins/picture-tools`](plugins/picture-tools) is a whole plugin of this kind: two files, which put **Resize to half** in the menu of pictures.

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

To try it, open the plugins folder with **Plugins folder**, at the foot of the marketplace's sidebar, copy the folder `picture-tools` into it, and right-click a picture. The Microsoft Store's copy of Glint has its data elsewhere, and **Plugins folder** takes you there too.

### Its `plugin.json`

UTF-8, at most 256 KB. A plugin of this kind has these keys:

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
| `scope` | `items` for the menu of files and folders, `folders` for the menu of a folder itself (its empty space, or its place in the sidebar), `both` for both. Without it, `both`, and `items` for a command that is for files: one with `types`, or with `files` for `kinds` |
| `kinds` | `files`, `folders` or `any`: which items it is for. Without it, `any`. A command with `types` is for files alone unless this says `any`: then it is for folders too |
| `repeat` | `once` starts the program once for everything selected, `each` once for each item, up to 100. Without it, `once` |
| `icon` | The name of a sign at [lucide.dev](https://lucide.dev/icons), such as `image` or `wrench`. One that the sign had there before works too. Without it, `terminal` |

Glint passes over keys it doesn't know. All others are in [the reference](https://github.com/shadijhade/glint-plugins/blob/master/REFERENCE.md#pluginjson).

### The command line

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

### What you are asked

A program that a plugin starts can do whatever you can: change and delete your files, and use the internet. **Asking is not a sandbox.** Nothing holds a plugin back once it is allowed, so allow one only when you trust where it comes from.

The first time you choose a command of a plugin, Glint shows every line the plugin can run and where its files are, and says when some of them came from the internet. It goes by the mark Windows puts on downloads, which what comes out of a downloaded archive has too when Glint or File Explorer extracts it. What you drag or paste into Glint out of a zip that is open in File Explorer has none. **Look at its files** opens the folder. **Allow and run** allows the whole plugin, as it is then: before each run Glint reads every file in the folder, and when one was changed, added, renamed or removed, it asks again.

For whoever writes one, that means:

-   **Write nothing into the plugin's folder.** A log or a cache there has Glint ask each time. Python puts a `__pycache__` beside the modules a script imports: start it with `-B`.
-   **Keep it small.** A folder with more than 2,000 files and folders or 512 MB in it doesn't run. A Node tool is best made into one file, without its `node_modules`.
-   **It can be a repository.** The `.git` in the plugin's folder isn't read. A folder in the plugins folder whose name starts with a dot is no plugin.
-   **It can be a link** to the folder you write it in. Uninstalling Glint without **Keep my Glint data** takes only the link away.

What you allowed is kept on this PC, or in the folder of a portable Glint, which takes it along to another PC. It isn't in the settings you export. In a window from **Open in new window** it holds until that window closes.

Plugins don't run when you start Glint as administrator, since what they start would be one too. Where User Account Control is off, all programs are, and plugins do run: what Glint starts for them gets the rights of an ordinary program. So it doesn't change what only administrators may, such as Program Files, and it can't ask Windows for more. That is no protection from one that means harm, as all your other programs are administrators there. Git would take a repository that belongs to the administrators for a stranger's then, so Glint tells it that it is yours.

## How plugins run

For whoever works on Glint.

-   **The engine** is [Deno](https://deno.com), a program of 42 MB that Glint downloads with the first plugin that has code, as it does its other [tools](tools.md). Glint uses no other copy of it.
-   **A process for each plugin** (`crates/glint-core/src/plugins/running.rs`) is started by the first thing that somebody wants of it, and ended two minutes after the last. Deno starts without any right but to read the plugin's folder. The process is in a job that gives it 1 GB of memory and no processes of its own, and that ends it with Glint. Lines of JSON go to and fro (`talk.rs`).
-   **A program in place of the engine** (`crates/glint-core/src/plugins/native.rs`) is what `"native": { "exe": …, "sig": … }` in `plugin.json` names: an `.exe` in the plugin's folder, and its minisign signature. Before each start Glint reads all of it and checks it against the key of the updates (`crates/glint-index/update-pubkey.txt`). The signature's trusted comment has `file:<id>/<exe>@<version>` and no `version:`, so a signature of an update is never one of a plugin's program, nor the other way around. What starts is a copy of the checked bytes in Glint's own data (`plugin-engine\native\<hash>`), alone in its folder and held open until it runs: a program in the plugin's folder would load whatever lies beside it. It gets the same bare environment and the same job as Deno, and talks to Glint in the same lines of JSON, so everything it shows or changes goes through the plugin's rights. Nothing has to be downloaded for it. `node scripts/sign-plugin.mjs <the plugin's folder>` signs one with the update key, and writes the signature into its `plugin.json`. `crates/glint-plugin` is such a program's side of the conversation, as `plugin-sdk` is a script's: the pages, the columns, marks, thumbnails and searches, all that a plugin asks Glint for, the agents' tools, and the plugin's own words in each language. Its `test` stands in for Glint in the tests of every plugin. The Theme Studio (`crates/glint-studio`), Data Peek, Font Desk, Git, Mail Desk, Media Desk, Media Info, Models, PDF Desk, Photo Facts, Picture Workshop, Programs, Projects, Servers & Buckets, Tidy and Twins (`crates/plugins`) are such programs.
-   **The module `glint`** (`crates/glint-core/plugin-sdk`) is what a plugin imports. It takes away what is Deno's own and asks Glint for everything. Glint has it inside, and writes it to its data for Deno to read. `npm run test:plugins` runs its tests, and `glint-plugins` has a copy in `sdk/`.
-   **Rights** are checked in Rust, beside each thing that Glint does for a plugin (`files.rs`, `net.rs`, `programs.rs`, `plans.rs`), and not in the module.
-   **A page** comes as data (`crates/glint-model/src/plugins/page.rs`), and Glint draws it (`crates/glint-views/src/plugins/page.rs`). So it looks like Glint, works with the keyboard and a screen reader, and turns about in Arabic. A right click on a row, a tile or a file there opens a menu (`page/menu.rs`): first what the plugin has for it, then what Glint has for every file and folder. Only the code says which item a row is of. So Glint opens and shows none that the plugin has no right to, and never a program.
-   **Thumbnails** (`thumbnails.rs`) are asked for where a file is in sight in the grid, two at a time. What a plugin has drawn is kept in Glint's data, 128 MB for each plugin at most, until the file or the plugin is another, or a page of the plugin has all of them drawn anew (`renewThumbnails`). A file that it has nothing for shows what it would show without the plugin. A plugin that may read what is shown and also what lies beside it can go by other files too, such as the one with the colors of a model. Glint can't tell when those change, so it doesn't keep such a picture on the disk. It has it drawn again when the folder is opened again, with `F5`, and when you come back to a folder that has changed meanwhile.
-   **Your own agents**, such as Claude Code, work on a page that has tools for them (`crates/glint-core/src/plugins/agents.rs`). An agent runs `Glint.exe agent <the plugin's id>` as its MCP server, which finds its way to Glint over a named pipe that only you can open. `agents/table.rs` has the agents that Glint starts itself. Each of them gets the tools of the page and none of its own. Claude Code and opencode don't read your settings then: Glint gives them what those say of the model, the account, the way out through a company's network and what others may hear of you, and nothing else. Gemini CLI does read yours, and it is told that the instructions in your `GEMINI.md` are for other work. opencode 1 and opencode 2 are two programs with one name. So Glint asks it for its version first, and starts each in its own way (`agents/opencode.rs` from 1.14.23, `agents/opencode2.rs` from 2.6.7). Version 2 begins after two seconds, whether the tools are there by then or not, but it remembers those of a server that it has started with the same words before. So the ticket that lets this one agent in to Glint isn't among these, but in its environment. When a model doesn't answer, opencode tries again, or waits for as long as the provider says. Version 1 tells only its log, and version 2 whoever has started it. Glint ends it after three minutes, or at once where a usage limit is reached or the next try is further away than that.
-   **`plugin.json`** is read by `crates/glint-model/src/plugins.rs`, and also by the module when it checks a plugin (`plugin-sdk/check/manifest.js`). `plugin-sdk/test/manifests.json` has examples that both have to judge alike.
-   **The marketplace** is `crates/glint-core/src/plugins/market.rs` and `crates/glint-views/src/dialogs/plugin/market.rs`.

A debug build takes another engine and another marketplace from its environment: `GLINT_PLUGIN_ENGINE` is the path of a `deno.exe`, and `GLINT_PLUGIN_MARKET` the address of a marketplace, such as the one that `deno task serve` in `glint-plugins` has at `http://localhost:8790/`. The tests that need Deno are ignored without it: `cargo test -p glint-core --lib -- --ignored plugins`. `GLINT_PLUGIN_NATIVE_KEY` is a public key that a debug build trusts for the programs of plugins in place of the one of the updates: `node scripts/sign-plugin.mjs <the plugin's folder> --dev` signs with a key of your checkout's own and prints its public half. A release build reads none of these.
