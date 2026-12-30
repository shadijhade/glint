use super::*;

struct Node {
    name: &'static str,
    parent: u32,
    dir: bool,
    size: f64,
    modified: f64,
    attrs: u32,
}

fn node(name: &'static str, parent: u32, dir: bool, size: f64) -> Node {
    Node {
        name,
        parent,
        dir,
        size,
        modified: 0.0,
        attrs: 0,
    }
}

fn items(nodes: &[Node]) -> Vec<UsageItem> {
    nodes
        .iter()
        .map(|n| UsageItem {
            parent: n.parent,
            name: n.name.to_string(),
            size: crate::num::saturating_u64(n.size),
            modified: crate::num::saturating_i64(n.modified),
            attrs: n.attrs | if n.dir { attr::DIRECTORY } else { 0 },
        })
        .collect()
}

// C:\ 1000: Windows 600 (System32 400 (big.dll 300), notes.txt 50), Users 300 (its .mkv 250), pagefile.sys 60;
// 40 bytes of smaller items directly in C:\, 150 in Windows, 100 in System32, 50 in Users.
fn sample() -> Vec<Node> {
    vec![
        node("", NO_PARENT, true, 1000.0),
        node("Windows", 0, true, 600.0),
        node("Users", 0, true, 300.0),
        Node {
            attrs: 0x26,
            ..node("pagefile.sys", 0, false, 60.0)
        },
        node("System32", 1, true, 400.0),
        Node {
            modified: 1.7e12,
            ..node("notes.txt", 1, false, 50.0)
        },
        node("é\u{1F600}.mkv", 2, false, 250.0),
        node("big.dll", 4, false, 300.0),
    ]
}

fn usage() -> UsageMap {
    UsageMap {
        engine: UsageEngine::Index,
        elapsed: 3.5,
        limited: true,
        ..UsageMap::of_items("C:\\".into(), items(&sample())).unwrap()
    }
}

fn grown() -> UsageMap {
    let previous = vec![700.0, 200.0, 350.0, 60.0, WAS_NOT_THERE, WRITTEN_SINCE, 250.0, 300.0];
    UsageMap {
        engine: UsageEngine::Index,
        elapsed: 1.0,
        growth: Some(UsageGrowth {
            since: 1e12,
            oldest: 9e11,
            drive_then: 5000.0,
            drive_now: 5300.0,
            previous,
        }),
        ..UsageMap::of_items("C:\\".into(), items(&sample())).unwrap()
    }
}

#[test]
fn a_map_is_made_of_its_items() {
    let usage = usage();
    assert_eq!(
        (
            usage.path.as_str(),
            usage.engine,
            usage.elapsed,
            usage.limited,
            usage.service_too_old,
            usage.count
        ),
        ("C:\\", UsageEngine::Index, 3.5, true, false, 8)
    );
    assert_eq!(
        usage.paths,
        [
            "C:\\",
            "C:\\Windows",
            "C:\\Users",
            "C:\\pagefile.sys",
            "C:\\Windows\\System32",
            "C:\\Windows\\notes.txt",
            "C:\\Users\\é\u{1F600}.mkv",
            "C:\\Windows\\System32\\big.dll"
        ]
    );
    assert_eq!(usage.first, [1, 4, 6, 0, 7, 0, 0, 0]);
    assert_eq!(usage.end, [4, 6, 7, 0, 8, 0, 0, 0]);
    assert!(usage.growth.is_none());
}

#[test]
fn turns_nodes_into_entries() {
    let mapped = usage_entries(&usage());
    assert_eq!(
        (
            mapped[3].name.as_str(),
            mapped[3].ext(),
            mapped[3].attrs,
            mapped[4].dir,
            mapped[5].modified,
            mapped[6].ext()
        ),
        ("pagefile.sys", "sys", 0x26, true, 1_700_000_000_000, "mkv")
    );
}

