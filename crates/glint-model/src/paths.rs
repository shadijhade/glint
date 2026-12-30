//! Glint's path rules: roots, parents, crumbs, archive paths, This PC, the Recycle Bin and
//! shadow copies. Paths are plain strings with Windows rules (either separator, case-insensitive).
//!
//! The patterns are written out by hand, with their details exact: a digit is ASCII only, case is
//! folded for ASCII only, and "any character" does not match a line break.

use crate::text::is_line_break;
use std::collections::HashMap;
use std::ffi::OsStr;
use std::path::{Component, Path, Prefix};
use std::sync::{Mutex, OnceLock, PoisonError};

/// A name or path as text: unchanged and not copied when it's valid Unicode, and with U+FFFD for each unpaired
/// surrogate, which Windows allows in a name and a `String` can't hold.
#[must_use]
#[expect(
    clippy::disallowed_methods,
    reason = "the one way a path becomes text, for the screen and for text APIs"
)]
pub fn into_text(os: impl Into<std::ffi::OsString>) -> String {
    os.into()
        .into_string()
        .unwrap_or_else(|os| os.to_string_lossy().into_owned())
}

/// The longest name a folder holds on NTFS, ReFS, exFAT and FAT, in UTF-16 units.
pub const MAX_NAME_UNITS: usize = 255;

/// The "This PC" view (drives and known folders) has no real path.
pub const THIS_PC: &str = "";

/// The Recycle Bin, by File Explorer's name for it: a place, not a folder, whose items each have a path
/// of their own (recycle.rs).
pub const RECYCLE_BIN: &str = "shell:RecycleBinFolder";
/// Whether `path` is the Recycle Bin (any case).
#[must_use]
pub fn is_recycle_bin(path: &str) -> bool {
    path.eq_ignore_ascii_case("shell:recyclebinfolder")
}

/// Recent, by File Explorer's name for Windows' Recent Items: the files opened lately, each at its own
/// path (recent.rs).
pub const RECENT: &str = "shell:Recent";
/// Whether `path` is Recent (any case).
#[must_use]
pub fn is_recent(path: &str) -> bool {
    path.eq_ignore_ascii_case("shell:recent")
}

/// Gallery: the photos and videos in the gallery's folders, newest first by when each was taken
/// (gallery.rs).
pub const GALLERY: &str = "shell:Gallery";
/// Whether `path` is the Gallery (any case).
#[must_use]
pub fn is_gallery(path: &str) -> bool {
    path.eq_ignore_ascii_case("shell:gallery")
}

/// What the path of a phone, a camera or a player begins with, and that of everything on it
/// (`shell:Devices\Pixel 8\DCIM`): Windows gives them no drive letter, and only Glint reads such a path.
pub use glint_win::shell::device::DEVICES;

/// The device that `path` is of or on, as its own path (`shell:Devices\Pixel 8`), and what follows it, which begins
/// with a separator or is empty. None for any other path.
#[must_use]
pub fn split_device(path: &str) -> Option<(&str, &str)> {
    let (before, rest) = path.split_at_checked(DEVICES.len())?;
    let name = rest.strip_prefix(is_separator)?;
    let name = name.split(is_separator).next().filter(|name| !name.is_empty())?;
    before
        .eq_ignore_ascii_case(DEVICES)
        .then(|| path.split_at_checked(DEVICES.len() + 1 + name.len()))?
}

/// Whether `path` is that of a phone, a camera or a player, or of something on one: no file on a disk, for Windows'
/// file calls and for other tools.
#[must_use]
pub fn is_device_path(path: &str) -> bool {
    split_device(path).is_some()
}

/// The name of the phone, camera or player that `path` is of or on: `Pixel 8` for `shell:Devices\Pixel 8\DCIM`. None for
/// any other path.
#[must_use]
pub fn device_name(path: &str) -> Option<&str> {
    split_device(path).map(|(device, _)| base_name(device))
}

/// `path`, that of a phone or of something on one, as Glint writes it: [`DEVICES`] in its own letters, a backslash between
/// two names and none at the end. None for any other path.
#[must_use]
pub fn device_path(path: &str) -> Option<String> {
    let (device, inside) = split_device(path)?;
    let names = inside.split(is_separator).filter(|name| !name.is_empty());
    let mut tidy = DEVICES.to_owned();
    for name in std::iter::once(base_name(device)).chain(names) {
        tidy.push('\\');
        tidy.push_str(name);
    }
    Some(tidy)
}

/// What the text of a page that a plugin adds begins with. The plugin's id follows, a slash, and what its `plugin.json`
/// calls the page: `plugin:projects/Projects`. The other things that plugins add are named alike
/// ([`crate::plugins::OfPlugin`]).
pub const PLUGIN: &str = "plugin:";
/// The plugin whose page `path` names, and what the page is called in its `plugin.json`.
#[must_use]
pub fn plugin_place(path: &str) -> Option<(&str, &str)> {
    let (before, name) = path.split_at_checked(PLUGIN.len())?;
    let (id, label) = before.eq_ignore_ascii_case(PLUGIN).then(|| name.split_once('/'))??;
    (!id.is_empty() && !label.is_empty()).then_some((id, label))
}

/// A Windows known folder, such as Home or Downloads.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum KnownId {
    /// The user's profile folder.
    Home,
    /// The user's Desktop folder.
    Desktop,
    /// The user's Documents folder.
    Documents,
    /// The user's Downloads folder.
    Downloads,
    /// The user's Pictures folder.
    Pictures,
    /// The user's Music folder.
    Music,
    /// The user's Videos folder.
    Videos,
}

impl KnownId {
    /// The name the sidebar shows, in English (the view translates it).
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            KnownId::Home => crate::english!("Home"),
            KnownId::Desktop => crate::english!("Desktop"),
            KnownId::Documents => crate::english!("Documents"),
            KnownId::Downloads => crate::english!("Downloads"),
            KnownId::Pictures => crate::english!("Pictures"),
            KnownId::Music => crate::english!("Music"),
            KnownId::Videos => crate::english!("Videos"),
        }
    }
}

