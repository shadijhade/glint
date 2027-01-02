//! Tests of the Aware entity: what it asks, what it keeps, what it tells the views, what it counts. Nothing
//! here touches the engine, the clipboard, the disk or the index: the sources are fakes built in each test.

use super::model::{Cache, INSIDE_FRESH, MOST_KEPT, OPENS_WITH_FRESH, Roots};
use super::pulse::{Pulses, buckets};
use super::*;
use crate::explorer::fake::{FakeDisk, file, folder};
use crate::explorer::{ClipboardMode, Drive, DriveKind, Explorer, NavOptions};
use crate::testing;
use glint_model::aware::{Algo, Origin, Part, Sums, Verdict, copied_hash, verdict};
use glint_model::entries::attr;
use glint_model::location::Location;
use gpui_kit::{TestAppContext, VisualTestContext};
use std::cell::{Cell, RefCell};

/// One call of the fake probe.
struct Call {
    paths: Vec<String>,
    wants: Vec<Want>,
    lane: Lane,
    stop: Arc<AtomicBool>,
}

/// The fake sources and what they were asked, shared with the test.
#[derive(Clone)]
struct Fake {
    calls: Rc<RefCell<Vec<Call>>>,
    senders: Rc<RefCell<Vec<async_channel::Sender<Answer>>>>,
    seq: Rc<Cell<u32>>,
    clip: Rc<RefCell<Clip>>,
    clip_reads: Rc<Cell<u32>>,
    /// The next reading of the clipboard waits for this.
    slow: Rc<RefCell<Option<async_channel::Receiver<Clip>>>>,
}

impl Fake {
    fn new() -> Fake {
        Fake {
            calls: Rc::default(),
            senders: Rc::default(),
            seq: Rc::default(),
            clip: Rc::new(RefCell::new(Clip::Empty)),
            clip_reads: Rc::default(),
            slow: Rc::default(),
        }
    }

    fn sources(&self) -> Sources {
        let (calls, senders) = (self.calls.clone(), self.senders.clone());
        let (seq, clip, reads) = (self.seq.clone(), self.clip.clone(), self.clip_reads.clone());
        let slow = self.slow.clone();
        Sources {
            probe: Rc::new(move |asks, lane, stop| {
                let wants = asks.iter().map(|a| a.want).collect();
                calls.borrow_mut().push(Call {
                    paths: asks.into_iter().map(|a| a.path).collect(),
                    wants,
                    lane,
                    stop,
                });
                let (sender, receiver) = async_channel::unbounded();
                senders.borrow_mut().push(sender);
                receiver
            }),
            clip_seq: Rc::new(move || seq.get()),
            clip: Rc::new(move |cx| {
                reads.set(reads.get() + 1);
                match slow.take() {
                    Some(answer) => cx.background_spawn(async move { answer.recv().await.unwrap_or_default() }),
                    None => Task::ready(clip.borrow().clone()),
                }
            }),
        }
    }

    fn asked(&self) -> usize {
        self.calls.borrow().len()
    }

    fn stopped(&self, call: usize) -> bool {
        self.calls.borrow()[call].stop.load(Ordering::SeqCst)
    }

    fn send(&self, call: usize, path: &str, part: Part) {
        testing::send_answer(&self.senders, call, path, part);
    }
}

fn drive(path: &str, kind: DriveKind) -> Drive {
    Drive {
        path: path.into(),
        label: String::new(),
        kind,
        fs: "NTFS".into(),
        total: 100,
        free: 50,
    }
}

fn the_drives() -> Vec<Drive> {
    vec![drive("C:\\", DriveKind::Fixed), drive("Z:\\", DriveKind::Network)]
}

struct World {
    explorer: Entity<Explorer>,
    aware: Entity<Aware>,
}

/// An explorer on a fake disk holding `disk`, opened at `open`, with the drives given, and an Aware on `fake`.
fn world(cx: &mut TestAppContext, fake: &Fake, disk: &FakeDisk, open: &str) -> World {
    cx.update(testing::init);
    disk.set_drives(the_drives());
    cx.update(|cx| explorer::init_with(cx, disk.source()));
    let explorer = cx.update(|cx| explorer::explorer(cx));
    let task = explorer.update(cx, |e, cx| {
        e.navigate_task(Location::parse(open), NavOptions::default(), cx)
    });
    cx.foreground_executor().block_test(task);
    let task = explorer.update(cx, Explorer::refresh_drives);
    cx.foreground_executor().block_test(task);
    cx.update(|cx| init_with(cx, fake.sources()));
    let aware = cx.update(|cx| shared(cx));
    cx.run_until_parked();
    World { explorer, aware }
}

fn empty_disk() -> FakeDisk {
    let disk = FakeDisk::new();
    disk.folder("C:\\x", vec![file("C:\\x", "a.bin", 5000, 0)]);
    disk
}

fn a_file(name: &str) -> FileEntry {
    file("C:\\x", name, 5000, 0)
}

fn look_ahead(cx: &mut TestAppContext, world: &World, entries: &[FileEntry]) {
    world.aware.update(cx, |aware, cx| aware.look_ahead(entries, cx));
}

fn look_now(cx: &mut TestAppContext, world: &World, entries: &[FileEntry]) -> bool {
    world.aware.update(cx, |aware, cx| aware.look_now(entries, cx))
}

/// A folder's count of `files` files, finished or still going.
fn count(files: u64, done: bool) -> Part {
    Part::Inside(glint_model::aware::Inside {
        files,
        folders: 0,
        bytes: files * 100,
        junk: 0,
        done,
        from_index: false,
    })
}

/// How many files the count kept for `entry` says it holds, and whether that count is finished.
fn files_in(cx: &mut TestAppContext, world: &World, entry: &FileEntry) -> Option<(u64, bool)> {
    world
        .aware
        .read_with(cx, |aware, _| aware.probed(entry).and_then(|probed| probed.inside))
        .map(|inside| (inside.files, inside.done))
}

/// A disk whose folder C:\x holds the folders one, two and three, and the file a.bin.
fn folders_disk() -> FakeDisk {
    let disk = FakeDisk::new();
    disk.folder(
        "C:\\x",
        vec![
            folder("C:\\x", "one"),
            folder("C:\\x", "two"),
            folder("C:\\x", "three"),
            a_file("a.bin"),
        ],
    );
    disk
}

/// Selects `paths` in the active tab and waits for the selection to settle, so it is looked at.
fn select(cx: &mut TestAppContext, world: &World, paths: &[&str]) {
    world.explorer.update(cx, |e, cx| {
        e.set_selection(
            paths.iter().copied(),
            paths.first().map(Path::new),
            paths.last().map(Path::new),
            cx,
        );
    });
    cx.executor()
        .advance_clock(SELECTION_SETTLES + Duration::from_millis(10));
    cx.run_until_parked();
}

/// Counts how often the entity says it changed.
fn count_notices(cx: &mut TestAppContext, aware: &Entity<Aware>) -> Rc<Cell<u32>> {
    let seen = Rc::new(Cell::new(0));
    let counter = seen.clone();
    cx.update(|cx| {
        cx.observe(aware, move |_, _| counter.set(counter.get() + 1)).detach();
    });
    seen
}

struct Blank;

