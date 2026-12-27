//! Tests of the data folder's rows, its dialog and what a start says about it, on a made-up glint-core.

use super::*;
use crate::a11y_tests::sweep;
use crate::platform::restart;
use crate::testing::{self, by_id, click, has, has_id, open_window, press, role_of};
use glint_core::data_folder::testing::as_chosen;
use glint_core::portable::{choose, testing::as_portable};
use gpui_kit::{TestAppContext, VisualTestContext};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::{Mutex, PoisonError};

/// What a test says, and what was asked.
#[derive(Default)]
struct Fake {
    calls: Mutex<Vec<String>>,
    moves: Mutex<Moves>,
    picks: Mutex<VecDeque<Option<String>>>,
    /// The next plan. The folder is one that can't be used without it.
    plan: Mutex<Option<Plan>>,
    /// The copy that goes on: who hears of its bytes, and what ends it.
    copying: Mutex<Option<(Channel<u64>, Arc<AtomicBool>)>>,
    /// The copy ends when this closes.
    gate: Mutex<Option<async_channel::Receiver<()>>>,
}

fn lock<T>(of: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    of.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Fake {
    fn asked(&self, call: impl Into<String>) {
        lock(&self.calls).push(call.into());
    }

    fn calls(&self) -> Vec<String> {
        std::mem::take(&mut *lock(&self.calls))
    }

    /// Holds the next copy until what this returns goes.
    fn hold(&self) -> async_channel::Sender<()> {
        let (gate, held) = async_channel::bounded(1);
        *lock(&self.gate) = Some(held);
        gate
    }
}

fn ready<T: Send + 'static, E: Send + 'static>(answer: Result<T, E>) -> Fut<T, E> {
    Box::pin(std::future::ready(answer))
}

impl Source for Fake {
    fn moves(&self) -> Fut<Moves, Error> {
        ready(Ok(lock(&self.moves).clone()))
    }

    fn pick(&self, _owner: Option<Hwnd>) -> Fut<Option<String>, CoreError> {
        ready(Ok(lock(&self.picks).pop_front().flatten()))
    }

    fn plan(&self, picked: Place) -> Fut<Plan, Error> {
        self.asked(format!("plan {}", path_of(&picked)));
        ready(lock(&self.plan).clone().ok_or(Error::Nested))
    }

    fn copy(&self, plan: Plan, stop: Arc<AtomicBool>, progress: Channel<u64>) -> Fut<(), Error> {
        self.asked(format!("copy {}", path_of(&plan.to)));
        *lock(&self.copying) = Some((progress, stop.clone()));
        let held = lock(&self.gate).take();
        Box::pin(async move {
            if let Some(held) = held {
                held.recv().await.ok();
            }
            if stop.load(Ordering::Relaxed) {
                Err(Error::Cancelled)
            } else {
                Ok(())
            }
        })
    }

    fn use_data_at(&self, place: Place) -> Fut<(), Error> {
        self.asked(match &place {
            Place::Usual => "use the usual folder".to_owned(),
            Place::Chosen(_) => format!("use {}", path_of(&place)),
        });
        ready(Ok(()))
    }

    fn call_off(&self) -> Fut<(), Error> {
        self.asked("call off");
        lock(&self.moves).next = None;
        ready(Ok(()))
    }

    fn delete_left(&self) -> Fut<(), Error> {
        self.asked("delete left");
        lock(&self.moves).left = None;
        ready(Ok(()))
    }

    fn keep_passwords(&self, keep: bool) -> Fut<(), KeepError> {
        self.asked(format!("keep passwords {keep}"));
        ready(choose(|choices| choices.keep_passwords = keep).map_err(KeepError::Unwritten))
    }
}

const MB: u64 = 1024 * 1024;

fn at(folder: &str) -> Place {
    Place::Chosen(PathBuf::from(folder))
}

/// 3 MB to copy to an empty folder with room for it.
fn empty(folder: &str) -> Plan {
    Plan {
        to: at(folder),
        has_data: false,
        is_old: false,
        has_bin: true,
        bytes: Some(3 * MB),
        free: Some(900 * MB),
    }
}

/// A window with the rows, on `fake`.
fn rows(cx: &mut TestAppContext, fake: &Arc<Fake>) -> VisualTestContext {
    let source: Arc<dyn Source> = fake.clone();
    cx.update(|cx| {
        testing::init(cx);
        cx.set_global(Shared(source));
    });
    let row = |_: &mut Window, cx: &mut App| Row::of_this_copy(cx).expect("no Store copy runs tests");
    let (visual, _) = open_window(cx, row);
    visual.run_until_parked();
    restart::take_asked();
    visual
}

/// Opens the question and picks `folder` in it, which `plan` is about.
fn pick(visual: &mut VisualTestContext, fake: &Fake, folder: &str, plan: Option<Plan>) {
    lock(&fake.picks).push_back(Some(folder.to_owned()));
    *lock(&fake.plan) = plan;
    if !has_id(visual, "data-folder") {
        click(visual, "settings-button-about-folder-change");
    }
    click(visual, "data-folder-pick");
}

fn is_disabled(visual: &mut VisualTestContext, id: &'static str) -> bool {
    by_id(visual, id).disabled() == Some(true)
}

#[gpui_kit::test]
fn the_data_is_copied_to_the_folder_that_is_picked_and_glint_starts_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::default());
    let mut visual = rows(cx, &fake);
    pick(&mut visual, &fake, r"D:\", Some(empty(r"D:\Glint data")));
    assert_eq!(fake.calls(), [r"plan D:\"]);
    let path = by_id(&mut visual, "data-folder-path");
    assert_eq!(path.description(), Some(r"D:\Glint data"), "where it really goes");
    assert!(has(&mut visual, "3.0 MB to copy, 900 MB free there"));
    assert!(has(&mut visual, "Copy and start again"));

    let gate = fake.hold();
    click(&mut visual, "data-folder-go");
    assert_eq!(fake.calls(), [r"copy D:\Glint data"]);
    let (progress, _) = lock(&fake.copying).clone().expect("it copies");
    progress.send(MB).expect("the dialog hears it");
    visual.run_until_parked();
    assert_eq!(
        role_of(&mut visual, "Copying · 1.0 MB of 3.0 MB"),
        Some(Role::ProgressIndicator)
    );
    // Half a copy isn't left alone.
    press(&mut visual, "escape");
    assert!(has_id(&mut visual, "data-folder") && !restart::is_asked());

    drop(gate);
    visual.run_until_parked();
    assert!(!has_id(&mut visual, "data-folder"));
    assert!(restart::take_asked());
}

/// The rows and each step of the question, from either side.
#[gpui_kit::test]
fn every_control_has_a_name(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for (rtl, language) in [(false, "English"), (true, "Arabic")] {
        testing::set_rtl(rtl);
        let fake = Arc::new(Fake::default());
        *lock(&fake.moves) = Moves {
            left: Some(at(r"E:\Glint")),
            ..Moves::default()
        };
        let mut visual = rows(cx, &fake);
        sweep(&mut visual, &format!("the rows ({language})"), 4);
        click(&mut visual, "settings-button-about-folder-change");
        sweep(&mut visual, &format!("the question ({language})"), 2);
        let has_data = Plan {
            has_data: true,
            ..empty(r"D:\Glint data")
        };
        pick(&mut visual, &fake, r"D:\", Some(has_data));
        sweep(&mut visual, &format!("a folder with data ({language})"), 4);
        pick(&mut visual, &fake, r"D:\", Some(empty(r"D:\Glint data")));
        let gate = fake.hold();
        click(&mut visual, "data-folder-go");
        sweep(&mut visual, &format!("a copy ({language})"), 2);
        drop(gate);
        visual.run_until_parked();
        assert!(restart::take_asked());
        testing::set_rtl(false);
    }
}

#[gpui_kit::test]
fn a_folder_on_another_computer_comes_with_what_updates_from_there_ask(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::default());
    let mut visual = rows(cx, &fake);
    let warning =
        "This folder is on another computer. Windows may ask you before it starts an update of Glint from there.";
    for (folder, warns) in [(r"\\nas\home\Glint data", true), (r"C:\Glint data", false)] {
        pick(&mut visual, &fake, folder, Some(empty(folder)));
        assert_eq!(has(&mut visual, warning), warns, "{folder}");
    }
}

#[gpui_kit::test]
fn a_copy_that_is_stopped_can_be_begun_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::default());
    let mut visual = rows(cx, &fake);
    pick(&mut visual, &fake, r"D:\Data", Some(empty(r"D:\Data")));
    let gate = fake.hold();
    // Enter is the button that goes on.
    press(&mut visual, "enter");
    click(&mut visual, "data-folder-stop");
    let (_, stop) = lock(&fake.copying).clone().expect("it copies");
    assert!(stop.load(Ordering::Relaxed));
    drop(gate);
    visual.run_until_parked();
    assert!(!has_id(&mut visual, "data-folder-error"), "the person knows");
    assert!(!restart::is_asked() && !is_disabled(&mut visual, "data-folder-go"));
}

#[gpui_kit::test]
fn data_that_is_in_the_folder_is_used_unless_it_is_the_old_data_or_the_person_says_so(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::default());
    let mut visual = rows(cx, &fake);
    let there = Plan {
        has_data: true,
        ..empty(r"D:\Data")
    };
    pick(&mut visual, &fake, r"D:\Data", Some(there.clone()));
    click(&mut visual, "data-folder-go");
    assert_eq!(fake.calls(), [r"plan D:\Data", r"use D:\Data"]);
    assert!(restart::take_asked());

    // What was there before the last move is older than this Glint's data.
    let old = Plan {
        is_old: true,
        ..there.clone()
    };
    pick(&mut visual, &fake, r"D:\Data", Some(old));
    click(&mut visual, "data-folder-go");
    assert_eq!(fake.calls(), [r"plan D:\Data", r"copy D:\Data"]);

    let on_a_stick = Plan {
        has_bin: false,
        ..there
    };
    pick(&mut visual, &fake, r"D:\Data", Some(on_a_stick));
    assert!(has(
        &mut visual,
        "Copy the data of this Glint: The data in it is deleted for good"
    ));
    click(&mut visual, ("data-folder-there", 1usize));
    click(&mut visual, "data-folder-go");
    assert_eq!(fake.calls(), [r"plan D:\Data", r"copy D:\Data"]);
}

