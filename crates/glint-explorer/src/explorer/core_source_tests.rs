//! The real [`Source`] on the real disk, through glint-core: names that hold an unpaired surrogate are listed with
//! every unit, and renamed, copied, moved and deleted by their exact paths, and a folder's date holds up nothing else.

use super::inside::InsideRequest;
use super::*;
use crate::testing;
use glint_core::host::async_runtime;
use glint_core::shell::Mover;
use glint_model::location::Location;
use gpui_kit::TestAppContext;
use std::cell::RefCell;
use std::ffi::{OsStr, OsString};
use std::os::windows::ffi::OsStringExt as _;
use std::path::Path;
use std::rc::Rc;
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

/// `before`, the UTF-16 unit `unit`, then `after`, as one name. With a lone surrogate for `unit` no `String` can
/// hold it.
fn name_with(before: &str, unit: u16, after: &str) -> OsString {
    let units: Vec<u16> = before
        .encode_utf16()
        .chain([unit])
        .chain(after.encode_utf16())
        .collect();
    OsString::from_wide(&units)
}

/// What a call on the disk comes to. Core answers on its own threads, so the test waits in real time.
fn answer<T: 'static>(cx: &mut TestAppContext, call: Fut<T>) -> T {
    let slot = Rc::new(RefCell::new(None));
    let filled = slot.clone();
    cx.foreground_executor()
        .spawn(async move { *filled.borrow_mut() = Some(call.await) })
        .detach();
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        cx.run_until_parked();
        if let Some(value) = slot.borrow_mut().take() {
            return value;
        }
        assert!(Instant::now() < deadline, "the disk never answered");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// The names of the items a file operation says it made.
fn made_names(performed: &Performed) -> Vec<Option<&OsStr>> {
    performed
        .items
        .iter()
        .map(|item| item.to.as_deref().and_then(Path::file_name))
        .collect()
}

