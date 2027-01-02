//! Which names Windows takes, and which files and folders are better left alone.

use glint_plugin::js;
use glint_plugin::letters::{is_space, trimmed};

/// Files that Windows or an agent reads by itself.
const PROTECTED: [&str; 9] = [
    "autorun.inf",
    "desktop.ini",
    ".claude",
    ".env",
    ".gemini",
    ".mcp.json",
    ".opencode",
    "opencode.json",
    "opencode.jsonc",
];

/// Folders in which nothing is moved, and that are never empty.
const PROTECTED_FOLDERS: [&str; 8] = [
    ".git",
    ".hg",
    ".svn",
    ".vs",
    ".vscode",
    ".idea",
    "node_modules",
    "__pycache__",
];

/// What Windows runs or loads.
const PROGRAMS: [&str; 22] = [
    "exe", "dll", "com", "scr", "cpl", "pif", "lnk", "url", "sys", "bat", "chm", "cmd", "hta", "jar", "js", "msc",
    "msi", "msix", "ps1", "reg", "vbs", "wsf",
];

/// How deep a folder can be in the one that is put in order. Glint takes two more.
const DEEPEST: usize = 8;

/// How long a name can be.
const LONGEST: usize = 220;

/// How long the name of a folder is at the most that Tidy makes of other names.
const LONGEST_FOLDER: usize = 64;

/// The type of a name in small letters, without its point. It is empty when there is none.
#[must_use]
pub fn kind_of(name: &str) -> String {
    match name.rsplit_once('.') {
        Some((stem, kind)) if !stem.is_empty() => kind.to_lowercase(),
        _ => String::new(),
    }
}

/// What no name can have in it.
fn is_invalid(letter: char) -> bool {
    matches!(
        letter,
        '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' | '\0'..='\x1f'
    )
}

/// Whether Windows means a device by it, whatever its type is: `nul`, `COM1.txt`.
fn is_device(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name);
    let is_numbered = |begin: &str| {
        let number = stem.get(..3).filter(|own| own.eq_ignore_ascii_case(begin));
        number.is_some() && stem.len() == 4 && stem.ends_with(|last: char| last.is_ascii_digit())
    };
    ["con", "prn", "aux", "nul"]
        .iter()
        .any(|name| stem.eq_ignore_ascii_case(name))
        || ["com", "lpt"].into_iter().any(is_numbered)
}

/// Whether a file or a folder can be called so.
#[must_use]
pub fn is_valid(name: &str) -> bool {
    !name.is_empty()
        && js::length(name) <= LONGEST
        && !name.contains(is_invalid)
        // That is also so for "." and "..".
        && !name.ends_with(['.', ' '])
        && !is_device(name)
}

fn is_program(name: &str) -> bool {
    let kind = name.rsplit_once('.').map(|(_, kind)| kind);
    kind.is_some_and(|kind| PROGRAMS.iter().any(|program| kind.eq_ignore_ascii_case(program)))
}

/// Whether a file that was no program would be one under its new name.
#[must_use]
pub fn becomes_program(old: &str, new: &str) -> bool {
    is_program(new) && !(is_program(old) && kind_of(old) == kind_of(new))
}

/// Whether it is the name of a file that stays where and what it is.
#[must_use]
pub fn is_protected(name: &str) -> bool {
    PROTECTED.iter().any(|own| name.eq_ignore_ascii_case(own))
}

/// Whether it is the name of a folder that a tool keeps for itself.
#[must_use]
pub fn is_protected_folder(name: &str) -> bool {
    PROTECTED_FOLDERS.iter().any(|own| name.eq_ignore_ascii_case(own))
}

/// What something is that gets another name.
#[derive(Debug, Clone, Copy)]
pub struct Called<'a> {
    /// Its name.
    pub name: &'a str,
    /// Its type in small letters.
    pub kind: &'a str,
    /// Whether it is a folder.
    pub is_folder: bool,
}

