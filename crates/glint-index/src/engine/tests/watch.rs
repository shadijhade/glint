use super::*;

#[test]
fn stop_wakes_sleepers() {
    let stop = Arc::new(Stop::default());
    let sleeper = stop.clone();
    let started = Instant::now();
    let handle = thread::spawn(move || sleeper.sleep(Duration::from_secs(30)));
    thread::sleep(Duration::from_millis(20));
    stop.set();
    assert!(handle.join().unwrap());
    assert!(started.elapsed() < Duration::from_secs(5));
    assert!(stop.sleep(Duration::from_secs(30)));
}

/// A journal that lives in memory: `append` adds a record, and a wait ends once there's one at or past
/// where it started, as the real journal's blocking read does.
#[derive(Default)]
struct FakeJournal {
    state: Mutex<(i64, bool, bool)>,
    cv: Condvar,
    waits: std::sync::atomic::AtomicUsize,
}

impl FakeJournal {
    fn append(&self) {
        self.state.lock().unwrap().0 += 1;
        self.cv.notify_all();
    }

    /// Returns once `n` blocking reads have begun, however late the PC lets the watcher's thread begin them.
    fn reads_begun(&self, n: usize) {
        let deadline = Instant::now() + UNWOKEN;
        let mut state = self.state.lock().unwrap();
        while self.waits.load(Ordering::SeqCst) < n {
            let left = deadline.saturating_duration_since(Instant::now());
            assert!(
                !left.is_zero(),
                "{} of {n} blocking reads began",
                self.waits.load(Ordering::SeqCst)
            );
            state = self.cv.wait_timeout(state, left).unwrap().0;
        }
    }
}

struct Fake(Arc<FakeJournal>);

impl JournalWait for Fake {
    fn wait(&self, start: i64, _id: u64) -> io::Result<()> {
        let mut state = self.0.state.lock().unwrap();
        self.0.waits.fetch_add(1, Ordering::SeqCst);
        self.0.cv.notify_all();
        loop {
            if state.2 {
                state.2 = false;
                return Err(io::Error::other("cancelled"));
            }
            if state.1 {
                return Err(io::Error::other("journal gone"));
            }
            if state.0 > start {
                return Ok(());
            }
            state = self.0.cv.wait(state).unwrap();
        }
    }

    fn cancel(&self) {
        self.0.state.lock().unwrap().2 = true;
        self.0.cv.notify_all();
    }
}

fn watched(journal: &Arc<FakeJournal>, stop: &Stop) -> Watch {
    Watch::start(Box::new(Fake(journal.clone())), stop.shared(), 'C').unwrap()
}

/// Longer than a busy PC keeps a woken thread waiting: a wait given this long times out only when nothing woke it.
const UNWOKEN: Duration = Duration::from_secs(60);

#[test]
fn an_idle_journal_wakes_nobody_and_a_change_shows_at_once() {
    let (journal, stop) = (Arc::new(FakeJournal::default()), Stop::default());
    let mut watch = watched(&journal, &stop);
    // Idle: the wait returns only when its time is up, with one blocking read behind it and no polling.
    let started = Instant::now();
    assert_eq!(watch.wait(0, 1, Duration::from_millis(1000)), Idle::TimedOut);
    assert!(started.elapsed() >= Duration::from_millis(990));
    journal.reads_begun(1);
    assert_eq!(
        journal.waits.load(Ordering::SeqCst),
        1,
        "one blocking read for the whole idle second (was 4)"
    );
    // A change from another thread wakes the wait through the one read that waited for it, not a poll. How soon
    // depends on when the PC runs the two woken threads, which a busy PC can delay by seconds: shown, not judged.
    let mut worst = Duration::ZERO;
    for change in 1..=20 {
        let writer = journal.clone();
        let appended = Arc::new(Mutex::new(None));
        let at = appended.clone();
        let handle = thread::spawn(move || {
            thread::sleep(Duration::from_millis(30));
            *at.lock().unwrap() = Some(Instant::now());
            writer.append();
        });
        let cursor = i64::try_from(change).unwrap() - 1;
        assert_eq!(watch.wait(cursor, 1, UNWOKEN), Idle::Changed);
        let seen = Instant::now();
        handle.join().unwrap();
        assert_eq!(
            journal.waits.load(Ordering::SeqCst),
            change,
            "one blocking read for each change"
        );
        let latency = seen.duration_since(appended.lock().unwrap().unwrap());
        worst = worst.max(latency);
    }
    println!(
        "journal change to the index's thread awake: worst of 20 = {worst:?} (the poll made it up to 250 ms, 125 ms on average)"
    );
}

