//! Debug builds only: drives the real app through file operations without synthetic input, to check
//! the real Windows paths (the clipboard, `IFileOperation`, undo) that headless tests fake.
//!
//! `GLINT_SELFTEST=ops:<folder>` (a scratch folder holding `a.txt` and `b.txt`): Glint opens it, selects
//! everything, copies and pastes it (through the window's Copy and Paste actions), renames `a.txt` to
//! `renamed.txt` (the Rename action, then what the file list's rename box sends), undoes the rename, searches
//! the folder for the copies, writes what it saw to `<folder>\selftest.log` and quits.
//!
//! `GLINT_SELFTEST=show:<file>` opens the file's folder with it selected and the preview pane on, and stays
//! open for a look (a capture). `GLINT_SELFTEST=bench:<folder>` measures the window ([`mod@bench`]). Release builds ignore
//! the variable.

mod bench;

use crate::explorer::{self, NavOptions, UndoWhat, Wider};
use crate::kit::prelude::*;
use crate::{actions, startup};
use glint_model::location::{Location, Place};
use glint_model::paths::into_text;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Starts the self-test the environment asks for, if any (debug builds only).
pub(crate) fn start(cx: &mut App) {
    if !cfg!(debug_assertions) {
        return;
    }
    let Ok(script) = std::env::var("GLINT_SELFTEST") else {
        return;
    };
    if let Some(file) = script.strip_prefix("show:") {
        show_file(file, cx);
    } else if let Some(rest) = script.strip_prefix("look15:") {
        look_at_window_or_search(rest, cx);
    } else if let Some(folder) = script.strip_prefix("map:") {
        show_disk_map(folder, cx);
    } else if let Some(rest) = script.strip_prefix("text:") {
        search_text(rest, cx);
    } else if let Some(rest) = script.strip_prefix("fly:") {
        fly(rest, cx);
    } else if let Some(folder) = script.strip_prefix("bench:") {
        bench::start(folder, cx);
    } else {
        run_ops_script(&script, cx);
    }
}

/// `show:<file>`: the file's folder with it selected and the preview pane on, left open for a look.
fn show_file(file: &str, cx: &mut App) {
    // The script names the file as text.
    let folder = Location::parse(file).parent();
    let options = NavOptions {
        select: Some(vec![file.into()]),
        ..Default::default()
    };
    explorer::explorer(cx).update(cx, |e, cx| e.navigate(folder, options, cx));
    crate::state::update(cx, |settings| settings.preview.show_preview_pane = true);
}

/// `look15:window|<folder>`: Open in new window on the folder (a secondary Glint process). `look15:search|<folder>|
/// <query>`: the folder searched for the query, with the search bar over the pane. Both left open for a look.
fn look_at_window_or_search(rest: &str, cx: &mut App) {
    let parts: Vec<String> = rest.split('|').map(str::to_string).collect();
    let what = parts.first().cloned().unwrap_or_default();
    let folder = parts.get(1).cloned().unwrap_or_default();
    let query = parts.get(2).cloned().unwrap_or_default();
    // The script names the folder as text.
    let target = Location::parse(&folder);
    explorer::explorer(cx).update(cx, |e, cx| e.navigate(target.clone(), NavOptions::default(), cx));
    cx.spawn(async move |cx| {
        cx.background_executor().timer(Duration::from_millis(900)).await;
        cx.update(|cx| {
            explorer::explorer(cx).update(cx, |e, cx| match what.as_str() {
                "window" => e.open_in_new_window(Some(&target), cx),
                _ => e.run_find(&query, &Wider::default(), cx).detach(),
            });
        });
    })
    .detach();
}

/// `map:<folder>`: the folder's disk usage map, left open for a look.
fn show_disk_map(folder: &str, cx: &mut App) {
    // The script names the folder as text.
    let folder = Location::parse(folder);
    explorer::explorer(cx).update(cx, |e, cx| e.navigate(folder, NavOptions::default(), cx));
    cx.spawn(async move |cx| {
        cx.background_executor().timer(Duration::from_millis(800)).await;
        dispatch(cx, Box::new(actions::DiskUsage));
    })
    .detach();
}