#[gpui_kit::test]
fn names_with_an_unpaired_surrogate_are_listed_and_changed_by_their_exact_paths(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let root = std::env::temp_dir().join(format!("glint-surrogate-ops-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let (copies, moved) = (root.join("copies"), root.join("moved"));
    std::fs::create_dir_all(&copies).expect("a temporary folder");
    std::fs::create_dir_all(&moved).expect("a temporary folder");
    let file = name_with("a", 0xD800, "b.txt");
    let folder = name_with("dir", 0xDC00, "x");
    std::fs::write(root.join(&file), "kept").expect("a file");
    std::fs::create_dir(root.join(&folder)).expect("a folder");

    cx.update(testing::init);
    cx.executor().allow_parking();
    let app = cx.update(|cx| cx.global::<Core>().app.clone());
    // Windows' file engine takes a window to own its dialogs. A test has none, and no owner is allowed.
    app.register_window(glint_core::host::Window::new(
        app.clone(),
        crate::core_bridge::MAIN,
        0,
        || 1.0,
    ));
    let source = CoreSource::new(app.clone());

    // glint-core lists a folder by its path as text, and the temporary folder's path is valid Unicode.
    let listed = answer(cx, source.list(&Location::from_path(&root))).expect("the folder lists");
    let paths: Vec<&Path> = listed.entries.iter().map(|entry| entry.path.as_path()).collect();
    assert!(
        paths.contains(&root.join(&file).as_path()),
        "the file keeps every unit: {paths:?}"
    );
    assert!(
        paths.contains(&root.join(&folder).as_path()),
        "the folder keeps every unit: {paths:?}"
    );

    let new_file = name_with("c", 0xD800, "d.txt");
    let new_folder = name_with("dir", 0xDC00, "y");
    for (from, to) in [(&file, &new_file), (&folder, &new_folder)] {
        let rename = FileOp::Rename {
            path: root.join(from),
            name: to.clone(),
        };
        let done = answer(cx, source.file_op(rename, Mover::default())).expect("renamed");
        assert!(done.completed);
        assert_eq!(made_names(&done), [Some(to.as_os_str())]);
    }
    assert!(!root.join(&file).exists() && root.join(&new_file).is_file());
    assert!(!root.join(&folder).exists() && root.join(&new_folder).is_dir());

    let both = vec![root.join(&new_file), root.join(&new_folder)];
    let copy = FileOp::Copy {
        sources: both.clone(),
        dest: copies.clone(),
    };
    let done = answer(cx, source.file_op(copy, Mover::default())).expect("copied");
    assert!(done.completed);
    assert_eq!(
        std::fs::read_to_string(copies.join(&new_file)).ok().as_deref(),
        Some("kept")
    );
    assert!(copies.join(&new_folder).is_dir());
    assert!(
        both.iter().all(|path| path.exists()),
        "a copy leaves the items where they are"
    );

    let sources = vec![copies.join(&new_file), copies.join(&new_folder)];
    let done = answer(
        cx,
        source.file_op(
            FileOp::Move {
                sources,
                dest: moved.clone(),
            },
            Mover::default(),
        ),
    )
    .expect("moved");
    assert!(done.completed);
    assert!(moved.join(&new_file).is_file() && moved.join(&new_folder).is_dir());
    assert!(!copies.join(&new_file).exists() && !copies.join(&new_folder).exists());

    // Purge deletes for good without Windows' question, which a test can't answer, and recycles nothing.
    let gone = vec![moved.join(&new_file), moved.join(&new_folder)];
    let done = answer(
        cx,
        source.file_op(FileOp::Purge { paths: gone.clone() }, Mover::default()),
    )
    .expect("deleted");
    assert!(done.completed);
    assert!(gone.iter().all(|path| !path.exists()));

    app.unregister_window(crate::core_bridge::MAIN);
    std::fs::remove_dir_all(&root).expect("the temporary folder goes");
}

/// A share that is slow to answer holds the thread it is asked on. Core's runtime has a few workers, and every listing
/// and thumbnail starts on one, so a folder's date is asked for on a thread that may block: it comes with all the
/// workers taken.
#[gpui_kit::test]
fn a_folders_date_takes_no_worker_of_cores_runtime(cx: &mut TestAppContext) {
    const MORE_THAN_WORKERS: usize = 16;
    let _guard = testing::lock();
    cx.update(testing::init);
    cx.executor().allow_parking();
    let source = CoreSource::new(cx.update(|cx| cx.global::<Core>().app.clone()));

    let gate = Arc::new(RwLock::new(()));
    let closed = gate.write().expect("nobody has it yet");
    for _ in 0..MORE_THAN_WORKERS {
        let gate = gate.clone();
        async_runtime::spawn(async move { drop(gate.read()) });
    }
    let date = answer(cx, source.stamp(&Location::from_path(std::env::temp_dir())));
    drop(closed);
    assert!(date.is_some_and(|date| date > 0.0), "the folder's date: {date:?}");
}

/// Bug: a stop was carried out on a thread of its own, and could then end the search that was started right after it: that
/// one had found nothing.
#[gpui_kit::test]
fn a_stop_leaves_the_search_inside_files_that_is_started_after_it_alone(cx: &mut TestAppContext) {
    use glint_core::host::{AppHandle, Event, Manager as _, Window};
    let _guard = testing::lock();
    let root = std::env::temp_dir().join(format!("glint-inside-stop-{}", std::process::id()));
    std::fs::create_dir_all(&root).expect("a temporary folder");
    std::fs::write(root.join("a.txt"), "needle").expect("a file");
    cx.update(testing::init);
    cx.executor().allow_parking();
    let (tell, told) = std::sync::mpsc::channel();
    let hear = move |event| {
        if let Event::Search(event) = event {
            let _ = tell.send(event);
        }
    };
    let app = AppHandle::new(hear, |task| task(), |_| {});
    app.manage(glint_core::AppState::default());
    app.register_window(Window::new(app.clone(), crate::core_bridge::MAIN, 0, || 1.0));
    let source = CoreSource::new(app);
    let request = |id: String| InsideRequest {
        id,
        query: "needle".into(),
        path: glint_model::paths::into_text(&root),
        matching: glint_model::store::MatchOptions::default(),
        text: true,
        documents: Vec::new(),
        exclusions: Vec::new(),
        hidden: false,
        everything: false,
        max_results: None,
    };
    for round in 0..20 {
        let stopped = source.inside_start(request(format!("stopped {round}")));
        source.inside_cancel();
        let wanted = format!("wanted {round}");
        let started = source.inside_start(request(wanted.clone()));
        answer(cx, started).expect("it starts");
        drop(stopped);
        let mut found = 0;
        loop {
            let event = told.recv_timeout(Duration::from_secs(30)).expect("it goes on");
            match event.said {
                glint_core::TextSaid::Matches(lines) if event.id == wanted => found += lines.len(),
                glint_core::TextSaid::Finished if event.id == wanted => break,
                _ => {}
            }
        }
        assert_eq!(found, 1, "{wanted}");
    }
    let _ = std::fs::remove_dir_all(&root);
}
