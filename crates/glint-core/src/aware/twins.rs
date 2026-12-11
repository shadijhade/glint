//! Other files on this PC with the same bytes as one file.
//!
//! The index finds the files of exactly the same size, BLAKE3 proves which of them
//! are the same bytes.

use glint_model::paths::into_text;
use rayon::prelude::*;
use shadui_index::proto::HitOf;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::PoisonError;
use std::sync::atomic::{AtomicBool, Ordering};

/// Below this a file says nothing (empty files and tiny config files are all alike).
const LEAST: u64 = 1024;
/// Above this the proof costs too much to be free.
const MOST: u64 = 256 * 1024 * 1024;
/// More files than this of one size: the size is too common to say anything about.
const MOST_CANDIDATES: usize = 64;

/// The files on this PC whose bytes are exactly those of the file at `path` (`size` bytes long): found by size
/// in the instant search index, proved by BLAKE3. `Some(empty)` when there is none; None when it can't be said
/// (no index, a size too common or out of range, stopped).
pub fn twins(path: &Path, size: u64, stop: &AtomicBool) -> Option<Vec<String>> {
    if !(LEAST..=MOST).contains(&size) || stop.load(Ordering::Relaxed) {
        return None;
    }
    let candidates = same_size(path, size)?;
    let found = proved(path, size, candidates, stop)?;
    // `Probed::twins` holds text, which the window shows and opens.
    Some(found.into_iter().map(into_text).collect())
}

/// The `candidates` whose bytes are exactly those of the file at `path`, `size` bytes long; None when stopped or
/// when that file can't be read.
fn proved(path: &Path, size: u64, candidates: Vec<PathBuf>, stop: &AtomicBool) -> Option<Vec<PathBuf>> {
    if candidates.is_empty() {
        return Some(Vec::new());
    }
    // For files larger than 16 KB, compare the first and last 4 KB before reading whole files for BLAKE3:
    // eliminates non-duplicate same-sized candidates in two small seeks.
    let candidates = if size > 16 * 1024 {
        let Sampled::Sample(mine_edges) = sample_edges(path, size, stop) else {
            return None;
        };
        let checked: Vec<Sampled> = candidates.par_iter().map(|c| sample_edges(c, size, stop)).collect();
        if checked.iter().any(|s| matches!(s, Sampled::Stopped)) {
            return None;
        }
        let filtered: Vec<PathBuf> = candidates
            .into_iter()
            .zip(checked)
            .filter(|(_, s)| matches!(s, Sampled::Sample(edges) if *edges == mine_edges))
            .map(|(c, _)| c)
            .collect();
        if filtered.is_empty() {
            return Some(Vec::new());
        }
        filtered
    } else {
        candidates
    };
    let Hashed::Hash(mine) = hash_file(path, size, stop) else {
        return None;
    };
    let theirs: Vec<Hashed> = candidates.par_iter().map(|c| hash_file(c, size, stop)).collect();
    if theirs.iter().any(|h| matches!(h, Hashed::Stopped)) {
        return None;
    }
    Some(
        candidates
            .into_iter()
            .zip(theirs)
            .filter(|(_, hash)| matches!(hash, Hashed::Hash(h) if *h == mine))
            .map(|(candidate, _)| candidate)
            .collect(),
    )
}

/// How long the drives the index has ready are remembered: a look at one file asks the service once, not once
/// for every file looked at (a drive that starts scanning meanwhile is noticed within this long).
const ROOTS_FRESH: std::time::Duration = std::time::Duration::from_secs(20);

/// The drive roots last read from the index service, and when.
type KnownRoots = std::sync::Mutex<Option<(std::time::Instant, Vec<String>)>>;

/// The roots in `known` when they were read less than [`ROOTS_FRESH`] before `now`; otherwise what `read` finds,
/// remembered when it is something. `read` runs with nothing locked.
fn roots_cached(
    known: &KnownRoots,
    now: std::time::Instant,
    read: impl FnOnce() -> Option<Vec<String>>,
) -> Option<Vec<String>> {
    {
        let held = known.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((at, roots)) = held.as_ref()
            && now.saturating_duration_since(*at) < ROOTS_FRESH
        {
            return Some(roots.clone());
        }
    }
    let roots = read()?;
    *known.lock().unwrap_or_else(PoisonError::into_inner) = Some((now, roots.clone()));
    Some(roots)
}