/// On another computer: a share or a folder in one (`\\nas\photos\2024`), or a server's list of shares (`\\nas`).
/// Not `\\?\` and `\\.\` paths (this PC's long paths, devices and shadow copies), nor WSL's (`\\wsl.localhost\…`,
/// `\\wsl$\…`), which are on this PC.
#[must_use]
pub fn is_network_path(path: &str) -> bool {
    let Some(rest) = path.strip_prefix("\\\\") else {
        return false;
    };
    let server = rest.split('\\').next().unwrap_or("");
    !server.is_empty()
        && server != "?"
        && server != "."
        && !server.eq_ignore_ascii_case("wsl.localhost")
        && !server.eq_ignore_ascii_case("wsl$")
}

/// A share's server and name: `\\nas\photos` (with or without a closing backslash) gives `("nas", "photos")`. None
/// for anything else: a folder in a share, a server on its own, a drive.
#[must_use]
pub fn share_root(path: &str) -> Option<(&str, &str)> {
    if !is_network_path(path) {
        return None;
    }
    let rest = path.get(2..)?;
    let rest = rest.strip_suffix('\\').unwrap_or(rest);
    let (server, share) = rest.split_once('\\')?;
    (!share.is_empty() && !share.contains('\\')).then_some((server, share))
}

/// The server a path names on its own, as the list of what it shares: `\\nas` (with or without a closing backslash)
/// gives `nas`. None for a share, a folder in one, and anything on this PC.
#[must_use]
pub fn server_alone(path: &str) -> Option<&str> {
    let server = path.strip_prefix("\\\\")?.trim_end_matches(is_separator);
    (is_network_path(path) && !server.contains(is_separator)).then_some(server)
}

