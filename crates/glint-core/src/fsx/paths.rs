//! Typed or pasted locations made absolute paths, with %VARS% and ~ expanded, and checked before a tab goes there.

use super::Error;
use super::network::on_other_computer;
use super::win::stat;
use crate::archive;
use crate::host::async_runtime::spawn_blocking;
use glint_model::aware::path::{below_this_pc, copied_path};
use glint_model::paths::{device_name, device_path, into_text, is_device_path, server_alone};
use glint_win::com::Sta;
use glint_win::shell::device;
use glint_win::text::{absolute, exact_path};
use glint_win::volumes::NoDiskDialogs;
use std::collections::{HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::io;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

/// A checked location.
#[derive(Debug)]
pub struct Resolved {
    /// The location as Glint opens it, absolute and with `%VARS%` and `~` expanded.
    pub path: String,
    /// Whether it opens as a folder. An archive and the folders in it count.
    pub dir: bool,
}

/// Checks a typed or pasted location. The dots and spaces that end it count when an item has them in its name, and
/// otherwise are dropped, as Windows drops them. A file resolves too, so the caller can open its folder. An
/// archive is a folder, as are the folders in it, and a server on its own (`\\nas`), which lists what it shares.
///
/// # Errors
///
/// When `path` can't be resolved, doesn't exist ([`Error::NotFound`]), or is an archive that can't be opened.
pub async fn resolve_path(path: String) -> Result<Resolved, Error> {
    spawn_blocking(move || {
        if crate::recycle::is_place(path.trim()) {
            return Ok(Resolved {
                path: crate::recycle::PLACE.into(),
                dir: true,
            });
        }
        let path = as_there(&path)?;
        if is_device_path(&path) {
            return crate::device::resolve(path);
        }
        // A server on its own is no item Windows can look at: it opens as the list of what it shares, which says why when
        // it can't. On a server Glint noted before that doesn't answer now: a folder at once, which says it's asleep and
        // can wake it (remote/smb.rs), rather than Windows' half-minute wait to say the path isn't there.
        if server_alone(&path).is_some() || crate::remote::smb::asleep(&path).is_some() {
            return Ok(Resolved { path, dir: true });
        }
        let archive_error = |error| match error {
            archive::Failure::Cancelled => Error::Cancelled,
            error => Error::Archive {
                path: path.clone(),
                error,
            },
        };
        if let Some(found) = archive::resolve(&path) {
            return found.map_err(archive_error);
        }
        match std::fs::metadata(exact_path(Path::new(&path))) {
            Ok(meta) => Ok(Resolved {
                dir: meta.is_dir(),
                path,
            }),
            // An archive by its bytes, unless it changed before it was looked into.
            Err(_) if archive::sniff(&path) => match archive::resolve(&path) {
                Some(found) => found.map_err(archive_error),
                None => Err(Error::NotFound(path)),
            },
            Err(e) => match stat(Path::new(&path)) {
                // Seen from its folder, but its own permissions keep this user out (C:\PerfLogs): it
                // opens, and says so.
                Some(entry) => Ok(Resolved { dir: entry.dir, path }),
                // Its folder can't be looked into either: opened as a folder, which says why.
                None if e.kind() == io::ErrorKind::PermissionDenied => Ok(Resolved { dir: true, path }),
                None => Err(Error::NotFound(path)),
            },
        }
    })
    .await?
}

/// Whether a copied path is worth offering: `path` as Glint opens it, or None when nothing is there.
///
/// One on another computer is offered without a look. Windows signs in to the server a path names, and text that was
/// only copied must not make it. One on a phone is too, which may take long to answer.
pub async fn peek_path(path: String) -> Option<String> {
    spawn_blocking(move || {
        let path = normalize(&path).ok()?;
        if on_other_computer(&path) || is_device_path(&path) {
            return Some(path);
        }
        let _no_dialogs = NoDiskDialogs::on_this_thread();
        // For an item in an archive it is enough that the archive is there: the archive isn't read.
        let there = stat(Path::new(&path)).is_some() || archive::locate(&path).is_some();
        there.then_some(path)
    })
    .await
    .ok()?
}

/// Which of `paths` are gone: not there, on a drive or share that answers. One that doesn't (a stick taken out, a share
/// that dropped) says nothing about what is on it, and neither does an item this account may not look at.
#[must_use]
pub fn gone<P: AsRef<Path>>(mut paths: Vec<P>) -> Vec<P> {
    let _no_dialogs = NoDiskDialogs::on_this_thread();
    // Each is asked once: one that dropped can take Windows half a minute.
    let mut roots: HashMap<PathBuf, bool> = HashMap::new();
    let is_there = |root: &Path| match std::fs::metadata(root) {
        Ok(_) => true,
        // A share whose top is closed to this account, but not what is in it.
        Err(e) => e.kind() == io::ErrorKind::PermissionDenied,
    };
    let mut is_gone = |path: &Path| {
        let root = path.ancestors().last().unwrap_or(path).to_path_buf();
        *roots.entry(root).or_insert_with_key(|root| is_there(root))
            && std::fs::symlink_metadata(exact_path(path)).is_err_and(|e| e.kind() == io::ErrorKind::NotFound)
    };
    paths.retain(|path| is_gone(path.as_ref()));
    paths
}

/// [`normalize`], or [`normalize_exact`] when that is another path and something is there.
///
/// # Errors
///
/// As [`normalize`].
pub fn as_there(input: &str) -> Result<String, Error> {
    let typed = normalize(input)?;
    let exact = normalize_exact(input)?;
    let there = exact != typed && crate::remote::smb::asleep(&exact).is_none() && stat(Path::new(&exact)).is_some();
    Ok(if there { exact } else { typed })
}

/// Turns what someone typed or pasted into an absolute path: quotes trimmed, %VARS% and ~ expanded,
/// "c:" made "C:\", slashes flipped, and no trailing separator except on drive roots. The dots and spaces that end it are
/// dropped, as Windows drops them: a path Glint has from the disk goes through [`normalize_exact`].
///
/// # Errors
///
/// When `input` is empty ([`Error::NoFolder`]) or its absolute path can't be made.
pub fn normalize(input: &str) -> Result<String, Error> {
    let trimmed = input.trim().trim_matches('"').trim();
    if trimmed.is_empty() {
        return Err(Error::NoFolder);
    }
    if let Some(path) = device_path(trimmed) {
        return Ok(path);
    }
    if let Some(path) = from_this_pc(trimmed) {
        return Ok(path);
    }
    if is_this_pc_path(trimmed) {
        return Err(Error::NotFound(trimmed.to_owned()));
    }
    // Windows' own clean-up, which drops them.
    let path = std::path::absolute(expand(trimmed))?;
    Ok(into_text(normalize_path(&path)?))
}

/// [`normalize`] for a path that names an item as it is on the disk: every name keeps the dots and spaces at its end.
///
/// # Errors
///
/// As [`normalize`].
pub fn normalize_exact(input: &str) -> Result<String, Error> {
    if input.trim().trim_matches('"').trim().is_empty() {
        return Err(Error::NoFolder);
    }
    let text = match input.trim() {
        quoted if quoted.starts_with('"') => quoted.trim_matches('"'),
        _ => input,
    };
    if let Some(path) = device_path(text.trim_start()) {
        return Ok(path);
    }
    let shown = text.trim_start();
    if let Some(path) = from_this_pc(shown) {
        return Ok(path);
    }
    if is_this_pc_path(shown) {
        return Err(Error::NotFound(shown.to_owned()));
    }
    Ok(into_text(normalize_path(Path::new(&expand(text.trim_start())))?))
}

/// The `shell:Devices\…` path of a phone path File Explorer shows under This PC, such as `This PC\Pixel 8\DCIM`. None
/// when `text` is not that shape, or no plugged-in device has that name.
fn from_this_pc(text: &str) -> Option<String> {
    let rest = this_pc_rest(text)?;
    let mut names = rest.split(['\\', '/']).filter(|name| !name.is_empty());
    let asked = names.next()?;
    let _apartment = Sta::enter().ok()?;
    let found = device::devices().ok()?;
    let device = found
        .iter()
        .find(|path| device_name(&into_text(path.as_os_str())).is_some_and(|name| name.eq_ignore_ascii_case(asked)))?;
    let mut path = into_text(device.as_os_str());
    for name in names {
        path.push('\\');
        path.push_str(name);
    }
    device_path(&path)
}

/// Whether `text` is a phone path File Explorer shows under This PC, whether or not that phone is plugged in.
pub(crate) fn shown_on_this_pc(text: &str) -> bool {
    is_this_pc_path(text)
}

/// Whether `text` is a phone path File Explorer shows under This PC, whether or not that phone is plugged in.
fn is_this_pc_path(text: &str) -> bool {
    this_pc_rest(text).is_some()
}

/// The names after This PC in `text`, as [`from_this_pc`] reads them.
fn this_pc_rest(text: &str) -> Option<String> {
    let path = copied_path(text).unwrap_or(text);
    if let Some(rest) = below_this_pc(path, None) {
        return Some(rest.to_owned());
    }
    let _apartment = Sta::enter().ok()?;
    let shown = device::this_pc_name().map(|name| into_text(name))?;
    below_this_pc(path, Some(&shown)).map(str::to_owned)
}

/// `text` with %VARS% and ~ expanded, its slashes flipped, and "c:" made "c:\".
fn expand(text: &str) -> String {
    let mut text = expand_vars(text);
    if let Some(below) = text.strip_prefix('~')
        && (below.is_empty() || below.starts_with(['/', '\\']))
        && let Some(home) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"))
    {
        // What was typed is text, so the home folder joins it as text.
        text = format!("{}{below}", into_text(home));
    }
    text = text.replace('/', "\\");
    // "C:" alone means "the current folder on C:", but people mean the drive.
    if text.len() == 2 && text.ends_with(':') {
        text.push('\\');
    }
    text
}

/// A path made absolute, with no trailing separator except on a drive root and the drive's letter in upper case. Every
/// unit of its names is kept, so it serves a path from the disk (a link's target) as well as one someone typed.
///
/// # Errors
///
/// When its absolute path can't be made.
pub(super) fn normalize_path(path: &Path) -> io::Result<PathBuf> {
    // A shadow copy's top (versions.rs) is a root like "C:\\", its closing backslash kept.
    if let Some(text) = path.to_str()
        && crate::versions::is_shadow_root(text)
    {
        return Ok(format!("{}\\", text.trim_end_matches('\\')).into());
    }
    let (backslash, slash, colon) = (u16::from(b'\\'), u16::from(b'/'), u16::from(b':'));
    let mut units: Vec<u16> = absolute(path)?.as_os_str().encode_wide().collect();
    let drive_root = |units: &[u16]| units.len() == 3 && units.get(1) == Some(&colon);
    while units.len() > 1 && units.last().is_some_and(|&unit| unit == backslash || unit == slash) && !drive_root(&units)
    {
        units.pop();
    }
    if units.get(1) == Some(&colon)
        && let Some(letter) = units.first_mut()
        && let Ok(byte) = u8::try_from(*letter)
    {
        *letter = u16::from(byte.to_ascii_uppercase());
    }
    Ok(OsString::from_wide(&units).into())
}

/// `paths` without those that are in a folder among them, which takes them along. What is reached through a link to a folder
/// is somewhere else, and a drive itself doesn't go.
pub(crate) fn outermost(mut paths: Vec<PathBuf>) -> Vec<PathBuf> {
    let among: HashSet<OsString> = paths.iter().map(|path| lowercase(path.as_os_str())).collect();
    let is_among = |folder: &Path| folder.parent().is_some() && among.contains(&lowercase(folder.as_os_str()));
    let is_link = |folder: &Path| {
        let found = exact_path(folder).symlink_metadata();
        found.is_ok_and(|found| found.file_type().is_symlink())
    };
    // The items of one folder all go along, or none.
    let mut folders: HashMap<PathBuf, bool> = HashMap::new();
    paths.retain(|path| {
        let Some(folder) = path.parent() else { return true };
        let goes_along = (folders.get(folder).copied()).unwrap_or_else(|| {
            let nearest = folder.ancestors().position(is_among);
            let goes_along = nearest.is_some_and(|nearest| !folder.ancestors().take(nearest + 1).any(is_link));
            folders.insert(folder.to_path_buf(), goes_along);
            goes_along
        });
        !goes_along
    });
    paths
}

/// `path` in lower case as `str::to_lowercase` makes text, with every unpaired surrogate kept: a key under which two
/// names that differ only in one stay apart, as they are on the disk.
pub(crate) fn lowercase(path: &OsStr) -> OsString {
    if let Some(text) = path.to_str() {
        return text.to_lowercase().into();
    }
    // Each run of text between unpaired surrogates is lowered as a whole, as `to_lowercase` lowers a final sigma.
    let mut lowered: Vec<u16> = Vec::with_capacity(path.len());
    let mut run = String::new();
    for decoded in char::decode_utf16(path.encode_wide()) {
        match decoded {
            Ok(character) => run.push(character),
            Err(unpaired) => {
                lowered.extend(run.to_lowercase().encode_utf16());
                run.clear();
                lowered.push(unpaired.unpaired_surrogate());
            }
        }
    }
    lowered.extend(run.to_lowercase().encode_utf16());
    OsString::from_wide(&lowered)
}

/// `path` without the separators at its end, with every unit kept.
pub(crate) fn trim_end_separators(path: &OsStr) -> OsString {
    let mut units: Vec<u16> = path.encode_wide().collect();
    while units
        .last()
        .is_some_and(|&unit| unit == u16::from(b'\\') || unit == u16::from(b'/'))
    {
        units.pop();
    }
    OsString::from_wide(&units)
}

/// Expands Windows-style %NAME% variables; unknown names are left as typed.
pub(crate) fn expand_vars(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('%')
        && let Some((name, beyond)) = after.split_once('%')
    {
        out.push_str(before);
        match std::env::var(name) {
            Ok(value) if !name.is_empty() => {
                out.push_str(&value);
                rest = beyond;
            }
            _ => {
                out.push('%');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// [`expand_vars`] for a path from the disk (a shortcut's target), with every unit of it kept.
pub(crate) fn expand_vars_os(path: &OsStr) -> OsString {
    /// `units` split at their first `%`, which neither part holds.
    fn split(units: &[u16]) -> Option<(&[u16], &[u16])> {
        let at = units.iter().position(|&unit| unit == u16::from(b'%'))?;
        Some((units.get(..at)?, units.get(at + 1..)?))
    }
    let units: Vec<u16> = path.encode_wide().collect();
    let mut out = Vec::with_capacity(units.len());
    let mut rest = units.as_slice();
    while let Some((before, after)) = split(rest)
        && let Some((name, beyond)) = split(after)
    {
        out.extend_from_slice(before);
        let name = String::from_utf16(name).ok().filter(|name| !name.is_empty());
        if let Some(value) = name.and_then(std::env::var_os) {
            out.extend(value.encode_wide());
            rest = beyond;
        } else {
            out.push(u16::from(b'%'));
            rest = after;
        }
    }
    out.extend_from_slice(rest);
    OsString::from_wide(&out)
}