#[test]
fn a_map_by_the_size_on_disk_says_that_of_its_items_and_so_do_its_parts() {
    let sizes = |entry: &FileEntry| (entry.size, entry.on_disk.bytes());
    assert_eq!(sizes(&usage_entries(&usage())[7]), (300, None));
    let by_disk = UsageMap {
        sized_by: SizedBy::Disk,
        ..usage()
    };
    assert_eq!(sizes(&usage_entries(&by_disk)[7]), (0, Some(300)));
    let part = sub_usage(&by_disk, 1).unwrap();
    let gone = HashSet::from(["C:\\Users".to_string()]);
    assert_eq!(
        (part.sized_by, prune_usage(&by_disk, &gone).sized_by),
        (SizedBy::Disk, SizedBy::Disk)
    );
    // Without an index only Glint's own walk says what is taken up on the disk.
    let engines = [SizedBy::Length, SizedBy::Disk].map(UsageEngine::without_index);
    assert_eq!(engines, [UsageEngine::Pdu, UsageEngine::Glint]);
}

#[test]
fn an_item_whose_folder_comes_after_it_makes_no_map() {
    let mut nodes = sample();
    nodes[1].parent = 5;
    assert_eq!(
        UsageMap::of_items("C:\\".into(), items(&nodes)),
        Err(UsageError::BadParent)
    );
    assert_eq!(UsageMap::of_items("C:\\".into(), Vec::new()).map(|m| m.count), Ok(0));
}

#[test]
fn works_out_what_grew() {
    // What grew since a mark comes with the dates: each item's size then (or that it wasn't there, or a
    // file written since). Windows grew 400 from 200, all of it System32 (new); Users shrank by 50.
    let usage = usage();
    let grown = grown();
    let g = grown.growth.as_ref().unwrap();
    assert_eq!(
        (g.since, g.oldest, g.drive_then, g.drive_now),
        (1e12, 9e11, 5000.0, 5300.0)
    );
    assert_eq!((&grown.paths, &grown.size), (&usage.paths, &usage.size));
    let by: Vec<f64> = [0, 1, 2, 4, 5].iter().map(|&i| grew_by(&grown, i)).collect();
    assert_eq!(by, [300.0, 400.0, -50.0, 400.0, 0.0]);
    assert_eq!(
        growth_leaders(&grown, 3),
        [4],
        "System32 tells where Windows' growth went"
    );
    assert_eq!(growth_leaders(&usage, 3), Vec::<usize>::new());
    assert_eq!(grew_by(&usage, 1), 0.0);
    assert_eq!(
        sub_usage(&grown, 1).unwrap().growth.unwrap().previous,
        [200.0, WAS_NOT_THERE, WRITTEN_SINCE, 300.0]
    );
    let gone = HashSet::from(["C:\\Users".to_string()]);
    assert_eq!(
        prune_usage(&grown, &gone).growth.as_ref().unwrap().previous,
        [700.0, 200.0, 60.0, WAS_NOT_THERE, WRITTEN_SINCE, 300.0]
    );
}

