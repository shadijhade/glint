//! Gallery, a place Glint opens like a folder (`shell:Gallery`): the photos and videos in the gallery's
//! folders (Pictures and Videos, and the ones added in Settings), every one below them, newest first by
//! when each was taken. Instant search's index lists them at once where it covers the folders; else
//! they're walked. When each was taken comes from what it says (a photo's EXIF, a video's recording
//! date), read once and kept by path, size and date (gallery-meta.bin, with Glint's data: `meta.rs`, which
//! also holds where each was taken and how big it is), so the gallery opens at once the next time; while new ones are
//! read, in the background, they're dated when they were modified, and the app is told once they're done
//! ("gallery-dated").

use crate::fsx::{self, Entry};
use crate::host::{AppHandle, Event};
use glint_index::proto::HitOf;
use meta::{F_DATE, Job, Meta, Records};
use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

pub mod meta;

/// Gallery's path in Glint.
pub const PLACE: &str = "shell:Gallery";

/// The most it lists.
const MOST: usize = 200_000;

/// What a photo or a video is, by its extension: the pictures cameras and phones make, and videos.
const KINDS: &[&str] = &[
    "jpg", "jpeg", "jpe", "jfif", "heic", "heif", "avif", "png", "tif", "tiff", "webp", "gif", "bmp", "jxl", "dng",
    "cr2", "cr3", "nef", "nrw", "arw", "srf", "sr2", "raf", "orf", "rw2", "pef", "iiq", "srw", "mp4", "m4v", "mov",
    "3gp", "3g2", "mkv", "webm", "avi", "wmv", "mpg", "mpeg", "m2ts", "mts",
];

/// Whether `path` names the Gallery place ([`PLACE`]), ignoring case.
#[must_use]
pub fn is_place(path: &str) -> bool {
    path.eq_ignore_ascii_case(PLACE)
}

fn is_media(name: &OsStr) -> bool {
    let name = name.as_encoded_bytes();
    name.iter()
        .rposition(|&b| b == b'.')
        .and_then(|dot| name.get(dot + 1..))
        .is_some_and(|ext| KINDS.iter().any(|k| k.as_bytes().eq_ignore_ascii_case(ext)))
}

#[derive(Default)]
struct State {
    folders: Vec<String>,
    app: Option<AppHandle>,
    /// What is known of each file, by its path in lower case (None until first asked for).
    records: Option<Records>,
}

/// One Gallery for the whole app, shared by every tab that shows it.
static STATE: LazyLock<Mutex<State>> = LazyLock::new(Default::default);

/// Files being read for when they were taken, in the background.
/// One pass at a time for the app, as there is one Gallery.
static DATING: AtomicBool = AtomicBool::new(false);

/// A dating pass in flight: dating is taken while it lives and freed when it is dropped, even if
/// the pass panicked.
struct Dating;

impl Drop for Dating {
    fn drop(&mut self) {
        DATING.store(false, Ordering::SeqCst);
    }
}

fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Runs `f` on the records, loading them (and the old JSON files', once) the first time.
fn with_records<R>(f: impl FnOnce(&mut Records) -> R) -> R {
    let mut st = state();
    if st.records.is_none() {
        let (records, imported) = match crate::tools::data_dir() {
            Some(dir) => meta::load(&dir),
            None => (Records::new(), false),
        };
        st.records = Some(records);
        if imported {
            save_soon();
        }
    }
    f(st.records.get_or_insert_with(Records::new))
}

/// The records are written soon (once for a burst of changes), and the old JSON files go after.
fn save_soon() {
    meta::schedule_save(crate::tools::data_dir(), || state().records.clone());
}

/// The gallery's folders, as the app has them (Pictures, Videos and the ones added in Settings).
pub fn gallery_set_folders(app: AppHandle, folders: Vec<String>) {
    let mut state = state();
    state.app = Some(app);
    state.folders = folders;
}

/// The photos and videos below the folders: from the index, where it covers them all, else walked.
fn files(folders: &[String]) -> Vec<Entry> {
    let mut found = from_index(folders).unwrap_or_else(|| walk(folders));
    // A folder inside another one is listed once.
    let mut seen = std::collections::HashSet::new();
    found.retain(|e| e.path.as_ref().is_some_and(|p| seen.insert(meta::key(p))));
    found.truncate(MOST);
    found
}

fn from_index(folders: &[String]) -> Option<Vec<Entry>> {
    use glint_index::client::{self, PathEvent};
    let query = format!("ext:{}", KINDS.join(";"));
    let request = glint_index::proto::SearchRequest {
        query,
        roots: folders.to_vec(),
        hidden: false,
        exclude: Vec::new(),
        max_results: Some(MOST),
        matching: glint_index::proto::SearchMatching::default(),
        answer: glint_index::proto::SearchAnswer::default(),
    };
    let mut found = Vec::new();
    let mut whole = true;
    client::search_paths(&request, |event| {
        match event {
            // Every folder the index covers, or it's walked instead.
            PathEvent::Plan { skipped, .. } => whole = skipped.is_empty(),
            PathEvent::Hits(hits) => found.extend(files_of(hits)),
            PathEvent::Done { .. } => {}
        }
        whole
    })
    .ok()?;
    whole.then_some(found)
}

/// The files among the index's hits, each at its path as the disk has it.
fn files_of(hits: Vec<HitOf<PathBuf>>) -> impl Iterator<Item = Entry> {
    hits.into_iter().filter(|hit| !hit.dir).map(Entry::from)
}

/// Every photo and video below the folders, walked (hidden and system folders, and links, left out).
fn walk(folders: &[String]) -> Vec<Entry> {
    walk_capped(folders, MOST)
}

fn walk_capped(folders: &[String], limit: usize) -> Vec<Entry> {
    let mut found = Vec::new();
    let mut stack: Vec<PathBuf> = folders.iter().map(PathBuf::from).collect();
    while let Some(dir) = stack.pop() {
        for entry in fsx::read_dir(&dir).unwrap_or_default() {
            let path = dir.join(&entry.name);
            if entry.dir {
                if entry.attrs & 0x406 == 0 {
                    stack.push(path);
                }
            } else if entry.attrs & 0x6 == 0 && is_media(&entry.name) {
                found.push(Entry {
                    path: Some(path),
                    ..entry
                });
                if found.len() >= limit {
                    return found;
                }
            }
        }
    }
    found
}

/// Gallery as a listing: each photo and video at its own path, its date when it was taken where it says
/// (else when it was modified), newest first. Files not dated yet are read in the background.
pub fn listing(started: Instant) -> fsx::Listing {
    let mut folders = state().folders.clone();
    folders.retain(|f| Path::new(f).is_dir());
    let mut entries = files(&folders);
    let mut rewritten = REWRITTEN.lock().unwrap_or_else(PoisonError::into_inner);
    let unread = with_records(|records| when_taken(&mut entries, records, &mut rewritten));
    drop(rewritten);
    entries.sort_by_key(|e| std::cmp::Reverse(e.modified));
    fsx::add_sizes_on_disk(&mut entries);
    if !unread.is_empty() && !DATING.swap(true, Ordering::SeqCst) {
        let dating = Dating;
        crate::named_thread("gallery-dates", move || {
            let _dating = dating;
            date(&unread);
        });
    }
    fsx::Listing::Items {
        location: PLACE.into(),
        entries,
        origins: Vec::new(),
        elapsed: fsx::ms_since(started),
    }
}

/// The photos that were written again since they were dated, by their path in lower case, for as long as Glint runs.
static REWRITTEN: Mutex<Rewritten> = Mutex::new(Rewritten::new());

type Rewritten = BTreeMap<PathBuf, Rewrite>;

/// A photo that was written again, as rotating it does.
struct Rewrite {
    /// The size and the last write time it was listed with last.
    size: u64,
    modified: i64,
    /// How often it was found written again with the size it had.
    times: i64,
}

/// Gives the entries the date they were taken, as `records` has it, and answers with the files to read it from: those
/// not read yet, and those written since. One written since is most likely the same photo, so it stays where it is
/// until it was read again.
///
/// The pictures of a file are kept under its date and size. A photo that was turned can keep its size to the byte: each
/// time it does is one more millisecond, so that its new picture is asked for. Among photos of the very same second it
/// comes first then.
fn when_taken(entries: &mut [Entry], records: &Records, rewritten: &mut Rewritten) -> Vec<Job> {
    let mut unread = Vec::new();
    for e in entries {
        let Some(path) = &e.path else {
            continue;
        };
        let key = meta::key(path);
        let known = records.get(&key).filter(|m| m.flags & F_DATE != 0);
        let current = known.is_some_and(|m| m.is_of(e.size, e.modified));
        if !current {
            // Its own date, which the photo's takes the place of below.
            unread.push(Job {
                path: path.clone(),
                size: e.size,
                modified: e.modified,
            });
        }
        let Some(known) = known.filter(|m| m.taken > 0) else {
            continue;
        };
        let as_read = Rewrite {
            size: known.size,
            modified: known.modified,
            times: 0,
        };
        let last = if current {
            rewritten.get_mut(&key)
        } else {
            Some(rewritten.entry(key).or_insert(as_read))
        };
        let times = last.map_or(0, |last| {
            last.times += i64::from(last.size == e.size && last.modified != e.modified);
            (last.size, last.modified) = (e.size, e.modified);
            last.times
        });
        e.modified = known.taken.saturating_add(times);
    }
    unread
}

/// Keeps what a scan read of `jobs` (rows are indices into them, and their records).
fn keep(jobs: &[Job], rows: &[(usize, Meta)]) {
    with_records(|records| {
        for &(i, meta) in rows {
            if let Some(job) = jobs.get(i) {
                records.insert(meta::key(&job.path), meta);
            }
        }
    });
    save_soon();
}

/// Reads when each file was taken (and the rest of what its header says), keeps it, and tells the app.
fn date(unread: &[Job]) {
    meta::scan(unread, &|rows| keep(unread, &rows));
    let app = state().app.clone();
    if let Some(app) = app {
        app.emit(Event::GalleryDated);
    }
}

#[cfg(test)]
#[expect(clippy::disallowed_methods, reason = "tests check their own paths as text")]
mod tests {
    use super::*;

    #[test]
    fn takes_photos_and_videos() {
        assert!(is_place("shell:gallery") && !is_place(r"C:\Gallery"));
        let media = |name: &str| is_media(OsStr::new(name));
        assert!(media("IMG_0001.JPG") && media("clip.mov") && media("raw.cr3"));
        assert!(!media("notes.txt") && !media("icon.ico") && !media("noext"));
    }

    #[test]
    fn walks_the_folders() {
        let dir = std::env::temp_dir().join(format!("glint-gallery-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("2024").join("trip")).unwrap();
        std::fs::write(dir.join("a.jpg"), "x").unwrap();
        std::fs::write(dir.join("2024").join("trip").join("b.MP4"), "x").unwrap();
        std::fs::write(dir.join("2024").join("notes.txt"), "x").unwrap();
        let mut names: Vec<String> = walk(&[dir.to_string_lossy().into_owned()])
            .into_iter()
            .map(|e| e.name.into_string().unwrap())
            .collect();
        names.sort();
        assert_eq!(names, ["a.jpg", "b.MP4"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn files_from_the_index_keep_names_that_are_not_unicode() {
        let file = crate::index::odd_path();
        let folder = file.parent().unwrap().to_path_buf();
        let hits = crate::index::answered(&[(folder, true), (file.clone(), false)]);
        let found: Vec<_> = files_of(hits).map(|e| (e.name, e.path)).collect();
        assert_eq!(found, [(file.file_name().unwrap().to_os_string(), Some(file))]);
    }

    fn photo(name: &str, size: u64, modified: i64) -> Entry {
        Entry {
            name: name.into(),
            path: Some(Path::new(r"C:\Pictures").join(name)),
            dir: false,
            size,
            modified,
            ..Entry::default()
        }
    }

    /// What is known of a photo with this name, size and last write time.
    fn record(name: &str, size: u64, modified: i64, taken: i64) -> (PathBuf, Meta) {
        let known = Meta {
            taken,
            flags: F_DATE,
            ..Meta::new(size, modified)
        };
        (meta::key(&Path::new(r"C:\Pictures").join(name)), known)
    }

    /// A photo that was turned stays where it is, before and after it is read again, and is read once. A turned JPEG can
    /// keep its size to the byte: its date tells its new picture from the old one by a millisecond.
    #[test]
    fn a_photo_written_again_stays_where_it_is_and_gets_a_new_picture() {
        const DAY: i64 = 86_400_000;
        let mut records: Records = (1..=3)
            .map(|n| record(&format!("{n}.jpg"), 1_000, 50 * DAY, n * DAY))
            .collect();
        let mut rewritten = Rewritten::new();
        // The listing with 1.jpg, the oldest, last written at `written`: the names in order, its date, and what is read.
        let mut listed = |records: &Records, written| {
            let entries = [("1.jpg", written), ("2.jpg", 50 * DAY), ("3.jpg", 50 * DAY)];
            let mut entries = entries.map(|(name, modified)| photo(name, 1_000, modified));
            let unread = when_taken(&mut entries, records, &mut rewritten);
            entries.sort_by_key(|e| std::cmp::Reverse(e.modified));
            let names = entries.each_ref().map(|e| e.name.to_string_lossy().into_owned());
            assert_eq!(names, ["3.jpg", "2.jpg", "1.jpg"]);
            let read: Vec<_> = unread.iter().map(|job| job.modified).collect();
            (entries[2].modified, read)
        };
        assert_eq!(listed(&records, 50 * DAY), (DAY, vec![]));
        assert_eq!(listed(&records, 90 * DAY), (DAY + 1, vec![90 * DAY]));
        records.extend([record("1.jpg", 1_000, 90 * DAY, DAY)]);
        assert_eq!(listed(&records, 90 * DAY), (DAY + 1, vec![]), "it is read once");
        // Turned again before it was read, and after.
        assert_eq!(listed(&records, 91 * DAY), (DAY + 2, vec![91 * DAY]));
        assert_eq!(listed(&records, 92 * DAY), (DAY + 3, vec![92 * DAY]));
    }

    /// With another size its new picture is told from the old one by that. Its date stays then, and with it its place
    /// among the photos of the same second.
    #[test]
    fn a_photo_written_again_with_another_size_keeps_its_date_to_the_millisecond() {
        let records = Records::from([record("burst.jpg", 1_000, 50, 7_000)]);
        let mut rewritten = Rewritten::new();
        for (size, modified, date) in [
            (1_000, 50, 7_000),
            (1_200, 90, 7_000),
            (1_200, 91, 7_001),
            (900, 92, 7_001),
        ] {
            let mut entries = [photo("burst.jpg", size, modified)];
            when_taken(&mut entries, &records, &mut rewritten);
            assert_eq!(entries[0].modified, date, "{size} bytes, written at {modified}");
        }
    }

    /// One whose date isn't known, or that says none, has the day it was modified.
    #[test]
    fn a_photo_that_says_no_date_is_dated_when_it_was_modified() {
        let path = PathBuf::from(r"C:\Pictures\scan.png");
        let entry = || Entry {
            name: "scan.png".into(),
            path: Some(path.clone()),
            dir: false,
            size: 10,
            modified: 7_000,
            ..Entry::default()
        };
        let mut rewritten = Rewritten::new();
        let mut entries = [entry()];
        assert_eq!(when_taken(&mut entries, &Records::new(), &mut rewritten).len(), 1);
        assert_eq!(entries[0].modified, 7_000);
        let none = Meta {
            flags: F_DATE,
            ..Meta::new(10, 7_000)
        };
        let records = Records::from([(meta::key(&path), none)]);
        assert!(when_taken(&mut entries, &records, &mut rewritten).is_empty());
        assert_eq!(entries[0].modified, 7_000);
    }

    /// A panic in a dating pass (a file's parser, the flush) frees dating again: the next listing dates.
    #[test]
    fn a_panicked_dating_pass_dates_again() {
        assert!(!DATING.swap(true, Ordering::SeqCst), "no other pass is running");
        let panicked = std::panic::catch_unwind(|| {
            let _dating = Dating;
            panic!("a file's parser panicked");
        });
        assert!(panicked.is_err());
        assert!(!DATING.load(Ordering::SeqCst), "a later pass can start");
    }
}
