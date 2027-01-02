//! When the marks of plugins are asked for, and how long they stay.

use super::*;
use crate::explorer::fake::{FakeDisk, file, folder};
use crate::explorer::{NavOptions, TabId, Wider};
use crate::persistence;
use crate::plugins::fake::{Asked, Fake, Sends, fake};
use crate::plugins::{come_back, has_run, look_again};
use crate::testing;
use glint_core::plugins::Stopped;
use glint_model::plugins::Agreed;
use glint_model::store::AppState;
use gpui_kit::TestAppContext;
use std::iter;

const GIT: &str = r#"{"name": "Git", "main": "main.js", "marks": [{"call": "marks"}]}"#;
const AGE: &str = r#"{"name": "Age", "main": "main.js", "marks": [{"call": "marks"}]}"#;
const NONE: &str = r#"{"name": "None", "main": "main.js", "columns": [{"label": "Age", "call": "age"}]}"#;

struct World {
    disk: FakeDisk,
    explorer: Entity<Explorer>,
    marks: Entity<PluginMarks>,
    plugins: Arc<Fake>,
}

/// The marks of one folder that wait for an answer.
struct Called {
    folder: String,
    sends: Sends<Marks>,
}

/// `C:\x`, which is shown, with `a.txt` and `sub`, and `C:\y`. The person agreed to these plugins, but not to a third with
/// the same marks.
fn world(cx: &mut TestAppContext, plugins: &[(&str, &str)]) -> World {
    let disk = FakeDisk::new();
    disk.folder(r"C:\x", vec![folder(r"C:\x", "sub"), file(r"C:\x", "a.txt", 10, 1)]);
    disk.folder(r"C:\y", vec![file(r"C:\y", "a.txt", 10, 1)]);
    let agreed = plugins.iter().map(|(id, manifest)| {
        let plugin = Plugin::read(id, manifest).expect("a manifest without a fault");
        (plugin.id, Agreed::to(&plugin.may, None))
    });
    let allowed_plugins = agreed.collect();
    let plugins = fake(plugins);
    plugins.has("unknown", GIT);
    let (explorer, marks) = cx.update(|cx| {
        testing::init(cx);
        persistence::init_with(
            cx,
            AppState {
                allowed_plugins,
                ..AppState::default()
            },
        );
        explorer::init_with(cx, disk.source());
        plugins.install(cx);
        (explorer::explorer(cx), super::super::marks(cx))
    });
    let world = World {
        disk,
        explorer,
        marks,
        plugins,
    };
    world.goes(r"C:\x", cx);
    world
}

fn git(cx: &mut TestAppContext) -> World {
    world(cx, &[("git", GIT)])
}

impl World {
    fn goes(&self, path: &str, cx: &mut TestAppContext) {
        self.explorer.update(cx, |explorer, cx| {
            explorer.navigate(Location::parse(path), NavOptions::default(), cx);
        });
        cx.run_until_parked();
    }

    /// The folder is read again, because something in it has changed.
    fn changes(&self, cx: &mut TestAppContext) {
        let reads = self.explorer.update(cx, |explorer, cx| explorer.reload(None, cx));
        cx.foreground_executor().block_test(reads);
        cx.run_until_parked();
    }

    /// What is asked for since this was asked last.
    fn calls(&self) -> Vec<Called> {
        let call = |asked| match asked {
            Asked::Marks(folder, sends) => Called {
                folder: folder.to_str().expect("text").to_owned(),
                sends,
            },
            Asked::Thumbnail(..) | Asked::Columns(..) | Asked::Search(..) | Asked::Around(..) => {
                panic!("only marks are shown")
            }
        };
        iter::from_fn(|| self.plugins.next_list()).map(call).collect()
    }

    /// The only folder that is asked about.
    fn call(&self) -> Called {
        let mut calls = self.calls();
        assert_eq!(calls.len(), 1);
        calls.remove(0)
    }

    fn is_asked(&self) -> bool {
        !self.calls().is_empty()
    }

    /// What stands behind the name `a.txt` in the folder at `path`.
    fn stands(&self, path: &str, cx: &TestAppContext) -> Vec<String> {
        self.marks.read_with(cx, |marks, _| {
            let signs = marks.signs(&Location::parse(path));
            signs.on("A.txt").into_iter().map(|mark| mark.text.clone()).collect()
        })
    }
}

impl Called {
    /// The code says this of `a.txt`.
    fn says(&self, text: &str, cx: &mut TestAppContext) {
        self.gives(Ok(Some(HashMap::from([("a.txt".to_owned(), mark(text))]))), cx);
    }

    fn gives(&self, answer: Result<Marks, Error>, cx: &mut TestAppContext) {
        assert!(self.sends.try_send(answer).is_ok(), "it is waited for");
        cx.run_until_parked();
    }
}