/// The name that something can get, with its type if that was left out. In words for an agent, why it can't get that one.
pub fn renamed(called: Called<'_>, wanted: &str) -> Result<String, String> {
    let Called { name, kind, is_folder } = called;
    let wanted = trimmed(wanted).trim_end_matches(|letter: char| letter == '.' || is_space(letter));
    if wanted.is_empty() {
        return Err("The new name is empty".into());
    }
    if wanted.contains(['\\', '/']) {
        return Err("A file name cannot contain folder slashes".into());
    }
    let mut new = wanted.to_owned();
    if !is_folder && !kind.is_empty() {
        let own = kind_of(wanted);
        let is_same = own == kind || (is_jpeg(&own) && is_jpeg(kind));
        if own.is_empty() {
            new = format!("{wanted}.{kind}");
        } else if !is_same {
            return Err(format!("Keep the original .{kind} extension"));
        }
    }
    if !is_valid(&new) {
        return Err(format!("\"{new}\" is not a valid Windows file name"));
    }
    if !is_folder && becomes_program(name, &new) {
        return Err("Cannot rename a file into a program or script".into());
    }
    if is_protected(&new) && !is_protected(name) {
        return Err(format!("\"{new}\" is a protected system or agent file name"));
    }
    Ok(new)
}

fn is_jpeg(kind: &str) -> bool {
    matches!(kind, "jpg" | "jpeg")
}

/// A path of folders in the one that is put in order, as Windows writes it. In words for an agent, why it can't be that one.
pub fn folder_in(wanted: &str) -> Result<String, String> {
    let wanted = trimmed(wanted).replace('/', "\\");
    let wanted = wanted.trim_matches('\\');
    let has_drive = wanted
        .split_once(':')
        .is_some_and(|(drive, _)| drive.len() == 1 && drive.starts_with(|letter: char| letter.is_ascii_alphabetic()));
    if has_drive {
        return Err("Use a relative folder path inside this folder, not a drive path".into());
    }
    let parts: Vec<&str> = wanted.split('\\').filter(|part| !part.is_empty()).collect();
    if parts.len() > DEEPEST {
        return Err(format!("Folder nesting is deeper than {DEEPEST} levels"));
    }
    for part in &parts {
        if matches!(*part, "." | "..") {
            return Err("Folder path cannot step outside this folder".into());
        }
        if !is_valid(part) {
            return Err(format!("\"{part}\" is not a valid Windows folder name"));
        }
        if is_protected(part) {
            return Err(format!("\"{part}\" is a protected name"));
        }
    }
    Ok(parts.join("\\"))
}

/// A text as a name that Windows takes. It is empty when nothing of it is one.
#[must_use]
pub fn sanitized(text: &str) -> String {
    let valid: String = text
        .chars()
        .map(|letter| if is_invalid(letter) { ' ' } else { letter })
        .collect();
    let words: Vec<&str> = valid.split(is_space).filter(|word| !word.is_empty()).collect();
    let name = words.join(" ");
    let name = name.trim_end_matches(['.', ' ']);
    if is_device(name) {
        String::new()
    } else {
        name.to_owned()
    }
}

/// The same as the name of a folder, which isn't long.
#[must_use]
pub fn folder_named(text: &str) -> String {
    let name = sanitized(text);
    js::first(&name, LONGEST_FOLDER).trim_end_matches(['.', ' ']).to_owned()
}

/// A path without the slashes at its end.
fn bare(path: &str) -> &str {
    path.trim_end_matches(['\\', '/'])
}

/// The path of a folder in another one, or that one itself.
#[must_use]
pub fn joined(base: &str, folder: &str) -> String {
    let (root, folder) = (bare(base), folder.replace('/', "\\"));
    match folder.trim_matches('\\') {
        // A drive without its slash is another folder: the one that a program has last been in there.
        "" if root.ends_with(':') => format!("{root}\\"),
        "" => root.to_owned(),
        folder => format!("{root}\\{folder}"),
    }
}

/// A path as it is compared with others.
#[must_use]
pub fn plain(path: &str) -> String {
    bare(path).replace('/', "\\").to_lowercase()
}

/// Whether a path is that of a folder or of something in it.
#[must_use]
pub fn is_within(path: &str, folder: &str) -> bool {
    let (path, folder) = (plain(path), plain(folder));
    path.strip_prefix(&*folder)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('\\'))
}

/// The folder that something is in. It is empty for a drive.
#[must_use]
pub fn parent_of(path: &str) -> String {
    let path = bare(path).replace('/', "\\");
    match path.rsplit_once('\\') {
        Some((drive, _)) if drive.len() == 2 && drive.ends_with(':') => format!("{drive}\\"),
        Some((folder, _)) => folder.to_owned(),
        None => String::new(),
    }
}

/// What something is called that is at a path.
#[must_use]
pub fn name_at(path: &str) -> String {
    let path = bare(path).replace('/', "\\");
    path.rsplit('\\').next().unwrap_or_default().to_owned()
}
