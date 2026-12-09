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
}

struct Fake(Arc<FakeJournal>);

impl JournalWait for Fake {
    fn wait(&self, start: i64, _id: u64) -> io::Result<()> {
        self.0.waits.fetch_add(1, Ordering::SeqCst);
        let mut state = self.0.state.lock().unwrap();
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

#[test]
fn an_idle_journal_wakes_nobody_and_a_change_shows_at_once() {
    let (journal, stop) = (Arc::new(FakeJournal::default()), Stop::default());
    let mut watch = watched(&journal, &stop);
    // Idle: the wait returns only when its time is up, with one blocking read behind it and no polling.
    let started = Instant::now();
    assert_eq!(watch.wait(0, 1, Duration::from_millis(1000)), Idle::TimedOut);
    assert!(started.elapsed() >= Duration::from_millis(990));
    assert_eq!(
        journal.waits.load(Ordering::SeqCst),
        1,
        "one blocking read for the whole idle second (was 4)"
    );
    // A change from another thread: the wait ends within a few milliseconds of it.
    let mut worst = Duration::ZERO;
    for cursor in 0..20 {
        let writer = journal.clone();
        let appended = Arc::new(Mutex::new(None));
        let at = appended.clone();
        let handle = thread::spawn(move || {
            thread::sleep(Duration::from_millis(30));
            *at.lock().unwrap() = Some(Instant::now());
            writer.append();
        });
        assert_eq!(watch.wait(cursor, 1, Duration::from_secs(10)), Idle::Changed);
        let seen = Instant::now();
        handle.join().unwrap();
        let latency = seen.duration_since(appended.lock().unwrap().unwrap());
        worst = worst.max(latency);
    }
    println!(
        "journal change to the index's thread awake: worst of 20 = {worst:?} (the poll made it up to 250 ms, 125 ms on average)"
    );
    assert!(worst < Duration::from_millis(50), "{worst:?}");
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
    assert_eq!(stop.wait_poke(poke_bit('C'), Duration::from_secs(10)), Woken::Poked);
    assert!(started.elapsed() >= Duration::from_millis(35), "D's poke didn't count");
    assert_eq!(
        stop.wait_poke(poke_bit('C'), Duration::from_millis(10)),
        Woken::TimedOut,
        "taken once"
    );
    poker.join().unwrap();
    assert_eq!(poke_bit('1'), 0);
}
