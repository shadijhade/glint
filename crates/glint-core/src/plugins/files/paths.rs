//! The paths that a plugin's code gives, and the places that its manifest names.

use super::MOST_LISTED;
use crate::fsx::{lowercase, read_some};
use glint_win::files::final_path;
use std::ffi::{OsStr, OsString};
use std::fs::OpenOptions;
use std::os::windows::fs::OpenOptionsExt as _;
use std::path::{Component, Path, PathBuf, Prefix};
use windows::Win32::Storage::FileSystem::{FILE_FLAG_BACKUP_SEMANTICS, FILE_READ_ATTRIBUTES};

/// The path that a plugin's code gave, when it leads to something on a drive or a share: whole, without a way back
/// (`..`), a stream or a device.
pub(super) fn plain(path: &str) -> Option<PathBuf> {
    let path = Path::new(path);
    let mut parts = path.components();
    let Some(Component::Prefix(prefix)) = parts.next() else {
        return None;
    };
    let is_place = matches!(prefix.kind(), Prefix::Disk(_) | Prefix::UNC(..));
    let is_whole = is_place && parts.next() == Some(Component::RootDir);
    let is_name = |part: Component<'_>| {
        let Component::Normal(name) = part else {
            return false;
        };
        let bytes = name.as_encoded_bytes();
        !bytes.iter().any(|byte| *byte == b':' || *byte < b' ')
    };
    (is_whole && parts.all(is_name)).then(|| path.components().collect())
}

/// `path` with the prefix by which Windows takes it as it stands. Without that, `aux.c` can be a device, and `notes.` is
/// `notes`.
pub(in crate::plugins) fn verbatim(path: &Path) -> PathBuf {
    let mut parts = path.components();
    let Some(Component::Prefix(prefix)) = parts.next() else {
        return path.to_path_buf();
    };
    let root = match prefix.kind() {
        Prefix::Disk(letter) => format!(r"\\?\{}:\", char::from(letter)).into(),
        Prefix::UNC(server, share) => {
            let mut root = OsString::from(r"\\?\UNC\");
            for part in [server, OsStr::new(r"\"), share, OsStr::new(r"\")] {
                root.push(part);
            }
            root
        }
        _ => return path.to_path_buf(),
    };
    // The backslash after it.
    parts.next();
    PathBuf::from(root).join(parts.as_path())
}

/// `path` in lower case, to compare it by what is written there.
pub(in crate::plugins) fn in_lower_case(path: &Path) -> PathBuf {
    lowercase(path.as_os_str()).into()
}

/// How a file or a folder is opened with this `access`. Whoever else has it open, or wants to delete it, goes on as they
/// like.
pub(super) fn options(access: u32) -> OpenOptions {
    let mut options = OpenOptions::new();
    // Windows opens a folder only for who asks so.
    options.access_mode(access).custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0);
    options
}

/// Where the item at `path` really is.
pub(super) fn really_at(path: &Path) -> Option<PathBuf> {
    let file = options(FILE_READ_ATTRIBUTES.0).open(verbatim(path)).ok()?;
    final_path(&file).ok()
}

/// The folder that a `place` of a manifest begins at, on this PC, and the names from there on. A `*` in one stands for any
/// text.
fn parts_of(place: &str) -> Option<(PathBuf, Vec<&str>)> {
    let (root, names) = place.strip_prefix('%')?.split_once("%/")?;
    Some((std::env::var_os(root)?.into(), names.split('/').collect()))
}

/// Where the items at a `place` of a manifest can be.
pub(super) fn at(place: &str) -> Vec<PathBuf> {
    let Some((root, names)) = parts_of(place) else {
        return Vec::new();
    };
    names.into_iter().fold(vec![root], |folders, like| {
        let inside = |folder: PathBuf| {
            if !like.contains('*') {
                return vec![folder.join(like)];
            }
            let entries = read_some(&folder, MOST_LISTED).unwrap_or_default();
            let names = entries.into_iter().map(|entry| entry.name);
            names
                .filter(|name| name.to_str().is_some_and(|name| is_like(name, like)))
                .map(|name| folder.join(name))
                .collect()
        };
        folders.into_iter().flat_map(inside).collect()
    })
}

/// Whether the path `lower`, in lower case, is one of those at a `place` of a manifest.
pub(super) fn is_at(lower: &Path, place: &str) -> bool {
    let Some((root, names)) = parts_of(place) else {
        return false;
    };
    let Ok(inside) = lower.strip_prefix(in_lower_case(&root)) else {
        return false;
    };
    let is_like = |(name, like): (&OsStr, &&str)| name.to_str().is_some_and(|name| is_like(name, like));
    inside.iter().count() == names.len() && inside.iter().zip(&names).all(is_like)
}

/// Whether `name` is `like` this, in whatever case they are written.
pub(super) fn is_like(name: &str, like: &str) -> bool {
    matches(&name.to_lowercase(), &like.to_lowercase())
}

/// Whether `name` is `like` this, both in lower case. Each `*` in it stands for any text.
pub(in crate::plugins) fn matches(name: &str, like: &str) -> bool {
    let Some((first, rest)) = like.split_once('*') else {
        return name == like;
    };
    let (middle, last) = rest.rsplit_once('*').unwrap_or(("", rest));
    let mut rest = name.strip_prefix(first);
    for part in middle.split('*') {
        rest = rest.and_then(|rest| rest.split_once(part)).map(|(_, rest)| rest);
    }
    rest.is_some_and(|rest| rest.ends_with(last))
}
