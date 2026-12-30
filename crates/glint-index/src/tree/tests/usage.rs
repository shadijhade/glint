use super::*;

/// A map as (name, parent's place, size, folder), the folder mapped first as "".
fn map(tree: &Tree, dir: u32, depth: u32, max: usize) -> (Vec<(String, u32, u64, bool)>, bool) {
    let (items, limited) = tree.usage(dir, depth, max);
    let named = items
        .iter()
        .map(|i| {
            (
                if i.link == NONE {
                    String::new()
                } else {
                    tree.name(i.link).to_string()
                },
                i.parent,
                i.size,
                i.dir,
            )
        })
        .collect();
    (named, limited)
}

fn item(name: &str, parent: u32, size: u64, dir: bool) -> (String, u32, u64, bool) {
    (name.to_string(), parent, size, dir)
}

#[test]
fn maps_disk_usage_level_by_level() {
    let mut tree = sample();
    // Empty things take no room in a map.
    tree.set_record(32, &dir(1, &[(30, "Empty")]));
    tree.set_record(33, &file(0, &[(30, "zero.txt")]));
    assert_eq!(
        map(&tree, ROOT, 1, 100),
        (
            vec![
                item("", NONE, 1135 * KB, true),
                item("Data", 0, 1024 * KB, true),
                item("Users", 0, 111 * KB, true)
            ],
            false
        )
    );
    // Every folder's items follow it together, biggest first; hidden ones too.
    let everything = vec![
        item("", NONE, 1135 * KB, true),
        item("Data", 0, 1024 * KB, true),
        item("Users", 0, 111 * KB, true),
        item("big.bin", 1, 1024 * KB, false),
        item("me", 2, 111 * KB, true),
        item("docs", 4, 110 * KB, true),
        item("a.txt", 4, KB, false),
        item(".hidden", 5, 100 * KB, true),
        item("b.pdf", 5, 10 * KB, false),
        item("c.pdf", 7, 100 * KB, false),
    ];
    assert_eq!(map(&tree, ROOT, 9, 100), (everything.clone(), false));
    assert_eq!(map(&tree, ROOT, 4, 100).0, everything[..9]);
    // A folder below the root, and a file instead of a folder.
    assert_eq!(
        map(&tree, 21, 1, 100).0,
        [
            item("", NONE, 111 * KB, true),
            item("docs", 0, 110 * KB, true),
            item("a.txt", 0, KB, false)
        ]
    );
    assert_eq!(tree.usage(22, 3, 100).0, Vec::<UsageItem>::new());
}

#[test]
fn keeps_the_biggest_items_and_their_folders() {
    let mut tree = sample();
    // Only the biggest stay; ties go to the item found first (folders before files).
    assert_eq!(
        map(&tree, ROOT, 9, 3),
        (
            vec![
                item("", NONE, 1135 * KB, true),
                item("Data", 0, 1024 * KB, true),
                item("Users", 0, 111 * KB, true),
                item("big.bin", 1, 1024 * KB, false)
            ],
            true
        )
    );
    assert_eq!(map(&tree, ROOT, 9, 0), (vec![item("", NONE, 1135 * KB, true)], true));
    // A total that drifted below what's in the folder still brings the folder along.
    tree.recs[25].set_size(1);
    let (kept, limited) = map(&tree, 23, 9, 1);
    assert_eq!(
        kept,
        [
            item("", NONE, 110 * KB, true),
            item(".hidden", 0, 1, true),
            item("c.pdf", 1, 100 * KB, false)
        ]
    );
    assert!(limited);
}

/// What `usage` must return, the slow way: every item down to `depth`, cut to the biggest `max`
/// (ancestors winning ties) plus their folders, then in map order.
fn usage_by_hand(tree: &Tree, dir: u32, depth: u32, max: usize) -> (Vec<(String, u64, bool, String)>, bool) {
    let size = |rec: u32| tree.recs[rec as usize].size();
    map_by_hand(tree, (dir, depth, max), &size, &|id| size(tree.link(id).unwrap().rec))
}

