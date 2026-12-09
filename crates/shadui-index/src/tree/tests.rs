//! Tests of the tree module.

use super::arena::Kids;
use super::builder::{Builder, parents_first};
use super::marks_of;
use super::{
    ATTRS, FIRST_USER_RECORD, LINK_USED, MAX_SIZE, Marked, NONE, REC_DIR, REC_USED, ROOT, Rank, Rec, RecordState,
    Search, Tree, UsageItem, make_ref,
};
use crate::num;
use crate::proto::{HIT_BY_COMMENT, HIT_BY_TAG};
use crate::query::{Excludes, NameMatcher};
use crate::wtf8::Wtf8Buf;
use glint_query::{Filters, fold};
use std::collections::HashMap;
use std::path::Path;

const KB: u64 = 1024;

/// A path the tree built, as text.
fn text(path: Option<Vec<u8>>) -> String {
    String::from_utf8(path.unwrap()).unwrap()
}

/// A reference to folder `n`: the root has sequence number 5, the test's other folders 1.
fn parent_ref(n: u32) -> u64 {
    make_ref(n, if n == ROOT { 5 } else { 1 })
}

fn dir(seq: u16, names: &[(u32, &str)]) -> RecordState {
    RecordState {
        seq,
        dir: true,
        attrs: 0,
        modified: 1,
        size: 0,
        names: names.iter().map(|&(p, n)| (parent_ref(p), n.into())).collect(),
        ..Default::default()
    }
}

fn file(size: u64, names: &[(u32, &str)]) -> RecordState {
    RecordState {
        seq: 1,
        dir: false,
        attrs: 0x20,
        modified: 2,
        size,
        names: names.iter().map(|&(p, n)| (parent_ref(p), n.into())).collect(),
        ..Default::default()
    }
}

/// C:\Users\me\{a.txt 1K, docs\{b.pdf 10K, .hidden\c.pdf 100K}}, C:\Data\big.bin 1M.
fn sample() -> Tree {
    let mut tree = Tree::default();
    tree.set_record(
        ROOT,
        &RecordState {
            seq: 5,
            dir: true,
            names: vec![(make_ref(ROOT, 5), ".".into())],
            ..Default::default()
        },
    );
    tree.set_record(20, &dir(1, &[(ROOT, "Users")]));
    tree.set_record(21, &dir(1, &[(20, "me")]));
    tree.set_record(22, &file(KB, &[(21, "a.txt")]));
    tree.set_record(23, &dir(1, &[(21, "docs")]));
    tree.set_record(24, &file(10 * KB, &[(23, "b.pdf")]));
    let mut hidden = dir(1, &[(23, ".hidden")]);
    hidden.attrs = 0x2;
    tree.set_record(25, &hidden);
    tree.set_record(26, &file(100 * KB, &[(25, "c.pdf")]));
    tree.set_record(30, &dir(1, &[(ROOT, "Data")]));
    tree.set_record(31, &file(1024 * KB, &[(30, "big.bin")]));
    tree
}

fn marked_file(label: &str, tags: &str, comment: &str) -> RecordState {
    let opt = |s: &str| (!s.is_empty()).then(|| s.to_string());
    RecordState {
        label: opt(label),
        tags: opt(tags),
        comment: opt(comment),
        ..file(1, &[(ROOT, "m.txt")])
    }
}

#[test]
fn a_records_marks_come_and_go_with_it() {
    let mut tree = sample();
    tree.set_record(50, &marked_file("Red", "a", ""));
    assert_eq!(
        tree.marked(50),
        Some(&Marked {
            label: "Red".into(),
            tags: "a".into(),
            comment: "".into()
        })
    );
    tree.set_record(50, &marked_file("", "", ""));
    assert_eq!(tree.marked(50), None);
    tree.set_record(50, &marked_file("Red", "", "c"));
    tree.remove_record(50);
    assert_eq!(tree.marked(50), None);
}

#[test]
fn tags_and_labels_and_comments_are_counted_from_the_marks() {
    let low = |v: Vec<(String, u64)>| v.into_iter().map(|(t, c)| (t.to_lowercase(), c)).collect::<Vec<_>>();
    let mut tree = sample();
    tree.set_record(50, &marked_file("Red", "Work\nhome\nwork", "c"));
    tree.set_record(51, &marked_file("red", "work", ""));
    tree.set_record(52, &marked_file("Blue", "WORK", "d"));
    assert_eq!(
        low(tree.tag_counts()),
        [("work".to_string(), 4), ("home".to_string(), 1)]
    );
    assert_eq!(
        low(tree.label_counts()),
        [("red".to_string(), 2), ("blue".to_string(), 1)]
    );
    assert_eq!(tree.comments(), 2);
    // Alike in any case is one, shown as first met (within one record, in its order).
    tree.remove_record(51);
    tree.remove_record(52);
    assert_eq!(tree.tag_counts(), [("Work".to_string(), 2), ("home".to_string(), 1)]);
    assert_eq!(tree.label_counts(), [("Red".to_string(), 1)]);
    tree.remove_record(50);
    assert!(tree.tag_counts().is_empty() && tree.label_counts().is_empty());
    assert_eq!(tree.comments(), 0);
}

#[test]
fn a_far_record_keeps_what_was_read_for_it() {
    let mut tree = sample();
    tree.set_marks(
        50,
        Marked {
            label: "L".into(),
            tags: "old".into(),
            comment: "read".into(),
        },
    );
    tree.set_record(
        50,
        &RecordState {
            far: true,
            ..marked_file("", "new", "")
        },
    );
    assert_eq!(
        tree.marked(50),
        Some(&Marked {
            label: "L".into(),
            tags: "new".into(),
            comment: "read".into()
        })
    );
    assert!(tree.far.contains(&50));
    tree.set_record(50, &marked_file("", "new", ""));
    assert_eq!(
        tree.marked(50),
        Some(&Marked {
            tags: "new".into(),
            ..Default::default()
        })
    );
    assert!(!tree.far.contains(&50));
}

#[test]
fn set_marks_with_nothing_removes_the_marks_and_the_far() {
    let mut tree = sample();
    tree.set_record(
        50,
        &RecordState {
            far: true,
            ..marked_file("", "t", "")
        },
    );
    assert!(tree.far.contains(&50));
    tree.set_marks(50, Marked::default());
    assert_eq!(tree.marked(50), None);
    assert!(!tree.far.contains(&50));
}

#[test]
fn the_builder_adds_up_a_records_tags_and_an_extensions_comment_and_remembers_far() {
    let mut builder = Builder::new(100);
    builder.record(50, 1, false, 0x20, 0);
    builder.tags(50, "a".into());
    builder.comment(50, "note".into());
    builder.far(50);
    let tree = builder.tree;
    assert_eq!(
        tree.marked(50),
        Some(&Marked {
            label: "".into(),
            tags: "a".into(),
            comment: "note".into()
        })
    );
    assert!(tree.far.contains(&50));
}

fn size(tree: &Tree, n: u32) -> u64 {
    tree.rec(n).unwrap().size()
}

/// Folder totals and counts kept incrementally must equal a recount from scratch.
fn assert_totals(tree: &mut Tree) {
    let before: Vec<u64> = tree.recs.iter().map(Rec::size).collect();
    let counts = tree.desc_counts.clone();
    tree.recompute_totals();
    let after: Vec<u64> = tree.recs.iter().map(Rec::size).collect();
    assert_eq!(before, after);
    assert_eq!(counts, tree.desc_counts, "counts below each folder");
}

