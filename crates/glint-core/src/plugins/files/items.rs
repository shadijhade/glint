//! Files and folders as a plugin's code has them.

use super::super::Error;
use super::MANY;
use super::paths::verbatim;
use crate::fsx::{self, Entry, read_dir};
use glint_model::custom::Target;
use glint_model::entries::attr::{HIDDEN, ONLINE_ONLY, REPARSE_POINT};
use glint_model::paths::into_text;
use glint_model::plugins::ask::Item;
use glint_win::time::unix_ms;
use std::collections::HashMap;
use std::ffi::OsString;
use std::fs::{self, File};
use std::io;
use std::os::windows::fs::MetadataExt as _;
use std::path::Path;

/// The items at `targets`.
///
/// # Errors
///
/// When one of them has a name that isn't text.
pub(super) fn items(targets: &[Target]) -> Result<Vec<Item>, Error> {
    let mut together: HashMap<&Path, usize> = HashMap::new();
    for folder in targets.iter().filter_map(|target| target.path.parent()) {
        *together.entry(folder).or_default() += 1;
    }
    together.retain(|_, items| *items > MANY);
    let list = |folder: &Path| {
        let entries = read_dir(folder).unwrap_or_default();
        entries.into_iter().map(|entry| (entry.name.clone(), entry)).collect()
    };
    let listed: HashMap<&Path, HashMap<OsString, Entry>> =
        together.into_keys().map(|folder| (folder, list(folder))).collect();
    let found = |path: &Path| listed.get(path.parent()?)?.get(path.file_name()?).cloned();
    let item = |target: &Target| {
        let path = &target.path;
        let entry = found(path).or_else(|| fsx::stat(path));
        let (attrs, size, modified) = entry.map_or((0, 0, 0), |entry| (entry.attrs, entry.size, entry.modified));
        let text = path.to_str().ok_or_else(|| Error::OddName(into_text(path)))?;
        let name = into_text(path.file_name().unwrap_or(path.as_os_str()));
        Ok(new(
            path,
            text.to_owned(),
            name,
            target.is_folder,
            attrs,
            size,
            modified,
        ))
    };
    targets.iter().map(item).collect()
}

/// The item at `path`, which is open as `file`.
///
/// # Errors
///
/// When Windows doesn't say what it is.
pub(super) fn item(path: &Path, file: &File) -> io::Result<Item> {
    let found = file.metadata()?;
    // What is open is where a link leads, so that has to be asked for.
    let attrs = found.file_attributes() | REPARSE_POINT;
    let name = into_text(path.file_name().unwrap_or(path.as_os_str()));
    let modified = unix_ms(found.last_write_time()).unwrap_or(0);
    let is_folder = found.is_dir();
    let size = if is_folder { 0 } else { found.len() };
    Ok(new(path, into_text(path), name, is_folder, attrs, size, modified))
}

/// What is listed in `folder` as `entry`. `None` when its name isn't text.
pub(in crate::plugins) fn listed(folder: &Path, entry: Entry) -> Option<Item> {
    let path = folder.join(&entry.name);
    let name = entry.name.into_string().ok()?;
    let text = into_text(&path);
    Some(new(
        &path,
        text,
        name,
        entry.dir,
        entry.attrs,
        entry.size,
        entry.modified,
    ))
}

/// The folder at `path`, whether or not it can be read. `None` when there is none, or its name isn't text.
pub(in crate::plugins) fn folder_at(path: &Path) -> Option<Item> {
    let Entry { attrs, modified, .. } = fsx::stat(path).filter(|entry| entry.dir)?;
    let (text, name) = (path.to_str()?.to_owned(), path.file_name()?.to_str()?.to_owned());
    Some(new(path, text, name, true, attrs, 0, modified))
}

fn new(path: &Path, text: String, name: String, is_folder: bool, attrs: u32, size: u64, modified: i64) -> Item {
    Item {
        path: text,
        name,
        is_folder,
        size,
        modified,
        is_link: is_link(path, attrs),
        is_hidden: attrs & HIDDEN != 0,
        is_online: attrs & ONLINE_ONLY != 0,
    }
}

/// Whether the item at `path` with these `attrs` leads elsewhere. Other files have a reparse point too, such as one that
/// Windows keeps only once with others that are like it.
fn is_link(path: &Path, attrs: u32) -> bool {
    attrs & REPARSE_POINT != 0 && fs::symlink_metadata(verbatim(path)).is_ok_and(|found| found.file_type().is_symlink())
}
