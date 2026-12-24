//! What the columns of plugins ask for, and when.

use super::*;
use crate::explorer::NavOptions;
use crate::explorer::fake::{FakeDisk, file, folder};
use crate::persistence;
use crate::plugins::fake::{Asked, Fake, Sends, fake};
use crate::plugins::{come_back, has_run, look_again};
use crate::testing;
use glint_model::entries::{Sort, attr};
use glint_model::location::Location;
use glint_model::plugins::{Agreed, Plugin};
use glint_model::store::AppState;
use gpui_kit::TestAppContext;
use std::collections::BTreeMap;
use std::iter;

/// Any item has a commit, and a PDF its pages.
const GIT: &str = r#"{"name": "Git", "main": "main.js", "columns": [
    {"label": "Commit", "call": "commit"},
    {"label": "Pages", "call": "pages", "kind": "number", "types": ["pdf"]}]}"#;

struct World {
    explorer: Entity<Explorer>,
    columns: Entity<Columns>,
    plugins: Arc<Fake>,
}

/// A call that waits for its answer.
struct Called {
    label: String,
    names: Vec<String>,
    sends: Sends<Cells>,
}

fn commit() -> OfPlugin {
    OfPlugin::new("git", "Commit").expect("neither is empty")
}

/// `C:\x` with this many files and a folder, and `C:\y` with a file. The first is shown, with the column of commits. The
/// person agreed to the plugin if `is_agreed`.
fn world_with(cx: &mut TestAppContext, count: usize, is_agreed: bool) -> World {
    let disk = FakeDisk::new();
    let files = (0..count).map(|n| file(r"C:\x", &format!("{n:03}.txt"), 10, 1));
    disk.folder(r"C:\x", iter::once(folder(r"C:\x", "sub")).chain(files).collect());
    disk.folder(r"C:\y", vec![file(r"C:\y", "a.txt", 10, 1)]);
    let plugins = fake(&[("git", GIT)]);
    let (explorer, columns) = cx.update(|cx| {
        testing::init(cx);
        let app = AppState {
            allowed_plugins: BTreeMap::from_iter(is_agreed.then(agreed)),
            ..AppState::default()
        };
        persistence::init_with(cx, app);
        explorer::init_with(cx, disk.source());
        plugins.install(cx);
        let explorer = explorer::explorer(cx);
        explorer.update(cx, |explorer, cx| {
            explorer.set_columns(vec![ColumnId::Plugin(commit())], cx);
        });
        (explorer, super::super::columns(cx))
    });
    let world = World {
        explorer,
        columns,
        plugins,
    };
    world.goes(r"C:\x", cx);
    world
}

fn world(cx: &mut TestAppContext, count: usize) -> World {
    world_with(cx, count, true)
}

/// What a person agrees to who agrees to all of it.
fn agreed() -> (String, Agreed) {
    let git = Plugin::read("git", GIT).expect("a manifest without a fault");
    (git.id, Agreed::to(&git.may, None))
}

fn words(text: &str) -> Value {
    Value::Text(text.into())
}

impl World {
    fn goes(&self, path: &str, cx: &mut TestAppContext) {
        self.explorer.update(cx, |explorer, cx| {
            explorer.navigate(Location::parse(path), NavOptions::default(), cx);
        });
        cx.run_until_parked();
    }

    /// The items shown, with the name of their list.
    fn shown(&self, cx: &TestAppContext) -> (String, Arc<[FileEntry]>) {
        self.explorer.read_with(cx, |explorer, _| {
            let tab = explorer.active_tab().expect("there is one");
            (tab.view_key(), tab.shared_entries().expect("it is listed"))
        })
    }

    /// The first `count` items are in sight.
    fn sees(&self, count: usize, cx: &mut TestAppContext) {
        let (list, entries) = self.shown(cx);
        self.columns.update(cx, |columns, cx| {
            columns.ask(&list, commit(), &entries[..count], cx);
        });
        cx.run_until_parked();
    }

    /// The list is sorted by the column: its values, once they are there.
    fn sorts(&self, cx: &mut TestAppContext) -> Option<Arc<HashMap<PathBuf, Value>>> {
        let (list, entries) = self.shown(cx);
        let key = SortKey::Plugin(commit());
        self.explorer
            .update(cx, |explorer, cx| explorer.set_sort(Sort { key, desc: false }, cx));
        let values = self.columns.update(cx, |columns, cx| {
            columns.ask_all(&list, commit(), &entries, cx);
            columns.all(&list, commit(), &entries)
        });
        cx.run_until_parked();
        values
    }

