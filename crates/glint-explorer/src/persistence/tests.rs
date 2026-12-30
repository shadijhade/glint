#![expect(clippy::disallowed_methods, reason = "tests check their own paths as text")]
use super::error::{SaveError, SettingsFileError, WriteError};
use super::file::{STATE_FILE, scratch_name};
use super::saver::DEBOUNCE;
use super::*;
use glint_model::custom::CustomCommand;
use glint_model::grid::TileSize;
use glint_model::location::Location;
use glint_model::marks::{Label, MAX_LABELS};
use glint_model::rank::Visit;
use glint_model::shortcuts::Shortcuts;
use glint_model::sidebar::SidebarSection;
use glint_model::store::{
    Backdrop, CleanupSettings, FolderViewPatch, HistoryItem, PinKind, RemoteConnection, SavedSearch, Settings, Theme,
    ViewMode, parse_persisted,
};
use glint_model::style::{Corners, ThemeFile};
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::time::{Duration, Instant};

/// A fresh folder per test.
fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("glint-persist-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp folder");
    dir
}

/// Writes `state` to `path` as a copy that isn't portable does.
fn save_to(path: &Path, state: &AppState) {
    StateFile::from(path.to_path_buf()).save(state).expect("saves");
}

fn sample() -> AppState {
    let mut s = AppState::default();
    s.settings.theme = Theme::Dark;
    s.pinned = vec![Location::from_path("C:\\Work")];
    s.saved_searches = vec![SavedSearch {
        query: "*.rs".into(),
        folder: Location::from_path("C:\\Code"),
    }];
    s.remotes = vec![RemoteConnection {
        id: "nas".into(),
        name: "A".into(),
        endpoint: "\\\\nas\\photos".into(),
        ..Default::default()
    }];
    s.history = vec![HistoryItem {
        query: "a".into(),
        path: Location::from_path("C:\\"),
        timestamp: 100,
    }];
    s.visits.insert("C:\\Work".into(), Visit { count: 3, last: 50 });
    s
}