fn mark(text: &str) -> Mark {
    Mark {
        text: text.to_owned(),
        tone: None,
        tip: None,
    }
}

fn passes(time: Duration, cx: &mut TestAppContext) {
    cx.executor().advance_clock(time);
    cx.run_until_parked();
}

#[gpui_kit::test]
fn a_folder_in_sight_is_asked_about_once(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let world = git(cx);
    let call = world.call();
    assert_eq!(call.folder, r"C:\x");
    let nothing: [&str; 0] = [];
    assert_eq!(world.stands(r"C:\x", cx), nothing);
    call.says("new", cx);
    assert_eq!(world.stands(r"C:\x", cx), ["new"]);
    assert_eq!(world.stands(r"C:\y", cx), nothing);
    passes(RESTS * 10, cx);
    assert!(!world.is_asked());
}

#[gpui_kit::test]
fn each_plugin_has_its_own_mark_on_an_item(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let world = world(cx, &[("none", NONE), ("git", GIT), ("age", AGE)]);
    let calls = world.calls();
    assert_eq!(
        calls.len(),
        2,
        "one has no marks, and the person hasn't agreed to another"
    );
    // They are asked in the order of their names, and stand in that of their folders'.
    calls[1].says("new", cx);
    calls[0].says("old", cx);
    let mut both = world.stands(r"C:\x", cx);
    both.sort();
    assert_eq!(both, ["new", "old"]);
}

#[gpui_kit::test]
fn the_folder_has_a_mark_of_its_own(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let world = git(cx);
    let marks = HashMap::from([(".".to_owned(), mark("main"))]);
    world.call().gives(Ok(Some(marks)), cx);
    let above = world.marks.read_with(cx, |marks, _| {
        let signs = marks.signs(&Location::parse(r"C:\x"));
        let texts = signs.on_the_folder().into_iter().map(|mark| mark.text.clone());
        texts.collect::<Vec<_>>()
    });
    assert_eq!(above, ["main"]);
}

/// The old marks stay until the new ones are there.
#[gpui_kit::test]
fn a_folder_that_changes_is_asked_about_every_two_seconds(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let world = git(cx);
    world.call().says("new", cx);
    for _ in 0..3 {
        world.changes(cx);
        assert!(!world.is_asked());
    }
    passes(RESTS, cx);
    let call = world.call();
    assert_eq!(world.stands(r"C:\x", cx), ["new"]);
    // It changes once more while the code is at it.
    world.changes(cx);
    assert!(!world.is_asked());
    call.says("staged", cx);
    assert_eq!(world.stands(r"C:\x", cx), ["staged"]);
    passes(RESTS, cx);
    world.call().says("staged", cx);
    passes(RESTS, cx);
    assert!(!world.is_asked());
}

/// Bug: of hundreds of videos only the first had a badge. A plugin gives what it has, and goes on
/// ([#234](https://github.com/shadijhade/glint/issues/234)).
#[gpui_kit::test]
fn code_with_more_to_come_is_asked_again_at_once_for_as_long_as_more_comes(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let world = git(cx);
    let some = |names: &[&str]| {
        let marked = names.iter().map(|name| ((*name).to_owned(), mark("720p")));
        Ok(Some(marked.collect()))
    };
    world.call().gives(some(&["a.txt", MORE]), cx);
    assert_eq!(world.stands(r"C:\x", cx), ["720p"], "what there is stands there");
    world.call().gives(some(&["a.txt", "b.txt", MORE]), cx);
    // No more has come: it rests, as after any other answer.
    world.call().gives(some(&["a.txt", "b.txt", MORE]), cx);
    assert!(!world.is_asked());
    passes(RESTS, cx);
    world.call().gives(some(&["a.txt", "b.txt"]), cx);
    passes(RESTS * 10, cx);
    assert!(!world.is_asked(), "that was all");
}

#[gpui_kit::test]
fn code_that_takes_long_rests_long(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let world = git(cx);
    let call = world.call();
    passes(Duration::from_secs(5), cx);
    call.says("new", cx);
    world.changes(cx);
    passes(Duration::from_secs(u64::from(5 * TIMES - 1)), cx);
    assert!(!world.is_asked());
    passes(Duration::from_secs(1), cx);
    assert!(world.is_asked());
}

