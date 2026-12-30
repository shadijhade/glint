//! What files and folders take up on the volume.

use super::super::Taken;
use super::usage::{map_by_hand, told};
use super::*;
use std::collections::HashSet;

const CLUSTER: u32 = 4096;
const RECORD: u32 = 1024;

/// A file of `size` bytes that takes up `on_disk`.
fn taking(on_disk: u64, attrs: u32, size: u64, names: &[(u32, &str)]) -> RecordState {
    RecordState {
        attrs,
        on_disk: Some(on_disk),
        ..file(size, names)
    }
}

/// Reads what the files of `tree` take up, from `taken`, `most` at a time.
fn read_all(tree: &mut Tree, most: usize, taken: &dyn Fn(u32) -> Option<u64>) -> Vec<u32> {
    tree.keep_disk(CLUSTER, RECORD);
    let mut read = Vec::new();
    while let Some(asked) = tree.disk_to_read(most) {
        assert!(asked.files.len() <= most);
        let known: Vec<(u32, u64)> = asked.files.iter().filter_map(|&n| Some((n, taken(n)?))).collect();
        read.extend(&asked.files);
        tree.disk_read(asked.after(asked.files.len()), &known);
    }
    read
}

#[test]
fn what_files_take_up_is_read_where_it_can_differ_and_kept_as_they_change() {
    let mut tree = sample();
    // Compressed, in the cloud, empty, and small with its data outside its record, which a.txt has inside.
    tree.set_record(40, &taking(77_824, 0x820, 620_000, &[(30, "log.txt")]));
    tree.set_record(41, &taking(0, 0x0040_0420, 5_000_000, &[(30, "film.mp4")]));
    tree.set_record(42, &taking(0, 0x20, 0, &[(30, "empty.txt")]));
    tree.set_record(43, &taking(4096, 0x20, 10, &[(30, "small.txt")]));
    assert_eq!(tree.on_disk(ROOT), None, "nobody has asked yet");
    assert_eq!(tree.disk_to_read(9), None);

    tree.keep_disk(CLUSTER, RECORD);
    assert_eq!(tree.on_disk(ROOT), None, "nothing is read yet");
    assert_eq!(tree.usage_on_disk(ROOT, 3, 100), None);
    let asked = tree.disk_to_read(9).unwrap();
    assert_eq!(asked.files, [22, 40, 41, 43], "the other files take up their clusters");
    let next = asked.after(4);
    assert_eq!(next, None);
    tree.disk_read(next, &[(22, 0), (40, 77_824), (41, 0), (43, 4096)]);
    assert_eq!(tree.disk_to_read(9), None);

    // big.bin 1 MB, log.txt and small.txt; b.pdf and c.pdf to the next cluster.
    let data = 1024 * KB + 77_824 + 4096;
    let users = 12 * KB + 100 * KB;
    let root = |data| Taken {
        total: data + users,
        children: vec![users, data],
    };
    assert_eq!(
        tree.child_dirs(ROOT).into_iter().map(|c| c.0).collect::<Vec<_>>(),
        ["Users", "Data"]
    );
    assert_eq!(tree.on_disk(ROOT), Some(root(data)));
    assert_eq!(tree.on_disk(23).unwrap().total, 112 * KB, "a folder below");

    // The log grows and isn't compressed any more, the film comes down, and another file takes the small one's record.
    tree.set_record(40, &taking(700 * KB, 0x20, 700 * KB, &[(30, "log.txt")]));
    tree.set_record(41, &taking(5_001_216, 0x420, 5_000_000, &[(30, "film.mp4")]));
    tree.remove_record(43);
    tree.set_record(43, &taking(8 * KB, 0x20, 5000, &[(30, "new.txt")]));
    let data = (1024 + 700 + 8) * KB + 5_001_216;
    assert_eq!(tree.on_disk(ROOT), Some(root(data)));
    // A state without it, as from a file that couldn't be asked, leaves the usual.
    tree.set_record(43, &file(5000, &[(30, "new.txt")]));
    assert_eq!(tree.on_disk(ROOT), Some(root(data)));
}