#[test]
fn squarifies_a_box() {
    let values = [6.0, 6.0, 4.0, 3.0, 2.0, 2.0, 1.0];
    let mut boxes = vec![[0.0; 4]; values.len()];
    squarify(&values, 0.0, 0.0, 6.0, 4.0, |k, x, y, w, h| boxes[k] = [x, y, w, h]);
    let near = |a: f64, b: f64| (a - b).abs() < 1e-6;
    for (k, b) in boxes.iter().enumerate() {
        assert!(near(b[2] * b[3], values[k]), "area of {k}");
    }
    for a in 0..boxes.len() {
        for b in a + 1..boxes.len() {
            let [ax, ay, aw, ah] = boxes[a];
            let [bx, by, bw, bh] = boxes[b];
            assert!(
                ax + aw <= bx + 1e-6 || bx + bw <= ax + 1e-6 || ay + ah <= by + 1e-6 || by + bh <= ay + 1e-6,
                "{a} and {b} overlap"
            );
        }
    }
    // The first two (the biggest) share the first row along the short side, as squares would.
    let rounded = |b: [f64; 4]| b.map(|v| (v * 1e6).round() / 1e6);
    assert_eq!(rounded(boxes[0]), [0.0, 0.0, 3.0, 2.0]);
    assert_eq!(rounded(boxes[1]), [0.0, 2.0, 3.0, 2.0]);
    // Nothing to lay out, or no room.
    let mut called = false;
    squarify(&[], 0.0, 0.0, 6.0, 4.0, |_, _, _, _, _| called = true);
    squarify(&values, 0.0, 0.0, 0.0, 4.0, |_, _, _, _, _| called = true);
    squarify(&[0.0, 0.0], 0.0, 0.0, 6.0, 4.0, |_, _, _, _, _| called = true);
    assert!(!called);
}

#[test]
fn a_zero_value_does_not_flatten_what_follows_it() {
    // A 0-byte file is one zero among the sizes: the values after it must still be laid out in rows of
    // their own, not all in one strip.
    let values = [100.0, 0.0, 50.0, 40.0, 30.0, 20.0, 10.0];
    let mut boxes = vec![[0.0; 4]; values.len()];
    squarify(&values, 0.0, 0.0, 1000.0, 100.0, |k, x, y, w, h| {
        boxes[k] = [x, y, w, h];
    });
    let after = &boxes[2..];
    assert!(
        after.iter().any(|b| (b[0] - after[0][0]).abs() > 1e-6),
        "the values after the zero are in more than one column: {boxes:?}"
    );
    assert!(
        boxes.iter().all(|b| b.iter().all(|v| v.is_finite() && *v >= 0.0)),
        "every box is finite and inside the box: {boxes:?}"
    );
}

#[test]
fn lays_out_the_map() {
    let usage = usage();
    let layout = layout_usage(&usage, 800.0, 500.0);
    let near = |a: f64, b: f64| (a - b).abs() < 1e-6;
    let f = |v: f32| f64::from(v);
    let within = |i: usize, p: usize| {
        f(layout.x[i]) >= f(layout.x[p]) - 1e-3
            && f(layout.y[i]) >= f(layout.y[p]) - 1e-3
            && f(layout.x[i]) + f(layout.w[i]) <= f(layout.x[p]) + f(layout.w[p]) + 1e-3
            && f(layout.y[i]) + f(layout.h[i]) <= f(layout.y[p]) + f(layout.h[p]) + 1e-3
    };
    assert_eq!(
        (layout.x[0], layout.y[0], layout.w[0], layout.h[0]),
        (0.0, 0.0, 800.0, 500.0)
    );
    for i in 1..usage.count {
        assert!(
            within(i, usage.parent[i] as usize),
            "{} inside its folder",
            usage.names[i]
        );
    }
    assert_eq!(layout.kind, [FRAME, FRAME, FRAME, BLOCK, FRAME, BLOCK, BLOCK, BLOCK]);
    assert_eq!(
        layout.order,
        [0, 1, 4, 7, 5, 2, 6, 3],
        "frames before what's inside them"
    );
    // The folder mapped is split by size exactly: Windows 60%, Users 30%, pagefile.sys 6%, smaller items 4%.
    let area = |i: usize| f(layout.w[i]) * f(layout.h[i]);
    assert!(near(area(1) / 400_000.0, 0.6) && near(area(2) / 400_000.0, 0.3) && near(area(3) / 400_000.0, 0.06));
    assert!(near(f(layout.rest_w[0]) * f(layout.rest_h[0]) / 400_000.0, 0.04));
    assert!(layout.header[1] > 0.0, "big frames have a header");
    // Smaller items fill what's left of a frame: System32's 100 of 400 is a quarter of its inside.
    let rest4 = f(layout.rest_w[4]) * f(layout.rest_h[4]);
    assert!(near(rest4 / (area(7) + rest4), 0.25));
}

