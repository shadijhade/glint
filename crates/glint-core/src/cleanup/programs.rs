//! What belongs to installed programs, which Clean up never offers: a program that loses a part stops working, and only
//! installing it again brings the part back.
//!
//! What tells a project's junk says nothing there. VS Code keeps its own code in a folder `out` beside a
//! `package.json`, npm is itself a package with a `node_modules` in it, and PostgreSQL doesn't start without the empty
//! folders in its data. So a program's parts are told by where they are, and in any other place by a file beside or
//! above them that only programs have.

use crate::fsx::lowercase;
use std::collections::HashMap;
use std::ffi::OsString;
use std::path::Path;

/// Folders that programs are installed in or keep their data in. By name, as each drive can have its own.
pub(super) const PLACES: &[&str] = &[
    "Program Files",
    "Program Files (x86)",
    "ProgramData",
    "WindowsApps",
    "XboxGames",
    "steamapps",
];

/// Windows' own folders beside `C:\Windows`, empty on most PCs. An update of April 2025 made `inetpub` to close a hole
/// that is open again without it, and where the web server is on, the sites in it are the ones that it serves.
const BESIDE_WINDOWS: &[&str] = &["inetpub", "PerfLogs"];

/// Folders of installed packages. Those of a project are junk as a whole, so a scan only gets to what is in one where
/// it's a tool's: npm in the folder of Node.js, and what `npm install -g` and `pip install` put beside it.
const PACKAGES: &[&str] = &["node_modules", "site-packages"];

/// What only the folder of an installed program has in it, or the folder of its data. Uninstallers do so too: see
/// [`is_uninstaller`].
const MARKS: &[&str] = &[
    // Programs built on Chromium, such as every one made with Electron.
    "icudtl.dat",
    // An extension of VS Code, or of an editor made from it.
    ".vsixmanifest",
    // Databases: PostgreSQL's, and MySQL's and MariaDB's, where an empty folder is a database with no tables yet.
    "PG_VERSION",
    "ibdata1",
    // MinIO's storage, where an empty folder is a bucket.
    ".minio.sys",
    // A git repository without a checkout. Its `refs` is empty once they are packed, and git needs it.
    "packed-refs",
];

/// Folders where many things lie side by side: a stray uninstaller in one says nothing of the rest. The sites in the
/// last two are a person's own, though the web server around them (XAMPP, Laragon) is a program.
const SHARED: &[&str] = &["Desktop", "Documents", "Downloads", "Temp", "htdocs", "www"];

/// Whether the lowercase `path` is in a place that is only programs': where they are [`installed`], or [`in_app_data`].
pub(super) fn own(path: &str) -> bool {
    installed(path) || in_app_data(path)
}

/// Whether the lowercase `path` is where programs, tools or their packages are installed.
pub(super) fn installed(path: &str) -> bool {
    let parts: Vec<&str> = path.split('\\').collect();
    let above = parts.split_last().map_or(&[][..], |(_, above)| above);
    let is_place = |part: &&str| {
        PLACES
            .iter()
            .chain(BESIDE_WINDOWS)
            .any(|place| part.eq_ignore_ascii_case(place))
    };
    parts.iter().any(is_place)
        || above.iter().any(|part| PACKAGES.contains(part))
        // The second is Go's packages: a build takes files out of them, such as a site's `dist`.
        || parts
            .windows(3)
            .any(|three| matches!(three, ["appdata", "local", "programs"] | ["go", "pkg", "mod"]))
        || parts.windows(2).any(|two| matches!(two, ["scoop", "apps" | "persist"]))
        || is_tools_own(&parts)
}

/// Whether a path of these lowercase `parts` is a tool's own folder in a profile, or in one: `.vscode` with the
/// extensions, `.bun`, `.cargo`. The worktrees that agents work in there are projects like any other
/// (`.codex\worktrees`, `.claude-worktrees`).
fn is_tools_own(parts: &[&str]) -> bool {
    let [_, "users", _, tool, below @ ..] = parts else {
        return false;
    };
    let worktrees = tool.ends_with("worktrees") || below.first() == Some(&"worktrees");
    tool.starts_with('.') && !worktrees
}

/// Whether the lowercase `path` is in a profile's `AppData`, where programs keep what they need. What is in its `Temp`
/// isn't: that is the folder for what can go.
pub(super) fn in_app_data(path: &str) -> bool {
    let mut parts = path.split('\\');
    if !parts.any(|part| part == "appdata") {
        return false;
    }
    let in_temp = parts.next() == Some("local") && parts.next() == Some("temp") && parts.next().is_some();
    !in_temp
}

/// Tells what is part of a program installed anywhere else, by what lies beside and above it. One serves a whole scan:
/// thousands of items share the same few folders, and each folder is read once.
#[derive(Default)]
pub(super) struct Programs {
    /// By a folder's lowercase path, whether what is in it is a program's.
    known: HashMap<OsString, bool>,
}

impl Programs {
    /// Whether the item at `path` is part of a program: whether the folder it's in is a program's.
    pub(super) fn hold(&mut self, path: &Path) -> bool {
        path.parent().is_some_and(|folder| self.claim(folder))
    }

    /// Whether `folder` is a program's: that program's own folder, or one below it.
    pub(super) fn claim(&mut self, folder: &Path) -> bool {
        let mut asked = Vec::new();
        let mut claimed = false;
        for folder in folder.ancestors() {
            let key = lowercase(folder.as_os_str());
            let said = self.known.get(&key).copied().or_else(|| is_programs(folder));
            asked.push(key);
            if let Some(said) = said {
                claimed = said;
                break;
            }
        }
        // The folders below the one that answered said nothing themselves, so its answer is theirs too.
        self.known.extend(asked.into_iter().map(|key| (key, claimed)));
        claimed
    }
}

/// Whether what is in `folder` is a program's. None when `folder` doesn't tell, and the one above it is to be asked.
fn is_programs(folder: &Path) -> Option<bool> {
    // A drive and a profile hold everything there is, each program in a folder of its own.
    let name = folder.file_name();
    let in_users = folder
        .parent()
        .and_then(Path::file_name)
        .is_some_and(|above| above.eq_ignore_ascii_case("Users"));
    if in_users || name.is_none_or(|name| SHARED.iter().any(|shared| name.eq_ignore_ascii_case(shared))) {
        return Some(false);
    }
    let mut marked = false;
    for entry in std::fs::read_dir(folder).ok()?.flatten() {
        let name = entry.file_name();
        // A checkout is someone's project, in a program's folder too.
        if name.eq_ignore_ascii_case(".git") {
            return Some(false);
        }
        marked = marked
            || MARKS.iter().any(|mark| name.eq_ignore_ascii_case(mark))
            || name.to_str().is_some_and(is_uninstaller);
    }
    marked.then_some(true)
}

/// Whether a file of this name uninstalls the program in its folder: `unins000.exe`, `uninstall.exe`, `uninst.exe`, or
/// one that names the program, as `Uninstall Notion.exe` and `Uninstall-Miniconda3.exe` do.
fn is_uninstaller(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    let Some(rest) = name.strip_suffix(".exe").and_then(|name| name.strip_prefix("unins")) else {
        return false;
    };
    let numbered = !rest.is_empty() && rest.bytes().all(|byte| byte.is_ascii_digit());
    numbered
        || matches!(rest, "t" | "tall" | "taller")
        || rest
            .strip_prefix("tall")
            .is_some_and(|named| named.starts_with([' ', '-']))
}
