//! Matching a requested selection against a listing.

use glint_model::paths::same_path;
use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt as _;
use std::path::{Path, PathBuf};

/// The entries of `entries` whose paths match `wanted`, ignoring case and a trailing separator, with the
/// path as the listing spells it, in the order asked. Case is ignored in text only: a path that isn't valid
/// Unicode matches only as the listing spells it.
pub(in crate::explorer) fn match_selection(
    entries: &[glint_model::entries::FileEntry],
    wanted: &[PathBuf],
) -> Vec<PathBuf> {
    if wanted.is_empty() || entries.is_empty() {
        return Vec::new();
    }
    let mut found: Vec<Option<&Path>> = vec![None; wanted.len()];
    let mut asked: Vec<(usize, &str)> = Vec::with_capacity(wanted.len());
    for (at, path) in wanted.iter().enumerate() {
        match path.to_str() {
            Some(text) => asked.push((at, text.trim_end_matches(['\\', '/']))),
            None => {
                found[at] = entries
                    .iter()
                    .find(|e| e.path.as_os_str() == path.as_os_str())
                    .map(|e| e.path.as_path());
            }
        }
    }
    match_text(entries, &asked, &mut found);
    found.into_iter().flatten().map(Path::to_path_buf).collect()
}

/// Puts in `found` the entry each of `asked` names: `asked` holds a place in `found` and a path as text, without a
/// closing separator, to match in any case.
///
/// Only entries as long as something asked for are lowercased: a big folder read again (a change on disk)
/// with a few items selected doesn't lowercase every path in it.
pub(in crate::explorer) fn match_text<'a>(
    entries: impl IntoIterator<Item = &'a glint_model::entries::FileEntry>,
    asked: &[(usize, &str)],
    found: &mut [Option<&'a Path>],
) {
    if asked.is_empty() {
        return;
    }
    // Fast path for small selections: avoid building a huge HashMap (up to 100k lowercased Strings in
    // uniform-length folders like `IMG_000001.JPG`).
    if asked.len() <= 32 {
        if asked.iter().all(|(_, p)| p.is_ascii()) {
            let mut min_len = usize::MAX;
            let mut max_len = 0usize;
            for (_, p) in asked {
                min_len = min_len.min(p.len());
                max_len = max_len.max(p.len());
            }
            for e in entries {
                // An ASCII byte stands for itself in an `OsStr`, so ASCII paths compare as bytes.
                let bytes = e.path.as_os_str().as_encoded_bytes();
                if bytes.len() < min_len || bytes.len() > max_len || !bytes.is_ascii() {
                    continue;
                }
                for &(at, p) in asked {
                    if p.len() == bytes.len() && bytes.eq_ignore_ascii_case(p.as_bytes()) {
                        found[at] = Some(&e.path);
                    }
                }
            }
        } else {
            let lowered: Vec<(usize, usize, String)> = asked
                .iter()
                .map(|&(at, p)| (at, utf16_len(OsStr::new(p)), p.to_lowercase()))
                .collect();
            for e in entries {
                let len = utf16_len(e.path.as_os_str());
                if !lowered.iter().any(|(_, l, _)| *l == len) {
                    continue;
                }
                let Some(text) = e.path.to_str() else {
                    continue;
                };
                let lower = text.to_lowercase();
                for (at, l, p) in &lowered {
                    if *l == len && lower == *p {
                        found[*at] = Some(&e.path);
                    }
                }
            }
        }
        return;
    }
    let lengths: HashSet<usize> = asked.iter().map(|(_, p)| utf16_len(OsStr::new(p))).collect();
    let by_lower: HashMap<String, &Path> = entries
        .into_iter()
        .filter(|e| lengths.contains(&utf16_len(e.path.as_os_str())))
        .filter_map(|e| Some((e.path.to_str()?.to_lowercase(), e.path.as_path())))
        .collect();
    for &(at, p) in asked {
        found[at] = by_lower.get(&p.to_lowercase()).copied();
    }
}

/// Whether `a` and `b` name the same item: as text, in any case and with or without a closing separator, or unit
/// by unit when either isn't valid Unicode.
#[must_use]
pub fn same_item(a: &Path, b: &Path) -> bool {
    match (a.to_str(), b.to_str()) {
        (Some(a), Some(b)) => same_path(a, b),
        _ => a.as_os_str() == b.as_os_str(),
    }
}

/// A name's or a path's length in UTF-16 units, as Windows counts a name. Most paths are ASCII, one unit a byte:
/// told at once.
pub(super) fn utf16_len(text: &OsStr) -> usize {
    let bytes = text.as_encoded_bytes();
    if bytes.is_ascii() {
        bytes.len()
    } else {
        text.encode_wide().count()
    }
}
