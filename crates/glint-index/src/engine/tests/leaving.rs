//! A drive that Windows wants to take out while the index follows it.

use super::super::leaving::Leaving;
use super::*;

/// Far longer than a thread needs to wake.
const LONG: Duration = Duration::from_secs(60);

#[test]
fn windows_waits_until_the_volume_is_closed() {
    let (leaving, stop) = (Leaving::default(), Stop::default());
    assert!(
        leaving.ask(|| {}, Duration::ZERO),
        "a drive that isn't open is let go already"
    );
    let open = leaving.opened();
    assert!(!leaving.asked(), "what was asked before it opened is over");
    assert!(!leaving.ask(|| {}, Duration::ZERO), "it is still open");
    let open_again = leaving.opened();
    drop(open);
    thread::scope(|threads| {
        let asking = threads.spawn(|| leaving.ask(|| stop.poke(poke_bit('T')), LONG));
        // As the thread that follows the drive sleeps.
        assert_eq!(stop.wait_poke(poke_bit('T'), LONG), Woken::Poked(poke_bit('T')));
        assert!(leaving.asked());
        drop(open_again);
        assert!(asking.join().unwrap(), "it was let go in time");
    });
}

#[test]
fn the_index_ends_for_a_drive_that_leaves_and_comes_back_to_one_that_stayed() {
    let engine = Engine::with_tree('T', Tree::default());
    let slot = engine.slots.read().unwrap()[0].clone();
    assert!(!engine.must_end(&slot));
    slot.leaving.ask(|| {}, Duration::ZERO);
    assert!(engine.must_end(&slot), "Windows asked");
    assert!(!engine.stop.is_set(), "the other drives go on");
    drop(slot.leaving.opened());
    assert!(!engine.must_end(&slot), "it stayed, and is open again");
}

/// Its notice has to stay until then: Windows takes the drive for one in use otherwise.
#[test]
fn the_index_waits_for_windows_to_be_done_with_the_drive() {
    let engine = Engine::with_tree('T', Tree::default());
    let slot = engine.slots.read().unwrap()[0].clone();
    // Nobody asked, or it is over already.
    engine.wait_until_over(&slot, LONG);
    slot.leaving.ask(|| {}, Duration::ZERO);
    slot.leaving.end();
    engine.wait_until_over(&slot, LONG);
    // Asked again, with something else waking the thread meanwhile.
    slot.leaving.ask(|| {}, Duration::ZERO);
    let ended = AtomicBool::new(false);
    thread::scope(|threads| {
        threads.spawn(|| {
            engine.stop.poke(poke_bit('T'));
            thread::sleep(Duration::from_millis(50));
            ended.store(true, Ordering::SeqCst);
            slot.leaving.end();
            engine.stop.poke(poke_bit('T'));
        });
        engine.wait_until_over(&slot, LONG);
        assert!(ended.load(Ordering::SeqCst), "it was over only then");
    });
    // A Windows that never says it, and a service that stops.
    slot.leaving.ask(|| {}, Duration::ZERO);
    engine.wait_until_over(&slot, Duration::from_millis(1));
    engine.stop.set();
    engine.wait_until_over(&slot, LONG);
}

#[test]
fn a_drive_that_doesnt_open_is_tried_again_later() {
    let engine = Engine::with_tree('?', Tree::default());
    let slot = engine.slots.read().unwrap()[0].clone();
    let followed = engine.with_volume(&slot, |_| unreachable!("there is no such drive"));
    assert!(matches!(followed, Err(Restart::Retry(why)) if why.starts_with("can't open the drive")));
}