/// The one that alone changes a list of folders: from here, nothing is put beside them, and none of them is renamed, moved
/// or deleted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keeper<'a> {
    /// The server of this name, whose list has the folders it shares.
    Server(&'a str),
    /// The phone, camera or player of this name, whose list has its storages.
    Device(&'a str),
}

impl<'a> Keeper<'a> {
    /// The keeper whose list the folder at `path` is: `\\nas`, or `shell:Devices\Pixel 8`. None for any other folder.
    #[must_use]
    pub fn of_list(path: &'a str) -> Option<Self> {
        let device = || down_from_device(path).and_then(|(device, down)| (down == 0).then_some(device));
        let server = server_alone(path).map(Self::Server);
        server.or_else(|| device().map(Self::Device))
    }

    /// The keeper of the item at `path`: a shared folder, a storage of a device, or the device. None for any other item.
    #[must_use]
    pub fn of_item(path: &'a str) -> Option<Self> {
        let device = || down_from_device(path).and_then(|(device, down)| (down <= 1).then_some(device));
        let server = share_root(path).map(|(server, _)| Self::Server(server));
        server.or_else(|| device().map(Self::Device))
    }
}

/// The name of the device that `path` is on, and how many folders down from it `path` is: 0 for the device, 1 for a
/// storage.
fn down_from_device(path: &str) -> Option<(&str, usize)> {
    let (device, inside) = split_device(path)?;
    let names = inside.split(is_separator).filter(|name| !name.is_empty());
    Some((base_name(device), names.count()))
}

/// The name of a whole share (`photos` for `\\nas\photos`), which [`Path::file_name`] has none for. None for any other
/// path.
#[must_use]
pub fn share_name(path: &Path) -> Option<&OsStr> {
    let Component::Prefix(root) = path.components().next()? else {
        return None;
    };
    let (Prefix::UNC(_, share) | Prefix::VerbatimUNC(_, share)) = root.kind() else {
        return None;
    };
    (path.parent().is_none() && !share.is_empty()).then_some(share)
}

/// The name `path` goes by in a folder it is copied into: its own, or a whole share's. None for a drive.
#[must_use]
pub fn name_there(path: &Path) -> Option<&OsStr> {
    path.file_name().or_else(|| share_name(path))
}

/// The start of a shadow copy's device name, as Windows spells it (compared in any case).
const SHADOW_PREFIX: &str = "\\\\?\\GLOBALROOT\\Device\\HarddiskVolumeShadowCopy";

/// The byte length of `SHADOW_PREFIX` plus the digits after it, and those digits ("" when there are none).
fn shadow_digits(path: &str) -> Option<(usize, &str)> {
    let head = path.as_bytes().get(..SHADOW_PREFIX.len())?;
    if !head.eq_ignore_ascii_case(SHADOW_PREFIX.as_bytes()) {
        return None;
    }
    // The prefix is ASCII, so this is a char boundary.
    let rest = path.get(SHADOW_PREFIX.len()..)?;
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    if digits == 0 {
        return None;
    }
    Some((SHADOW_PREFIX.len() + digits, rest.get(..digits)?))
}

/// A shadow copy's name and number followed by a backslash or the end: the byte length of that top part,
/// and the number.
fn shadow_match(path: &str) -> Option<(usize, &str)> {
    let (end, digits) = shadow_digits(path)?;
    match path.as_bytes().get(end) {
        None | Some(b'\\') => Some((end, digits)),
        _ => None,
    }
}

/// A shadow copy's top, with or without its closing backslash and nothing after it.
fn is_shadow_root(path: &str) -> bool {
    shadow_match(path).is_some_and(|(end, _)| {
        let rest = path.get(end..).unwrap_or("x");
        rest.is_empty() || rest == "\\"
    })
}

/// Whether `path` is in a shadow copy (Windows' earlier state of a drive: previous versions, versions.rs),
/// read-only.
#[must_use]
pub fn is_shadow_path(path: &str) -> bool {
    shadow_match(path).is_some()
}

/// A shadow copy's top, with its closing backslash ("" for any other path).
#[must_use]
pub(crate) fn shadow_root_of(path: &str) -> String {
    match shadow_match(path) {
        Some((end, _)) => format!("{}\\", path.get(..end).unwrap_or("")),
        None => String::new(),
    }
}

/// What shadow copies' tops are called ("C: on 2 Nov 2026, 14:20"), as Glint learned them. Keys are a
/// shadow top in lower case with its closing backslash.
fn shadow_names_map() -> &'static Mutex<HashMap<String, String>> {
    // One table for the whole process, because a shadow copy's name is the same for every caller.
    static NAMES: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
    NAMES.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Teaches Glint what a shadow copy's top is called. `top` is lower-cased here.
pub fn set_shadow_name(top: &str, name: &str) {
    let mut names = shadow_names_map().lock().unwrap_or_else(PoisonError::into_inner);
    names.insert(top.to_lowercase(), name.to_string());
}

/// Forgets every learned shadow copy name.
#[cfg(test)]
pub fn clear_shadow_names() {
    shadow_names_map()
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clear();
}

/// The name a shadow copy's top goes by: the one Glint learned, or "Shadow copy 7".
pub fn shadow_name(path: &str) -> String {
    let key = shadow_root_of(path).to_lowercase();
    let learned = shadow_names_map()
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(&key)
        .cloned();
    learned.unwrap_or_else(|| {
        let number = shadow_match(path).map_or("", |(_, digits)| digits);
        format!("Shadow copy {number}").trim().to_string()
    })
}

/// A folder on this PC (on disk, or in an archive) rather than This PC, the Recycle Bin, Recent, the Gallery or a plugin's
/// page: what's in it has its path, for other tools too.
#[must_use]
pub fn is_folder_path(path: &str) -> bool {
    path != THIS_PC && !is_place(path)
}

/// The Recycle Bin, Recent, the Gallery or a plugin's page: a place that This PC is above.
fn is_place(path: &str) -> bool {
    is_recycle_bin(path) || is_recent(path) || is_gallery(path) || plugin_place(path).is_some()
}

fn is_separator(c: char) -> bool {
    c == '\\' || c == '/'
}

/// `path` without the separators at its end.
pub(crate) fn trim_separators(path: &str) -> &str {
    path.trim_end_matches(is_separator)
}

/// In an archive (or the archive itself), by its names: read-only, and not on disk for other tools.
#[must_use]
pub fn in_archive_path(path: &str) -> bool {
    // An archive on a phone is a file like any other, as it can only be read once it was copied from there.
    crate::archives::archive_in_path(path) && !is_device_path(path)
}

/// `X:` with one ASCII letter.
fn is_bare_drive(path: &str) -> bool {
    let b = path.as_bytes();
    b.len() == 2 && b[0].is_ascii_alphabetic() && b[1] == b':'
}

/// "C:\", "C:", "\\server\share", "\\server" (its shares) and "/" are roots, and so are a phone, the Recycle Bin,
/// Recent, the Gallery and the pages of plugins (This PC is above them).
pub fn is_root(path: &str) -> bool {
    // C:, C:\ or C:/
    let drive = path.strip_suffix(is_separator).unwrap_or(path);
    if is_bare_drive(drive) {
        return true;
    }
    if is_shadow_root(path) {
        return true;
    }
    if let Some((_, inside)) = split_device(path) {
        return inside.chars().all(is_separator);
    }
    // \\server, \\server\ , \\server\share and \\server\share\
    if let Some(rest) = path.strip_prefix("\\\\") {
        let parts: Vec<&str> = rest.split('\\').collect();
        let named = |s: &&str| !s.is_empty();
        let unc_root = match parts.as_slice() {
            [a] => named(a),
            [a, last] => named(a) && (last.is_empty() || named(last)),
            [a, b, ""] => named(a) && named(b),
            _ => false,
        };
        if unc_root {
            return true;
        }
    }
    path == "/" || is_place(path)
}

/// Joins a folder and a name with the folder's own kind of separator (a `/` folder keeps `/`).
pub fn join_path(dir: &str, name: &str) -> String {
    if dir.ends_with(is_separator) {
        return format!("{dir}{name}");
    }
    let sep = if dir.contains('/') && !dir.contains('\\') {
        "/"
    } else {
        "\\"
    };
    format!("{dir}{sep}{name}")
}

/// The last name in a path (the whole path when there is none).
pub fn base_name(path: &str) -> &str {
    let trimmed = trim_separators(path);
    // A separator is one byte, so the name starts one byte after it.
    let name = trimmed
        .rfind(is_separator)
        .map_or(trimmed, |cut| trimmed.get(cut + 1..).unwrap_or(""));
    if name.is_empty() { path } else { name }
}

/// `\\server\share` (with an optional closing backslash) gives `\\server`.
fn share_server(path: &str) -> Option<&str> {
    let rest = path.strip_prefix("\\\\")?;
    let parts: Vec<&str> = rest.split('\\').collect();
    match parts.as_slice() {
        [a, b] | [a, b, ""] if !a.is_empty() && !b.is_empty() => path.get(..2 + a.len()),
        _ => None,
    }
}

/// "C:\a\b" gives "C:\a", "C:\a" gives "C:\", a share gives its server, and a root gives This PC.
pub fn parent_path(path: &str) -> String {
    if let Some(server) = share_server(path) {
        return server.to_string();
    }
    if path == THIS_PC || is_root(path) {
        return THIS_PC.to_string();
    }
    let trimmed = trim_separators(path);
    let Some(cut) = trimmed.rfind(is_separator) else {
        return THIS_PC.to_string();
    };
    let parent = trimmed.get(..cut).unwrap_or("");
    if is_bare_drive(parent) || is_shadow_root(parent) {
        return format!("{parent}\\");
    }
    if parent.is_empty() {
        "/".to_string()
    } else {
        parent.to_string()
    }
}

/// What a path is filed under: without the separators at its end, in lower case.
#[must_use]
pub fn path_key(path: &str) -> String {
    trim_separators(path).to_lowercase()
}

/// Same location, ignoring case and a trailing separator (Windows paths are case-insensitive).
#[must_use]
pub fn same_path(a: &str, b: &str) -> bool {
    let (a, b) = (trim_separators(a), trim_separators(b));
    // Told without making new text for nearly all paths: a drop asks this of each item, for the folder it lands in.
    if a.is_ascii() && b.is_ascii() {
        a.eq_ignore_ascii_case(b)
    } else {
        a == b || a.to_lowercase() == b.to_lowercase()
    }
}

/// Whether the item at `path` is one of those at `places`, or in a folder that is.
#[must_use]
pub fn goes_with(path: &str, places: &[String]) -> bool {
    let path = path_key(path);
    places.iter().any(|place| {
        path.strip_prefix(path_key(place).as_str())
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('\\'))
    })
}

