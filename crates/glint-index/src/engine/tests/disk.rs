//! What the files of a drive take up on it, from an app's first question to the answer.

use super::super::disk::Unsettled;
use super::*;
use crate::proto::{OnDisk, SizesOnDisk};
use crate::tree::RecordState;
use std::cell::RefCell;

/// T:\{docs\{note.txt 100 B, log.txt 620 KB, compressed}, big.iso 1 MB}.
fn engine() -> Arc<Engine> {
    let mut tree = Tree::default();
    let entry = |dir: bool, attrs: u32, size: u64, parent: u32, name: &str| RecordState {
        seq: 1,
        dir,
        attrs,
        size,
        names: vec![(make_ref(parent, if parent == ROOT { 5 } else { 1 }), name.into())],
        ..Default::default()
    };
    let root = RecordState {
        seq: 5,
        dir: true,
        ..Default::default()
    };
    tree.set_record(ROOT, &root);
    tree.set_record(20, &entry(true, 0x10, 0, ROOT, "docs"));
    tree.set_record(21, &entry(false, 0x20, 100, 20, "note.txt"));
    tree.set_record(22, &entry(false, 0x820, 620_000, 20, "log.txt"));
    tree.set_record(23, &entry(false, 0x20, 1 << 20, ROOT, "big.iso"));
    Engine::with_tree('T', tree)
}

fn slot(engine: &Engine) -> Arc<Slot> {
    engine.slots.read().unwrap()[0].clone()
}

/// What Windows says the files of [`engine`] take up.
fn taken(n: u32) -> Option<u64> {
    match n {
        // It was longer once, and has kept its cluster.
        21 => Some(4096),
        22 => Some(77_824),
        _ => None,
    }
}