    /// What is asked for since this was asked last.
    fn calls(&self) -> Vec<Called> {
        let calls = iter::from_fn(|| self.plugins.next_list());
        let call = |asked| match asked {
            Asked::Columns(labels, paths, sends) => Called {
                label: labels.concat(),
                names: paths.iter().map(|path| testing::name_of(path)).collect(),
                sends,
            },
            Asked::Thumbnail(..) | Asked::Marks(..) | Asked::Search(..) | Asked::Around(..) => {
                panic!("only a column is shown")
            }
        };
        // Nobody waits any more for those that were taken back.
        calls.map(call).filter(|call| !call.sends.is_closed()).collect()
    }

    /// The only call that is asked for.
    fn call(&self) -> Called {
        let mut calls = self.calls();
        assert_eq!(sizes(&calls).len(), 1);
        calls.remove(0)
    }

    /// Has the code say `value` of every item it is asked about, until it is asked no more. The names of them all.
    fn answers_all(&self, value: &str, cx: &mut TestAppContext) -> Vec<String> {
        let mut names = Vec::new();
        loop {
            let calls = self.calls();
            if calls.is_empty() {
                names.sort();
                return names;
            }
            for call in calls {
                names.extend(call.names.iter().cloned());
                call.says(value, cx);
            }
        }
    }

    fn value(&self, name: &str, cx: &TestAppContext) -> Option<Value> {
        let (list, _) = self.shown(cx);
        let path = Path::new(r"C:\x").join(name);
        self.columns
            .read_with(cx, |columns, _| columns.value(&list, commit(), &path).cloned())
    }

    fn stands(&self, cx: &TestAppContext) -> Stands {
        let (list, _) = self.shown(cx);
        self.columns
            .read_with(cx, |columns, cx| columns.stands(&list, commit(), cx))
    }

    /// The file `name` of `C:\x` is this large from now on, for whoever asks for the column.
    fn grows(&self, name: &str, size: u64, cx: &mut TestAppContext) {
        let (list, entries) = self.shown(cx);
        let entry = entries.iter().find(|entry| entry.name == name).expect("it is listed");
        let entry = FileEntry { size, ..entry.clone() };
        self.columns
            .update(cx, |columns, cx| columns.ask(&list, commit(), [&entry], cx));
        cx.run_until_parked();
    }
}

impl Called {
    /// Says `value` of every item.
    fn says(self, value: &str, cx: &mut TestAppContext) {
        let values = self.names.iter().map(|_| vec![words(value)]).collect();
        self.gives(Ok(Some(values)), cx);
    }

    fn gives(self, answer: Result<Cells, Error>, cx: &mut TestAppContext) {
        assert!(self.sends.try_send(answer).is_ok(), "it is waited for");
        cx.run_until_parked();
    }
}

fn sizes(calls: &[Called]) -> Vec<usize> {
    calls.iter().map(|call| call.names.len()).collect()
}

fn passes(time: Duration, cx: &mut TestAppContext) {
    cx.executor().advance_clock(time);
    cx.run_until_parked();
}

#[gpui_kit::test]
fn the_rows_in_sight_are_asked_about_once(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let w = world(cx, 30);
    w.sees(20, cx);
    let calls = w.calls();
    assert_eq!(sizes(&calls), [8, 8, 4]);
    assert_eq!(calls[0].label, "Commit");
    assert_eq!(calls[0].names[..3], ["sub", "000.txt", "001.txt"]);
    assert_eq!(w.value("000.txt", cx), None);
    w.sees(20, cx);
    assert_eq!(sizes(&w.calls()), [0; 0], "they are asked about already");
    for call in calls {
        call.says("first", cx);
    }
    assert_eq!(w.value("000.txt", cx), Some(words("first")));
    w.sees(20, cx);
    assert_eq!(sizes(&w.calls()), [0; 0]);
    w.sees(22, cx);
    assert_eq!(w.call().names, ["019.txt", "020.txt"]);
}

/// Someone who scrolls quickly sees many rows that they don't stop at.
#[gpui_kit::test]
fn rows_that_are_out_of_sight_before_their_turn_are_left_out(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let w = world(cx, 100);
    w.sees(60, cx);
    let calls = w.calls();
    assert_eq!(sizes(&calls), [8, 8, 8]);
    let (list, entries) = w.shown(cx);
    w.columns.update(cx, |columns, cx| {
        columns.ask(&list, commit(), &entries[90..], cx);
    });
    let mut names: Vec<String> = calls.iter().flat_map(|call| call.names.clone()).collect();
    for call in calls {
        call.says("first", cx);
    }
    names.extend(w.answers_all("first", cx));
    assert_eq!(names.len(), 24 + 11);
    assert!(names.contains(&"099.txt".to_owned()) && !names.contains(&"050.txt".to_owned()));
}