/// Where a folder is below the folder that was searched: the base is worked out once, in [`RelativeTo::new`], and
/// [`RelativeTo::of`] answers every path of a listing against it.
#[derive(Clone, Debug)]
pub struct RelativeTo {
    /// The scope without its trailing separators, lowercased; none when everything was searched.
    base: Option<String>,
}

impl RelativeTo {
    /// Reads the folder that was searched, once for a whole list of results ("" when everything was).
    #[must_use]
    pub fn new(scope: &str) -> Self {
        Self {
            base: (!scope.is_empty()).then(|| path_key(scope)),
        }
    }

    /// Where `path`'s folder is below the scope: "" when right in it, and the folder itself when it isn't below it.
    #[must_use]
    pub fn of(&self, path: &str) -> String {
        let folder = parent_path(path);
        let Some(base) = self.base.as_deref() else {
            return folder;
        };
        let lower = path_key(&folder);
        if lower == base {
            return String::new();
        }
        if lower.starts_with(&format!("{base}\\")) || lower.starts_with(&format!("{base}/")) {
            // Counted in characters, not bytes: lowercasing can change a character's length in bytes.
            return folder.chars().skip(base.chars().count() + 1).collect();
        }
        folder
    }
}

/// The drive ("C:"), share ("\\server\share") or phone a path is on ("" for any other path).
#[must_use]
pub fn volume_of(path: &str) -> &str {
    let b = path.as_bytes();
    if b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':' {
        return path.get(..2).unwrap_or("");
    }
    if let Some((end, _)) = shadow_digits(path) {
        return path.get(..end).unwrap_or("");
    }
    if let Some((device, _)) = split_device(path) {
        return device;
    }
    if let Some(rest) = path.strip_prefix("\\\\") {
        let mut parts = rest.splitn(3, '\\');
        if let (Some(server), Some(share)) = (parts.next(), parts.next())
            && !server.is_empty()
            && !share.is_empty()
        {
            return path.get(..2 + server.len() + 1 + share.len()).unwrap_or("");
        }
    }
    ""
}

/// The bytes of `text` with its `%XX` escapes decoded. A `%` that isn't followed by two hexadecimal digits stays.
#[must_use]
pub fn percent_decode(text: &str) -> Vec<u8> {
    let digit = |byte: &u8| char::from(*byte).to_digit(16).and_then(|d| u8::try_from(d).ok());
    let mut out = Vec::with_capacity(text.len());
    let mut rest = text.as_bytes();
    while let [first, after @ ..] = rest {
        if let (b'%', [high, low, after @ ..]) = (first, after)
            && let (Some(high), Some(low)) = (digit(high), digit(low))
        {
            out.push(high * 16 + low);
            rest = after;
        } else {
            out.push(*first);
            rest = after;
        }
    }
    out
}

/// A URL without its query or fragment: the cut is at the first `?` or `#` after the last line break.
fn without_query(url: &str) -> &str {
    let from = url
        .char_indices()
        .rfind(|(_, c)| is_line_break(*c))
        .map_or(0, |(at, c)| at + c.len_utf8());
    match url.get(from..).and_then(|tail| tail.find(['?', '#'])) {
        Some(at) => url.get(..from + at).unwrap_or(url),
        None => url,
    }
}

/// The name a URL's path ends in, decoded: `my logo.png` of `https://example.com/my%20logo.png?raw=true`. None when it
/// ends in none.
#[must_use]
pub fn url_name(url: &str) -> Option<String> {
    let name = without_query(url).rsplit(is_separator).next()?;
    // Bytes that are not UTF-8 leave the name as it was.
    let name = String::from_utf8(percent_decode(name)).unwrap_or_else(|_| name.to_string());
    (!name.is_empty()).then_some(name)
}

fn hex_value(b: u8) -> Option<u8> {
    char::from(b).to_digit(16).and_then(|d| u8::try_from(d).ok())
}

/// The byte a `%XX` at `bytes[at..]` stands for.
fn percent_byte(bytes: &[u8], at: usize) -> Option<u8> {
    if bytes.get(at) != Some(&b'%') {
        return None;
    }
    let high = hex_value(*bytes.get(at + 1)?)?;
    let low = hex_value(*bytes.get(at + 2)?)?;
    Some(high * 16 + low)
}

/// JavaScript's `decodeURIComponent`: `None` where it would throw (a stray `%`, or bytes that are not UTF-8).
fn decode_uri_component(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != b'%' {
            out.push(bytes[i]);
            i += 1;
            continue;
        }
        let first = percent_byte(bytes, i)?;
        let count: usize = match first {
            0x00..=0x7F => 1,
            0xC0..=0xDF => 2,
            0xE0..=0xEF => 3,
            0xF0..=0xF7 => 4,
            _ => return None,
        };
        let mut sequence = vec![first];
        for k in 1..count {
            let next = percent_byte(bytes, i + 3 * k)?;
            if next & 0xC0 != 0x80 {
                return None;
            }
            sequence.push(next);
        }
        // Rejects overlong forms, surrogates and values past U+10FFFF, as JavaScript does.
        std::str::from_utf8(&sequence).ok()?;
        out.extend_from_slice(&sequence);
        i += 3 * count;
    }
    String::from_utf8(out).ok()
}

