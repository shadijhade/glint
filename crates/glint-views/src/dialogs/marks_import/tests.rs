use super::backend::Backend;
use super::happened::open_what_happened;
use super::run::undo_step;
use super::words::Digest;
use super::words::{Outcome, became_words, ended_words, notice_words, notice_words_for, outcome};
use super::{ImportDialog, open_with, show_dialog};
use crate::dialogs::action_run::{CoreError, Fut};
use crate::explorer::fake::{FakeDisk, folder};
use crate::explorer::tags;
use crate::explorer::{Explorer, FakeUndoRunner, NavOptions};
use crate::explorer::{UndoAction, UndoWhat};
use crate::kit::prelude::*;
use crate::testing::{self, Host};
use crate::{explorer, i18n, notices, state};
use glint_core::host::ipc::Channel;
use glint_core::marks::Planned;
use glint_core::marks::apply::Forgot;
use glint_core::marks::apply::apply_labels;
use glint_core::marks::import::{Became, Has};
use glint_core::marks::{At, ImportOptions, ImportPlan, ImportReport, LabelPlan, Progress};
use glint_model::format::format_date;
use glint_model::location::Location;
use glint_model::marks::Marks;
use glint_model::marks::{Label, MAX_LABELS, Meet, NotMarked, XyExtra, XyKind};
use glint_win::window::Hwnd;
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{AppContext as _, TestAppContext, VisualTestContext};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::Mutex;
use std::time::Duration;

type Answer = Box<dyn Fn(&ImportOptions) -> Result<ImportPlan, CoreError> + Send + Sync>;

/// A backend that answers plans made by hand, writes down what it was asked, and can fail.
struct Fake {
    answer: Answer,
    /// A plan that never arrives (the dialog stays on Reading).
    never: bool,
    file: Option<String>,
    folder: Option<String>,
    report: Mutex<Result<ImportReport, CoreError>>,
    /// Holds `apply`'s answer until the test sends on its other end.
    gate: Mutex<Option<async_channel::Receiver<()>>>,
    asked: Mutex<Vec<(String, ImportOptions)>>,
    applied: Mutex<Vec<ImportPlan>>,
    picked: Mutex<Vec<&'static str>>,
}

impl Fake {
    fn new(answer: impl Fn(&ImportOptions) -> Result<ImportPlan, CoreError> + Send + Sync + 'static) -> Self {
        Fake {
            answer: Box::new(answer),
            never: false,
            file: None,
            folder: None,
            report: Mutex::new(Ok(ImportReport::default())),
            gate: Mutex::new(None),
            asked: Mutex::new(Vec::new()),
            applied: Mutex::new(Vec::new()),
            picked: Mutex::new(Vec::new()),
        }
    }

    fn of(plan: ImportPlan) -> Arc<Self> {
        Arc::new(Fake::new(move |_| Ok(plan.clone())))
    }

    fn asked(&self) -> Vec<(String, ImportOptions)> {
        self.asked.lock().map(|a| a.clone()).unwrap_or_default()
    }

    fn applied(&self) -> Vec<ImportPlan> {
        self.applied.lock().map(|a| a.clone()).unwrap_or_default()
    }

    fn picked(&self) -> Vec<&'static str> {
        self.picked.lock().map(|p| p.clone()).unwrap_or_default()
    }
}

impl Backend for Fake {
    fn pick(&self, _: Option<Hwnd>) -> Fut<Option<String>, CoreError> {
        if let Ok(mut picked) = self.picked.lock() {
            picked.push("file");
        }
        let file = self.file.clone();
        Box::pin(async move { Ok(file) })
    }

    fn pick_folder(&self, _: Option<Hwnd>) -> Fut<Option<String>, CoreError> {
        if let Ok(mut picked) = self.picked.lock() {
            picked.push("folder");
        }
        let folder = self.folder.clone();
        Box::pin(async move { Ok(folder) })
    }

    fn plan(&self, source: String, options: ImportOptions) -> Fut<ImportPlan, CoreError> {
        let answer = (self.answer)(&options);
        if let Ok(mut asked) = self.asked.lock() {
            asked.push((source, options));
        }
        if self.never {
            return Box::pin(std::future::pending());
        }
        Box::pin(async move { answer })
    }

    fn apply(&self, plan: ImportPlan, progress: Channel<Progress>) -> Fut<ImportReport, CoreError> {
        if let Ok(mut applied) = self.applied.lock() {
            applied.push(plan);
        }
        let _ = progress.send(Progress { done: 1, total: 2 });
        let report = self
            .report
            .lock()
            .map_or_else(|_| Err(CoreError::failed("poisoned")), |r| r.clone());
        let gate = self.gate.lock().ok().and_then(|mut gate| gate.take());
        Box::pin(async move {
            if let Some(gate) = gate {
                gate.recv().await.ok();
            }
            report
        })
    }
}

const A: &str = "C:\\a\\a.txt";
const B: &str = "C:\\a\\b.txt";
/// Where an import's journal is, as core's report says it.
const JOURNAL: &str = "C:\\Users\\me\\AppData\\Roaming\\Glint\\imports\\1700000000000.jsonl";
const WHEN: i64 = 1_700_000_000_000;

fn marked(label: Option<&str>, tags: &[&str], comment: Option<&str>) -> Marks {
    Marks {
        label: label.map(String::from),
        tags: tags.iter().map(|t| (*t).to_string()).collect(),
        comment: comment.map(String::from),
    }
}

fn item(path: &str, at: At, gets: Marks, has: Option<Marks>) -> Planned {
    Planned {
        path: path.to_string(),
        at,
        gets,
        has: has.map_or(Has::Nothing, Has::Marks),
    }
}

fn label(name: &str, to: &str) -> LabelPlan {
    LabelPlan {
        name: name.to_string(),
        color: 0x00FC_7268,
        to: to.to_string(),
        new: false,
        takes_name: false,
    }
}

fn plan(source: &str, version: u32, items: Vec<Planned>) -> ImportPlan {
    ImportPlan {
        source: source.to_string(),
        version,
        changed: WHEN,
        items,
        ..ImportPlan::default()
    }
}

fn two_items() -> Vec<Planned> {
    vec![
        item(A, At::Here, marked(Some("Red"), &["x"], None), None),
        item(B, At::Here, marked(None, &["y"], Some("note")), None),
    ]
}

fn settle(cx: &mut VisualTestContext, done: impl FnMut(&mut VisualTestContext) -> bool) {
    testing::settle(cx, "the import dialog in the state the test waits for", done);
}

struct Rig {
    visual: VisualTestContext,
    view: Entity<ImportDialog>,
    explorer: Option<Entity<Explorer>>,
    runner: Option<Arc<FakeUndoRunner>>,
    changed: Rc<RefCell<Vec<tags::TagsChanged>>>,
    _heard: Subscription,
    _disk: Option<FakeDisk>,
}