/// `text:<folder>|<query>`: the folder searched for the query (names, and inside the files), left open for a look.
fn search_text(rest: &str, cx: &mut App) {
    let (folder, query) = rest.split_once('|').unwrap_or((rest, "needle"));
    // The script names the folder as text.
    let (target, query) = (Location::parse(folder), query.to_string());
    explorer::explorer(cx).update(cx, |e, cx| e.navigate(target, NavOptions::default(), cx));
    cx.spawn(async move |cx| {
        cx.background_executor().timer(Duration::from_millis(800)).await;
        cx.update(|cx| {
            explorer::explorer(cx).update(cx, |e, cx| {
                e.set_filter(&query, None, cx);
                e.run_find(&query, &Wider::default(), cx).detach();
            });
        });
    })
    .detach();
}

/// `fly:<folder>|<step>,<step>…`: the folder, then each step a moment after the last, left open for a look at how
/// the pane goes from one place to the next (`crate::stage`). Steps: `in:<n>` opens the n-th folder shown,
/// `select:<n>` selects the n-th item, `byhand:<n>;<name>` renames it as F2 and Enter do, `up`, `back`, `forward`,
/// `thispc`, `grid`, `photos`, `list`, `bigger`,
/// `smaller`, `bump` (the zoom with nowhere to go), `palette` (Ctrl+K), `look` (Quick Look, and again to close it),
/// `wait`, `quit`; the marks: `menu` (the item menu, as the menu key opens it), `tags` and `comment`
/// (Alt+T, Alt+N), `hold:<path>;<x>;<y>` and `letgo:<path>;<x>;<y>` (a drag of files from another app), `filter:<text>`, `sort:<key>`, `group:<by>` (as settings name them: `label`, `tags`…); and
/// the pointer, made up (the real one is left
/// alone): `point:<x>;<y>` moves it there, `right:<x>;<y>` presses its right button there, `grab:<x>;<y>` takes hold of
/// what is there, which `carry:<x>;<y>` moves and `drop:<x>;<y>` lets go of, `wheel:<lines>` turns the wheel with Ctrl held
/// (3 is a notch toward bigger), `pinch:<by>` spreads the fingers (0.5 is half as far again). `GLINT_SELFTEST_PAUSE` is the
/// moment, in milliseconds (1200 unless given).
fn fly(rest: &str, cx: &mut App) {
    let (folder, steps) = rest.split_once('|').unwrap_or((rest, ""));
    let steps: Vec<String> = steps.split(',').map(|step| step.trim().to_string()).collect();
    let pause = std::env::var("GLINT_SELFTEST_PAUSE")
        .ok()
        .and_then(|ms| ms.parse().ok())
        .map_or(Duration::from_millis(1200), Duration::from_millis);
    // The script names the folder as text.
    let target = Location::parse(folder);
    explorer::explorer(cx).update(cx, |e, cx| e.navigate(target, NavOptions::default(), cx));
    cx.spawn(async move |cx| {
        for step in steps {
            cx.background_executor().timer(pause).await;
            eprintln!("glint: fly: {step}");
            if step == "quit" {
                cx.update(|cx| cx.quit());
                return;
            }
            cx.update(|cx| fly_step(&step, cx));
        }
    })
    .detach();
}

/// `ops:<folder>`: [`ops`] on the folder, its log written to `selftest.log` there, then quit. Any other name is
/// reported and ignored.
fn run_ops_script(script: &str, cx: &mut App) {
    let Some((name, folder)) = script.split_once(':') else {
        eprintln!("glint: GLINT_SELFTEST: unknown script {script:?}");
        return;
    };
    if name != "ops" {
        eprintln!("glint: GLINT_SELFTEST: unknown script {script:?}");
        return;
    }
    let folder = PathBuf::from(folder);
    cx.spawn(async move |cx| {
        let log = ops(&folder, cx).await;
        // The log is the self-test's report.
        glint_core::fsx::unreported(
            std::fs::write(folder.join("selftest.log"), log.join("\r\n")),
            glint_core::fsx::Unreported::NowhereToReport,
        );
        cx.update(|cx| cx.quit());
    })
    .detach();
}

