//! Single entries extracted on demand. Temp copies serve previews, thumbnails and opening a file, and text previews
//! read a file's first bytes.

use super::extract::Extraction;
use super::locate::is_inside;
use super::open::spot;
use super::read::{ItemIndex, Source};
use super::{
    Bomb, COPIES_KEPT, Copied, Error, Failure, MAX_RATIO, NESTED_MAX, Opened, PREVIEW_BUDGET, RATIO_FLOOR, Refused,
    THUMB_BUDGET, extract, guarded, state,
};
use crate::device;
use crate::host::async_runtime::spawn_blocking;
use crate::xray::DownloadMark;
use glint_model::paths::{into_text, is_device_path};
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, PoisonError};

/// Why a single entry is extracted, which sets how big it may be.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Purpose {
    Thumbnail,
    Preview,
    Open,
    Nested,
}

impl Purpose {
    /// The most an entry may cost to extract for it, and what a bigger one is refused as.
    fn budget(self) -> (u64, Refused) {
        match self {
            Purpose::Thumbnail => (THUMB_BUDGET, Refused::Preview),
            Purpose::Preview => (PREVIEW_BUDGET, Refused::Preview),
            Purpose::Nested => (NESTED_MAX, Refused::Open),
            Purpose::Open => (u64::MAX, Refused::Open),
        }
    }
}

/// Refuses an entry that looks like a bomb: one that expands more than `MAX_RATIO` times over
/// what's stored of it, once it's past `RATIO_FLOOR`.
///
/// # Errors
///
/// `Failure::Bomb` when the entry expands too far.
pub(super) fn check_ratio(source: &Source, item: ItemIndex, size: u64) -> Result<(), Failure> {
    let ratio = source.ratio(item, size);
    if size > RATIO_FLOOR && ratio > MAX_RATIO {
        return Err(Failure::Bomb(Bomb::Expands { ratio, size }));
    }
    Ok(())
}

/// The entries to read along with `node`: for a thumbnail or a preview, the cheaper thumbnails
/// of the same solid block that aren't copied yet (`is_copied` says which are).
fn read_together(archive: &Opened, node: u32, purpose: Purpose, is_copied: &dyn Fn(u32) -> bool) -> Vec<u32> {
    let mut wanted = vec![node];
    let item = archive.tree.node(node).item as ItemIndex;
    if let (Some(b), Purpose::Thumbnail | Purpose::Preview) = (archive.source.block_of(item), purpose) {
        let before = archive.source.cost(item, 0);
        for &other in archive.block_members(b) {
            let o = archive.tree.node(other);
            // Cheapest tests first: this runs over every entry of the block.
            if other != node
                && o.size <= THUMB_BUDGET
                && archive.source.cost(o.item as ItemIndex, 0) < before
                && has_thumbnail(&o.name)
                && !is_copied(other)
            {
                wanted.push(other);
                if wanted.len() >= 200 {
                    break;
                }
            }
        }
    }
    wanted
}

/// What the copy of the file `node` of `archive` is found by. Whether the archive is `marked` as downloaded belongs to
/// it: unblocking one changes neither its size nor its date, and a copy made before stays blocked.
pub(super) fn key_of(archive: &Opened, node: u32, marked: bool) -> String {
    format!(
        "{}|{}|{}|{}|{marked}",
        archive.path.to_lowercase(),
        archive.tree.path_of(node).to_lowercase(),
        archive.stamp.0,
        archive.stamp.1
    )
}