#[gpui_kit::test]
fn quick_code_is_asked_about_more_items_at_a_time_and_slow_code_about_fewer(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let w = world(cx, 2000);
    assert_eq!(w.sorts(cx), None);
    for expected in [[8, 8, 8], [16, 32, 64], [128, 256, 256]] {
        let calls = w.calls();
        assert_eq!(sizes(&calls), expected);
        for call in calls {
            call.says("first", cx);
        }
    }
    let mut calls = w.calls();
    assert_eq!(sizes(&calls), [256, 256, 256]);
    passes(SLOW + Duration::from_millis(1), cx);
    calls.remove(0).says("first", cx);
    assert_eq!(w.call().names.len(), 128);
}

#[gpui_kit::test]
fn an_item_that_changed_is_asked_about_again_and_has_what_it_had_until_then(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let w = world(cx, 3);
    w.sees(4, cx);
    w.call().says("first", cx);
    w.grows("001.txt", 11, cx);
    assert_eq!(w.value("001.txt", cx), Some(words("first")));
    let call = w.call();
    assert_eq!(call.names, ["001.txt"]);
    call.says("second", cx);
    assert_eq!(w.value("001.txt", cx), Some(words("second")));
    assert_eq!(w.value("002.txt", cx), Some(words("first")));
}

#[gpui_kit::test]
fn a_sort_has_every_value_or_none(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let w = world(cx, 40);
    w.sees(2, cx);
    assert_eq!(w.answers_all("first", cx), ["000.txt", "sub"]);
    assert_eq!(w.sorts(cx), None);
    assert_eq!(w.stands(cx), Stands::Well);
    passes(LATE, cx);
    assert_eq!(w.stands(cx), Stands::Reads);
    assert_eq!(w.answers_all("first", cx).len(), 39, "those in sight are there already");
    assert_eq!(w.stands(cx), Stands::Well);
    let values = w.sorts(cx).expect("all are there");
    assert_eq!(values.len(), 41);
    assert!(Arc::ptr_eq(&values, &w.sorts(cx).expect("they still are")));
}

/// A commit changes what is said of a file, and not the file.
#[gpui_kit::test]
fn all_is_asked_for_again_once_the_plugin_has_done_something(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let w = world(cx, 40);
    w.sorts(cx);
    w.answers_all("first", cx);
    let before = w.sorts(cx).expect("all are there");
    cx.update(|cx| has_run("another", cx));
    w.sees(2, cx);
    assert!(w.sorts(cx).is_some() && w.calls().is_empty(), "it wasn't this one");
    cx.update(|cx| has_run("git", cx));
    assert_eq!(w.sorts(cx), None);
    assert_eq!(w.value("000.txt", cx), Some(words("first")));
    assert_eq!(w.answers_all("first", cx).len(), 41);
    let same = w.sorts(cx).expect("all are there");
    assert!(Arc::ptr_eq(&before, &same), "nothing has changed");
}

/// The person comes back from a terminal: only what is in sight is looked at, unless that has changed.
#[gpui_kit::test]
fn a_person_who_comes_back_sees_what_is_new(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let w = world(cx, 40);
    w.sorts(cx);
    w.answers_all("first", cx);
    cx.update(come_back);
    w.sees(5, cx);
    assert_eq!(w.answers_all("first", cx).len(), 5);
    assert!(w.sorts(cx).is_some() && w.calls().is_empty());
    cx.update(come_back);
    w.sees(5, cx);
    w.call().says("second", cx);
    assert_eq!(w.sorts(cx), None);
    assert_eq!(w.answers_all("second", cx).len(), 36, "the others can have changed too");
    let values = w.sorts(cx).expect("all are there");
    assert!(values.values().all(|value| *value == words("second")));
}

/// What was asked before the plugin did something can be answered after what was asked then.
#[gpui_kit::test]
fn the_answer_to_an_earlier_question_doesnt_take_the_place_of_a_later_one(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let w = world(cx, 1);
    w.sees(1, cx);
    let earlier = w.call();
    cx.update(|cx| has_run("git", cx));
    w.sees(1, cx);
    w.call().says("second", cx);
    earlier.says("first", cx);
    assert_eq!(w.value("sub", cx), Some(words("second")));
}