#[test]
fn state_survives_a_save_and_a_load() {
    let dir = temp_dir("roundtrip");
    let path = dir.join(STATE_FILE);
    let state = sample();
    save_to(&path, &state);
    let loaded = load_from(&path);
    assert_eq!(loaded.state, state);
    assert!(loaded.set_aside.is_none());
    // No temp file is left behind.
    assert_eq!(std::fs::read_dir(&dir).expect("lists").count(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A state as big as a heavy user's: years of folders opened and searches made.
fn heavy() -> AppState {
    let mut s = sample();
    for n in 0..4000i64 {
        s.visits.insert(
            format!(r"C:\Users\someone\Projects\folder-{n}\src"),
            Visit {
                count: n.cast_unsigned() + 1,
                last: 1_700_000_000_000 + n,
            },
        );
    }
    s.history = (0..200)
        .map(|n| HistoryItem {
            query: format!("search {n}"),
            path: Location::parse(&format!(r"C:\Users\someone\Documents\{n}")),
            timestamp: n,
        })
        .collect();
    s.pinned = (0..30).map(|n| Location::parse(&format!(r"D:\Pinned\{n}"))).collect();
    s
}

#[test]
fn a_heavy_state_loads_in_one_parse_and_what_is_not_a_saved_state_is_refused() {
    let state = heavy();
    let json = glint_model::store::persisted_json(&state).expect("encodes");
    assert_eq!(parse_persisted(&json), Some(state));
    assert_eq!(
        parse_persisted("{\"state\":{},\"version\":0}"),
        Some(AppState::default())
    );
    for text in [
        "",
        "[]",
        "{\"state\":{},\"version\":3}",
        "{\"state\":null,\"version\":0}",
        "{\"version\":0}",
    ] {
        assert_eq!(parse_persisted(text), None, "{text}");
    }
}

/// Run with `cargo test -p glint-explorer --release --lib loading_a_heavy_state -- --ignored --nocapture`.
#[test]
#[ignore = "a speed measurement, not a check"]
fn loading_a_heavy_state_costs_one_parse() {
    let json = glint_model::store::persisted_json(&heavy()).expect("encodes");
    let best = |work: &dyn Fn()| {
        (0..30)
            .map(|_| {
                let start = Instant::now();
                work();
                start.elapsed()
            })
            .min()
            .expect("runs")
    };
    let plain = best(&|| {
        std::hint::black_box(serde_json::from_str::<Value>(&json).expect("JSON"));
    });
    let state = best(&|| {
        std::hint::black_box(parse_persisted(&json).expect("a saved state"));
    });
    println!(
        "state.json of {} KB: read as plain JSON in {plain:?}, as the state in {state:?}",
        json.len() / 1024
    );
}

/// Run with `cargo test -p glint-explorer --release --lib a_rename_of_what -- --ignored --nocapture`.
#[test]
#[ignore = "a speed measurement, not a check"]
fn a_rename_of_what_is_not_in_a_heavy_state_costs_this_much() {
    let moves = Moves::from_iter([(r"C:\Work\Report.txt", r"C:\Work\Report 2.txt")]);
    let mut state = heavy();
    let costs = (0..30).map(|_| {
        let start = Instant::now();
        assert!(!state.follow(&moves));
        start.elapsed()
    });
    println!("{:?}", costs.min().expect("runs"));
}

#[test]
fn a_missing_file_gives_the_defaults_and_touches_nothing() {
    let dir = temp_dir("missing");
    let loaded = load_from(&dir.join(STATE_FILE));
    assert_eq!(loaded.state, AppState::default());
    assert!(loaded.set_aside.is_none());
    assert_eq!(std::fs::read_dir(&dir).expect("lists").count(), 0);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn missing_fields_get_their_defaults_and_the_rest_is_kept() {
    let dir = temp_dir("fields");
    let path = dir.join(STATE_FILE);
    std::fs::write(
        &path,
        r#"{"state":{"pinned":["D:\\x"],"settings":{"theme":"dark"}},"version":0}"#,
    )
    .expect("writes");
    let loaded = load_from(&path);
    assert_eq!(loaded.state.pinned, vec![Location::from_path("D:\\x")]);
    assert_eq!(loaded.state.settings.theme, Theme::Dark);
    assert!(loaded.set_aside.is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_corrupt_file_is_set_aside_with_its_text_and_never_deleted() {
    for (i, text) in ["{ not json", "", "[1,2]", r#"{"state":{},"version":7}"#]
        .iter()
        .enumerate()
    {
        let dir = temp_dir(&format!("corrupt{i}"));
        let path = dir.join(STATE_FILE);
        std::fs::write(&path, text).expect("writes");
        let loaded = load_from(&path);
        assert_eq!(loaded.state, AppState::default());
        let aside = loaded.set_aside.expect("set aside");
        assert!(!path.exists());
        assert_eq!(std::fs::read_to_string(&aside).expect("kept"), *text);
        let name = aside
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        assert!(
            name.starts_with("state.corrupt-") && aside.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("json")),
            "{name}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// A saved state with a key written twice by hand is still the person's state. It was read as the defaults, and the
/// first change wrote them over it.
#[test]
fn a_saved_state_with_a_key_written_twice_is_read_and_left_as_it_is() {
    let dir = temp_dir("twice");
    let path = dir.join(STATE_FILE);
    let text = r#"{"state":{"pinned":["D:\\Old"]},"version":0,"state":{"pinned":["D:\\Work"],"settings":{"theme":"dark"}},"version":0}"#;
    std::fs::write(&path, text).expect("writes");
    let loaded = load_from(&path);
    assert_eq!(loaded.state.pinned, vec![Location::from_path("D:\\Work")]);
    assert_eq!(loaded.state.settings.theme, Theme::Dark);
    assert!(loaded.set_aside.is_none() && !loaded.keep_file);
    assert_eq!(std::fs::read_to_string(&path).expect("reads"), text);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A file whose state isn't an object isn't a saved state: it is set aside like any other, never written over.
#[test]
fn a_file_whose_state_is_not_an_object_is_set_aside() {
    let dir = temp_dir("state-list");
    let path = dir.join(STATE_FILE);
    let text = r#"{"state":["D:\\Work"],"version":0}"#;
    std::fs::write(&path, text).expect("writes");
    let loaded = load_from(&path);
    let aside = loaded.set_aside.expect("set aside");
    assert_eq!(std::fs::read_to_string(&aside).expect("kept"), text);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A state file that isn't UTF-8 isn't a saved state. The main window sets it aside whole, and a window that only
/// reads takes the defaults and leaves it. It was read with replacement characters, and the next save wrote them over
/// what it held.
#[test]
fn a_state_file_that_is_not_utf8_is_set_aside_whole_and_never_read_with_replacements() {
    let dir = temp_dir("not-utf8");
    let path = dir.join(STATE_FILE);
    save_to(&path, &sample());
    // A byte that is never UTF-8, in the name of the pinned folder.
    let mut bytes = std::fs::read(&path).expect("reads");
    let at = bytes.windows(4).position(|w| w == b"Work").expect("the pinned folder");
    bytes[at] = 0xFF;
    std::fs::write(&path, &bytes).expect("writes");

    assert_eq!(read_saved(&path), None);
    let read_only = load_read_only(&path);
    assert_eq!(read_only.state, AppState::default());
    assert!(read_only.keep_file && read_only.set_aside.is_none());
    assert_eq!(std::fs::read(&path).expect("left where it is"), bytes);

    let loaded = load_from(&path);
    assert_eq!(loaded.state, AppState::default());
    assert!(!loaded.keep_file && !path.exists());
    let aside = loaded.set_aside.expect("set aside");
    assert_eq!(std::fs::read(&aside).expect("kept"), bytes);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_corrupt_file_whose_name_is_not_valid_unicode_is_set_aside_under_that_name() {
    let dir = temp_dir("corrupt-odd");
    let stem = OsString::from_wide(&[u16::from(b's'), 0xD800]);
    let mut name = stem.clone();
    name.push(".json");
    let path = dir.join(&name);
    std::fs::write(&path, "{ not json").expect("writes");
    let aside = load_from(&path).set_aside.expect("set aside");
    let mut start = stem;
    start.push(".corrupt-");
    assert!(
        aside
            .file_name()
            .is_some_and(|name| name.as_encoded_bytes().starts_with(start.as_encoded_bytes())),
        "{}",
        aside.display()
    );
    assert_eq!(std::fs::read_to_string(&aside).expect("kept"), "{ not json");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_file_whose_name_is_not_valid_unicode_is_written_through_a_scratch_file_of_that_name() {
    let dir = temp_dir("scratch-odd");
    let mut name = OsString::from_wide(&[u16::from(b's'), 0xDC00]);
    name.push(".json");
    let path = dir.join(&name);
    let mut scratch = name;
    scratch.push(format!(".{}.tmp", std::process::id()));
    assert_eq!(scratch_name(&path), scratch);
    write_atomic(&path, b"{}").expect("written");
    assert_eq!(std::fs::read(&path).expect("read back"), b"{}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_app_that_says_its_state_changed_is_asked_for_it_once_things_settle() {
    let dir = temp_dir("asked");
    let path = dir.join(STATE_FILE);
    let (saver, _asks, asked) = Saver::start_asking(path.clone());
    let started = Instant::now();
    // Three changes in a row: asked for the state once, after a quiet moment, and nothing is written meanwhile.
    for _ in 0..3 {
        saver.changed();
    }
    assert!(asked.recv_blocking().is_ok());
    assert!(
        started.elapsed() >= DEBOUNCE.saturating_sub(Duration::from_millis(50)),
        "{:?}",
        started.elapsed()
    );
    assert!(asked.try_recv().is_err(), "once for the three");
    assert!(!path.exists(), "nothing written before the state is handed over");
    let mut state = sample();
    saver.write(state.clone());
    let deadline = Instant::now() + Duration::from_secs(5);
    while !path.exists() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(load_from(&path).state, state, "what was handed over is written");
    // A change after that: asked again.
    saver.changed();
    assert!(asked.recv_blocking().is_ok());
    state.pinned.push(Location::from_path("G:\\"));
    saver.flush(state.clone());
    assert_eq!(load_from(&path).state, state);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_write_that_fails_is_said_once_and_again_after_one_that_worked() {
    let dir = temp_dir("failing");
    // A file where the state's folder should be: nothing can be written in it.
    let blocker = dir.join("folder");
    std::fs::write(&blocker, b"").expect("writes");
    let (saver, _asks, asked) = Saver::start_asking(blocker.join(STATE_FILE));
    saver.flush(sample());
    assert!(
        matches!(
            asked.try_recv(),
            Ok(Said::Failed(SaveError::Write(WriteError::MakeFolder { .. })))
        ),
        "with why"
    );
    saver.flush(sample());
    assert!(asked.try_recv().is_err(), "once while it lasts");
    // The way is clear: a write works, and a failure after it is news again.
    std::fs::remove_file(&blocker).expect("removes");
    saver.flush(sample());
    assert!(asked.try_recv().is_err() && blocker.join(STATE_FILE).exists());
    std::fs::remove_dir_all(&blocker).expect("removes");
    std::fs::write(&blocker, b"").expect("writes");
    saver.flush(sample());
    assert!(matches!(asked.try_recv(), Ok(Said::Failed(_))));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A saver whose thread can't start says so once, and what the app hands it is still written by the flush on quitting,
/// on the flushing thread.
#[test]
fn a_saver_whose_thread_cant_start_says_so_and_still_writes_on_quitting() {
    let dir = temp_dir("no-worker");
    let path = dir.join(STATE_FILE);
    let (asks, asked) = async_channel::bounded(1);
    let saver = Saver::start_on(path.clone(), asks.downgrade(), |_| {
        Err(std::io::Error::other("no threads left"))
    });
    assert!(
        matches!(asked.try_recv(), Ok(Said::Failed(SaveError::NoWorker(_)))),
        "said"
    );
    saver.changed();
    saver.write(sample());
    assert!(asked.try_recv().is_err(), "once");
    assert!(!path.exists(), "nothing is written as things change");
    let mut state = sample();
    state.pinned.push(Location::from_path("G:\\"));
    saver.flush(state.clone());
    assert_eq!(load_from(&path).state, state, "the flush writes it");
    drop(asks);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A saver whose thread can't start tells the app, which notes it in the crash log, and doesn't note it itself: it
/// was noted twice. With nobody to tell, the saver notes it.
#[test]
fn a_saver_whose_thread_cant_start_is_noted_once() {
    let dir = temp_dir("no-worker-noted");
    // The crash log of this test process: the first to set one up has it.
    glint_core::crash::install(&dir);
    let log = || std::fs::read_to_string(dir.join("panics.log")).unwrap_or_default();
    let told = format!("no threads left for {}", std::process::id());
    let (asks, asked) = async_channel::bounded(1);
    let _saver = Saver::start_on(dir.join(STATE_FILE), asks.downgrade(), |_| {
        Err(std::io::Error::other(told.clone()))
    });
    assert!(
        matches!(asked.try_recv(), Ok(Said::Failed(SaveError::NoWorker(_)))),
        "told"
    );
    assert!(!log().contains(&told), "the app notes it: {}", log());
    let unheard = format!("no threads and nobody to tell for {}", std::process::id());
    let gone = asks.downgrade();
    drop(asks);
    let _saver = Saver::start_on(dir.join(STATE_FILE), gone, |_| {
        Err(std::io::Error::other(unheard.clone()))
    });
    assert!(log().contains(&unheard), "{}", log());
    let _ = std::fs::remove_dir_all(&dir);
}

/// The failures handed to [`show`], each as whether it says the state's folder couldn't be made.
#[derive(Default)]
struct Shown(Vec<bool>);

impl Global for Shown {}

fn show(cx: &mut App, why: &SaveError) {
    let no_folder = matches!(why, SaveError::Write(WriteError::MakeFolder { .. }));
    cx.default_global::<Shown>().0.push(no_folder);
}

#[gpui_kit::test]
fn a_failed_save_is_shown_once_there_is_a_way_to_show_it(cx: &mut gpui_kit::TestAppContext) {
    let _guard = crate::testing::lock();
    let dir = temp_dir("failing-shown");
    // A file where the state's folder should be: nothing can be written in it.
    let blocker = dir.join("folder");
    std::fs::write(&blocker, b"").expect("writes");
    let path = blocker.join(STATE_FILE);
    cx.update(|cx| {
        crate::testing::init(cx);
        init_at(cx, &path);
        save_now(cx);
    });
    cx.run_until_parked();
    cx.update(|cx| assert!(!cx.has_global::<Shown>(), "nothing shows it yet"));
    cx.update(|cx| {
        // A new saver, because the first one says a run of failures only once.
        init_at(cx, &path);
        on_save_failed(cx, show);
        save_now(cx);
    });
    cx.run_until_parked();
    cx.update(|cx| assert_eq!(cx.try_global::<Shown>().map(|shown| shown.0.clone()), Some(vec![true])));
    let _ = std::fs::remove_dir_all(&dir);
}

/// GPUI waits at most 200 ms for what quitting hands it, and the end of a Windows session exits right after: the
/// last state is on disk before quitting hands anything over.
#[gpui_kit::test]
fn quitting_has_written_the_state_before_it_returns(cx: &mut gpui_kit::TestAppContext) {
    let _guard = crate::testing::lock();
    let dir = temp_dir("quit");
    let path = dir.join(STATE_FILE);
    cx.update(|cx| {
        crate::testing::init(cx);
        init_at(cx, &path);
        update_app(cx, |a| a.pinned.push(Location::from_path("C:\\Pinned")));
        // What quitting hands over is never waited for, as when the session ends.
        drop(save_on_quit(cx));
    });
    assert_eq!(load_from(&path).state.pinned, vec![Location::from_path("C:\\Pinned")]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A start removes the temp files that writes cut short left beside the state, and only those: a fresh one may be
/// another copy's write in progress.
#[gpui_kit::test]
fn a_start_removes_the_temp_files_that_cut_writes_left(cx: &mut gpui_kit::TestAppContext) {
    let _guard = crate::testing::lock();
    let dir = temp_dir("stray");
    let path = dir.join(STATE_FILE);
    let an_hour_ago = std::time::SystemTime::now() - Duration::from_secs(3600);
    let file = |name: &str, old: bool| {
        let at = dir.join(name);
        std::fs::write(&at, b"{").expect("writes");
        if old {
            let opened = std::fs::File::options().write(true).open(&at).expect("opens");
            opened.set_modified(an_hour_ago).expect("dates");
        }
        at
    };
    let stray = file("state.json.4242.tmp", true);
    let fresh = file("state.json.4343.tmp", false);
    let others = [
        file("state.json.tmp", true),
        file("state.json.42x.tmp", true),
        file("notes.json.4242.tmp", true),
    ];
    cx.update(|cx| {
        crate::testing::init(cx);
        init_at(cx, &path);
    });
    assert!(!stray.exists(), "an hour-old temp file is no one's");
    assert!(fresh.exists(), "a fresh one may be a write in progress");
    assert!(
        others.iter().all(|other| other.exists()),
        "not a temp file of the state's"
    );
    assert!(file::is_scratch_of(STATE_FILE.as_ref(), &scratch_name(&path)));
    let _ = std::fs::remove_dir_all(&dir);
}

#[gpui_kit::test]
fn a_file_that_cannot_be_read_is_left_alone_and_the_run_saves_nothing(cx: &mut gpui_kit::TestAppContext) {
    let _guard = crate::testing::lock();
    let dir = temp_dir("unreadable");
    let path = dir.join(STATE_FILE);
    // A folder where the file should be: reading it fails, and not because nothing is there.
    std::fs::create_dir_all(&path).expect("makes");
    cx.update(|cx| {
        crate::testing::init(cx);
        init_at(cx, &path);
        assert_eq!(unsaved(cx), [Unsaved::Unreadable]);
        assert!(corrupt_file_set_aside(cx).is_none());
        crate::state::update(cx, |s| s.show_hidden = true);
        save_now(cx);
    });
    assert!(path.is_dir(), "left as it was");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A portable copy whose folder another Glint has, or that can't be written: it shows what is saved there, and leaves
/// every file as it is.
#[gpui_kit::test]
fn a_run_that_the_folder_is_not_for_reads_the_state_and_writes_nothing(cx: &mut gpui_kit::TestAppContext) {
    let _guard = crate::testing::lock();
    for (test, why) in [
        ("folder-in-use", Unsaved::InUse),
        ("folder-read-only", Unsaved::ReadOnly),
    ] {
        let dir = temp_dir(test);
        let path = dir.join(STATE_FILE);
        save_to(&path, &sample());
        let before = std::fs::read(&path).expect("reads");
        cx.update(|cx| {
            crate::testing::init(cx);
            load(cx, &path, Some(why));
            assert_eq!(unsaved(cx), [why]);
            assert_eq!(app(cx).map(|app| app.pinned.clone()), Some(sample().pinned));
            crate::state::update(cx, |s| s.show_hidden = !s.show_hidden);
            save_now(cx);
        });
        assert_eq!(std::fs::read(&path).expect("reads"), before);
        // One that isn't a saved state isn't moved aside either.
        std::fs::write(&path, b"{ not json").expect("writes");
        cx.update(|cx| {
            load(cx, &path, Some(why));
            assert_eq!(unsaved(cx), [why, Unsaved::Unreadable], "both are to be told");
            assert!(corrupt_file_set_aside(cx).is_none());
        });
        let there = std::fs::read_dir(&dir).expect("lists").count();
        assert_eq!(there, 1, "nothing beside it");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// The folder that the person chose for the data is on a drive that is unplugged.
#[gpui_kit::test]
fn a_run_whose_folder_isnt_there_has_the_defaults_and_makes_nothing(cx: &mut gpui_kit::TestAppContext) {
    let _guard = crate::testing::lock();
    let dir = temp_dir("missing");
    let folder = dir.join("Glint data");
    let _chosen = glint_core::data_folder::testing::as_chosen(&folder, false);
    cx.update(|cx| {
        crate::testing::init(cx);
        init(cx);
        assert_eq!(unsaved(cx), [Unsaved::Missing]);
        assert_eq!(
            app(cx).map(|app| app.pinned.len()),
            Some(0),
            "there is a state to go on with"
        );
        crate::state::update(cx, |s| s.show_hidden = true);
        save_now(cx);
    });
    assert!(!folder.exists(), "an empty one would be taken for it the next time");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_portable_copys_first_start_leaves_the_quick_search_shortcut_to_the_pcs_own_glint() {
    let dir = temp_dir("first-start");
    let path = dir.join(STATE_FILE);
    let shortcut = |loaded: &file::Loaded| loaded.state.settings.quick_shortcut.clone();
    assert_eq!(shortcut(&load_from(&path)), Settings::default().quick_shortcut);
    let _pretended = glint_core::portable::testing::as_portable(&dir);
    let first = load_from(&path);
    assert_eq!(shortcut(&first), None);
    // It stays off once it is saved, rather than coming back as the default.
    save_to(&path, &first.state);
    assert_eq!(shortcut(&load_from(&path)), None);
    // A file that isn't a saved state is a first start again.
    std::fs::write(&path, b"{ not json").expect("writes");
    assert_eq!(shortcut(&load_read_only(&path)), None);
    assert_eq!(shortcut(&load_from(&path)), None);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A stick that has another letter on the next PC, and a folder that was moved: what is pinned in a portable copy's folder
/// is found where the folder is now.
#[gpui_kit::test]
fn what_is_in_a_portable_copys_folder_is_found_where_the_folder_is_next(cx: &mut gpui_kit::TestAppContext) {
    use glint_core::portable::testing::as_portable;
    let _guard = crate::testing::lock();
    let dir = temp_dir("travels");
    let (here, there) = (dir.join("here"), dir.join("there"));
    std::fs::create_dir_all(&here).expect("makes");
    let pinned = |folder: &Path| {
        vec![
            Location::from_path(folder.join("npp")),
            Location::from_path(r"\\nas\photos"),
        ]
    };
    let copy = as_portable(&here);
    cx.update(|cx| {
        crate::testing::init(cx);
        init_at(cx, &here.join(STATE_FILE));
        update_app(cx, |app| app.pinned = pinned(&here));
        save_now(cx);
    });
    assert_eq!(load_from(&here.join(STATE_FILE)).state.pinned, pinned(&here));
    std::fs::rename(&here, &there).expect("moves");
    let path = there.join(STATE_FILE);
    let copy = {
        drop(copy);
        // For an installed Glint that is given the file, the folder is where it was.
        assert_eq!(load_from(&path).state.pinned, pinned(&here));
        as_portable(&there)
    };
    assert_eq!(load_from(&path).state.pinned, pinned(&there));
    assert_eq!(read_saved(&path).map(|state| state.pinned), Some(pinned(&there)));
    drop(copy);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The settings go along with a portable copy, but not that it starts with Windows: each PC has what was chosen there.
#[gpui_kit::test]
fn a_portable_copy_starts_with_windows_where_that_was_turned_on(cx: &mut gpui_kit::TestAppContext) {
    use glint_core::portable::{choose, testing::as_portable};
    let _guard = crate::testing::lock();
    let dir = temp_dir("starts");
    let path = dir.join(STATE_FILE);
    let mut elsewhere = sample();
    elsewhere.settings.startup.start_with_windows = true;
    save_to(&path, &elsewhere);
    let starts = || {
        cx.update(|cx| {
            crate::testing::init(cx);
            init_at(cx, &path);
            let settings = crate::state::settings(cx);
            assert_eq!(settings.theme, Theme::Dark, "the rest is as it was saved");
            settings.startup.start_with_windows
        })
    };
    assert!(starts(), "an installed Glint has it in its settings");
    let _pretended = as_portable(&dir);
    assert!(!starts());
    choose(|choices| choices.start_with_windows = true).expect("writes");
    assert!(starts());
    let _ = std::fs::remove_dir_all(&dir);
}

/// An installed Glint's settings brought into a portable copy: what reaches past Glint's own window stays as it is, and
/// isn't counted as taken.
#[test]
fn a_portable_copy_takes_no_setting_from_a_file_that_reaches_past_its_window() {
    let mut installed = sample();
    installed.settings.theme = Theme::Light;
    installed.settings.quick_shortcut = Some("Ctrl+Shift+Space".into());
    installed.settings.file_dialogs.on = true;
    installed.settings.file_dialogs.left_to_windows = vec!["paint.exe".into()];
    installed.settings.startup.keep_in_tray = true;
    installed.settings.startup.start_with_windows = true;
    installed.settings.transfers.others_progress = true;
    let file = file_of(&export_settings(&installed, &[Part::Settings], 0).expect("exports"));
    let imported = |replace| {
        let mut state = AppState {
            settings: first_settings(),
            ..AppState::default()
        };
        let took = import_settings(&mut state, &file, &[Part::Settings], replace);
        assert_eq!(state.settings.theme, Theme::Light, "the rest comes");
        let settings = state.settings;
        assert_eq!(
            settings.file_dialogs.left_to_windows,
            ["paint.exe"],
            "a list turns nothing on"
        );
        let switches = (
            settings.quick_shortcut,
            settings.file_dialogs.on,
            settings.startup.keep_in_tray,
            settings.startup.start_with_windows,
            settings.transfers.others_progress,
        );
        (switches, took[0].count)
    };
    let all_on = (Some("Ctrl+Shift+Space".to_owned()), true, true, true, true);
    let (switches, count) = imported(true);
    assert_eq!(switches, all_on);
    assert_eq!(imported(false), (all_on, count));
    let _pretended = glint_core::portable::testing::as_portable(r"E:\Glint");
    let all_off = (None, false, false, false, false);
    for replace in [true, false] {
        // The option of the dialogs is taken, but for its switch.
        assert_eq!(imported(replace), (all_off.clone(), count - 4));
    }
}

fn labelled() -> AppState {
    let mut s = sample();
    s.settings.labels = vec![
        Label {
            name: "Important".into(),
            color: 0x00ef_4444,
            was: vec!["Red".into()],
        },
        Label {
            name: "Blue".into(),
            color: 0x003b_82f6,
            was: Vec::new(),
        },
    ];
    s.recent_tags = vec!["Work".into(), "blue".into()];
    s
}

fn file_of(text: &str) -> SettingsFile {
    SettingsFile::parse(text).expect("parses")
}

#[test]
fn the_labels_part_is_written_with_the_recent_tags_and_the_settings_part_has_no_labels() {
    let state = labelled();
    let text = export_settings(&state, &ALL_PARTS, 0).expect("exports");
    let value: Value = serde_json::from_str(&text).expect("json");
    assert_eq!(value["labels"]["labels"][0]["name"], "Important");
    assert_eq!(value["labels"]["labels"][0]["was"][0], "Red");
    assert!(value["labels"]["labels"][1].get("was").is_none());
    assert_eq!(value["labels"]["recentTags"], serde_json::json!(["Work", "blue"]));
    assert!(value["settings"].get("labels").is_none());
    let at = |k: &str| text.find(&format!("\n  \"{k}\"")).unwrap_or(0);
    assert!(at("folderViews") < at("labels"), "last");
    let without = export_settings(&state, &[Part::Settings, Part::Pinned], 0).expect("exports");
    let without: Value = serde_json::from_str(&without).expect("json");
    assert!(without.get("labels").is_none() && without["settings"].get("labels").is_none());
    assert_eq!(file_of(&text).count_of(Part::Labels), 2);
    assert_eq!(file_of(&without.to_string()).count_of(Part::Labels), 0);
}

#[test]
fn replacing_puts_the_files_labels_in_place_of_the_pcs() {
    let file = file_of(&export_settings(&labelled(), &[Part::Labels], 0).expect("exports"));
    let mut pc = sample();
    pc.settings.labels = vec![Label {
        name: "Mine".into(),
        color: 1,
        was: Vec::new(),
    }];
    let did = import_settings(&mut pc, &file, &[Part::Labels], true);
    assert_eq!(pc.settings.labels, labelled().settings.labels);
    assert_eq!(did, [took(Part::Labels, 2, 0)]);
}

#[test]
fn merging_adds_what_no_label_is_or_was_called_and_stops_at_the_most() {
    let file = file_of(
        r#"{"glint":"settings","version":1,"labels":{"labels":[
                {"name":"Red","color":1},{"name":"IMPORTANT","color":2},{"name":"Fresh","color":3}]}}"#,
    );
    let mut pc = labelled();
    import_settings(&mut pc, &file, &[Part::Labels], false);
    let names: Vec<&str> = pc.settings.labels.iter().map(|l| l.name.as_str()).collect();
    assert_eq!(
        names,
        ["Important", "Blue", "Fresh"],
        "Red was Important; the other is the same in other letters"
    );
    // Past the most, nothing more.
    let mut full = sample();
    full.settings.labels = (0..MAX_LABELS - 1)
        .map(|i| Label {
            name: format!("L{i}"),
            color: 0,
            was: Vec::new(),
        })
        .collect();
    import_settings(&mut full, &file, &[Part::Labels], false);
    assert_eq!(full.settings.labels.len(), MAX_LABELS);
    assert_eq!(full.settings.labels.last().map(|l| l.name.as_str()), Some("Red"));
}

#[test]
fn a_file_from_before_the_part_still_brings_its_labels_with_its_settings_part() {
    let file =
        file_of(r#"{"glint":"settings","version":1,"settings":{"theme":"light","labels":[{"name":"Old","color":5}]}}"#);
    assert_eq!(file.count_of(Part::Labels), 0);
    let mut pc = sample();
    import_settings(&mut pc, &file, &[Part::Settings], true);
    assert_eq!(
        pc.settings.labels.iter().map(|l| l.name.as_str()).collect::<Vec<_>>(),
        ["Old"]
    );
    assert_eq!(pc.settings.theme, Theme::Light);
    // A new file's Settings part leaves the PC's labels alone, replacing or not.
    let new = file_of(r#"{"glint":"settings","version":1,"settings":{"theme":"light"}}"#);
    let mut pc = labelled();
    import_settings(&mut pc, &new, &[Part::Settings], true);
    assert_eq!(pc.settings.labels, labelled().settings.labels);
}

/// An option whose value this Glint can't take, such as a theme it doesn't have, keeps what the PC has and is said to
/// be left out. It was reset to its default, and nothing was said.
#[test]
fn an_option_whose_value_doesnt_read_keeps_the_pcs_and_is_left_out() {
    let file =
        file_of(r#"{"glint":"settings","version":1,"settings":{"theme":"purple","showHidden":true,"tileSize":7}}"#);
    let mut pc = sample();
    pc.settings.tile_size = TileSize::Large;
    let did = import_settings(&mut pc, &file, &[Part::Settings], false);
    assert_eq!(pc.settings.theme, Theme::Dark, "the PC's theme stays");
    assert_eq!(pc.settings.tile_size, TileSize::Large);
    assert!(pc.settings.show_hidden, "what reads is taken");
    assert_eq!(did, [took(Part::Settings, 1, 2)]);
    assert_eq!(
        file.count_of(Part::Settings),
        3,
        "what is offered is what is taken or left out"
    );
    // Replacing, what doesn't read is the default, as what the file doesn't have is.
    let mut pc = sample();
    import_settings(&mut pc, &file, &[Part::Settings], true);
    assert_eq!(pc.settings.theme, Settings::default().theme);
    assert!(pc.settings.show_hidden);
}

/// The right-click menu's commands come with the settings. They are a list, so adding the file's to the PC's keeps
/// both.
#[test]
fn the_right_click_commands_of_a_file_join_the_pcs_or_replace_them() {
    let command = |id: &str, label: &str, program: &str| CustomCommand {
        id: id.into(),
        label: label.into(),
        program: program.into(),
        ..CustomCommand::default()
    };
    let with = |commands: &[CustomCommand]| {
        let mut state = sample();
        state.settings.custom_commands = commands.to_vec();
        state
    };
    let mine = [command("cmd-1", "Open here", "wt.exe")];
    let other_pcs = with(&[
        command("cmd-1", "Upload", "up.exe"),
        command("cmd-2", "open here", "cmd.exe"),
    ]);
    let file = file_of(&export_settings(&other_pcs, &[Part::Settings], 0).expect("exports"));

    let mut pc = with(&mine);
    import_settings(&mut pc, &file, &[Part::Settings], false);
    let joined = [mine[0].clone(), command("cmd-2", "Upload", "up.exe")];
    assert_eq!(pc.settings.custom_commands, joined);
    import_settings(&mut pc, &file, &[Part::Settings], false);
    assert_eq!(pc.settings.custom_commands, joined, "taken twice, added once");

    let mut pc = with(&mine);
    import_settings(&mut pc, &file, &[Part::Settings], true);
    assert_eq!(pc.settings.custom_commands, other_pcs.settings.custom_commands);

    // A file without any, as from an older Glint, or with a list that doesn't read, adds none.
    for text in [r#"{"theme":"light"}"#, r#"{"customCommands":"x"}"#] {
        let file = file_of(&format!(r#"{{"glint":"settings","version":1,"settings":{text}}}"#));
        let mut pc = with(&mine);
        import_settings(&mut pc, &file, &[Part::Settings], false);
        assert_eq!(pc.settings.custom_commands, mine, "{text}");
    }
}

/// The themes saved on a PC are a list too: adding a file's keeps those of the PC, which could be nowhere else.
#[test]
fn the_themes_of_a_file_join_the_pcs_or_replace_them() {
    let theme = |name: &str, author: &str| ThemeFile {
        name: name.into(),
        author: author.into(),
        ..ThemeFile::default()
    };
    let with = |themes: &[ThemeFile]| {
        let mut state = sample();
        state.settings.themes = themes.to_vec();
        state
    };
    let (mine, theirs) = (
        [theme("Harbor", "me"), theme("Dusk", "me")],
        [theme("harbor", "them"), theme("Pebble", "them")],
    );
    let file = file_of(&export_settings(&with(&theirs), &[Part::Settings], 0).expect("exports"));
    let mut pc = with(&mine);
    for _ in 0..2 {
        import_settings(&mut pc, &file, &[Part::Settings], false);
        let joined = [mine[0].clone(), mine[1].clone(), theirs[1].clone()];
        assert_eq!(pc.settings.themes, joined);
    }
    import_settings(&mut pc, &file, &[Part::Settings], true);
    assert_eq!(pc.settings.themes, theirs);
    // One without any leaves those here.
    let file = file_of(r#"{"glint":"settings","version":1,"settings":{"theme":"light"}}"#);
    let mut pc = with(&mine);
    import_settings(&mut pc, &file, &[Part::Settings], false);
    assert_eq!(pc.settings.themes, mine);
}

/// A file's keys go to the commands that it has some for. The others keep those that they have on the PC.
#[test]
fn the_shortcuts_of_a_file_join_the_pcs_or_replace_them() {
    let read = |json: &str| -> Shortcuts { serde_json::from_str(json).expect("shortcuts") };
    let with = |shortcuts: &str| {
        let mut state = sample();
        state.settings.shortcuts = read(shortcuts);
        state
    };
    let theirs = with(r#"{"Back":["Alt+Q"],"Find":["F9"]}"#);
    let file = file_of(&export_settings(&theirs, &[Part::Settings], 0).expect("exports"));
    let mine = r#"{"Back":["Alt+A"],"Up":["Alt+W"]}"#;

    let mut pc = with(mine);
    import_settings(&mut pc, &file, &[Part::Settings], false);
    let joined = read(r#"{"Back":["Alt+Q"],"Find":["F9"],"Up":["Alt+W"]}"#);
    assert_eq!(pc.settings.shortcuts, joined);
    import_settings(&mut pc, &file, &[Part::Settings], true);
    assert_eq!(pc.settings.shortcuts, theirs.settings.shortcuts);
    // One without any leaves those here.
    let file = file_of(r#"{"glint":"settings","version":1,"settings":{"theme":"light"}}"#);
    let mut pc = with(mine);
    import_settings(&mut pc, &file, &[Part::Settings], false);
    assert_eq!(pc.settings.shortcuts, read(mine));
}

/// Clean up's settings are settings like the rest: they go out with the Settings part and come in field by field.
#[test]
fn clean_up_settings_go_with_the_settings_part() {
    let mut state = sample();
    state.settings.cleanup = CleanupSettings {
        last_kind: Some("Big".into()),
        keep: vec![r"D:\Windows".into()],
        confirm_before_recycle: false,
        big_at_least: Some(1 << 30),
        prefetch: false,
    };
    let text = export_settings(&state, &[Part::Settings], 0).expect("exports");
    let value: Value = serde_json::from_str(&text).expect("json");
    assert_eq!(value["settings"]["cleanup"]["lastKind"], "Big", "{text}");
    assert_eq!(value["settings"]["cleanup"]["bigAtLeast"], 1u64 << 30);
    let mut target = AppState::default();
    import_settings(&mut target, &file_of(&text), &[Part::Settings], true);
    assert_eq!(target.settings.cleanup, state.settings.cleanup);

    // A field this Glint can't read keeps its default, and the rest of the section and of the PC's settings are taken.
    let damaged =
        file_of(r#"{"glint":"settings","version":1,"settings":{"cleanup":{"lastKind":"Empty","prefetch":"soon"}}}"#);
    let mut pc = sample();
    import_settings(&mut pc, &damaged, &[Part::Settings], false);
    assert_eq!(pc.settings.cleanup.last_kind.as_deref(), Some("Empty"));
    assert!(pc.settings.cleanup.prefetch, "its default");
    assert_eq!(pc.settings.theme, Theme::Dark, "the rest stays");
}

#[test]
fn damaged_labels_never_panic_and_what_is_kept_is_valid() {
    let long = "x".repeat(10_000);
    let many: Vec<Value> = (0..200)
        .map(|i| serde_json::json!({"name": format!("n{i}"), "color": i}))
        .collect();
    let texts = [
        format!(
            r#"{{"glint":"settings","version":1,"labels":{{"labels":[{{"color":1}},{{"name":""}},{{"name":"{long}"}},
                {{"name":"a\nb"}},{{"name":"Max","color":4294967295}},{{"name":"neg","color":-5}},7,{{"name":"Ok","was":[1,"",null,"old"]}}],
                "recentTags":[3,"","t"]}}}}"#
        ),
        r#"{"glint":"settings","version":1,"labels":"nope"}"#.to_string(),
        r#"{"glint":"settings","version":1,"labels":{"labels":"nope","recentTags":5}}"#.to_string(),
        serde_json::json!({"glint":"settings","version":1,"labels":{"labels":many}}).to_string(),
    ];
    for text in texts {
        let file = file_of(&text);
        let mut pc = AppState::default();
        import_settings(&mut pc, &file, &[Part::Labels, Part::Settings], true);
        assert!(pc.settings.labels.len() <= MAX_LABELS);
        for l in &pc.settings.labels {
            assert!(!l.name.is_empty() && l.name.chars().count() <= 64 && !l.name.contains('\n'));
            assert!(l.color <= 0xff_ffff);
        }
    }
    let file = file_of(&texts_first(&long));
    let mut pc = AppState::default();
    let did = import_settings(&mut pc, &file, &[Part::Labels], true);
    let kept: Vec<(&str, u32)> = pc.settings.labels.iter().map(|l| (l.name.as_str(), l.color)).collect();
    assert_eq!(kept, [("Max", 0xff_ffff), ("neg", 0), ("Ok", 0)]);
    assert_eq!(did, [took(Part::Labels, 3, 2)], "one has no name, one a name too long");
    assert_eq!(pc.settings.labels[2].was, ["old"]);
    let mut pc = AppState::default();
    import_settings(
        &mut pc,
        &file_of(r#"{"glint":"settings","version":1,"labels":{"labels":[{"name":""}]}}"#),
        &[Part::Labels],
        true,
    );
    assert_eq!(
        pc.settings.labels,
        AppState::default().settings.labels,
        "nothing valid leaves the PC's"
    );
}

fn texts_first(long: &str) -> String {
    format!(
        r#"{{"glint":"settings","version":1,"labels":{{"labels":[{{"color":1}},{{"name":"{long}"}},{{"name":"Max","color":4294967295}},
            {{"name":"neg","color":-5}},{{"name":"Ok","was":[1,"",null,"old"]}}]}}}}"#
    )
}

#[test]
fn the_recent_tags_come_in_at_the_front_one_of_each_in_any_case() {
    let file =
        file_of(r#"{"glint":"settings","version":1,"labels":{"labels":[],"recentTags":["New","BLUE","new","Old2"]}}"#);
    let mut pc = labelled();
    pc.recent_tags = vec!["Work".into(), "blue".into(), "Old".into()];
    import_settings(&mut pc, &file, &[Part::Labels], false);
    assert_eq!(pc.recent_tags, ["New", "BLUE", "Old2", "Work", "Old"]);
    pc.recent_tags = (0..30).map(|i| format!("t{i}")).collect();
    import_settings(&mut pc, &file, &[Part::Labels], false);
    assert_eq!(pc.recent_tags.len(), KEPT_RECENT_TAGS);
    assert_eq!(pc.recent_tags[0], "New");
}

#[test]
fn iso_dates_match_to_iso_string() {
    assert_eq!(iso_date(0), "1970-01-01T00:00:00.000Z");
    assert_eq!(iso_date(1_709_210_096_789), "2024-02-29T12:34:56.789Z");
    assert_eq!(iso_date(-1), "1969-12-31T23:59:59.999Z");
}

#[test]
fn the_export_has_settings_file_ts_shape() {
    let state = sample();
    let text = export_settings(&state, &ALL_PARTS, 0).expect("exports");
    let value: Value = serde_json::from_str(&text).expect("json");
    let mut keys: Vec<&str> = value.as_object().expect("object").keys().map(String::as_str).collect();
    keys.sort_unstable();
    let mut want = vec![
        "glint",
        "version",
        "exported",
        "app",
        "settings",
        "pinned",
        "savedSearches",
        "remotes",
        "history",
        "visits",
        "folderViews",
        "labels",
    ];
    want.sort_unstable();
    assert_eq!(keys, want);
    assert_eq!(value["glint"], "settings");
    assert_eq!(value["version"], 1);
    assert_eq!(value["exported"], "1970-01-01T00:00:00.000Z");
    assert_eq!(value["settings"]["theme"], "dark");
    assert_eq!(value["savedSearches"][0]["folder"], "C:\\Code");
    assert_eq!(value["visits"]["C:\\Work"]["count"], 3);
    // The header comes first, then parts in order, indented by two spaces like JSON.stringify(.., null, 2).
    assert!(text.starts_with("{\n  \"glint\": \"settings\",\n  \"version\": 1,\n  \"exported\""));
    let at = |k: &str| text.find(&format!("\n  \"{k}\"")).unwrap_or(usize::MAX);
    assert!(at("settings") < at("pinned") && at("pinned") < at("savedSearches") && at("remotes") < at("history"));
    // Only the chosen parts are written.
    let some = export_settings(&state, &[Part::Pinned], 0).expect("exports");
    let some: Value = serde_json::from_str(&some).expect("json");
    assert!(some.get("pinned").is_some() && some.get("settings").is_none() && some.get("remotes").is_none());
}

#[test]
fn a_settings_file_is_checked_before_it_is_taken() {
    let refused = |text| SettingsFile::parse(text).unwrap_err();
    assert_eq!(refused("nope"), SettingsFileError::NotJson);
    assert_eq!(refused("[]"), SettingsFileError::NotSettings);
    assert_eq!(
        refused(r#"{"glint":"other","version":1}"#),
        SettingsFileError::NotSettings
    );
    assert_eq!(refused(r#"{"glint":"settings","version":2}"#), SettingsFileError::Newer);
    assert_eq!(refused(r#"{"glint":"settings"}"#), SettingsFileError::Newer);
    // What the person reads.
    assert_eq!(
        SettingsFileError::NotJson.to_string(),
        "That isn't a Glint settings file (it isn't JSON)"
    );
    assert_eq!(
        SettingsFileError::NotSettings.to_string(),
        "That isn't a Glint settings file"
    );
    assert_eq!(
        SettingsFileError::Newer.to_string(),
        "It's from a newer Glint: update this one first"
    );
    assert!(SettingsFile::parse(r#"{"glint":"settings","version":1}"#).is_ok());
}

#[test]
fn export_then_import_gives_the_same_parts_and_counts() {
    let dir = temp_dir("export");
    let path = dir.join("glint-settings.json");
    let state = sample();
    write_settings_file(&path, &state, &ALL_PARTS).expect("writes");
    let file = read_settings_file(&path).expect("reads");
    assert_eq!(file.count_of(Part::Pinned), 1);
    assert_eq!(file.count_of(Part::Visits), 1);
    let options = serde_json::to_value(Settings::default()).map_or(0, |v| v.as_object().map_or(0, Map::len));
    assert!(options > 40);
    assert_eq!(
        file.count_of(Part::Settings),
        options - 1,
        "all but the labels, which are the Labels part's"
    );
    let mut target = AppState::default();
    let did = import_settings(&mut target, &file, &ALL_PARTS, true);
    assert_eq!(did.len(), 8);
    assert_eq!(target.settings, state.settings);
    assert_eq!(target.pinned, state.pinned);
    assert_eq!(target.saved_searches, state.saved_searches);
    assert_eq!(target.remotes, state.remotes);
    assert_eq!(target.history, state.history);
    assert_eq!(target.visits, state.visits);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn import_merges_chosen_parts_and_keeps_what_is_here() {
    let file = SettingsFile::parse(
        r#"{"glint":"settings","version":1,
                "settings":{"theme":"light","language":5,"nonsense":true,"showHidden":true},
                "pinned":["c:\\work","D:\\new",7],
                "savedSearches":[{"query":"*.rs","folder":"c:\\CODE"},{"query":"x","folder":"E:\\"},{"query":1}],
                "remotes":[{"id":"nas","name":"Other","kind":"smb","endpoint":"\\\\nas\\photos"},
                    {"id":"w","name":"W","kind":"smb","endpoint":"\\\\pc\\w"},{"id":"b","name":"B","kind":"s3"}],
                "history":[{"query":"a","path":"C:\\","timestamp":900},{"query":"b","path":"C:\\","timestamp":500}],
                "visits":{"C:\\Work":{"count":9,"last":10},"C:\\New":{"count":1,"last":2},"bad":{"count":"x"}},
                "folderViews":{"C:\\Pics":{"at":5,"view":"grid"},"C:\\NoAt":{"view":"grid"}}}"#,
    )
    .expect("parses");
    let mut state = sample();
    // Only the chosen parts change.
    let did = import_settings(&mut state, &file, &[Part::Pinned], false);
    assert_eq!(did, [took(Part::Pinned, 2, 1)], "a number is no place");
    assert_eq!(
        state.pinned,
        vec![Location::from_path("C:\\Work"), Location::from_path("D:\\new")]
    );
    assert_eq!(state.settings.theme, Theme::Dark);

    let all = [
        Part::Settings,
        Part::SavedSearches,
        Part::Remotes,
        Part::History,
        Part::Visits,
        Part::FolderViews,
    ];
    let did = import_settings(&mut state, &file, &all, false);
    // Settings: known and fitting options are taken; a wrong type and unknown ones are not.
    assert_eq!(state.settings.theme, Theme::Light);
    assert!(state.settings.show_hidden);
    assert_eq!(state.settings.language, None);
    assert_eq!(did[0], took(Part::Settings, 2, 1), "a number is no language");
    assert_eq!(
        state.saved_searches.len(),
        2,
        "the same search in other letters isn't added twice"
    );
    assert_eq!(did[1], took(Part::SavedSearches, 2, 1), "a search needs its words");
    assert_eq!(state.remotes.len(), 2, "an S3 bucket's connection isn't taken");
    assert_eq!(state.remotes[0].name, "A", "what's here is kept where both have it");
    let times: Vec<i64> = state.history.iter().map(|h| h.timestamp).collect();
    assert_eq!(
        times,
        vec![900, 500],
        "the same search (a in C) is kept once, at its newest"
    );
    assert_eq!(state.visits.get("C:\\Work"), Some(&Visit { count: 9, last: 50 }));
    assert_eq!(state.visits.get("C:\\New"), Some(&Visit { count: 1, last: 2 }));
    assert_eq!(state.visits.len(), 2);
    assert!(state.folder_views.contains_key("c:\\pics"));
    assert!(!state.folder_views.contains_key("c:\\noat"));
    assert_eq!(did[2], took(Part::Remotes, 2, 1), "Glint no longer has S3 connections");
    assert_eq!(did[3], took(Part::History, 2, 0));
    assert_eq!(did[4], took(Part::Visits, 2, 1), "a count is a number");
    assert_eq!(
        did.last(),
        Some(&took(Part::FolderViews, 1, 1)),
        "a view says when it was set"
    );

    // Replacing starts from nothing.
    let did = import_settings(&mut state, &file, &[Part::Pinned, Part::Settings], true);
    assert_eq!(
        state.pinned,
        vec![Location::from_path("c:\\work"), Location::from_path("D:\\new")]
    );
    assert_eq!(did, [took(Part::Settings, 2, 1), took(Part::Pinned, 2, 1)]);
}

#[test]
fn an_import_file_that_lists_an_item_twice_adds_it_once() {
    let file = SettingsFile::parse(
        r#"{"glint":"settings","version":1,
                "savedSearches":[{"query":"x","folder":"C:\\a"},{"query":"x","folder":"C:\\a"}],
                "remotes":[{"id":"nas","name":"NAS","kind":"smb","endpoint":"\\\\nas\\photos"},
                    {"id":"nas","name":"NAS again","kind":"smb","endpoint":"\\\\nas\\photos"}]}"#,
    )
    .expect("parses");
    let mut state = AppState::default();
    import_settings(&mut state, &file, &[Part::SavedSearches, Part::Remotes], false);
    assert_eq!(state.saved_searches.len(), 1, "one saved search, once");
    assert_eq!(state.remotes.len(), 1, "one connection, once");
}

/// What taking `part` took: `count` of its entries, and `left_out` others.
fn took(part: Part, count: usize, left_out: usize) -> Took {
    Took { part, count, left_out }
}

#[test]
fn pinned_places_names_go_with_them_to_another_pc() {
    let share = &Location::parse("\\\\192.168.1.6\\share");
    let mut here = AppState::default();
    here.toggle_pin(share);
    here.toggle_pin(&Location::parse("D:\\Work"));
    here.name_pin(share, "nShare");
    // Exported with the pins, and only with them; no names, no field.
    let text = export_settings(&here, &[Part::Pinned], 0).expect("exports");
    let file = SettingsFile::parse(&text).expect("parses");
    assert!(text.contains("pinNames") && text.contains("nShare"), "{text}");
    assert!(
        !export_settings(&here, &[Part::Settings], 0)
            .expect("exports")
            .contains("pinNames")
    );
    assert!(
        !export_settings(&AppState::default(), &[Part::Pinned], 0)
            .expect("exports")
            .contains("pinNames")
    );

    // Into a PC that has none of them: the share comes with its name.
    let mut there = AppState::default();
    import_settings(&mut there, &file, &[Part::Pinned], false);
    assert_eq!(there.pinned, here.pinned);
    assert_eq!(there.pin_name(share), Some("nShare"));
    // A PC that has the share pinned, in other letters, under a name of its own keeps its own.
    let other_case = &Location::parse("\\\\192.168.1.6\\SHARE");
    let mut named = AppState::default();
    named.toggle_pin(other_case);
    named.name_pin(other_case, "NAS");
    import_settings(&mut named, &file, &[Part::Pinned], false);
    assert_eq!(named.pin_name(other_case), Some("NAS"));
    assert_eq!(named.pinned.len(), 2, "the same share isn't pinned twice");
    // Replacing takes the file's names; a name for a path the file doesn't pin, or a blank one, is not taken.
    import_settings(&mut named, &file, &[Part::Pinned], true);
    assert_eq!(named.pin_name(share), Some("nShare"));
    assert_eq!(named.pin_names.len(), 1);
    let odd = SettingsFile::parse(
        r#"{"glint":"settings","version":1,"pinned":["D:\\a"],
                "pinNames":{"D:\\a":"   ","\\\\elsewhere\\x":"X","D:\\b":7}}"#,
    )
    .expect("parses");
    let mut fresh = AppState::default();
    import_settings(&mut fresh, &odd, &[Part::Pinned], false);
    assert_eq!(fresh.pinned, vec![Location::from_path("D:\\a")]);
    assert!(fresh.pin_names.is_empty());
}

#[test]
fn pinned_files_go_to_another_pc_with_the_pinned_folders() {
    let [work, paint, plan] = [r"D:\Work", r"D:\paint.exe", r"D:\plan.docx"].map(Location::parse);
    let mut here = AppState::default();
    here.pin(&paint, PinKind::File);
    here.name_pin(&paint, "Paint");
    let text = export_settings(&here, &[Part::Pinned], 0).expect("exports");
    let file = SettingsFile::parse(&text).expect("parses");
    assert_eq!(
        file.count_of(Part::Pinned),
        1,
        "a file with no folder has something to take"
    );

    let mut there = AppState::default();
    there.pin(&work, PinKind::Folder);
    there.pin(&plan, PinKind::File);
    let did = import_settings(&mut there, &file, &[Part::Pinned], false);
    assert_eq!(did, [took(Part::Pinned, 1, 0)]);
    assert_eq!(
        (&there.pinned, &there.pinned_files),
        (&vec![work], &vec![plan, paint.clone()])
    );
    assert_eq!(there.pin_name(&paint), Some("Paint"));
    import_settings(&mut there, &file, &[Part::Pinned], true);
    assert!(there.pinned.is_empty() && there.pinned_files == [paint]);
}

#[test]
fn a_pin_that_is_in_quick_access_is_there_on_another_pc_too() {
    let [work, plans] = [r"D:\Work", r"D:\Plans"].map(Location::parse);
    let mut here = AppState::default();
    for place in [&work, &plans] {
        here.toggle_pin(place);
        here.put_pin(place, SidebarSection::QuickAccess, None);
    }
    let text = export_settings(&here, &[Part::Pinned], 0).expect("exports");
    let file = SettingsFile::parse(&text).expect("parses");
    for (state, parts) in [(&here, Part::Settings), (&AppState::default(), Part::Pinned)] {
        let without = export_settings(state, &[parts], 0).expect("exports");
        assert!(!without.contains("quickPins"), "{without}");
    }

    // Into a PC that has one of them pinned already, in other letters: that one stays where it is there.
    let mut there = AppState::default();
    there.toggle_pin(&Location::parse(r"d:\work"));
    import_settings(&mut there, &file, &[Part::Pinned], false);
    assert_eq!(there.quick_pins, [r"D:\Plans".to_string()].into());
    // Replacing puts them as the file has them, and one that the file doesn't pin isn't taken.
    import_settings(&mut there, &file, &[Part::Pinned], true);
    assert_eq!(there.quick_pins, here.quick_pins);
    let odd = r#"{"glint":"settings","version":1,"pinned":["D:\\a"],"quickPins":["D:\\b",7]}"#;
    let odd = SettingsFile::parse(odd).expect("parses");
    import_settings(&mut there, &odd, &[Part::Pinned], true);
    assert!(there.quick_pins.is_empty());
}

#[test]
fn the_exported_file_never_holds_a_secret_field() {
    let text = export_settings(&sample(), &ALL_PARTS, 0)
        .expect("exports")
        .to_lowercase();
    for secret in ["password", "secret", "token", "passphrase"] {
        assert!(!text.contains(secret), "{secret}");
    }
}

/// What was agreed to with a plugin that starts programs, when these were its files.
fn agreed(files: &str) -> Agreed {
    Agreed {
        files: Some(files.to_owned()),
        ..Agreed::default()
    }
}

/// A file from somebody else would allow a plugin that this person was never asked about.
#[test]
fn a_settings_file_neither_holds_nor_brings_the_allowed_plugins() {
    let mut state = sample();
    state.allowed_plugins.insert("picture-tools".into(), agreed("a1"));
    let text = export_settings(&state, &ALL_PARTS, 0).expect("exports");
    assert!(!text.contains("picture-tools"), "{text}");
    let brings = r#"{"glint":"settings","version":1,"pinned":["D:\\a"],"allowedPlugins":{"other":{"files":"b2"}}}"#;
    let file = SettingsFile::parse(brings).expect("parses");
    for merge in [true, false] {
        import_settings(&mut state, &file, &ALL_PARTS, merge);
        assert_eq!(state.allowed_plugins.keys().collect::<Vec<_>>(), ["picture-tools"]);
    }
}

/// A path in `C:\` named `name` and an unpaired surrogate, which no valid Unicode text can hold.
fn not_unicode(name: &str) -> PathBuf {
    let mut units: Vec<u16> = format!("C:\\{name}").encode_utf16().collect();
    units.push(0xD800);
    PathBuf::from(OsString::from_wide(&units))
}

#[test]
fn paths_that_are_not_valid_unicode_go_through_export_and_import_whole() {
    let folder = Location::from_path(not_unicode("Work"));
    let mut state = AppState::default();
    state.toggle_pin(&folder);
    assert!(state.name_pin(&folder, "Work"));
    state.put_pin(&folder, SidebarSection::QuickAccess, None);
    state.toggle_saved_search(SavedSearch {
        query: "report".into(),
        folder: folder.clone(),
    });
    state.add_to_history("report", &folder, 100);
    state.record_visit(&folder, 100);
    let grid = FolderViewPatch {
        view: Some(ViewMode::Grid),
        ..FolderViewPatch::default()
    };
    state.set_folder_view(&folder, Some(grid), 100);
    state.settings.editor_path = not_unicode("Tools").join("edit.exe");
    state.settings.gallery_folders = vec![not_unicode("Pictures")];

    let dir = temp_dir("not-unicode");
    let path = dir.join("glint-settings.json");
    write_settings_file(&path, &state, &ALL_PARTS).expect("writes");
    let text = std::fs::read_to_string(&path).expect("reads");
    assert!(serde_json::from_str::<Value>(&text).is_ok(), "{text}");
    let file = read_settings_file(&path).expect("a settings file");
    let mut target = AppState::default();
    import_settings(&mut target, &file, &ALL_PARTS, true);
    assert_eq!(target.settings, state.settings);
    assert_eq!(
        (
            &target.pinned,
            &target.pin_names,
            &target.saved_searches,
            &target.history
        ),
        (&state.pinned, &state.pin_names, &state.saved_searches, &state.history)
    );
    assert_eq!(target.pin_section(&folder), SidebarSection::QuickAccess);
    assert_eq!(
        (&target.visits, &target.folder_views),
        (&state.visits, &state.folder_views)
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[gpui_kit::test]
fn live_settings_changes_reach_the_file_and_a_corrupt_file_is_kept(cx: &mut gpui_kit::TestAppContext) {
    let _guard = crate::testing::lock();
    let dir = temp_dir("app");
    let path = dir.join(STATE_FILE);
    std::fs::write(&path, "garbage").expect("writes");
    cx.update(|cx| {
        crate::testing::init(cx);
        init_at(cx, &path);
        assert!(corrupt_file_set_aside(cx).is_some());
        crate::state::update(cx, |s| s.show_hidden = true);
        update_app(cx, |a| a.pinned.push(Location::from_path("C:\\Pinned")));
        sync(cx);
        save_now(cx);
    });
    let saved = load_from(&path);
    assert!(saved.state.settings.show_hidden);
    assert_eq!(saved.state.pinned, vec![Location::from_path("C:\\Pinned")]);
    assert!(
        std::fs::read_dir(&dir)
            .expect("lists")
            .any(|e| e.is_ok_and(|e| e.file_name().to_string_lossy().starts_with("state.corrupt-")))
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Every file of a folder with its bytes, for "nothing was written".
fn contents(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let mut files: Vec<_> = std::fs::read_dir(dir)
        .expect("lists")
        .flatten()
        .map(|e| {
            (
                e.file_name().to_string_lossy().into_owned(),
                std::fs::read(e.path()).unwrap_or_default(),
            )
        })
        .collect();
    files.sort();
    files
}

/// A saved state with a session and a last folder, which a secondary window must not take.
fn with_session() -> AppState {
    let mut state = sample();
    state.last_folder = Some(Location::from_path("C:\\Last"));
    state.session = Some(Session {
        dual: false,
        active_pane: 0,
        mosaic: None,
        panes: vec![glint_model::store::SessionPane {
            paths: vec![Location::from_path("C:\\One"), Location::from_path("C:\\Two")],
            active: 1,
            views: None,
            tiles: None,
            sets: None,
        }],
        closed: Vec::new(),
    });
    state
}

/// Ends a secondary window's run: the watch on the file goes first, on this thread, so removing the folder
/// afterwards can't wake the window's task from the watching thread.
fn end_secondary_run(cx: &mut gpui_kit::TestAppContext, dir: &Path) {
    cx.update(|cx| {
        cx.remove_global::<Persistence>();
    });
    cx.run_until_parked();
    let _ = std::fs::remove_dir_all(dir);
}

#[gpui_kit::test]
fn a_secondary_window_reads_the_settings_and_never_writes_anything(cx: &mut gpui_kit::TestAppContext) {
    let _guard = crate::testing::lock();
    let _secondary = crate::platform::secondary::as_secondary(crate::platform::secondary::window_on("C:\\Work"));
    let dir = temp_dir("secondary-no-writes");
    let path = dir.join(STATE_FILE);
    save_to(&path, &with_session());
    let before = contents(&dir);
    cx.update(|cx| {
        crate::testing::init(cx);
        init_at(cx, &path);
        // The settings were read…
        assert_eq!(crate::state::settings(cx).theme, Theme::Dark);
        assert_eq!(
            app(cx).map(|a| a.pinned.clone()),
            Some(vec![Location::parse("C:\\Work")])
        );
        // …but last time's tabs and folder are the main window's.
        assert!(app(cx).is_some_and(|a| a.session.is_none() && a.last_folder.is_none()));
        // Everything that would write: a setting, the saved state, a flush and the quit's save.
        crate::state::update(cx, |s| s.show_hidden = true);
        update_app(cx, |a| a.pinned.push(Location::from_path("C:\\Pinned")));
        sync(cx);
        save_now(cx);
    });
    // Only a saver writes, later and on its own thread, and a secondary window starts none.
    let saver = cx.update(|cx| cx.global::<Persistence>().saver.is_some());
    assert!(!saver, "a secondary window has no saver");
    assert_eq!(contents(&dir), before, "not the file, and not a temp file beside it");
    end_secondary_run(cx, &dir);
}

#[gpui_kit::test]
fn a_secondary_window_leaves_a_file_that_is_not_a_saved_state_where_it_is(cx: &mut gpui_kit::TestAppContext) {
    let _guard = crate::testing::lock();
    let _secondary = crate::platform::secondary::as_secondary(crate::platform::secondary::window_on("C:\\Work"));
    let dir = temp_dir("secondary-garbage");
    let path = dir.join(STATE_FILE);
    std::fs::write(&path, "garbage").expect("writes");
    cx.update(|cx| {
        crate::testing::init(cx);
        init_at(cx, &path);
        assert!(corrupt_file_set_aside(cx).is_none());
        crate::state::update(cx, |s| s.show_hidden = true);
        save_now(cx);
    });
    assert_eq!(contents(&dir), vec![(STATE_FILE.to_string(), b"garbage".to_vec())]);
    end_secondary_run(cx, &dir);
}

#[test]
fn reading_without_writing_gives_the_same_state_as_loading() {
    let dir = temp_dir("read-only");
    let path = dir.join(STATE_FILE);
    save_to(&path, &sample());
    assert_eq!(load_read_only(&path).state, load_from(&path).state);
    // A missing file is the defaults, and nothing is made.
    let missing = dir.join("nothing.json");
    let loaded = load_read_only(&missing);
    assert_eq!(loaded.state, AppState::default());
    assert!(!loaded.keep_file && !missing.exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[gpui_kit::test]
fn a_secondary_window_takes_the_main_windows_new_state(cx: &mut gpui_kit::TestAppContext) {
    let _guard = crate::testing::lock();
    let _secondary = crate::platform::secondary::as_secondary(crate::platform::secondary::window_on("C:\\Work"));
    let dir = temp_dir("secondary-reload");
    let path = dir.join(STATE_FILE);
    save_to(&path, &with_session());
    // What a changed state in the main window looks like: a light theme, another pinned folder.
    let mut newer = sample();
    newer.settings.theme = Theme::Light;
    newer.pinned.push(Location::from_path("C:\\Newly"));
    newer.session = None;
    let heard = std::rc::Rc::new(std::cell::Cell::new(0));
    cx.update(|cx| {
        crate::testing::init(cx);
        init_at(cx, &path);
        assert_eq!(crate::state::settings(cx).theme, Theme::Dark);
    });
    // Listening starts in an update of its own, after the start-up's pending notices.
    cx.update(|cx| {
        let seen = heard.clone();
        cx.observe_global::<Persistence>(move |_| seen.set(seen.get() + 1))
            .detach();
    });
    cx.update(|cx| {
        apply_reloaded(cx, newer.clone());
        assert_eq!(crate::state::settings(cx).theme, Theme::Light, "the theme follows");
        assert!(!crate::theme::tokens(cx).dark, "and is drawn");
        assert_eq!(
            app(cx).map(|a| a.pinned.clone()),
            Some(vec![Location::parse("C:\\Work"), Location::parse("C:\\Newly")])
        );
        assert!(app(cx).is_some_and(|a| a.session.is_none() && a.last_folder.is_none()));
    });
    assert!(heard.get() > 0, "observers of the saved state hear it");
    end_secondary_run(cx, &dir);
}

/// A secondary window doesn't change what the main window keeps: a pin, a saved search, the recent tags and a notice
/// shown once are refused there, so the main window's next save drops nothing. Each was taken, shown in the window,
/// and dropped by that save.
#[gpui_kit::test]
fn a_secondary_window_refuses_changes_to_what_the_main_window_keeps(cx: &mut gpui_kit::TestAppContext) {
    let _guard = crate::testing::lock();
    let _secondary = crate::platform::secondary::as_secondary(crate::platform::secondary::window_on("C:\\Work"));
    let dir = temp_dir("secondary-refuses");
    let path = dir.join(STATE_FILE);
    save_to(&path, &with_session());
    let started = cx.update(|cx| {
        crate::testing::init(cx);
        init_at(cx, &path);
        app(cx).cloned().expect("a saved state")
    });
    cx.update(|cx| {
        update_app(cx, |a| a.pinned.push(Location::from_path("C:\\Pinned")));
        update_app(cx, |a| a.saved_searches.clear());
        set_recent_tags(cx, vec!["work".into()]);
        assert_eq!(app(cx), Some(&started), "nothing is taken");
        assert!(
            !first_notice(cx, "offer-instant-search", "1"),
            "the main window shows it, once"
        );
        assert_eq!(app(cx), Some(&started));
        // The window hears why, and what it sets for itself is taken.
        assert_eq!(
            try_update_app(cx, |a| a.remotes.clear()),
            Err(NotChanged::SecondaryWindow)
        );
        assert_eq!(try_update_app(cx, |a| a.options.ocr = true), Ok(()));
        assert!(app(cx).is_some_and(|a| a.options.ocr && a.pinned == started.pinned));
        // What was allowed here isn't asked about again as long as the window is open.
        let allowed = BTreeMap::from([("picture-tools".to_string(), agreed("a1"))]);
        assert_eq!(try_update_app(cx, |a| a.allowed_plugins.clone_from(&allowed)), Ok(()));
        assert!(app(cx).is_some_and(|a| a.allowed_plugins == allowed));
    });
    end_secondary_run(cx, &dir);
}

#[gpui_kit::test]
fn without_a_saved_state_a_change_is_refused_and_a_notice_still_shows(cx: &mut gpui_kit::TestAppContext) {
    let _guard = crate::testing::lock();
    cx.update(|cx| {
        crate::testing::init(cx);
        assert!(app(cx).is_none());
        assert_eq!(
            try_update_app(cx, |a| a.pinned.push(Location::from_path("C:\\Pinned"))),
            Err(NotChanged::NoSavedState)
        );
        assert!(first_notice(cx, "offer-instant-search", "1"));
    });
}

/// What a secondary window sets for itself, a quick setting and the search switches, stays when the main window
/// saves something else, and follows the main window once it changes the same one. Both flipped back to the main
/// window's at its next save.
#[gpui_kit::test]
fn a_secondary_windows_own_changes_stay_until_the_main_window_makes_the_same_one(cx: &mut gpui_kit::TestAppContext) {
    let _guard = crate::testing::lock();
    let _secondary = crate::platform::secondary::as_secondary(crate::platform::secondary::window_on("C:\\Work"));
    let dir = temp_dir("secondary-own");
    let path = dir.join(STATE_FILE);
    save_to(&path, &sample());
    cx.update(|cx| {
        crate::testing::init(cx);
        init_at(cx, &path);
        crate::state::update(cx, |s| {
            s.show_hidden = true;
            s.tile_size = TileSize::Large;
        });
        update_app(cx, |a| {
            a.options.matching.case_sensitive = true;
            a.allowed_plugins.insert("mine".into(), agreed("a1"));
        });
    });
    // The main window saves a light theme, another pin and another plugin.
    let mut newer = sample();
    newer.settings.theme = Theme::Light;
    newer.pinned.push(Location::from_path("C:\\Newly"));
    newer.allowed_plugins.insert("theirs".into(), agreed("b1"));
    cx.update(|cx| {
        apply_reloaded(cx, newer.clone());
        let live = crate::state::settings(cx);
        assert_eq!(live.theme, Theme::Light, "the theme follows");
        assert!(
            live.show_hidden && live.tile_size == TileSize::Large,
            "the window's own stay"
        );
        let saved = app(cx).expect("a saved state");
        assert!(saved.options.matching.case_sensitive);
        assert_eq!(saved.pinned, newer.pinned);
        assert_eq!(saved.allowed_plugins.keys().collect::<Vec<_>>(), ["mine", "theirs"]);
        assert!(saved.settings.show_hidden, "and are what the window keeps");
    });
    // Then it changes the tiles too.
    newer.settings.tile_size = TileSize::Small;
    cx.update(|cx| {
        apply_reloaded(cx, newer.clone());
        let live = crate::state::settings(cx);
        assert_eq!(live.tile_size, TileSize::Small, "the main window's newer change wins");
        assert!(live.show_hidden);
    });
    end_secondary_run(cx, &dir);
}

#[test]
fn a_plugin_is_allowed_as_the_window_that_was_asked_last_has_it() {
    let plugins = |of: &[(&str, &str)]| -> BTreeMap<String, Agreed> {
        of.iter()
            .map(|(plugin, files)| ((*plugin).to_owned(), agreed(files)))
            .collect()
    };
    let base = plugins(&[("both", "1"), ("mine", "1"), ("neither", "1"), ("theirs", "1")]);
    let mine = plugins(&[
        ("both", "2"),
        ("mine", "2"),
        ("mine new", "1"),
        ("neither", "1"),
        ("theirs", "1"),
    ]);
    let theirs = plugins(&[("both", "3"), ("mine", "1"), ("theirs", "2"), ("theirs new", "1")]);
    let followed = followed_plugins(&base, mine, theirs);
    let kept = [
        ("both", "3"),
        ("mine", "2"),
        ("mine new", "1"),
        ("theirs", "2"),
        ("theirs new", "1"),
    ];
    assert_eq!(
        followed,
        plugins(&kept),
        "one that the main window no longer has is gone"
    );
}

/// The main window's new visits and folder views reach a secondary window's explorer, which keeps its own tabs, and
/// its new recent tags reach the tags' hub. Both kept their old copies, and the explorer wrote its copy back over the
/// main window's the next time a folder was opened in the window.
#[gpui_kit::test]
fn a_secondary_window_hands_the_main_windows_visits_views_and_tags_to_their_keepers(cx: &mut gpui_kit::TestAppContext) {
    use crate::explorer::{Memory, tags};
    use glint_model::store::FolderView;
    let _guard = crate::testing::lock();
    let _secondary = crate::platform::secondary::as_secondary(crate::platform::secondary::window_on("C:\\Work"));
    let dir = temp_dir("secondary-keepers");
    let path = dir.join(STATE_FILE);
    save_to(&path, &with_session());
    let disk = crate::explorer::fake::FakeDisk::new();
    cx.update(|cx| {
        crate::testing::init(cx);
        init_at(cx, &path);
        crate::explorer::init_with(cx, disk.source());
        tags::init_with(cx, std::sync::Arc::new(tags::CoreBackend));
        // The window's own tabs, which aren't the main window's.
        let mut mine = app(cx).cloned().expect("a saved state");
        mine.last_folder = Some(Location::from_path("C:\\Work"));
        mine.session = with_session().session;
        crate::explorer::explorer(cx).update(cx, |e, cx| e.set_memory(Memory::from_app_state(mine), cx));
    });
    // The main window visits another folder, shows one as a grid, and tags something.
    let mut newer = with_session();
    newer.visits.insert("C:\\Newly".into(), Visit { count: 1, last: 60 });
    newer.folder_views.insert(
        "C:\\Work".into(),
        FolderView {
            view: Some(ViewMode::Grid),
            at: 70,
            ..FolderView::default()
        },
    );
    newer.recent_tags = vec!["urgent".into()];
    newer.last_folder = Some(Location::from_path("C:\\Elsewhere"));
    cx.update(|cx| {
        apply_reloaded(cx, newer.clone());
        let kept = crate::explorer::explorer(cx).read(cx).memory().app().clone();
        assert_eq!(kept.visits, newer.visits);
        assert_eq!(kept.folder_views, newer.folder_views);
        assert_eq!(
            kept.last_folder,
            Some(Location::from_path("C:\\Work")),
            "its tabs are its own"
        );
        assert_eq!(kept.session, with_session().session);
        assert_eq!(tags::hub(cx).read(cx).recent(), ["urgent"]);
    });
    end_secondary_run(cx, &dir);
}

#[gpui_kit::test]
fn settings_reload_when_the_file_changes(cx: &mut gpui_kit::TestAppContext) {
    let _guard = crate::testing::lock();
    let _secondary = crate::platform::secondary::as_secondary(crate::platform::secondary::window_on("C:\\Work"));
    let dir = temp_dir("secondary-watch");
    let path = dir.join(STATE_FILE);
    let mut first = sample();
    first.settings.theme = Theme::Dark;
    save_to(&path, &first);
    cx.executor().allow_parking();
    cx.update(|cx| {
        crate::testing::init(cx);
        init_at(cx, &path);
        assert_eq!(crate::state::settings(cx).theme, Theme::Dark);
    });
    // The main window saves a new theme (the same atomic replace it always uses).
    let mut second = sample();
    second.settings.theme = Theme::Light;
    save_to(&path, &second);
    let mut followed = false;
    for _ in 0..600 {
        cx.run_until_parked();
        if cx.update(|cx| crate::state::settings(cx).theme) == Theme::Light {
            followed = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(followed, "the window followed the file to the light theme");
    end_secondary_run(cx, &dir);
}

/// Starts the app on `path`, runs `f`, saves, and ends it (a run of Glint).
fn a_run(cx: &mut gpui_kit::TestAppContext, path: &Path, f: impl FnOnce(&mut App)) {
    cx.update(|cx| {
        crate::testing::init(cx);
        init_at(cx, path);
        f(cx);
        save_now(cx);
    });
}

#[gpui_kit::test]
fn each_notice_shows_once_ever_or_once_per_version_across_restarts(cx: &mut gpui_kit::TestAppContext) {
    let _guard = crate::testing::lock();
    let dir = temp_dir("notices");
    let path = dir.join(STATE_FILE);
    a_run(cx, &path, |cx| {
        assert!(first_notice(cx, "offer-instant-search", "1"));
        assert!(!first_notice(cx, "offer-instant-search", "1"), "not twice in a run");
        assert!(first_notice(cx, "service-update-notice", "0.9.5"));
    });
    // The next start: the offer never again; the service notice again only for a newer app.
    a_run(cx, &path, |cx| {
        assert!(!first_notice(cx, "offer-instant-search", "1"));
        assert!(!first_notice(cx, "service-update-notice", "0.9.5"));
        assert!(first_notice(cx, "service-update-notice", "0.9.6"));
    });
    a_run(cx, &path, |cx| {
        assert!(!first_notice(cx, "service-update-notice", "0.9.6"));
    });
    let _ = std::fs::remove_dir_all(&dir);
}

#[gpui_kit::test]
fn recent_tags_are_saved_and_loaded(cx: &mut gpui_kit::TestAppContext) {
    let _guard = crate::testing::lock();
    let dir = temp_dir("recent-tags");
    let path = dir.join(STATE_FILE);
    a_run(cx, &path, |cx| {
        assert_eq!(recent_tags(cx), Vec::<String>::new());
        set_recent_tags(cx, vec!["Work".into(), "Blue".into()]);
    });
    a_run(cx, &path, |cx| {
        assert_eq!(recent_tags(cx), ["Work", "Blue"]);
    });
    let _ = std::fs::remove_dir_all(&dir);
}

#[gpui_kit::test]
fn what_is_remembered_of_the_themes_is_saved_and_loaded(cx: &mut gpui_kit::TestAppContext) {
    let _guard = crate::testing::lock();
    let dir = temp_dir("theme-memory");
    let path = dir.join(STATE_FILE);
    a_run(cx, &path, |cx| {
        assert_eq!(theme_memory(cx), ThemeMemory::default());
        change_theme_memory(cx, |memory| memory.toggle_favorite("metro.json"));
    });
    a_run(cx, &path, |cx| assert!(theme_memory(cx).is_favorite("metro.json")));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Should Glint end while a theme is tried on, it starts with the look from before: with every part of it, and with
/// what else was changed meanwhile.
#[gpui_kit::test]
fn a_look_that_is_only_tried_on_is_never_saved(cx: &mut gpui_kit::TestAppContext) {
    let _guard = crate::testing::lock();
    let dir = temp_dir("held-look");
    let path = dir.join(STATE_FILE);
    let mut before = sample();
    before.settings.font = "Georgia".into();
    before.settings.list.stripes = true;
    before.settings.style.corners = Corners::Full;
    let tried = ThemeFile {
        mode: Some(Theme::Light),
        backdrop: Some(Backdrop::Solid),
        ..ThemeFile::default()
    };
    save_to(&path, &before);
    a_run(cx, &path, |cx| {
        assert_eq!(held_look(cx), None);
        let look = ThemeFile::of(crate::state::settings(cx), "");
        hold_look(cx, Some(look));
        crate::state::update(cx, |s| tried.put_on(s));
        crate::state::update(cx, |s| s.show_hidden = true);
        sync(cx);
        assert!(tried.is_on(crate::state::settings(cx)));
    });
    before.settings.show_hidden = true;
    assert_eq!(load_from(&path).state, before);
    // One that is kept is saved from then on.
    a_run(cx, &path, |cx| {
        let look = ThemeFile::of(crate::state::settings(cx), "");
        hold_look(cx, Some(look));
        crate::state::update(cx, |s| tried.put_on(s));
        hold_look(cx, None);
    });
    assert!(tried.is_on(&load_from(&path).state.settings));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A state file as this release writes it, with the settings trimmed to one option so the rest take their defaults.
const TODAY: &str = include_str!("today.json");

#[test]
fn a_state_file_written_by_this_release_still_loads() {
    let dir = temp_dir("today");
    let path = dir.join(STATE_FILE);
    std::fs::write(&path, TODAY).expect("writes");
    let loaded = load_from(&path);
    assert!(loaded.set_aside.is_none() && !loaded.keep_file);
    assert_eq!(loaded.state, with_session());
    // And what is saved now is the same shape.
    let saved = dir.join("again.json");
    save_to(&saved, &loaded.state);
    let again: Value = serde_json::from_slice(&std::fs::read(&saved).expect("reads")).expect("json");
    let today: Value = serde_json::from_str(TODAY).expect("json");
    for key in [
        "history",
        "pinned",
        "savedSearches",
        "remotes",
        "lastFolder",
        "session",
        "visits",
        "folderViews",
    ] {
        assert_eq!(again["state"][key], today["state"][key], "{key}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}