impl Render for Blank {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

#[gpui_kit::test]
fn a_look_at_a_file_asks_once_on_the_quiet_lane_and_a_second_quiet_look_asks_nothing(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Fake::new();
    let world = world(cx, &fake, &empty_disk(), "C:\\x");
    let entry = a_file("a.bin");
    look_ahead(cx, &world, std::slice::from_ref(&entry));
    assert_eq!(fake.asked(), 1);
    assert_eq!(fake.calls.borrow()[0].paths, vec!["C:\\x\\a.bin".to_string()]);
    assert_eq!(fake.calls.borrow()[0].lane, Lane::Quiet);
    look_ahead(cx, &world, std::slice::from_ref(&entry));
    assert_eq!(fake.asked(), 1, "a second look at the same file asks nothing");
}

#[gpui_kit::test]
fn identical_copies_are_looked_for_only_when_one_item_is_looked_at(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Fake::new();
    let world = world(cx, &fake, &empty_disk(), "C:\\x");
    // Ctrl+A in a big folder: no item of a selection asks the index service for its twins.
    let many: Vec<FileEntry> = (0..200).map(|n| a_file(&format!("f{n}.bin"))).collect();
    look_ahead(cx, &world, &many);
    assert_eq!(fake.asked(), 1);
    {
        let calls = fake.calls.borrow();
        assert_eq!(calls[0].wants.len(), 200, "the rest is still asked about");
        assert!(
            calls[0]
                .wants
                .iter()
                .all(|w| !w.has(Kind::Twins) && w.has(Kind::Origin))
        );
    }
    // Two items are a selection too.
    look_ahead(cx, &world, &[a_file("p.bin"), a_file("q.bin")]);
    assert!(fake.calls.borrow()[1].wants.iter().all(|w| !w.has(Kind::Twins)));
    // One of them, alone, is asked for its twins: nothing was held back from it for good.
    look_ahead(cx, &world, &[a_file("p.bin")]);
    let calls = fake.calls.borrow();
    assert_eq!(calls.len(), 3);
    assert_eq!(calls[2].wants.len(), 1);
    assert!(calls[2].wants[0].has(Kind::Twins), "a single file gets its twins");
}

/// Issue #187: when a file was made is read only for a status bar that says it, and of what is selected as that is chosen.
#[gpui_kit::test]
fn when_an_item_was_made_is_asked_only_once_that_date_is_chosen(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Fake::new();
    let world = world(cx, &fake, &folders_disk(), "C:\\x");
    select(cx, &world, &["C:\\x\\a.bin"]);
    let asks_of = |call: usize| -> Vec<(String, bool)> {
        let calls = fake.calls.borrow();
        let wants = calls[call].wants.iter().map(|want| want.has(Kind::Created));
        calls[call].paths.iter().cloned().zip(wants).collect()
    };
    assert_eq!(asks_of(0), [("C:\\x\\a.bin".to_owned(), false)]);
    // When it was changed is known from its folder.
    cx.update(|cx| crate::state::update(cx, |settings| settings.status.dates.modified = true));
    cx.run_until_parked();
    assert_eq!(fake.asked(), 1);
    cx.update(|cx| crate::state::update(cx, |settings| settings.status.dates.created = true));
    cx.run_until_parked();
    assert_eq!(fake.asked(), 2);
    assert_eq!(asks_of(1), [("C:\\x\\a.bin".to_owned(), true)]);
    // Several have no dates to say.
    select(cx, &world, &["C:\\x\\one", "C:\\x\\two"]);
    assert!(asks_of(2).iter().all(|(_, is_asked)| !is_asked));
}

#[gpui_kit::test]
fn a_look_for_now_takes_over_what_the_quiet_lane_has_not_answered_yet(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Fake::new();
    let world = world(cx, &fake, &empty_disk(), "C:\\x");
    let entry = a_file("a.bin");
    look_ahead(cx, &world, std::slice::from_ref(&entry));
    let asked_quietly = fake.calls.borrow()[0].wants[0];
    assert!(asked_quietly.has(Kind::Origin) && asked_quietly.has(Kind::LockedBy));
    // The origin comes in; the rest is still on its way when the right-click arrives.
    fake.send(
        0,
        "C:\\x\\a.bin",
        Part::Origin(Origin {
            host: "github.com".into(),
            blocked: true,
        }),
    );
    cx.run_until_parked();
    assert!(
        look_now(cx, &world, std::slice::from_ref(&entry)),
        "something is being asked for now, so the menu waits"
    );
    assert_eq!(fake.asked(), 2);
    let calls = fake.calls.borrow();
    assert_eq!(calls[1].lane, Lane::Now);
    let promoted = calls[1].wants[0];
    assert!(!promoted.has(Kind::Origin), "what came in is not asked again");
    assert_eq!(
        promoted,
        asked_quietly.minus(&Probed {
            origin: Some(Origin {
                host: String::new(),
                blocked: true
            }),
            ..Probed::default()
        })
    );
    assert!(
        calls[0].stop.load(Ordering::SeqCst),
        "the quiet run was only about this file: it ends, nothing is asked twice"
    );
    assert!(!calls[1].stop.load(Ordering::SeqCst));
}

#[gpui_kit::test]
fn a_second_look_for_now_leaves_the_promoted_run_alone(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Fake::new();
    let world = world(cx, &fake, &empty_disk(), "C:\\x");
    let entry = a_file("a.bin");
    look_ahead(cx, &world, std::slice::from_ref(&entry));
    assert!(look_now(cx, &world, std::slice::from_ref(&entry)));
    // The menu builds its rows with a look of its own a moment later: it asks nothing new and stops nothing.
    assert!(!look_now(cx, &world, std::slice::from_ref(&entry)));
    assert_eq!(fake.asked(), 2);
    assert!(!fake.stopped(1));
    assert!(world.aware.read_with(cx, |aware, _| aware.settling(&entry)));
}

#[gpui_kit::test]
fn a_quiet_run_that_is_about_other_files_too_goes_on_when_one_of_them_is_taken_over(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Fake::new();
    let world = world(cx, &fake, &empty_disk(), "C:\\x");
    let (one, two) = (a_file("one.bin"), a_file("two.bin"));
    look_ahead(cx, &world, &[one.clone(), two]);
    assert!(look_now(cx, &world, std::slice::from_ref(&one)));
    assert_eq!(fake.calls.borrow()[1].paths, vec!["C:\\x\\one.bin".to_string()]);
    assert!(
        !fake.stopped(0),
        "the selection's other file is still being found out quietly"
    );
}

#[gpui_kit::test]
fn a_look_for_one_kind_takes_only_that_over_and_answers_it_alone(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Fake::new();
    let world = world(cx, &fake, &empty_disk(), "C:\\x");
    let chosen = [a_file("setup.exe"), a_file("notes.txt")];
    look_ahead(cx, &world, &chosen);
    assert!(
        world
            .aware
            .update(cx, |aware, cx| aware.look_now_for(&chosen, Kind::Origin, cx))
    );
    {
        let calls = fake.calls.borrow();
        assert_eq!(calls[1].lane, Lane::Now);
        assert!(calls[1].wants.iter().all(|&want| want == Want::of(Kind::Origin)));
    }
    assert!(!fake.stopped(0), "the quiet run goes on with everything else");
    let said = |cx: &mut TestAppContext, entry: &FileEntry| {
        world.aware.read_with(cx, |aware, _| {
            (aware.answered_about(entry, Kind::Origin), aware.answered(entry))
        })
    };
    let marked = Part::Origin(Origin {
        host: "example.com".into(),
        blocked: true,
    });
    fake.send(1, "C:\\x\\setup.exe", marked);
    cx.run_until_parked();
    assert_eq!(
        said(cx, &chosen[0]),
        (true, false),
        "its mark is in; the rest is still being found out"
    );
    assert_eq!(said(cx, &chosen[1]), (false, false), "its mark may still come");
    // The other file has no mark: the run for now says so by ending, whatever the quiet run is still doing.
    fake.senders.borrow()[1].close();
    cx.run_until_parked();
    assert_eq!(said(cx, &chosen[1]), (true, false));
}

#[gpui_kit::test]
fn a_quiet_look_that_has_finished_leaves_a_look_for_now_nothing_to_ask(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Fake::new();
    let world = world(cx, &fake, &empty_disk(), "C:\\x");
    let entry = a_file("a.bin");
    look_ahead(cx, &world, std::slice::from_ref(&entry));
    // The run ends without answering everything: what can't be known stays unknown, as before.
    fake.senders.borrow_mut().clear();
    cx.run_until_parked();
    assert!(!world.aware.read_with(cx, |aware, _| aware.settling(&entry)));
    assert!(!look_now(cx, &world, std::slice::from_ref(&entry)));
    assert_eq!(fake.asked(), 1);
}

/// Counts how often the entity says answers came in, at once.
fn count_answers(cx: &mut TestAppContext, aware: &Entity<Aware>) -> Rc<Cell<u32>> {
    let seen = Rc::new(Cell::new(0));
    let counter = seen.clone();
    cx.update(|cx| {
        cx.subscribe(aware, move |_, _: &Answered, _| counter.set(counter.get() + 1))
            .detach();
    });
    seen
}

#[gpui_kit::test]
fn an_answer_is_kept_and_announced_at_once_and_only_the_redraw_waits_for_the_frame(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Fake::new();
    let world = world(cx, &fake, &empty_disk(), "C:\\x");
    let entry = a_file("a.bin");
    look_ahead(cx, &world, std::slice::from_ref(&entry));
    let (heard, answers) = (count_notices(cx, &world.aware), count_answers(cx, &world.aware));
    // A fast first answer is told to the views with no wait before it.
    fake.send(
        0,
        "C:\\x\\a.bin",
        Part::Origin(Origin {
            host: "github.com".into(),
            blocked: true,
        }),
    );
    cx.run_until_parked();
    assert_eq!((heard.get(), answers.get()), (1, 1));
    // The next, a moment later, is kept at once and announced at once; the redraw is due at the frame's end.
    fake.send(0, "C:\\x\\a.bin", Part::OpensWith("Notepad".into()));
    cx.run_until_parked();
    let known = world
        .aware
        .read_with(cx, |aware, _| aware.probed(&entry).cloned())
        .expect("kept");
    assert_eq!(
        known.opens_with.as_deref(),
        Some("Notepad"),
        "kept without waiting a frame"
    );
    assert_eq!((heard.get(), answers.get()), (1, 2));
    // Answers within the same frame add nothing to what is owed.
    fake.send(0, "C:\\x\\a.bin", Part::Pages(2));
    cx.run_until_parked();
    assert_eq!((heard.get(), answers.get()), (1, 3));
    cx.executor().advance_clock(FRAME);
    cx.run_until_parked();
    assert_eq!(
        heard.get(),
        2,
        "one notice for everything that came in during the frame"
    );
    // After a quiet while the next answer is told at once again.
    cx.executor().advance_clock(Duration::from_millis(100));
    fake.send(0, "C:\\x\\a.bin", Part::Target("C:\\t".into()));
    cx.run_until_parked();
    assert_eq!(heard.get(), 3);
}

#[gpui_kit::test]
fn what_was_asked_is_answered_when_every_part_came_in_or_the_run_ended(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Fake::new();
    let world = world(cx, &fake, &empty_disk(), "C:\\x");
    let entry = a_file("a.bin");
    let answered = |cx: &mut TestAppContext| world.aware.read_with(cx, |aware, _| aware.answered(&entry));
    assert!(answered(cx), "nothing was asked, so nothing is awaited");
    look_ahead(cx, &world, std::slice::from_ref(&entry));
    assert!(!answered(cx));
    let asked = fake.calls.borrow()[0].wants[0];
    let all = [
        (
            asked.has(Kind::Origin),
            Part::Origin(Origin {
                host: String::new(),
                blocked: false,
            }),
        ),
        (asked.has(Kind::LockedBy), Part::LockedBy(Vec::new())),
        (asked.has(Kind::OpensWith), Part::OpensWith("Notepad".into())),
        (asked.has(Kind::Twins), Part::Twins(Vec::new())),
    ];
    let parts: Vec<Part> = all
        .into_iter()
        .filter(|(wanted, _)| *wanted)
        .map(|(_, part)| part)
        .collect();
    let last = parts.len() - 1;
    for (n, part) in parts.into_iter().enumerate() {
        assert!(!answered(cx), "part {n} is still to come");
        fake.send(0, "C:\\x\\a.bin", part);
        cx.run_until_parked();
        assert_eq!(answered(cx), n == last);
    }
    // A run that ends with parts unanswered has nothing more to say: they can't be known.
    let other = a_file("b.bin");
    look_ahead(cx, &world, std::slice::from_ref(&other));
    assert!(!world.aware.read_with(cx, |aware, _| aware.answered(&other)));
    fake.senders.borrow_mut().clear();
    cx.run_until_parked();
    assert!(world.aware.read_with(cx, |aware, _| aware.answered(&other)));
}

#[gpui_kit::test]
fn a_folders_inside_is_answered_only_when_it_has_been_counted(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Fake::new();
    let disk = empty_disk();
    disk.folder("C:\\x\\d", Vec::new());
    let world = world(cx, &fake, &disk, "C:\\x");
    let dir = folder("C:\\x", "d");
    look_ahead(cx, &world, std::slice::from_ref(&dir));
    let inside = |done| {
        Part::Inside(glint_model::aware::Inside {
            files: 1,
            folders: 0,
            bytes: 5,
            junk: 0,
            done,
            from_index: false,
        })
    };
    fake.send(0, "C:\\x\\d", inside(false));
    cx.run_until_parked();
    assert!(
        !world.aware.read_with(cx, |aware, _| aware.answered(&dir)),
        "still counting"
    );
    fake.send(0, "C:\\x\\d", inside(true));
    cx.run_until_parked();
    assert!(world.aware.read_with(cx, |aware, _| aware.answered(&dir)));
}

#[gpui_kit::test]
fn answers_sent_together_are_kept_and_the_views_hear_of_them_once(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Fake::new();
    let world = world(cx, &fake, &empty_disk(), "C:\\x");
    let entry = a_file("a.bin");
    look_ahead(cx, &world, std::slice::from_ref(&entry));
    let heard = count_notices(cx, &world.aware);
    fake.send(0, "C:\\x\\a.bin", Part::LockedBy(vec!["Word".into()]));
    fake.send(
        0,
        "C:\\X\\A.BIN",
        Part::Origin(Origin {
            host: "github.com".into(),
            blocked: true,
        }),
    );
    fake.send(0, "C:\\x\\a.bin", Part::OpensWith("Notepad".into()));
    cx.run_until_parked();
    let known = world
        .aware
        .read_with(cx, |aware, _| aware.probed(&entry).cloned())
        .expect("kept");
    assert_eq!(known.locked_by, Some(vec!["Word".to_string()]));
    assert_eq!(known.origin.as_ref().map(|o| o.host.as_str()), Some("github.com"));
    assert_eq!(known.opens_with.as_deref(), Some("Notepad"));
    assert_eq!(heard.get(), 1, "three answers, one redraw");
}

#[gpui_kit::test]
fn a_file_that_changed_is_asked_about_again_and_the_old_answer_is_gone(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Fake::new();
    let world = world(cx, &fake, &empty_disk(), "C:\\x");
    let entry = a_file("a.bin");
    look_ahead(cx, &world, std::slice::from_ref(&entry));
    fake.send(0, "C:\\x\\a.bin", Part::Pages(3));
    cx.run_until_parked();
    assert_eq!(
        world.aware.read_with(cx, |a, _| a.probed(&entry).and_then(|p| p.pages)),
        Some(3)
    );
    let grown = file("C:\\x", "a.bin", 6000, 0);
    assert!(
        world.aware.read_with(cx, |a, _| a.probed(&grown).is_none()),
        "not the file that was asked about"
    );
    look_ahead(cx, &world, std::slice::from_ref(&grown));
    assert_eq!(fake.asked(), 2);
    assert_eq!(
        world.aware.read_with(cx, |a, _| a.probed(&grown).and_then(|p| p.pages)),
        None
    );
    assert!(world.aware.read_with(cx, |a, _| a.probed(&entry).is_none()));
    let touched = file("C:\\x", "a.bin", 6000, 99);
    look_ahead(cx, &world, std::slice::from_ref(&touched));
    assert_eq!(fake.asked(), 3, "a new modified time is a new file too");
}

#[gpui_kit::test]
fn looking_ahead_again_stops_the_quiet_run_and_rest_only_the_one_for_now(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Fake::new();
    let world = world(cx, &fake, &empty_disk(), "C:\\x");
    look_ahead(cx, &world, &[a_file("one.bin")]);
    look_now(cx, &world, &[a_file("two.bin")]);
    assert_eq!((fake.stopped(0), fake.stopped(1)), (false, false));
    assert_eq!(fake.calls.borrow()[1].lane, Lane::Now);
    look_ahead(cx, &world, &[a_file("three.bin")]);
    assert_eq!(
        (fake.stopped(0), fake.stopped(1), fake.stopped(2)),
        (true, false, false)
    );
    world.aware.update(cx, Aware::rest);
    assert_eq!((fake.stopped(1), fake.stopped(2)), (true, false));
}

#[gpui_kit::test]
fn a_second_look_at_what_is_being_found_out_leaves_it_alone_and_a_look_elsewhere_ends_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Fake::new();
    let world = world(cx, &fake, &empty_disk(), "C:\\x");
    let entry = a_file("a.bin");
    look_ahead(cx, &world, std::slice::from_ref(&entry));
    // The pointer comes back to the same row before anything was answered: its run goes on.
    look_ahead(cx, &world, std::slice::from_ref(&entry));
    assert_eq!(fake.asked(), 1);
    assert!(!fake.stopped(0), "what is being found out is not thrown away");
    assert!(world.aware.read_with(cx, |aware, _| aware.settling(&entry)));
    // It moves on to another row: the first run is ended, and the new row is asked about.
    look_ahead(cx, &world, &[a_file("b.bin")]);
    assert_eq!(fake.asked(), 2);
    assert!(fake.stopped(0));
    assert!(!world.aware.read_with(cx, |aware, _| aware.settling(&entry)));
    // And back: what the first run never answered is asked for again.
    look_ahead(cx, &world, std::slice::from_ref(&entry));
    assert_eq!(fake.asked(), 3, "nothing was answered, so it is asked for again");
    assert!(fake.stopped(1) && !fake.stopped(2));
}