/// The drives the index has finished scanning, as search roots; None when the service can't say, a drive is
/// still being scanned (a "no copy" would be a guess) or none is ready.
fn ready_roots() -> Option<Vec<String>> {
    use shadui_index::client;
    use shadui_index::proto::VolumeState;
    let status = client::status().ok()?;
    if status.volumes.iter().any(|v| v.state == VolumeState::Scanning) {
        return None;
    }
    let roots: Vec<String> = status
        .volumes
        .iter()
        .filter(|v| v.state == VolumeState::Ready)
        .map(|v| format!("{}\\", v.volume.trim_end_matches(['\\', '/'])))
        .collect();
    (!roots.is_empty()).then_some(roots)
}

/// The index's files of exactly `size` bytes other than `path`, in its order; None when it can't say.
fn same_size(path: &Path, size: u64) -> Option<Vec<PathBuf>> {
    use shadui_index::client::{self, PathEvent};
    use shadui_index::proto::SearchRequest;
    // Shared by every probe in the app, so that the service is asked once in `ROOTS_FRESH`, not once a file.
    static KNOWN: KnownRoots = std::sync::Mutex::new(None);
    let roots = roots_cached(&KNOWN, std::time::Instant::now(), ready_roots)?;
    let request = SearchRequest {
        query: format!("file: size:{size}"),
        roots,
        hidden: true,
        exclude: Vec::new(),
        max_results: Some(MOST_CANDIDATES),
        matching: shadui_index::proto::SearchMatching::default(),
        answer: shadui_index::proto::SearchAnswer::default(),
    };
    let mut found = Vec::new();
    let mut limited = false;
    let mut done = false;
    let asked = client::search_paths(&request, |event| {
        match event {
            PathEvent::Hits(hits) => found.extend(others(hits, path)),
            PathEvent::Done { limited: more, .. } => {
                limited = more;
                done = true;
            }
            PathEvent::Plan { .. } => {}
        }
        true
    });
    if asked.is_err() || !done || limited {
        return None;
    }
    Some(found)
}

/// The attributes of a file whose bytes aren't on this disk: a read would download it (offline, recall on
/// open, recall on data access).
const NOT_ON_DISK: u32 = 0x0000_1000 | 0x0004_0000 | 0x0040_0000;

/// The files among the index's hits other than the one at `path`, which a search by its size finds too, and
/// which are on the disk already: reading a cloud placeholder would download it.
fn others(hits: Vec<HitOf<PathBuf>>, path: &Path) -> impl Iterator<Item = PathBuf> {
    hits.into_iter()
        .filter(move |hit| !hit.dir && hit.attrs & NOT_ON_DISK == 0 && !hit.path.as_os_str().eq_ignore_ascii_case(path))
        .map(|hit| hit.path)
}

enum Sampled {
    /// The first and last 4 KB, boxed: candidates' samples are collected into a Vec.
    Sample(Box<[u8; 8192]>),
    Unreadable,
    Stopped,
}

fn sample_edges(path: &Path, size: u64, stop: &AtomicBool) -> Sampled {
    use std::io::{Seek, SeekFrom};
    if stop.load(Ordering::Relaxed) {
        return Sampled::Stopped;
    }
    let Ok(mut file) = std::fs::File::open(path) else {
        return Sampled::Unreadable;
    };
    if file.metadata().map_or(true, |meta| meta.len() != size) {
        return Sampled::Unreadable;
    }
    let mut edges = Box::new([0u8; 8192]);
    if file.read_exact(&mut edges[..4096]).is_err() {
        return Sampled::Unreadable;
    }
    if stop.load(Ordering::Relaxed) {
        return Sampled::Stopped;
    }
    if file.seek(SeekFrom::Start(size - 4096)).is_err() {
        return Sampled::Unreadable;
    }
    if file.read_exact(&mut edges[4096..]).is_err() {
        return Sampled::Unreadable;
    }
    Sampled::Sample(edges)
}

