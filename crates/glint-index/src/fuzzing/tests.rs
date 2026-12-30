use super::*;
use crate::record::tests::RecordBuilder;
use crate::tree::FIRST_USER_RECORD;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// A target's name, the entry it runs and the inputs it starts from.
type Target = (&'static str, fn(&[u8]), Vec<Vec<u8>>);

const IN_USE: u16 = 1;
const DIRECTORY: u16 = 2;
const WIN32: u8 = 1;
const ROOT_REF: u64 = 0x5 | (5 << 48);

/// A reference to [`mft_scan`]'s `i`th record, sequence 1.
fn scanned(i: usize) -> u64 {
    make_ref(scan_number(i), 1)
}

fn records() -> Vec<Vec<u8>> {
    let runs = [0x21, 0x10, 0x00, 0x01, 0x11, 0x20, 0x80, 0x01, 0x05, 0x00];
    vec![
        RecordBuilder::new(1024, 7, IN_USE, 0)
            .std_info(133_000_000_000_000_000, 0x20)
            .file_name(ROOT_REF, WIN32, "Long file name.txt")
            .file_name(ROOT_REF, 2, "LONGFI~1.TXT")
            .file_name(scanned(1), 0, "a much longer hard link name.txt")
            .data(b"hello")
            .build(),
        RecordBuilder::new(1024, 1, IN_USE | DIRECTORY, 0)
            .std_info(1, 0x10)
            .file_name(ROOT_REF, 3, "Üsers")
            .build(),
        RecordBuilder::new(1024, 1, IN_USE, 0)
            .std_info(1, 0x20)
            .file_name(scanned(1), WIN32, "big.iso")
            .data_runs("Zone.Identifier", 0, 99, &runs)
            .data_runs("", 0, 4_700_000_000, &runs)
            .build(),
        RecordBuilder::new(1024, 1, IN_USE, 0)
            .file_name(scanned(1), WIN32, "marked.txt")
            .data(b"x")
            .stream("glint.label", b"Important\n")
            .stream("glint.tags", b"work\nhome\n")
            .stream("Glint.Comment", "Hi\r\nthére\r\n".as_bytes())
            .build(),
        RecordBuilder::new(1024, 1, IN_USE, 0)
            .std_info(1, 0)
            .file_name(scanned(1), WIN32, "listed.bin")
            .far_stream("glint.comment", 9000)
            .attribute_list(&[(0x10, 50), (0x30, 0x3d | (1 << 48)), (0x80, 62), (0x30, 50)])
            .build(),
        // An extension record: a name and a later extent of record 2's.
        RecordBuilder::new(1024, 3, IN_USE, scanned(2))
            .file_name(ROOT_REF, WIN32, "second name.iso")
            .data_runs("", 16, 0, &runs)
            .build(),
        RecordBuilder::new(1024, 9, 0, 0)
            .file_name(ROOT_REF, WIN32, "deleted.txt")
            .build(),
        RecordBuilder::new(4096, 2, IN_USE | DIRECTORY, 0)
            .file_name(ROOT_REF, WIN32, "a folder in a 4 KB record")
            .build(),
    ]
}

fn scans() -> Vec<Vec<u8>> {
    let root = RecordBuilder::new(1024, 5, IN_USE | DIRECTORY, 0)
        .file_name(ROOT_REF, 3, ".")
        .build();
    let all: Vec<Vec<u8>> = records().into_iter().filter(|r| r.len() == SCAN_RECORD).collect();
    let whole = [vec![root.clone()], all.clone()].concat().concat();
    // Two folders, each in the other, and a file in one of them.
    let knot = [
        root,
        RecordBuilder::new(1024, 1, IN_USE | DIRECTORY, 0)
            .file_name(scanned(2), WIN32, "a")
            .build(),
        RecordBuilder::new(1024, 1, IN_USE | DIRECTORY, 0)
            .file_name(scanned(1), WIN32, "b")
            .build(),
        RecordBuilder::new(1024, 1, IN_USE, 0)
            .file_name(scanned(1), WIN32, "in a knot.txt")
            .data(b"12345")
            .build(),
    ]
    .concat();
    vec![whole, knot, all[..2].concat()]
}

fn parts() -> Vec<Vec<u8>> {
    let mut name = vec![0u8; 0x42];
    name[0..8].copy_from_slice(&ROOT_REF.to_le_bytes());
    name[0x40] = 5;
    name[0x41] = WIN32;
    name.extend("né.txt".encode_utf16().take(5).flat_map(u16::to_le_bytes));
    let mut list = Vec::new();
    for (kind, reference) in [(0x30u32, 0x3du64 | (1 << 48)), (0x80, 62), (0x10, 50)] {
        let mut entry = [0u8; 0x20];
        entry[0..4].copy_from_slice(&kind.to_le_bytes());
        entry[4..6].copy_from_slice(&0x20u16.to_le_bytes());
        entry[0x10..0x18].copy_from_slice(&reference.to_le_bytes());
        list.extend(entry);
    }
    vec![
        vec![
            0x21, 0x10, 0x00, 0x01, 0x11, 0x20, 0x80, 0x01, 0x05, 0x11, 0x01, 0x10, 0x00,
        ],
        vec![0x48, 0xFF, 0xFF, 0xFF, 0x7F, 1, 2, 3, 4, 5, 6, 7, 8, 0x00],
        name,
        list,
        b"  Important \r\nsecond\n".to_vec(),
        "work\nhome\n\né\n".as_bytes().to_vec(),
        "é".repeat(300).into_bytes(),
    ]
}

fn journal_pages() -> Vec<Vec<u8>> {
    use crate::usn::tests::record;
    let file = |n: u32| make_ref(n, 1);
    let mut page = 9000i64.to_le_bytes().to_vec();
    for r in [
        record(100, file(200), file(21), usn::REASON_FILE_CREATE, "new folder"),
        record(
            110,
            file(201),
            file(200),
            usn::REASON_FILE_CREATE | usn::REASON_CLOSE,
            "notes.txt",
        ),
        record(120, file(201), file(200), usn::REASON_RENAME_OLD_NAME, "notes.txt"),
        record(
            130,
            file(201),
            file(21),
            usn::REASON_RENAME_NEW_NAME | usn::REASON_CLOSE,
            "moved.txt",
        ),
        record(140, file(201), file(21), usn::REASON_RENAME_OLD_NAME, "moved.txt"),
        record(
            150,
            file(201),
            file(31),
            usn::REASON_RENAME_NEW_NAME | usn::REASON_CLOSE,
            "$RAB12.txt",
        ),
        record(
            160,
            file(201),
            file(31),
            usn::REASON_FILE_DELETE | usn::REASON_CLOSE,
            "$RAB12.txt",
        ),
        record(
            170,
            file(200),
            file(21),
            usn::REASON_FILE_DELETE | usn::REASON_CLOSE,
            "new folder",
        ),
    ] {
        page.extend(r);
    }
    let mut short = 1i64.to_le_bytes().to_vec();
    short.extend(record(
        1,
        file(40),
        ROOT_REF,
        usn::REASON_FILE_DELETE | usn::REASON_CLOSE,
        "été.txt",
    ));
    short.extend([0u8; 4]);
    vec![page, short]
}

#[cfg(windows)]
fn refs_pages() -> Vec<Vec<u8>> {
    use crate::refs::tests::v3;
    let (root, folder, file) = (1u128, 0x1234_5678_9ABC_DEF0_1111_2222_3333_4444u128, 2u128 << 100);
    let mut page = 777i64.to_le_bytes().to_vec();
    page.extend(v3(10, folder, root, usn::REASON_FILE_CREATE, "src"));
    page.extend(v3(
        11,
        file,
        folder,
        usn::REASON_FILE_CREATE | usn::REASON_CLOSE,
        "main.rs",
    ));
    page.extend(v3(12, file, folder, usn::REASON_RENAME_OLD_NAME, "main.rs"));
    page.extend(v3(13, file, folder, usn::REASON_RENAME_NEW_NAME, "lib.rs"));
    page.extend(v3(
        14,
        file,
        folder,
        usn::REASON_FILE_DELETE | usn::REASON_CLOSE,
        "lib.rs",
    ));
    // An NTFS record among them is moved as it is.
    let mut mixed = 5i64.to_le_bytes().to_vec();
    mixed.extend(usn::tests::record(
        1,
        0x28 | (1 << 48),
        ROOT_REF,
        usn::REASON_FILE_CREATE,
        "v2.txt",
    ));
    mixed.extend(v3(2, file, root, usn::REASON_FILE_CREATE, "v3.txt"));
    vec![page, mixed]
}

#[cfg(windows)]
fn ids_files() -> Vec<Vec<u8>> {
    use crate::refs::tests::ids_file;
    vec![
        ids_file(1, &[]),
        ids_file(
            1,
            &[(7, 1, false), (8 << 64, 3, false), (0, 2, true), (u128::MAX, 1, false)],
        ),
    ]
}

/// One `FILE_ID_EXTD_DIR_INFO` entry, `next` bytes before the one after it (0 for the last).
#[cfg(windows)]
fn dir_entry(name: &str, attrs: u32, size: i64, id: u128, last: bool) -> Vec<u8> {
    let units: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let len = (88 + units.len()).div_ceil(8) * 8;
    let mut e = vec![0u8; len];
    e[0..4].copy_from_slice(&(if last { 0 } else { u32::try_from(len).unwrap() }).to_le_bytes());
    e[24..32].copy_from_slice(&133_000_000_000_000_000i64.to_le_bytes());
    e[40..48].copy_from_slice(&size.to_le_bytes());
    e[56..60].copy_from_slice(&attrs.to_le_bytes());
    e[60..64].copy_from_slice(&(u32::try_from(units.len()).unwrap()).to_le_bytes());
    e[72..88].copy_from_slice(&id.to_le_bytes());
    e[88..88 + units.len()].copy_from_slice(&units);
    e
}

#[cfg(windows)]
fn listings() -> Vec<Vec<u8>> {
    vec![
        [
            dir_entry(".", 0x10, 0, 1, false),
            dir_entry("..", 0x10, 0, 1, false),
            dir_entry("src", 0x10, 0, 2, false),
            dir_entry("a link", 0x410, 0, 3, false),
            dir_entry("Cargo.toml", 0x20, 1234, 4, true),
        ]
        .concat(),
        dir_entry("été.txt", 0x20, -1, 5, true),
    ]
}

fn snapshots() -> Vec<Vec<u8>> {
    // A folder of its own each time: tests run side by side.
    static CALLS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let call = CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("glint-fuzz-seeds-{}-{call}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("C.idx");
    let mut tree = small_tree();
    let file = |parent: u32, name: &str, size: u64| RecordState {
        seq: 1,
        size,
        modified: 9,
        attrs: 0x20,
        names: vec![(make_ref(parent, 1), name.into())],
        ..Default::default()
    };
    tree.set_record(40, &file(21, "a.txt", 42));
    tree.growth.mark(1, 42);
    tree.set_record(40, &file(21, "a.txt", 50));
    tree.set_record(41, &file(21, "été.txt", 8));
    tree.set_record(
        42,
        &RecordState {
            seq: 1,
            size: 5,
            names: vec![(ROOT_REF, "one.lnk".into()), (ROOT_REF, "two.lnk".into())],
            ..Default::default()
        },
    );
    tree.set_record(43, &file(21, "gone.txt", 8));
    tree.remove_record(43);
    // A name that isn't valid Unicode, kept with its unpaired surrogate.
    tree.set_record(
        44,
        &RecordState {
            seq: 1,
            size: 1,
            names: vec![(make_ref(21, 1), wtf8::Wtf8Buf::from_wide(&[u16::from(b'x'), 0xD800]))],
            ..Default::default()
        },
    );
    let meta = snapshot::Meta {
        volume_serial: 0xABCD,
        journal_id: 7,
        next_usn: 123_456,
        saved_at: 1,
        lossy_names: false,
    };
    snapshot::save(&path, &tree, &meta).unwrap();
    let full = std::fs::read(&path).unwrap();
    snapshot::save(&path, &Tree::default(), &meta).unwrap();
    let empty = std::fs::read(&path).unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    // The format before names were shared is still read.
    let mut unshared = full.clone();
    unshared[8..12].copy_from_slice(&4u32.to_le_bytes());
    vec![full, empty, with_checksum(&unshared).unwrap()]
}

fn histories() -> Vec<Vec<u8>> {
    let tree = small_tree();
    let mut history = History::default();
    for page in journal_pages() {
        let (_, records) = usn::parse_page(&page).unwrap();
        let mut paths = Paths::new(&tree, 'C');
        paths.learn(&records);
        history.feed(&records, &mut paths);
    }
    assert!(!history.is_empty(), "the seed has events in it");
    let with = Pair {
        next_usn: 4096,
        saved_at: 1_700_000_000_000,
    };
    let saved = history::encode(&history, with);
    // The form before had no snapshot after the journal's next USN. The checksum is put right below.
    let unpaired = [&saved[..8], &1u32.to_le_bytes(), &saved[12..32], &saved[48..]].concat();
    vec![
        saved,
        history::encode(&History::default(), with),
        with_checksum(&unpaired).unwrap(),
    ]
}

fn queries() -> Vec<Vec<u8>> {
    [
        "notes",
        "report 2024",
        "\"report 2024\"",
        "*.docx",
        "photo ext:jpg",
        "ext:txt;rs",
        "Ü*",
        "size:>1gb",
        "size:0",
        "size:1kb..5mb",
        "dm:today",
        "dm:>2025-06-01",
        "dm:2024",
        "taken:2024",
        "width:>1000 height:<2000",
        "duration:>1m",
        "artist:x camera:canon",
        "folder:",
        "files:",
        r"path:Users\me",
        r"C:\Users\me\*",
        "Users/me/main",
        "tag:work",
        "tags:home label:red",
        "lbl:red",
        "comment:call",
        "cmt:back",
        "has:tag",
        "has:mark",
        "has:comment",
        "reprot",
        "*",
        "a?b*c",
        "notes\n*.tmp\nProjects",
    ]
    .map(|query| query.as_bytes().to_vec())
    .into()
}

/// Requests of every kind the pipe carries, written as the client writes them.
fn requests() -> Vec<Vec<u8>> {
    use crate::proto::{
        HistoryRequest, Request, SearchAnswer, SearchMatching, SearchRequest, UsageRequest, write_request,
    };
    let search = SearchRequest {
        query: "notes ext:pdf".into(),
        roots: vec![r"C:\Users\me".into()],
        hidden: false,
        exclude: vec!["target".into()],
        max_results: Some(50),
        matching: SearchMatching::default(),
        answer: SearchAnswer::default(),
    };
    let usage = UsageRequest {
        path: r"D:\Media".into(),
        depth: 2,
        max_items: 100,
        since: Some(1_700_000_000_000),
        on_disk: true,
    };
    let history = HistoryRequest {
        query: "report".into(),
        since: 0,
        max: 100,
    };
    let folder = r"C:\Windows";
    [
        Request::Status,
        Request::Search { search, wtf8: true },
        Request::Sizes {
            path: folder.into(),
            count: true,
            on_disk: true,
            wide: Some(folder.encode_utf16().collect()),
        },
        Request::Usage { usage, wtf8: false },
        Request::List {
            path: folder.into(),
            wide: None,
            wtf8: false,
        },
        Request::History(history),
        Request::Claim,
        Request::Portable {
            program: r"E:\Glint.exe".into(),
        },
        Request::Update {
            signature: "sig".into(),
            size: 1024,
        },
        Request::Tags,
        Request::Snapshots,
        Request::Marks {
            hidden: false,
            exclude: vec!["node_modules".into()],
        },
        Request::MarksIn {
            path: r"C:\Users\me".into(),
        },
    ]
    .iter()
    .map(|request| {
        let mut bytes = Vec::new();
        write_request(&mut bytes, request).unwrap();
        bytes
    })
    .collect()
}

/// The names [`query`]'s index gives for `query`, sorted.
fn found(query: &str, hidden: bool) -> Vec<String> {
    let tree = files_tree();
    let glint_query::Query { names, filters } = glint_query::parse(query).unwrap();
    let matcher = NameMatcher::from_terms(names);
    let (excludes, mut cache) = (Excludes::default(), HashMap::new());
    let search = Search {
        matcher: &matcher,
        filters: &filters,
        now: NOW,
        scopes: &[ROOT],
        hidden,
        excludes: &excludes,
    };
    let mut found: Vec<String> = tree
        .search(&search)
        .into_iter()
        .filter_map(|id| tree.path(id, &mut cache))
        .map(|path| String::from_utf8_lossy(&path).rsplit('\\').next().unwrap().to_owned())
        .collect();
    found.sort();
    found
}

#[test]
fn the_query_targets_index_answers_by_name_mark_size_and_hidden() {
    assert_eq!(found("notes", true), ["notes.txt"]);
    assert_eq!(found("tag:work", true), ["notes.txt"]);
    assert_eq!(found("main", true), ["main.rs"]);
    assert!(found("size:>1gb", true).contains(&"Ünïcode ñame.tar.zst".to_owned()));
    assert_eq!(found("desktop", true), ["desktop.ini"]);
    assert!(
        found("desktop", false).is_empty(),
        "a hidden file is left out unless hidden items are asked for"
    );
}

#[cfg(windows)]
fn marks_files() -> Vec<Vec<u8>> {
    use crate::tree::Marked;
    let marked = |label: &str, tags: &str, comment: &str| Marked {
        label: label.into(),
        tags: tags.into(),
        comment: comment.into(),
    };
    let marks = HashMap::from([(40, marked("Red", "work\nhome", "")), (41, marked("", "", "né"))]);
    let far = HashSet::from([41, 99]);
    let with = Pair {
        next_usn: 4096,
        saved_at: 1_700_000_000_000,
    };
    let mut tags = b"GLINTTAG".to_vec();
    tags.extend(2u64.to_le_bytes());
    for (n, text) in [(40u32, "work\nhome"), (41, "é")] {
        tags.extend(n.to_le_bytes());
        tags.extend(u32::try_from(text.len()).unwrap().to_le_bytes());
        tags.extend(text.as_bytes());
    }
    let paired = crate::engine::encode_marks(&marks, &far, with);
    // The form 0.17 to 0.21 wrote has form 1 and no snapshot before the count.
    let unpaired = [b"GLINTMRK".as_slice(), &1u32.to_le_bytes(), &paired[28..]].concat();
    vec![
        paired,
        crate::engine::encode_marks(&HashMap::new(), &HashSet::default(), with),
        tags,
        unpaired,
    ]
}

/// A stream as `BackupRead` gives it: its header, its name, its data.
#[cfg(windows)]
fn stream(id: u32, name: &str, data: &[u8]) -> Vec<u8> {
    let name: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let mut out = [id.to_le_bytes(), 0u32.to_le_bytes()].concat();
    out.extend(i64::try_from(data.len()).unwrap().to_le_bytes());
    out.extend(u32::try_from(name.len()).unwrap().to_le_bytes());
    out.extend(name);
    out.extend(data);
    out
}

/// One `FILE_STREAM_INFO` entry.
#[cfg(windows)]
fn stream_info(name: &str, last: bool) -> Vec<u8> {
    let units: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let len = (24 + units.len()).div_ceil(8) * 8;
    let mut e = vec![0u8; len];
    e[0..4].copy_from_slice(&(if last { 0 } else { u32::try_from(len).unwrap() }).to_le_bytes());
    e[4..8].copy_from_slice(&(u32::try_from(units.len()).unwrap()).to_le_bytes());
    e[24..24 + units.len()].copy_from_slice(&units);
    e
}

#[cfg(windows)]
fn streams() -> Vec<Vec<u8>> {
    vec![
        [
            stream(1, "", b"the file's own data"),
            stream(4, ":Zone.Identifier:$DATA", b"[ZoneTransfer]"),
            stream(4, ":glint.label:$DATA", b"Red\n"),
            stream(4, ":Glint.Tags:$DATA", b"work\nhome\n"),
            stream(4, ":glint.comment:$DATA", "né".as_bytes()),
        ]
        .concat(),
        [
            stream_info("::$DATA", false),
            stream_info(":glint.label:$DATA", false),
            stream_info(":GLINT.COMMENT:$DATA", true),
        ]
        .concat(),
    ]
}

fn targets() -> Vec<Target> {
    let mut targets: Vec<Target> = vec![
        ("mft_record", mft_record, records()),
        ("ntfs_parts", ntfs_parts, parts()),
        ("usn_page", usn_page, journal_pages()),
        ("snapshot", snapshot, snapshots()),
        ("history_file", history_file, histories()),
        ("query", query, queries()),
        ("pipe_request", pipe_request, requests()),
    ];
    #[cfg(windows)]
    targets.extend([
        ("mft_scan", mft_scan as fn(&[u8]), scans()),
        ("refs_journal", refs_journal, refs_pages()),
        ("refs_ids", refs_ids, ids_files()),
        ("refs_listing", refs_listing, listings()),
        ("marks_file", marks_file, marks_files()),
        ("far_streams", far_streams, streams()),
    ]);
    targets
}

fn fuzz_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("fuzz")
}

#[test]
fn every_entry_takes_its_seeds() {
    for (name, entry, seeds) in targets() {
        assert!(!seeds.is_empty(), "{name} has seeds");
        for seed in &seeds {
            entry(seed);
            // And the starts of each, as a read cut short would leave them.
            for cut in (0..seed.len()).step_by(seed.len() / 64 + 1) {
                entry(&seed[..cut]);
            }
        }
    }
}

#[test]
fn the_seeds_say_what_they_are_meant_to() {
    // A seed that no longer parses would leave its target fuzzing nothing but the first check.
    for mut record in records() {
        assert!(record::parse(&mut record, true).is_some());
    }
    for page in journal_pages() {
        assert!(usn::parse_page(&page).is_some_and(|(_, records)| !records.is_empty()));
    }
    for bytes in snapshots() {
        assert!(snapshot::decode(&bytes).is_ok());
    }
    for bytes in histories() {
        assert!(history::decode(&bytes).is_ok());
    }
    for bytes in requests() {
        assert!(crate::proto::read_request(&mut bytes.as_slice()).is_ok());
    }
    assert!(record::parse_runs(&parts()[0]).is_ok());
    #[cfg(windows)]
    {
        let scan = &scans()[0];
        let records = scan.as_chunks::<SCAN_RECORD>().0;
        let parsed = records
            .iter()
            .filter(|r| record::parse(&mut r.to_vec(), true).is_some());
        assert_eq!(parsed.count(), scan.len() / SCAN_RECORD);
        assert_eq!(scan_number(1), FIRST_USER_RECORD);
        for bytes in ids_files() {
            assert!(crate::refs::Ids::decode(&bytes).is_some());
        }
        for (at, paired) in [(0, true), (3, false)] {
            assert!(
                crate::engine::read_marks(&marks_files()[at])
                    .is_ok_and(|read| read.marks.len() == 2 && read.far.len() == 2 && read.with.is_some() == paired)
            );
        }
        assert_eq!(crate::engine::read_tags(&marks_files()[2]).len(), 2);
        assert_eq!(crate::far::walk_listing(&streams()[1]), [true, false, true]);
        assert_eq!(&*crate::far::collect(&mut Streams(&streams()[0])).label, "Red");
        let (mut found, mut subfolders) = (Vec::new(), Vec::new());
        crate::refs::entries(&listings()[0], 1, &mut found, &mut subfolders);
        assert_eq!((found.len(), subfolders.len()), (3, 1));
    }
}

/// Writes each target's seeds where `cargo fuzz run <target>` looks first, `fuzz/corpus/<target>`:
/// `cargo test -p glint-index --lib fuzzing::tests::write_the_seeds -- --ignored`.
#[test]
#[ignore = "writes the fuzz targets' seeds, for a fuzzing session"]
fn write_the_seeds() {
    for (name, _, seeds) in targets() {
        let dir = fuzz_dir().join("corpus").join(name);
        std::fs::create_dir_all(&dir).unwrap();
        for (i, seed) in seeds.iter().enumerate() {
            std::fs::write(dir.join(format!("seed-{i:02}")), seed).unwrap();
        }
    }
}

#[test]
fn every_entry_has_its_target_and_every_target_its_entry() {
    let manifest = std::fs::read_to_string(fuzz_dir().join("Cargo.toml")).unwrap();
    let mut named: Vec<&str> = manifest
        .lines()
        .filter_map(|line| line.strip_prefix("name = \"")?.strip_suffix('"'))
        .filter(|name| *name != "glint-index-fuzz")
        .collect();
    named.sort_unstable();
    let mut entries: Vec<&str> = [
        "mft_record",
        "ntfs_parts",
        "usn_page",
        "snapshot",
        "history_file",
        "query",
        "pipe_request",
        "mft_scan",
        "refs_journal",
        "refs_ids",
        "refs_listing",
        "marks_file",
        "far_streams",
    ]
    .to_vec();
    entries.sort_unstable();
    assert_eq!(named, entries);
    for name in entries {
        let target = std::fs::read_to_string(fuzz_dir().join("fuzz_targets").join(format!("{name}.rs"))).unwrap();
        assert!(
            target.contains(&format!("target!({name})")),
            "{name}.rs runs fuzzing::{name}"
        );
    }
}
