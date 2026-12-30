//! A quicker start: the folders the last session showed are read the moment Glint starts, while the window is
//! still being made, so the first listing a tab asks for is waiting for it (used only if the folder hasn't changed
//! since). The window says which folders those are as its tabs change (`startup_hint`).
//!
//! `npm run bench -- --start` measures it: with `GLINT_BENCH_START` naming a file, the window reports its first
//! folder painted, and Glint writes the time since it started there and quits.

use glint_model::entries::OnDisk;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, OnceLock, PoisonError};
use std::time::Instant;

/// When Glint started ([`begin`]). Process-wide, as the start happens once.
static STARTED: OnceLock<Instant> = OnceLock::new();
/// Listings read at start, by folder (lowercase), with the folder's last-write time when they were read.
/// Process-wide, as the first tabs to open take them, whichever they are.
static WARM: LazyLock<Mutex<HashMap<String, Warm>>> = LazyLock::new(Default::default);
/// A listing read ahead, its folder's stamp then, and when it was read.
type Warm = (crate::fsx::Listing, std::time::SystemTime, Instant);
/// The most folders read ahead at start.
const MOST: usize = 4;
/// How long a listing read ahead waits to be taken: one no tab took by then never will be.
const KEPT_FOR: std::time::Duration = std::time::Duration::from_secs(60);
/// How long after reading a listing read ahead is still taken. A folder's own time doesn't change when a file in
/// it is rewritten or grows, so an older listing can hold sizes and dates that are no longer true.
const FRESH_FOR: std::time::Duration = std::time::Duration::from_secs(5);

/// What the hint says of the next start.
#[derive(Debug, Deserialize, PartialEq, Serialize)]
#[serde(untagged)]
enum Hint {
    /// The folders to read.
    Folders(Vec<String>),
    /// The folders to read with what their files take up on the disk, as Settings wants it.
    OnDisk {
        /// The folders.
        on_disk: Vec<String>,
    },
}

fn hint_file() -> Option<PathBuf> {
    crate::tools::local_data_dir().map(|d| d.join("startup.json"))
}

/// Notes when Glint started, and reads the last session's folders on a thread of their own.
pub fn begin() {
    let _ = STARTED.set(Instant::now());
    let Some(file) = hint_file() else { return };
    crate::named_thread("warm-folders", move || {
        let Ok(bytes) = std::fs::read(file) else { return };
        let paths = match serde_json::from_slice(&bytes) {
            Ok(Hint::Folders(paths)) => paths,
            Ok(Hint::OnDisk { on_disk }) => {
                // Settings says it too, once it is read.
                crate::fsx::want_on_disk(true);
                on_disk
            }
            Err(_) => return,
        };
        for path in paths.into_iter().take(MOST) {
            if let Some(warm) = read(&path) {
                WARM.lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .insert(path.to_lowercase(), warm);
            }
        }
        // A listing of a tab that was never opened isn't kept for the rest of the run.
        std::thread::sleep(KEPT_FOR);
        WARM.lock().unwrap_or_else(PoisonError::into_inner).clear();
    });
}

/// A plain folder's listing, and its stamp; None for anything that isn't one (archives, the Recycle Bin…: those are
/// read when asked).
fn read(path: &str) -> Option<Warm> {
    if crate::recycle::is_place(path) || crate::recent::is_place(path) || crate::gallery::is_place(path) {
        return None;
    }
    let stamp = crate::fsx::folder_modified(path).ok()?;
    let started = Instant::now();
    let mut entries = crate::fsx::read_shown(Path::new(path)).ok()?;
    crate::fsx::sort_entries(&mut entries);
    let elapsed = crate::fsx::ms_since(started);
    Some((
        crate::fsx::Listing::Folder {
            path: path.to_string(),
            entries,
            elapsed,
            from_index: false,
            archive: None,
        },
        stamp,
        Instant::now(),
    ))
}

/// The listing read at start for `path`, if it's still as the folder is (taken: it's used once).
pub fn take(path: &str) -> Option<crate::fsx::Listing> {
    let (listing, stamp, read_at) = WARM
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .remove(&path.to_lowercase())?;
    if read_at.elapsed() >= FRESH_FOR || (crate::fsx::wants_on_disk() && !says_on_disk(&listing)) {
        return None;
    }
    let now = crate::fsx::folder_modified(path).ok()?;
    (now == stamp).then_some(listing)
}

/// Whether `listing` says of each file what it takes up on the disk. One read before Settings wanted it doesn't.
fn says_on_disk(listing: &crate::fsx::Listing) -> bool {
    let (crate::fsx::Listing::Folder { entries, .. } | crate::fsx::Listing::Items { entries, .. }) = listing;
    entries
        .iter()
        .all(|entry| entry.dir || entry.on_disk != OnDisk::UNKNOWN)
}

/// The folders shown now (the panes' tabs), for the next start to read ahead.
pub fn startup_hint(paths: Vec<String>) {
    if crate::data_folder::held_elsewhere() {
        return;
    }
    let Some(file) = hint_file() else { return };
    let paths: Vec<String> = paths.into_iter().filter(|p| !p.is_empty()).take(MOST).collect();
    let hint = if crate::fsx::wants_on_disk() {
        Hint::OnDisk { on_disk: paths }
    } else {
        Hint::Folders(paths)
    };
    let saved = file.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| {
        // It is a cache: a write cut short would only cost the next start's warm-up, but it is cheap to avoid.
        crate::fsx::write_whole(&file, &serde_json::to_vec(&hint).unwrap_or_default())
    });
    if let Err(error) = saved {
        crate::crash::note(format_args!(
            "couldn't save the start-up hint {}: {error}",
            file.display()
        ));
    }
}