#[test]
fn reading_goes_on_where_it_stopped() {
    let mut tree = sample();
    for n in 50..60 {
        tree.set_record(n, &file(u64::from(n), &[(30, &format!("{n}.txt"))]));
    }
    tree.keep_disk(CLUSTER, RECORD);
    let asked = tree.disk_to_read(4).unwrap();
    assert_eq!(asked.files, [22, 50, 51, 52]);
    // Only the first two were read in time.
    assert_eq!(asked.after(2), Some(51));
    tree.disk_read(asked.after(2), &[(22, 0), (50, 0)]);
    assert_eq!(tree.disk_to_read(2).unwrap().files, [51, 52]);
    assert_eq!(tree.disk_to_read(2).unwrap().after(2), Some(53));
    let read = read_all(&mut tree, 3, &|_| Some(0));
    assert_eq!(read, [&[22][..], &(50..60).collect::<Vec<_>>()].concat(), "each once");
    let mut none = asked;
    none.files.clear();
    assert_eq!(none.after(0), Some(53), "after a stretch with none to read");
}

#[test]
fn a_file_with_several_names_is_counted_once_in_each_folder_and_at_one_of_them_in_a_map() {
    let mut tree = sample();
    tree.set_record(
        40,
        &file(20 * KB, &[(21, "one.dll"), (30, "two.dll"), (23, "three.dll")]),
    );
    read_all(&mut tree, 100, &|n| (n == 22).then_some(0));
    let (users, data) = (112 * KB, 1024 * KB);
    assert_eq!(
        tree.on_disk(ROOT),
        Some(Taken {
            total: users + data + 20 * KB,
            children: vec![users + 20 * KB, data + 20 * KB]
        })
    );
    assert_eq!(
        tree.on_disk(21).unwrap().total,
        users + 20 * KB,
        "both of its names here"
    );
    let (items, _) = tree.usage_on_disk(ROOT, 9, 100).unwrap();
    let dlls: Vec<u64> = items
        .iter()
        .filter(|i| i.link != NONE && tree.link(i.link).unwrap().rec == 40)
        .map(|i| i.size)
        .collect();
    assert_eq!(dlls, [20 * KB]);
    assert_eq!(items[0].size, users + data + 20 * KB);
}

/// A tree of folders and files made at random, some of them with several names, and what each file takes up.
fn random_tree(next: &mut dyn FnMut(u64) -> u64) -> (Tree, HashMap<u32, u64>) {
    let mut tree = Tree::default();
    let root = RecordState {
        seq: 5,
        dir: true,
        ..Default::default()
    };
    tree.set_record(ROOT, &root);
    let mut folders = vec![ROOT];
    let any =
        |folders: &[u32], next: &mut dyn FnMut(u64) -> u64| folders[num::usize_from_u64(next(folders.len() as u64))];
    for n in 20..45u32 {
        let parent = any(&folders, next);
        tree.set_record(n, &dir(1, &[(parent, &format!("d{n}"))]));
        folders.push(n);
    }
    let mut taken = HashMap::new();
    for n in 100..160u32 {
        // No two sizes are alike, so that a map has one order only.
        let size = (next(1 << 20) << 8) | u64::from(n);
        let attrs = if next(3) == 0 { 0x820 } else { 0x20 };
        let on_disk = if attrs == 0x820 {
            size / 3
        } else {
            size.next_multiple_of(u64::from(CLUSTER))
        };
        let names: Vec<(u32, String)> = (0..=next(8).saturating_sub(4))
            .map(|i| (any(&folders, next), format!("f{n}-{i}")))
            .collect();
        let names: Vec<(u32, &str)> = names.iter().map(|(p, name)| (*p, name.as_str())).collect();
        tree.set_record(n, &taking(on_disk, attrs, size, &names));
        taken.insert(n, on_disk);
    }
    (tree, taken)
}