/// An app that asks what a drive's files take up wakes the index's thread, while the watcher's stays in the one read that
/// waits for a change.
#[test]
fn an_apps_question_wakes_the_index_and_a_change_still_does_after_it() {
    let (journal, stop) = (Arc::new(FakeJournal::default()), Stop::default());
    let mut watch = watched(&journal, &stop);
    stop.poke(disk_bit('D'));
    assert_eq!(
        watch.wait(0, 1, Duration::from_millis(20)),
        Idle::TimedOut,
        "another drive's"
    );
    stop.poke(disk_bit('C'));
    assert_eq!(watch.wait(0, 1, UNWOKEN), Idle::Asked);
    journal.reads_begun(1);
    journal.append();
    assert_eq!(watch.wait(0, 1, UNWOKEN), Idle::Changed);
    assert_eq!(journal.waits.load(Ordering::SeqCst), 1, "one blocking read all along");
}

#[test]
fn a_watch_ends_when_stopped_and_when_dropped_mid_wait() {
    let (journal, stop) = (Arc::new(FakeJournal::default()), Stop::default());
    let mut watch = watched(&journal, &stop);
    let shared = stop.shared();
    let stopper = thread::spawn(move || {
        thread::sleep(Duration::from_millis(30));
        shared.set();
    });
    assert_eq!(watch.wait(0, 1, Duration::from_secs(30)), Idle::Stopped);
    stopper.join().unwrap();
    // Dropped while its thread sits in the blocking read: the read is cancelled and the thread gone.
    let started = Instant::now();
    drop(watch);
    assert!(started.elapsed() < Duration::from_secs(2));
    // Dropped before its thread has begun to wait, and one never armed.
    let (fresh, journal) = (Stop::default(), Arc::new(FakeJournal::default()));
    drop(watched(&journal, &fresh));
    let journal = Arc::new(FakeJournal::default());
    let mut armed = watched(&journal, &fresh);
    assert_eq!(armed.wait(0, 1, Duration::from_millis(20)), Idle::TimedOut);
    drop(armed);
}

#[test]
fn a_failing_wait_is_told_so_the_index_polls_instead() {
    let (journal, stop) = (Arc::new(FakeJournal::default()), Stop::default());
    let mut watch = watched(&journal, &stop);
    journal.state.lock().unwrap().1 = true;
    journal.cv.notify_all();
    assert_eq!(watch.wait(0, 1, Duration::from_secs(10)), Idle::Failed);
}

#[test]
fn another_drives_poke_does_not_end_a_wait() {
    let stop = Stop::default();
    let shared = stop.shared();
    let poker = thread::spawn(move || {
        thread::sleep(Duration::from_millis(20));
        shared.poke(poke_bit('D'));
        thread::sleep(Duration::from_millis(20));
        shared.poke(poke_bit('c'));
    });
    let started = Instant::now();
    assert_eq!(
        stop.wait_poke(poke_bit('C'), Duration::from_secs(10)),
        Woken::Poked(poke_bit('C'))
    );
    assert!(started.elapsed() >= Duration::from_millis(35), "D's poke didn't count");
    assert_eq!(
        stop.wait_poke(poke_bit('C'), Duration::from_millis(10)),
        Woken::TimedOut,
        "taken once"
    );
    poker.join().unwrap();
    assert_eq!(poke_bit('1'), 0);
}