#[gpui_kit::test]
fn entries_off_the_fixed_drives_are_never_asked_about_and_only_two_hundred_are(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Fake::new();
    let world = world(cx, &fake, &empty_disk(), "C:\\x");
    look_ahead(
        cx,
        &world,
        &[file("Z:\\n", "a.bin", 5000, 0), file("Q:\\n", "b.bin", 5000, 0)],
    );
    assert_eq!(fake.asked(), 0, "a network drive and a drive nobody knows");
    let many: Vec<FileEntry> = (0..201).map(|n| a_file(&format!("f{n}.bin"))).collect();
    look_now(cx, &world, &many);
    assert_eq!(fake.asked(), 1);
    assert_eq!(fake.calls.borrow()[0].paths.len(), 200);
}

#[gpui_kit::test]
fn an_entry_in_an_archive_is_never_asked_about(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Fake::new();
    let world = world(cx, &fake, &empty_disk(), "C:\\x");
    let mut inside = a_file("inner.txt");
    inside.attrs |= attr::IN_ARCHIVE;
    look_ahead(cx, &world, &[inside]);
    assert_eq!(fake.asked(), 0);
}

#[gpui_kit::test]
fn the_entity_works_without_an_explorer_and_is_absent_before_init(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    cx.update(|cx| {
        assert!(try_shared(cx).is_none());
        testing::init(cx);
        let fake = Fake::new();
        init_with(cx, fake.sources());
        let aware = shared(cx);
        aware.update(cx, |aware, cx| aware.look_ahead(&[a_file("a.bin")], cx));
        assert_eq!(fake.asked(), 0, "no explorer, no drives, nothing asked");
    });
    cx.run_until_parked();
}