/// `scheme:` at the start (a letter, then letters, digits, `+`, `.` or `-`).
fn has_scheme(path: &str) -> bool {
    let b = path.as_bytes();
    if !b.first().is_some_and(u8::is_ascii_alphabetic) {
        return false;
    }
    let run = b
        .iter()
        .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, b'+' | b'.' | b'-'))
        .count();
    b.get(run) == Some(&b':')
}

/// The file a link in a document names (a Markdown link or picture): its URL's path, relative to the
/// document's `folder`, or to `root` (its drive's) when it starts with /; or a path like C:\... None for
/// a web address or another scheme.
pub fn linked_path(url: &str, folder: &str, root: &str) -> Option<String> {
    let mut path = without_query(url).to_string();
    if path.is_empty() {
        return None;
    }
    // A stray % is the name itself.
    if let Some(decoded) = decode_uri_component(&path) {
        path = decoded;
    }
    let pb = path.as_bytes();
    let drive_start = pb.len() >= 2 && pb[0].is_ascii_alphabetic() && pb[1] == b':';
    let drive_path = drive_start && matches!(pb.get(2), Some(b'\\' | b'/'));
    if has_scheme(&path) && !drive_path {
        return None;
    }
    // A leading / or \ is the root's, never a share's \\server.
    let full = if drive_start {
        path
    } else {
        let base = if path.starts_with(is_separator) { root } else { folder };
        format!("{base}\\{path}")
    };
    let volume = volume_of(&full);
    if volume.is_empty() {
        return None;
    }
    let mut parts: Vec<&str> = Vec::new();
    for part in full.get(volume.len()..).unwrap_or("").split(is_separator) {
        if part == ".." {
            parts.pop();
        } else if !part.is_empty() && part != "." {
            parts.push(part);
        }
    }
    Some(format!("{volume}\\{}", parts.join("\\")))
}

/// One step of the breadcrumb trail as text, which [`crate::location::Crumb`] is made from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Crumb {
    /// What the breadcrumb shows: a folder's name, or a place's own name (such as "Recycle Bin").
    pub(crate) name: String,
    /// Where the breadcrumb goes when clicked: the folder's full path, or the place's own path.
    pub(crate) path: String,
}

fn crumb(name: &str, path: &str) -> Crumb {
    Crumb {
        name: name.to_string(),
        path: path.to_string(),
    }
}

/// Adds each name of `parts` below the last crumb.
fn extend_trail(trail: &mut Vec<Crumb>, parts: Vec<String>) {
    for part in parts {
        let below = trail.last().map_or_else(String::new, |c| join_path(&c.path, &part));
        trail.push(Crumb {
            name: part,
            path: below,
        });
    }
}

/// The names in `text` between separators, skipping empty ones.
fn names_in(text: &str) -> Vec<String> {
    text.split(is_separator)
        .filter(|p| !p.is_empty())
        .map(str::to_string)
        .collect()
}

/// The breadcrumb trail: root first, then each folder down to `path`, with a shadow copy's top named by
/// `name_of_shadow`, which gets a path in the shadow copy.
pub(crate) fn crumbs_with(path: &str, name_of_shadow: impl Fn(&str) -> String) -> Vec<Crumb> {
    if path == THIS_PC {
        return Vec::new();
    }
    if is_recycle_bin(path) {
        return vec![crumb("Recycle Bin", RECYCLE_BIN)];
    }
    if is_recent(path) {
        return vec![crumb("Recent", RECENT)];
    }
    if is_gallery(path) {
        return vec![crumb("Gallery", GALLERY)];
    }
    if let Some((_, label)) = plugin_place(path) {
        return vec![crumb(label, path)];
    }
    // A shadow copy's top is named for its drive and when it was taken.
    let shadow = shadow_root_of(path);
    if !shadow.is_empty() {
        let mut trail = vec![Crumb {
            name: name_of_shadow(path),
            path: shadow.clone(),
        }];
        let rest = path.get(shadow.len()..).unwrap_or("");
        extend_trail(&mut trail, names_in(rest));
        return trail;
    }
    if let Some((device, rest)) = split_device(path) {
        let mut trail = vec![crumb(base_name(device), device)];
        extend_trail(&mut trail, names_in(rest));
        return trail;
    }
    // A share comes after its server, which lists its shares.
    let b = path.as_bytes();
    let (root, rest): (String, &str) = if let Some((server, rest)) = split_server(path) {
        (server.to_string(), rest)
    } else if b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':' {
        (
            format!("{}\\", path.get(..2).unwrap_or("")),
            path.get(2..).unwrap_or(""),
        )
    } else if let Some(rest) = path.strip_prefix('/') {
        ("/".to_string(), rest)
    } else {
        return vec![crumb(path, path)];
    };
    let mut trail = vec![Crumb {
        name: root.clone(),
        path: root,
    }];
    extend_trail(&mut trail, names_in(rest));
    trail
}

/// The server (with its `\\`) and what follows it. A line break after the server's name spoils the match.
fn split_server(path: &str) -> Option<(&str, &str)> {
    let rest = path.strip_prefix("\\\\")?;
    let name_len = rest.find('\\').unwrap_or(rest.len());
    let after = rest.get(name_len..)?;
    if name_len == 0 || after.contains(is_line_break) {
        return None;
    }
    Some((path.get(..2 + name_len)?, after))
}

/// Of `paths`, those a drop on `dest` would do something with: not already in it, nor it or a folder
/// above it. None for a list that somebody else keeps ([`Keeper`]).
#[must_use]
pub(crate) fn droppable(paths: &[String], dest: &str) -> Vec<String> {
    if Keeper::of_list(dest).is_some() {
        return Vec::new();
    }
    let dest_lower = dest.to_lowercase();
    let below = |p: &str| dest_lower.starts_with(&format!("{}\\", trim_separators(p).to_lowercase()));
    paths
        .iter()
        .filter(|p| !same_path(&parent_path(p), dest) && !same_path(p, dest) && !below(p))
        .cloned()
        .collect()
}

