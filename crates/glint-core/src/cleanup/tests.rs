#![expect(clippy::disallowed_methods, reason = "tests check their own paths as text")]
use super::big::find_big;
use super::empty::{below, find_empty};
use super::junk::{Candidate, Marker, RULES, keep_junk, last_changed, names, resolve_sizes};
use super::leftovers::{LEFTOVERS, find_leftovers, held, held_flags, leftover};
use super::programs::{Programs, in_app_data, installed, own};
use super::search::fd_paths;
use super::*;
use glint_model::num::nearest_f64;
use std::collections::{HashMap, HashSet};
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
        let stopped = scan(
            &dir.root(),
            mode,
            &ScanOptions::default(),
            &run,
            false,
            &Reporter::none(),
        );
        assert!(matches!(stopped, Err(Error::Cancelled)), "{stopped:?}");
    }
}

#[test]
fn a_process_that_a_stopped_scan_starts_late_is_stopped_at_once() {
    use std::process::{Command, Stdio};
    let run = start("late");
    cancel_cleanup("late");
    // cmd waits for a line that never comes, as a sizing worker would measure on.
    let child = Command::new("cmd.exe")
        .args(["/d", "/c", "set /p line="])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let pid = run.child.replace(child);
    assert!(run.child.finish(pid).is_none(), "it ran to its end");
}

/// The index can hand a hit over and then fail, and fd then finds the same file again: the report
/// lists and totals it once.
#[test]
fn a_file_found_twice_is_listed_and_totalled_once() {
    let items = vec![
        Found::new(r"C:\dir\big.bin".into(), 10, 1, ""),
        Found::new(r"c:\DIR\BIG.BIN".into(), 10, 1, ""),
    ];
    let report = report(
        items,
        false,
        &Engines::default(),
        Extras::default(),
        &ScanOptions::default(),
        Instant::now(),
    );
    assert_eq!(report.items.len(), 1);
    assert_eq!(report.total, 10);
}