/// [`usage_by_hand`] with the size of each folder by its record, and of each file by its name's place.
pub(super) fn map_by_hand(
    tree: &Tree,
    (dir, depth, max): (u32, u32, usize),
    folder_size: &dyn Fn(u32) -> u64,
    file_size: &dyn Fn(u32) -> u64,
) -> (Vec<(String, u64, bool, String)>, bool) {
    let mut cache = HashMap::new();
    // (link, size, folder, level): folders level by level, then files, as discovery order.
    let mut found: Vec<(u32, u64, bool)> = Vec::new();
    let mut level = vec![dir];
    let mut open = vec![];
    for _ in 0..depth {
        let mut next = vec![];
        for folder in level {
            open.push(folder);
            for &id in tree.kids.of(folder) {
                let rec = tree.link(id).unwrap().rec;
                if folder_size(rec) > 0 {
                    found.push((id, folder_size(rec), true));
                    next.push(rec);
                }
            }
        }
        level = next;
    }
    for (id, link) in (0..).zip(&tree.links) {
        if link.flags & LINK_USED != 0
            && open.contains(&link.parent)
            && !tree.recs[link.rec as usize].dir()
            && link.rec >= FIRST_USER_RECORD
            && file_size(id) > 0
        {
            found.push((id, file_size(id), false));
        }
    }
    let mut order: Vec<usize> = (0..found.len()).collect();
    order.sort_by(|&a, &b| found[b].1.cmp(&found[a].1).then(a.cmp(&b)));
    let mut kept: Vec<u32> = order.iter().take(max).map(|&i| found[i].0).collect();
    // Their folders, up to the folder mapped.
    for &id in &kept.clone() {
        let mut up = tree.link(id).unwrap().parent;
        while up != dir {
            let link = tree.recs[up as usize].first_link;
            if !kept.contains(&link) {
                kept.push(link);
            }
            up = tree.link(link).unwrap().parent;
        }
    }
    let mut items: Vec<(String, u64, bool, String)> = kept
        .iter()
        .map(|&id| {
            let rec = tree.link(id).unwrap().rec;
            let dir = tree.recs[rec as usize].dir();
            (
                tree.name(id).to_string(),
                if dir { folder_size(rec) } else { file_size(id) },
                dir,
                text(
                    tree.dir_path(tree.link(id).unwrap().parent, &mut cache)
                        .map(<[u8]>::to_vec),
                ),
            )
        })
        .collect();
    items.sort();
    (items, found.len() > max)
}

/// A map's items below the folder mapped, as [`usage_by_hand`] tells them.
pub(super) fn told(tree: &Tree, items: &[UsageItem]) -> Vec<(String, u64, bool, String)> {
    let mut cache = HashMap::new();
    let mut told: Vec<(String, u64, bool, String)> = items[1..]
        .iter()
        .map(|i| {
            let folder = tree.dir_path(tree.link(i.link).unwrap().parent, &mut cache);
            (
                tree.name(i.link).to_string(),
                i.size,
                i.dir,
                text(folder.map(<[u8]>::to_vec)),
            )
        })
        .collect();
    told.sort();
    told
}

#[test]
fn deep_maps_skip_only_what_cant_make_the_map() {
    let mut seed = 0x2545_F491_4F6C_DD1Du64;
    let mut next = |n: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % n
    };
    for round in 0..30 {
        let mut tree = Tree::default();
        tree.set_record(
            ROOT,
            &RecordState {
                seq: 5,
                dir: true,
                ..Default::default()
            },
        );
        let mut folders = vec![ROOT];
        for n in 20..45u32 {
            let parent = folders[num::usize_from_u64(next(folders.len() as u64))];
            tree.set_record(n, &dir(1, &[(parent, &format!("d{n}"))]));
            folders.push(n);
        }
        // Every file a different power of two, so no two different sets of files tie (and all of
        // them together stay below MAX_SIZE).
        let mut bits: Vec<u32> = (0..47).collect();
        for n in 100..100 + 17 + round {
            let bit = bits.swap_remove(num::usize_from_u64(next(bits.len() as u64)));
            let parent = folders[num::usize_from_u64(next(folders.len() as u64))];
            tree.set_record(n, &file(1 << bit, &[(parent, &format!("f{n}"))]));
        }
        for depth in [1, 2, 3, 5, 9] {
            for max in [0, 1, 3, 7, 15, 40, 100] {
                let (items, limited) = tree.usage(ROOT, depth, max);
                assert_eq!(
                    (told(&tree, &items), limited),
                    usage_by_hand(&tree, ROOT, depth, max),
                    "round {round}, depth {depth}, max {max}"
                );
                // And in map order: each folder's items together after it, biggest first.
                for (i, item) in items.iter().enumerate().skip(1) {
                    assert!(item.parent < u32::try_from(i).unwrap() && items[item.parent as usize].dir);
                    if i > 1 && items[i - 1].parent == item.parent {
                        assert!(items[i - 1].size >= item.size);
                    }
                }
            }
        }
    }
}

#[test]
fn maps_every_hard_link_where_it_is() {
    let mut tree = sample();
    tree.set_record(40, &file(2 * KB, &[(21, "one.dll"), (30, "two.dll")]));
    let (items, _) = map(&tree, ROOT, 3, 100);
    let dlls: Vec<_> = items
        .iter()
        .filter(|i| {
            Path::new(&i.0)
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("dll"))
        })
        .collect();
    // Root, Data, Users, then Data's big.bin and two.dll, Users' me, and me's docs, one.dll, a.txt.
    assert_eq!(
        dlls,
        [&item("two.dll", 1, 2 * KB, false), &item("one.dll", 5, 2 * KB, false)]
    );
    assert_eq!(items.len(), 9);
}