/// A temp copy of the file `node` of `archive`, read-only, made once and reused while the app runs. One out of a
/// downloaded archive is marked as that is.
///
/// # Errors
///
/// When the entry is a folder, has a problem of its own, is over the budget or a bomb, or can't be extracted.
pub(super) fn copy_of(archive: &Arc<Opened>, node: u32, purpose: Purpose) -> Result<PathBuf, Failure> {
    let n = archive.tree.node(node);
    if n.dir {
        return Err(Failure::NotAFolder);
    }
    let item = n.item as ItemIndex;
    if let Some(problem) = archive.source.problem(item) {
        return Err(problem);
    }
    let (budget, refused) = purpose.budget();
    let cost = archive.source.cost(item, n.size);
    if cost > budget {
        return Err(Failure::TooBig { size: cost, refused });
    }
    check_ratio(&archive.source, item, n.size)?;
    let mark = DownloadMark::on(Path::new(&archive.outer));
    let key = |node: u32| key_of(archive, node, mark.is_some());
    let cached = |key: &str| {
        let mut state = state();
        let copied = state.copies.get_mut(key).filter(|copied| copied.file.exists())?;
        copied.given |= purpose == Purpose::Open;
        Some(copied.file.clone())
    };
    if let Some(path) = cached(&key(node)) {
        return Ok(path);
    }
    // One read at a time of each 7z block (each entry, in a zip): two requests for one file (its
    // thumbnail and its preview) get one copy, and two thumbnails from one solid block one read.
    let block = archive.source.block_of(item);
    let unit = (archive.path.to_lowercase(), block.map_or((false, item), |b| (true, b)));
    let lock = state().reading.entry(unit.clone()).or_default().clone();
    let reading = lock.lock().unwrap_or_else(PoisonError::into_inner);
    let done_reading = || {
        drop(reading);
        let mut state = state();
        // Nobody else waits for it (they'd hold it too): forget it.
        if Arc::strong_count(&lock) <= 2 {
            state.reading.remove(&unit);
        }
    };
    if let Some(path) = cached(&key(node)) {
        done_reading();
        return Ok(path);
    }
    let wanted = read_together(archive, node, purpose, &|other| cached(&key(other)).is_some());
    let total = wanted
        .iter()
        .fold(0u64, |total, &w| total.saturating_add(archive.tree.node(w).size));
    let is_protected = |node: u32| archive.is_protected(archive.tree.node(node).item as ItemIndex);
    let extraction = match purpose {
        Purpose::Nested => Extraction::Nested,
        _ if wanted.iter().any(|&w| is_protected(w)) => Extraction::Protected,
        Purpose::Thumbnail | Purpose::Preview | Purpose::Open => Extraction::Open,
    };
    let folder = extract::new_folder(extraction)?;
    extract::check_space(&folder, total, extract::SPACE_MARGIN)?;
    let mut dests = HashMap::new();
    for (i, &w) in wanted.iter().enumerate() {
        // Each in a folder of its own, so it keeps its name.
        let dest = extract::inside(&folder, &[&i.to_string(), &archive.tree.node(w).name])?;
        dests.insert(archive.tree.node(w).item as ItemIndex, (w, dest));
    }
    let items: Vec<ItemIndex> = dests.keys().copied().collect();
    let mut done = Vec::new();
    let mut failure = None;
    let failed = archive.source.read_each(
        &archive.file,
        &items,
        &mut |item, reader| {
            // `read_each` gives only the items asked for, which are the keys of `dests`.
            let Some((w, dest)) = dests.get(&item) else {
                return true;
            };
            let n = archive.tree.node(*w);
            let entry = extract::Entry {
                size: Some(n.size),
                modified: n.modified,
                mark: mark.as_ref(),
                read_only: true,
            };
            match extract::write_entry(reader, dest, entry, &mut |_| true) {
                Ok(()) => done.push((*w, dest.clone())),
                Err(e) if *w == node => failure = Some(e),
                Err(_) => {}
            }
            true
        },
        &mut |_| true,
    );
    keep(done.into_iter().map(|(w, file)| {
        let copied = Copied {
            file,
            protected: is_protected(w),
            given: purpose == Purpose::Open,
            nested: purpose == Purpose::Nested,
        };
        (key(w), copied)
    }));
    done_reading();
    if let Some(e) = failure.or_else(|| failed.into_iter().find(|(i, _)| *i == item).map(|(_, e)| e)) {
        return Err(e);
    }
    cached(&key(node)).ok_or(Failure::NotFound)
}

/// Keeps `copies`, each with its key, for the next time they're wanted. Old ones are forgotten (not deleted: one may be
/// open in another app); they go when the app closes, or before that with their archive's password.
fn keep(copies: impl Iterator<Item = (String, Copied)>) {
    let mut state = state();
    for (key, copied) in copies {
        state.copy_order.push(key.clone());
        state.copies.insert(key, copied);
    }
    let extra = state.copy_order.len().saturating_sub(COPIES_KEPT);
    for key in state.copy_order.drain(..extra).collect::<Vec<_>>() {
        if let Some(copied) = state.copies.remove(&key)
            && copied.goes_when_locked()
        {
            state.astray.push((key, copied));
        }
    }
}