/// The cap applies after the keep list: an item to keep doesn't take a place from what is listed.
#[test]
fn keeping_comes_before_the_cap() {
    let mut items: Vec<Found> = (0..MAX_LISTED)
        .map(|i| Found::new(format!(r"C:\dir\f{i:05}.bin"), 1, 1, ""))
        .collect();
    items.push(Found::new(r"C:\dir\keep.bin".into(), u64::MAX, 1, ""));
    let options = ScanOptions {
        keep: vec![r"c:\DIR\keep.bin\".into()],
        ..Default::default()
    };
    let report = report(
        items,
        false,
        &Engines::default(),
        Extras::default(),
        &options,
        Instant::now(),
    );
    // Were it cut first, the kept item (the biggest) would be listed and another one lost: 4,999 and more = 1.
    assert_eq!(report.items.len(), MAX_LISTED);
    assert_eq!(report.more, 0);
    assert!(report.items.iter().all(|f| !f.path.ends_with("keep.bin")));
}

/// The default limit is what the dialog has always listed: 5,000, and the rest counted as more.
#[test]
fn the_default_limit_is_five_thousand() {
    let items: Vec<Found> = (0..MAX_LISTED + 7)
        .map(|i| Found::new(format!(r"C:\dir\f{i:05}.bin"), 1, 1, ""))
        .collect();
    let report = report(
        items,
        false,
        &Engines::default(),
        Extras::default(),
        &ScanOptions::default(),
        Instant::now(),
    );
    assert_eq!(report.items.len(), MAX_LISTED);
    assert_eq!(report.more, 7);
    assert_eq!(report.total, u64::try_from(MAX_LISTED).unwrap());
}

/// A smaller limit lists that many, counts the rest, and totals what it listed; the keep list still
/// comes first, so a kept item neither takes a place nor counts as more.
#[test]
fn a_small_limit_lists_that_many_and_counts_the_rest() {
    let mut items: Vec<Found> = (1..=5)
        .map(|i| Found::new(format!(r"C:\dir\f{i}.bin"), i, 1, ""))
        .collect();
    items.push(Found::new(r"C:\dir\keep.bin".into(), 100, 1, ""));
    let options = ScanOptions {
        keep: vec![r"C:\dir\keep.bin".into()],
        limit: 2,
        ..Default::default()
    };
    let report = report(
        items,
        false,
        &Engines::default(),
        Extras::default(),
        &options,
        Instant::now(),
    );
    assert_eq!(report.items.len(), 2);
    assert_eq!(report.more, 3);
    // The two biggest of what is left: 5 and 4.
    assert_eq!(report.total, 9);
}

/// A limit of 0 lists nothing, but still says how much was found.
#[test]
fn a_zero_limit_lists_nothing_and_counts_everything() {
    let items: Vec<Found> = (0..3)
        .map(|i| Found::new(format!(r"C:\dir\f{i}.bin"), 10, 1, ""))
        .collect();
    let options = ScanOptions {
        limit: 0,
        ..Default::default()
    };
    let report = report(
        items,
        false,
        &Engines::default(),
        Extras::default(),
        &options,
        Instant::now(),
    );
    assert!(report.items.is_empty());
    assert_eq!(report.more, 3);
    assert_eq!(report.total, 0);
}

/// `usize::MAX` asks for everything, past the default cap, and doesn't overflow the more count.
#[test]
fn the_widest_limit_lists_everything() {
    let items: Vec<Found> = (0..=MAX_LISTED)
        .map(|i| Found::new(format!(r"C:\dir\f{i:05}.bin"), 1, 1, ""))
        .collect();
    let options = ScanOptions {
        limit: usize::MAX,
        ..Default::default()
    };
    let report = report(
        items,
        false,
        &Engines::default(),
        Extras::default(),
        &options,
        Instant::now(),
    );
    assert_eq!(report.items.len(), MAX_LISTED + 1);
    assert_eq!(report.more, 0);
    assert_eq!(report.total, u64::try_from(MAX_LISTED + 1).unwrap());
}

#[test]
fn keeping_a_folder_keeps_what_is_below_it() {
    let items = vec![
        Found::new(r"C:\Work\web\node_modules".into(), 10, 1, ""),
        Found::new(r"C:\Work\rust\target".into(), 20, 1, ""),
    ];
    let options = ScanOptions {
        keep: vec![r"C:\Work\web".into()],
        ..Default::default()
    };
    let report = report(
        items,
        false,
        &Engines::default(),
        Extras::default(),
        &options,
        Instant::now(),
    );
    assert_eq!(report.items.len(), 1);
    assert_eq!(report.items[0].path, r"C:\Work\rust\target");
}

#[test]
fn untouched_for_lists_only_dated_items_older_than_it() {
    let day = 86_400_000i64;
    let now = now_ms();
    let items = vec![
        Found::new(r"C:\a\new".into(), 1, now - day, ""),
        Found::new(r"C:\a\old".into(), 2, now - 40 * day, ""),
        // No date: nothing says it was left alone.
        Found::new(r"C:\a\unknown".into(), 3, 0, ""),
    ];
    let untouched = ScanOptions {
        untouched_for: Some(u64::try_from(30 * day).unwrap()),
        ..Default::default()
    };
    let filtered = report(
        items.clone(),
        false,
        &Engines::default(),
        Extras::default(),
        &untouched,
        Instant::now(),
    );
    assert_eq!(filtered.items.len(), 1);
    assert_eq!(filtered.items[0].path, r"C:\a\old");
    // None keeps everything, the undated too.
    let all = report(
        items,
        false,
        &Engines::default(),
        Extras::default(),
        &ScanOptions::default(),
        Instant::now(),
    );
    assert_eq!(all.items.len(), 3);
}

#[test]
fn an_unsized_path_is_reported_only_while_it_is_listed() {
    let items = vec![Found::new(r"C:\a\listed".into(), 5, 1, "")];
    let extras = Extras {
        unsized_paths: vec![r"C:\a\listed".into(), r"C:\a\cut".into()],
        ..Default::default()
    };
    let report = report(
        items,
        false,
        &Engines::default(),
        extras,
        &ScanOptions::default(),
        Instant::now(),
    );
    assert_eq!(report.unsized_paths, [r"C:\a\listed"]);
}

/// Every rule is exercised: its marker makes the folder junk, and the name alone doesn't (Anywhere,
/// which takes the name alone by design, has no marker to leave out).
#[test]
fn every_junk_rule_needs_its_marker() {
    for (ix, rule) in RULES.iter().enumerate() {
        for name in rule.names {
            let dir = Scratch::new(&format!("rule-{ix}-{name}"));
            dir.mk(name);
            let found = || {
                keep_junk(vec![Candidate {
                    path: dir.0.join(name).to_string_lossy().into_owned(),
                    size: None,
                }])
                .into_iter()
                .map(|(_, what)| what)
                .collect::<Vec<_>>()
            };
            if !matches!(rule.marker, Marker::Anywhere) {
                assert!(found().is_empty(), "{name} alone is not junk");
            }
            match rule.marker {
                Marker::Anywhere => {}
                Marker::Beside(files) => dir.put(files[0], 1),
                Marker::BesideExt(exts) => dir.put(&format!("project.{}", exts[0]), 1),
                Marker::BesideDirs(dirs) => {
                    for d in dirs {
                        dir.mk(d);
                    }
                }
                Marker::Inside(files) => dir.put(&format!("{name}/{}", files[0]), 1),
            }
            assert_eq!(found(), [rule.what], "{name} with its marker");
        }
    }
}

#[test]
fn junk_where_clean_up_never_looks_is_left_out() {
    let dir = Scratch::new("off-limits-junk");
    dir.mk("$Recycle.Bin/S-1-5-21/web/node_modules");
    dir.put("$Recycle.Bin/S-1-5-21/web/package.json", 1);
    dir.mk("web/node_modules");
    dir.put("web/package.json", 1);
    let candidate = |path: String| Candidate { path, size: None };
    let kept = keep_junk(vec![
        candidate(
            dir.0
                .join(r"$Recycle.Bin\S-1-5-21\web\node_modules")
                .to_string_lossy()
                .into_owned(),
        ),
        // Not made: left out before it is looked at.
        candidate(format!(r"{}\Temp\node_modules", WINDOWS.clone())),
        candidate(dir.0.join(r"web\node_modules").to_string_lossy().into_owned()),
    ]);
    assert_eq!(kept.len(), 1);
    assert!(kept[0].0.path.ends_with(r"web\node_modules"));
}

/// Bug: Clean up on the whole of C: took npm's packages and VS Code's own code for a project's junk, and neither
/// started again.
#[test]
fn what_is_where_programs_are_installed_is_theirs() {
    let mine = |path: &str| !own(&path.to_lowercase());
    for path in [
        r"C:\Program Files\nodejs\node_modules\npm\node_modules",
        r"D:\Program Files (x86)\Lights\profiles\red.tmp",
        r"C:\ProgramData\chocolatey\lib\tool\dist",
        r"C:\Users\me\AppData\Local\Programs\Microsoft VS Code\5333c1dd67\resources\app\out",
        r"C:\Users\me\AppData\Roaming\npm\node_modules\pnpm\dist",
        r"C:\Users\me\.vscode\extensions\someone.tool-1.0.0\out",
        // With a stray package.json in the profile, the folder itself has junk's name and what proves it.
        r"C:\Users\me\.cache",
        r"C:\Users\me\scoop\apps\python\current\Lib\__pycache__",
        r"D:\scoop\persist\postgresql\data\pg_notify",
        r"D:\SteamLibrary\steamapps\common\Game\build",
        r"C:\node-v24-win-x64\node_modules\npm\node_modules",
        r"C:\Python313\Lib\site-packages\pip\__pycache__",
        r"C:\Users\me\go\pkg\mod\example.com\server@v1.2.0\web\dist",
        r"C:\inetpub",
        r"C:\PerfLogs\Admin",
    ] {
        assert!(!mine(path), "{path}");
    }
    for path in [
        r"C:\Repos\web\node_modules",
        r"C:\Repos\web\.next",
        r"C:\Users\me\source\repos\App\bin",
        r"C:\Users\me\go\src\site\web\dist",
        r"D:\Programs of mine\web\dist",
        // The checkouts that agents work in.
        r"C:\Users\me\.codex\worktrees\ab12\web\node_modules",
        r"C:\Users\me\.claude-worktrees\web\dist",
        r"C:\Users\me\AppData\Local\Temp\build\target",
    ] {
        assert!(mine(path), "{path}");
    }
    // What is in Temp can go, not Temp itself.
    assert!(in_app_data(r"c:\users\me\appdata\local\temp"));
    // Programs leave temporary files all over AppData: only where they are installed is it left out for those.
    assert!(!installed(r"c:\users\me\appdata\local\app\cache\page.tmp"));
    assert!(installed(r"c:\users\me\appdata\local\programs\app\theme.tmp"));
}

#[test]
fn a_program_in_any_other_place_is_told_by_a_file_of_its_own() {
    let dir = Scratch::new("programs");
    // Unpacked where its user likes: the file is beside the program, its code is two folders down.
    dir.put("Tools/Editor/icudtl.dat", 1);
    dir.put("Tools/Editor/resources/app/package.json", 1);
    dir.mk("Tools/Editor/resources/app/out");
    dir.mk("Tools/Editor/resources/app/node_modules");
    dir.put("extensions/tool/.vsixmanifest", 1);
    dir.put("extensions/tool/package.json", 1);
    dir.mk("extensions/tool/dist");
    // A web server with an app of its own, and a site of the person's in it.
    dir.put("xampp/uninstall.exe", 1);
    dir.put("xampp/phpMyAdmin/composer.json", 1);
    dir.mk("xampp/phpMyAdmin/vendor");
    dir.put("xampp/htdocs/shop/composer.json", 1);
    dir.mk("xampp/htdocs/shop/vendor");
    // A checkout in a program's folder is someone's project.
    dir.put("Engine/unins000.exe", 1);
    dir.put("Engine/plugins/mine/.git/HEAD", 1);
    dir.put("Engine/plugins/mine/package.json", 1);
    dir.mk("Engine/plugins/mine/dist");
    // Any program's uninstaller can lie in Downloads.
    dir.put("Downloads/uninstall.exe", 1);
    dir.put("Downloads/web/package.json", 1);
    dir.mk("Downloads/web/node_modules");
    let candidates = [
        "Tools/Editor/resources/app/out",
        "Tools/Editor/resources/app/node_modules",
        "extensions/tool/dist",
        "xampp/phpMyAdmin/vendor",
        "xampp/htdocs/shop/vendor",
        "Engine/plugins/mine/dist",
        "Downloads/web/node_modules",
    ]
    .map(|path| Candidate {
        path: dir.0.join(path.replace('/', "\\")).to_string_lossy().into_owned(),
        size: None,
    });
    let kept: Vec<String> = keep_junk(candidates.into())
        .into_iter()
        .map(|(c, _)| {
            let below = c.path.strip_prefix(&dir.root()).unwrap();
            below.trim_start_matches('\\').replace('\\', "/")
        })
        .collect();
    assert_eq!(
        kept,
        [
            "Downloads/web/node_modules",
            "Engine/plugins/mine/dist",
            "xampp/htdocs/shop/vendor"
        ]
    );
}

#[test]
fn knows_an_uninstaller_by_its_name() {
    let dir = Scratch::new("uninstallers");
    for (ix, (name, uninstalls)) in [
        ("unins000.exe", true),
        ("Uninstall.exe", true),
        ("uninst.exe", true),
        ("Uninstall Notion.exe", true),
        ("Uninstall-Miniconda3.exe", true),
        ("uninstalltool_setup.exe", false),
        ("unins.exe", false),
        ("uninstall.md", false),
    ]
    .into_iter()
    .enumerate()
    {
        dir.put(&format!("{ix}/{name}"), 1);
        let part = dir.0.join(ix.to_string()).join("part");
        assert_eq!(Programs::default().hold(&part), uninstalls, "{name}");
    }
}

/// What the whole of a drive has, small: a program where programs go, a database elsewhere, and a project.
#[test]
fn no_kind_offers_a_part_of_an_installed_program() {
    if !have_fd() {
        return;
    }
    let dir = Scratch::new("drive");
    dir.put("Program Files/nodejs/node_modules/npm/package.json", 1);
    dir.mk("Program Files/nodejs/node_modules/npm/node_modules/left-pad");
    dir.put("Program Files/Lights/red.tmp", 10);
    dir.put("Program Files/Game/data.pak", 3 << 20);
    dir.put("Program Files/Game/package.json", 1);
    dir.mk("Program Files/Game/mods");
    dir.put("db/data/PG_VERSION", 2);
    dir.mk("db/data/pg_notify");
    dir.put("db/data/state.tmp", 10);
    dir.put("db/data/base/24576", 3 << 20);
    dir.put("tool/venv/Lib/site-packages/torch/lib/cuda.dll", 3 << 20);
    dir.mk("web/notes");
    dir.put("web/old.tmp", 10);
    dir.put("web/film.mkv", 3 << 20);
    for (mode, mine) in [
        (Mode::Junk, None),
        (Mode::Empty, Some("web/notes")),
        (Mode::Temporary, Some("web/old.tmp")),
        (Mode::Big { at_least: 2 << 20 }, Some("web/film.mkv")),
    ] {
        let listed = |root: &str| {
            let options = ScanOptions::default();
            dir.listed(&scan(root, mode, &options, &Run::default(), false, &Reporter::none()).unwrap())
        };
        assert_eq!(listed(&dir.root()), Vec::from_iter(mine), "{mode:?}");
        // Looking in a program's own folder asks for the big files there, and still for no part that it needs.
        for (own, big) in [
            ("Program Files/Game", "Program Files/Game/data.pak"),
            ("db/data", "db/data/base/24576"),
            (
                "tool/venv/Lib/site-packages/torch",
                "tool/venv/Lib/site-packages/torch/lib/cuda.dll",
            ),
        ] {
            let there = listed(&dir.0.join(own.replace('/', "\\")).to_string_lossy());
            let asked = matches!(mode, Mode::Big { .. }).then_some(big);
            assert_eq!(there, Vec::from_iter(asked), "{mode:?} in {own}");
        }
    }
}

#[test]
fn looks_below_more_folders_than_a_command_line_holds() {
    if !have_fd() {
        return;
    }
    let dir = Scratch::new("many-roots");
    let names: Vec<String> = (0..350).map(|i| format!("{i:03}-{}", "long".repeat(25))).collect();
    let roots: Vec<String> = names
        .iter()
        .map(|name| {
            dir.put(&format!("{name}/found.txt"), 1);
            format!(r"{}\{name}", dir.root())
        })
        .collect();
    assert!(roots.iter().map(String::len).sum::<usize>() > 32_767);
    let mut found = fd_paths(&["--type=file"], None, &roots, &[], &Run::default()).unwrap();
    found.sort();
    let files: Vec<String> = roots.iter().map(|root| format!(r"{root}\found.txt")).collect();
    assert_eq!(found, files);
}

#[test]
fn a_missed_size_is_asked_for_once_more_and_then_named() {
    let paths = vec![r"C:\a".to_string(), r"C:\b".to_string()];
    let mut calls = 0;
    let (measured, unsized_paths) = resolve_sizes(&paths, |asked| {
        calls += 1;
        let mut sizes = HashMap::new();
        for path in asked {
            // The first run loses C:\b; the second has it.
            if calls > 1 || path.as_str() != r"C:\b" {
                sizes.insert(path.to_lowercase(), 10);
            }
        }
        Ok(sizes)
    })
    .unwrap();
    assert_eq!(measured.len(), 2);
    assert_eq!(unsized_paths, Vec::<String>::new());
    assert_eq!(calls, 2);

    // What it misses both times is kept, and named as unsized.
    let (measured, unsized_paths) = resolve_sizes(&paths, |_| Ok(HashMap::new())).unwrap();
    assert!(measured.is_empty());
    assert_eq!(unsized_paths, paths);

    // A stopped run still stops.
    let stopped = resolve_sizes(&paths, |_| Err(Error::Cancelled));
    assert!(matches!(stopped, Err(Error::Cancelled)));
}

#[test]
fn a_held_file_is_reported_by_path() {
    use std::os::windows::fs::OpenOptionsExt;
    if !have_fd() {
        return;
    }
    let dir = Scratch::new("held-report");
    dir.put("~$letter.docx", 162);
    let path = dir.0.join("~$letter.docx").to_string_lossy().into_owned();
    // As Word holds it: open, sharing reads and writes but not deleting.
    let open = fs::OpenOptions::new()
        .read(true)
        .share_mode(0x1 | 0x2)
        .open(&path)
        .unwrap();
    let report = find_leftovers(
        &dir.root(),
        &ScanOptions::default(),
        &Run::default(),
        false,
        &Reporter::none(),
    )
    .unwrap();
    assert_eq!(report.held, 1);
    assert_eq!(report.held_paths, [path]);
    assert!(report.items.is_empty());
    drop(open);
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
    let report = find_empty(
        &dir.root(),
        &ScanOptions::default(),
        &Run::default(),
        false,
        &Reporter::none(),
    )
    .unwrap();
    assert_eq!(dir.listed(&report), ["a", "b", "f/g"]);
    assert_eq!(report.engine, "fd");

    dir.put("f/~$letter.docx", 162);
    dir.put("f/g2/Thumbs.db", 4096);
    dir.put("f/setup.tmp", 1000);
    dir.put("f/keep.tmp.txt", 1000);
    let report = find_leftovers(
        &dir.root(),
        &ScanOptions::default(),
        &Run::default(),
        false,
        &Reporter::none(),
    )
    .unwrap();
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
    let report = find_big(
        &dir.root(),
        2 << 20,
        &ScanOptions::default(),
        &Run::default(),
        false,
        &Reporter::none(),
    )
    .unwrap();
    assert_eq!(dir.listed(&report), ["f/bigger.iso", "big.bin"]);
    assert!(report.items.iter().all(|f| f.date > 0));

    // One that is only in the cloud takes no space here: recycling it would free nothing, and take it from there.
    let offline = glint_model::entries::attr::OFFLINE;
    glint_win::files::set_attributes(&dir.0.join("f/bigger.iso"), offline).unwrap();
    let report = find_big(
        &dir.root(),
        2 << 20,
        &ScanOptions::default(),
        &Run::default(),
        false,
        &Reporter::none(),
    )
    .unwrap();
    assert_eq!(dir.listed(&report), ["big.bin"]);
}

/// Bug: a share that had dropped, a stick that was out and a folder without permission had nothing to clean up.
#[test]
fn a_folder_that_cant_be_read_isnt_called_clean() {
    use crate::testing::icacls;
    if !have_fd() {
        return;
    }
    let dir = Scratch::new("closed");
    let look = |mode| {
        let options = ScanOptions::default();
        scan(&dir.root(), mode, &options, &Run::default(), false, &Reporter::none())
    };
    let modes = [Mode::Junk, Mode::Empty, Mode::Temporary, Mode::Big { at_least: 1 }];
    for open in modes.map(look) {
        assert_eq!(open.unwrap().items.len(), 0);
    }
    icacls(&dir.0, &["/deny", "*S-1-1-0:(RD)"]);
    let closed = modes.map(look);
    icacls(&dir.0, &["/remove:d", "*S-1-1-0"]);
    for closed in closed {
        assert!(
            matches!(&closed, Err(Error::Root(error)) if error.kind() == io::ErrorKind::PermissionDenied),
            "{closed:?}"
        );
    }
    fs::remove_dir(&dir.0).unwrap();
    for missing in modes.map(look) {
        assert!(matches!(missing, Err(Error::Root(_))), "{missing:?}");
    }
}

#[test]
fn progress_is_throttled_to_a_message_a_while() {
    let (sender, receiver) = std::sync::mpsc::channel();
    let reporter = Reporter::new(sender);
    reporter.phase(Phase::Searching, 0, 0, 0);
    // A burst far faster than the interval: at most one update gets through, not 10,000.
    for i in 0..10_000 {
        reporter.update(Phase::Searching, i, 0, 0);
    }
    reporter.phase(Phase::Done, 3, 0, 4);
    let messages: Vec<Progress> = receiver.try_iter().collect();
    assert_eq!(
        messages.first(),
        Some(&Progress {
            phase: Phase::Searching,
            files: 0,
            folders: 0,
            bytes: 0
        })
    );
    assert_eq!(
        messages.last(),
        Some(&Progress {
            phase: Phase::Done,
            files: 3,
            folders: 0,
            bytes: 4
        })
    );
    // Both phase messages always go; a slow moment could let one update in between, never a flood.
    assert!(messages.len() <= 3, "{messages:?}");
    // A receiver dropped early (the dialog closed) is not an error: nothing panics and the scan goes on.
    drop(receiver);
    reporter.phase(Phase::Done, 1, 1, 1);
}

#[test]
fn every_mode_reports_its_phases() {
    if !have_fd() {
        return;
    }
    let dir = Scratch::new("progress");
    dir.mk("a");
    dir.mk("b/c");
    dir.put("f/setup.tmp", 1000);
    dir.put("f/Thumbs.db", 4096);
    dir.put("big.bin", 3 << 20);
    // Junk finds nothing here, so it needs no pdu to size it.
    for mode in [
        Mode::Empty,
        Mode::Temporary,
        Mode::Big { at_least: 1 << 20 },
        Mode::Junk,
    ] {
        let (sender, receiver) = std::sync::mpsc::channel();
        let report = scan(
            &dir.root(),
            mode,
            &ScanOptions::default(),
            &Run::default(),
            false,
            &Reporter::new(sender),
        )
        .unwrap();
        let messages: Vec<Progress> = receiver.try_iter().collect();
        assert_eq!(messages.first().map(|p| p.phase), Some(Phase::Searching), "{mode:?}");
        assert_eq!(messages.last().map(|p| p.phase), Some(Phase::Done), "{mode:?}");
        // Throttled: a fast scan sends its phases, not a message per file.
        assert!(messages.len() < 20, "{mode:?}: {}", messages.len());
        let last = messages.last().unwrap();
        assert_eq!(last.files + last.folders, report.items.len(), "{mode:?}");
        assert_eq!(last.bytes, report.total, "{mode:?}");
    }
}

#[test]
fn the_report_is_the_same_with_and_without_progress() {
    if !have_fd() {
        return;
    }
    let dir = Scratch::new("same");
    dir.mk("a");
    dir.mk("b/c");
    dir.put("f/setup.tmp", 1000);
    dir.put("f/~$letter.docx", 162);
    dir.put("big.bin", 3 << 20);
    for mode in [
        Mode::Empty,
        Mode::Temporary,
        Mode::Big { at_least: 1 << 20 },
        Mode::Junk,
    ] {
        let plain = scan(
            &dir.root(),
            mode,
            &ScanOptions::default(),
            &Run::default(),
            false,
            &Reporter::none(),
        )
        .unwrap();
        let (sender, receiver) = std::sync::mpsc::channel();
        let reported = scan(
            &dir.root(),
            mode,
            &ScanOptions::default(),
            &Run::default(),
            false,
            &Reporter::new(sender),
        )
        .unwrap();
        assert!(receiver.try_iter().count() > 0, "{mode:?}");
        // Everything but how long each took, which is not a finding.
        let findings = |r: &Report| {
            (
                r.items
                    .iter()
                    .map(|f| (f.path.clone(), f.size, f.date, f.kind.clone()))
                    .collect::<Vec<_>>(),
                r.total,
                r.engine.clone(),
                r.more,
                r.held,
                r.held_paths.clone(),
                r.unsized_paths.clone(),
            )
        };
        assert_eq!(findings(&plain), findings(&reported), "{mode:?}");
    }
}

#[test]
fn a_stopped_scan_with_progress_is_cancelled_and_never_done() {
    let run = Run::default();
    run.stop.store(true, Ordering::Relaxed);
    let dir = Scratch::new("stopped-progress");
    for mode in [Mode::Junk, Mode::Empty, Mode::Temporary, Mode::Big { at_least: 1 }] {
        let (sender, receiver) = std::sync::mpsc::channel();
        let stopped = scan(
            &dir.root(),
            mode,
            &ScanOptions::default(),
            &run,
            false,
            &Reporter::new(sender),
        );
        assert!(matches!(stopped, Err(Error::Cancelled)), "{mode:?}: {stopped:?}");
        assert!(receiver.try_iter().all(|p| p.phase != Phase::Done), "{mode:?}");
    }
}

#[test]
fn held_checks_keep_their_order() {
    use std::os::windows::fs::OpenOptionsExt;
    let dir = Scratch::new("held-order");
    let names = ["~$a.docx", "~$b.docx", "~$c.docx", "~$d.docx", "~$e.docx", "~$f.docx"];
    let items: Vec<Found> = names
        .iter()
        .map(|name| {
            dir.put(name, 10);
            Found::new(
                dir.0.join(name).to_string_lossy().into_owned(),
                10,
                1,
                "Office owner files",
            )
        })
        .collect();
    // As Word holds the third: open, sharing reads and writes but not deleting.
    let third = items.get(2).unwrap();
    let open = fs::OpenOptions::new()
        .read(true)
        .share_mode(0x1 | 0x2)
        .open(&third.path)
        .unwrap();
    // Each answer in its item's place, whatever order the pool checks them in.
    assert_eq!(
        held_flags(&items, &Run::default(), &Reporter::none()),
        [false, false, true, false, false, false]
    );
    drop(open);
    assert_eq!(held_flags(&items, &Run::default(), &Reporter::none()), [false; 6]);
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
    let report = scan(
        &root,
        mode,
        &ScanOptions::default(),
        &Run::default(),
        std::env::var("GLINT_CLEAN_FD").is_err(),
        &Reporter::none(),
    )
    .unwrap();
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