/// One step of the `fly` script (see [`start`]).
fn fly_step(step: &str, cx: &mut App) {
    if let Some((what @ ("point" | "press" | "wheel" | "pinch" | "scroll"), by)) = step.split_once(':') {
        fly_pointer_step(what, by, cx);
        return;
    }
    if let Some((what @ ("right" | "grab" | "carry" | "drop"), by)) = step.split_once(':') {
        fly_drag_step(what, by, cx);
        return;
    }
    // The marks' dialogs and keys: `import:<file>`, `export` (of the folder shown), `settings:<section>`,
    // `key:<keystroke>` (made up, as the pointer is: `key:enter`, `key:escape`).
    // Also: `rename:<pattern>` (Batch rename over the folder's files, with that pattern), `do:<command>` (one of the
    // window's commands by its name: `do:CompareFiles`), and `versions`, `xray`, `sums` and `server`, the dialogs that
    // open for the selected item or from a menu; `quick` (the Quick Search window comes or goes) and `quick:<keystroke>` (a
    // key pressed in it).
    let head: (&str, &str) = step.split_once(':').unwrap_or((step, ""));
    if matches!(head.0, "do" | "versions" | "xray" | "sums" | "server") {
        fly_item_step(head, cx);
        return;
    }
    if head.0 == "quick" {
        fly_quick_step(head.1, cx);
        return;
    }
    if matches!(head.0, "import" | "export" | "settings" | "key" | "rename") {
        fly_dialog_step(head, cx);
        return;
    }
    if let ("hold" | "letgo", by) = head {
        fly_files_step(head.0 == "letgo", by, cx);
        return;
    }
    if matches!(step, "bump" | "palette" | "look" | "menu" | "tags" | "comment") {
        fly_command_step(step, cx);
        return;
    }
    fly_explorer_step(step, cx);
}

/// A made-up pointer event: `point:x;y` moves it, `press:x;y` moves it and presses its left button there,
/// `wheel:n` and `scroll:n` turn the wheel with and without Ctrl, `pinch:n` pinches.
fn fly_pointer_step(what: &str, by: &str, cx: &mut App) {
    let Some(main) = startup::main_window(cx) else {
        return;
    };
    thread_local! {
        /// Where the made-up pointer is: the real one may cross the window meanwhile.
        static POINTER: std::cell::Cell<Point<Pixels>> = const { std::cell::Cell::new(Point { x: px(0.), y: px(0.) }) };
    }
    main.update(cx, |_, window, cx| {
        let event = match what {
            "point" | "press" => {
                let (x, y) = by.split_once(';').unwrap_or((by, "0"));
                let at = point(px(x.parse().unwrap_or(0.)), px(y.parse().unwrap_or(0.)));
                POINTER.set(at);
                let moved = PlatformInput::MouseMove(MouseMoveEvent {
                    position: at,
                    pressed_button: None,
                    modifiers: Modifiers::default(),
                });
                if what == "point" {
                    moved
                } else {
                    window.dispatch_event(moved, cx);
                    window.dispatch_event(
                        PlatformInput::MouseDown(MouseDownEvent {
                            button: MouseButton::Left,
                            position: at,
                            modifiers: Modifiers::default(),
                            click_count: 1,
                            first_mouse: false,
                        }),
                        cx,
                    );
                    PlatformInput::MouseUp(MouseUpEvent {
                        button: MouseButton::Left,
                        position: at,
                        modifiers: Modifiers::default(),
                        click_count: 1,
                    })
                }
            }
            "wheel" => PlatformInput::Scroll(ScrollEvent {
                position: POINTER.get(),
                delta: ScrollDelta::Lines(point(0., by.parse().unwrap_or(0.))),
                modifiers: Modifiers::control(),
                ..Default::default()
            }),
            // The wheel without Ctrl: what's under the pointer scrolls (a negative number goes down).
            "scroll" => PlatformInput::Scroll(ScrollEvent {
                position: POINTER.get(),
                delta: ScrollDelta::Lines(point(0., by.parse().unwrap_or(0.))),
                ..Default::default()
            }),
            _ => PlatformInput::Pinch(PinchEvent {
                position: POINTER.get(),
                delta: by.parse().unwrap_or(0.),
                ..Default::default()
            }),
        };
        window.dispatch_event(event, cx);
    })
    .ok();
}