/// A window with the dialog layer, the dialog open on `source` (and read), the hub's events heard and, when asked
/// for, an explorer on a fake disk with a fake undo runner.
fn rig(cx: &mut TestAppContext, fake: &Arc<Fake>, source: &str, with_explorer: bool) -> Rig {
    cx.update(testing::init);
    let disk = with_explorer.then(FakeDisk::new);
    let (explorer, runner) = match &disk {
        Some(disk) => {
            disk.folder("C:\\", vec![folder("C:\\", "a")]);
            disk.folder("C:\\a", vec![]);
            let runner = cx.update(FakeUndoRunner::install);
            cx.update(|cx| explorer::init_with(cx, disk.source()));
            let explorer = cx.update(|cx| explorer::explorer(cx));
            let task = explorer.update(cx, |e, cx| {
                e.navigate_task(Location::from_path("C:\\a"), NavOptions::default(), cx)
            });
            cx.foreground_executor().block_test(task);
            cx.run_until_parked();
            (Some(explorer), Some(runner))
        }
        None => (None, None),
    };
    let mut visual = testing::open_window(cx, |_, cx| cx.new(|_| Host)).0;
    let backend: Arc<dyn Backend> = fake.clone();
    let source = source.to_string();
    let view = visual.update(|window, cx| show_dialog(window, cx, source, backend));
    let changed: Rc<RefCell<Vec<tags::TagsChanged>>> = Rc::default();
    let heard = changed.clone();
    let subscription = visual.update(|_, cx| {
        let hub = tags::hub(cx);
        cx.subscribe(&hub, move |_, event: &tags::TagsChanged, _| {
            heard.borrow_mut().push(event.clone());
        })
    });
    if !fake.never {
        settle(&mut visual, |cx| view.read_with(cx, |view, _| !view.is_busy()));
    }
    Rig {
        visual,
        view,
        explorer,
        runner,
        changed,
        _heard: subscription,
        _disk: disk,
    }
}

impl Rig {
    fn has(&mut self, label: &str) -> bool {
        testing::has(&mut self.visual, label)
    }

    fn click(&mut self, id: impl Into<ElementId>) {
        testing::click(&mut self.visual, id);
    }

    fn press(&mut self, key: &str) {
        testing::press(&mut self.visual, key);
    }

    /// Waits until no plan is on its way.
    fn read(&mut self) {
        let view = self.view.clone();
        settle(&mut self.visual, |cx| view.read_with(cx, |view, _| !view.is_busy()));
    }

    fn is_open(&mut self) -> bool {
        self.visual.update(WindowExt::has_active_dialog)
    }

    fn line(&mut self) -> Option<String> {
        self.view
            .read_with(&self.visual, |view, _| view.source_line().map(|l| l.to_string()))
    }

    fn next_undo(&mut self) -> Option<UndoWhat> {
        let explorer = self.explorer.clone()?;
        explorer.read_with(&self.visual, |e, _| e.next_undo().map(|(_, what)| what.clone()))
    }
}

fn when() -> String {
    format_date(WHEN, None, i18n::language())
}

#[gpui_kit::test]
fn while_the_plan_is_read_the_dialog_says_reading_and_nothing_else(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut fake = Fake::new(|_| Ok(ImportPlan::default()));
    fake.never = true;
    let fake = Arc::new(fake);
    let mut rig = rig(cx, &fake, "C:\\x\\tag.dat", false);
    assert!(rig.has("Reading…"));
    assert!(!rig.has("Import"), "no buttons, no numbers yet");
    assert!(rig.line().is_none());
    assert_eq!(fake.asked().len(), 1);
}

#[gpui_kit::test]
fn the_sources_line_has_the_numbers_of_the_plan_and_a_glint_export_has_no_version(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let items: Vec<Planned> = (0..1284)
        .map(|i| {
            let comment = (i < 412).then(|| "note".to_string());
            let gets = Marks {
                label: None,
                tags: vec![format!("t{}", i % 93)],
                comment,
            };
            item(&format!("C:\\a\\{i}.txt"), At::Here, gets, None)
        })
        .collect();
    let mut xy = plan("C:\\x\\tag.dat", 5, items.clone());
    xy.labels = (0..7).map(|i| label(&format!("L{i}"), "Red")).collect();
    xy.extras = ["a", "b", "c"]
        .iter()
        .map(|c| XyExtra {
            caption: (*c).to_string(),
            kind: XyKind::Text,
        })
        .collect();
    let mut rig1 = rig(cx, &Fake::of(xy), "C:\\x\\tag.dat", false);
    let expected = format!(
        "tag.dat, version 5, changed {} · 1,284 items · 7 labels · 93 tags · 412 comments · 3 extra columns",
        when()
    );
    assert_eq!(rig1.line().as_deref(), Some(expected.as_str()));
    assert!(rig1.has(&expected));
    assert!(!rig1.has("A newer format than Glint knows: read by the same rules"));
    drop(rig1);

    let mut export = plan("C:\\x\\e.jsonl", 0, items.clone());
    export.labels = vec![label("Red", "Red")];
    let mut rig2 = rig(cx, &Fake::of(export), "C:\\x\\e.jsonl", false);
    let expected = format!(
        "e.jsonl, changed {} · 1,284 items · 1 label · 93 tags · 412 comments",
        when()
    );
    assert_eq!(rig2.line().as_deref(), Some(expected.as_str()));
    // The facts are set apart by the separators the language words, not by a ", " and " · " written in the code.
    {
        use crate::i18n::{Separator, join};
        use glint_model::format::plural;
        use glint_model::i18n::{Language, speaking};
        let apart = speaking(Language::Pseudo, || {
            let head = join(
                &[
                    "e.jsonl".to_string(),
                    crate::t!("changed {when}", when = when()).to_string(),
                ],
                Separator::Comma,
            );
            join(
                &[
                    head,
                    plural(1284, "item"),
                    plural(1, "label"),
                    plural(93, "tag"),
                    plural(412, "comment"),
                ],
                Separator::Dot,
            )
        });
        assert_eq!(
            speaking(Language::Pseudo, || rig2.line()).as_deref(),
            Some(apart.as_str())
        );
    }
    drop(rig2);

    let newer = plan("C:\\x\\tag.dat", 6, items);
    let mut rig3 = rig(cx, &Fake::of(newer), "C:\\x\\tag.dat", false);
    assert!(rig3.has("A newer format than Glint knows: read by the same rules"));
    assert!(rig3.line().is_some_and(|l| l.contains("version 6")));
}