/// Types Windows makes thumbnails of that are worth keeping while reading through a solid block.
fn has_thumbnail(name: &str) -> bool {
    let ext = name
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default();
    matches!(
        ext.as_str(),
        "jpg"
            | "jpeg"
            | "png"
            | "gif"
            | "bmp"
            | "webp"
            | "tif"
            | "tiff"
            | "heic"
            | "heif"
            | "avif"
            | "jxl"
            | "ico"
            | "jfif"
            | "dng"
            | "cr2"
            | "nef"
            | "arw"
            | "mp4"
            | "mov"
            | "m4v"
            | "wmv"
            | "avi"
            | "mkv"
            | "pdf"
    )
}

/// The first `limit` bytes of a file in an archive or on a phone (and whether there's more), for text previews. None for
/// one on a disk.
#[must_use]
pub fn read_prefix(path: &str, limit: usize) -> Option<Result<(Vec<u8>, bool), Failure>> {
    if is_device_path(path) {
        return Some(device::head_of(path, limit));
    }
    if !is_inside(path) {
        return None;
    }
    let found = spot(path)?;
    Some(found.and_then(|spot| guarded(|| head_of(&spot.archive, spot.node, limit))))
}

/// The first `limit` bytes of the file `node` of `archive`, and whether there's more.
///
/// # Errors
///
/// When the entry is a folder, has a problem of its own, is over the preview budget, or can't be read.
pub(super) fn head_of(archive: &Opened, node: u32, limit: usize) -> Result<(Vec<u8>, bool), Failure> {
    let n = archive.tree.node(node);
    if n.dir {
        return Err(Failure::NotAFolder);
    }
    let item = n.item as ItemIndex;
    if let Some(problem) = archive.source.problem(item) {
        return Err(problem);
    }
    let cost = archive.source.cost(item, 0).saturating_add((limit as u64).min(n.size));
    if cost > PREVIEW_BUDGET {
        return Err(Failure::TooBig {
            size: cost,
            refused: Refused::Preview,
        });
    }
    let mut bytes = Vec::new();
    let mut error = None;
    let failed = archive.source.read_each(
        &archive.file,
        &[item],
        &mut |_, reader| {
            if let Err(e) = reader.take(limit as u64 + 1).read_to_end(&mut bytes) {
                error = Some(Failure::from(e));
            }
            false
        },
        &mut |_| true,
    );
    if let Some(e) = error.or_else(|| {
        failed
            .into_iter()
            .map(|(_, e)| e)
            .find(|e| !matches!(e, Failure::Cancelled))
    }) {
        return Err(e);
    }
    let more = bytes.len() > limit;
    bytes.truncate(limit);
    Ok((bytes, more))
}

/// For `thumbs`: the temp copy of a file in an archive to make a thumbnail from. None when `path`
/// isn't in an archive; an error when there's none to make (too big, encrypted…).
#[must_use]
pub fn thumbnail_source(path: &str) -> Option<Result<String, Failure>> {
    if !is_inside(path) {
        return None;
    }
    let found = spot(path)?;
    // The thumbnail queue takes a path as text.
    Some(
        found
            .and_then(|spot| guarded(|| copy_of(&spot.archive, spot.node, Purpose::Thumbnail)))
            .map(into_text),
    )
}

/// What a file in an archive or on a phone is copied out for, which sets how big it may be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExtractPurpose {
    /// To preview it, within the preview's budget.
    Preview,
    /// To open it with its app, at any size.
    Open,
}