/// How reading a file for its hash ended.
enum Hashed {
    Hash(blake3::Hash),
    /// It can't be read, or is not `size` bytes long any more: not a twin.
    Unreadable,
    /// `stop` was set.
    Stopped,
}

/// BLAKE3 of the file, read in 1 MB pieces with a reused thread-local buffer and `stop` checked between pieces.
fn hash_file(path: &Path, size: u64, stop: &AtomicBool) -> Hashed {
    use std::cell::RefCell;
    const BUF_LEN: usize = 1024 * 1024;
    thread_local! {
        // One buffer for each hashing thread, so that a file's pieces are read without allocating each time.
        static BUF: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    }
    let Ok(mut file) = std::fs::File::open(path) else {
        return Hashed::Unreadable;
    };
    if file.metadata().map_or(true, |meta| meta.len() != size) {
        return Hashed::Unreadable;
    }
    BUF.with(|slot| {
        let mut buffer = slot.borrow_mut();
        if buffer.len() < BUF_LEN {
            buffer.resize(BUF_LEN, 0);
        }
        let mut hasher = blake3::Hasher::new();
        let mut total: u64 = 0;
        loop {
            if stop.load(Ordering::Relaxed) {
                return Hashed::Stopped;
            }
            let Ok(read) = file.read(&mut buffer) else {
                return Hashed::Unreadable;
            };
            if read == 0 {
                break;
            }
            let Some(piece) = buffer.get(..read) else {
                return Hashed::Unreadable;
            };
            hasher.update(piece);
            total = total.saturating_add(read as u64);
        }
        if total != size {
            return Hashed::Unreadable;
        }
        Hashed::Hash(hasher.finalize())
    })
}