#[gpui_kit::test]
fn each_label_says_what_it_becomes_and_pointing_one_at_another_plans_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut p = plan("C:\\x\\tag.dat", 5, two_items());
    let mut chinese = label("红色", "Red");
    chinese.takes_name = true;
    let mut teal = label("Teal", "Teal");
    teal.new = true;
    p.labels = vec![label("Grey", "Gray"), chinese, teal, label("Odd", "")];
    let fake = Fake::of(p);
    let mut rig = rig(cx, &fake, "C:\\x\\tag.dat", false);
    assert!(rig.has("Grey: is Gray"));
    assert!(rig.has("红色: is Red, which Glint will then call 红色"));
    assert!(rig.has("Teal: New label"));
    assert!(rig.has("Odd: comes in as a tag"));
    assert!(!rig.has("Blue"), "the choices are closed until a row is pressed");
    rig.click(("marks-import-label", 1usize));
    assert!(rig.has("Blue") && rig.has("New label") && rig.has("As a tag"));
    // Blue is the fifth of Glint's seven labels.
    rig.click(("marks-import-choice", MAX_LABELS + 2 + 4));
    rig.read();
    let asked = fake.asked();
    assert_eq!(asked.len(), 2);
    assert_eq!(asked[1].1.labels, [("红色".to_string(), "Blue".to_string())]);
    assert!(!rig.has("Blue"), "choosing closes the choices");
    // As a tag points it at none.
    rig.click(("marks-import-label", 3usize));
    rig.click(("marks-import-choice", 3 * (MAX_LABELS + 2) + MAX_LABELS + 1));
    rig.read();
    let last = fake.asked().pop().expect("asked again").1;
    assert_eq!(
        last.labels,
        [
            ("红色".to_string(), "Blue".to_string()),
            ("Odd".to_string(), String::new())
        ]
    );
}

#[gpui_kit::test]
fn the_extra_columns_say_what_they_become_and_their_switch_plans_again_without_them(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let extra = |caption: &str, kind| XyExtra {
        caption: caption.to_string(),
        kind,
    };
    let extras = vec![
        extra("Reviewed", XyKind::Checkbox),
        extra("Stars", XyKind::Rating),
        extra("Notes", XyKind::Text),
        extra("Pic", XyKind::Icon),
    ];
    let fake = Arc::new(Fake::new(move |options| {
        let mut p = plan("C:\\x\\tag.dat", 5, two_items());
        // A plan made without extras may not list them.
        if options.extras {
            p.extras = extras.clone();
        }
        Ok(p)
    }));
    let mut rig = rig(cx, &fake, "C:\\x\\tag.dat", false);
    assert!(rig.has("Reviewed: becomes the tag Reviewed"));
    assert!(rig.has("Stars: becomes tags like Stars: 4"));
    assert!(rig.has("Notes: becomes a line of the comment"));
    assert!(rig.has("Pic: left out"));
    assert!(rig.has("Bring extra columns in"));
    assert!(fake.asked()[0].1.extras, "on to begin with");
    rig.click("marks-import-extras-on");
    rig.read();
    assert!(!fake.asked()[1].1.extras);
    assert!(rig.has("Bring extra columns in"), "the switch stays to bring them back");

    let none = Fake::of(plan("C:\\x\\tag.dat", 5, two_items()));
    let mut bare = rig_again(cx, &none);
    assert!(!bare.has("Extra columns") && !bare.has("Bring extra columns in"));
}

/// Another dialog in a new window (the app's globals are set up already).
fn rig_again(cx: &mut TestAppContext, fake: &Arc<Fake>) -> Rig {
    rig(cx, fake, "C:\\x\\tag.dat", false)
}

#[gpui_kit::test]
fn only_the_outcomes_that_have_items_are_drawn_and_replace_plans_again_with_meet_replace(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let items = vec![
        item(A, At::Here, marked(Some("Red"), &[], None), None),
        item(
            B,
            At::Here,
            marked(Some("Blue"), &[], None),
            Some(marked(Some("Green"), &[], None)),
        ),
        item("D:\\x\\c.txt", At::Away, marked(Some("Red"), &[], None), None),
        item("E:\\x\\d.txt", At::Away, marked(Some("Red"), &[], None), None),
    ];
    let fake = Fake::of(plan("C:\\x\\tag.dat", 5, items));
    let mut rig = rig(cx, &fake, "C:\\x\\tag.dat", false);
    assert!(rig.has("2 Here"));
    assert!(rig.has("2 On a drive that is not connected: they wait"));
    assert!(rig.has("1 Already marked in Glint"));
    assert!(!rig.has("1 Moved since: found where they are now"));
    assert!(!rig.has("1 Not found: they wait"));
    rig.visual.update(|window, cx| {
        window.render_frame(cx);
        let away = window.find("marks-import-away");
        assert!(away.label().is_some());
    });
    assert!(rig.has("Fill what is empty") && rig.has("The file's marks replace Glint's"));
    assert_eq!(fake.asked()[0].1.meet, Meet::Fill);
    rig.click("marks-import-replace");
    rig.read();
    assert_eq!(fake.asked()[1].1.meet, Meet::Replace);
}

#[test]
fn import_is_off_while_nothing_would_change() {
    let has = marked(Some("Green"), &["x"], Some("mine"));
    let gets = marked(Some("Blue"), &["x"], Some("theirs"));
    let same = plan(
        "C:\\x\\tag.dat",
        5,
        vec![item(
            A,
            At::Here,
            gets.clone(),
            Some(marked(Some("Blue"), &["x"], Some("theirs"))),
        )],
    );
    assert!(!Digest::of(&same, Meet::Fill).changes);
    let differs = plan("C:\\x\\tag.dat", 5, vec![item(A, At::Here, gets, Some(has))]);
    // Fill keeps the label and the comment of Glint's and adds no new tag: nothing to do. Replace changes both.
    assert!(!Digest::of(&differs, Meet::Fill).changes);
    assert!(Digest::of(&differs, Meet::Replace).changes);
    let waiting = plan(
        "C:\\x\\tag.dat",
        5,
        vec![item(A, At::Missing, marked(Some("Red"), &[], None), None)],
    );
    assert!(
        Digest::of(&waiting, Meet::Fill).changes,
        "items that wait are written to the ledger"
    );
    let nothing = plan("C:\\x\\tag.dat", 5, vec![item(A, At::Here, Marks::default(), None)]);
    assert!(!Digest::of(&nothing, Meet::Fill).changes);
}

#[gpui_kit::test]
fn when_xyplorer_cannot_be_told_the_dialog_asks_for_its_folder_and_plans_again_with_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut fake = Fake::new(|options| {
        let mut p = plan("C:\\x\\tag.dat", 5, two_items());
        p.needs_base = options.base.is_none();
        Ok(p)
    });
    fake.folder = Some("C:\\Apps\\XYplorer".to_string());
    let fake = Arc::new(fake);
    let mut rig = rig(cx, &fake, "C:\\x\\tag.dat", false);
    assert!(rig.has("Glint couldn't tell where XYplorer is"));
    rig.click("marks-import-base");
    rig.read();
    assert_eq!(fake.picked(), ["folder"]);
    assert_eq!(fake.asked()[1].1.base.as_deref(), Some("C:\\Apps\\XYplorer"));
    assert!(
        !rig.has("Glint couldn't tell where XYplorer is"),
        "answered, so not asked again"
    );
}