#[test]
fn a_name_that_isnt_valid_unicode_is_kept_and_matched_as_its_text() {
    let mut tree = sample();
    let wide = |text: &str, surrogate: u16| {
        let mut units: Vec<u16> = text.encode_utf16().collect();
        units.insert(2, surrogate);
        Wtf8Buf::from_wide(&units)
    };
    // Users\Fo\u{dc00}lder\Fi\u{d800}le.txt
    let (folder, name) = (wide("Folder", 0xDC00), wide("File.txt", 0xD800));
    tree.set_record(
        40,
        &RecordState {
            names: vec![(parent_ref(20), folder.clone())],
            ..dir(1, &[])
        },
    );
    tree.set_record(
        41,
        &RecordState {
            names: vec![(parent_ref(40), name.clone())],
            ..file(5, &[])
        },
    );
    let id = tree.links_of(41).next().unwrap();
    assert_eq!(tree.name_bytes(id), name.as_bytes());
    assert_eq!(tree.name(id), "Fi\u{FFFD}le.txt");
    let mut cache = HashMap::new();
    assert_eq!(
        tree.path(id, &mut cache).unwrap(),
        [b"Users\\".as_slice(), folder.as_bytes(), b"\\", name.as_bytes()].concat()
    );
    assert_eq!(tree.resolve("users\\fo\u{FFFD}lder"), Some(40));
    // The same names again keep the same link.
    tree.set_record(
        41,
        &RecordState {
            names: vec![(parent_ref(40), name)],
            ..file(5, &[])
        },
    );
    assert_eq!(tree.links_of(41).collect::<Vec<_>>(), [id]);
    let excludes = Excludes::default();
    for query in ["fi\u{FFFD}le", "Fi?le.txt", "le.txt", "fo\u{FFFD}lder\\ le.txt"] {
        let matcher = NameMatcher::new(query).unwrap();
        let found = tree.search(&Search {
            matcher: &matcher,
            filters: &Filters::default(),
            now: 0,
            scope: ROOT,
            hidden: true,
            excludes: &excludes,
        });
        assert_eq!(found, [id], "{query}");
    }
}

/// Two folders whose names differ only in an unpaired surrogate have the same text, and two in a case-sensitive
/// folder differ only in case. Each is found by its name as the disk has it.
#[test]
fn a_folder_is_found_by_its_name_as_the_disk_has_it() {
    let mut tree = sample();
    let odd = |surrogate: u16| {
        let mut units: Vec<u16> = "Folder".encode_utf16().collect();
        units.insert(2, surrogate);
        Wtf8Buf::from_wide(&units)
    };
    let (first, second) = (odd(0xDC00), odd(0xDC01));
    for (n, name) in [(40, &first), (41, &second)] {
        tree.set_record(
            n,
            &RecordState {
                names: vec![(parent_ref(20), name.clone())],
                ..dir(1, &[])
            },
        );
    }
    tree.set_record(42, &dir(1, &[(21, "Docs")]));
    let below_users = |name: &Wtf8Buf| [b"Users\\".as_slice(), name.as_bytes()].concat();
    assert_eq!(tree.resolve_wtf8(&below_users(&first)), Some(40));
    assert_eq!(tree.resolve_wtf8(&below_users(&second)), Some(41));
    assert!(matches!(tree.resolve("users\\FO\u{FFFD}LDER"), Some(40 | 41)));
    assert_eq!(tree.resolve_wtf8(br"Users\me\Docs"), Some(42));
    assert_eq!(tree.resolve_wtf8(br"Users\me\docs"), Some(23));
    assert_eq!(tree.resolve("Users/me/docs/"), Some(23));
    assert_eq!(tree.resolve_wtf8(br"Users\nobody"), None);
}

fn find(tree: &Tree, query: &str, scope: u32, hidden: bool, excludes: &[&str]) -> Vec<String> {
    let (names, filters) = glint_query::parse(query).unwrap();
    let matcher = NameMatcher::from_terms(names);
    // 2026-01-01 as a FILETIME, for dm:.
    let now = 134_116_992_000_000_000;
    let excludes = Excludes::new(&excludes.iter().map(ToString::to_string).collect::<Vec<_>>());
    let mut cache = HashMap::new();
    let mut paths: Vec<String> = tree
        .search(&Search {
            matcher: &matcher,
            filters: &filters,
            now,
            scope,
            hidden,
            excludes: &excludes,
        })
        .into_iter()
        .map(|id| text(tree.path(id, &mut cache)))
        .collect();
    paths.sort();
    paths
}

#[test]
fn a_size_no_drive_holds_leaves_the_totals_right() {
    // Records the `mft_scan` fuzz target found: a file's size, read again as a change, is past what an i64
    // holds. The entry reads them into an index and takes them again as changes.
    #[cfg(windows)]
    crate::fuzzing::mft_scan(include_bytes!("../../tests/data/fuzz/mft-scan-size-past-i64.bin"));
    let mut tree = sample();
    let before = size(&tree, 20);
    let huge = |bytes: u64| file(bytes, &[(20, "huge.bin")]);
    tree.set_record(90, &huge(7));
    for bytes in [1 << 63, u64::MAX, (1 << 63) + 3] {
        tree.set_record(90, &huge(bytes));
        // What is kept stops at MAX_SIZE, the file's size and its folders' totals.
        assert_eq!((size(&tree, 90), size(&tree, 20)), (MAX_SIZE, MAX_SIZE));
    }
    tree.set_record(90, &huge(7));
    tree.recompute_totals();
    assert_eq!(size(&tree, 20), before + 7);
}

#[test]
fn totals_follow_every_change() {
    let mut tree = sample();
    assert_eq!(size(&tree, 23), 110 * KB);
    assert_eq!(size(&tree, 20), 111 * KB);
    assert_eq!(size(&tree, ROOT), 1135 * KB);
    assert_totals(&mut tree);

    // A file grows.
    tree.set_record(24, &file(20 * KB, &[(23, "b.pdf")]));
    assert_eq!((size(&tree, 23), size(&tree, ROOT)), (120 * KB, 1145 * KB));
    // A folder moves to another parent, taking its total along.
    tree.set_record(23, &dir(1, &[(30, "docs")]));
    assert_eq!((size(&tree, 21), size(&tree, 30)), (KB, 1144 * KB));
    assert_eq!(size(&tree, ROOT), 1145 * KB);
    assert_totals(&mut tree);
    // A file is deleted.
    tree.remove_record(31);
    assert_eq!((size(&tree, 30), size(&tree, ROOT)), (120 * KB, 121 * KB));
    // A record is reused for a different file (new sequence number).
    tree.set_record(
        22,
        &RecordState {
            seq: 2,
            ..file(5 * KB, &[(30, "new.txt")])
        },
    );
    assert_eq!((size(&tree, 21), size(&tree, 30)), (0, 125 * KB));
    assert_totals(&mut tree);
}

#[test]
fn notes_what_folders_held_at_the_last_mark() {
    let mut tree = sample();
    tree.growth.mark(0, size(&tree, ROOT));
    // b.pdf grows twice: its folders are noted at their sizes before the first time.
    tree.set_record(24, &file(20 * KB, &[(23, "b.pdf")]));
    tree.set_record(24, &file(30 * KB, &[(23, "b.pdf")]));
    // A new folder, with a file in it.
    tree.set_record(50, &dir(1, &[(30, "new")]));
    tree.set_record(51, &file(5 * KB, &[(50, "n.bin")]));
    // A folder moves: it stays as big, the folders it left and joined change.
    tree.set_record(25, &dir(1, &[(30, ".hidden")]));
    // Recounting to undo drift notes nothing.
    tree.recompute_totals();
    tree.growth.mark(1, size(&tree, ROOT));

    let then = |tree: &Tree, n: u32, epoch: u16| {
        let r = tree.rec(n).unwrap();
        tree.growth.then(n, r.seq(), epoch, r.size())
    };
    assert_eq!((then(&tree, 23, 0), size(&tree, 23)), (Some(110 * KB), 30 * KB));
    assert_eq!(then(&tree, 21, 0), Some(111 * KB));
    assert_eq!((then(&tree, 30, 0), size(&tree, 30)), (Some(1024 * KB), 1129 * KB));
    assert_eq!(then(&tree, ROOT, 0), Some(1135 * KB));
    assert_eq!(then(&tree, 50, 0), None);
    assert_eq!(then(&tree, 25, 0), Some(100 * KB));
    // At the second mark, they were as they are now.
    assert_eq!(then(&tree, 23, 1), Some(30 * KB));
    assert_eq!(then(&tree, 50, 1), Some(5 * KB));

    // The folder is deleted and its record made into another folder: that one is new.
    tree.remove_record(51);
    tree.remove_record(50);
    tree.set_record(50, &dir(2, &[(ROOT, "again")]));
    assert_eq!(then(&tree, 50, 1), None);
    assert_totals(&mut tree);
}

