//! Tests of the tree module.

use super::arena::Kids;
use super::builder::{Builder, parents_first};
use super::marks_of;
use super::{
    ATTRS, Counting, FIRST_USER_RECORD, LINK_USED, MAX_SIZE, Marked, NONE, REC_DIR, REC_USED, ROOT, Rec, RecordState,
    Search, Tree, UsageItem, make_ref,
};
use crate::num;
use crate::proto::{HIT_BY_COMMENT, HIT_BY_TAG};
use crate::query::{Excludes, NameMatcher};
use crate::wtf8::Wtf8Buf;
use glint_query::{Filters, fold};
use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};

mod costs;
mod disk;
mod marks;
mod memory;
mod usage;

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
            scopes: &[ROOT],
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
    let glint_query::Query { names, filters } = glint_query::parse(query).unwrap();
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
            scopes: &[scope],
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
        scopes: &[ROOT],
        hidden: false,
        excludes: &Excludes::default(),
    };
    let mut cache = HashMap::new();
    let mut best = |max: usize| {
        let (ranked, found) = tree.search_ranked(&search, b"report", max, &|| false);
        assert_eq!(found, 6, "every match is counted, whatever is kept");
        ranked
            .into_iter()
            .map(|r| text(tree.path(r.id, &mut cache)))
            .collect::<Vec<_>>()
    };
    // As typed (the shorter path first), starting with it, a word starting with it, then inside a
    // word; Windows' own copy, though named as typed, behind every other one named as typed.
    assert_eq!(
        best(10),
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
    assert_eq!(best(2), [r"Users\me\Report.docx", r"Users\me\docs\Report.pdf"]);
    // No one waits for the answer any more: the scan gives up.
    assert_eq!(tree.search_until(&search, usize::MAX, &|| true), Vec::<u32>::new());
    assert_eq!(tree.search_ranked(&search, b"report", 10, &|| true), (Vec::new(), 0));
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
            scopes: &[ROOT],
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

/// A tree of files with these names, a hundred to a folder: more of them than one task of a search looks at.
fn many_files(names: impl Iterator<Item = String>) -> Tree {
    let mut builder = Builder::new(50_000);
    let (mut n, mut folder) = (FIRST_USER_RECORD, ROOT);
    for (i, name) in names.enumerate() {
        if i % 100 == 0 {
            folder = n;
            builder.record(folder, 1, true, 0, 1);
            builder.name(folder, parent_ref(ROOT), &format!("d{}", i / 100).into());
            n += 1;
        }
        builder.record(n, 1, false, 0x20, 2);
        builder.name(n, parent_ref(folder), &name.into());
        n += 1;
    }
    builder.finish()
}

/// What `run` returns on a pool of one thread, where a search's tasks run one after another.
fn on_one_thread<T: Send>(run: impl FnOnce() -> T + Send) -> T {
    let pool = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
    pool.install(run)
}

#[test]
fn a_search_that_needs_only_so_many_ends_early_with_the_first_ones() {
    let tree = many_files((0..40_000).map(|n| format!("report {n}.txt")));
    let matcher = NameMatcher::new("report").unwrap();
    let search = Search {
        matcher: &matcher,
        filters: &Filters::default(),
        now: 0,
        scopes: &[ROOT],
        hidden: false,
        excludes: &Excludes::default(),
    };
    let all = tree.search(&search);
    assert_eq!((all.len(), all.is_sorted()), (40_000, true));
    for enough in [0, 10, 20_000, 39_999, 40_000] {
        let found = tree.search_until(&search, enough, &|| false);
        assert!(found.len() > enough.min(39_999), "{enough}: {} found", found.len());
        assert_eq!(found, all[..found.len()], "{enough}: the same ones, in the same order");
    }
    let found = on_one_thread(|| tree.search_until(&search, 10, &|| false));
    assert!(
        found.len() < all.len(),
        "the names after the first task's were not looked at"
    );
}

#[test]
fn a_search_gives_up_inside_a_chunk_not_only_between_them() {
    let tree = many_files((0..600).map(|n| format!("file {n}.txt")));
    let matcher = NameMatcher::new("file").unwrap();
    let search = Search {
        matcher: &matcher,
        filters: &Filters::default(),
        now: 0,
        scopes: &[ROOT],
        hidden: false,
        excludes: &Excludes::default(),
    };
    let asked = AtomicUsize::new(0);
    let found = on_one_thread(|| {
        tree.search_until(&search, usize::MAX, &|| {
            asked.fetch_add(1, Ordering::Relaxed);
            false
        })
    });
    assert_eq!(found.len(), 600);
    assert!(
        asked.load(Ordering::Relaxed) > 1,
        "gone is asked again inside one chunk of names"
    );
}

#[test]
fn the_closest_match_comes_first_however_late_the_scan_comes_to_it() {
    let names = (0..20_000).map(|n| format!("Phtograhps {n}.zip"));
    let tree = many_files(names.chain(["Photographs.zip".into()]));
    let matcher = NameMatcher::near(vec!["photgraphs".into()]).unwrap();
    let search = Search {
        matcher: &matcher,
        filters: &Filters::default(),
        now: 0,
        scopes: &[ROOT],
        hidden: false,
        excludes: &Excludes::default(),
    };
    let found = on_one_thread(|| tree.search_until(&search, 1, &|| false));
    assert_eq!((found.len(), tree.name(found[0]).as_ref()), (20_001, "Photographs.zip"));
}

#[test]
fn a_ranked_search_keeps_the_best_of_what_every_task_found() {
    let tree = many_files((0..40_000).map(|n| match n % 5 {
        0 => "report.txt".into(),
        1 => format!("report {}.txt", n % 90),
        2 => format!("old report {}.txt", n % 900),
        3 => format!("misreported {n}.txt"),
        _ => format!("other {n}.txt"),
    }));
    let matcher = NameMatcher::new("report").unwrap();
    let search = Search {
        matcher: &matcher,
        filters: &Filters::default(),
        now: 0,
        scopes: &[ROOT],
        hidden: false,
        excludes: &Excludes::default(),
    };
    let best = |max: usize| tree.search_ranked(&search, b"report", max, &|| false);
    let (all, found) = best(usize::MAX);
    assert_eq!(found, 32_000);
    let mut ids: Vec<u32> = all.iter().map(|rank| rank.id).collect();
    ids.sort_unstable();
    assert_eq!(ids, tree.search(&search), "every match once");
    for max in [0, 1, 3_000, 31_999, 32_000] {
        assert_eq!(best(max), (all[..max.min(all.len())].to_vec(), found), "the best {max}");
    }
}

#[test]
fn says_whether_a_file_is_there_unless_a_link_may_lead_to_it() {
    let mut tree = sample();
    let mut link = dir(1, &[(21, "link")]);
    link.attrs = super::FILE_ATTRIBUTE_REPARSE_POINT;
    tree.set_record(60, &link);
    for (path, there) in [
        ("users/ME/A.txt", Some(true)),
        ("Users/me/b.txt", Some(false)),
        ("Users/nobody/a.txt", Some(false)),
        ("Users/me/docs", Some(false)),
        ("", Some(false)),
        ("Users/me/link/a.txt", None),
        ("Users/me/link/deep/a.txt", None),
    ] {
        assert_eq!(tree.has_file(path.as_bytes()), there, "{path}");
    }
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

#[test]
fn a_size_filter_finds_a_folder_by_its_total() {
    let tree = sample();
    assert_eq!(
        find(&tree, "folder: size:>=100kb", ROOT, true, &[]),
        ["Data", "Users", r"Users\me", r"Users\me\docs", r"Users\me\docs\.hidden"]
    );
    assert_eq!(
        find(&tree, "folder: size:<100kb", ROOT, true, &[]),
        Vec::<String>::new()
    );
}

#[test]
fn a_time_at_either_end_of_a_filetime_is_searched_as_very_old_or_very_new() {
    let mut builder = Builder::new(32);
    builder.record(ROOT, 5, true, 0, 0);
    builder.record(20, 1, true, 0, 0);
    builder.name(20, make_ref(ROOT, 5), &"Folder".into());
    // Last write times a damaged record or a tool that stamps one can leave in the MFT.
    builder.record(30, 1, false, 0x20, i64::MIN);
    builder.name(30, make_ref(20, 1), &"ancient.txt".into());
    builder.record(31, 1, false, 0x20, i64::MAX);
    builder.name(31, make_ref(20, 1), &"future.txt".into());
    let tree = builder.finish();
    assert_eq!(find(&tree, "txt dm:7d", ROOT, true, &[]), [r"Folder\future.txt"]);
    assert_eq!(find(&tree, "txt dm:>1y", ROOT, true, &[]), [r"Folder\ancient.txt"]);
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

#[test]
fn a_search_finds_an_i_with_or_without_its_dot_but_a_path_names_one_folder() {
    let mut tree = sample();
    tree.set_record(50, &dir(1, &[(21, "İstanbul")]));
    tree.set_record(51, &file(1, &[(50, "IŞIK.txt")]));
    assert_eq!(find(&tree, "istanbul", ROOT, false, &[]), [r"Users\me\İstanbul"]);
    assert_eq!(find(&tree, "ışık", ROOT, false, &[]), [r"Users\me\İstanbul\IŞIK.txt"]);
    assert_eq!(
        find(&tree, r"istanbul\ışık", ROOT, false, &[]),
        [r"Users\me\İstanbul\IŞIK.txt"]
    );
    // To Windows İ, ı and i are three letters, so these are three folders.
    assert_eq!(tree.resolve(r"users\me\İSTANBUL"), Some(50));
    assert_eq!(tree.resolve(r"users\me\istanbul"), None);
    tree.set_record(52, &dir(1, &[(21, "ıstanbul")]));
    tree.set_record(53, &dir(1, &[(21, "istanbul")]));
    assert_eq!(tree.resolve(r"users\me\İSTANBUL"), Some(50));
    assert_eq!(tree.resolve(r"users\me\ıSTANBUL"), Some(52));
    assert_eq!(tree.resolve(r"users\me\ISTANBUL"), Some(53));
    // An exclusion names one of them, too.
    tree.set_record(54, &file(1, &[(52, "x.log")]));
    tree.set_record(55, &file(1, &[(53, "y.log")]));
    assert_eq!(
        find(&tree, "*.log", ROOT, false, &["istanbul"]),
        [r"Users\me\ıstanbul\x.log"]
    );
}