#[gpui_kit::test]
fn import_asks_apply_once_with_the_plan_shown_then_says_tags_changed_remembers_one_undo_step_and_offers_both(
    cx: &mut TestAppContext,
) {
    let _guard = testing::lock();
    let p = plan("C:\\x\\tag.dat", 5, two_items());
    let fake = Fake::of(p.clone());
    let report = ImportReport {
        marked: 2,
        waiting: 61,
        missing: 33,
        befores: vec![
            (A.to_string(), Marks::default()),
            (B.to_string(), marked(Some("Red"), &[], None)),
        ],
        items: vec![(A.to_string(), Became::Marked), (B.to_string(), Became::Marked)],
        journal: Some(JOURNAL.to_string()),
        ..ImportReport::default()
    };
    if let Ok(mut r) = fake.report.lock() {
        *r = Ok(report.clone());
    }
    let mut rig = rig(cx, &fake, "C:\\x\\tag.dat", true);
    rig.click("marks-import-apply");
    let heard = rig.changed.clone();
    let applied = fake.clone();
    settle(&mut rig.visual, |_| {
        !heard.borrow().is_empty() && !applied.applied().is_empty()
    });
    assert_eq!(fake.applied(), [p]);
    assert_eq!(
        rig.changed.borrow().as_slice(),
        [tags::TagsChanged {
            paths: vec![A.to_string(), B.to_string()]
        }]
    );
    assert!(!rig.is_open(), "Import closes the dialog");
    assert_eq!(rig.next_undo(), Some(UndoWhat::Import(2)));
    assert_eq!(notice_words(&report), "Marked 2 · 61 waiting · 33 not found");
    assert!(rig.has("Undo") && rig.has("What happened"), "the notice offers both");
    // The step takes the import back through its journal, as Settings' take back does. It put the befores back
    // whatever the items held since, and left the journal for Settings to put them back again.
    undo_it(&mut rig);
    let runner = rig.runner.clone().expect("a runner");
    assert_eq!(runner.imports_taken_back(), [PathBuf::from(JOURNAL)]);
    assert!(runner.marks_put().is_empty(), "{:?}", runner.marks_put());
}

#[test]
fn the_notice_leaves_out_what_is_nothing_and_says_when_all_of_it_is() {
    let only = |marked, waiting, missing| ImportReport {
        marked,
        waiting,
        missing,
        ..ImportReport::default()
    };
    assert_eq!(notice_words(&only(1190, 0, 33)), "Marked 1,190 · 33 not found");
    assert_eq!(notice_words(&only(0, 5, 0)), "5 waiting");
    assert_eq!(
        notice_words(&only(0, 0, 0)),
        "Nothing to bring in: everything is marked already"
    );
}

/// What became of an item whose write Windows refused.
fn refused(at: &str) -> (String, Became) {
    let why = NotMarked::Streams {
        kind: std::io::ErrorKind::PermissionDenied,
        message: "Access is denied.".to_string(),
    };
    let at = at.to_string();
    (at.clone(), Became::NotMarked { at, why })
}

/// Items whose marks couldn't be changed are counted beside what came in. An import that follows XYplorer and
/// marked nothing says its failures, not that Glint follows.
#[test]
fn the_notice_counts_the_items_that_couldnt_be_marked() {
    let partly = ImportReport {
        marked: 5,
        items: vec![refused(A), refused(B), refused("C:\\a\\c.txt")],
        ..ImportReport::default()
    };
    assert_eq!(notice_words(&partly), "Marked 5 · 3 couldn't be marked");
    let failed = ImportReport {
        items: vec![refused(A), refused(B)],
        ..ImportReport::default()
    };
    assert_eq!(notice_words(&failed), "2 couldn't be marked");
    assert_eq!(notice_words_for(&failed, true), "2 couldn't be marked");
}

/// What Glint couldn't use of what it remembered of earlier imports is said with the notice, so the person knows
/// this import brought in everything the source has. It was only noted in the crash log.
#[test]
fn the_notice_says_when_what_glint_remembered_couldnt_be_used() {
    let damaged = ImportReport {
        marked: 2,
        forgot: Some(Forgot::MovedAside),
        ..ImportReport::default()
    };
    assert_eq!(
        notice_words_for(&damaged, false),
        "Marked 2 \u{b7} What Glint remembered of earlier imports was damaged, so this one brings in everything the \
         source has"
    );
    let unreadable = ImportReport {
        forgot: Some(Forgot::Unreadable),
        ..ImportReport::default()
    };
    assert_eq!(
        notice_words_for(&unreadable, false),
        "Glint couldn't read what it remembered of earlier imports, so this one brings in everything the source has"
    );
    // Following says what it is and what it couldn't remember.
    assert_eq!(
        notice_words_for(&unreadable, true),
        "Glint follows XYplorer: what you mark there shows here when Glint comes to the front \u{b7} Glint couldn't \
         read what it remembered of earlier imports, so this one brings in everything the source has"
    );
}

/// The notice is a warning when some items couldn't be marked and an error when nothing else came in.
#[test]
fn the_notice_warns_when_some_items_failed_and_is_an_error_when_all_did() {
    let report = |marked, waiting, failed: &[&str]| ImportReport {
        marked,
        waiting,
        items: failed.iter().map(|at| refused(at)).collect(),
        ..ImportReport::default()
    };
    assert_eq!(outcome(&report(5, 0, &[])), Outcome::Done);
    assert_eq!(outcome(&report(0, 0, &[])), Outcome::Done);
    assert_eq!(outcome(&report(5, 0, &[A])), Outcome::Partly);
    assert_eq!(outcome(&report(0, 2, &[A])), Outcome::Partly);
    assert_eq!(outcome(&report(0, 0, &[A, B])), Outcome::Failed);
}

/// It has no Undo, and its What happened is the way to see what failed.
#[gpui_kit::test]
fn the_notice_of_an_import_that_failed_stays_when_ctrl_z_takes_back_something_else(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Fake::of(plan("C:\\x\\tag.dat", 5, two_items()));
    if let Ok(mut r) = fake.report.lock() {
        *r = Ok(ImportReport {
            items: vec![refused(A), refused(B)],
            ..ImportReport::default()
        });
    }
    let mut rig = rig(cx, &fake, "C:\\x\\tag.dat", true);
    rig.click("marks-import-apply");
    settle(&mut rig.visual, |cx| testing::has_id(cx, "marks-import-what"));
    assert!(!rig.has("Undo"));
    rig.visual
        .update(|window, cx| notices::show(&explorer::OpNotice::DismissUndo, window, cx));
    testing::settle_notifications(&mut rig.visual);
    assert!(rig.has("What happened"));
    rig.click("marks-import-what");
    testing::settle_notifications(&mut rig.visual);
    assert!(!testing::has_id(&mut rig.visual, "marks-import-what"));
}

