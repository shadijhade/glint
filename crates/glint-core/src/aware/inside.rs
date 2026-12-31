//! What is in a folder, all the way down.
//!
//! The number of files, the folders and the bytes below a folder, and how much of it is in the folder's own
//! subfolders that Clean up's rules count as developer junk (`cleanup::is_junk_folder`). Junk of projects nested
//! deeper is left to Clean up, so its total can be larger. The instant search index answers at once when it covers
//! the folder; otherwise a walk on every core of the lane counts it, reporting as it grows.

use super::{Inside, Lane, pool};
use crate::cleanup::is_junk_folder;
use std::path::Path;
use std::sync::PoisonError;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// How often a walk reports what it has counted so far.
const REPORT_EVERY: Duration = Duration::from_millis(150);

/// A walk that has run this long stops, its last report not done: a folder this big is not "free" to count.
const LONGEST: Duration = Duration::from_secs(3);

/// A service from before counts files by a search; more than this and the count isn't said (it is never guessed).
const MOST_FILES_FROM_INDEX: usize = 20_000;

/// What is in the folder at `path`, all the way down. From the instant search index when it covers the folder
/// (one report, `done`); else a walk on the lane's threads that reports about every 150 ms (`done: false`) and
/// once at the end. `stop` makes it give up without a last report. The reports made while a walk counts come
/// from a thread of its own, hence `Send`.
pub fn inside(path: &Path, lane: Lane, stop: &AtomicBool, on: &mut (dyn FnMut(Inside) + Send)) {
    if stop.load(Ordering::Relaxed) {
        return;
    }
    if let Some(answer) = from_index(path) {
        if !stop.load(Ordering::Relaxed) {
            on(answer);
        }
        return;
    }
    walk(path, lane, stop, on);
}

/// The index's answer for `path`, when it covers it: the sizes, with the files and folders below counted in
/// the service (one pass over its names, nothing sent but the counts).
fn from_index(path: &Path) -> Option<Inside> {
    let sizes = glint_index::client::sizes_of(path, true).ok()?;
    let junk = sizes
        .sizes
        .iter()
        .filter(|(name, _)| is_junk_folder(&path.join(name)))
        .map(|(_, bytes)| *bytes)
        .sum();
    let (files, folders) = match (sizes.files, sizes.folders) {
        (Some(files), Some(folders)) => (files, folders),
        // A service from before counts nothing: its files by a search, as before it updates itself.
        _ => (files_by_search(path)?, 0),
    };
    Some(Inside {
        files,
        folders,
        bytes: sizes.total,
        junk,
        done: true,
        from_index: true,
    })
}

/// The files below `path` by a search of the index, for a service from before `Sizes` counted them: None when
/// the index doesn't cover the folder, 0 when there are more than `MOST_FILES_FROM_INDEX`.
fn files_by_search(path: &Path) -> Option<u64> {
    use glint_index::client::{self, Event};
    use glint_index::proto::SearchRequest;
    use glint_model::paths::into_text;
    let request = SearchRequest {
        query: "file:".into(),
        // The service's requests are text.
        roots: vec![into_text(path)],
        hidden: true,
        exclude: Vec::new(),
        max_results: Some(MOST_FILES_FROM_INDEX),
        matching: glint_index::proto::SearchMatching::default(),
        answer: glint_index::proto::SearchAnswer::default(),
    };
    let mut covered = false;
    let mut files = None;
    let asked = client::search(&request, |event| {
        match event {
            Event::Plan { indexed, skipped } => {
                covered = !indexed.is_empty() && skipped.is_empty();
                return covered;
            }
            Event::Done { count, limited, .. } => files = Some(if limited { 0 } else { count }),
            Event::Hits(_) => {}
        }
        true
    });
    if asked.is_err() || !covered {
        return None;
    }
    files
}

/// The counts of a walk, shared by its tasks. Each only ever grows, so a report is never lower than the one
/// before.
struct Walk<'a> {
    files: AtomicU64,
    folders: AtomicU64,
    bytes: AtomicU64,
    junk: AtomicU64,
    stop: &'a AtomicBool,
    deadline: Instant,
    timed_out: AtomicBool,
}