/// What noting folders for growth costs a file change, eight folders deep (run with --release
/// --ignored --nocapture).
#[test]
#[ignore = "a timing measurement, not a check"]
fn growth_notes_cost_little() {
    let build = || {
        let mut tree = Tree::default();
        tree.set_record(
            ROOT,
            &RecordState {
                seq: 5,
                dir: true,
                ..Default::default()
            },
        );
        for (i, n) in (100..108u32).enumerate() {
            tree.set_record(n, &dir(1, &[(if i == 0 { ROOT } else { n - 1 }, "d")]));
        }
        for n in 1000..201_000u32 {
            tree.set_record(n, &file(1, &[(100 + n % 8, "f")]));
        }
        tree
    };
    let run = |tree: &mut Tree| {
        let started = std::time::Instant::now();
        for round in 0..3u64 {
            for n in 1000..201_000u32 {
                tree.set_record(n, &file(2 + round, &[(100 + n % 8, "f")]));
            }
        }
        started.elapsed().as_secs_f64() * 1e9 / 600_000.0
    };
    let mut plain = build();
    let mut noted = build();
    noted.growth.mark(0, 0);
    let (without, with) = (run(&mut plain), run(&mut noted));
    println!("a file change: {without:.0} ns without growth notes, {with:.0} ns with");
}

fn listed(tree: &Tree, dir: u32) -> Vec<String> {
    let mut names: Vec<String> = tree.list(dir).into_iter().map(|id| tree.name(id).to_string()).collect();
    names.sort();
    names
}

#[test]
fn lists_what_is_right_inside_a_folder() {
    let mut tree = sample();
    // Empty files and folders are listed too, and hidden ones (the app hides them as it's set to);
    // what's further down isn't.
    tree.set_record(40, &file(0, &[(21, "empty.txt")]));
    tree.set_record(41, &dir(1, &[(21, "New folder")]));
    assert_eq!(listed(&tree, 21), ["New folder", "a.txt", "docs", "empty.txt"]);
    assert_eq!(listed(&tree, 23), [".hidden", "b.pdf"]);
    assert_eq!(listed(&tree, 41), Vec::<String>::new());
    // NTFS's own records in the root aren't items.
    tree.set_record(11, &dir(1, &[(ROOT, "$Extend")]));
    tree.set_record(3, &file(10, &[(ROOT, "$Volume")]));
    assert_eq!(listed(&tree, ROOT), ["Data", "Users"]);
    // A hard link is listed in each folder it's in.
    tree.set_record(42, &file(KB, &[(21, "one.dll"), (30, "two.dll")]));
    assert!(listed(&tree, 21).contains(&"one.dll".to_string()) && listed(&tree, 30).contains(&"two.dll".to_string()));
}

#[test]
fn hard_links_count_where_they_are() {
    let mut tree = sample();
    tree.set_record(40, &file(2 * KB, &[(21, "one.dll"), (30, "two.dll")]));
    assert_eq!((size(&tree, 21), size(&tree, 30)), (113 * KB, 1026 * KB));
    assert_eq!(
        find(&tree, "dll", ROOT, false, &[]),
        [r"Data\two.dll", r"Users\me\one.dll"]
    );
    // One link goes away, the other stays.
    tree.set_record(40, &file(2 * KB, &[(30, "two.dll")]));
    assert_eq!((size(&tree, 21), size(&tree, 30)), (111 * KB, 1026 * KB));
    assert_totals(&mut tree);
    assert_eq!(tree.links_of(40).count(), 1);
}

#[test]
fn a_search_asks_the_marks_filter_of_each_records_marks() {
    let mut tree = sample();
    // a.txt is labeled and tagged, b.pdf has a comment, and nothing else is marked.
    tree.set_record(
        22,
        &RecordState {
            label: Some("Red".into()),
            tags: Some("work\nold".into()),
            ..file(KB, &[(21, "a.txt")])
        },
    );
    tree.set_record(
        24,
        &RecordState {
            comment: Some("LACP rate fast".into()),
            ..file(10 * KB, &[(23, "b.pdf")])
        },
    );
    let none = Vec::<String>::new();
    assert_eq!(find(&tree, "label:red", ROOT, false, &[]), [r"Users\me\a.txt"]);
    assert_eq!(find(&tree, "tag:WORK", ROOT, false, &[]), [r"Users\me\a.txt"]);
    // A label answers to tag: too, so tag:red finds what it found in 0.16.
    assert_eq!(find(&tree, "tag:red", ROOT, false, &[]), [r"Users\me\a.txt"]);
    assert_eq!(find(&tree, "comment:lacp", ROOT, false, &[]), [r"Users\me\docs\b.pdf"]);
    assert_eq!(
        find(&tree, "has:mark", ROOT, false, &[]),
        [r"Users\me\a.txt", r"Users\me\docs\b.pdf"]
    );
    assert_eq!(find(&tree, "label:blue", ROOT, false, &[]), none);
    // Not: what has no marks at all is wanted too.
    assert_eq!(find(&tree, "!has:mark file:", ROOT, false, &[]), [r"Data\big.bin"]);
    assert_eq!(find(&tree, "!tag:old pdf", ROOT, false, &[]), [r"Users\me\docs\b.pdf"]);
    // Beside a name and another filter.
    assert_eq!(
        find(&tree, "a label:red ext:txt", ROOT, false, &[]),
        [r"Users\me\a.txt"]
    );
    assert_eq!(find(&tree, "b label:red", ROOT, false, &[]), none);
    // Marks that go take the item out of the answer.
    tree.set_record(22, &file(KB, &[(21, "a.txt")]));
    assert_eq!(find(&tree, "label:red", ROOT, false, &[]), none);
}

#[test]
fn searches_below_a_scope_like_fd() {
    let tree = sample();
    assert_eq!(find(&tree, "pdf", ROOT, false, &[]), [r"Users\me\docs\b.pdf"]);
    assert_eq!(
        find(&tree, "pdf", ROOT, true, &[]),
        [r"Users\me\docs\.hidden\c.pdf", r"Users\me\docs\b.pdf"]
    );
    // Searching inside a hidden folder finds what's in it, as fd does when given that folder.
    assert_eq!(find(&tree, "*.pdf", 25, false, &[]), [r"Users\me\docs\.hidden\c.pdf"]);
    assert_eq!(find(&tree, "a b", ROOT, true, &[]), Vec::<String>::new());
    assert_eq!(find(&tree, "e", 30, false, &[]), Vec::<String>::new());
    assert_eq!(find(&tree, "*", 21, true, &[]).len(), 5);
    assert_eq!(find(&tree, "*", 21, true, &["docs"]), [r"Users\me\a.txt"]);
    assert_eq!(
        find(&tree, "*", 21, true, &[r"docs\.hidden", "*.txt"]),
        [r"Users\me\docs", r"Users\me\docs\b.pdf"]
    );
    // Path terms (`\`, `/` or `path:`) match against the item's path.
    assert_eq!(
        find(&tree, r"me\docs\b.pdf", ROOT, false, &[]),
        [r"Users\me\docs\b.pdf"]
    );
    assert_eq!(
        find(&tree, "Users/me/docs/b.pdf", ROOT, false, &[]),
        [r"Users\me\docs\b.pdf"]
    );
    assert_eq!(
        find(&tree, r"C:\Users\me\docs\b.pdf", ROOT, false, &[]),
        [r"Users\me\docs\b.pdf"]
    );
    assert_eq!(
        find(&tree, "path:docs b.pdf", ROOT, false, &[]),
        [r"Users\me\docs\b.pdf"]
    );
    // The root folder itself and NTFS metadata never show up.
    assert!(find(&tree, ".", ROOT, true, &[]).iter().all(|p| p.contains('.')));
}