/// A made-up press of the right button, or a part of a drag with the left one: `right:x;y`, `grab:x;y`, `carry:x;y`,
/// `drop:x;y`.
fn fly_drag_step(what: &str, by: &str, cx: &mut App) {
    let Some(main) = startup::main_window(cx) else {
        return;
    };
    let (x, y) = by.split_once(';').unwrap_or((by, "0"));
    let at = point(px(x.parse().unwrap_or(0.)), px(y.parse().unwrap_or(0.)));
    let button = if what == "right" {
        MouseButton::Right
    } else {
        MouseButton::Left
    };
    let down = PlatformInput::MouseDown(MouseDownEvent {
        button,
        position: at,
        modifiers: Modifiers::default(),
        click_count: 1,
        first_mouse: false,
    });
    let up = PlatformInput::MouseUp(MouseUpEvent {
        button,
        position: at,
        modifiers: Modifiers::default(),
        click_count: 1,
    });
    let moved = |held: bool| {
        PlatformInput::MouseMove(MouseMoveEvent {
            position: at,
            pressed_button: held.then_some(button),
            modifiers: Modifiers::default(),
        })
    };
    let events = match what {
        "right" => vec![moved(false), down, up],
        "grab" => vec![moved(false), down],
        "carry" => vec![moved(true)],
        _ => vec![moved(true), up],
    };
    main.update(cx, |_, window, cx| {
        for event in events {
            window.dispatch_event(event, cx);
        }
    })
    .ok();
}

/// A step of a drag of files from another app, made up as the pointer is: `hold:<path>;x;y` holds the item over the
/// window at a point (the next one moves it there), and `letgo:<path>;x;y` drops it.
fn fly_files_step(dropped: bool, by: &str, cx: &mut App) {
    use crate::platform::dragdrop::{DropAnswers, DropEvent};
    use glint_win::shell::drag::DropEffect;
    use glint_win::window::Point;
    use glint_win::window::drop::{Drag, Keys};
    thread_local! {
        /// What is held, once it has come over the window, and where the views answer.
        static HELD: std::cell::RefCell<Option<(PathBuf, DropAnswers)>> = const { std::cell::RefCell::new(None) };
    }
    let mut parts = by.split(';');
    let item = PathBuf::from(parts.next().unwrap_or_default());
    let mut number = || parts.next().and_then(|part| part.parse().ok()).unwrap_or(0.);
    let (x, y): (f32, f32) = (number(), number());
    let Some(main) = startup::main_window(cx) else {
        return;
    };
    let held = HELD.with_borrow(Clone::clone).filter(|(held, _)| *held == item);
    let entered = held.is_none();
    let answers = held.map(|(_, answers)| answers).unwrap_or_default();
    HELD.set((!dropped).then(|| (item.clone(), answers.clone())));
    let paths = vec![item];
    let mut events = Vec::new();
    if entered {
        events.push(DropEvent::Enter {
            paths: paths.clone(),
            x,
            y,
        });
    }
    events.push(DropEvent::Over { x, y });
    if dropped {
        let drag = Drag {
            at: Point { x: 0, y: 0 },
            keys: Keys::default(),
            right_button: false,
            allowed: DropEffect::COPY,
            preferred: DropEffect::NONE,
        };
        events.push(DropEvent::Drop { paths, x, y, drag });
    }
    main.update(cx, |_, window, cx| {
        for event in events {
            crate::drops::dispatch(event, &answers, window, cx);
        }
    })
    .ok();
}

/// A step that opens a dialog or presses a key: `head` is its name and what follows the colon.
fn fly_dialog_step(head: (&str, &str), cx: &mut App) {
    let Some(main) = startup::main_window(cx) else {
        return;
    };
    // The steps name the folder as text.
    let folder = explorer::explorer(cx).read(cx).current_location().text().into_owned();
    let files: Vec<String> = explorer::explorer(cx)
        .read(cx)
        .active_tab()
        // The batch rename takes its paths as text.
        .map(|tab| {
            tab.rows
                .iter()
                .filter(|e| !e.dir)
                .map(|e| into_text(e.path.clone()))
                .collect()
        })
        .unwrap_or_default();
    main.update(cx, |_, window, cx| match head {
        ("rename", pattern) => {
            use crate::dialogs::batch_rename::{BatchRename, BatchRenameDialog, core_source, gather};
            let (items, existing) = gather(&files, cx);
            let model = cx.new(|_| BatchRename::new(items, existing, core_source()));
            let pattern = pattern.to_string();
            model.update(cx, |m, cx| m.update_rules(|r| r.pattern = pattern, cx));
            let view = cx.new(|cx| BatchRenameDialog::new(model, window, cx));
            crate::dialogs::show(window, cx, "Rename".into(), px(896.), view);
        }
        ("import", file) => crate::dialogs::marks_import::open(window, cx, Some(file.to_string())),
        ("export", _) => crate::dialogs::marks_export::open(window, cx, folder),
        ("settings", section) => {
            // The page keeps the name: a debug tour's few words may live as long as the app.
            let section: &'static str = Box::leak(section.to_string().into_boxed_str());
            crate::components::settings::open_at(window, cx, Some(section));
        }
        (_, key) => {
            let key: &'static str = Box::leak(key.to_string().into_boxed_str());
            if let Ok(keystroke) = Keystroke::parse(key) {
                window.dispatch_keystroke(keystroke, cx);
            }
        }
    })
    .ok();
}