/// The second part of an archive extension that has two ("tar.gz": "gz" after "tar").
const COMPOUND_EXTENSION_ENDS: [&str; 5] = ["gz", "zst", "xz", "bz2", "lz4"];

/// Where the extension of a file's name starts: the byte offset of its dot, or `None` for a folder and for a name
/// with no extension (a dot at the very start, ".gitignore", starts the name rather than an extension). A
/// compressed tar keeps both parts as its extension ("backup.tar.gz" starts at ".tar.gz", not at ".gz"). The one
/// place that says what a name's extension is, for the rename box's selection and the batch rename.
#[must_use]
pub fn extension_start(name: &str, dir: bool) -> Option<usize> {
    if dir {
        return None;
    }
    let (stem, extension) = name.rsplit_once('.').filter(|(stem, _)| !stem.is_empty())?;
    let ends_a_tar = COMPOUND_EXTENSION_ENDS
        .iter()
        .any(|end| extension.eq_ignore_ascii_case(end));
    // ".tar" right before it, with a name in front of that.
    if ends_a_tar
        && let Some((front, tar)) = stem.split_at_checked(stem.len().saturating_sub(4))
        && !front.is_empty()
        && tar.eq_ignore_ascii_case(".tar")
    {
        return Some(front.len());
    }
    Some(stem.len())
}