#[test]
fn labels_come_in_new_are_renamed_by_xyplorers_name_and_never_past_thirty_two() {
    let mut new = label("天蓝色", "天蓝色");
    new.new = true;
    new.color = 0x0009_69DA;
    let mut takes = label("红色", "Red");
    takes.takes_name = true;
    let mut labels = glint_model::marks::default_labels();
    apply_labels(&mut labels, &[new.clone(), takes.clone(), label("Odd", "")]);
    assert_eq!(labels.len(), 8);
    assert_eq!(labels[7].name, "天蓝色");
    assert_eq!(labels[7].color, 0x0009_69DA);
    assert_eq!(labels[0].name, "红色");
    assert_eq!(labels[0].was, ["Red"]);
    // Again: nothing is added twice, nothing is renamed twice.
    apply_labels(&mut labels, &[new.clone(), takes]);
    assert_eq!(labels.len(), 8);
    assert_eq!(labels[0].was, ["Red"]);
    // 32 labels: none is added.
    let mut full: Vec<Label> = (0..MAX_LABELS)
        .map(|i| Label {
            name: format!("L{i}"),
            color: 0,
            was: Vec::new(),
        })
        .collect();
    apply_labels(&mut full, &[new]);
    assert_eq!(full.len(), MAX_LABELS);
}

#[gpui_kit::test]
fn the_labels_of_the_plan_are_in_the_settings_when_the_import_ends(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut p = plan("C:\\x\\tag.dat", 5, two_items());
    let mut chinese = label("红色", "Red");
    chinese.takes_name = true;
    let mut teal = label("天蓝色", "天蓝色");
    teal.new = true;
    p.labels = vec![chinese, teal];
    let fake = Fake::of(p);
    let mut rig = rig(cx, &fake, "C:\\x\\tag.dat", false);
    rig.click("marks-import-apply");
    let done = fake.clone();
    settle(&mut rig.visual, |cx| {
        !done.applied().is_empty() && cx.update(|_, cx| state::settings(cx).labels.len() == 8)
    });
    let labels = rig.visual.update(|_, cx| state::settings(cx).labels.clone());
    let red = labels
        .iter()
        .find(|l| l.name == "红色")
        .expect("Red is called 红色 now");
    assert_eq!(red.was, ["Red"]);
    assert!(labels.iter().any(|l| l.name == "天蓝色"));
}

#[gpui_kit::test]
fn an_import_whose_window_closes_before_it_ends_still_brings_its_labels_and_follows(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut p = plan("C:\\XY\\tag.dat", 5, two_items());
    let mut teal = label("天蓝色", "天蓝色");
    teal.new = true;
    p.labels = vec![teal];
    let (open, gate) = async_channel::bounded(1);
    let mut fake = Fake::new(move |_| Ok(p.clone()));
    fake.gate = Mutex::new(Some(gate));
    let fake = Arc::new(fake);
    let mut rig = rig(cx, &fake, "C:\\XY\\tag.dat", false);
    rig.click("marks-import-follow");
    rig.click("marks-import-apply");
    assert_eq!(fake.applied().len(), 1, "the import is under way");
    rig.visual.update(|window, _| window.remove_window());
    cx.run_until_parked();
    open.try_send(()).expect("the import waits on the gate");
    cx.run_until_parked();
    let (labels, follows) = cx.update(|cx| {
        let settings = state::settings(cx);
        (settings.labels.clone(), settings.app.follow_xyplorer)
    });
    assert!(
        labels.iter().any(|l| l.name == "天蓝色"),
        "the plan's new label is in the settings"
    );
    assert!(follows, "XYplorer is followed");
}

#[gpui_kit::test]
fn the_follow_switch_is_for_a_tag_dat_only_and_sets_the_setting_when_the_import_is_applied(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Fake::of(plan("C:\\x\\export.jsonl", 0, two_items()));
    let mut other = rig(cx, &fake, "C:\\x\\export.jsonl", false);
    assert!(!other.has("Keep following this file"));
    drop(other);

    let fake = Fake::of(plan("C:\\XY\\tag.dat", 5, two_items()));
    let mut rig = rig(cx, &fake, "C:\\XY\\tag.dat", false);
    assert!(rig.has("Keep following this file"));
    let follows = |rig: &mut Rig| rig.visual.update(|_, cx| state::settings(cx).app.follow_xyplorer);
    assert!(!follows(&mut rig), "off until chosen");
    rig.click("marks-import-follow");
    assert!(!follows(&mut rig), "choosing it does nothing yet");
    rig.click("marks-import-apply");
    let done = fake.clone();
    settle(&mut rig.visual, |cx| {
        !done.applied().is_empty() && cx.update(|_, cx| state::settings(cx).app.follow_xyplorer)
    });
}

#[gpui_kit::test]
fn a_plan_that_fails_shows_its_words_and_an_apply_that_fails_says_so_and_remembers_no_step(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let failing = Arc::new(Fake::new(|_| Err(CoreError::failed("That file is not a tag database"))));
    let mut rig1 = rig(cx, &failing, "C:\\x\\tag.dat", false);
    assert!(rig1.has("That file is not a tag database"));
    assert!(rig1.visual.update(|window, cx| {
        window.render_frame(cx);
        window.try_find("marks-import-close").is_some()
    }));
    assert!(!rig1.has("Import"));
    rig1.click("marks-import-close");
    assert!(!rig1.is_open());
    drop(rig1);

    let fake = Fake::of(plan("C:\\x\\tag.dat", 5, two_items()));
    if let Ok(mut r) = fake.report.lock() {
        *r = Err(CoreError::failed("The disk is full"));
    }
    let mut rig2 = rig(cx, &fake, "C:\\x\\tag.dat", true);
    rig2.click("marks-import-apply");
    let done = fake.clone();
    settle(&mut rig2.visual, |_| !done.applied().is_empty());
    rig2.visual.run_until_parked();
    assert_eq!(rig2.next_undo(), None);
    assert!(rig2.changed.borrow().is_empty());
    // The progress notice leaves with a short fade (the test clock has to run for it); what stays is the
    // failure, with its reason.
    cx.executor().advance_clock(Duration::from_secs(2));
    settle(&mut rig2.visual, |cx| {
        cx.update(|window, cx| {
            window.render_frame(cx);
            window.notifications(cx).len()
        }) == 1
    });
}