/// A step that runs a command by its name, or opens a dialog of the selected item: `head` is its name and what follows
/// the colon.
fn fly_item_step(head: (&str, &str), cx: &mut App) {
    use crate::dialogs;
    let Some(main) = startup::main_window(cx) else {
        return;
    };
    // The dialogs take the item's path as text.
    let item = explorer::explorer(cx)
        .read(cx)
        .active_tab()
        .and_then(|tab| tab.selected_paths().into_iter().next())
        .map(into_text)
        .unwrap_or_default();
    main.update(cx, |_, window, cx| match head {
        ("do", command) => match cx.build_action(&format!("glint::{command}"), None) {
            Ok(action) => window.dispatch_action(action, cx),
            Err(error) => eprintln!("glint: fly: {error}"),
        },
        ("versions", _) => dialogs::versions::open(window, cx, item, |_, _, _| {}),
        ("xray", _) => dialogs::xray::open(window, cx, item),
        ("sums", _) => dialogs::check_sums::open(window, cx, item),
        _ => dialogs::remote::open_add(window, cx),
    })
    .ok();
}

/// A step in the Quick Search window: `key` is pressed in it, or it comes or goes when there is none.
fn fly_quick_step(key: &str, cx: &mut App) {
    use crate::components::quick_search;
    if key.is_empty() {
        quick_search::toggle(cx);
        return;
    }
    // As in the main window, the few keys of a tour live as long as the app.
    let key: &'static str = Box::leak(key.to_string().into_boxed_str());
    let quick = cx
        .windows()
        .into_iter()
        .find(|window| quick_search::is_quick_window(cx, *window));
    if let (Some(quick), Ok(keystroke)) = (quick, Keystroke::parse(key)) {
        quick
            .update(cx, |_, window, cx| window.dispatch_keystroke(keystroke, cx))
            .ok();
    }
}

/// A step that runs one of the window's own commands.
fn fly_command_step(step: &str, cx: &mut App) {
    if let (Some(main), Some(workspace)) = (startup::main_window(cx), startup::main_workspace(cx)) {
        main.update(cx, |_, window, cx| match step {
            "bump" => workspace.update(cx, |workspace, cx| workspace.nudge(0, true, window, cx)),
            "look" => crate::components::preview::quick_look::toggle(window, cx),
            "menu" => window.dispatch_action(Box::new(actions::ShowItemMenu), cx),
            "tags" => window.dispatch_action(Box::new(actions::EditTags), cx),
            "comment" => window.dispatch_action(Box::new(actions::EditComment), cx),
            _ => window.dispatch_action(Box::new(actions::CommandPalette), cx),
        })
        .ok();
    }
}