#[test]
fn finds_what_is_under_a_point() {
    // What's under the pointer: the innermost item; on a frame's header, the frame; on smaller items, its folder.
    let usage = usage();
    let layout = layout_usage(&usage, 800.0, 500.0);
    let f = |v: f32| f64::from(v);
    let centre = |i: usize| {
        (
            f(layout.x[i]) + f(layout.w[i]) / 2.0,
            f(layout.y[i]) + f(layout.h[i]) / 2.0,
        )
    };
    let hit = |(x, y): (f64, f64)| hit_test(&usage, &layout, x, y);
    assert_eq!(hit(centre(7)), Some(Hit { node: 7, rest: false }));
    assert_eq!(hit(centre(3)), Some(Hit { node: 3, rest: false }));
    assert_eq!(
        hit((f(layout.x[1]) + 5.0, f(layout.y[1]) + 5.0)),
        Some(Hit { node: 1, rest: false })
    );
    assert_eq!(
        hit((
            f(layout.rest_x[4]) + f(layout.rest_w[4]) / 2.0,
            f(layout.rest_y[4]) + f(layout.rest_h[4]) / 2.0
        )),
        Some(Hit { node: 4, rest: true })
    );
    assert_eq!(hit((900.0, 10.0)), None);
}

#[test]
fn draws_small_boxes_whole_or_not_at_all() {
    // A box too small for anything inside draws its folder whole.
    let usage = usage();
    let tiny = layout_usage(&usage, 30.0, 20.0);
    assert!(tiny.kind[1] == BLOCK || tiny.kind[1] == HIDDEN);
    assert_eq!(tiny.kind[7], HIDDEN);
    assert_eq!(layout_usage(&usage, 0.0, 0.0).order.len(), 0);
}

#[test]
fn prunes_deleted_items() {
    // Deleting from the map: the item and what's in it go, and every folder above it shrinks.
    let usage = usage();
    let gone = HashSet::from(["C:\\Windows\\System32".to_string()]);
    let pruned = prune_usage(&usage, &gone);
    assert_eq!(
        pruned.names,
        ["", "Windows", "Users", "pagefile.sys", "notes.txt", "é\u{1F600}.mkv"]
    );
    assert_eq!(pruned.size, [600.0, 200.0, 300.0, 60.0, 50.0, 250.0]);
    assert_eq!(pruned.parent, [NO_PARENT, 0, 0, 0, 1, 2]);
    assert_eq!(pruned.first, [1, 4, 5, 0, 0, 0]);
    assert_eq!(pruned.end, [4, 5, 6, 0, 0, 0]);
    let nothing = HashSet::from(["C:\\nothing".to_string()]);
    assert!(matches!(prune_usage(&usage, &nothing), Cow::Borrowed(m) if std::ptr::eq(m, &raw const usage)));
}

#[test]
fn goes_into_a_folder_of_a_map() {
    // Going into a folder of a map: its part of the map, as a map of that folder.
    let usage = usage();
    let sub = sub_usage(&usage, 1).unwrap();
    assert_eq!((sub.path.as_str(), sub.count), ("C:\\Windows", 4));
    assert_eq!(sub.names, ["Windows", "System32", "notes.txt", "big.dll"]);
    assert_eq!(sub.parent, [NO_PARENT, 0, 0, 1]);
    assert_eq!(sub.size, [600.0, 400.0, 50.0, 300.0]);
    assert_eq!(
        (sub.first.as_slice(), sub.end.as_slice()),
        (&[1, 3, 0, 0][..], &[3, 4, 0, 0][..])
    );
    assert_eq!(sub_usage(&usage, 3).unwrap().names, ["pagefile.sys"]);
    assert!(sub_usage(&usage, 99).is_none());
}