#[gpui_kit::test]
fn nobody_waits_for_a_folder_that_is_out_of_sight(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let world = git(cx);
    let first = world.call();
    world.goes(r"C:\y", cx);
    assert!(first.sends.is_closed());
    let second = world.call();
    assert_eq!(second.folder, r"C:\y");
    second.says("new", cx);
    world.goes(r"C:\x", cx);
    let again = world.call();
    assert_eq!(again.folder, r"C:\x");
    again.says("old", cx);
    // It has what was said of it before, until the code has looked again.
    world.goes(r"C:\y", cx);
    assert_eq!(world.stands(r"C:\y", cx), ["new"]);
    passes(RESTS, cx);
    world.call().says("staged", cx);
    assert_eq!(world.stands(r"C:\y", cx), ["staged"]);
}

#[gpui_kit::test]
fn both_panes_have_marks_and_a_folder_in_both_is_asked_about_once(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let world = git(cx);
    world.call().says("new", cx);
    world.explorer.update(cx, Explorer::toggle_dual);
    cx.run_until_parked();
    let shown: Vec<Option<String>> = world.explorer.read_with(cx, |explorer, _| {
        let text = |id: TabId| explorer.tab(id).map(|tab| tab.location.text().into_owned());
        explorer.visible_tabs().into_iter().map(text).collect()
    });
    assert_eq!(shown.len(), 2);
    world.goes(r"C:\x", cx);
    assert!(!world.is_asked());
    world.goes(r"C:\y", cx);
    world.call().says("old", cx);
    assert_eq!(world.stands(r"C:\x", cx), ["new"]);
    assert_eq!(world.stands(r"C:\y", cx), ["old"]);
}

#[gpui_kit::test]
fn a_person_who_comes_back_and_a_plugin_that_did_something_have_it_ask_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let world = world(cx, &[("git", GIT), ("age", AGE)]);
    for call in world.calls() {
        call.says("new", cx);
    }
    passes(RESTS, cx);
    cx.update(|cx| has_run("git", cx));
    cx.run_until_parked();
    world.call().says("staged", cx);
    passes(RESTS, cx);
    cx.update(come_back);
    cx.run_until_parked();
    assert_eq!(world.calls().len(), 2);
}

/// Marks that may be wrong are worse than none.
#[gpui_kit::test]
fn a_plugin_that_fails_at_them_says_nothing_until_there_is_a_reason_to_ask_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let world = git(cx);
    world.call().says("new", cx);
    world.changes(cx);
    passes(RESTS, cx);
    world.call().gives(Err(Error::Stopped(Stopped::Late)), cx);
    let nothing: [&str; 0] = [];
    assert_eq!(world.stands(r"C:\x", cx), nothing);
    world.changes(cx);
    passes(RESTS * 10, cx);
    assert!(!world.is_asked(), "it would take as long again");
    cx.update(come_back);
    cx.run_until_parked();
    world.call().says("new", cx);
    assert_eq!(world.stands(r"C:\x", cx), ["new"]);
}

#[gpui_kit::test]
fn the_marks_go_with_their_plugin(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let world = git(cx);
    world.call().says("new", cx);
    world.plugins.loses("git");
    cx.update(look_again);
    cx.run_until_parked();
    let nothing: [&str; 0] = [];
    assert_eq!(world.stands(r"C:\x", cx), nothing);
    world.plugins.has("git", GIT);
    cx.update(look_again);
    cx.run_until_parked();
    assert!(world.is_asked());
}

#[gpui_kit::test]
fn only_folders_on_a_disk_are_asked_about(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let world = git(cx);
    world.call().says("new", cx);
    world.disk.folder(r"C:\x\a.zip", Vec::new());
    for place in ["", "shell:RecycleBinFolder", r"C:\x\a.zip"] {
        world.goes(place, cx);
        assert!(!world.is_asked(), "{place}");
    }
}

/// What a search finds is from many folders.
#[gpui_kit::test]
fn a_search_has_no_marks(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let world = git(cx);
    let call = world.call();
    let searches = |query: &str, cx: &mut TestAppContext| {
        world.explorer.update(cx, |explorer, cx| {
            explorer.run_find(query, &Wider::default(), cx).detach();
        });
        cx.run_until_parked();
    };
    searches("a", cx);
    assert!(call.sends.is_closed());
    assert!(!world.is_asked());
    searches("", cx);
    assert!(world.is_asked());
}

#[gpui_kit::test]
fn what_is_known_of_folders_out_of_sight_has_an_end(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let world = git(cx);
    world.call().says("new", cx);
    for number in 0..=MOST_ANSWERS {
        let path = format!(r"C:\{number}");
        world.disk.folder(&path, vec![file(&path, "a.txt", 10, 1)]);
        world.goes(&path, cx);
        world.call().says("old", cx);
    }
    let count = world.marks.read_with(cx, |marks, _| marks.answers.len());
    assert_eq!(count, MOST_ANSWERS + 1);
    let nothing: [&str; 0] = [];
    assert_eq!(world.stands(r"C:\x", cx), nothing, "it was the first");
}