/// A step that acts on the explorer: filter, sort, group, select, go somewhere or change the view.
fn fly_explorer_step(step: &str, cx: &mut App) {
    use glint_model::store::ViewMode;

    // A name as settings write it (`label`, `tags`…) read as the sort key or the grouping it names.
    fn named<T: serde::de::DeserializeOwned>(name: &str) -> Option<T> {
        serde_json::from_value(serde_json::Value::String(name.to_string())).ok()
    }

    explorer::explorer(cx).update(cx, |e, cx| match step.split_once(':') {
        Some(("filter", text)) => e.set_filter(text, None, cx),
        Some(("sort", key)) => {
            if let Some(key) = named(key) {
                e.set_sort(glint_model::entries::Sort { key, desc: false }, cx);
            }
        }
        Some(("group", by)) => {
            if let Some(by) = named(by) {
                e.set_group(by, cx);
            }
        }
        Some(("select", nth)) => {
            let nth: usize = nth.parse().unwrap_or(0);
            let path = e
                .active_tab()
                .and_then(|tab| tab.rows.get(nth).map(|entry| entry.path.clone()));
            e.select_only(path.as_deref(), cx);
        }
        Some(("add", nth)) => {
            let nth: usize = nth.parse().unwrap_or(0);
            let path = e
                .active_tab()
                .and_then(|tab| tab.rows.get(nth).map(|entry| entry.path.clone()));
            if let Some(path) = path {
                e.toggle_selected(&path, cx);
            }
        }
        // A rename by hand, as F2 and Enter make it: "byhand:0;Paris 0412.jpg" names the first row.
        Some(("byhand", how)) => {
            let (nth, name) = how.split_once(';').unwrap_or((how, ""));
            let nth: usize = nth.parse().unwrap_or(0);
            let path = e
                .active_tab()
                .and_then(|tab| tab.rows.get(nth).map(|entry| entry.path.clone()));
            if let Some(path) = path {
                e.begin_rename(Some(&path), cx);
                e.commit_rename_in(e.active_tab_id(), name, cx).detach();
            }
        }
        Some(("in", nth)) => {
            let nth: usize = nth.parse().unwrap_or(0);
            let folder = e
                .active_tab()
                .and_then(|tab| tab.rows.iter().filter(|entry| entry.dir).nth(nth).cloned());
            if let Some(folder) = folder {
                e.open_entry(&folder, cx).detach();
            }
        }
        _ => match step {
            "up" => e.go_up(cx).detach(),
            "back" => e.go_back(cx).detach(),
            "forward" => e.go_forward(cx).detach(),
            "thispc" => e.navigate(Location::Place(Place::ThisPc), NavOptions::default(), cx),
            "grid" => e.set_view(ViewMode::Grid, None, cx),
            "photos" => e.set_view(ViewMode::Photos, None, cx),
            "list" => e.set_view(ViewMode::List, None, cx),
            "bigger" => e.zoom_grid(1, None, cx),
            "smaller" => e.zoom_grid(-1, None, cx),
            _ => {}
        },
    });
}

/// The folder's file names, sorted (the log's evidence).
fn names(folder: &Path) -> Vec<String> {
    #[expect(clippy::disallowed_methods, reason = "the selftest logs these names")]
    let mut names: Vec<String> = std::fs::read_dir(folder)
        .map(|dir| {
            dir.filter_map(Result::ok)
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| n != "selftest.log")
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

/// Waits until `ready` holds (polling), or `limit` passes. True if it held.
async fn wait_for(cx: &mut AsyncApp, limit: Duration, mut ready: impl FnMut(&mut AsyncApp) -> bool) -> bool {
    let start = Instant::now();
    while start.elapsed() < limit {
        if ready(cx) {
            return true;
        }
        cx.background_executor().timer(Duration::from_millis(100)).await;
    }
    ready(cx)
}

/// Dispatches `action` in the main window, as a key or a menu would.
fn dispatch(cx: &mut AsyncApp, action: Box<dyn Action>) {
    cx.update(|cx| {
        if let Some(main) = startup::main_window(cx) {
            main.update(cx, |_, window, cx| window.dispatch_action(action, cx)).ok();
        }
    });
}

/// Logs how a step went, with the folder's file names as evidence. Returns whether it went well.
fn check(log: &mut Vec<String>, step: &str, ok: bool, folder: &Path) -> bool {
    log.push(format!(
        "{} {step}: {:?}",
        if ok { "OK  " } else { "FAIL" },
        names(folder)
    ));
    ok
}

async fn ops(folder: &Path, cx: &mut AsyncApp) -> Vec<String> {
    let mut log = Vec::new();
    if !ops_open(folder, cx, &mut log).await {
        return log;
    }
    ops_copy_paste(folder, cx, &mut log).await;
    if !ops_rename(folder, cx, &mut log).await {
        return log;
    }
    ops_search(folder, cx, &mut log).await;
    log
}

/// Step 1: the folder is open in the active tab.
async fn ops_open(folder: &Path, cx: &mut AsyncApp, log: &mut Vec<String>) -> bool {
    #[expect(
        clippy::disallowed_methods,
        reason = "the debug-build selftest matches its own scratch folder with the tab's text"
    )]
    let dir = folder.to_string_lossy().into_owned();
    let target = Location::from_path(folder);
    cx.update(|cx| explorer::explorer(cx).update(cx, |e, cx| e.navigate(target, NavOptions::default(), cx)));
    let opened = wait_for(cx, Duration::from_secs(10), |cx| {
        cx.update(|cx| {
            let e = explorer::explorer(cx).read(cx);
            // The steps name folders as text.
            e.active_tab()
                .is_some_and(|t| t.location.text().eq_ignore_ascii_case(&dir) && t.rows.len() >= 2)
        })
    })
    .await;
    check(log, "open the folder", opened, folder)
}