#[test]
fn ranks_the_best_matches_first() {
    let mut tree = sample();
    tree.set_record(50, &dir(1, &[(ROOT, "Windows")]));
    tree.set_record(51, &dir(1, &[(50, "System32")]));
    tree.set_record(52, &file(KB, &[(51, "report.dll")]));
    tree.set_record(53, &file(KB, &[(21, "Q3 report.pdf")]));
    tree.set_record(54, &file(KB, &[(23, "reports 2026.xlsx")]));
    tree.set_record(55, &file(KB, &[(23, "Report.pdf")]));
    tree.set_record(56, &file(KB, &[(30, "misreported.txt")]));
    tree.set_record(57, &file(KB, &[(21, "Report.docx")]));
    let matcher = NameMatcher::from_terms(vec!["report".into()]);
    let search = Search {
        matcher: &matcher,
        filters: &Filters::default(),
        now: 0,
        scope: ROOT,
        hidden: false,
        excludes: &Excludes::default(),
    };
    let found = tree.search(&search);
    let mut cache = HashMap::new();
    let mut paths = |ranked: Vec<Rank>| {
        ranked
            .into_iter()
            .map(|r| text(tree.path(r.id, &mut cache)))
            .collect::<Vec<_>>()
    };
    // As typed (the shorter path first), starting with it, a word starting with it, then inside a
    // word; Windows' own copy, though named as typed, behind every other one named as typed.
    assert_eq!(
        paths(tree.rank(&found, &search, b"report", 10)),
        [
            r"Users\me\Report.docx",
            r"Users\me\docs\Report.pdf",
            r"Windows\System32\report.dll",
            r"Users\me\docs\reports 2026.xlsx",
            r"Users\me\Q3 report.pdf",
            r"Data\misreported.txt"
        ]
    );
    // The best two of them all, whatever the index order.
    assert_eq!(
        paths(tree.rank(&found, &search, b"report", 2)),
        [r"Users\me\Report.docx", r"Users\me\docs\Report.pdf"]
    );
    // No one waits for the answer any more: the scan gives up.
    assert_eq!(tree.search_until(&search, &|| false), found);
    assert_eq!(tree.search_until(&search, &|| true), Vec::<u32>::new());
}

#[test]
fn close_matches_come_closest_first() {
    let mut tree = sample();
    tree.set_record(40, &file(KB, &[(30, "Phtograhps 2.zip")]));
    tree.set_record(41, &file(KB, &[(30, "Photographs.zip")]));
    tree.set_record(42, &file(KB, &[(30, "graphs.txt")]));
    let matcher = NameMatcher::near(vec!["photgraphs".into()]).unwrap();
    let mut cache = HashMap::new();
    let found: Vec<String> = tree
        .search(&Search {
            matcher: &matcher,
            filters: &Filters::default(),
            now: 0,
            scope: ROOT,
            hidden: false,
            excludes: &Excludes::default(),
        })
        .into_iter()
        .map(|id| text(tree.path(id, &mut cache)))
        .collect();
    assert_eq!(
        found,
        [r"Data\Photographs.zip", r"Data\Phtograhps 2.zip"],
        "one edit away before two, whatever the index order"
    );
}

#[test]
fn resolves_paths_and_lists_folder_sizes() {
    let tree = sample();
    assert_eq!(tree.resolve(r"users\ME\Docs"), Some(23));
    assert_eq!(tree.resolve(r"\Users/me/"), Some(21));
    assert_eq!(tree.resolve(""), Some(ROOT));
    assert_eq!(tree.resolve(r"Users\nobody"), None);
    assert_eq!(tree.resolve(r"Users\me\a.txt"), None);
    let mut sizes = tree.child_dirs(ROOT);
    sizes.sort();
    assert_eq!(
        sizes,
        [("Data".to_string(), 1024 * KB), ("Users".to_string(), 111 * KB)]
    );
    let mut cache = HashMap::new();
    assert_eq!(tree.dir_path(25, &mut cache), Some(&br"Users\me\docs\.hidden"[..]));
    assert_eq!(tree.dir_path(ROOT, &mut cache), Some(&b""[..]));
}

#[test]
fn counts_the_files_and_folders_below_a_folder() {
    let mut tree = sample();
    assert_eq!(tree.count_below(ROOT), (4, 5));
    assert_eq!(tree.count_below(21), (3, 2), "hidden ones too");
    assert_eq!(tree.count_below(25), (1, 0));
    assert_eq!(tree.count_below(30), (1, 0));
    // A file with a name in two places counts in each, as a walk finds it.
    tree.set_record(40, &file(2 * KB, &[(21, "one.dll"), (30, "two.dll")]));
    assert_eq!(
        (tree.count_below(ROOT), tree.count_below(21), tree.count_below(30)),
        ((6, 5), (4, 2), (2, 0))
    );
    // Moved and deleted: counted where they are now.
    tree.set_record(23, &dir(1, &[(30, "docs")]));
    tree.remove_record(26);
    assert_eq!((tree.count_below(21), tree.count_below(30)), ((2, 0), (3, 2)));
    assert_eq!(tree.count_below(ROOT), (5, 5));
}