#[gpui_kit::test]
fn what_happened_lists_every_item_draws_only_what_is_on_screen_and_copy_puts_the_lines_on_the_clipboard(
    cx: &mut TestAppContext,
) {
    let _guard = testing::lock();
    cx.update(testing::init);
    let mut visual = testing::open_window(cx, |_, cx| cx.new(|_| Host)).0;
    let items: Vec<(String, Became)> = (0..2000)
        .map(|i| {
            (
                format!("C:\\a\\{i}.txt"),
                if i % 2 == 0 { Became::Marked } else { Became::Waiting },
            )
        })
        .collect();
    let shown = Arc::new(items.clone());
    visual.update(|window, cx| open_what_happened(window, cx, shown));
    let (first, last) = ("C:\\a\\0.txt: Marked", "C:\\a\\1999.txt: Waiting for its drive");
    visual.update(|window, cx| {
        window.render_frame(cx);
        assert!(window.try_find_by_label(first).is_some());
        assert!(
            window.try_find_by_label(last).is_none(),
            "rows out of sight are not drawn"
        );
        // A row is as wide as the list, so what became of each item stands at the same edge.
        let row = window.find(("marks-happened-row", 0usize)).bounds();
        assert_eq!(row.size.width, window.find("marks-happened-list").bounds().size.width);
        window.click("marks-happened-copy", cx);
    });
    visual.run_until_parked();
    let copied = visual.update(|_, cx| cx.read_from_clipboard().and_then(|item| item.text()));
    let expected: Vec<String> = items
        .iter()
        .map(|(p, became)| format!("{p}\t{}", became_words(became)))
        .collect();
    assert_eq!(copied, Some(expected.join("\n")));
    // With the clipboard held by another program, nothing is copied and a notice says so.
    {
        let _held = testing::held_clipboard(&mut visual, "before");
        visual.update(|window, cx| {
            window.render_frame(cx);
            window.click("marks-happened-copy", cx);
        });
        visual.run_until_parked();
        assert_eq!(testing::clipboard_text(&mut visual).as_deref(), Some("before"));
        assert!(testing::take_down_not_copied(&mut visual));
    }
    visual.update(|window, cx| {
        window.render_frame(cx);
        window.click("marks-happened-close", cx);
    });
    visual.run_until_parked();
    assert!(!visual.update(WindowExt::has_active_dialog));
}

#[gpui_kit::test]
fn everything_pressable_has_a_name_escape_closes_and_arabic_names_mirror_without_overlap(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let path = "C:\\ملفات\\تقرير.txt";
    let mut p = plan(
        "C:\\ملفات\\tag.dat",
        5,
        vec![item(
            path,
            At::Here,
            marked(Some("حرجة"), &["وسم"], Some("تعليق")),
            None,
        )],
    );
    let mut critical = label("حرجة", "");
    critical.new = false;
    p.labels = vec![critical];
    p.extras = vec![XyExtra {
        caption: "مراجعة".to_string(),
        kind: XyKind::Checkbox,
    }];
    let fake = Fake::of(p);
    testing::set_rtl(true);
    let mut rig = rig(cx, &fake, "C:\\ملفات\\tag.dat", false);
    rig.visual.update(|window, cx| {
        window.render_frame(cx);
        for role in [Role::Button, Role::Switch, Role::RadioButton] {
            for element in window.find_all_by_role(role) {
                assert!(
                    element.label().is_some_and(|l| !l.is_empty()),
                    "{role:?} without a name"
                );
            }
        }
        let (apply, cancel) = (
            window.find("marks-import-apply").bounds(),
            window.find("marks-import-cancel").bounds(),
        );
        assert!(!apply.intersects(&cancel), "the buttons do not overlap");
        assert!(window.try_find_by_label("حرجة: comes in as a tag").is_some());
        assert!(window.try_find_by_label("مراجعة: becomes the tag مراجعة").is_some());
    });
    rig.press("escape");
    assert!(!rig.is_open(), "Escape closes the dialog");
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn open_without_a_source_asks_for_a_file_first_and_does_nothing_when_none_is_chosen(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    cx.update(testing::init);
    let mut visual = testing::open_window(cx, |_, cx| cx.new(|_| Host)).0;

    let mut none = Fake::new(|_| Ok(plan("C:\\x\\tag.dat", 5, two_items())));
    none.file = None;
    let none = Arc::new(none);
    let backend: Arc<dyn Backend> = none.clone();
    visual.update(|window, cx| open_with(window, cx, None, backend));
    visual.run_until_parked();
    assert_eq!(none.picked(), ["file"]);
    assert_eq!(none.asked(), Vec::new());
    assert!(!visual.update(WindowExt::has_active_dialog));

    let mut some = Fake::new(|_| Ok(plan("C:\\x\\tag.dat", 5, two_items())));
    some.file = Some("C:\\x\\tag.dat".to_string());
    let some = Arc::new(some);
    let backend: Arc<dyn Backend> = some.clone();
    visual.update(|window, cx| open_with(window, cx, None, backend));
    let asked = some.clone();
    settle(&mut visual, |_| !asked.asked().is_empty());
    assert_eq!(some.picked(), ["file"]);
    assert_eq!(some.asked()[0].0, "C:\\x\\tag.dat");
    assert!(visual.update(WindowExt::has_active_dialog));
}

#[gpui_kit::test]
fn a_secondary_window_leaves_the_import_to_the_main_window_and_says_so(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    cx.update(testing::init);
    let mut visual = testing::open_window(cx, |_, cx| cx.new(|_| Host)).0;
    let _secondary = crate::platform::secondary::as_secondary(crate::platform::secondary::window_on("C:\\"));
    let fake = Fake::of(plan("C:\\x\\tag.dat", 5, two_items()));
    let backend: Arc<dyn Backend> = fake.clone();
    visual.update(|window, cx| open_with(window, cx, Some("C:\\x\\tag.dat".into()), backend.clone()));
    visual.update(|window, cx| open_with(window, cx, None, backend));
    visual.run_until_parked();
    assert!(!visual.update(WindowExt::has_active_dialog), "no import here");
    assert_eq!(fake.asked(), Vec::new(), "nothing was read");
    assert_eq!(fake.picked(), Vec::<&str>::new(), "and no file was asked for");
    assert_eq!(
        visual.update(|window, cx| window.notifications(cx).len()),
        2,
        "each time, the window says why"
    );
}

/// An import that renamed Red to 红色 and added 天蓝色, ended with an explorer to hold its step, and the labels as
/// they were before.
fn labelled_import(cx: &mut TestAppContext) -> (Rig, Vec<Label>) {
    let mut p = plan("C:\\x\\tag.dat", 5, two_items());
    let mut chinese = label("红色", "Red");
    chinese.takes_name = true;
    let mut teal = label("天蓝色", "天蓝色");
    teal.new = true;
    p.labels = vec![chinese, teal];
    let befores = vec![
        (A.to_string(), Marks::default()),
        (B.to_string(), marked(Some("Red"), &[], None)),
    ];
    let fake = Fake::of(p);
    if let Ok(mut r) = fake.report.lock() {
        *r = Ok(ImportReport {
            marked: 2,
            befores,
            journal: Some(JOURNAL.to_string()),
            ..ImportReport::default()
        });
    }
    let mut rig = rig(cx, &fake, "C:\\x\\tag.dat", true);
    let before = rig.visual.update(|_, cx| state::settings(cx).labels.clone());
    rig.click("marks-import-apply");
    settle(&mut rig.visual, |cx| {
        cx.update(|_, cx| state::settings(cx).labels.len() == before.len() + 1)
    });
    rig.visual.run_until_parked();
    (rig, before)
}

fn undo_it(rig: &mut Rig) {
    let explorer = rig.explorer.clone().expect("an explorer");
    explorer.update(&mut rig.visual, |e, cx| e.undo(None, cx).detach());
    let runner = rig.runner.clone().expect("a runner");
    settle(&mut rig.visual, |_| {
        !runner.imports_taken_back().is_empty() || !runner.marks_put().is_empty()
    });
    rig.visual.run_until_parked();
}

#[gpui_kit::test]
fn undo_of_an_import_that_renamed_and_added_labels_puts_marks_and_labels_back_in_one_step(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut rig, before) = labelled_import(cx);
    assert_eq!(rig.next_undo(), Some(UndoWhat::Import(2)), "one step, for both");
    let made = rig.visual.update(|_, cx| state::settings(cx).labels.clone());
    assert!(made.iter().any(|l| l.name == "红色" && l.was == ["Red"]) && made.iter().any(|l| l.name == "天蓝色"));
    undo_it(&mut rig);
    let runner = rig.runner.clone().expect("a runner");
    assert_eq!(runner.imports_taken_back(), [PathBuf::from(JOURNAL)]);
    assert_eq!(rig.visual.update(|_, cx| state::settings(cx).labels.clone()), before);
    assert_eq!(rig.next_undo(), None, "the one step is used up");
}