#[gpui_kit::test]
fn code_that_gives_no_answer_is_asked_once_more(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let w = world(cx, 100);
    w.sorts(cx);
    for call in w.calls() {
        call.says("first", cx);
    }
    let mut calls = w.calls();
    assert_eq!(sizes(&calls), [16, 32, 29], "as the first three were quick");
    calls.remove(1).gives(Err(Error::Stopped(Stopped::Late)), cx);
    assert!(calls.iter().all(|call| call.sends.is_closed()), "it is asked anew");
    let mut calls = w.calls();
    assert_eq!(sizes(&calls), [8, 8, 8]);
    assert_eq!(w.stands(cx), Stands::Well);
    calls.remove(0).says("first", cx);
    let next = w.call();
    assert_eq!(next.names.len(), 8, "it stays so");
    calls.remove(0).gives(Err(Error::Stopped(Stopped::Late)), cx);
    assert!(next.sends.is_closed());
    assert_eq!(
        w.stands(cx),
        Stands::Fails("The plugin took too long to answer.".into())
    );
    assert_eq!(sizes(&w.calls()), [0; 0]);
    assert_eq!(w.value("000.txt", cx), Some(words("first")), "what it has stays");
    w.sees(5, cx);
    w.grows("000.txt", 11, cx);
    assert_eq!(sizes(&w.calls()), [0; 0]);
    cx.update(come_back);
    assert_eq!(w.stands(cx), Stands::Well);
    w.sees(5, cx);
    assert!(!w.calls().is_empty(), "it can work again");
}

#[gpui_kit::test]
fn nothing_runs_before_the_person_agreed(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let w = world_with(cx, 3, false);
    w.sees(4, cx);
    assert_eq!(w.sorts(cx), None);
    assert_eq!(sizes(&w.calls()), [0; 0]);
    assert_eq!(w.stands(cx), Stands::Asks);
    cx.update(|cx| {
        persistence::update_app(cx, |app| app.allowed_plugins.extend([agreed()]));
        look_again(cx);
    });
    assert_eq!(w.stands(cx), Stands::Well);
    w.sees(4, cx);
    w.call().gives(Ok(None), cx);
    assert_eq!(w.stands(cx), Stands::Asks, "its files are others than those agreed to");
}

#[gpui_kit::test]
fn a_list_that_nobody_sees_is_asked_about_no_more(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let w = world(cx, 30);
    w.sees(20, cx);
    let calls = w.calls();
    w.goes(r"C:\y", cx);
    assert!(calls.iter().all(|call| call.sends.is_closed()));
    w.goes(r"C:\x", cx);
    w.sees(20, cx);
    let calls = w.calls();
    assert_eq!(sizes(&calls), [8, 8, 4]);
    w.explorer
        .update(cx, |explorer, cx| explorer.set_columns(Vec::new(), cx));
    cx.run_until_parked();
    assert!(calls.iter().all(|call| call.sends.is_closed()), "the column is hidden");
}

/// While much is copied into a folder it is listed again and again.
#[gpui_kit::test]
fn a_folder_that_changes_all_the_time_is_asked_about_every_two_seconds(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let w = world(cx, 3);
    w.sees(4, cx);
    w.answers_all("first", cx);
    let changes = |cx: &mut TestAppContext| {
        w.explorer.update(cx, |explorer, cx| explorer.reload(None, cx)).detach();
        cx.run_until_parked();
        w.sees(4, cx);
        w.answers_all("first", cx).len()
    };
    passes(RESTS, cx);
    assert_eq!(changes(cx), 4);
    assert_eq!(changes(cx) + changes(cx), 0, "it was asked about a moment ago");
    passes(RESTS, cx);
    w.sees(4, cx);
    assert_eq!(w.answers_all("first", cx).len(), 4, "once for both of them");
}

#[gpui_kit::test]
fn only_what_the_column_can_have_something_for_is_asked_about(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let w = world(cx, 1);
    let pages = OfPlugin::new("git", "Pages").expect("neither is empty");
    let entry = |name: &str, attrs| FileEntry {
        attrs,
        ..file(r"C:\x", name, 10, 1)
    };
    let entries = [
        entry("a.pdf", 0),
        entry("a.txt", 0),
        entry("archived.pdf", attr::IN_ARCHIVE),
        entry("recycled.pdf", attr::RECYCLED),
        folder(r"C:\x", "folder.pdf"),
    ];
    let (list, _) = w.shown(cx);
    w.columns
        .update(cx, |columns, cx| columns.ask(&list, pages, &entries, cx));
    let call = w.call();
    assert_eq!((&*call.label, &call.names[..]), ("Pages", &["a.pdf".to_owned()][..]));
}