/// docs and what's in it deleted, and Windows hands their records to what's made next: a folder in me
/// (docs' record, 23) and a file in it (b.pdf's, 24), in one batch. Its old name still counts b.pdf in
/// 23 when it goes, so the counts above it are off until the next recount: the listing must not trust
/// them.
#[test]
fn a_record_used_again_never_hides_files_from_a_listing() {
    let mut tree = sample();
    let new_folder = dir(2, &[(21, "new")]);
    let new_file = RecordState {
        seq: 2,
        names: vec![(make_ref(23, 2), "x.txt".into())],
        ..file(5, &[])
    };
    let batch = vec![(26, None), (25, None), (23, Some(new_folder)), (24, Some(new_file))];
    for (n, state) in parents_first(batch) {
        match state {
            Some(state) => tree.set_record(n, &state),
            None => tree.remove_record(n),
        }
    }
    assert_eq!(listed(&tree, 21), ["a.txt", "new"]);
    assert_eq!(listed(&tree, 23), ["x.txt"]);
    tree.recompute_totals();
    assert_eq!(tree.count_below(21), (2, 1));
}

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
                let rec = tree.link(id).rec;
                if tree.recs[rec as usize].size() > 0 {
                    found.push((id, tree.recs[rec as usize].size(), true));
                    next.push(rec);
                }
            }
        }
        level = next;
    }
    for (id, link) in tree.links.iter().enumerate() {
        let rec = tree.recs[link.rec as usize];
        if link.flags & LINK_USED != 0
            && open.contains(&link.parent)
            && !rec.dir()
            && rec.size() > 0
            && link.rec >= FIRST_USER_RECORD
        {
            found.push((u32::try_from(id).unwrap(), rec.size(), false));
        }
    }
    let mut order: Vec<usize> = (0..found.len()).collect();
    order.sort_by(|&a, &b| found[b].1.cmp(&found[a].1).then(a.cmp(&b)));
    let mut kept: Vec<u32> = order.iter().take(max).map(|&i| found[i].0).collect();
    // Their folders, up to the folder mapped.
    for &id in &kept.clone() {
        let mut up = tree.link(id).parent;
        while up != dir {
            let link = tree.recs[up as usize].first_link;
            if !kept.contains(&link) {
                kept.push(link);
            }
            up = tree.link(link).parent;
        }
    }
    let mut items: Vec<(String, u64, bool, String)> = kept
        .iter()
        .map(|&id| {
            let rec = tree.recs[tree.link(id).rec as usize];
            (
                tree.name(id).to_string(),
                rec.size(),
                rec.dir(),
                text(tree.dir_path(tree.link(id).parent, &mut cache).map(<[u8]>::to_vec)),
            )
        })
        .collect();
    items.sort();
    (items, found.len() > max)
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
                let mut cache = HashMap::new();
                let mut got: Vec<(String, u64, bool, String)> = items[1..]
                    .iter()
                    .map(|i| {
                        (
                            tree.name(i.link).to_string(),
                            i.size,
                            i.dir,
                            text(tree.dir_path(tree.link(i.link).parent, &mut cache).map(<[u8]>::to_vec)),
                        )
                    })
                    .collect();
                got.sort();
                assert_eq!(
                    (got, limited),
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

#[test]
fn non_ascii_names() {
    let mut tree = sample();
    tree.set_record(50, &file(1, &[(21, "Ünïcödé Résumé.PDF")]));
    assert_eq!(
        find(&tree, "résumé", ROOT, false, &[]),
        [r"Users\me\Ünïcödé Résumé.PDF"]
    );
    assert_eq!(
        find(&tree, "ÜNÏ*.pdf", ROOT, false, &[]),
        [r"Users\me\Ünïcödé Résumé.PDF"]
    );
    tree.set_record(51, &dir(1, &[(21, "Été")]));
    assert_eq!(tree.resolve(r"users\me\ÉTÉ"), Some(51));
}

#[test]
fn orphans_and_stale_parents_are_not_found() {
    let mut tree = sample();
    // A name whose parent record was reused (sequence mismatch) hangs nowhere.
    tree.set_record(
        60,
        &RecordState {
            names: vec![(make_ref(21, 9), "stale.txt".into())],
            ..file(1, &[])
        },
    );
    // A name in NTFS metadata ($Extend is record 11).
    tree.set_record(61, &file(1, &[(11, "$Quota")]));
    assert_eq!(find(&tree, "stale", ROOT, true, &[]), Vec::<String>::new());
    assert_eq!(find(&tree, "quota", ROOT, true, &[]), Vec::<String>::new());
}

#[test]
fn a_folder_made_again_keeps_what_is_made_in_it() {
    // docs (23) goes with everything in it and is made again at once, with b.pdf in it: NTFS
    // gives the new docs b.pdf's old record (24), and the new b.pdf docs' old one (23). The
    // journal lists 23 first (b.pdf's delete), so read in that order, b.pdf would find the old
    // b.pdf in 24 and hang nowhere.
    let docs = RecordState {
        seq: 2,
        ..dir(2, &[(21, "docs")])
    };
    let pdf = RecordState {
        seq: 2,
        names: vec![(make_ref(24, 2), "b.pdf".into())],
        ..file(10 * KB, &[])
    };
    let batch = vec![(23, Some(pdf)), (24, Some(docs)), (25, None), (26, None)];
    let order = |batch: &[(u32, Option<RecordState>)]| batch.iter().map(|(n, _)| *n).collect::<Vec<_>>();
    assert_eq!(order(&parents_first(batch.clone())), [24, 23, 25, 26]);

    let apply = |batch: Vec<(u32, Option<RecordState>)>| {
        let mut tree = sample();
        for (n, state) in batch {
            match state {
                Some(state) => tree.set_record(n, &state),
                None => tree.remove_record(n),
            }
        }
        tree
    };
    assert_eq!(
        find(&apply(batch.clone()), "b.pdf", ROOT, true, &[]),
        Vec::<String>::new()
    );
    let mut tree = apply(parents_first(batch));
    assert_eq!(find(&tree, "*.pdf", ROOT, true, &[]), [r"Users\me\docs\b.pdf"]);
    assert_eq!(size(&tree, 21), KB + 10 * KB);
    assert_totals(&mut tree);

    // A cycle (a move between two reads) still places every record once.
    let a = RecordState {
        names: vec![(parent_ref(41), "a".into())],
        ..dir(1, &[])
    };
    let b = RecordState {
        names: vec![(parent_ref(40), "b".into())],
        ..dir(1, &[])
    };
    assert_eq!(
        order(&parents_first(vec![(40, Some(a)), (41, Some(b)), (42, None)])),
        [41, 40, 42]
    );
}

#[test]
fn builder_links_names_once_all_records_are_known() {
    let mut builder = Builder::new(32);
    // A damaged extension record naming a base record far past the scan is ignored, not made room for.
    builder.name(1 << 30, make_ref(20, 1), &"far.txt".into());
    builder.size(1 << 30, 1);
    // Children before their folder, and a name from an extension record.
    builder.record(30, 1, false, 0x20, 7);
    builder.size(30, 300);
    builder.name(30, make_ref(20, 1), &"late.txt".into());
    builder.record(20, 1, true, 0, 0);
    builder.name(20, make_ref(ROOT, 5), &"Folder".into());
    builder.record(ROOT, 5, true, 0, 0);
    builder.name(ROOT, make_ref(ROOT, 5), &".".into());
    builder.name(31, make_ref(20, 1), &"never-used.txt".into());
    builder.name(3, make_ref(ROOT, 5), &"$LogFile".into());
    let tree = builder.finish();
    assert_eq!(tree.resolve("folder"), Some(20));
    assert_eq!((size(&tree, 20), size(&tree, ROOT)), (300, 300));
    assert_eq!(find(&tree, "txt", ROOT, true, &[]), [r"Folder\late.txt"]);
    assert_eq!(tree.stats().files, 1);
    // Filters, from the records themselves: late.txt has 300 bytes, from 1601.
    assert_eq!(
        find(&tree, "ext:TXT size:>100 dm:>1y", ROOT, true, &[]),
        [r"Folder\late.txt"]
    );
    assert_eq!(find(&tree, "size:>1kb", ROOT, true, &[]), Vec::<String>::new());
    assert_eq!(find(&tree, "late dm:7d", ROOT, true, &[]), Vec::<String>::new());
    assert_eq!(find(&tree, "folder:", ROOT, true, &[]), ["Folder"]);
}

/// 1.8 million files in 22,200 folders three deep, named from common words.
fn common_words_tree() -> Tree {
    const WORDS: &[&str] = &[
        "report", "invoice", "budget", "photo", "download", "setup", "backup", "notes", "draft", "final", "project",
        "meeting", "summary", "scan", "image", "video", "music", "readme", "config", "data", "cache", "temp", "log",
        "build",
    ];
    let mut seed = 0x9E37_79B9_7F4A_7C15u64;
    let mut next = |n: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        num::usize_from_u64(seed % n)
    };
    let mut builder = Builder::new(1_900_000);
    builder.record(ROOT, 5, true, 0, 0);
    let mut n = 20u32;
    let mut leaves = Vec::new();
    for top in 0..200 {
        let t = n;
        n += 1;
        builder.record(t, 1, true, 0x10, 0);
        builder.name(t, make_ref(ROOT, 5), &format!("{} {top}", WORDS[next(24)]).into());
        for mid in 0..10 {
            let m = n;
            n += 1;
            builder.record(m, 1, true, 0x10, 0);
            builder.name(m, make_ref(t, 1), &format!("{}{mid}", WORDS[next(24)]).into());
            for low in 0..10 {
                let l = n;
                n += 1;
                builder.record(l, 1, true, 0x10, 0);
                builder.name(l, make_ref(m, 1), &format!("{} {low}", WORDS[next(24)]).into());
                leaves.push(l);
            }
        }
    }
    for leaf in leaves {
        for _ in 0..90 {
            let f = n;
            n += 1;
            builder.record(f, 1, false, 0x20, 0);
            let name = format!(
                "{}_{} {}.{}",
                WORDS[next(24)],
                WORDS[next(24)],
                next(10_000),
                ["txt", "pdf", "jpg", "dll"][next(4)]
            );
            builder.name(f, make_ref(leaf, 1), &name.into());
        }
    }
    builder.finish()
}