/// A name and its extension, without its dot (see [`extension_start`]).
#[must_use]
pub fn split_extension(name: &str, dir: bool) -> (&str, &str) {
    extension_start(name, dir)
        .and_then(|dot| name.split_at_checked(dot))
        .map_or((name, ""), |(stem, extension)| {
            (stem, extension.trim_start_matches('.'))
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cut::Cut as _;

    const SHADOW_TOP: &str = "\\\\?\\GLOBALROOT\\Device\\HarddiskVolumeShadowCopy7\\";

    fn strings(items: &[&str]) -> Vec<String> {
        items.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn percent_escapes_decode_and_what_is_not_one_stays() {
        let decoded = |text: &str| String::from_utf8_lossy(&percent_decode(text)).into_owned();
        assert_eq!(decoded("%D8%B9%D9%86%D9%88%D8%A7%D9%86"), "عنوان");
        assert_eq!(decoded("a%20b%2fc"), "a b/c");
        assert_eq!(decoded("100%zz%C3%A9"), "100%zz\u{e9}");
        for same in ["", "100%", "%4", "%+1", "%-1", "%%", "%é", "a+b"] {
            assert_eq!(decoded(same), same);
        }
        assert_eq!(percent_decode("%FF"), [0xFF], "bytes, not text");
        assert_eq!(percent_decode("%%41"), b"%A");
    }

    #[test]
    fn join_and_parent() {
        assert_eq!(join_path("C:\\", "Users"), "C:\\Users");
        assert_eq!(join_path("C:\\Users", "me"), "C:\\Users\\me");
        assert_eq!(join_path("/home", "me"), "/home/me");
        assert_eq!(parent_path("C:\\Users\\me"), "C:\\Users");
        assert_eq!(parent_path("C:\\Users"), "C:\\");
        assert_eq!(parent_path("C:\\"), THIS_PC);
        assert_eq!(parent_path("\\\\server\\share\\docs"), "\\\\server\\share");
        // A share's parent is its server, which lists its shares.
        assert_eq!(parent_path("\\\\server\\share"), "\\\\server");
        assert_eq!(parent_path("\\\\server"), THIS_PC);
    }

    #[test]
    fn a_folder_is_shown_below_the_folder_that_was_searched() {
        let relative = RelativeTo::new("C:\\Users\\me");
        assert_eq!(relative.of("C:\\Users\\me\\a.txt"), "");
        assert_eq!(relative.of("C:\\Users\\me\\docs\\a.txt"), "docs");
        // The folder's own case is kept, the scope's is not.
        assert_eq!(relative.of("C:\\USERS\\me\\Docs\\b\\a.txt"), "Docs\\b");
        assert_eq!(relative.of("D:\\other\\a.txt"), "D:\\other");
        // A trailing separator on the scope doesn't matter.
        let relative = RelativeTo::new("C:\\Users\\me\\");
        assert_eq!(relative.of("C:\\USERS\\me\\docs\\old\\a.txt"), "docs\\old");
        // Searching everything has no scope: the whole folder.
        let everywhere = RelativeTo::new("");
        assert_eq!(everywhere.of("D:\\other\\a.txt"), "D:\\other");
        // Arabic folder names are counted in characters, not bytes.
        let arabic = RelativeTo::new("C:\\ملفات");
        assert_eq!(arabic.of("C:\\ملفات\\تقارير\\a.txt"), "تقارير");
    }

    #[test]
    fn roots_and_same_paths() {
        assert!(
            is_root("D:")
                && is_root("D:\\")
                && is_root("\\\\nas\\media")
                && is_root("\\\\nas")
                && !is_root("C:\\Users")
        );
        assert!(same_path("c:\\users\\", "C:\\Users"));
    }

    #[test]
    fn an_item_goes_with_its_folders_and_with_no_other_of_a_like_name() {
        let places = |places: &[&str]| places.iter().map(ToString::to_string).collect::<Vec<_>>();
        let file = "C:\\Docs\\2026\\Tĥĩŝ.pdf";
        assert!(goes_with(file, &places(&["D:\\", "c:\\docs\\2026\\tĥĩŝ.PDF"])));
        assert!(goes_with(file, &places(&["C:\\docs\\"])));
        assert!(goes_with(file, &places(&["C:\\"])));
        assert!(!goes_with(file, &places(&["C:\\Docs\\20", "C:\\Docs\\2026\\T"])));
        assert!(!goes_with(file, &[]));
    }

    #[test]
    fn shares_and_folders_on_other_computers_are_network_paths_and_this_pcs_own_are_not() {
        for network in [
            "\\\\192.168.1.6\\share",
            "\\\\192.168.1.6\\share\\",
            "\\\\nas\\photos\\2024",
            "\\\\nas",
            "\\\\localhost\\D$\\share",
        ] {
            assert!(is_network_path(network), "{network}");
        }
        for local in [
            "C:\\Users",
            "D:\\",
            "\\\\wsl.localhost\\Ubuntu\\home",
            "\\\\WSL$\\Ubuntu",
            "\\\\?\\C:\\long\\path",
            "\\\\.\\PhysicalDrive0",
            SHADOW_TOP,
            "\\\\",
            THIS_PC,
            RECYCLE_BIN,
        ] {
            assert!(!is_network_path(local), "{local}");
        }
        // Only a share itself has a server and a share name.
        assert_eq!(share_root("\\\\192.168.1.6\\share"), Some(("192.168.1.6", "share")));
        assert_eq!(share_root("\\\\nas\\photos\\"), Some(("nas", "photos")));
        for not_a_share in [
            "\\\\nas",
            "\\\\nas\\",
            "\\\\nas\\photos\\2024",
            "\\\\wsl.localhost\\Ubuntu",
            "C:\\a",
        ] {
            assert_eq!(share_root(not_a_share), None, "{not_a_share}");
        }
        // Only a server on its own is the list of what it shares.
        assert_eq!(server_alone("\\\\nas"), Some("nas"));
        assert_eq!(server_alone("\\\\192.168.1.6\\"), Some("192.168.1.6"));
        for not_a_server in [
            "\\\\nas\\photos",
            "\\\\nas/photos",
            "\\\\wsl.localhost",
            "\\\\?\\C:\\Windows",
            "\\\\.\\pipe",
            "\\\\",
            "C:\\",
        ] {
            assert_eq!(server_alone(not_a_server), None, "{not_a_server}");
        }
    }

    #[test]
    fn a_whole_share_goes_by_its_name_where_it_is_copied_to() {
        let names = |path: &'static str| {
            let path = Path::new(path);
            [name_there(path), share_name(path)].map(|name| name.and_then(OsStr::to_str))
        };
        for share in [r"\\nas\photos", r"\\nas\photos\", r"\\?\UNC\nas\photos"] {
            assert_eq!(names(share), [Some("photos"); 2], "{share}");
        }
        for item in [r"\\nas\photos\2026", r"C:\photos\2026"] {
            assert_eq!(names(item), [Some("2026"), None], "{item}");
        }
        // A drive has no name to go by, and a server on its own is no share.
        assert_eq!(names(r"C:\"), [None; 2]);
        assert_eq!(share_name(Path::new(r"\\nas")), None);
    }

    #[test]
    fn links_in_markdown() {
        let repo = "C:\\src\\app";
        let docs = "C:\\src\\app\\docs";
        let link = |url: &str| linked_path(url, docs, repo);
        assert_eq!(link("guide.md").as_deref(), Some("C:\\src\\app\\docs\\guide.md"));
        assert_eq!(
            link("./img/a%20b.png?raw=true#x").as_deref(),
            Some("C:\\src\\app\\docs\\img\\a b.png")
        );
        assert_eq!(link("../../../../x.md").as_deref(), Some("C:\\x.md"));
        assert_eq!(link("/LICENSE").as_deref(), Some("C:\\src\\app\\LICENSE"));
        assert_eq!(
            link("\\\\evil\\share\\pic.png").as_deref(),
            Some("C:\\src\\app\\evil\\share\\pic.png")
        );
        assert_eq!(link("D:/notes/todo.md").as_deref(), Some("D:\\notes\\todo.md"));
        assert_eq!(link("https://example.com/a.png"), None);
        assert_eq!(link("mailto:me@example.com"), None);
        assert_eq!(link("#heading"), None);
        assert_eq!(link("100%.md").as_deref(), Some("C:\\src\\app\\docs\\100%.md"));
        assert_eq!(
            linked_path("pic.png", "\\\\nas\\media\\docs", "\\\\nas\\media\\").as_deref(),
            Some("\\\\nas\\media\\docs\\pic.png")
        );
    }

    #[test]
    fn linked_path_decoding_edge_cases() {
        let link = |url: &str| linked_path(url, "C:\\d", "C:\\r");
        assert_eq!(link("caf%C3%A9.md").as_deref(), Some("C:\\d\\caf\u{e9}.md"));
        // Bytes that are not UTF-8 leave the whole name as it was.
        assert_eq!(link("a%FF%20b.md").as_deref(), Some("C:\\d\\a%FF%20b.md"));
        assert_eq!(link(""), None);
        assert_eq!(link("C:foo"), None);
    }

    #[test]
    fn the_name_at_the_end_of_a_url() {
        let name = |url: &str| url_name(url);
        assert_eq!(
            name("https://example.com/a/my%20logo.png?raw=true#top").as_deref(),
            Some("my logo.png")
        );
        assert_eq!(name("images\\b.png").as_deref(), Some("b.png"));
        assert_eq!(name("a%FF.png").as_deref(), Some("a%FF.png"));
        assert_eq!(name("https://example.com/"), None);
        assert_eq!(name("?x"), None);
        assert_eq!(name(""), None);
    }

    #[test]
    fn volumes() {
        assert_eq!(volume_of("\\\\nas\\media\\docs\\a"), "\\\\nas\\media");
        assert_eq!(volume_of("c:\\x"), "c:");
        assert_eq!(
            volume_of("shell:Devices\\Pixel 8\\DCIM\\a.jpg"),
            "shell:Devices\\Pixel 8"
        );
        assert_eq!(volume_of("relative\\x"), "");
        assert_eq!(volume_of("\\\\server"), "");
    }

    // The shadow names are shared by every test, so the one that teaches a name also checks the default.
    #[test]
    fn shadow_copies_are_drives_of_their_own() {
        let on_other_device = "\\\\?\\GLOBALROOT\\Device\\HarddiskVolume7\\Users";
        assert!(is_shadow_path(&format!("{SHADOW_TOP}Users")) && !is_shadow_path(on_other_device));
        let without_slash = SHADOW_TOP.cut(..SHADOW_TOP.len() - 1);
        assert!(is_root(SHADOW_TOP) && is_root(without_slash) && !is_root(&format!("{SHADOW_TOP}Users")));
        assert_eq!(parent_path(&format!("{SHADOW_TOP}Users")), SHADOW_TOP);
        assert_eq!(
            parent_path(&format!("{SHADOW_TOP}Users\\me")),
            format!("{SHADOW_TOP}Users")
        );
        assert_eq!(parent_path(SHADOW_TOP), THIS_PC);
        assert_eq!(volume_of(&format!("{SHADOW_TOP}Users\\a.txt")), without_slash);
        assert_eq!(shadow_name(&format!("{SHADOW_TOP}Users\\me")), "Shadow copy 7");
        set_shadow_name(SHADOW_TOP, "C: on 2 Nov");
        assert_eq!(shadow_name(&format!("{SHADOW_TOP}Users")), "C: on 2 Nov");
        clear_shadow_names();
    }

    #[test]
    fn archive_paths() {
        assert!(in_archive_path("C:\\a\\report.docx\\word") && in_archive_path("C:\\a\\b.7z"));
        assert!(!in_archive_path("C:\\a\\docx\\b") && !in_archive_path("C:\\a\\b.zipper"));
        assert_eq!(parent_path("C:\\D\u{f6}\\photos.zip"), "C:\\D\u{f6}");
    }

    #[test]
    fn recycle_bin_is_a_place() {
        assert!(is_recycle_bin(RECYCLE_BIN) && is_recycle_bin("SHELL:recyclebinfolder"));
        assert!(!is_recycle_bin("C:\\$Recycle.Bin"));
        assert!(is_root(RECYCLE_BIN) && parent_path(RECYCLE_BIN) == THIS_PC);
        assert!(!is_folder_path(RECYCLE_BIN) && !is_folder_path(THIS_PC));
        assert!(is_folder_path("C:\\") && is_folder_path("C:\\a.zip\\b"));
    }

    #[test]
    fn drops() {
        assert_eq!(
            droppable(&strings(&["C:\\a\\x.txt", "C:\\b\\y.txt"]), "C:\\a"),
            strings(&["C:\\b\\y.txt"])
        );
        assert_eq!(droppable(&strings(&["C:\\a"]), "C:\\a"), Vec::<String>::new());
        assert_eq!(droppable(&strings(&["C:\\a"]), "C:\\a\\sub"), Vec::<String>::new());
        assert_eq!(droppable(&strings(&["C:\\ab"]), "C:\\a\\sub"), strings(&["C:\\ab"]));
        assert_eq!(droppable(&strings(&["D:\\photos"]), "C:\\"), strings(&["D:\\photos"]));
        // A share takes a drop, the list of what a server shares doesn't.
        assert_eq!(droppable(&strings(&["C:\\a"]), "\\\\nas\\photos"), strings(&["C:\\a"]));
        assert_eq!(droppable(&strings(&["C:\\a"]), "\\\\nas"), Vec::<String>::new());
    }

    #[test]
    fn small_places_and_names() {
        assert!(is_recent("shell:RECENT") && is_gallery("Shell:gallery") && !is_recent(GALLERY));
        assert_eq!(plugin_place("Plugin:git/A/B"), Some(("git", "A/B")));
        for other in [
            "plugin:git",
            "plugin:/A",
            "plugin:git/",
            "plugins:git/A",
            "plugi",
            "D:\\plugin:git/A",
        ] {
            assert_eq!(plugin_place(other), None, "{other}");
        }
        assert_eq!(base_name("C:\\a\\b\\"), "b");
        assert_eq!(base_name("C:\\"), "C:");
        assert_eq!(base_name("\\"), "\\");
        assert_eq!(parent_path("relative"), THIS_PC);
        assert_eq!(parent_path("/a"), "/");
        assert!(same_path("\u{c4}\\", "\u{e4}"));
    }

    #[test]
    fn a_compressed_tar_has_a_two_part_extension() {
        assert_eq!(extension_start("report.pdf", false), Some(6));
        assert_eq!(extension_start("a.b.c", false), Some(3));
        for ext in ["gz", "zst", "xz", "bz2", "lz4", "GZ"] {
            let name = format!("backup.tar.{ext}");
            assert_eq!(extension_start(&name, false), Some(6), "{name}");
        }
        assert_eq!(extension_start("BACKUP.TAR.GZ", false), Some(6));
        // A lone .gz, a tar that isn't compressed, and a name that is only ".tar.gz" are single extensions.
        assert_eq!(extension_start("notes.gz", false), Some(5));
        assert_eq!(extension_start("backup.tar", false), Some(6));
        assert_eq!(extension_start(".tar.gz", false), Some(4));
        assert_eq!(extension_start("mytar.gz", false), Some(5));
        assert_eq!(extension_start("a.tar.zip", false), Some(5));
    }

    #[test]
    fn folders_and_names_without_an_extension_have_none() {
        assert_eq!(extension_start("v1.tar.gz", true), None);
        assert_eq!(extension_start("Makefile", false), None);
        assert_eq!(extension_start(".gitignore", false), None);
        assert_eq!(extension_start("trailing.", false), Some(8));
    }

    #[test]
    fn the_extension_start_is_on_a_character_boundary() {
        let name = "تقرير.tar.xz";
        let at = extension_start(name, false).expect("an extension");
        assert_eq!(name.cut(..at), "تقرير");
        assert_eq!(extension_start("é.tar.gz", false), Some(2));
    }
}