#[gpui_kit::test]
fn a_folder_that_cant_have_the_data_is_said_to_be_one(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::default());
    let mut visual = rows(cx, &fake);
    pick(&mut visual, &fake, r"C:\Inside", None);
    let said = Error::Nested.to_string();
    assert_eq!(role_of(&mut visual, &said), Some(Role::Alert));

    let full = Plan {
        free: Some(MB),
        ..empty(r"E:\Data")
    };
    pick(&mut visual, &fake, r"E:\Data", Some(full));
    assert!(!has(&mut visual, &said));
    assert_eq!(
        role_of(&mut visual, "Not enough space there: it needs 3.0 MB, and has 1.0 MB"),
        Some(Role::Alert)
    );
    assert!(is_disabled(&mut visual, "data-folder-go"));
    press(&mut visual, "enter");
    assert!(!fake.calls().iter().any(|call| call.starts_with("copy")));
}

/// The drive with the data is unplugged. A copy has nothing to go by, and the usual folder is there for all to use.
#[gpui_kit::test]
fn without_the_folder_there_is_data_to_find_and_none_to_copy(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let _chosen = as_chosen(r"E:\Glint data", false);
    let fake = Arc::new(Fake::default());
    let mut visual = rows(cx, &fake);
    assert!(!has_id(&mut visual, "settings-button-about-folder"), "nothing to open");
    let nothing = Plan {
        bytes: None,
        ..empty(r"D:\Data")
    };
    pick(&mut visual, &fake, r"D:\Data", Some(nothing.clone()));
    assert!(has_id(&mut visual, "data-folder-error"));
    fake.calls();

    *lock(&fake.plan) = Some(Plan {
        to: Place::Usual,
        ..nothing
    });
    click(&mut visual, "data-folder-usual");
    assert!(has(&mut visual, "Glint starts again with its default settings."));
    click(&mut visual, "data-folder-go");
    assert_eq!(fake.calls().last().map(String::as_str), Some("use the usual folder"));
    assert!(restart::take_asked());
}