#[gpui_kit::test]
fn a_selection_is_looked_at_after_it_settles_and_a_huge_one_is_not(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = FakeDisk::new();
    let mut entries = vec![folder("C:\\x", "docs"), a_file("one.txt"), a_file("two.txt")];
    entries.extend((0..300).map(|n| a_file(&format!("bulk{n}.bin"))));
    let bulk: Vec<String> = (0..300).map(|n| format!("C:\\x\\bulk{n}.bin")).collect();
    disk.folder("C:\\x", entries);
    let fake = Fake::new();
    let world = world(cx, &fake, &disk, "C:\\x");
    cx.executor().advance_clock(Duration::from_millis(400));
    cx.run_until_parked();
    assert_eq!(fake.asked(), 0, "opening a folder selects nothing");

    world.explorer.update(cx, |e, cx| {
        e.set_selection(
            ["C:\\x\\one.txt", "C:\\x\\two.txt"],
            Some(Path::new("C:\\x\\one.txt")),
            Some(Path::new("C:\\x\\two.txt")),
            cx,
        );
    });
    cx.run_until_parked();
    assert_eq!(fake.asked(), 0, "not before the selection has settled");
    cx.executor().advance_clock(Duration::from_millis(200));
    cx.run_until_parked();
    assert_eq!(fake.asked(), 1);
    let mut asked = fake.calls.borrow()[0].paths.clone();
    asked.sort();
    assert_eq!(asked, vec!["C:\\x\\one.txt".to_string(), "C:\\x\\two.txt".to_string()]);
    assert_eq!(fake.calls.borrow()[0].lane, Lane::Quiet);

    world.explorer.update(cx, |e, cx| {
        e.set_selection(
            bulk.iter(),
            Some(Path::new("C:\\x\\bulk0.bin")),
            Some(Path::new("C:\\x\\bulk1.bin")),
            cx,
        );
    });
    cx.executor().advance_clock(Duration::from_millis(400));
    cx.run_until_parked();
    assert_eq!(fake.asked(), 1, "three hundred selected: nothing is asked");
}

#[test]
fn a_folders_inside_is_asked_again_only_once_its_answer_is_old() {
    let mut cache = Cache::default();
    let docs = folder("C:\\x", "docs");
    let start = Instant::now();
    let first = cache.plan(&docs, start, SumsWant::default());
    assert!(first.has(Kind::Inside));
    cache.asking(&docs, first, start);
    let counted = |files, done| {
        Part::Inside(glint_model::aware::Inside {
            files,
            folders: 0,
            bytes: files * 100,
            junk: 0,
            done,
            from_index: false,
        })
    };
    assert!(cache.take("C:\\x\\docs", counted(9, true)));
    assert!(
        !cache
            .plan(&docs, start + Duration::from_secs(5), SumsWant::default())
            .has(Kind::Inside),
        "asked a moment ago"
    );
    let again = cache.plan(&docs, start + INSIDE_FRESH, SumsWant::default());
    assert!(again.has(Kind::Inside), "old enough to ask again");
    cache.asking(&docs, again, start + INSIDE_FRESH);
    let known = |cache: &Cache| cache.probed(&docs).and_then(|p| p.inside).map(|i| (i.files, i.done));
    assert!(
        !cache.take("C:\\x\\docs", counted(2, false)),
        "a count behind the last one changes nothing"
    );
    assert_eq!(known(&cache), Some((9, true)), "the old answer stays meanwhile");
    assert!(cache.take("C:\\x\\docs", counted(7, true)));
    assert_eq!(known(&cache), Some((7, true)), "until the new count is done");
}