/// A file in an archive extracted to a temp copy, to preview it (within a budget) or to open it as `purpose` says. One on
/// a phone is copied from there in the same way. The copy is read-only, since changes to it can't go back.
///
/// # Errors
///
/// When `path` is neither in an archive nor on a phone, or the file can't be had (too big, encrypted, damaged).
pub async fn archive_extract(path: String, purpose: ExtractPurpose) -> Result<String, Error> {
    spawn_blocking(move || {
        if is_device_path(&path) {
            return Ok(device::copy_of(&path, purpose)?);
        }
        let purpose = match purpose {
            ExtractPurpose::Preview => Purpose::Preview,
            ExtractPurpose::Open => Purpose::Open,
        };
        let spot = spot(&path).ok_or(Error::NotInArchive)??;
        let copy = guarded(|| copy_of(&spot.archive, spot.node, purpose))?;
        // The window takes the copy as text.
        Ok(into_text(copy))
    })
    .await?
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::hint::black_box;
    use std::time::{Duration, Instant};

    /// A read together as it was before the index: every node of the tree, in order.
    fn scan(archive: &Opened, node: u32) -> usize {
        let mut wanted = vec![node];
        let item = archive.tree.node(node).item as ItemIndex;
        if let Some(b) = archive.source.block_of(item) {
            let before = archive.source.cost(item, 0);
            for (other, o) in archive.tree.nodes.iter().enumerate() {
                let other = crate::archive::tree::number(other);
                if other != node
                    && !o.dir
                    && o.size <= THUMB_BUDGET
                    && archive.source.block_of(o.item as ItemIndex) == Some(b)
                    && archive.source.cost(o.item as ItemIndex, 0) < before
                    && has_thumbnail(&o.name)
                    && wanted.len() < 200
                {
                    wanted.push(other);
                }
            }
        }
        wanted.len()
    }

    /// The middle of five runs, in nanoseconds, and the least and most.
    fn median_ns(mut runs: Vec<Duration>) -> (f64, f64, f64) {
        runs.sort();
        let at = |i: usize| glint_model::num::nearest_f64(runs[i].as_nanos());
        (at(runs.len() / 2), at(0), at(runs.len() - 1))
    }

    fn timed(mut work: impl FnMut()) -> (f64, f64, f64) {
        median_ns(
            (0..5)
                .map(|_| {
                    let started = Instant::now();
                    work();
                    started.elapsed()
                })
                .collect(),
        )
    }

    /// A solid 7z of `entries` small pictures, `block` entries to a block (0: all of them in one).
    fn archive_of(dir: &Path, entries: u32, block: u32) -> PathBuf {
        let path = dir.join(format!("many-{entries}-{block}.7z"));
        let mut writer = sevenz_rust2::ArchiveWriter::create(&path).unwrap();
        let data = [7u8; 4];
        let mut left = entries;
        while left > 0 {
            let take = if block == 0 { left } else { left.min(block) };
            let names: Vec<String> = (0..take)
                .map(|i| format!("pics/{:06}.jpg", entries - left + i))
                .collect();
            let headers: Vec<_> = names.iter().map(|n| sevenz_rust2::ArchiveEntry::new_file(n)).collect();
            let readers: Vec<_> = names
                .iter()
                .map(|_| sevenz_rust2::SourceReader::new(&data[..]))
                .collect();
            writer.push_archive_entries(headers, readers).unwrap();
            left -= take;
        }
        writer.finish().unwrap();
        path
    }

    /// One read together, the scan it did before, and the index build, on a solid 7z of many entries:
    /// run with --ignored --nocapture, in release.
    #[test]
    #[ignore = "a timing run for release builds, read by hand with --nocapture"]
    fn a_blocks_read_together_is_worth_an_index() {
        for entries in [10_000u32, 100_000] {
            for block in [0u32, 1_000] {
                let dir = std::env::temp_dir().join(format!("glint-blocks-{entries}-{block}-{}", std::process::id()));
                std::fs::create_dir_all(&dir).unwrap();
                let path = archive_of(&dir, entries, block);
                let p = path.to_str().unwrap().to_string();
                let spot = spot(&format!("{p}\\pics\\{:06}.jpg", entries / 2)).unwrap().unwrap();
                let archive = &spot.archive;
                let node = spot.node;
                let b = archive
                    .source
                    .block_of(archive.tree.node(node).item as ItemIndex)
                    .unwrap();
                let (scanned, scanned_low, scanned_high) = timed(|| {
                    black_box(scan(archive, node));
                });
                let started = Instant::now();
                let members = archive.block_members(b).len();
                let built = glint_model::num::nearest_f64(started.elapsed().as_nanos());
                let (indexed, indexed_low, indexed_high) = timed(|| {
                    black_box(read_together(archive, node, Purpose::Thumbnail, &|_| false).len());
                });
                // Twenty previews in a row: the first builds the index, the rest only look it up.
                let before = scanned * 20.;
                let after = built + indexed * 19.;
                println!(
                    "{entries:>6} entries, {block:>4} to a block ({members} here): \
                     scan {scanned:>9.0} [{scanned_low:.0}..{scanned_high:.0}], build {built:>9.0}, \
                     a read after it {indexed:>8.0} [{indexed_low:.0}..{indexed_high:.0}], \
                     20 reads {before:>10.0} -> {after:>9.0} ns"
                );
                std::fs::remove_dir_all(&dir).unwrap();
            }
        }
    }
}
