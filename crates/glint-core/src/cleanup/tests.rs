#![expect(clippy::disallowed_methods, reason = "tests check their own paths as text")]
use super::big::find_big;
use super::empty::{below, find_empty};
use super::junk::{Candidate, keep_junk, last_changed, names};
use super::leftovers::{LEFTOVERS, find_leftovers, held, leftover};
use super::*;
use glint_model::num::nearest_f64;
use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;
use std::time::SystemTime;

/// A fresh folder for a test, removed with what's in it when it's dropped.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Scratch {
        let dir = std::env::temp_dir().join(format!("glint-cleanup-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Scratch(dir)
    }

    fn mk(&self, path: &str) {
        fs::create_dir_all(self.0.join(path)).unwrap();
    }

    fn put(&self, path: &str, bytes: usize) {
        let path = self.0.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, vec![b'x'; bytes]).unwrap();
    }

    fn root(&self) -> String {
        self.0.to_string_lossy().into_owned()
    }

    /// What `report` listed, from this folder, with forward slashes.
    fn listed(&self, report: &Report) -> Vec<String> {
        let root = self.root();
        report
            .items
            .iter()
            .map(|f| {
                f.path
                    .strip_prefix(&root)
                    .unwrap()
                    .trim_start_matches('\\')
                    .replace('\\', "/")
            })
            .collect()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// fd comes with the app; a checkout that hasn't been built (or a CI runner without it) skips.
fn have_fd() -> bool {
    let found = crate::proc::locate("fd").is_some();
    if !found {
        eprintln!("fd isn't here: skipped");
    }
    found
}

#[test]
fn tells_junk_from_folders_that_only_share_its_name() {
    let dir = Scratch::new("junk");
    // A Node project, with a package inside its node_modules that has its own.
    dir.mk("web/node_modules/left-pad/node_modules");
    dir.put("web/package.json", 1);
    dir.put("web/node_modules/left-pad/package.json", 1);
    // A Rust project; a "target" folder that's just a folder; a .NET project's bin and obj.
    dir.mk("rust/target/debug");
    dir.put("rust/Cargo.toml", 1);
    dir.mk("photos/target");
    dir.mk("app/bin");
    dir.mk("app/obj");
    dir.put("app/App.csproj", 1);
    // A venv (known by what's in it), a cache by name, a CMake build, a Unity project.
    dir.put("py/.venv/pyvenv.cfg", 1);
    dir.mk("py/src/__pycache__");
    dir.put("native/build/CMakeCache.txt", 1);
    dir.mk("native/out");
    dir.mk("game/Library");
    dir.mk("game/Assets");
    dir.mk("game/ProjectSettings");
    // A worktree whose node_modules is a junction to the main checkout's.
    dir.put("worktree/package.json", 1);
    let linked = std::process::Command::new("cmd")
        .arg("/C")
        .arg("mklink")
        .arg("/J")
        .arg(dir.0.join("worktree\\node_modules"))
        .arg(dir.0.join("web\\node_modules"))
        .output()
        .unwrap();
    assert!(
        linked.status.success(),
        "mklink /J: {}",
        String::from_utf8_lossy(&linked.stderr)
    );
    let found = |path: &str| Candidate {
        path: dir.0.join(path).to_string_lossy().into_owned(),
        size: None,
    };
    let candidates = [
        "web/node_modules",
        "web/node_modules/left-pad/node_modules",
        "rust/target",
        "photos/target",
        "app/bin",
        "app/obj",
        "py/.venv",
        "py/src/__pycache__",
        "native/build",
        "native/out",
        "game/Library",
        "game/Assets",
        "worktree/node_modules",
    ]
    .map(found);
    let kept: Vec<(String, &str)> = keep_junk(candidates.into())
        .into_iter()
        .map(|(c, what)| {
            (
                c.path
                    .strip_prefix(&*dir.root())
                    .unwrap()
                    .trim_start_matches('\\')
                    .replace('\\', "/"),
                what,
            )
        })
        .collect();
    assert_eq!(
        kept,
        [
            ("app/bin".to_string(), ".NET builds"),
            ("app/obj".to_string(), ".NET builds"),
            ("game/Library".to_string(), "Unity caches"),
            ("native/build".to_string(), "CMake builds"),
            ("py/.venv".to_string(), "Python virtual environments"),
            ("py/src/__pycache__".to_string(), "Python and Jupyter caches"),
            ("rust/target".to_string(), "Rust builds"),
            ("web/node_modules".to_string(), "Node.js packages and builds"),
        ]
    );
}

#[test]
fn dates_a_project_by_its_own_files() {
    use std::os::windows::fs::OpenOptionsExt;
    use std::time::Duration;
    let dir = Scratch::new("dates");
    dir.mk("target/debug");
    dir.mk(".git");
    for p in ["Cargo.toml", "src/main.rs", "target/debug/app.exe", ".git/FETCH_HEAD"] {
        dir.put(p, 1);
    }
    let days_ago = |days: u64| SystemTime::now() - Duration::from_secs(days * 86_400);
    // Folders too (FILE_WRITE_ATTRIBUTES, FILE_FLAG_BACKUP_SEMANTICS): theirs change as what's in them comes and goes.
    let set = |p: &str, when: SystemTime| {
        fs::OpenOptions::new()
            .access_mode(0x100)
            .custom_flags(0x0200_0000)
            .open(dir.0.join(p))
            .unwrap()
            .set_modified(when)
            .unwrap();
    };
    set("Cargo.toml", days_ago(90));
    set("src/main.rs", days_ago(60));
    set("src", days_ago(70));
    set("", days_ago(80));
    let skip = HashSet::from([dir.0.join("target").to_string_lossy().to_lowercase()]);
    let ms = |t: SystemTime| i64::try_from(t.duration_since(UNIX_EPOCH).unwrap().as_millis()).unwrap();
    let stop = AtomicBool::new(false);
    // Its build output and .git are new; nothing of its own is.
    assert!((last_changed(&dir.0, &skip, &stop) - ms(days_ago(60))).abs() < 2_000);
    dir.put("src/lib.rs", 1);
    assert!(last_changed(&dir.0, &skip, &stop) > ms(SystemTime::now()) - 60_000);
}

#[test]
fn looks_for_each_name_once() {
    let all = names();
    assert!(all.contains(&"node_modules") && all.contains(&"target") && all.contains(&"build"));
    assert_eq!(all.iter().filter(|n| **n == "target").count(), 1);
}

#[test]
fn knows_what_programs_leave_behind() {
    assert_eq!(leftover("~$Report.docx"), Some("Office owner files"));
    assert_eq!(leftover("Thumbs.db"), Some("Thumbnail caches"));
    assert_eq!(leftover("ehthumbs_vista.db"), Some("Thumbnail caches"));
    assert_eq!(leftover("setup.TMP"), Some("Temporary files"));
    assert_eq!(leftover(".~lock.budget.ods#"), Some("LibreOffice lock files"));
    assert_eq!(leftover(".DS_Store"), Some("macOS folder settings"));
    assert_eq!(leftover("._IMG_0001.JPG"), Some("macOS resource forks"));
    // Only the name: not a file called just that, nor one that only contains it.
    for name in [
        ".tmp",
        "tmp",
        "~$",
        "._",
        ".~lock.#",
        "notes.txt",
        "thumbs.db.bak",
        "my.tmp.txt",
    ] {
        assert_eq!(leftover(name), None, "{name}");
    }
    assert_eq!(
        LEFTOVERS.iter().map(|(n, _)| n.glob()).take(4).collect::<Vec<_>>(),
        ["*.tmp", "*.temp", "~$*", ".~lock.*#"]
    );
}

#[test]
fn keeps_out_of_windows_and_the_recycle_bin() {
    let windows = WINDOWS.clone();
    assert!(off_limits(&windows));
    assert!(off_limits(&format!(r"{windows}\Temp\x.tmp")));
    assert!(!off_limits(&format!("{windows}.old")));
    assert!(off_limits(r"D:\$RECYCLE.BIN\S-1-5-21\$R1.tmp"));
    assert!(off_limits(r"E:\System Volume Information\x"));
    assert!(!off_limits(r"C:\Users\me\Recycle Bin notes\a.tmp"));
    assert!(
        below(r"c:\", r"c:\repos")
            && below(r"c:\repos", r"c:\repos\a")
            && !below(r"c:\repos", r"c:\repos2\a")
            && !below(r"c:\repos", r"c:\repos")
    );
}

#[test]
fn leaves_out_files_a_program_has_open() {
    use std::os::windows::fs::OpenOptionsExt;
    let dir = Scratch::new("held");
    dir.put("~$letter.docx", 162);
    let path = dir.0.join("~$letter.docx").to_string_lossy().into_owned();
    assert!(!held(&path));
    // As Word holds it: open, sharing reads and writes but not deleting.
    let open = fs::OpenOptions::new()
        .read(true)
        .share_mode(0x1 | 0x2)
        .open(&path)
        .unwrap();
    assert!(held(&path));
    drop(open);
    assert!(!held(&path));
}

#[test]
fn a_stopped_scan_is_cancelled() {
    let run = Run::default();
    run.stop.store(true, Ordering::Relaxed);
    let dir = Scratch::new("stopped");
    for mode in [Mode::Junk, Mode::Empty, Mode::Temporary, Mode::Big { at_least: 1 }] {
        let stopped = scan(&dir.root(), mode, &run, false);
        assert!(matches!(stopped, Err(Error::Cancelled)), "{stopped:?}");
    }
}

/// The index can hand a hit over and then fail, and fd then finds the same file again: the report
/// lists and totals it once.
#[test]
fn a_file_found_twice_is_listed_and_totalled_once() {
    let items = vec![
        Found::new(r"C:\dir\big.bin".into(), 10, 1, ""),
        Found::new(r"c:\DIR\BIG.BIN".into(), 10, 1, ""),
    ];
    let report = report(items, false, &Engines::default(), 0, Instant::now());
    assert_eq!(report.items.len(), 1);
    assert_eq!(report.total, 10);
}

#[test]
fn finds_empty_folders_and_files_left_behind_with_fd() {
    if !have_fd() {
        return;
    }
    let dir = Scratch::new("fd");
    // a is empty; b holds only empty folders, so it's empty too (and listed alone).
    dir.mk("a");
    dir.mk("b/c");
    dir.mk("b/d/e");
    // f holds a file; its g is empty. h holds a hidden folder, not looked into, so it isn't.
    dir.put("f/notes.txt", 10);
    dir.mk("f/g");
    dir.mk("h/.cache");
    let report = find_empty(&dir.root(), &Run::default(), false).unwrap();
    assert_eq!(dir.listed(&report), ["a", "b", "f/g"]);
    assert_eq!(report.engine, "fd");

    dir.put("f/~$letter.docx", 162);
    dir.put("f/g2/Thumbs.db", 4096);
    dir.put("f/setup.tmp", 1000);
    dir.put("f/keep.tmp.txt", 1000);
    let report = find_leftovers(&dir.root(), &Run::default(), false).unwrap();
    assert_eq!(
        dir.listed(&report),
        ["f/g2/Thumbs.db", "f/setup.tmp", "f/~$letter.docx"]
    );
    assert_eq!(
        report.items.iter().map(|f| f.kind.as_str()).collect::<Vec<_>>(),
        ["Thumbnail caches", "Temporary files", "Office owner files"]
    );
    assert_eq!(report.total, 4096 + 1000 + 162);

    dir.put("big.bin", 3 << 20);
    dir.put("f/bigger.iso", 5 << 20);
    // A program's, even where AppData isn't hidden: WSL's disk is a whole system.
    dir.put("AppData/Local/wsl/ext4.vhdx", 4 << 20);
    let report = find_big(&dir.root(), 2 << 20, &Run::default(), false).unwrap();
    assert_eq!(dir.listed(&report), ["f/bigger.iso", "big.bin"]);
    assert!(report.items.iter().all(|f| f.date > 0));
}

/// `GLINT_CLEAN_ROOT=C:\Repos cargo test --release -- --ignored --nocapture cleans_up_a_real_folder`:
/// what a real folder holds, and how long finding it takes (nothing is removed).
/// `GLINT_CLEAN_MODE` is junk (the default), empty, temp or big (1 GB and up); `GLINT_CLEAN_FD=1`
/// leaves the index out; `GLINT_CLEAN_ALL=1` lists everything found.
#[test]
#[ignore = "needs GLINT_CLEAN_ROOT, a real folder to clean"]
fn cleans_up_a_real_folder() {
    let Ok(root) = std::env::var("GLINT_CLEAN_ROOT") else {
        return;
    };
    let mode = match std::env::var("GLINT_CLEAN_MODE").as_deref() {
        Ok("empty") => Mode::Empty,
        Ok("temp") => Mode::Temporary,
        Ok("big") => Mode::Big { at_least: 1 << 30 },
        _ => Mode::Junk,
    };
    let report = scan(&root, mode, &Run::default(), std::env::var("GLINT_CLEAN_FD").is_err()).unwrap();
    println!(
        "{} items (+{} more, {} held), {:.1} GB, by {} in {:.0} ms",
        report.items.len(),
        report.more,
        report.held,
        nearest_f64(report.total) / f64::from(1u32 << 30),
        report.engine,
        report.elapsed
    );
    let now = i64::try_from(SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis()).unwrap();
    for item in report.items.iter().take(if std::env::var("GLINT_CLEAN_ALL").is_ok() {
        usize::MAX
    } else {
        15
    }) {
        let days = if item.date > 0 {
            format!("{} days", (now - item.date) / 86_400_000)
        } else {
            "?".into()
        };
        println!(
            "{:>10.1} MB  {}  ({}, {days} ago)",
            nearest_f64(item.size) / f64::from(1 << 20),
            item.path,
            item.kind
        );
    }
    println!(
        "{} of {} with no date",
        report.items.iter().filter(|i| i.date == 0).count(),
        report.items.len()
    );
}