#[gpui_kit::test]
fn a_move_that_waits_can_be_called_off_or_finished(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::default());
    lock(&fake.moves).next = Some(at(r"D:\Data"));
    let mut visual = rows(cx, &fake);
    click(&mut visual, "settings-button-about-folder-start");
    assert!(restart::take_asked());
    click(&mut visual, "settings-button-about-folder-keep");
    assert_eq!(fake.calls(), ["call off"]);
    assert!(!has_id(&mut visual, "settings-button-about-folder-keep"));
}

#[gpui_kit::test]
fn the_old_data_goes_and_where_there_is_no_bin_only_once_the_person_is_sure(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::default());
    lock(&fake.moves).left = Some(at(r"C:\Old data"));
    let mut visual = rows(cx, &fake);
    click(&mut visual, "settings-button-about-folder-delete");
    assert_eq!(fake.calls(), ["delete left"]);
    assert!(!has_id(&mut visual, "settings-button-about-folder-delete"));

    // A server's has none.
    let left = at(r"\\server\share\Old data");
    visual.update(|window, cx| delete_left(&left, |_, _| {}, window, cx));
    visual.run_until_parked();
    assert_eq!(fake.calls(), [] as [String; 0]);
    click(&mut visual, "confirm-ok");
    assert_eq!(fake.calls(), ["delete left"]);
}