/// The forty name exclusions of a Quick Search.
fn forty_exclusions() -> Vec<String> {
    [
        "node_modules",
        ".git",
        ".svn",
        ".hg",
        "target",
        "obj",
        "bin",
        ".vs",
        ".idea",
        ".vscode",
        "__pycache__",
        "*.pyc",
        ".cache",
        ".gradle",
        ".m2",
        ".nuget",
        "packages",
        "vendor",
        "dist",
        "out",
        "*.tmp",
        "~$*",
        "*.bak",
        "*.swp",
        "*.log",
        "Thumbs.db",
        "desktop.ini",
        "$RECYCLE.BIN",
        "System Volume Information",
        "Windows",
        "WinSxS",
        "Program Files",
        "ProgramData",
        "AppData",
        "Temp",
        "*.etl",
        "*.dmp",
        "pagefile.sys",
        "hiberfil.sys",
        "*.cab",
    ]
    .map(String::from)
    .into()
}

/// 1.8 million files in 22,200 folders three deep, searched for common words with forty name exclusions, as
/// Quick Search asks: what each match's walk up to the scope, checking every folder on the way, costs. Run
/// with --ignored --nocapture, in release.
#[test]
#[ignore = "a timing measurement, not a check"]
fn common_words_under_many_exclusions_cost_little() {
    let tree = common_words_tree();
    let globs = forty_exclusions();
    let excludes = Excludes::new(&globs);
    for query in ["report", "photo 12", "notes.txt", "zzzz"] {
        let matcher = NameMatcher::from_terms(glint_query::terms(query));
        let search = Search {
            matcher: &matcher,
            filters: &Filters::default(),
            now: 0,
            scope: ROOT,
            hidden: false,
            excludes: &excludes,
        };
        let mut best = f64::MAX;
        let mut found = 0;
        for _ in 0..5 {
            let started = std::time::Instant::now();
            found = tree.search(&search).len();
            best = best.min(started.elapsed().as_secs_f64() * 1000.0);
        }
        println!("{query:>10}: {found} found in {best:.1} ms (best of 5)");
    }
}

/// 2.2 million files in 24,200 folders three deep: what counting what is below a folder costs (a hover
/// asks it), against the search for its files that a hover made before. Run with --ignored --nocapture,
/// in release.
#[test]
#[ignore = "a timing measurement, not a check"]
fn counting_below_a_folder_costs_little() {
    let mut builder = Builder::new(2_300_000);
    builder.record(ROOT, 5, true, 0, 0);
    let mut n = 20u32;
    let mut tops = Vec::new();
    for top in 0..220 {
        let t = n;
        n += 1;
        tops.push(t);
        builder.record(t, 1, true, 0x10, 0);
        builder.name(t, make_ref(ROOT, 5), &format!("top {top}").into());
        for mid in 0..10 {
            let m = n;
            n += 1;
            builder.record(m, 1, true, 0x10, 0);
            builder.name(m, make_ref(t, 1), &format!("mid {mid}").into());
            for file in 0..1000 {
                builder.record(n, 1, false, 0x20, 0);
                builder.name(n, make_ref(m, 1), &format!("file {file}.txt").into());
                n += 1;
            }
        }
    }
    let tree = builder.finish();
    let (names, filters) = glint_query::parse("file:").unwrap();
    let matcher = NameMatcher::from_terms(names);
    let best = |f: &dyn Fn() -> u64| {
        let mut ms = f64::MAX;
        let mut answer = 0;
        for _ in 0..5 {
            let started = std::time::Instant::now();
            answer = f();
            ms = ms.min(started.elapsed().as_secs_f64() * 1000.0);
        }
        (answer, ms)
    };
    for (what, dir) in [("a folder of 10,000 files", tops[7]), ("the drive", ROOT)] {
        let (counted, count_ms) = best(&|| tree.count_below(dir).0);
        let search = Search {
            matcher: &matcher,
            filters: &filters,
            now: 0,
            scope: dir,
            hidden: true,
            excludes: &Excludes::default(),
        };
        let (found, search_ms) = best(&|| tree.search(&search).len() as u64);
        assert_eq!(counted, found);
        println!("{what}: {counted} files counted in {count_ms:.1} ms; the search for them took {search_ms:.1} ms");
    }
}

/// A drive's worth of names (3 million, made of real-looking words), searched as typed and then
/// for close matches: what a search with a typo costs the service. Run with --ignored --nocapture,
/// in release.
#[test]
#[ignore = "a timing measurement, not a check"]
fn close_matches_cost_little_more() {
    const WORDS: &[&str] = &[
        "report", "invoice", "budget", "photo", "download", "setup", "backup", "notes", "draft", "final", "project",
        "meeting", "summary", "scan", "image", "video", "music", "readme", "config", "data", "cache", "temp", "log",
        "build",
    ];
    let mut seed = 0x2545_F491_4F6C_DD1Du64;
    let mut next = |n: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % n
    };
    let count = 3_000_000u32;
    let mut builder = Builder::new(count as usize + 32);
    builder.record(ROOT, 5, true, 0, 0);
    builder.record(20, 1, true, 0, 0);
    builder.name(20, make_ref(ROOT, 5), &"Folder".into());
    for n in 21..count {
        builder.record(n, 1, false, 0x20, 0);
        let name = format!(
            "{}_{} {}.{}",
            WORDS[num::usize_from_u64(next(24))],
            WORDS[num::usize_from_u64(next(24))],
            next(10_000),
            ["txt", "pdf", "jpg", "dll"][num::usize_from_u64(next(4))]
        );
        builder.name(n, make_ref(20, 1), &name.into());
    }
    let tree = builder.finish();
    let time = |matcher: &NameMatcher| {
        let started = std::time::Instant::now();
        let found = tree
            .search(&Search {
                matcher,
                filters: &Filters::default(),
                now: 0,
                scope: ROOT,
                hidden: false,
                excludes: &Excludes::default(),
            })
            .len();
        (found, started.elapsed().as_secs_f64() * 1000.0)
    };
    for query in ["reprot", "invoise", "downlaod", "summray meeting", "zzzzzz"] {
        let terms = glint_query::terms(query);
        let (exact, exact_ms) = time(&NameMatcher::from_terms(terms.clone()));
        let (close, close_ms) = time(&NameMatcher::near(terms).unwrap());
        println!("{query:>16}: as typed {exact} in {exact_ms:.0} ms, close {close} in {close_ms:.0} ms");
    }
}