/// Step 2: everything selected, copied (Ctrl+C), pasted (Ctrl+V): Windows names the copies.
async fn ops_copy_paste(folder: &Path, cx: &mut AsyncApp, log: &mut Vec<String>) {
    cx.update(|cx| {
        explorer::explorer(cx).update(cx, |e, cx| {
            if let Some(rows) = e.active_tab().map(|t| t.rows.clone()) {
                e.select_all(&rows, cx);
            }
        });
    });
    dispatch(cx, Box::new(actions::Copy));
    let copied = wait_for(cx, Duration::from_secs(5), |_| {
        glint_core::shell::clipboard_paths().is_ok_and(|paths| paths.len() >= 2)
    })
    .await;
    check(log, "copy to the clipboard", copied, folder);
    dispatch(cx, Box::new(actions::Paste));
    let pasted = wait_for(cx, Duration::from_secs(15), |_| names(folder).len() >= 4).await;
    check(log, "paste", pasted, folder);
}

/// Step 3: a.txt renamed (F2, then the rename box's Enter), then the rename undone (Ctrl+Z). Returns false when the
/// rename can't be undone, which ends the run.
async fn ops_rename(folder: &Path, cx: &mut AsyncApp, log: &mut Vec<String>) -> bool {
    let a = folder.join("a.txt");
    cx.update(|cx| explorer::explorer(cx).update(cx, |e, cx| e.select_only(Some(a.as_path()), cx)));
    dispatch(cx, Box::new(actions::Rename));
    let renaming = wait_for(cx, Duration::from_secs(5), |cx| {
        cx.update(|cx| {
            explorer::explorer(cx)
                .read(cx)
                .active_tab()
                .is_some_and(|t| t.renaming.is_some())
        })
    })
    .await;
    check(log, "rename box opens", renaming, folder);
    cx.update(|cx| {
        explorer::explorer(cx).update(cx, |e, cx| {
            let tab = e.active_tab_id();
            e.commit_rename_in(tab, "renamed.txt", cx).detach();
        });
    });
    let renamed = wait_for(cx, Duration::from_secs(10), |_| folder.join("renamed.txt").exists()).await;
    check(log, "rename", renamed, folder);
    // Windows renames before the operation returns and the explorer records its undo step: wait for the step,
    // or Ctrl+Z would take back the paste instead (a person can't press it that fast).
    let recorded = wait_for(cx, Duration::from_secs(5), |cx| {
        cx.update(|cx| {
            explorer::explorer(cx)
                .read(cx)
                .next_undo()
                .is_some_and(|(_, what)| matches!(what, UndoWhat::Rename(_)))
        })
    })
    .await;
    if !check(log, "the rename can be undone", recorded, folder) {
        return false;
    }
    dispatch(cx, Box::new(actions::Undo));
    let undone = wait_for(cx, Duration::from_secs(10), |_| {
        folder.join("a.txt").exists() && !folder.join("renamed.txt").exists()
    })
    .await;
    check(log, "undo the rename", undone, folder);
    true
}

/// Step 4: a search below the folder (as the address bar's Enter runs it) finds the two copies.
async fn ops_search(folder: &Path, cx: &mut AsyncApp, log: &mut Vec<String>) {
    cx.update(|cx| {
        explorer::explorer(cx).update(cx, |e, cx| e.run_find("Copy", &Wider::default(), cx).detach());
    });
    let found = wait_for(cx, Duration::from_secs(20), |cx| {
        cx.update(|cx| {
            explorer::explorer(cx)
                .read(cx)
                .active_tab()
                .and_then(|t| t.find.as_ref())
                .is_some_and(|find| !find.running && find.entries.len() == 2)
        })
    })
    .await;
    let how = cx.update(|cx| {
        explorer::explorer(cx)
            .read(cx)
            .active_tab()
            .and_then(|t| t.find.as_ref())
            .map(|find| {
                let engine = find.engine.map_or_else(String::new, |engine| engine.to_string());
                let error = find.error.as_ref().map(ToString::to_string).unwrap_or_default();
                format!("{} found by {engine} ({error})", find.entries.len())
            })
            .unwrap_or_default()
    });
    check(log, &format!("search: {how}"), found, folder);
}