/// Only a portable copy's are forgotten when the person signs out of Windows.
#[gpui_kit::test]
fn a_portable_copys_passwords_stay_on_this_pc_once_that_is_turned_on(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::default());
    let folder = std::env::temp_dir().join(format!("glint-keep-passwords-{}", std::process::id()));
    let mut visual = rows(cx, &fake);
    let switch = "settings-switch-keep-passwords";
    assert!(!has_id(&mut visual, switch));
    drop(visual);
    let _pretended = as_portable(&folder);
    let mut visual = rows(cx, &fake);
    let press = |visual: &mut VisualTestContext| {
        click(visual, switch);
        by_id(visual, switch).checked()
    };
    assert_eq!(press(&mut visual), Some(true));
    assert_eq!(press(&mut visual), Some(false));
    assert_eq!(fake.calls(), ["keep passwords true", "keep passwords false"]);
    // A folder that can't be written.
    std::fs::remove_dir_all(&folder).expect("deleted");
    std::fs::write(&folder, "").expect("written");
    assert_eq!(press(&mut visual), Some(false));
    testing::settle_notifications(&mut visual);
    assert_eq!(testing::notices(&mut visual), 1);
    std::fs::remove_file(&folder).expect("deleted");
}

#[gpui_kit::test]
fn a_start_says_how_the_move_ended_and_offers_to_delete_what_it_left(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::default());
    let mut visual = rows(cx, &fake);
    let mut say = |finished: &Finished| {
        visual.update(|window, cx| window.push_notification(changed(finished), cx));
        testing::settle_notifications(&mut visual);
        (testing::notices(&mut visual), has_id(&mut visual, "delete-old-data"))
    };
    let mut finished = Finished {
        to: at(r"D:\Data"),
        result: Err(Error::Gone),
        left: None,
    };
    assert_eq!(say(&finished), (1, false));
    finished.result = Ok(());
    assert_eq!(say(&finished), (2, false));
    finished.left = Some(at(r"C:\Old data"));
    assert_eq!(say(&finished), (3, true));
    click(&mut visual, "delete-old-data");
    assert_eq!(fake.calls(), ["delete left"]);
}

#[gpui_kit::test]
fn a_start_without_the_folder_asks_what_to_do(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let _chosen = as_chosen(r"E:\Glint data", false);
    let fake = Arc::new(Fake::default());
    let mut visual = rows(cx, &fake);
    let ask = |visual: &mut VisualTestContext| {
        visual.update(|window, cx| {
            persistence::init_unsaved(cx, &[persistence::Unsaved::Missing]);
            tell(window, cx);
        });
        visual.run_until_parked();
        let asked = by_id(visual, "confirm");
        assert!(
            asked
                .description()
                .is_some_and(|words| words.contains(r"E:\Glint data"))
        );
    };
    ask(&mut visual);
    click(&mut visual, "data-without");
    assert!(!restart::is_asked() && !has_id(&mut visual, "confirm"));
    ask(&mut visual);
    click(&mut visual, "data-again");
    assert!(restart::take_asked() && fake.calls().is_empty());
    ask(&mut visual);
    click(&mut visual, "data-usual");
    assert_eq!(fake.calls(), ["use the usual folder"]);
    assert!(restart::take_asked());
}