/// Real names (NAMES: a file of one name a line, such as fd's `--format {/}` over C:\), searched as
/// typed and for close matches, timed (best of 5); and every name's answer checked against the
/// matcher without its character bits. Run with --ignored --nocapture, in release.
#[test]
#[ignore = "a timing measurement that reads the file named by NAMES"]
fn real_names_close_matches() {
    let Ok(file) = std::env::var("NAMES") else { return };
    let text = std::fs::read_to_string(file).unwrap();
    let names: Vec<&str> = text.lines().filter(|l| !l.is_empty() && l.len() < 250).collect();
    let mut builder = Builder::new(names.len() + 32);
    builder.record(ROOT, 5, true, 0, 0);
    builder.record(20, 1, true, 0, 0);
    builder.name(20, make_ref(ROOT, 5), &"Folder".into());
    for (i, name) in names.iter().enumerate() {
        let n = 21 + u32::try_from(i).unwrap();
        builder.record(n, 1, false, 0x20, 0);
        builder.name(n, make_ref(20, 1), &Wtf8Buf::from(*name));
    }
    let tree = builder.finish();
    println!("{} names", names.len());
    let best = |matcher: &NameMatcher| {
        let mut ms = f64::MAX;
        let mut found = 0;
        for _ in 0..5 {
            let started = std::time::Instant::now();
            found = tree
                .search(&Search {
                    matcher,
                    filters: &Filters::default(),
                    now: 0,
                    scope: ROOT,
                    hidden: true,
                    excludes: &Excludes::default(),
                })
                .len();
            ms = ms.min(started.elapsed().as_secs_f64() * 1000.0);
        }
        (found, ms)
    };
    for query in [
        "reprot",
        "downlaod",
        "kernal32",
        "invoise",
        "documnets",
        "screenshto",
        "photgraphs",
        "summray meeting",
        "zzzzzz",
    ] {
        let terms = glint_query::terms(query);
        let (exact, exact_ms) = best(&NameMatcher::from_terms(terms.clone()));
        let near = NameMatcher::near(terms).unwrap();
        let (close, close_ms) = best(&near);
        // The same answer for every name, with and without the bits.
        let (mut kept, mut differ, mut past) = (0usize, 0usize, 0usize);
        for name in &names {
            let folded = glint_query::fold(name);
            let folded = (!name.is_ascii()).then_some(folded.as_bytes());
            let (with, without) = (
                near.distance(name.as_bytes(), folded),
                near.distance_unfiltered(name.as_bytes(), folded),
            );
            kept += usize::from(with.is_some());
            differ += usize::from(with != without);
            past += usize::from(near.passes_checks(name.as_bytes(), folded));
        }
        println!(
            "{query:>16}: as typed {exact} in {exact_ms:.1} ms, close {close} in {close_ms:.1} ms ({kept} kept, {differ} differ, {past} past the checks)"
        );
        assert_eq!(differ, 0);
    }
}

/// A set environment variable that isn't empty.
#[cfg(windows)]
fn env_var(key: &str) -> Option<String> {
    std::env::var(key).ok().filter(|v| !v.is_empty())
}

/// Applies the `QOS` and `MASK` conditions of `plain_search_conditions` to this process.
#[cfg(windows)]
fn apply_process_conditions() {
    if let Some(qos) = env_var("QOS") {
        crate::win::set_process_eco(qos == "eco").unwrap();
    }
    if let Some(mask) = env_var("MASK") {
        crate::win::set_process_affinity(usize::from_str_radix(mask.trim_start_matches("0x"), 16).unwrap()).unwrap();
    }
}

/// Appends a report to the file `path`.
#[cfg(windows)]
fn append_report(path: &str, report: &str) {
    use std::io::Write as _;
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .unwrap()
        .write_all(report.as_bytes())
        .unwrap();
}

/// Real names (NAMES, as for `real_names_close_matches`) searched as typed under the conditions the
/// service may run in: QOS=high|eco tags the process (`SetProcessInformation`'s power throttling),
/// `THREAD_QOS=high` tags the pool's threads as the service does (`win::high_qos`), MASK=<hex> keeps
/// the process to some processors, THREADS sizes the pool, `GAP_MS` idles before each search, OUT
/// appends the numbers to a file (for a run with no console, such as one started as a service).
/// Prints each query's times and the processor time a search took. Run with --ignored --nocapture,
/// in release.
#[test]
#[ignore = "a timing measurement, not a check"]
#[cfg(windows)]
fn plain_search_conditions() {
    use std::fmt::Write as _;
    let Ok(file) = std::env::var("NAMES") else { return };
    apply_process_conditions();
    let text = std::fs::read_to_string(file).unwrap();
    let names: Vec<&str> = text.lines().filter(|l| !l.is_empty() && l.len() < 250).collect();
    let mut builder = Builder::new(names.len() + 32);
    builder.record(ROOT, 5, true, 0, 0);
    builder.record(20, 1, true, 0, 0);
    builder.name(20, make_ref(ROOT, 5), &"Folder".into());
    for (i, name) in names.iter().enumerate() {
        let n = 21 + u32::try_from(i).unwrap();
        builder.record(n, 1, false, 0x20, 0);
        builder.name(n, make_ref(20, 1), &Wtf8Buf::from(*name));
    }
    let tree = builder.finish();
    let mut pool =
        rayon::ThreadPoolBuilder::new().num_threads(env_var("THREADS").and_then(|t| t.parse().ok()).unwrap_or(0));
    if env_var("THREAD_QOS").is_some() {
        pool = pool.start_handler(|_| crate::win::high_qos());
    }
    let pool = pool.build().unwrap();
    let runs: usize = env_var("RUNS").and_then(|r| r.parse().ok()).unwrap_or(30);
    let gap = std::time::Duration::from_millis(env_var("GAP_MS").and_then(|g| g.parse().ok()).unwrap_or(0));
    let cpu_ms = || crate::num::nearest_f64(crate::win::process_cpu_time().unwrap()) / 10_000.0;
    let mut report = format!(
        "{} names; QOS={} THREAD_QOS={} MASK={} THREADS={} GAP_MS={} RUNS={runs}\n",
        names.len(),
        env_var("QOS").unwrap_or_else(|| "-".into()),
        env_var("THREAD_QOS").unwrap_or_else(|| "-".into()),
        env_var("MASK").unwrap_or_else(|| "-".into()),
        pool.current_num_threads(),
        gap.as_millis()
    );
    for (query, near) in [
        ("reprot", false),
        ("downlaod", false),
        ("kernal32", false),
        ("kernal32", true),
    ] {
        let terms = glint_query::terms(query);
        let matcher = if near {
            NameMatcher::near(terms).unwrap()
        } else {
            NameMatcher::from_terms(terms)
        };
        let mut times = Vec::with_capacity(runs);
        let mut found = 0;
        let before = cpu_ms();
        for _ in 0..runs {
            std::thread::sleep(gap);
            let started = std::time::Instant::now();
            found = pool.install(|| {
                tree.search(&Search {
                    matcher: &matcher,
                    filters: &Filters::default(),
                    now: 0,
                    scope: ROOT,
                    hidden: true,
                    excludes: &Excludes::default(),
                })
                .len()
            });
            times.push(started.elapsed().as_secs_f64() * 1000.0);
        }
        let cpu = (cpu_ms() - before) / crate::num::nearest_f64(runs);
        times.sort_by(f64::total_cmp);
        let pass = if near { "close" } else { "plain" };
        writeln!(
            report,
            "{query:>10} {pass}: {found} found, min {:.2} median {:.2} p90 {:.2} ms, {cpu:.1} ms of processor a search",
            times[0],
            times[runs / 2],
            times[runs * 9 / 10]
        )
        .unwrap();
    }
    print!("{report}");
    if let Some(out) = env_var("OUT") {
        append_report(&out, &report);
    }
}

#[test]
fn folder_lists_follow_every_change() {
    let mut seed = 0x9E37_79B9_7F4A_7C15u64;
    let mut next = |n: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % n
    };
    let mut kids = Kids::from_pairs(vec![(7, 3), (5, 1), (7, 2), (5, 4)]);
    let mut model: HashMap<u32, Vec<u32>> = HashMap::from([(5, vec![1, 4]), (7, vec![2, 3])]);
    for round in 0..200_000u32 {
        let dir = u32::try_from(next(300)).unwrap();
        if next(3) == 0 {
            if let Some(list) = model.get_mut(&dir) {
                let link = list.remove(num::usize_from_u64(next(list.len() as u64)));
                kids.remove(dir, link);
                if list.is_empty() {
                    model.remove(&dir);
                }
            }
        } else {
            kids.add(dir, round + 10);
            model.entry(dir).or_default().push(round + 10);
        }
        if round % 997 == 0 {
            for (dir, list) in &model {
                assert_eq!(kids.of(*dir), list.as_slice());
            }
        }
    }
    for dir in 0..300 {
        assert_eq!(kids.of(dir), model.get(&dir).map_or(&[][..], Vec::as_slice));
    }
    assert_eq!(kids.at.len(), model.len());
    assert!(kids.garbage < 1 << 16 || kids.garbage < kids.lists.len() / 2);
    // A folder's list of one, then none.
    kids.add(1000, 1);
    assert_eq!(kids.of(1000), [1]);
    kids.remove(1000, 1);
    assert!(kids.of(1000).is_empty() && !kids.at.contains_key(&1000));
}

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