#[test]
fn the_first_question_has_the_drive_read_and_later_ones_are_answered() {
    let engine = engine();
    let ask = || engine.sizes(br"T:\", false, true).unwrap();
    let map = || {
        let request = UsageRequest {
            path: r"T:\".into(),
            depth: 2,
            max_items: 100,
            since: Some(0),
            on_disk: true,
        };
        engine.map(&request, false).unwrap()
    };
    assert_eq!(engine.sizes(br"T:\", false, false).unwrap().on_disk, None);
    let poked = |engine: &Engine| engine.stop.wait_poke(disk_bit('T'), Duration::ZERO);
    assert_eq!(poked(&engine), Woken::TimedOut, "nobody has asked");

    let first = ask();
    assert_eq!((first.total, first.on_disk), (1_668_676, Some(SizesOnDisk::Reading)));
    assert_eq!(poked(&engine), Woken::Poked(disk_bit('T')));
    let (payload, earlier, summary) = map();
    assert!(payload.is_empty() && earlier.is_none());
    assert_eq!((summary.items, summary.on_disk), (0, Some(OnDisk::Reading)));
    assert_eq!(poked(&engine), Woken::TimedOut, "it is being read already");

    while slot(&engine).read_disk(|| (4096, 1024), taken, Duration::MAX) {}
    let docs = 4096 + 77_824;
    let known = SizesOnDisk::Known {
        total: docs + (1 << 20),
        sizes: vec![docs],
    };
    assert_eq!(ask().on_disk, Some(known));
    let (payload, earlier, summary) = map();
    assert!(
        earlier.is_none() && summary.growth.is_none(),
        "the marks are of the files' own sizes"
    );
    assert_eq!(
        (summary.total, summary.on_disk),
        (docs + (1 << 20), Some(OnDisk::Known))
    );
    let nodes: Vec<(String, u64)> = proto::decode_usage(&payload)
        .unwrap()
        .into_iter()
        .map(|n| (n.name, n.size))
        .collect();
    let node = |name: &str, size| (name.to_string(), size);
    assert_eq!(
        nodes,
        [
            node("", docs + (1 << 20)),
            node("big.iso", 1 << 20),
            node("docs", docs),
            node("log.txt", 77_824),
            node("note.txt", 4096)
        ]
    );
}

#[test]
fn a_turn_ends_when_its_time_is_up_and_the_next_one_goes_on() {
    let engine = engine();
    let slot = slot(&engine);
    let read = RefCell::new(Vec::new());
    let turn = |time| {
        let one = |n| {
            read.borrow_mut().push(n);
            taken(n)
        };
        slot.read_disk(|| (4096, 1024), one, time)
    };
    assert!(turn(Duration::ZERO), "one file, however little time there is");
    assert_eq!(*read.borrow(), [21]);
    assert!(!turn(Duration::ZERO));
    assert!(!turn(Duration::MAX), "nothing is left");
    assert_eq!(*read.borrow(), [21, 22]);
}

#[test]
fn a_file_whose_space_windows_sets_aside_later_is_looked_at_again() {
    let engine = engine();
    let slot = slot(&engine);
    while slot.read_disk(|| (4096, 1024), taken, Duration::MAX) {}
    let total = || slot.tree.read().unwrap().on_disk(ROOT).unwrap().total;
    let before = total();
    let start = Instant::now();
    let after = |seconds| start + Duration::from_secs(seconds);
    let mut unsettled = Unsettled::default();
    let change = || {
        let compressed = RecordState {
            seq: 1,
            attrs: 0x820,
            size: 700_000,
            names: vec![(make_ref(20, 1), "log.txt".into())],
            on_disk: Some(700_416),
            ..Default::default()
        };
        slot.tree.write().unwrap().set_record(22, &compressed);
    };
    assert_eq!(unsettled.next_due(start), None, "nothing changed");
    change();
    unsettled.changed(&[22], start);
    assert_eq!(total(), before - 77_824 + 700_416, "as it was right after the change");

    let asked = RefCell::new(Vec::new());
    let look = |unsettled: &mut Unsettled, at, size| {
        let read = |n| {
            asked.borrow_mut().push(n);
            Some(size)
        };
        slot.look_again(read, unsettled, at);
        asked.take()
    };
    assert_eq!(unsettled.next_due(after(1)), Some(Duration::from_secs(2)));
    assert_eq!(look(&mut unsettled, after(2), 0), [] as [u32; 0]);
    assert_eq!(look(&mut unsettled, after(3), 90_112), [22]);
    assert_eq!(total(), before - 77_824 + 90_112);
    assert_eq!(look(&mut unsettled, after(4), 0), [] as [u32; 0], "once for that time");
    // Another change begins anew.
    change();
    unsettled.changed(&[22], after(10));
    assert_eq!(unsettled.next_due(after(10)), Some(Duration::from_secs(3)));
    assert_eq!(look(&mut unsettled, after(13), 90_112), [22]);
    assert_eq!(look(&mut unsettled, after(25), 86_016), [22]);
    assert_eq!(look(&mut unsettled, after(70), 81_920), [22]);
    assert_eq!(total(), before - 77_824 + 81_920);
    assert_eq!(unsettled.next_due(after(70)), None, "it has settled by then");
}

#[test]
fn a_file_that_changed_just_before_the_first_question_is_looked_at_again_too() {
    let engine = engine();
    let slot = slot(&engine);
    let start = Instant::now();
    let after = |seconds| start + Duration::from_secs(seconds);
    let mut unsettled = Unsettled::default();
    unsettled.changed(&[22], start);
    slot.look_again(|_| panic!("nobody has asked yet"), &mut unsettled, after(3));

    while slot.read_disk(|| (4096, 1024), |_| Some(700_416), Duration::MAX) {}
    let total = || slot.tree.read().unwrap().on_disk(ROOT).unwrap().total;
    let before = total();
    slot.look_again(|n| (n == 22).then_some(77_824), &mut unsettled, after(15));
    assert_eq!(total(), before - 700_416 + 77_824);
}