#[gpui_kit::test]
fn undo_leaves_labels_the_person_changed_since_the_import_and_still_puts_the_marks_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut rig, _) = labelled_import(cx);
    rig.visual
        .update(|_, cx| state::update(cx, |s| s.labels[1].name = "مهم".into()));
    let theirs = rig.visual.update(|_, cx| state::settings(cx).labels.clone());
    undo_it(&mut rig);
    let runner = rig.runner.clone().expect("a runner");
    assert_eq!(
        runner.imports_taken_back(),
        [PathBuf::from(JOURNAL)],
        "the marks come back"
    );
    assert_eq!(
        rig.visual.update(|_, cx| state::settings(cx).labels.clone()),
        theirs,
        "their labels stay"
    );
    assert!(
        theirs.iter().any(|l| l.name == "مهم"),
        "an Arabic name goes through untouched"
    );
}

#[test]
fn an_arabic_label_the_import_made_is_put_back_by_undo_as_it_was() {
    let mut before = glint_model::marks::default_labels();
    before[0].name = "مهم".into();
    let mut made = before.clone();
    let mut p = plan("C:\\x\\tag.dat", 5, vec![]).labels;
    let mut sky = label("زرقاء", "زرقاء");
    sky.new = true;
    p.push(sky);
    apply_labels(&mut made, &p);
    assert_eq!(made.len(), before.len() + 1);
    let report = ImportReport::default();
    let (what, action) = undo_step(&report, before.clone(), made.clone()).expect("a step for labels alone");
    assert_eq!(what, UndoWhat::ImportLabels);
    assert_eq!(action, UndoAction::Labels { before, made });
}

/// An import that changed no label is taken back through its journal alone, counting the items a write changed in
/// part, and one that changed nothing makes no step. Without a journal, its marks can't be taken back.
#[test]
fn an_import_that_changed_no_label_makes_a_step_of_its_journal_and_one_that_changed_nothing_makes_none() {
    let labels = glint_model::marks::default_labels();
    let partly = NotMarked::Partly {
        kind: std::io::ErrorKind::StorageFull,
        message: "There is not enough space on the disk.".to_string(),
    };
    let mut report = ImportReport {
        befores: vec![(A.to_string(), Marks::default())],
        items: vec![(
            B.to_string(),
            Became::NotMarked {
                at: B.to_string(),
                why: partly,
            },
        )],
        journal: Some(JOURNAL.to_string()),
        ..ImportReport::default()
    };
    let step = undo_step(&report, labels.clone(), labels.clone());
    assert_eq!(
        step,
        Some((UndoWhat::Import(2), UndoAction::Import(PathBuf::from(JOURNAL))))
    );
    assert_eq!(
        undo_step(&ImportReport::default(), labels.clone(), labels.clone()),
        None
    );
    report.journal = None;
    assert_eq!(undo_step(&report, labels.clone(), labels), None);
}

/// An item whose marks in Glint can't be read (the marks file of its folder can't be) is said apart from the items
/// that have marks or none, and alone it gives Import nothing to do, as it isn't marked. It was counted as having none.
#[gpui_kit::test]
fn items_whose_marks_in_glint_cant_be_read_are_said_apart(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut behind = item(B, At::Here, marked(Some("Red"), &[], None), None);
    behind.has = Has::Unknown(NotMarked::Beside {
        kind: std::io::ErrorKind::PermissionDenied,
        message: "Access is denied.".to_string(),
    });
    let has = item(
        A,
        At::Here,
        marked(Some("Red"), &[], None),
        Some(marked(Some("Green"), &[], None)),
    );
    let fake = Fake::of(plan("C:\\x\\tag.dat", 5, vec![has, behind.clone()]));
    let mut rig = rig(cx, &fake, "C:\\x\\tag.dat", false);
    assert!(rig.has("2 Here"));
    assert!(rig.has("1 Already marked in Glint"));
    assert!(rig.has("1 Their folder's marks file can't be read: they're left as they are"));
    let only = plan("C:\\x\\tag.dat", 5, vec![behind]);
    for how in [Meet::Fill, Meet::Replace] {
        let digest = Digest::of(&only, how);
        assert_eq!((digest.unknown, digest.marked, digest.changes), (1, 0, false));
    }
}

/// An item a failed write changed in part is read again with the items the import changed, so what shows marks shows
/// what it holds. Only the items it changed were.
#[gpui_kit::test]
fn an_item_a_failed_write_changed_in_part_is_read_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Fake::of(plan("C:\\x\\tag.dat", 5, two_items()));
    let partly = NotMarked::Partly {
        kind: std::io::ErrorKind::StorageFull,
        message: "There is not enough space on the disk.".to_string(),
    };
    let report = ImportReport {
        marked: 1,
        befores: vec![(A.to_string(), Marks::default())],
        items: vec![
            (A.to_string(), Became::Marked),
            (
                B.to_string(),
                Became::NotMarked {
                    at: B.to_string(),
                    why: partly,
                },
            ),
        ],
        ..ImportReport::default()
    };
    if let Ok(mut r) = fake.report.lock() {
        *r = Ok(report);
    }
    let mut rig = rig(cx, &fake, "C:\\x\\tag.dat", true);
    rig.click("marks-import-apply");
    let heard = rig.changed.clone();
    settle(&mut rig.visual, |_| !heard.borrow().is_empty());
    assert_eq!(
        rig.changed.borrow().as_slice(),
        [tags::TagsChanged {
            paths: vec![A.to_string(), B.to_string()]
        }]
    );
}