#[test]
fn what_a_stopped_look_never_answered_is_asked_again_at_once() {
    let mut cache = Cache::default();
    let docs = folder("C:\\x", "docs");
    let notes = file("C:\\x", "notes.txt", 100, 0);
    let start = Instant::now();
    let soon = start + Duration::from_secs(5);
    for entry in [&docs, &notes] {
        let want = cache.plan(entry, start, SumsWant::default());
        cache.asking(entry, want, start);
        // The look is stopped before anything about it came in.
        cache.unasked(entry.path.to_str().unwrap(), want);
    }
    assert!(cache.plan(&docs, soon, SumsWant::default()).has(Kind::Inside));
    assert!(cache.plan(&notes, soon, SumsWant::default()).has(Kind::OpensWith));
    // A folder counted before is not: its last count shows until it is due again.
    let want = cache.plan(&docs, soon, SumsWant::default());
    cache.asking(&docs, want, soon);
    let counted = glint_model::aware::Inside {
        files: 3,
        folders: 0,
        bytes: 300,
        junk: 0,
        done: true,
        from_index: false,
    };
    assert!(cache.take("C:\\x\\docs", Part::Inside(counted)));
    let later = soon + INSIDE_FRESH;
    let again = cache.plan(&docs, later, SumsWant::default());
    assert!(again.has(Kind::Inside));
    cache.asking(&docs, again, later);
    cache.unasked(docs.path.to_str().unwrap(), again);
    assert!(
        !cache
            .plan(&docs, later + Duration::from_secs(5), SumsWant::default())
            .has(Kind::Inside)
    );
}

#[test]
fn a_files_app_is_asked_again_once_its_answer_is_old_or_every_app_is_forgotten() {
    let mut cache = Cache::default();
    let notes = file("C:\\x", "notes.txt", 100, 0);
    let todo = file("C:\\x", "todo.txt", 100, 0);
    let start = Instant::now();
    for (entry, path) in [(&notes, "C:\\x\\notes.txt"), (&todo, "C:\\x\\todo.txt")] {
        let want = cache.plan(entry, start, SumsWant::default());
        assert!(want.has(Kind::OpensWith));
        cache.asking(entry, want, start);
        assert!(cache.take(path, Part::OpensWith("Notepad".into())));
    }
    let soon = start + Duration::from_secs(5);
    assert!(
        !cache.plan(&notes, soon, SumsWant::default()).has(Kind::OpensWith),
        "asked a moment ago"
    );
    assert!(
        cache
            .plan(&notes, start + OPENS_WITH_FRESH, SumsWant::default())
            .has(Kind::OpensWith),
        "old enough to ask again"
    );
    cache.forget_apps();
    for entry in [&notes, &todo] {
        assert_eq!(cache.probed(entry).and_then(|p| p.opens_with.as_deref()), None);
        assert!(
            cache.plan(entry, soon, SumsWant::default()).has(Kind::OpensWith),
            "forgotten, so asked again at once"
        );
    }
}

#[test]
fn only_the_most_recently_asked_paths_are_kept_and_forgetting_is_not_case_sensitive() {
    let mut cache = Cache::default();
    let now = Instant::now();
    for n in 0..(MOST_KEPT + 100) {
        let entry = file("C:\\x", &format!("f{n}.bin"), 5000, 0);
        let want = cache.plan(&entry, now, SumsWant::default());
        cache.asking(&entry, want, now);
    }
    assert!(cache.len() <= MOST_KEPT);
    let newest = file("C:\\x", &format!("f{}.bin", MOST_KEPT + 99), 5000, 0);
    assert!(cache.probed(&newest).is_some(), "the newest survives");
    assert!(
        cache.probed(&file("C:\\x", "f0.bin", 5000, 0)).is_none(),
        "the oldest went"
    );
    cache.forget("C:\\X\\F500.BIN");
    assert!(cache.probed(&file("C:\\x", "f500.bin", 5000, 0)).is_none());
}

#[test]
fn the_longest_drive_root_decides_whether_a_path_is_on_a_fixed_disk() {
    let roots = Roots(vec![
        ("c:\\".into(), true),
        ("c:\\share\\".into(), false),
        ("z:\\".into(), false),
    ]);
    assert!(roots.fixed("C:\\Users\\a.txt"));
    assert!(!roots.fixed("C:\\Share\\a.txt"));
    assert!(!roots.fixed("Z:\\a.txt"));
    assert!(!roots.fixed("Q:\\a.txt"));
}

#[gpui_kit::test]
fn forgetting_a_path_makes_it_askable_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Fake::new();
    let world = world(cx, &fake, &empty_disk(), "C:\\x");
    let entry = a_file("a.bin");
    look_ahead(cx, &world, std::slice::from_ref(&entry));
    world.aware.update(cx, |aware, _| aware.forget("C:\\X\\A.BIN"));
    assert!(world.aware.read_with(cx, |a, _| a.probed(&entry).is_none()));
    look_ahead(cx, &world, std::slice::from_ref(&entry));
    assert_eq!(fake.asked(), 2);
}

fn secs(n: &[u64]) -> Vec<Duration> {
    n.iter().map(|s| Duration::from_secs(*s)).collect()
}

#[test]
fn buckets_are_two_seconds_wide_with_the_newest_last_and_stop_at_255() {
    assert_eq!(buckets(&[]), [0; 30]);
    let one = buckets(&secs(&[1]));
    assert_eq!((one[29], one.iter().map(|n| u32::from(*n)).sum::<u32>()), (1, 1));
    let old = buckets(&secs(&[59]));
    assert_eq!((old[0], old.iter().map(|n| u32::from(*n)).sum::<u32>()), (1, 1));
    assert_eq!(buckets(&secs(&[60, 400])), [0; 30], "a minute old is gone");
    let two_apart = buckets(&secs(&[1, 2, 3]));
    assert_eq!(
        (two_apart[29], two_apart[28]),
        (1, 2),
        "0-1 s and 2-3 s are two buckets"
    );
    let crowd = buckets(&vec![Duration::from_secs(1); 300]);
    assert_eq!(crowd[29], 255);
}

#[test]
fn a_folder_is_changing_with_three_beats_in_ten_seconds_and_not_with_fewer_or_older() {
    let start = Instant::now();
    let mut pulses = Pulses::default();
    pulses.beat("C:\\x\\", start);
    pulses.beat("c:\\X", start + Duration::from_secs(1));
    let now = start + Duration::from_secs(3);
    assert!(!pulses.changing("C:\\x", now), "two beats are not enough");
    pulses.beat("C:\\x", start + Duration::from_secs(2));
    assert!(pulses.changing("C:\\x", now));
    assert!(
        !pulses.changing("C:\\x", start + Duration::from_secs(20)),
        "the beats are old"
    );
    assert!(
        pulses.pulse("C:\\x", start + Duration::from_secs(20)).is_some(),
        "but still in the minute"
    );
    assert!(pulses.pulse("C:\\x", start + Duration::from_secs(90)).is_none());
    assert!(pulses.pulse("C:\\other", now).is_none());
}

#[test]
fn the_pulses_keep_at_most_sixteen_folders_and_the_one_beaten_longest_ago_goes() {
    let start = Instant::now();
    let mut pulses = Pulses::default();
    for n in 0..17u64 {
        pulses.beat(&format!("C:\\f{n}"), start + Duration::from_millis(n));
    }
    let now = start + Duration::from_secs(1);
    assert!(pulses.pulse("C:\\f0", now).is_none());
    assert!(pulses.pulse("C:\\f16", now).is_some());
    assert!(pulses.pulse("C:\\f1", now).is_some());
}