/// The page painted its first folder: with `GLINT_BENCH_START` set, the time since Windows made the process is
/// written there, with every mark along the way on the lines after it, and Glint quits (the bench harness's
/// cold start).
pub fn bench_first_folder(app: &crate::host::AppHandle) {
    mark("first folder painted");
    let Some(file) = std::env::var_os("GLINT_BENCH_START") else {
        return;
    };
    let (total, marks) = marks();
    let mut text = format!("{total:.1}\n");
    for (name, at) in marks {
        let _ = writeln!(text, "{at:9.1}  {name}");
    }
    if let Err(error) = std::fs::write(&file, text) {
        crate::crash::note(format_args!(
            "couldn't write the start time to {}: {error}",
            file.display()
        ));
    }
    app.exit(0);
}

/// The steps of the start so far, each with the moment it was reached.
/// Process-wide, as each part of the start marks its step wherever it runs.
static MARKS: Mutex<Vec<(&'static str, Instant)>> = Mutex::new(Vec::new());

/// Notes that the start has reached `name`: where a slow start spends its time is read from these
/// (`GLINT_BENCH_START`). A handful of calls, each a clock read and a push.
pub fn mark(name: &'static str) {
    MARKS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push((name, Instant::now()));
}

/// How long ago Windows made this process, in ms, and each mark's moment counted from then: the time before
/// `main` runs (the loader mapping the program and its libraries) is part of what a person waits for.
pub fn marks() -> (f64, Vec<(&'static str, f64)>) {
    let now = Instant::now();
    let age = process_age_ms().unwrap_or_else(|| STARTED.get().map_or(0.0, |s| ms_between(*s, now)));
    let marks = MARKS.lock().unwrap_or_else(PoisonError::into_inner);
    (
        age,
        marks
            .iter()
            .map(|(name, at)| (*name, age - ms_between(*at, now)))
            .collect(),
    )
}

fn ms_between(from: Instant, to: Instant) -> f64 {
    to.saturating_duration_since(from).as_secs_f64() * 1000.0
}

/// Milliseconds since Windows made this process (its creation time against the clock now).
fn process_age_ms() -> Option<f64> {
    Some(glint_win::process::age()?.as_secs_f64() * 1000.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_warm_listing_is_taken_only_while_it_is_fresh() {
        let dir = std::env::temp_dir().join(format!("glint-warm-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = glint_model::paths::into_text(&dir);
        let stamp = crate::fsx::folder_modified(&path).unwrap();
        let keep = |read_at: Instant| {
            let listing = crate::fsx::Listing::Folder {
                path: path.clone(),
                entries: Vec::new(),
                elapsed: 0.0,
                from_index: false,
                archive: None,
            };
            WARM.lock()
                .unwrap_or_else(PoisonError::into_inner)
                .insert(path.to_lowercase(), (listing, stamp, read_at));
        };
        keep(Instant::now());
        assert!(take(&path).is_some(), "a fresh one is used");
        assert!(take(&path).is_none(), "and only once");
        keep(
            Instant::now()
                .checked_sub(FRESH_FOR + std::time::Duration::from_secs(1))
                .expect("a moment ago"),
        );
        assert!(take(&path).is_none(), "an old one may be out of date");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_hint_from_before_sizes_on_disk_is_read_and_written_as_it_was() {
        let folders = || vec![r"C:\a".to_string(), r"D:\".to_string()];
        for (hint, text) in [
            (Hint::Folders(folders()), r#"["C:\\a","D:\\"]"#),
            (Hint::OnDisk { on_disk: folders() }, r#"{"on_disk":["C:\\a","D:\\"]}"#),
        ] {
            assert_eq!(serde_json::to_string(&hint).unwrap(), text);
            assert_eq!(serde_json::from_str::<Hint>(text).unwrap(), hint);
        }
    }

    #[test]
    fn a_listing_says_what_files_take_up_or_is_read_again() {
        let listing = |on_disk: &[(bool, OnDisk)]| crate::fsx::Listing::Folder {
            path: r"C:\a".into(),
            entries: on_disk
                .iter()
                .map(|&(dir, on_disk)| crate::fsx::Entry {
                    dir,
                    on_disk,
                    ..Default::default()
                })
                .collect(),
            elapsed: 0.0,
            from_index: false,
            archive: None,
        };
        let (folder, file) = ((true, OnDisk::UNKNOWN), (false, OnDisk::of(4096)));
        assert!(says_on_disk(&listing(&[])) && says_on_disk(&listing(&[folder, file])));
        assert!(!says_on_disk(&listing(&[file, (false, OnDisk::UNKNOWN)])));
    }

    #[test]
    fn marks_are_counted_from_when_the_process_was_made_and_keep_their_order() {
        mark("test: one");
        std::thread::sleep(std::time::Duration::from_millis(3));
        mark("test: two");
        let (age, marks) = marks();
        let at = |name: &str| {
            marks
                .iter()
                .find(|(marked, _)| *marked == name)
                .map(|(_, at)| *at)
                .expect("it was marked")
        };
        // The process is older than its marks, and a later mark is later.
        assert!(age > 0.0);
        assert!(at("test: one") >= 0.0, "{}", at("test: one"));
        assert!(at("test: one") < at("test: two"));
        assert!(at("test: two") <= age);
    }
}
