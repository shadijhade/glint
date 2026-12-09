use super::*;
use crate::explorer::fake::{FakeDisk, file};
use crate::explorer::types::ReadingNote;
use crate::testing;
use gpui_kit::AppContext as _;
use gpui_kit::TestAppContext;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

const ARCHIVE: &str = r"C:\big.tar.gz";

/// An explorer on a fake disk whose `big.tar.gz` takes its time (`gate.close()` ends it), a probe that says
/// what `reads` holds, and every note the notice was told.
struct Rig {
    explorer: gpui_kit::Entity<Explorer>,
    gate: async_channel::Sender<()>,
    reads: Arc<Mutex<Option<ArchiveRead>>>,
    cancelled: Arc<Mutex<Vec<String>>>,
    notes: Rc<RefCell<Vec<ReadingNote>>>,
}

fn rig(cx: &mut TestAppContext) -> Rig {
    cx.update(testing::init);
    let disk = FakeDisk::new();
    disk.folder(ARCHIVE, vec![file(ARCHIVE, "inside.txt", 1, 1)]);
    let gate = disk.hold(ARCHIVE);
    let reads = Arc::new(Mutex::new(None));
    let cancelled = Arc::new(Mutex::new(Vec::new()));
    let notes = Rc::new(RefCell::new(Vec::new()));
    let (asked, stopped, heard) = (reads.clone(), cancelled.clone(), notes.clone());
    cx.update(|cx| {
        cx.set_global(ArchiveProbe {
            progress: Arc::new(move |_| asked.lock().unwrap().clone()),
            cancel: Arc::new(move |path| stopped.lock().unwrap().push(path.to_string())),
        });
    });
    let explorer = cx.update(|cx| cx.new(|cx| Explorer::new(disk.source(), cx)));
    cx.update(|cx| {
        cx.subscribe(&explorer, move |_, event: &ExplorerEvent, _| {
            if let ExplorerEvent::Reading(note) = event {
                heard.borrow_mut().push(note.clone());
            }
        })
        .detach();
    });
    Rig {
        explorer,
        gate,
        reads,
        cancelled,
        notes,
    }
}

impl Rig {
    fn navigate(&self, cx: &mut TestAppContext) -> Task<bool> {
        self.explorer.update(cx, |e, cx| {
            e.navigate_task(Location::from_path(ARCHIVE), NavOptions::default(), cx)
        })
    }

    fn wait(cx: &mut TestAppContext, millis: u64) {
        cx.executor().advance_clock(Duration::from_millis(millis));
        cx.run_until_parked();
    }

    fn reading(&self, done: u64, total: u64) {
        *self.reads.lock().unwrap() = Some(ArchiveRead {
            archive: ARCHIVE.to_string(),
            done,
            total,
        });
    }
}

fn progress(done: u64, total: u64) -> ReadingNote {
    ReadingNote::Progress {
        target: ARCHIVE.to_string(),
        archive: ARCHIVE.to_string(),
        done,
        total,
    }
}

#[gpui_kit::test]
fn a_folder_that_takes_a_moment_says_how_far_the_archive_read_has_come(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let rig = rig(cx);
    let opening = rig.navigate(cx);
    // Not before 400 ms: a quick folder never shows it.
    rig.reading(10, 100);
    Rig::wait(cx, 300);
    assert!(rig.notes.borrow().is_empty());
    Rig::wait(cx, 150);
    assert_eq!(*rig.notes.borrow(), [progress(10, 100)]);
    // Then every 250 ms, with where it has got to.
    rig.reading(60, 100);
    Rig::wait(cx, 250);
    assert_eq!(rig.notes.borrow().last(), Some(&progress(60, 100)));
    // The folder arrives: the notice goes.
    rig.gate.close();
    assert!(cx.foreground_executor().block_test(opening));
    assert_eq!(
        rig.notes.borrow().last(),
        Some(&ReadingNote::Ended {
            target: ARCHIVE.to_string(),
            shown: true
        })
    );
    // And nothing is looked at afterwards.
    let told = rig.notes.borrow().len();
    Rig::wait(cx, 1000);
    assert_eq!(rig.notes.borrow().len(), told);
}

#[gpui_kit::test]
fn a_slow_folder_that_is_not_an_archive_read_shows_nothing(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let rig = rig(cx);
    let opening = rig.navigate(cx);
    // Core has no read of an archive going: nothing to say, however long it takes.
    Rig::wait(cx, 2000);
    rig.gate.close();
    assert!(cx.foreground_executor().block_test(opening));
    assert!(rig.notes.borrow().is_empty());
}

#[gpui_kit::test]
fn stop_cancels_the_read_and_the_notice_is_not_shown_again_meanwhile(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let rig = rig(cx);
    let opening = rig.navigate(cx);
    rig.reading(10, 100);
    Rig::wait(cx, 450);
    assert_eq!(rig.notes.borrow().len(), 1);
    // Stop (the notice's button): core is asked to stop reading, whatever case the path is in.
    rig.explorer
        .update(cx, |_, cx| Explorer::stop_archive_reading(r"C:\BIG.tar.gz", cx));
    cx.run_until_parked();
    assert_eq!(*rig.cancelled.lock().unwrap(), [r"C:\BIG.tar.gz"]);
    // The read winds down slowly; the notice does not come back.
    rig.reading(20, 100);
    Rig::wait(cx, 1000);
    assert_eq!(rig.notes.borrow().len(), 1);
    // Its listing then fails as cancelled, which says nothing, and the next time starts clean.
    rig.gate.close();
    let _ = cx.foreground_executor().block_test(opening);
    assert_eq!(rig.notes.borrow().len(), 1, "the notice was taken down by Stop itself");
    cx.update(|cx| assert!(cx.global::<ReadingStops>().0.is_empty()));
}

#[gpui_kit::test]
fn the_core_probe_reads_nothing_where_no_archive_is_being_read(_cx: &mut TestAppContext) {
    let probe = ArchiveProbe::core();
    assert_eq!((probe.progress)(r"C:\nothing-is-reading-this.tar.gz"), None);
    // Cancelling a read that is not there does nothing.
    (probe.cancel)(r"C:\nothing-is-reading-this.tar.gz");
}