#[gpui_kit::test]
fn a_change_in_the_shown_folder_tells_the_views_and_one_elsewhere_does_not(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Fake::new();
    let world = world(cx, &fake, &empty_disk(), "C:\\x");
    let heard = count_notices(cx, &world.aware);
    cx.update(|cx| core_bridge::emit(cx, CoreEvent::DirChanged("C:\\other".into())));
    // One that is only to be read again isn't changing.
    cx.update(|cx| core_bridge::emit(cx, CoreEvent::DirStale("C:\\x".into())));
    cx.run_until_parked();
    assert_eq!(heard.get(), 0);
    assert!(world.aware.read_with(cx, |a, _| a.pulse("C:\\x").is_none()));
    for _ in 0..3 {
        cx.update(|cx| core_bridge::emit(cx, CoreEvent::DirChanged("c:\\X".into())));
    }
    cx.run_until_parked();
    assert!(heard.get() >= 1);
    let (changing, pulse) = world
        .aware
        .read_with(cx, |a, _| (a.changing("C:\\x"), a.pulse("C:\\x")));
    assert!(changing);
    assert_eq!(pulse.map(|p| p[29]), Some(3));
    let before = heard.get();
    cx.executor().advance_clock(Duration::from_secs(11));
    cx.run_until_parked();
    assert!(heard.get() > before, "told again when the changes should have stopped");
}

#[gpui_kit::test]
fn the_clipboard_is_read_when_its_count_moves_and_not_otherwise(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Fake::new();
    let world = world(cx, &fake, &empty_disk(), "C:\\x");
    let (mut visual, _) = testing::open_window(cx, |_, cx| cx.new(|_| Blank));
    visual.update(|window, _| window.activate_window());
    let heard = count_notices(cx, &world.aware);
    assert_eq!(world.aware.read_with(&visual, |a, _| a.clip().clone()), Clip::Empty);

    fake.seq.set(7);
    *fake.clip.borrow_mut() = Clip::Files {
        count: 3,
        mode: ClipboardMode::Cut,
        from: Some("C:\\x".into()),
        names: vec!["a".into()],
    };
    visual.executor().advance_clock(Duration::from_millis(800));
    visual.run_until_parked();
    let now = world.aware.read_with(&visual, |a, _| a.clip().clone());
    assert!(
        matches!(
            now,
            Clip::Files {
                count: 3,
                mode: ClipboardMode::Cut,
                ..
            }
        ),
        "{now:?}"
    );
    assert_eq!((heard.get(), fake.clip_reads.get()), (1, 1));

    visual.executor().advance_clock(Duration::from_millis(800));
    visual.run_until_parked();
    assert_eq!(fake.clip_reads.get(), 1, "the same count asks nothing");

    fake.seq.set(8);
    visual.executor().advance_clock(Duration::from_millis(800));
    visual.run_until_parked();
    assert_eq!(fake.clip_reads.get(), 2);
    assert_eq!(heard.get(), 1, "the same clipboard again tells nobody");
}

#[gpui_kit::test]
fn a_change_of_the_clipboard_is_read_though_the_reading_before_it_still_waits(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Fake::new();
    let world = world(cx, &fake, &empty_disk(), "C:\\x");
    let (asleep, answer) = async_channel::bounded(1);
    *fake.slow.borrow_mut() = Some(answer);
    fake.seq.set(1);
    world.aware.update(cx, Aware::look_at_clipboard);
    cx.run_until_parked();
    assert_eq!(world.aware.read_with(cx, |a, _| a.clip().clone()), Clip::Empty);

    *fake.clip.borrow_mut() = Clip::Picture;
    fake.seq.set(2);
    world.aware.update(cx, Aware::look_at_clipboard);
    cx.run_until_parked();
    assert_eq!(world.aware.read_with(cx, |a, _| a.clip().clone()), Clip::Picture);
    assert!(asleep.is_closed(), "the first answer would come too late");
}

#[gpui_kit::test]
fn a_copied_path_is_offered_unless_it_leads_to_the_place_on_screen(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Fake::new();
    let world = world(cx, &fake, &empty_disk(), "C:\\x");
    let offered = |cx: &mut TestAppContext, shown: &str| {
        let shown = Location::parse(shown);
        world
            .aware
            .read_with(cx, |aware, _| aware.copied_path(&shown).map(str::to_owned))
    };
    assert_eq!(offered(cx, "C:\\x"), None);
    *fake.clip.borrow_mut() = Clip::Path("C:\\x\\a.bin".into());
    fake.seq.set(1);
    world.aware.update(cx, Aware::look_at_clipboard);
    cx.run_until_parked();
    assert_eq!(offered(cx, "C:\\x").as_deref(), Some("C:\\x\\a.bin"));
    assert_eq!(offered(cx, "").as_deref(), Some("C:\\x\\a.bin"));
    assert_eq!(offered(cx, "c:\\X\\A.BIN\\"), None);
}

const SHA256_ABC: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

/// Puts `text` on the fake's clipboard.
fn copy_text(cx: &mut VisualTestContext, fake: &Fake, text: &str) {
    *fake.clip.borrow_mut() = Clip::Text(copied_hash(text));
    fake.seq.set(fake.seq.get() + 1);
    cx.executor().advance_clock(Duration::from_millis(800));
    cx.run_until_parked();
}

#[gpui_kit::test]
fn a_checksum_on_the_clipboard_has_the_one_selected_file_checked_on_the_quiet_lane(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Fake::new();
    let world = world(cx, &fake, &empty_disk(), "C:\\x");
    let (mut visual, _) = testing::open_window(cx, |_, cx| cx.new(|_| Blank));
    visual.update(|window, _| window.activate_window());
    let entry = a_file("a.bin");
    world
        .explorer
        .update(&mut visual, |e, cx| e.select_only(Some(Path::new("C:\\x\\a.bin")), cx));
    visual
        .executor()
        .advance_clock(SELECTION_SETTLES + Duration::from_millis(10));
    visual.run_until_parked();
    let first = fake.asked();
    assert!(
        fake.calls
            .borrow()
            .iter()
            .all(|call| call.wants.iter().all(|w| w.sums.is_empty())),
        "nothing to compare with"
    );
    // The look at the selection has ended long before anything is copied.
    fake.senders.borrow()[first - 1].close();
    visual.run_until_parked();

    // The person copies the checksum from the download page: the selected file is looked at again for it.
    copy_text(&mut visual, &fake, &format!("  {}\r\n", SHA256_ABC.to_uppercase()));
    assert!(world.aware.read_with(&visual, |a, _| a.copied().is_some()));
    assert_eq!(fake.asked(), first + 1);
    {
        let calls = fake.calls.borrow();
        let call = calls.last().expect("a call");
        assert_eq!(call.lane, Lane::Quiet);
        assert_eq!(call.wants.len(), 1);
        assert!(
            call.wants[0].sums.has(Algo::Sha256)
                && call.wants[0].sums.has(Algo::Blake3)
                && !call.wants[0].sums.has(Algo::Sha512)
        );
        assert!(!call.wants[0].has(Kind::Origin), "only what wasn't asked about before");
    }
    // Its checksums come in, and the file agrees.
    let call = fake.asked() - 1;
    fake.send(
        call,
        "C:\\x\\a.bin",
        Part::Sums(Sums {
            sha256: Some(SHA256_ABC.into()),
            blake3: Some("0".repeat(64)),
            ..Sums::default()
        }),
    );
    visual.run_until_parked();
    let said = world
        .aware
        .read_with(&visual, |a, _| verdict(a.probed(&entry)?.sums.as_ref()?, a.copied()?));
    assert_eq!(said, Some(Verdict::Match(Algo::Sha256)));

    // Text that is not a checksum takes the comparison away.
    copy_text(&mut visual, &fake, "hello");
    assert!(world.aware.read_with(&visual, |a, _| a.copied().is_none()));
}