/// Random churn: incremental totals, names and paths must stay what a rebuild would give.
#[test]
fn random_changes_keep_totals_exact() {
    let mut seed = 0x2545_F491_4F6C_DD1Du64;
    let mut next = |n: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % n
    };
    let mut tree = sample();
    let dirs = [ROOT, 20, 21, 23, 25, 30];
    for round in 0..2000 {
        let n = 100 + u32::try_from(next(60)).unwrap();
        match next(4) {
            0 => tree.remove_record(n),
            1 if n.is_multiple_of(7) => {
                // Folders only move under the fixed ones, so no cycles.
                let parent = dirs[num::usize_from_u64(next(dirs.len() as u64))];
                if !tree.rec(n).is_some_and(|r| r.used() && !r.dir()) {
                    tree.set_record(n, &dir(1, &[(parent, &format!("d{n}"))]));
                }
            }
            _ => {
                if tree.rec(n).is_some_and(Rec::dir) {
                    continue;
                }
                let links = 1 + num::usize_from_u64(next(2));
                let names: Vec<(u32, String)> = (0..links)
                    .map(|i| (dirs[num::usize_from_u64(next(dirs.len() as u64))], format!("f{n}-{i}")))
                    .collect();
                let names: Vec<(u32, &str)> = names.iter().map(|(p, s)| (*p, s.as_str())).collect();
                tree.set_record(n, &file(next(10_000), &names));
            }
        }
        if round % 100 == 0 {
            assert_totals(&mut tree);
        }
    }
    assert_totals(&mut tree);
    let before = find(&tree, "*", ROOT, true, &[]);
    let arena = tree.names.len();
    tree.compact();
    assert!(tree.names.len() < arena);
    assert_eq!(find(&tree, "*", ROOT, true, &[]), before);
}

/// What `search_marks` finds for `query`'s names and filters and these `words`: each path with how it was found.
fn found_by_marks(
    tree: &Tree,
    query: &str,
    words: &[&str],
    scope: u32,
    hidden: bool,
    excl: &[&str],
) -> Vec<(String, u8)> {
    let (names, filters) = glint_query::parse(query).unwrap();
    let matcher = NameMatcher::from_terms(names);
    let excludes = Excludes::new(&excl.iter().map(ToString::to_string).collect::<Vec<_>>());
    let words: Vec<String> = words.iter().map(|w| fold(w)).collect();
    let search = Search {
        matcher: &matcher,
        filters: &filters,
        now: 134_116_992_000_000_000,
        scope,
        hidden,
        excludes: &excludes,
    };
    let mut cache = HashMap::new();
    tree.search_marks(&search, &words, &|| false)
        .into_iter()
        .map(|(id, by)| (text(tree.path(id, &mut cache)), by))
        .collect()
}

#[test]
fn a_word_in_a_comment_or_a_tag_or_the_label_finds_the_file_and_says_how() {
    let mut tree = sample();
    tree.set_marks(22, marks_of("", "", "LACP rate fast"));
    tree.set_marks(24, marks_of("", "Net\nWork", "slow"));
    tree.set_marks(31, marks_of("Netplan", "", ""));
    tree.set_marks(26, marks_of("", "شبكة المنزل", "ملاحظة عن الشبكة"));
    let find = |words: &[&str]| found_by_marks(&tree, "zzq", words, ROOT, true, &[]);
    let one = |path: &str, by| vec![(path.to_string(), by)];
    assert_eq!(find(&["lacp"]), one(r"Users\me\a.txt", HIT_BY_COMMENT));
    assert_eq!(find(&["ACP", "FAST"]), one(r"Users\me\a.txt", HIT_BY_COMMENT));
    assert_eq!(find(&["work"]), one(r"Users\me\docs\b.pdf", HIT_BY_TAG));
    assert_eq!(find(&["plan"]), one(r"Data\big.bin", HIT_BY_TAG));
    assert_eq!(
        find(&["net", "slow"]),
        one(r"Users\me\docs\b.pdf", HIT_BY_COMMENT | HIT_BY_TAG)
    );
    assert_eq!(find(&["lacp", "work"]), vec![]);
    assert_eq!(find(&["nothing"]), vec![]);
    assert_eq!(
        find(&["شبكة"]),
        one(r"Users\me\docs\.hidden\c.pdf", HIT_BY_COMMENT | HIT_BY_TAG)
    );
    assert_eq!(find(&["منزل"]), one(r"Users\me\docs\.hidden\c.pdf", HIT_BY_TAG));
}

#[test]
fn a_name_that_holds_the_word_is_left_out_and_no_words_find_nothing() {
    let mut tree = sample();
    tree.set_marks(22, marks_of("", "", "a note"));
    tree.set_marks(24, marks_of("", "", "a note"));
    let by_a = found_by_marks(&tree, "a", &["a"], ROOT, true, &[]);
    assert_eq!(
        by_a,
        vec![(r"Users\me\docs\b.pdf".to_string(), HIT_BY_COMMENT)],
        "a.txt is the name search's"
    );
    let both = found_by_marks(&tree, "pdf", &["note"], ROOT, true, &[]);
    assert_eq!(
        both,
        vec![(r"Users\me\a.txt".to_string(), HIT_BY_COMMENT)],
        "b.pdf is the name search's"
    );
    assert_eq!(found_by_marks(&tree, "a", &[], ROOT, true, &[]), vec![]);
}

#[test]
fn marks_found_obey_scope_hidden_excludes_filters_removal_and_every_name() {
    fn paths(tree: &Tree, query: &str, scope: u32, hidden: bool, excl: &[&str]) -> Vec<String> {
        found_by_marks(tree, query, &["kw"], scope, hidden, excl)
            .into_iter()
            .map(|(p, _)| p)
            .collect()
    }
    let mut tree = sample();
    tree.set_marks(22, marks_of("Red", "", "kw"));
    tree.set_marks(24, marks_of("Blue", "", "kw"));
    tree.set_marks(26, marks_of("Red", "", "kw"));
    assert_eq!(paths(&tree, "zzq", ROOT, true, &[]).len(), 3);
    assert_eq!(
        paths(&tree, "zzq", 23, true, &[]),
        [r"Users\me\docs\b.pdf", r"Users\me\docs\.hidden\c.pdf"]
    );
    assert_eq!(
        paths(&tree, "zzq", ROOT, false, &[]),
        [r"Users\me\a.txt", r"Users\me\docs\b.pdf"]
    );
    assert_eq!(paths(&tree, "zzq", ROOT, true, &["docs"]), [r"Users\me\a.txt"]);
    assert_eq!(
        paths(&tree, "zzq ext:pdf", ROOT, true, &[]),
        [r"Users\me\docs\b.pdf", r"Users\me\docs\.hidden\c.pdf"]
    );
    assert_eq!(
        paths(&tree, "zzq label:red", ROOT, true, &[]),
        [r"Users\me\a.txt", r"Users\me\docs\.hidden\c.pdf"]
    );
    tree.remove_record(22);
    assert_eq!(paths(&tree, "zzq", ROOT, true, &[]).len(), 2);
    // Two names (hard links): found by each in scope.
    let twice = RecordState {
        comment: Some("kw".into()),
        ..file(1, &[(21, "x1.txt"), (23, "x2.txt")])
    };
    tree.set_record(50, &twice);
    assert_eq!(paths(&tree, "zzq", ROOT, true, &[]).len(), 4);
    assert_eq!(
        paths(&tree, "x1", ROOT, true, &[]).len(),
        3,
        "x1.txt is the name search's"
    );
    assert_eq!(paths(&tree, "zzq", 23, true, &[]).len(), 3);
    assert_eq!(
        paths(&tree, "zzq", 21, true, &[]).len(),
        4,
        "21 is me: both names are below it"
    );
}