/// The folders below `dir`, itself first.
fn below(tree: &Tree, dir: u32) -> Vec<u32> {
    let mut found = vec![dir];
    let mut at = 0;
    while at < found.len() {
        found.extend(tree.kids.of(found[at]).iter().map(|&id| tree.link(id).unwrap().rec));
        at += 1;
    }
    found
}

#[test]
fn totals_and_maps_are_what_counting_by_hand_gives() {
    let mut seed = 0x9E37_79B9_7F4A_7C15u64;
    let mut next = |n: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % n
    };
    for round in 0..30 {
        let (mut tree, taken) = random_tree(&mut next);
        read_all(&mut tree, 7, &|n| taken.get(&n).copied());
        // The names of files in a set of folders, as (place, record).
        let names_in = |folders: &[u32]| -> Vec<(u32, u32)> {
            (0..)
                .zip(&tree.links)
                .filter(|(_, l)| l.flags & LINK_USED != 0 && l.rec >= 100 && folders.contains(&l.parent))
                .map(|(id, l)| (id, l.rec))
                .collect()
        };
        for dir in [ROOT, 20, 30] {
            let sum = |dir: u32| -> u64 {
                let files: HashSet<u32> = names_in(&below(&tree, dir)).into_iter().map(|(_, rec)| rec).collect();
                files.iter().map(|n| taken[n]).sum()
            };
            let children = tree
                .kids
                .of(dir)
                .iter()
                .map(|&id| sum(tree.link(id).unwrap().rec))
                .collect();
            let total = sum(dir);
            assert_eq!(
                tree.on_disk(dir),
                Some(Taken { total, children }),
                "round {round}, folder {dir}"
            );

            // In a map each file counts at the first of its names below the folder.
            let mut firsts: HashMap<u32, u32> = HashMap::new();
            for (id, rec) in names_in(&below(&tree, dir)) {
                firsts.entry(rec).or_insert(id);
            }
            let size = |id: u32| {
                let rec = tree.link(id).unwrap().rec;
                if firsts.get(&rec) == Some(&id) { taken[&rec] } else { 0 }
            };
            let folder = |rec: u32| names_in(&below(&tree, rec)).into_iter().map(|(id, _)| size(id)).sum();
            for (depth, max) in [(1, 100), (3, 7), (9, 25), (9, 300)] {
                let (items, limited) = tree.usage_on_disk(dir, depth, max).unwrap();
                assert_eq!(items[0].size, total);
                assert_eq!(
                    (told(&tree, &items), limited),
                    map_by_hand(&tree, (dir, depth, max), &folder, &size),
                    "round {round}, folder {dir}, depth {depth}, max {max}"
                );
            }
        }
    }
}

#[test]
fn what_files_take_up_by_now_is_taken_in_of_those_that_are_still_there() {
    let mut tree = sample();
    tree.set_record(40, &taking(8192, 0x820, 620_000, &[(30, "compressed.log")]));
    tree.set_record(41, &taking(1 << 20, 0x220, 1 << 20, &[(30, "sparse.vhdx")]));
    tree.set_record(43, &taking(0, 0x820, 5000, &[(30, "gone.log")]));
    tree.disk_seen(&[(40, 77_824)]);
    assert!(!tree.keeps_disk(), "nobody has asked what files take up");

    read_all(&mut tree, 9, &|n| match n {
        40 => Some(8192),
        41 => Some(1 << 20),
        _ => None,
    });
    let before = tree.on_disk(ROOT).unwrap().total;
    tree.remove_record(43);
    let without = tree.on_disk(ROOT).unwrap().total;
    assert!(without < before);
    tree.disk_seen(&[(40, 77_824), (41, 131_072), (43, 8192), (9999, 4096)]);
    let after = tree.on_disk(ROOT).unwrap().total;
    assert_eq!(after, without + (77_824 - 8192) - ((1 << 20) - 131_072));
}