impl<'a> Walk<'a> {
    fn new(stop: &'a AtomicBool) -> Walk<'a> {
        Walk {
            files: AtomicU64::new(0),
            folders: AtomicU64::new(0),
            bytes: AtomicU64::new(0),
            junk: AtomicU64::new(0),
            stop,
            deadline: Instant::now() + LONGEST,
            timed_out: AtomicBool::new(false),
        }
    }

    /// Stopped by the caller, or run out of time.
    fn halted(&self) -> bool {
        if self.stop.load(Ordering::Relaxed) {
            return true;
        }
        if Instant::now() >= self.deadline {
            self.timed_out.store(true, Ordering::Relaxed);
            return true;
        }
        false
    }

    fn report(&self, done: bool) -> Inside {
        Inside {
            files: self.files.load(Ordering::Relaxed),
            folders: self.folders.load(Ordering::Relaxed),
            bytes: self.bytes.load(Ordering::Relaxed),
            junk: self.junk.load(Ordering::Relaxed),
            done,
            from_index: false,
        }
    }
}

/// Signals the condvar when dropped, so the thread that reports wakes at once (even if the count panics).
struct NotifyOnDrop<'a>(&'a (std::sync::Mutex<bool>, std::sync::Condvar));

impl Drop for NotifyOnDrop<'_> {
    fn drop(&mut self) {
        let mut done = self.0.0.lock().unwrap_or_else(PoisonError::into_inner);
        *done = true;
        self.0.1.notify_one();
    }
}

/// `FILE_ATTRIBUTE_REPARSE_POINT`.
const REPARSE_POINT: u32 = 0x400;

/// Whether an entry with these properties is a link that must not be followed: a symlink, or a folder that is
/// a junction or a cloud placeholder. A file with a reparse point (a cloud placeholder) is counted by the size
/// its metadata gives, which reads nothing.
fn is_link(dir: bool, symlink: bool, attrs: u32) -> bool {
    symlink || (dir && attrs & REPARSE_POINT != 0)
}

/// [`is_link`] for an entry's metadata.
fn is_link_entry(meta: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    is_link(meta.is_dir(), meta.file_type().is_symlink(), meta.file_attributes())
}

/// Counts what is in `dir`, one task for each folder below it. `in_junk`: `dir` is inside a junk folder;
/// `top`: `dir` is the folder asked about, whose own subfolders are the ones that can be junk.
fn visit<'s, 'a: 's>(scope: &rayon::Scope<'s>, dir: &Path, walk: &'s Walk<'a>, in_junk: bool, top: bool) {
    if walk.halted() {
        return;
    }
    let Ok(read) = std::fs::read_dir(dir) else { return };
    let (mut files, mut folders, mut bytes, mut junk) = (0u64, 0u64, 0u64, 0u64);
    for entry in read.flatten() {
        let Ok(meta) = entry.metadata() else { continue };
        if is_link_entry(&meta) {
            continue;
        }
        if meta.is_dir() {
            folders += 1;
            let child = entry.path();
            let child_in_junk = in_junk || (top && is_junk_folder(&child));
            scope.spawn(move |scope| visit(scope, &child, walk, child_in_junk, false));
        } else {
            let size = meta.len();
            files += 1;
            bytes += size;
            if in_junk {
                junk += size;
            }
        }
    }
    if folders != 0 {
        walk.folders.fetch_add(folders, Ordering::Relaxed);
    }
    if files != 0 {
        walk.files.fetch_add(files, Ordering::Relaxed);
    }
    if bytes != 0 {
        walk.bytes.fetch_add(bytes, Ordering::Relaxed);
    }
    if junk != 0 {
        walk.junk.fetch_add(junk, Ordering::Relaxed);
    }
}

/// Counts the folder on the lane's threads, the calling thread among them when it is one of the lane's. While it
/// counts, a thread of the walk's own gives `on` a report about every 150 ms; the last report comes from here.
fn walk(root: &Path, lane: Lane, stop: &AtomicBool, on: &mut (dyn FnMut(Inside) + Send)) {
    if stop.load(Ordering::Relaxed) || !root.is_dir() {
        return;
    }
    let counts = Walk::new(stop);
    let done = (std::sync::Mutex::new(false), std::sync::Condvar::new());
    std::thread::scope(|threads| {
        threads.spawn(|| report_while_counting(&counts, &done, stop, on));
        // The count runs on this thread. Where the probe starts a walk, on one of the lane's threads, `install`
        // runs it in place, and rayon's scope keeps this thread taking the lane's jobs while it waits. Waiting
        // here for a job queued to the lane instead held the lane up for good once each of its threads was a
        // walk doing that: a menu on more folders than the lane has threads.
        let _notify = NotifyOnDrop(&done);
        pool::install(lane, || rayon::scope(|scope| visit(scope, root, &counts, false, true)));
    });
    if stop.load(Ordering::Relaxed) {
        return;
    }
    // A walk that ran out of time ends with what it counted, not done.
    on(counts.report(!counts.timed_out.load(Ordering::Relaxed)));
}