#[gpui_kit::test]
fn only_one_file_of_a_size_worth_reading_is_checked_against_a_copied_checksum(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Fake::new();
    let world = world(cx, &fake, &empty_disk(), "C:\\x");
    let (mut visual, _) = testing::open_window(cx, |_, cx| cx.new(|_| Blank));
    visual.update(|window, _| window.activate_window());
    copy_text(&mut visual, &fake, SHA256_ABC);
    assert!(world.aware.read_with(&visual, |a, _| a.copied().is_some()));
    let sums_asked = |fake: &Fake| {
        fake.calls
            .borrow()
            .iter()
            .flat_map(|c| c.wants.iter())
            .filter(|w| !w.sums.is_empty())
            .count()
    };
    // Many files, folders and a file past the cap ask nothing for it.
    let many: Vec<FileEntry> = (0..5).map(|n| a_file(&format!("m{n}.bin"))).collect();
    look_ahead(cx, &world, &many);
    let huge = file("C:\\x", "huge.iso", HASH_CAP + 1, 0);
    look_ahead(cx, &world, std::slice::from_ref(&huge));
    look_ahead(cx, &world, &[folder("C:\\x", "d")]);
    assert_eq!(sums_asked(&fake), 0);
    // One file at the cap is checked; the same file again, and the right-click's look for now, ask nothing more.
    let edge = file("C:\\x", "edge.iso", HASH_CAP, 0);
    look_ahead(cx, &world, std::slice::from_ref(&edge));
    assert_eq!(sums_asked(&fake), 1);
    let quiet = fake.asked() - 1;
    look_ahead(cx, &world, std::slice::from_ref(&edge));
    assert_eq!(fake.asked(), quiet + 1, "the same file again asks nothing");
    // The menu's look takes over the other parts, not the checksums, and the run reading the file goes on.
    assert!(look_now(cx, &world, std::slice::from_ref(&edge)));
    assert_eq!(fake.asked(), quiet + 2);
    assert_eq!(fake.calls.borrow()[quiet + 1].lane, Lane::Now);
    assert_eq!(sums_asked(&fake), 1, "the checksums stay with the quiet run");
    assert!(!fake.stopped(quiet), "and it is not ended");
}

#[gpui_kit::test]
fn a_copied_md5_or_sha1_has_the_file_read_for_that_one_checksum(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Fake::new();
    let world = world(cx, &fake, &empty_disk(), "C:\\x");
    let (mut visual, _) = testing::open_window(cx, |_, cx| cx.new(|_| Blank));
    visual.update(|window, _| window.activate_window());
    let sums_of_last = |fake: &Fake| fake.calls.borrow().last().expect("a call").wants[0].sums;
    copy_text(&mut visual, &fake, "d41d8cd98f00b204e9800998ecf8427e");
    look_ahead(cx, &world, &[a_file("m.bin")]);
    assert_eq!(sums_of_last(&fake), SumsWant::of(Algo::Md5));
    copy_text(&mut visual, &fake, "da39a3ee5e6b4b0d3255bfef95601890afd80709");
    look_ahead(cx, &world, &[a_file("n.bin")]);
    assert_eq!(sums_of_last(&fake), SumsWant::of(Algo::Sha1));
}

#[gpui_kit::test]
fn a_menu_does_not_wait_for_a_file_that_is_being_read_for_its_checksums(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Fake::new();
    let world = world(cx, &fake, &empty_disk(), "C:\\x");
    let (mut visual, _) = testing::open_window(cx, |_, cx| cx.new(|_| Blank));
    visual.update(|window, _| window.activate_window());
    copy_text(&mut visual, &fake, SHA256_ABC);
    let entry = a_file("a.bin");
    look_ahead(cx, &world, std::slice::from_ref(&entry));
    let wants = fake.calls.borrow().last().expect("a call").wants[0];
    // Everything but the checksums comes in.
    let call = fake.asked() - 1;
    if wants.has(Kind::Origin) {
        fake.send(
            call,
            "C:\\x\\a.bin",
            Part::Origin(Origin {
                host: String::new(),
                blocked: false,
            }),
        );
    }
    if wants.has(Kind::LockedBy) {
        fake.send(call, "C:\\x\\a.bin", Part::LockedBy(Vec::new()));
    }
    if wants.has(Kind::OpensWith) {
        fake.send(call, "C:\\x\\a.bin", Part::OpensWith("Notepad".into()));
    }
    if wants.has(Kind::Twins) {
        fake.send(call, "C:\\x\\a.bin", Part::Twins(Vec::new()));
    }
    visual.run_until_parked();
    assert!(
        world.aware.read_with(&visual, |a, _| a.settling(&entry)),
        "still reading it"
    );
    assert!(
        world.aware.read_with(&visual, |a, _| a.answered(&entry)),
        "but nothing a menu shows waits for that"
    );
}

#[test]
fn files_on_the_clipboard_say_how_many_the_first_names_and_the_folder_they_share() {
    let paths: Vec<String> = (0..7).map(|n| format!("C:\\docs\\f{n}.txt")).collect();
    match clip::files_clip(&paths, ClipboardMode::Copy) {
        Some(Clip::Files {
            count,
            mode,
            from,
            names,
        }) => {
            assert_eq!((count, mode), (7, ClipboardMode::Copy));
            assert_eq!(from.as_deref(), Some("C:\\docs"));
            assert_eq!(names.len(), 5);
            assert_eq!(names[0], "f0.txt");
        }
        other => panic!("{other:?}"),
    }
    let mixed = vec!["C:\\a\\x.txt".to_string(), "C:\\b\\y.txt".to_string()];
    assert!(matches!(
        clip::files_clip(&mixed, ClipboardMode::Cut),
        Some(Clip::Files {
            from: None,
            mode: ClipboardMode::Cut,
            ..
        })
    ));
    assert!(clip::files_clip(&[], ClipboardMode::Copy).is_none());
    let arabic = vec!["C:\\وثائق\\تقرير الربع 1.pdf".to_string()];
    assert!(matches!(
        clip::files_clip(&arabic, ClipboardMode::Copy),
        Some(Clip::Files { names, .. }) if names == vec!["تقرير الربع 1.pdf".to_string()]
    ));
}

#[gpui_kit::test]
fn resting_on_an_item_asks_about_it_after_a_moment_and_leaving_sooner_asks_nothing(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Fake::new();
    let _world = world(cx, &fake, &empty_disk(), "C:\\x");
    // The pointer comes to a row and stays: the view keeps the task.
    let staying = cx.update(|cx| rest_on(a_file("a.bin"), cx));
    assert!(staying.is_some());
    cx.executor()
        .advance_clock(RESTS_FOR.saturating_sub(Duration::from_millis(20)));
    cx.run_until_parked();
    assert_eq!(fake.asked(), 0, "not before it has rested");
    cx.executor().advance_clock(Duration::from_millis(40));
    cx.run_until_parked();
    assert_eq!(fake.asked(), 1);
    assert_eq!(fake.calls.borrow()[0].lane, Lane::Quiet);
    assert_eq!(fake.calls.borrow()[0].paths, vec!["C:\\x\\a.bin".to_string()]);

    // It crosses another row without staying: the view drops the task, and nothing is asked.
    let crossing = cx.update(|cx| rest_on(a_file("b.bin"), cx));
    drop(crossing);
    cx.executor().advance_clock(Duration::from_millis(400));
    cx.run_until_parked();
    assert_eq!(fake.asked(), 1);
}

#[gpui_kit::test]
fn resting_asks_nothing_when_the_app_has_no_entity(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    cx.update(testing::init);
    assert!(cx.update(|cx| rest_on(a_file("a.bin"), cx)).is_none());
}

