//! Where a path goes into an archive, told by the names on its way or by a file's first bytes.

use super::open::stamp_of;
use super::{Format, msi, state};
use crate::fsx;
use glint_model::cut::Cut;
use std::io::Read;
use std::path::Path;

/// Whether Enter opens files with this name like folders (zip, 7z…). A .docx or .jar is a zip too,
/// but Enter opens it in its app; "Open as archive" looks inside.
#[must_use]
pub fn is_archive_name(name: &str) -> bool {
    Format::of(name).is_some()
}

/// Where a path goes into an archive: the archive file on disk, the path inside it ("\" between
/// folders, "" for its top), and how the archive is read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Located {
    /// The archive file on disk.
    pub outer: String,
    /// The path inside the archive, with `\` between folders. Empty for its top.
    pub inner: String,
    /// How the archive is read.
    pub format: Format,
}

/// The archive file on disk that `path` goes into (or is). None for anything else, including a
/// folder named like an archive. Only parts of the path named like archives (or found to be one by
/// `sniff`) are looked at on disk, so plain folders cost nothing.
#[must_use]
pub fn locate(path: &str) -> Option<Located> {
    let any_sniffed = !state().sniffed.is_empty();
    let mut start = 0;
    loop {
        let end = path.cut(start..).find(['\\', '/']).map_or(path.len(), |i| start + i);
        let claimed = Format::claimed(path.cut(start..end)).map(|(format, _)| format);
        let format = match claimed {
            Some(format) => fsx::stat(Path::new(path.cut(..end)))
                .is_some_and(|e| !e.dir)
                .then_some(format),
            None if any_sniffed => sniffed(path.cut(..end)),
            None => None,
        };
        if let Some(format) = format {
            let inner = path
                .get(end + 1..)
                .unwrap_or("")
                .trim_matches(['\\', '/'])
                .replace('/', "\\");
            return Some(Located {
                outer: path.cut(..end).to_string(),
                inner,
                format,
            });
        }
        if end >= path.len() {
            return None;
        }
        start = end + 1;
    }
}

/// A file `sniff` found to be an archive, if it's still the same file.
fn sniffed(path: &str) -> Option<Format> {
    let key = path.to_lowercase();
    let (stamp, format) = *state().sniffed.get(&key)?;
    if stamp_of(path).ok() == Some(stamp) {
        return Some(format);
    }
    state().sniffed.remove(&key);
    None
}

/// What a file is by its first bytes, if it's an archive Glint reads. A compound file (as MSI
/// packages are, and old Office documents) is a package only if its root says so.
fn detect_file(path: &Path) -> Option<Format> {
    let mut head = Vec::with_capacity(4096);
    std::fs::File::open(path).ok()?.take(4096).read_to_end(&mut head).ok()?;
    Format::detect(&head).or_else(|| {
        (head.starts_with(b"\xD0\xCF\x11\xE0\xA1\xB1\x1A\xE1") && msi::is_package(path)).then_some(Format::Msi)
    })
}

/// For a path that leads into or is a file not named like an archive (a renamed zip, a .bin that's
/// a 7z, an archive opened with "Open as archive"): reads the first bytes of the deepest file on the
/// way, and remembers it when it's an archive, so `locate` finds it from then on. True when it is one.
/// Called only once a path fails as a folder, so plain folders never pay for it.
#[must_use]
pub fn sniff(path: &str) -> bool {
    let mut end = path.trim_end_matches(['\\', '/']).len();
    loop {
        let prefix = path.cut(..end);
        if let Some(found) = fsx::stat(Path::new(prefix)) {
            if found.dir || Format::claimed(prefix).is_some() {
                return false;
            }
            let Some(format) = detect_file(Path::new(prefix)) else {
                return false;
            };
            state()
                .sniffed
                .insert(prefix.to_lowercase(), ((found.size, found.modified), format));
            return true;
        }
        match prefix.rfind(['\\', '/']) {
            Some(at) if at > 2 => end = at,
            _ => return false,
        }
    }
}

/// Whether `path` is something inside an archive (not the archive file itself).
#[must_use]
pub fn is_inside(path: &str) -> bool {
    locate(path).is_some_and(|found| !found.inner.is_empty())
}

/// Whether `path` could be inside an archive, told from its names alone, without the disk: a folder on its way is
/// named like an archive, or some file has been found to be one by its first bytes. [`is_inside`] is the answer;
/// this says when asking it (which looks at the disk) can be skipped.
#[must_use]
pub fn maybe_inside(path: &str) -> bool {
    !state().sniffed.is_empty() || named_inside(path)
}

/// Whether a folder on `path`'s way is named like an archive.
pub(super) fn named_inside(path: &str) -> bool {
    let mut parts: Vec<&str> = path.split(['\\', '/']).filter(|part| !part.is_empty()).collect();
    parts.pop();
    parts.iter().any(|part| Format::claimed(part).is_some())
}

/// Whether files can't be written into `path`: an archive, or a folder in one.
#[must_use]
pub fn is_read_only(path: &str) -> bool {
    locate(path).is_some()
}