/// Gives `on` what `counts` has counted about every 150 ms, until `done` says the count ended or `stop` is set.
fn report_while_counting(
    counts: &Walk<'_>,
    done: &(std::sync::Mutex<bool>, std::sync::Condvar),
    stop: &AtomicBool,
    on: &mut (dyn FnMut(Inside) + Send),
) {
    let mut last = Instant::now();
    let mut guard = done.0.lock().unwrap_or_else(PoisonError::into_inner);
    while !*guard {
        let wait = REPORT_EVERY
            .saturating_sub(last.elapsed())
            .min(Duration::from_millis(50));
        let (next, _) = done.1.wait_timeout(guard, wait).unwrap_or_else(PoisonError::into_inner);
        guard = next;
        if *guard || stop.load(Ordering::Relaxed) {
            break;
        }
        if last.elapsed() >= REPORT_EVERY {
            drop(guard);
            on(counts.report(false));
            last = Instant::now();
            guard = done.0.lock().unwrap_or_else(PoisonError::into_inner);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    /// A folder of its own under the temp folder, removed when dropped.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Scratch {
            let dir = std::env::temp_dir().join(format!("glint-aware-inside-{}-{name}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            let _ = fs::create_dir_all(&dir);
            Scratch(dir)
        }

        fn put(&self, relative: &str, bytes: usize) {
            let file = self.0.join(relative);
            if let Some(parent) = file.parent() {
                let _ = fs::create_dir_all(parent);
            }
            let _ = fs::write(file, vec![b'x'; bytes]);
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// 3 files in the root (one is the Cargo.toml), 2 in `sub`, 1 in `target`: 6 files, 2 folders, 1,000 bytes.
    fn small_tree(name: &str) -> Scratch {
        let tree = Scratch::new(name);
        tree.put("Cargo.toml", 100);
        tree.put("a.txt", 50);
        tree.put("b.txt", 150);
        tree.put("sub/c.txt", 200);
        tree.put("sub/d.txt", 300);
        tree.put("target/e.bin", 200);
        tree
    }

    fn walked(path: &Path, stop: &AtomicBool) -> Vec<Inside> {
        let mut reports = Vec::new();
        walk(path, Lane::Now, stop, &mut |inside| reports.push(inside));
        reports
    }

    #[test]
    fn a_file_placeholder_is_counted_but_a_folder_link_is_not_followed() {
        // A cloud file placeholder carries a reparse point: it is counted by the size its metadata gives, which
        // reads nothing.
        assert!(!is_link(false, false, REPARSE_POINT));
        assert!(!is_link(false, false, 0));
        // A junction, or a cloud folder, is not followed: it would loop or download.
        assert!(is_link(true, false, REPARSE_POINT));
        assert!(!is_link(true, false, 0));
        // A symlink of either kind is not followed.
        assert!(is_link(false, true, 0) && is_link(true, true, 0));
    }

    #[test]
    fn junk_is_what_clean_up_takes_for_it() {
        let tree = Scratch::new("junk");
        let junk = |name: &str| is_junk_folder(&tree.0.join(name));
        assert!(!junk("target"));
        tree.put("Cargo.toml", 1);
        assert!(junk("target") && junk("Target"));
        assert!(!junk("node_modules") && !junk(".next"));
        tree.put("package.json", 1);
        assert!(junk("node_modules") && junk(".next"));
        assert!(junk("__pycache__"));
        assert!(!junk("bin") && !junk("obj"));
        tree.put("App.csproj", 1);
        assert!(junk("bin") && junk("obj"));
        assert!(!junk(".venv"));
        tree.put(".venv/pyvenv.cfg", 1);
        assert!(junk(".venv"));
        // Gradle's folder in a profile holds its settings, which no build makes again.
        assert!(!junk(".gradle"));
        tree.put("settings.gradle", 1);
        assert!(junk(".gradle"));
        assert!(!junk("src"));
        // With what only an installed program has beside them, they are its parts.
        tree.put("unins000.exe", 1);
        assert!(!junk("node_modules") && !junk("target") && !junk("__pycache__"));
    }

    #[test]
    fn a_dotnet_project_counts_its_bin_with_its_obj() {
        let tree = Scratch::new("dotnet");
        tree.put("App.csproj", 100);
        tree.put("bin/Debug/App.dll", 400);
        tree.put("obj/project.assets.json", 150);
        let reports = walked(&tree.0, &AtomicBool::new(false));
        assert_eq!(reports.last().map(|r| (r.bytes, r.junk)), Some((650, 550)));
    }

    #[test]
    fn a_small_tree_is_counted_with_its_junk() {
        let tree = small_tree("small");
        let reports = walked(&tree.0, &AtomicBool::new(false));
        let last = reports.last().copied();
        assert_eq!(
            last,
            Some(Inside {
                files: 6,
                folders: 2,
                bytes: 1000,
                junk: 200,
                done: true,
                from_index: false
            })
        );
    }

    #[test]
    fn only_the_last_report_is_done_and_counts_never_go_down() {
        let tree = small_tree("order");
        let reports = walked(&tree.0, &AtomicBool::new(false));
        assert_ne!(reports, Vec::<Inside>::new());
        let done = reports.iter().filter(|r| r.done).count();
        assert_eq!(done, 1);
        assert!(reports.last().is_some_and(|r| r.done));
        for pair in reports.windows(2) {
            assert!(pair[1].files >= pair[0].files && pair[1].folders >= pair[0].folders);
            assert!(pair[1].bytes >= pair[0].bytes && pair[1].junk >= pair[0].junk);
        }
    }

    #[test]
    fn a_walk_that_was_stopped_never_says_it_is_done() {
        let tree = small_tree("stopped");
        let reports = walked(&tree.0, &AtomicBool::new(true));
        assert!(reports.iter().all(|r| !r.done));
    }

    #[test]
    fn more_walks_than_the_lane_has_threads_all_end() {
        // The probe starts each walk as a job on the lane. A walk once waited for its count queued behind the
        // others, so as many walks as the lane has threads held the lane up for good.
        let tree = small_tree("many");
        let walks = pool::threads(Lane::Quiet) + 2;
        let (sent, ended) = std::sync::mpsc::channel();
        for _ in 0..walks {
            let (root, sent) = (tree.0.clone(), sent.clone());
            pool::spawn(Lane::Quiet, move || {
                let mut last = None;
                let mut keep = |inside: Inside| last = Some(inside);
                walk(&root, Lane::Quiet, &AtomicBool::new(false), &mut keep);
                let _ = sent.send(last.is_some_and(|inside| inside.done && inside.files == 6));
            });
        }
        let counted = (0..walks)
            .map_while(|_| ended.recv_timeout(Duration::from_secs(30)).ok())
            .filter(|&counted| counted)
            .count();
        assert_eq!(counted, walks);
    }

    #[test]
    fn a_file_or_a_missing_path_is_never_reported() {
        let tree = small_tree("notfolder");
        let stop = AtomicBool::new(false);
        assert_eq!(walked(&tree.0.join("a.txt"), &stop), Vec::<Inside>::new());
        assert_eq!(walked(&tree.0.join("nothing-here"), &stop), Vec::<Inside>::new());
    }

    #[test]
    fn a_junction_back_to_the_root_is_not_followed() {
        let tree = small_tree("junction");
        let link = tree.0.join("loop");
        let made = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .arg(&link)
            .arg(&tree.0)
            .output()
            .is_ok_and(|out| out.status.success());
        if !made {
            return;
        }
        let reports = walked(&tree.0, &AtomicBool::new(false));
        let _ = fs::remove_dir(&link);
        assert_eq!(
            reports.last().copied(),
            Some(Inside {
                files: 6,
                folders: 2,
                bytes: 1000,
                junk: 200,
                done: true,
                from_index: false
            })
        );
    }
}