#[gpui_kit::test]
fn a_look_that_asks_nothing_leaves_the_selection_being_counted_and_keeps_its_answers(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Fake::new();
    let world = world(cx, &fake, &empty_disk(), "C:\\x");
    // A file looked at before, whose run has ended: nothing about it is left to ask.
    let known = a_file("a.bin");
    look_ahead(cx, &world, std::slice::from_ref(&known));
    fake.senders.borrow()[0].close();
    cx.run_until_parked();
    // Two folders are selected, and the quiet lane counts them for the status bar.
    let chosen = [folder("C:\\x", "one"), folder("C:\\x", "two")];
    look_ahead(cx, &world, &chosen);
    assert_eq!(fake.asked(), 2);
    fake.send(1, "C:\\x\\one", count(3, true));
    cx.run_until_parked();
    // The pointer rests on rows that need nothing: the file known already, and a file on a network drive.
    look_ahead(cx, &world, std::slice::from_ref(&known));
    look_ahead(cx, &world, &[file("Z:\\n", "far.bin", 5000, 0)]);
    assert_eq!(fake.asked(), 2, "nothing is asked about them");
    assert!(!fake.stopped(1), "the selection is still being counted");
    assert!(world.aware.read_with(cx, |aware, _| aware.settling(&chosen[1])));
    // The second folder's count comes in on the run that went on, and is kept with the first.
    fake.send(1, "C:\\x\\two", count(4, true));
    cx.run_until_parked();
    assert_eq!(files_in(cx, &world, &chosen[0]), Some((3, true)));
    assert_eq!(files_in(cx, &world, &chosen[1]), Some((4, true)));
}

#[gpui_kit::test]
fn closing_a_menu_leaves_the_selection_being_counted(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Fake::new();
    let world = world(cx, &fake, &folders_disk(), "C:\\x");
    select(cx, &world, &["C:\\x\\one", "C:\\x\\two"]);
    assert_eq!(fake.asked(), 1);
    let chosen = [folder("C:\\x", "one"), folder("C:\\x", "two")];
    // The right-click's menu for the two asks only whether Windows marked them as downloaded (folders have no
    // mark), and closes.
    assert!(
        !world
            .aware
            .update(cx, |aware, cx| aware.look_now_for(&chosen, Kind::Origin, cx))
    );
    world.aware.update(cx, Aware::rest);
    assert!(!fake.stopped(0), "the status bar still waits for their size");
    fake.send(0, "C:\\x\\two", count(4, true));
    cx.run_until_parked();
    assert_eq!(files_in(cx, &world, &chosen[1]), Some((4, true)));
}

#[gpui_kit::test]
fn a_count_a_closed_menu_left_unfinished_is_taken_up_again_for_the_selection(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Fake::new();
    let world = world(cx, &fake, &folders_disk(), "C:\\x");
    select(cx, &world, &["C:\\x\\one"]);
    assert_eq!(fake.asked(), 1);
    let one = folder("C:\\x", "one");
    // The right-click takes the count over on the lane for now, and the quiet run, about nothing else, ends.
    assert!(look_now(cx, &world, std::slice::from_ref(&one)));
    assert_eq!(fake.calls.borrow()[1].lane, Lane::Now);
    assert!(fake.stopped(0));
    // Part of the count comes in, and the menu closes before the rest.
    fake.send(1, "C:\\x\\one", count(2, false));
    cx.run_until_parked();
    world.aware.update(cx, Aware::rest);
    assert!(fake.stopped(1));
    // The folder is still selected: it is counted again, quietly.
    assert_eq!(fake.asked(), 3, "the count is asked for again");
    {
        let calls = fake.calls.borrow();
        assert_eq!(calls[2].lane, Lane::Quiet);
        assert_eq!(calls[2].paths, vec!["C:\\x\\one".to_string()]);
        assert!(calls[2].wants[0].has(Kind::Inside));
    }
    assert_eq!(
        files_in(cx, &world, &one),
        Some((2, false)),
        "what was counted shows meanwhile"
    );
    fake.send(2, "C:\\x\\one", count(5, true));
    cx.run_until_parked();
    assert_eq!(files_in(cx, &world, &one), Some((5, true)));
}

#[gpui_kit::test]
fn a_look_at_another_row_asks_after_it_what_the_selection_was_still_counting(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Fake::new();
    let world = world(cx, &fake, &folders_disk(), "C:\\x");
    select(cx, &world, &["C:\\x\\one", "C:\\x\\two"]);
    fake.send(0, "C:\\x\\one", count(3, true));
    cx.run_until_parked();
    // The pointer rests on a file nothing is known about: the quiet run makes way for it.
    look_ahead(cx, &world, &[a_file("a.bin")]);
    assert!(fake.stopped(0));
    assert_eq!(fake.asked(), 2);
    assert_eq!(
        fake.calls.borrow()[1].paths,
        vec!["C:\\x\\a.bin".to_string(), "C:\\x\\two".to_string()],
        "the row first, then the folder whose count was let go (the other one was counted)"
    );
    fake.send(1, "C:\\x\\two", count(4, true));
    cx.run_until_parked();
    assert_eq!(files_in(cx, &world, &folder("C:\\x", "one")), Some((3, true)));
    assert_eq!(files_in(cx, &world, &folder("C:\\x", "two")), Some((4, true)));
}

#[gpui_kit::test]
fn a_folder_added_to_the_selection_leaves_the_others_being_counted(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Fake::new();
    let world = world(cx, &fake, &folders_disk(), "C:\\x");
    select(cx, &world, &["C:\\x\\one", "C:\\x\\two"]);
    assert_eq!(fake.asked(), 1);
    // Ctrl+click adds a third folder while the first two are still being counted.
    select(cx, &world, &["C:\\x\\one", "C:\\x\\two", "C:\\x\\three"]);
    assert_eq!(fake.asked(), 2);
    assert!(fake.stopped(0));
    let mut asked = fake.calls.borrow()[1].paths.clone();
    asked.sort();
    assert_eq!(
        asked,
        vec![
            "C:\\x\\one".to_string(),
            "C:\\x\\three".to_string(),
            "C:\\x\\two".to_string()
        ],
        "the folders the stopped run was counting are asked again with the new one"
    );
}

#[gpui_kit::test]
fn a_look_for_now_that_ends_the_selections_count_has_it_asked_again_quietly(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Fake::new();
    let world = world(cx, &fake, &folders_disk(), "C:\\x");
    select(cx, &world, &["C:\\x\\one"]);
    // The right-click takes the count over on the lane for now.
    assert!(look_now(cx, &world, &[folder("C:\\x", "one")]));
    assert_eq!(fake.asked(), 2);
    // Before it is done, something else on screen asks for a file's facts at once; the folder stays selected.
    assert!(look_now(cx, &world, &[a_file("a.bin")]));
    assert!(fake.stopped(1));
    assert_eq!(fake.asked(), 4);
    let calls = fake.calls.borrow();
    assert_eq!(
        (calls[2].lane, calls[2].paths.clone()),
        (Lane::Now, vec!["C:\\x\\a.bin".to_string()])
    );
    assert_eq!(
        (calls[3].lane, calls[3].paths.clone()),
        (Lane::Quiet, vec!["C:\\x\\one".to_string()]),
        "the folder is counted again, quietly"
    );
}

#[test]
fn a_count_that_was_not_done_when_its_look_stopped_is_asked_again_at_once() {
    let mut cache = Cache::default();
    let docs = folder("C:\\x", "docs");
    let start = Instant::now();
    let want = cache.plan(&docs, start, SumsWant::default());
    cache.asking(&docs, want, start);
    assert!(cache.take("C:\\x\\docs", count(2, false)));
    // The look is stopped while the walk is going: the folder holds at least two files, and nothing will say more.
    assert!(cache.unasked(docs.path.to_str().unwrap(), want).has(Kind::Inside));
    let soon = start + Duration::from_secs(5);
    assert!(cache.plan(&docs, soon, SumsWant::default()).has(Kind::Inside));
    assert_eq!(
        cache
            .probed(&docs)
            .and_then(|probed| probed.inside)
            .map(|inside| inside.files),
        Some(2),
        "what was counted shows until the new count passes it"
    );
}
