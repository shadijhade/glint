//! The kinds of files that no plugin writes, or that Windows is told of when one does.

use std::ffi::OsStr;
use std::path::Path;

/// The extensions of what Windows loads, or starts on a double click, and of what it reads as soon as a folder is shown.
/// A library beside a program is loaded with it, and a shortcut's icon can be on somebody's server.
const LOADED: [&str; 24] = [
    "appref-ms",
    "com",
    "cpl",
    "deskthemepack",
    "dll",
    "drv",
    "exe",
    "library-ms",
    "lnk",
    "mui",
    "ocx",
    "pif",
    "scf",
    "scr",
    "search-ms",
    "searchconnector-ms",
    "settingcontent-ms",
    "sys",
    "theme",
    "themepack",
    "url",
    "website",
    "winmd",
    "xll",
];

/// The files that Windows reads in any folder.
const READ_BY_NAME: [&str; 2] = ["autorun.inf", "desktop.ini"];

/// The files and folders that agents such as Claude Code read in any folder, also when they work in one far below it. What
/// is in them can run there, or say where the person's key is sent to.
const READ_BY_AGENTS: [&str; 7] = [
    ".claude",
    ".env",
    ".gemini",
    ".mcp.json",
    ".opencode",
    "opencode.json",
    "opencode.jsonc",
];

/// The extensions of what a program reads that lies beside it under its own name: `setup.exe.config`.
const FOR_PROGRAMS: [&str; 3] = ["config", "local", "manifest"];

/// The extensions of scripts and packages, which run once somebody opens them. Windows asks before it runs one that is
/// marked as a download.
const RUN: [&str; 24] = [
    "appinstaller",
    "application",
    "appx",
    "appxbundle",
    "bat",
    "chm",
    "cmd",
    "diagcab",
    "hta",
    "jar",
    "js",
    "jse",
    "msc",
    "msi",
    "msix",
    "msixbundle",
    "msp",
    "ps1",
    "reg",
    "vbe",
    "vbs",
    "wsc",
    "wsf",
    "wsh",
];

/// Whether Windows loads, starts or reads a file with this `name` without anybody meaning it to.
pub(in crate::plugins) fn is_loaded(name: &str) -> bool {
    let is_for_a_program = || {
        let program = Path::new(name).file_stem().and_then(OsStr::to_str).unwrap_or_default();
        has_extension(name, &FOR_PROGRAMS) && has_extension(program, &LOADED)
    };
    has_extension(name, &LOADED) || is_one_of(name, &READ_BY_NAME) || is_for_a_program()
}

/// Whether agents read what has this `name` without anybody meaning them to.
pub(in crate::plugins) fn is_for_agents(name: &str) -> bool {
    is_one_of(name, &READ_BY_AGENTS)
}

/// Whether a file with this `name` runs once somebody opens it.
pub(in crate::plugins) fn is_run(name: &str) -> bool {
    has_extension(name, &RUN)
}

/// Whether Glint opens a file with this `name` for a plugin. It doesn't when to open it is to run it.
#[must_use]
pub fn is_opened(name: &str) -> bool {
    !is_loaded(name) && !is_run(name)
}

fn has_extension(name: &str, extensions: &[&str]) -> bool {
    let extension = Path::new(name).extension().and_then(OsStr::to_str);
    extension.is_some_and(|extension| is_one_of(extension, extensions))
}

fn is_one_of(name: &str, names: &[&str]) -> bool {
    names.iter().any(|one| one.eq_ignore_ascii_case(name))
}