/// What became of each item is said in the interface's language, each a whole sentence of the catalog. They were
/// core's English words whatever the language.
#[test]
fn what_became_of_each_item_is_said_in_the_interfaces_language() {
    use glint_model::i18n::{Language, speaking};
    let all = [
        Became::Marked,
        Became::MarkedWhereItIs { now: B.to_string() },
        Became::KeptComment,
        Became::Already,
        Became::Waiting,
        Became::NotFound,
        Became::NotMarked {
            at: A.to_string(),
            why: NotMarked::TooManyTags,
        },
        // Marks to wait in a ledger that couldn't be saved: core said this one as English words of its own.
        Became::NotMarked {
            at: A.to_string(),
            why: NotMarked::Ledger {
                kind: std::io::ErrorKind::PermissionDenied,
                message: "Access is denied.".to_string(),
            },
        },
    ];
    for became in &all {
        let said = speaking(Language::Pseudo, || became_words(became).to_string());
        assert!(said.starts_with('[') && said.ends_with(']'), "{said}");
        assert!(!said.contains("Couldn't keep the marks"), "{said}");
    }
    assert_eq!(
        became_words(&Became::MarkedWhereItIs { now: B.to_string() }),
        "Marked where it is now: C:\\a\\b.txt"
    );
}

/// What became of an item the import left when it stopped, as its journal couldn't be written.
fn stopped(at: &str) -> (String, Became) {
    let why = NotMarked::Journal {
        kind: std::io::ErrorKind::StorageFull,
        message: "There is not enough space on the disk.".to_string(),
    };
    let at = at.to_string();
    (at.clone(), Became::NotMarked { at, why })
}

/// A run that stopped as its journal couldn't be written says why below its counts, or below "Couldn't import the
/// marks" when nothing came in. It said only that items couldn't be marked.
#[test]
fn a_run_that_stopped_says_why() {
    let why = "The import stopped, as it couldn't keep the marks before to take back: There is not enough space on the \
               disk.";
    let partly = ImportReport {
        marked: 1,
        items: vec![(A.to_string(), Became::Marked), stopped(B)],
        ..ImportReport::default()
    };
    assert_eq!(
        ended_words(&partly, false),
        (Some("Marked 1 · 1 couldn't be marked".into()), why.into())
    );
    let nothing = ImportReport {
        items: vec![stopped(A), stopped(B)],
        ..ImportReport::default()
    };
    assert_eq!(
        ended_words(&nothing, true),
        (Some("Couldn't import the marks".into()), why.into())
    );
    // A run that didn't stop says what it did as before.
    let refused_one = ImportReport {
        marked: 1,
        items: vec![refused(B)],
        ..ImportReport::default()
    };
    assert_eq!(
        ended_words(&refused_one, false),
        (None, "Marked 1 · 1 couldn't be marked".into())
    );
    let failed = ImportReport {
        items: vec![refused(A)],
        ..ImportReport::default()
    };
    assert_eq!(
        ended_words(&failed, false),
        (Some("Couldn't import the marks".into()), "1 couldn't be marked".into())
    );
}

/// A backend whose first apply waits for the test, with a plan of two items.
fn held() -> (Arc<Fake>, async_channel::Sender<()>) {
    let (open, gate) = async_channel::bounded(1);
    let mut fake = Fake::new(|_| Ok(plan("C:\\XY\\tag.dat", 5, two_items())));
    fake.gate = Mutex::new(Some(gate));
    (Arc::new(fake), open)
}

/// One import runs at a time: while one runs, Import marks… opens nothing and says why, and once it ended the next
/// one opens. A second one ran beside it, sharing its progress notice and the taskbar, and the first to end took both
/// down.
#[gpui_kit::test]
fn while_an_import_runs_no_other_opens(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (fake, open) = held();
    let mut rig = rig(cx, &fake, "C:\\XY\\tag.dat", false);
    rig.click("marks-import-apply");
    assert_eq!(fake.applied().len(), 1, "the first import is under way");
    let notices = |rig: &mut Rig| rig.visual.update(|window, cx| window.notifications(cx).len());
    let (asked, shown) = (fake.asked().len(), notices(&mut rig));
    let backend: Arc<dyn Backend> = fake.clone();
    let open_again = |rig: &mut Rig| {
        let backend = backend.clone();
        rig.visual
            .update(|window, cx| open_with(window, cx, Some("C:\\x\\export.jsonl".into()), backend));
        rig.visual.run_until_parked();
    };

    open_again(&mut rig);
    assert!(!rig.is_open(), "no second dialog opens");
    assert_eq!(fake.asked().len(), asked, "nothing more is planned");
    assert_eq!(notices(&mut rig), shown + 1, "the window says why");
    open.try_send(()).expect("the first import waits on the gate");
    rig.visual.run_until_parked();
    open_again(&mut rig);
    assert!(rig.is_open(), "once it ended, the next one opens");
}

/// A dialog that was open when another import started stays open on Import while that one runs, and imports once it
/// ended.
#[gpui_kit::test]
fn import_waits_while_another_import_runs(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (fake, open) = held();
    let mut rig = rig(cx, &fake, "C:\\XY\\tag.dat", false);
    // Another window's import starts while this dialog is open.
    let backend: Arc<dyn Backend> = fake.clone();
    let other = plan("C:\\x\\export.jsonl", 0, two_items());
    rig.visual
        .update(|window, cx| super::run::run(window, cx, &backend, other, false));

    rig.click("marks-import-apply");
    assert!(rig.is_open(), "the dialog stays");
    assert_eq!(fake.applied().len(), 1, "only the other import runs");
    open.try_send(()).expect("the other import waits on the gate");
    rig.visual.run_until_parked();
    rig.click("marks-import-apply");
    assert!(!rig.is_open());
    assert_eq!(fake.applied().len(), 2, "once it ended, this one runs");
}

/// A tag.dat that brings nothing new can still be followed: Import, off while nothing would change, comes on with the
/// follow switch, and a file that marks nothing yet leaves Glint's labels as they are. Import stayed off, so such a
/// file could never be followed.
#[gpui_kit::test]
fn a_tag_dat_that_brings_nothing_new_can_still_be_followed(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut empty = plan("C:\\XY\\tag.dat", 5, Vec::new());
    let mut teal = label("天蓝色", "天蓝色");
    teal.new = true;
    empty.labels = vec![teal];
    let fake = Fake::of(empty);
    let mut rig = rig(cx, &fake, "C:\\XY\\tag.dat", false);
    let can = |rig: &mut Rig| rig.view.read_with(&rig.visual, |view, _| view.can_import());
    assert!(!can(&mut rig), "nothing would change");
    rig.click("marks-import-follow");
    assert!(can(&mut rig), "the file is to be followed");

    let before = rig.visual.update(|_, cx| state::settings(cx).labels.clone());
    rig.click("marks-import-apply");
    let done = fake.clone();
    settle(&mut rig.visual, |cx| {
        !done.applied().is_empty() && cx.update(|_, cx| state::settings(cx).app.follow_xyplorer)
    });
    let after = rig.visual.update(|_, cx| state::settings(cx).labels.clone());
    assert_eq!(after, before, "its labels come with the first marks that use them");
}
