use super::*;

#[test]
fn records_take_24_bytes() {
    assert_eq!(size_of::<Rec>(), 24);
    let mut rec = Rec::new(MAX_SIZE + 5, -1, 0x0040_0016, 7, 0xFFFF, REC_USED | REC_DIR);
    assert_eq!(
        (
            rec.size(),
            rec.modified,
            rec.attrs(),
            rec.first_link,
            rec.seq(),
            rec.flags()
        ),
        (MAX_SIZE, -1, 0x0040_0016, 7, 0xFFFF, REC_USED | REC_DIR)
    );
    rec.set_size(12);
    rec.set_attrs(u32::MAX);
    assert_eq!(
        (rec.size(), rec.seq(), rec.flags(), rec.attrs()),
        (12, 0xFFFF, REC_USED | REC_DIR, ATTRS)
    );
    rec.set_flags(0);
    rec.set_seq(3);
    assert!(!rec.used() && !rec.dir());
    assert_eq!((rec.size(), rec.seq(), rec.attrs()), (12, 3, ATTRS));
}

#[test]
fn a_link_past_the_last_is_answered_not_a_panic() {
    let tree = Tree::default();
    let asked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _ = tree.link(0);
        let _ = tree.link(NONE);
    }));
    assert!(asked.is_ok(), "a link past the last is answered, not a panic");
}

#[test]
fn links_with_the_same_name_share_it() {
    let mut tree = sample();
    tree.set_record(40, &file(KB, &[(23, "a.txt")]));
    tree.set_record(41, &file(KB, &[(30, "a.txt"), (21, "Ünï.txt")]));
    tree.set_record(42, &file(KB, &[(23, "Ünï.txt")]));
    let every = find(&tree, "*", ROOT, true, &[]);
    let arena = tree.names.len();
    tree.compact();
    assert_eq!(
        arena - tree.names.len(),
        2 * "a.txt".len() + "Ünï.txt".len() + 2 + fold("Ünï.txt").len()
    );
    assert_eq!(find(&tree, "*", ROOT, true, &[]), every);
    assert_eq!(
        find(&tree, "ünï", ROOT, true, &[]),
        [r"Users\me\docs\Ünï.txt", r"Users\me\Ünï.txt"]
    );
    // Back from a snapshot, a shared name counts once…
    let mut tree = Tree::from_parts(
        tree.recs.clone(),
        tree.links.clone(),
        tree.names.clone(),
        tree.next_names.clone(),
    );
    assert_eq!(tree.garbage, 0);
    // …and a link going leaves the name to the others.
    tree.remove_record(40);
    tree.compact();
    assert_eq!(
        find(&tree, "a.txt", ROOT, true, &[]),
        [r"Data\a.txt", r"Users\me\a.txt"]
    );
    // Many different names: the table grows.
    let mut builder = Builder::new(20_000);
    builder.record(20, 1, true, 0, 0);
    builder.name(20, make_ref(ROOT, 5), &"Folder".into());
    for n in 21..20_000u32 {
        builder.record(n, 1, false, 0x20, 0);
        builder.name(n, make_ref(20, 1), &format!("{}.txt", n % 7_000).into());
    }
    let tree = builder.finish();
    assert_eq!(
        tree.names.len(),
        "Folder".len() + (0..7_000).map(|n| format!("{n}.txt").len()).sum::<usize>()
    );
    assert_eq!(find(&tree, "6999.txt", ROOT, true, &[]), [r"Folder\6999.txt"; 2]);
}

#[test]
fn records_and_names_take_what_they_need() {
    let mut builder = Builder::new(101_000);
    for n in 20..1_020u32 {
        builder.record(n, 1, true, 0, 0);
        builder.name(n, make_ref(ROOT, 5), &format!("folder {n}").into());
    }
    for n in 1_020..101_000u32 {
        builder.record(n, 1, false, 0x20, 0);
        builder.size(n, 100);
        builder.name(
            n,
            make_ref(20 + n % 1_000, 1),
            &format!("file {}.txt", n % 5_000).into(),
        );
    }
    let tree = builder.finish();
    // 24 bytes a record, 16 a name (and a sixteenth more for what comes next), 5,000 different
    // names of about 13 bytes, each stored once, and the lists of folders.
    let memory = num::usize_from_u64(tree.stats().memory);
    assert!(
        memory < 101_000 * 24 + 100_000 * 17 + 5_000 * 15 + 1_000 * 8 + 64 * 1024,
        "{memory}"
    );
    assert_eq!(find(&tree, "file 4999.txt", ROOT, true, &[]).len(), 20);
}

#[test]
fn small_changes_dont_double_memory() {
    let mut builder = Builder::new(200_000);
    builder.record(ROOT, 5, true, 0, 0);
    builder.record(20, 1, true, 0, 0);
    builder.name(20, make_ref(ROOT, 5), &"Folder".into());
    for n in 21..200_000u32 {
        builder.record(n, 1, false, 0x20, 0);
        builder.size(n, 100);
        builder.name(n, make_ref(20, 1), &format!("file number {n}.txt").into());
    }
    let mut tree = builder.finish();
    let before = tree.stats().memory;
    // New records past the end of the MFT, new names: what the journal brings after a scan.
    for n in 200_000..200_100u32 {
        tree.set_record(n, &file(1, &[(20, &format!("new {n}.txt"))]));
    }
    let after = tree.stats().memory;
    assert!(after < before + before / 8, "{before} → {after}");
    assert_eq!(tree.rec(20).unwrap().size(), 199_979 * 100 + 100);
}
