//! A folder in an archive listed and a typed path resolved as folders on disk are, and an archive summed up for the
//! preview pane.

use super::locate::{is_archive_name, locate};
use super::open::{enter, spot};
use super::tree::ROOT;
use super::{Error, Failure, Format, Spot, codec, guarded, state};
use crate::fsx::{self, InArchive, Resolved, ms_since};
use crate::host::async_runtime::spawn_blocking;
use glint_model::cut::Cut;
use std::path::Path;
use std::time::Instant;

/// The first `parts` parts of `path`: where an archive's own path ends in the path of a folder in it.
pub(super) fn prefix(path: &str, parts: usize) -> &str {
    let mut seen = 0;
    let mut in_part = false;
    for (i, c) in path.char_indices() {
        let separator = c == '\\' || c == '/';
        if !separator && !in_part {
            in_part = true;
            seen += 1;
        } else if separator && in_part {
            in_part = false;
            if seen == parts {
                return path.cut(..i);
            }
        }
    }
    path
}

fn parts(path: &str) -> usize {
    path.split(['\\', '/']).filter(|p| !p.is_empty()).count()
}

/// Lists a folder in an archive (or an archive's top) for `fsx::list_folder`. None when `path` doesn't go into an
/// archive.
#[must_use]
pub fn list(path: &str, started: Instant) -> Option<Result<fsx::Listing, Failure>> {
    let found = spot(path)?;
    Some(found.and_then(|mut spot| {
        if !spot.node().dir {
            // An archive inside an archive is a folder too.
            let (inside, was_cached) = guarded(|| enter(&spot.archive, spot.node))?;
            if !was_cached {
                spot.read_ms += inside.read_ms;
            }
            spot = Spot {
                cached: spot.cached && was_cached,
                read_ms: spot.read_ms,
                archive: inside,
                node: ROOT,
            };
        }
        let tree = &spot.archive.tree;
        let entries = spot
            .node()
            .children
            .iter()
            .map(|&c| {
                let node = tree.node(c);
                fsx::Entry {
                    name: node.name.to_string().into(),
                    path: None,
                    dir: node.dir,
                    size: node.size,
                    modified: node.modified,
                    attrs: node.attrs,
                    ..fsx::Entry::default()
                }
            })
            .collect();
        let archive = InArchive {
            path: prefix(path, parts(&spot.archive.path)).to_string(),
            outer: prefix(path, parts(&spot.archive.outer)).to_string(),
            format: spot.archive.format.label(),
            entries: u32::try_from(tree.len()).unwrap_or(u32::MAX),
            cached: spot.cached,
            read_ms: spot.read_ms,
        };
        Ok(fsx::Listing::Folder {
            path: path.to_string(),
            entries,
            elapsed: ms_since(started),
            from_index: false,
            archive: Some(archive),
        })
    }))
}

/// Checks a typed path that goes into an archive: the archive file itself and its folders are
/// folders. None when it doesn't go into one.
#[must_use]
pub fn resolve(path: &str) -> Option<Result<Resolved, Failure>> {
    let found = spot(path)?;
    Some(found.map(|spot| Resolved {
        path: path.to_string(),
        dir: spot.node().dir || is_archive_name(&spot.node().name),
    }))
}

/// Compressed streams bigger than this aren't read just because they're selected.
const PEEK_LIMIT: u64 = 64 << 20;

/// What the preview pane says about an archive, without reading a big compressed one whole.
#[derive(Debug)]
pub struct Peek {
    /// The format's name, as [`Format::label`] gives it.
    pub format: &'static str,
    /// The archive file's size in bytes.
    pub packed: u64,
    /// Its files and folders, and what they unpack to, once its list of entries is read.
    pub entries: Option<u32>,
    /// What the entries take once unpacked, in bytes. None when the list wasn't read.
    pub unpacked: Option<u64>,
}

/// What an archive holds at a glance: its format, sizes and entries, read from the archive or, for a big compressed
/// stream not in memory yet, from its name and size.
///
/// # Errors
///
/// When `path` isn't an archive Glint reads, or the archive can't be read.
pub async fn archive_peek(path: String) -> Result<Peek, Error> {
    spawn_blocking(move || {
        let found = locate(&path).ok_or(Error::NotAnArchive)?;
        // A big compressed stream on disk that isn't in memory yet: only what its
        // name and size say.
        let stream = matches!(found.format, Format::Tar(c) | Format::Single(c) if c != codec::Codec::Plain);
        let in_memory = state().opened.iter().any(|o| o.path.eq_ignore_ascii_case(&path));
        if stream && found.inner.is_empty() && !in_memory {
            let packed = fsx::stat(Path::new(&found.outer)).map_or(0, |e| e.size);
            if packed > PEEK_LIMIT {
                return Ok(Peek {
                    format: found.format.label(),
                    packed,
                    entries: None,
                    unpacked: None,
                });
            }
        }
        let spot = spot(&path).ok_or(Error::NotAnArchive)??;
        let (archive, node) = if spot.node().dir {
            (spot.archive.clone(), spot.node)
        } else {
            (guarded(|| enter(&spot.archive, spot.node))?.0, ROOT)
        };
        let packed = if found.inner.is_empty() {
            fsx::stat(Path::new(&found.outer)).map_or(0, |e| e.size)
        } else {
            spot.node().size
        };
        Ok(Peek {
            format: archive.format.label(),
            packed,
            entries: Some(u32::try_from(archive.tree.len()).unwrap_or(u32::MAX)),
            unpacked: Some(archive.tree.node(node).size),
        })
    })
    .await?
}
