use super::*;
use std::sync::atomic::AtomicUsize;

/// Waits up to ten seconds for `trims` to reach `count`.
fn reaches(trims: &AtomicUsize, count: usize) -> bool {
    let started = Instant::now();
    while trims.load(Ordering::SeqCst) < count {
        if started.elapsed() > Duration::from_secs(10) {
            return false;
        }
        thread::sleep(Duration::from_millis(5));
    }
    true
}

#[test]
fn the_heap_is_trimmed_once_after_the_requests_have_gone_quiet() {
    let engine = Engine::with_tree('T', Tree::default());
    let trims = AtomicUsize::new(0);
    let quiet = Duration::from_millis(50);
    thread::scope(|scope| {
        scope.spawn(|| {
            engine.trim_when_quiet(quiet, &|| {
                trims.fetch_add(1, Ordering::SeqCst);
            });
        });
        // Nothing has used the heap, so there is nothing to give back.
        thread::sleep(4 * quiet);
        assert_eq!(trims.load(Ordering::SeqCst), 0);
        // While a request runs, the end of another one brings no trim, however long ago it was.
        let running = engine.begin_request();
        drop(engine.begin_request());
        thread::sleep(4 * quiet);
        assert_eq!(trims.load(Ordering::SeqCst), 0);
        // The last request ends: one trim, and no second one for the same work.
        drop(running);
        assert!(reaches(&trims, 1), "no trim after the requests ended");
        thread::sleep(4 * quiet);
        assert_eq!(trims.load(Ordering::SeqCst), 1);
        // More work, another trim.
        engine.trim_later();
        assert!(reaches(&trims, 2), "no trim after more work");
        engine.stop.set();
    });
}

#[test]
fn a_stop_ends_the_trimming_thread_while_it_waits_for_quiet() {
    let engine = Engine::with_tree('T', Tree::default());
    let trims = AtomicUsize::new(0);
    let started = Instant::now();
    thread::scope(|scope| {
        scope.spawn(|| {
            engine.trim_when_quiet(Duration::from_mins(10), &|| {
                trims.fetch_add(1, Ordering::SeqCst);
            });
        });
        engine.trim_later();
        thread::sleep(Duration::from_millis(50));
        engine.stop.set();
    });
    assert!(started.elapsed() < Duration::from_secs(60));
    assert_eq!(trims.load(Ordering::SeqCst), 0);
}

#[test]
fn a_search_that_ends_asks_for_a_trim() {
    let engine = marked_engine();
    let trims = AtomicUsize::new(0);
    thread::scope(|scope| {
        scope.spawn(|| {
            engine.trim_when_quiet(Duration::from_millis(50), &|| {
                trims.fetch_add(1, Ordering::SeqCst);
            });
        });
        let (hits, _) = ask(&engine, &search("lacp", false));
        assert_eq!(hits.len(), 1);
        assert!(reaches(&trims, 1), "no trim after a search");
        engine.stop.set();
    });
}