/// Whether two files have the same `size` bytes: None when stopped, `Some(false)` when either can't be read.
#[cfg(test)]
fn same_bytes(a: &Path, b: &Path, size: u64, stop: &AtomicBool) -> Option<bool> {
    let first = hash_file(a, size, stop);
    let second = hash_file(b, size, stop);
    match (first, second) {
        (Hashed::Stopped, _) | (_, Hashed::Stopped) => None,
        (Hashed::Hash(x), Hashed::Hash(y)) => Some(x == y),
        _ => Some(false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("glint-aware-twins-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::create_dir_all(&dir);
        dir
    }

    #[test]
    fn a_cloud_placeholder_of_the_same_size_is_never_read() {
        use shadui_index::proto::HitOf;
        let hit = |name: &str, attrs: u32| HitOf {
            path: PathBuf::from(name),
            dir: false,
            size: 5000,
            modified: 0,
            attrs,
            by: 0,
        };
        let hits = vec![
            hit(r"C:\cloud\online.mp4", 0x0040_0000),
            hit(r"C:\cloud\offline.mp4", 0x0000_1000),
            hit(r"C:\cloud\recall-on-open.mp4", 0x0004_0000),
            hit(r"C:\disk\here.mp4", 0x20),
        ];
        let found: Vec<PathBuf> = others(hits, Path::new(r"C:\mine\video.mp4")).collect();
        assert_eq!(found, [PathBuf::from(r"C:\disk\here.mp4")]);
    }

    #[test]
    fn sizes_out_of_range_say_nothing_without_touching_the_disk() {
        let stop = AtomicBool::new(false);
        let nowhere = Path::new("Z:\\there-is-no-such-folder\\file.bin");
        assert_eq!(twins(nowhere, 0, &stop), None);
        assert_eq!(twins(nowhere, 1023, &stop), None);
        assert_eq!(twins(nowhere, 256 * 1024 * 1024 + 1, &stop), None);
    }

    #[test]
    fn two_files_of_the_same_bytes_are_the_same_and_one_changed_byte_is_not() {
        let dir = scratch("pairs");
        let bytes: Vec<u8> = (0..5000u32).map(|i| (i % 251) as u8).collect();
        let mut changed = bytes.clone();
        if let Some(b) = changed.get_mut(4000) {
            *b ^= 1;
        }
        let (a, b, c) = (dir.join("a.bin"), dir.join("b.bin"), dir.join("c.bin"));
        let _ = fs::write(&a, &bytes);
        let _ = fs::write(&b, &bytes);
        let _ = fs::write(&c, &changed);
        let stop = AtomicBool::new(false);
        assert_eq!(same_bytes(&a, &b, 5000, &stop), Some(true));
        assert_eq!(same_bytes(&a, &c, 5000, &stop), Some(false));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_missing_file_or_a_changed_length_is_not_a_twin() {
        let dir = scratch("missing");
        let a = dir.join("a.bin");
        let _ = fs::write(&a, vec![7u8; 5000]);
        let stop = AtomicBool::new(false);
        assert_eq!(same_bytes(&a, &dir.join("gone.bin"), 5000, &stop), Some(false));
        assert_eq!(same_bytes(&a, &a, 4999, &stop), Some(false));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_twin_from_the_index_whose_name_is_not_unicode_is_proved_and_told_from_the_file() {
        use std::ffi::OsString;
        use std::os::windows::ffi::OsStringExt;
        let dir = scratch("surrogates");
        // Each name holds a different unpaired surrogate, so both read as "\u{FFFD}.bin" in text.
        let named = |unit: u16| {
            let wide: Vec<u16> = std::iter::once(unit).chain(".bin".encode_utf16()).collect();
            dir.join(OsString::from_wide(&wide))
        };
        let (mine, twin) = (named(0xD800), named(0xDC00));
        fs::write(&mine, vec![7u8; 5000]).unwrap();
        fs::write(&twin, vec![7u8; 5000]).unwrap();
        let hits = crate::index::answered(&[(dir.clone(), true), (mine.clone(), false), (twin.clone(), false)]);
        let candidates: Vec<PathBuf> = others(hits, &mine).collect();
        assert_eq!(candidates, std::slice::from_ref(&twin));
        let stop = AtomicBool::new(false);
        assert_eq!(proved(&mine, 5000, candidates, &stop), Some(vec![twin]));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_stopped_comparison_says_nothing() {
        let dir = scratch("stopped");
        let a = dir.join("a.bin");
        let _ = fs::write(&a, vec![7u8; 5000]);
        let stop = AtomicBool::new(true);
        assert_eq!(same_bytes(&a, &a, 5000, &stop), None);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_drives_are_asked_of_the_service_once_in_a_while_not_for_every_file() {
        use std::cell::Cell;
        use std::time::{Duration, Instant};
        let known: KnownRoots = std::sync::Mutex::new(None);
        let asked = Cell::new(0u32);
        let read = || {
            asked.set(asked.get() + 1);
            Some(vec!["C:\\".to_string()])
        };
        let start = Instant::now();
        assert_eq!(roots_cached(&known, start, read), Some(vec!["C:\\".to_string()]));
        for n in 1..50u64 {
            assert!(roots_cached(&known, start + Duration::from_millis(n * 10), read).is_some());
        }
        assert_eq!(asked.get(), 1, "fifty files, one question");
        assert!(roots_cached(&known, start + ROOTS_FRESH + Duration::from_secs(1), read).is_some());
        assert_eq!(asked.get(), 2, "asked again once the answer is old");
    }

    #[test]
    fn a_service_that_cannot_say_is_asked_again_next_time() {
        use std::cell::Cell;
        let known: KnownRoots = std::sync::Mutex::new(None);
        let asked = Cell::new(0u32);
        let read = || {
            asked.set(asked.get() + 1);
            None
        };
        let now = std::time::Instant::now();
        assert_eq!(roots_cached(&known, now, read), None);
        assert_eq!(roots_cached(&known, now, read), None);
        assert_eq!(asked.get(), 2, "a failure is not remembered");
    }
}
