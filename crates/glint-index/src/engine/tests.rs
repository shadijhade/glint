//! Tests of the engine module.

use super::follow::{Restart, set_aside};
use super::marks::{put_marks, remove_stale_tags, save_marks, write_marks};
use super::queries::split_drive;
use super::stop::{Woken, disk_bit, poke_bit};
use super::watch::{Idle, JournalWait, Watch};
use super::*;
use crate::proto::{
    self, FRAME_HITS, GrowthSummary, Message, NEW, SearchAnswer, SearchMatching, SearchRequest, UsageRequest, WRITTEN,
};
use crate::snapshot::{self, LoadError, Meta};
use crate::tree::{Marked, ROOT, marks_of};
use crate::volume::Journal;
use crate::wtf8::{self, Wtf8Buf};
use std::collections::{HashMap, HashSet};
use std::io;
use std::path::Path;
use std::sync::{Barrier, Condvar, PoisonError};

mod disk;
mod leaving;
mod trim;
mod watch;

#[test]
fn splits_drive_paths() {
    let split = |path: &str| {
        split_drive(path.as_bytes()).map(|(letter, rest)| (letter, String::from_utf8(rest.to_vec()).unwrap()))
    };
    assert_eq!(split(r"c:\Users\me"), Some(('C', r"\Users\me".into())));
    assert_eq!(split(r"D:\"), Some(('D', r"\".into())));
    assert_eq!(split("E:"), Some(('E', String::new())));
    assert_eq!(split(r"\\?\C:\Windows"), Some(('C', r"\Windows".into())));
    assert_eq!(split("C:docs"), None);
    assert_eq!(split(r"\\server\share"), None);
    assert_eq!(split("1:"), None);
    assert_eq!(split("é:"), None);
    assert_eq!(split("ab:"), None);
    // A path past its drive is kept as it is, unpaired surrogates included.
    let odd = [b"C:\\a".as_slice(), &[0xED, 0xA0, 0x80]].concat();
    assert_eq!(split_drive(&odd), Some(('C', &odd[2..])));
}

/// A name on several drives is spelled as most of the items on all of them spell it, not as the first drive does.
#[test]
fn counts_from_several_drives_are_spelled_as_most_items_spell_them() {
    let counts = [("Work", 1), ("home", 2), ("work", 3)].map(|(name, count)| (name.to_string(), count));
    assert_eq!(
        merged(counts.into_iter()),
        [("work".to_string(), 4), ("home".to_string(), 2)]
    );
}

#[test]
fn a_drive_logs_a_record_it_cant_read_once_per_interval() {
    let slot = Slot::new('C', Tree::default(), true, VolumeStatus::default());
    let hour = Duration::from_secs(3600);
    assert!(slot.unreadable_due(hour));
    assert!(!slot.unreadable_due(hour));
    assert!(slot.unreadable_due(Duration::ZERO));
    assert!(!slot.unreadable_due(hour));
}

#[test]
fn maps_what_grew_since_a_mark() {
    use crate::tree::{RecordState, make_ref};
    let dir = |parent: u32, name: &str| RecordState {
        seq: 1,
        dir: true,
        names: vec![(make_ref(parent, if parent == ROOT { 5 } else { 1 }), name.into())],
        ..Default::default()
    };
    let file = |size: u64, modified_ms: i64, parent: u32, name: &str| RecordState {
        seq: 1,
        size,
        modified: modified_ms * 10_000 + 116_444_736_000_000_000,
        names: vec![(make_ref(parent, 1), name.into())],
        ..Default::default()
    };
    let mut tree = Tree::default();
    tree.set_record(
        ROOT,
        &RecordState {
            seq: 5,
            dir: true,
            ..Default::default()
        },
    );
    tree.set_record(20, &dir(ROOT, "Users"));
    tree.set_record(21, &file(1000, 10, 20, "old.bin"));
    tree.set_record(22, &file(500, 10, 20, "grows.log"));
    tree.growth.mark(1_000, 1500);
    // Since the mark: grows.log is written to, a new folder gets a file, and old.bin stays.
    tree.set_record(22, &file(800, 2_000, 20, "grows.log"));
    tree.set_record(30, &dir(20, "New"));
    tree.set_record(31, &file(4000, 2_000, 30, "big.iso"));
    tree.growth.mark(5_000, 5800);
    let engine = Engine::with_tree('T', tree);

    let ask = |since| {
        engine
            .map(
                &UsageRequest {
                    path: r"T:\Users".into(),
                    depth: 3,
                    max_items: 100,
                    since,
                    on_disk: false,
                },
                false,
            )
            .unwrap()
    };
    let (payload, earlier, summary) = ask(Some(0));
    let nodes = proto::decode_usage(&payload).unwrap();
    let earlier = proto::decode_growth(&earlier.unwrap()).unwrap();
    let grew: Vec<_> = nodes
        .iter()
        .zip(&earlier)
        .map(|(n, &e)| (n.name.as_str(), n.size, e))
        .collect();
    assert_eq!(
        grew,
        [
            ("Users", 5800, 1500),
            ("New", 4000, NEW),
            ("old.bin", 1000, 1000),
            ("grows.log", 800, WRITTEN),
            ("big.iso", 4000, WRITTEN)
        ]
    );
    assert_eq!(
        summary.growth,
        Some(GrowthSummary {
            since: 1_000,
            oldest: 1_000,
            drive_then: 1500,
            drive_now: 5800
        })
    );
    // The mark closest to what's asked: the second, where everything was as it is.
    let (_, earlier, summary) = ask(Some(4_000));
    assert_eq!(proto::decode_growth(&earlier.unwrap()).unwrap()[..2], [5800, 4000]);
    assert_eq!(summary.growth.map(|g| g.since), Some(5_000));
    // Not asked: nothing about growth.
    let (_, earlier, summary) = ask(None);
    assert!(earlier.is_none() && summary.growth.is_none());
}

fn marks_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("glint-marks-{name}-{}", std::process::id()));
    crate::remove_test_files(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn sample_marks() -> (HashMap<u32, Marked>, HashSet<u32>) {
    let mut marks = HashMap::new();
    marks.insert(
        40,
        Marked {
            label: "مهم".into(),
            tags: "a\nb".into(),
            comment: "سطر أول\nسطر ثان\nthird".into(),
        },
    );
    marks.insert(
        41,
        Marked {
            tags: "only".into(),
            ..Default::default()
        },
    );
    (marks, HashSet::from([41, 77]))
}

/// The snapshot the marks files of these tests go with.
const SAVED_WITH: Meta = Meta {
    volume_serial: 7,
    journal_id: 9,
    next_usn: 4096,
    saved_at: 1_700_000_000_000,
    lossy_names: false,
};

/// Puts the marks saved beside the snapshot at `snapshot`, which `meta` describes, into an empty index.
///
/// # Errors
///
/// As [`put_marks`].
fn marks_beside(snapshot: &Path, meta: &Meta) -> Result<(HashMap<u32, Marked>, HashSet<u32>), LoadError> {
    let mut tree = Tree::default();
    put_marks(&mut tree, snapshot, meta)?;
    Ok((tree.marks, tree.far))
}

#[test]
fn marks_saved_beside_a_snapshot_come_back_the_same_the_far_ones_too() {
    let dir = marks_dir("roundtrip");
    let (marks, far) = sample_marks();
    let snapshot = dir.join("C.idx");
    save_marks(&dir.join("C.marks"), &marks, &far, (&SAVED_WITH).into()).unwrap();
    assert_eq!(marks_beside(&snapshot, &SAVED_WITH).unwrap(), (marks, far));
    assert!(!dir.join("C.marks.tmp").exists());
    crate::remove_test_files(&dir);
}

/// Marks saved with another snapshot are those of the files that had the record numbers then, which may be other
/// files' now. They are never put on the snapshot's records, and the drive is read again instead.
#[test]
fn marks_saved_with_another_snapshot_are_not_put_on_its_records() {
    let dir = marks_dir("other-snapshot");
    let (marks, far) = sample_marks();
    let snapshot = dir.join("C.idx");
    save_marks(&dir.join("C.marks"), &marks, &far, (&SAVED_WITH).into()).unwrap();
    // Saved before the snapshot was, or after it, with a crash or a failed save between the two.
    for other in [
        Meta {
            saved_at: SAVED_WITH.saved_at + 1,
            ..SAVED_WITH
        },
        Meta {
            next_usn: SAVED_WITH.next_usn - 8,
            ..SAVED_WITH
        },
    ] {
        assert!(matches!(marks_beside(&snapshot, &other), Err(LoadError::OtherSnapshot)));
    }
    assert_eq!(marks_beside(&snapshot, &SAVED_WITH).unwrap(), (marks, far));
    crate::remove_test_files(&dir);
}

/// The form 0.17 to 0.21 wrote names no snapshot. It is read as it always was, whatever snapshot is beside it, and
/// the next save writes the form that names one.
#[test]
fn a_marks_file_in_the_form_before_still_loads() {
    let dir = marks_dir("form-1");
    let mut old = b"GLINTMRK".to_vec();
    old.extend(1u32.to_le_bytes());
    old.extend(1u64.to_le_bytes());
    old.extend(40u32.to_le_bytes());
    for text in ["Red", "work\nhome", ""] {
        old.extend(u32::try_from(text.len()).unwrap().to_le_bytes());
        old.extend(text.as_bytes());
    }
    old.extend(1u64.to_le_bytes());
    old.extend(41u32.to_le_bytes());
    fs::write(dir.join("C.marks"), old).unwrap();
    let marked = Marked {
        label: "Red".into(),
        tags: "work\nhome".into(),
        comment: "".into(),
    };
    let expected = (HashMap::from([(40, marked)]), HashSet::from([41]));
    assert_eq!(marks_beside(&dir.join("C.idx"), &SAVED_WITH).unwrap(), expected);
    let written = encode_marks(&expected.0, &expected.1, (&SAVED_WITH).into());
    assert_eq!(written[8..12], 2u32.to_le_bytes());
    crate::remove_test_files(&dir);
}

/// Up to 0.27 the service took the zeros in a copied file's record for its marks, and saved them.
#[test]
fn marks_saved_as_zeros_are_read_from_their_files_again() {
    let dir = marks_dir("zeros");
    let marks = HashMap::from([
        (40, marks_of("Final", "\0\0\0\0\0\0\0", "")),
        (41, marks_of("\0\0\0\0\0", "", "\0\0\0")),
        (42, marks_of("Red", "work", "")),
    ]);
    let far = HashSet::from([77]);
    save_marks(&dir.join("C.marks"), &marks, &far, (&SAVED_WITH).into()).unwrap();
    let healed = HashMap::from([(40, marks_of("Final", "", "")), (42, marks_of("Red", "work", ""))]);
    let expected = (healed, HashSet::from([40, 41, 77]));
    assert_eq!(marks_beside(&dir.join("C.idx"), &SAVED_WITH).unwrap(), expected);
    crate::remove_test_files(&dir);
}

#[test]
fn a_marks_text_over_the_cap_is_cut_on_a_character() {
    let tags = format!("a{}", "é".repeat(40_000));
    let marks = HashMap::from([(
        40u32,
        Marked {
            tags: tags.as_str().into(),
            ..Default::default()
        },
    )]);
    let bytes = encode_marks(&marks, &HashSet::new(), (&SAVED_WITH).into());
    let read = read_marks(&bytes).unwrap();
    assert!(
        !read.marks[&40].tags.contains(char::REPLACEMENT_CHARACTER),
        "a character cut at the 64 KB cap came back as U+FFFD"
    );
}

#[test]
fn a_tags_file_as_0_16_wrote_it_is_read_when_there_is_no_marks_file_and_goes_once_marks_are_saved() {
    let dir = marks_dir("old");
    let mut old = Vec::new();
    old.extend_from_slice(b"GLINTTAG");
    old.extend_from_slice(&1u64.to_le_bytes());
    old.extend_from_slice(&7u32.to_le_bytes());
    old.extend_from_slice(&3u32.to_le_bytes());
    old.extend_from_slice(b"a\nb");
    fs::write(dir.join("C.tags"), old).unwrap();
    let snapshot = dir.join("C.idx");
    let (marks, far) = marks_beside(&snapshot, &SAVED_WITH).unwrap();
    let tagged = Marked {
        tags: "a\nb".into(),
        ..Default::default()
    };
    assert_eq!((&marks, &far), (&HashMap::from([(7, tagged)]), &HashSet::new()));
    save_marks(&dir.join("C.marks"), &marks, &far, (&SAVED_WITH).into()).unwrap();
    assert!(!dir.join("C.tags").exists());
    assert_eq!(marks_beside(&snapshot, &SAVED_WITH).unwrap(), (marks, far));
    crate::remove_test_files(&dir);
}

/// A marks file that doesn't read would lose marks. It is refused, so the snapshot beside it isn't used either.
#[test]
fn a_damaged_marks_file_is_refused_and_no_panic() {
    let dir = marks_dir("damaged");
    let (marks, far) = sample_marks();
    let file = dir.join("C.marks");
    save_marks(&file, &marks, &far, (&SAVED_WITH).into()).unwrap();
    let good = fs::read(&file).unwrap();
    for cut in 0..good.len() {
        assert!(read_marks(&good[..cut]).is_err(), "cut at {cut}");
    }
    assert!(read_marks(&good).is_ok());
    let mut bad = good.clone();
    bad[..8].copy_from_slice(b"GLINTXXX");
    assert!(matches!(read_marks(&bad), Err(LoadError::Format)));
    let mut bad = good.clone();
    bad[8..12].copy_from_slice(&3u32.to_le_bytes());
    assert!(matches!(read_marks(&bad), Err(LoadError::Format)));
    // The count of records, after the snapshot the file goes with.
    let mut bad = good.clone();
    bad[28..36].copy_from_slice(&u64::MAX.to_le_bytes());
    assert!(matches!(read_marks(&bad), Err(LoadError::Damaged(_))));
    let mut longer = good.clone();
    longer.push(0);
    assert!(matches!(read_marks(&longer), Err(LoadError::Damaged(_))));
    // The first record's label length (after its number).
    let mut bad = good.clone();
    bad[40..44].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(matches!(read_marks(&bad), Err(LoadError::Damaged(_))));
    fs::write(&file, &bad).unwrap();
    assert!(matches!(
        marks_beside(&dir.join("C.idx"), &SAVED_WITH),
        Err(LoadError::Damaged(_))
    ));
    crate::remove_test_files(&dir);
}

/// A snapshot goes in place only once its marks have. Beside the marks of an older snapshot, or none, it would lose
/// marks or put them on the files that took their record numbers; so when the marks can't be saved, the snapshot and
/// the marks from before stay, and go together.
#[test]
fn a_snapshot_is_saved_only_once_its_marks_are() {
    let dir = marks_dir("put-in-place");
    let engine = marked_engine();
    let slot = engine.slots.read().unwrap()[0].clone();
    let tree = slot.tree.read().unwrap();
    let path = dir.join("T.idx");
    let save = |meta: &Meta| {
        let marks = encode_marks(&tree.marks, &tree.far, meta.into());
        engine.put_in_place('T', &path, snapshot::write(&path, &tree, meta), &marks, Instant::now());
    };
    save(&SAVED_WITH);
    // A folder holds the marks file's temporary name, so it can't be written now.
    fs::create_dir(dir.join("T.marks.tmp")).unwrap();
    save(&Meta {
        next_usn: SAVED_WITH.next_usn + 100,
        saved_at: SAVED_WITH.saved_at + 1,
        ..SAVED_WITH
    });
    let (mut loaded, meta) = snapshot::load(&path).unwrap();
    assert_eq!(meta, SAVED_WITH);
    put_marks(&mut loaded, &path, &meta).unwrap();
    assert_eq!(loaded.marks, tree.marks);
    assert!(!loaded.marks.is_empty());
    crate::remove_test_files(&dir);
}

/// On ReFS the history's file references are the index's numbers. The first load keeps the ones saved beside that
/// snapshot, and a load after a failure, of the same save, forgets them, as the numbers given out since the save are
/// given out anew. NTFS's references are the drive's own, and stay.
#[test]
fn a_refs_snapshot_loaded_again_forgets_the_file_references_of_the_history() {
    let mut folders = Tree::default();
    folders.set_record(
        ROOT,
        &RecordState {
            seq: 5,
            dir: true,
            ..Default::default()
        },
    );
    let deleted = [crate::usn::UsnRecord {
        usn: 1,
        file: make_ref(40, 1),
        parent: make_ref(ROOT, 5),
        time: filetime::from_unix_ms(1_000),
        reason: crate::usn::REASON_FILE_DELETE | crate::usn::REASON_CLOSE,
        attrs: 0x20,
        name: "report.pdf".into(),
    }];
    let mut history = History::default();
    let mut paths = Paths::new(&folders, 'T');
    paths.learn(&deleted);
    history.feed(&deleted, &mut paths);
    let saved = crate::history::encode(&history, (&SAVED_WITH).into());
    let engine = Engine::with_tree('T', Tree::default());
    let slot = engine.slots.read().unwrap()[0].clone();
    let files = || -> Vec<u64> {
        let history = slot.history.lock().unwrap();
        history.find("", 0, 10).0.iter().map(|e| e.file).collect()
    };
    for (refs, again) in [(true, 0), (false, make_ref(40, 1))] {
        *slot.history.lock().unwrap() = crate::history::decode(&saved).unwrap();
        Engine::put_snapshot(&slot, Tree::default(), &SAVED_WITH, refs);
        assert_eq!(files(), [make_ref(40, 1)]);
        Engine::put_snapshot(&slot, Tree::default(), &SAVED_WITH, refs);
        assert_eq!(files(), [again], "loaded again, refs: {refs}");
    }
}

use crate::proto::{HIT_BY_COMMENT, HIT_BY_TAG, Hit, MarkedChild};
use crate::tree::{RecordState, make_ref};

/// T:\{docs\{lacp.txt, rates.txt (comment), plan.yaml (tags, label), note.txt}, src\net.cfg (tag), loose.txt}.
fn marked_engine() -> Arc<Engine> {
    let parent = |n: u32| make_ref(n, if n == ROOT { 5 } else { 1 });
    let entry = |dir: bool, p: u32, name: &str| RecordState {
        seq: 1,
        dir,
        attrs: if dir { 0x10 } else { 0x20 },
        modified: 2,
        names: vec![(parent(p), name.into())],
        ..Default::default()
    };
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
    tree.set_record(20, &entry(true, ROOT, "docs"));
    tree.set_record(21, &entry(false, 20, "lacp.txt"));
    tree.set_record(
        22,
        &RecordState {
            comment: Some("LACP rate fast".into()),
            ..entry(false, 20, "rates.txt")
        },
    );
    let plan = RecordState {
        label: Some("Red".into()),
        tags: Some("netplan\nWork".into()),
        ..entry(false, 20, "plan.yaml")
    };
    tree.set_record(23, &plan);
    tree.set_record(24, &entry(false, 20, "note.txt"));
    tree.set_record(25, &entry(true, ROOT, "src"));
    tree.set_record(
        26,
        &RecordState {
            tags: Some("Netplan".into()),
            ..entry(false, 25, "net.cfg")
        },
    );
    tree.set_record(
        27,
        &RecordState {
            tags: Some("work".into()),
            comment: Some("x".into()),
            ..entry(false, ROOT, "loose.txt")
        },
    );
    Engine::with_tree('T', tree)
}

/// Runs a search: its hits in the order sent, and what Done said.
fn ask(engine: &Engine, request: &SearchRequest) -> (Vec<Hit>, (u64, bool, bool)) {
    let mut wire = Vec::new();
    engine.search_until(request, false, &mut wire, &|| false).unwrap();
    let (mut hits, mut done) = (Vec::new(), (u64::MAX, false, false));
    let mut reader = wire.as_slice();
    while let Some((kind, payload)) = proto::read_frame(&mut reader, proto::MAX_FRAME).unwrap() {
        if kind == FRAME_HITS {
            hits.extend(proto::decode_hits(&payload).unwrap());
        } else if let Ok(Message::Done {
            count, limited, fuzzy, ..
        }) = serde_json::from_slice(&payload)
        {
            done = (count, limited, fuzzy);
        }
    }
    (hits, done)
}

fn search(query: &str, marks: bool) -> SearchRequest {
    SearchRequest {
        query: query.into(),
        roots: vec![r"T:\".into()],
        hidden: true,
        exclude: vec![],
        max_results: None,
        matching: SearchMatching::default(),
        answer: SearchAnswer {
            marks,
            count_only: false,
        },
    }
}

fn by(hits: &[Hit]) -> Vec<(String, u8)> {
    hits.iter()
        .map(|h| (h.path.rsplit('\\').next().unwrap_or("").to_string(), h.by))
        .collect()
}

#[test]
fn marks_merge_cases_show_the_first_spelling_and_count_comments() {
    let counts = marked_engine().marks(true, &[]);
    let low: Vec<(String, u64)> = counts.tags.iter().map(|(t, c)| (t.to_lowercase(), *c)).collect();
    assert_eq!(low, [("netplan".to_string(), 2), ("work".to_string(), 2)]);
    assert_eq!(counts.labels, [("Red".to_string(), 1)]);
    assert_eq!(counts.comments, 2);
}

/// The sidebar shows how many items a search for a tag finds, and the search leaves out hidden items unless asked and
/// what the settings exclude: the counts are asked for with the same, and count what such a search finds.
#[test]
fn the_counts_are_of_what_a_search_with_the_same_hidden_and_exclusions_finds() {
    let engine = marked_engine();
    {
        let slot = engine.slots.read().unwrap()[0].clone();
        let mut tree = slot.tree.write().unwrap();
        let hidden = |name: &str| RecordState {
            seq: 1,
            attrs: 0x22,
            tags: Some("netplan".into()),
            comment: Some("y".into()),
            names: vec![(make_ref(20, 1), name.into())],
            ..Default::default()
        };
        tree.set_record(30, &hidden("hidden.txt"));
        tree.set_record(
            31,
            &RecordState {
                attrs: 0x20,
                ..hidden(".dotted")
            },
        );
    }
    for hidden in [true, false] {
        for exclude in [vec![], vec!["src".to_string()], vec![r"docs\plan*".to_string()]] {
            let counts = engine.marks(hidden, &exclude);
            let found = |query: &str| {
                let request = SearchRequest {
                    hidden,
                    exclude: exclude.clone(),
                    ..search(query, false)
                };
                ask(&engine, &request).1.0
            };
            let count = |of: &[(String, u64)], name: &str| {
                of.iter()
                    .find(|(n, _)| n.eq_ignore_ascii_case(name))
                    .map_or(0, |&(_, c)| c)
            };
            let case = format!("hidden {hidden}, exclude {exclude:?}");
            for tag in ["netplan", "work"] {
                assert_eq!(
                    count(&counts.tags, tag),
                    found(&format!("tag:{tag}")),
                    "tag {tag}, {case}"
                );
            }
            assert_eq!(count(&counts.labels, "red"), found("label:red"), "{case}");
            assert_eq!(counts.comments, found("has:comment"), "{case}");
        }
    }
    let netplan = |hidden, exclude: &[String]| {
        engine
            .marks(hidden, exclude)
            .tags
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case("netplan"))
            .map(|t| t.1)
    };
    assert_eq!(
        netplan(true, &[]),
        Some(4),
        "plan.yaml, net.cfg and the two hidden ones"
    );
    assert_eq!(netplan(false, &["src".to_string()]), Some(1), "plan.yaml");
}

#[test]
fn marks_in_lists_the_marked_children_with_no_comment_text() {
    let engine = marked_engine();
    let mut docs = engine.marks_in(r"T:\docs").unwrap();
    docs.sort_by(|a, b| a.name.cmp(&b.name));
    let child = |name: &str, label: &str, tags: &[&str], comment| MarkedChild {
        name: name.into(),
        label: label.into(),
        tags: tags.iter().map(ToString::to_string).collect(),
        comment,
    };
    assert_eq!(
        docs,
        [
            child("plan.yaml", "Red", &["netplan", "Work"], false),
            child("rates.txt", "", &[], true)
        ]
    );
    assert_eq!(
        engine.marks_in(r"T:\src").unwrap(),
        [child("net.cfg", "", &["Netplan"], false)]
    );
    assert!(!format!("{docs:?}").contains("LACP"));
    assert_eq!(
        engine.marks_in(r"T:\").unwrap().len(),
        1,
        "only loose.txt: folders aren't marked"
    );
    assert_eq!(
        engine.marks_in(r"T:\docs\nope").unwrap_err(),
        engine.sizes(br"T:\docs\nope", false, false).unwrap_err()
    );
    assert_eq!(
        engine.marks_in(r"Q:\docs").unwrap_err(),
        engine.sizes(br"Q:\docs", false, true).unwrap_err()
    );
}

#[test]
fn marks_in_a_folder_with_an_item_still_to_be_read_far_is_no_answer() {
    let engine = marked_engine();
    engine.slots.read().unwrap()[0].tree.write().unwrap().far.insert(24);
    assert!(
        engine.marks_in(r"T:\docs").is_err(),
        "note.txt's marks aren't known yet"
    );
    assert_eq!(engine.marks_in(r"T:\src").unwrap().len(), 1, "another folder answers");
}

#[test]
fn a_search_with_marks_sends_what_is_named_and_what_is_marked_each_once() {
    let engine = marked_engine();
    let (hits, done) = ask(&engine, &search("lacp", true));
    assert_eq!(
        by(&hits),
        [("lacp.txt".to_string(), 0), ("rates.txt".to_string(), HIT_BY_COMMENT)]
    );
    assert_eq!(done, (2, false, false));
    let (hits, done) = ask(&engine, &search("lacp", false));
    assert_eq!(
        (by(&hits), done),
        (vec![("lacp.txt".to_string(), 0)], (1, false, false))
    );
    let mut ranked = search("lacp", true);
    ranked.matching.rank = true;
    let (hits, done) = ask(&engine, &ranked);
    assert_eq!(
        by(&hits),
        [("lacp.txt".to_string(), 0), ("rates.txt".to_string(), HIT_BY_COMMENT)]
    );
    assert_eq!(done.0, 2);
    // A tag finds by tag, and a name and a mark together need every word.
    assert!(
        ask(&engine, &search("netplan yaml", true)).0.is_empty(),
        "every word must be in the marks"
    );
    let (hits, _) = ask(&engine, &search("plan", true));
    assert_eq!(
        by(&hits),
        [("plan.yaml".to_string(), 0), ("net.cfg".to_string(), HIT_BY_TAG)]
    );
}

#[test]
fn wildcards_and_paths_look_at_names_only_and_max_results_limits_marks_too() {
    let engine = marked_engine();
    assert_eq!(by(&ask(&engine, &search("net*", true)).0), [("net.cfg".to_string(), 0)]);
    assert_eq!(
        by(&ask(&engine, &search(r"src\net", true)).0),
        [("net.cfg".to_string(), 0)]
    );
    assert_eq!(ask(&engine, &search("netpl*", true)).0, Vec::<Hit>::new());
    let mut one = search("lacp", true);
    one.max_results = Some(1);
    let (hits, done) = ask(&engine, &one);
    assert_eq!((hits.len(), done), (1, (1, true, false)));
    one.matching.rank = true;
    let (hits, done) = ask(&engine, &one);
    assert_eq!((hits.len(), done), (1, (1, true, false)));
}

#[test]
fn a_count_only_search_says_how_many_and_sends_no_hit() {
    let engine = marked_engine();
    for (query, marks) in [
        ("lacp", true),
        ("lacp", false),
        ("file:", false),
        ("tag:netplan", false),
        ("nothing-here", true),
    ] {
        let mut request = search(query, marks);
        let (hits, done) = ask(&engine, &request);
        request.answer.count_only = true;
        let (none, counted) = ask(&engine, &request);
        assert!(none.is_empty(), "{query}: no hit is sent");
        assert_eq!(
            (counted, counted.0),
            (done, hits.len() as u64),
            "{query}: the same count as the hits'"
        );
        // Ranked or not, a count is the same, and its limit is said the same way.
        request.matching.rank = true;
        assert_eq!(ask(&engine, &request), (Vec::new(), done), "{query}");
    }
    let mut one = search("lacp", true);
    (one.max_results, one.answer.count_only) = (Some(1), true);
    assert_eq!(ask(&engine, &one), (Vec::new(), (1, true, false)));
}

#[test]
fn a_search_past_its_limit_says_so_whether_it_sends_or_only_counts() {
    // More names than one task of a search looks at, so a search can end before it has seen them all.
    const FILES: u32 = 40_000;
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
    for n in 0..FILES {
        tree.set_record(
            100 + n,
            &RecordState {
                seq: 1,
                names: vec![(make_ref(ROOT, 5), format!("x{n}.txt").into())],
                ..Default::default()
            },
        );
    }
    let engine = Engine::with_tree('T', tree);
    let mut request = search("x", false);
    let (all, done) = ask(&engine, &request);
    assert_eq!((all.len(), done), (FILES as usize, (u64::from(FILES), false, false)));
    for max in [1, 20_000, FILES - 1, FILES] {
        request.max_results = Some(max as usize);
        request.answer.count_only = false;
        let (hits, done) = ask(&engine, &request);
        assert_eq!(done, (u64::from(max), max < FILES, false));
        assert!(hits == all[..max as usize], "the first {max}, in the same order");
        request.answer.count_only = true;
        assert_eq!(ask(&engine, &request), (Vec::new(), done), "counted up to {max}");
    }
}

#[test]
fn folders_inside_one_another_are_searched_together_and_send_each_file_once() {
    let entry = |dir: bool, parent: u32, name: &str| RecordState {
        seq: 1,
        dir,
        names: vec![(make_ref(parent, if parent == ROOT { 5 } else { 1 }), name.into())],
        ..Default::default()
    };
    // T:\a\{x1, c\x2, .git\x3}, T:\b\x4 and T:\x5.
    let mut tree = Tree::default();
    tree.set_record(
        ROOT,
        &RecordState {
            seq: 5,
            ..entry(true, ROOT, ".")
        },
    );
    for (n, parent, name) in [(100, ROOT, "a"), (101, 100, "c"), (102, 100, ".git"), (103, ROOT, "b")] {
        tree.set_record(n, &entry(true, parent, name));
    }
    for (n, parent, name) in [
        (111, 100, "x1"),
        (112, 101, "x2"),
        (113, 102, "x3"),
        (114, 103, "x4"),
        (115, ROOT, "x5"),
    ] {
        tree.set_record(n, &entry(false, parent, name));
    }
    let engine = Engine::with_tree('T', tree);
    for rank in [false, true] {
        let found = |roots: &[&str], exclude: &[&str]| {
            let mut request = search("x", false);
            request.roots = roots.iter().map(ToString::to_string).collect();
            request.exclude = exclude.iter().map(ToString::to_string).collect();
            request.hidden = false;
            request.matching.rank = rank;
            let (hits, (count, ..)) = ask(&engine, &request);
            assert_eq!(hits.len() as u64, count);
            let mut names: Vec<_> = by(&hits).into_iter().map(|(name, _)| name).collect();
            names.sort_unstable();
            names
        };
        assert_eq!(found(&[r"T:\a", r"T:\b"], &[]), ["x1", "x2", "x4"]);
        assert_eq!(
            found(&[r"T:\a", r"T:\a\c"], &[]),
            ["x1", "x2"],
            "once, though both hold x2"
        );
        // A folder asked for by its own path is searched, though it's hidden or excluded inside the other one.
        assert_eq!(found(&[r"T:\a\.git", r"T:\a"], &[]), ["x1", "x2", "x3"]);
        assert_eq!(found(&[r"T:\a", r"T:\a\c"], &["c"]), ["x1", "x2"]);
        // An excluded path counts from the nearest of the folders, and from no other.
        assert_eq!(found(&[r"T:\a"], &[r"c\x2"]), ["x1"]);
        assert_eq!(found(&[r"T:\a", r"T:\a\c"], &[r"c\x2"]), ["x1", "x2"]);
        assert_eq!(found(&[r"T:\", r"T:\a"], &[r"c\x2"]), ["x1", "x4", "x5"]);
    }
}

#[test]
fn a_folder_named_twice_is_searched_once_and_a_search_scans_at_most_max_targets() {
    let entry = |dir: bool, parent: u64, name: String| RecordState {
        seq: 1,
        dir,
        attrs: if dir { 0x10 } else { 0x20 },
        modified: 2,
        names: vec![(parent, name.into())],
        ..Default::default()
    };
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
    let folders = MAX_TARGETS + 6;
    for n in 0..u32::try_from(folders).unwrap() {
        tree.set_record(100 + 2 * n, &entry(true, make_ref(ROOT, 5), format!("d{n}")));
        tree.set_record(
            101 + 2 * n,
            &entry(false, make_ref(100 + 2 * n, 1), format!("x{n}.txt")),
        );
    }
    let engine = Engine::with_tree('T', tree);
    // How many hits a search for "x" in `roots` sends, ranked or not, and the roots its plan says the index doesn't
    // cover.
    let run = |roots: Vec<String>, rank: bool| {
        let mut request = search("x", false);
        request.roots = roots;
        request.matching.rank = rank;
        let mut wire = Vec::new();
        engine.search_until(&request, false, &mut wire, &|| false).unwrap();
        let (mut hits, mut skipped) = (0, Vec::new());
        let mut reader = wire.as_slice();
        while let Some((kind, payload)) = proto::read_frame(&mut reader, proto::MAX_FRAME).unwrap() {
            if kind == FRAME_HITS {
                hits += proto::decode_hits(&payload).unwrap().len();
            } else if let Ok(Message::Plan { skipped: plan, .. }) = serde_json::from_slice(&payload) {
                skipped = plan;
            }
        }
        (hits, skipped)
    };

    let roots: Vec<String> = (0..folders).map(|n| format!(r"T:\d{n}")).collect();
    for rank in [false, true] {
        let (hits, skipped) = run(vec![r"T:\".into(), r"T:\".into(), r"t:\".into()], rank);
        assert_eq!((hits, skipped.len()), (folders, 0), "every file once, rank {rank}");
        let (hits, skipped) = run(roots.clone(), rank);
        assert_eq!(hits, MAX_TARGETS, "rank {rank}");
        assert_eq!(skipped, roots[MAX_TARGETS..], "rank {rank}");
    }
}

#[test]
fn a_ranked_search_over_several_roots_returns_the_global_best_max_in_rank_order() {
    let entry = |dir: bool, parent: u64, name: String| RecordState {
        seq: 1,
        dir,
        attrs: if dir { 0x10 } else { 0x20 },
        modified: 2,
        names: vec![(parent, name.into())],
        ..Default::default()
    };
    // Three folders of the same name length, with 8 files each: more than the `max` of 5 asked below, so each drive's
    // own ranking cuts it to `max` before the merge. File `j` of folder `r` has a name of 1 + 3 * j + r padding
    // letters: no two paths are the same length, so the global order is the same however ties are broken, and the
    // best ones come from every root.
    let drive = |folders: &[u32]| {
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
        for &r in folders {
            let folder = 100 + 100 * r;
            tree.set_record(folder, &entry(true, make_ref(ROOT, 5), format!("d{r}")));
            for j in 0..8u32 {
                let name = format!("x{}.txt", "a".repeat((1 + 3 * j + r) as usize));
                tree.set_record(folder + 1 + j, &entry(false, make_ref(folder, 1), name));
            }
        }
        tree
    };
    for (engine, roots) in [
        (
            Engine::with_tree('T', drive(&[0, 1, 2])),
            [r"T:\d0", r"T:\d1", r"T:\d2"],
        ),
        (
            Engine::with_trees([('T', drive(&[0])), ('U', drive(&[1])), ('V', drive(&[2]))]),
            [r"T:\d0", r"U:\d1", r"V:\d2"],
        ),
    ] {
        let paths = |max: usize| {
            let mut request = search("x", false);
            request.roots = roots.map(String::from).into();
            request.matching.rank = true;
            request.max_results = Some(max);
            let (hits, (count, limited, _)) = ask(&engine, &request);
            (hits.into_iter().map(|h| h.path).collect::<Vec<_>>(), count, limited)
        };
        let (all, count, limited) = paths(100);
        assert_eq!((all.len(), count, limited), (24, 24, false));
        assert!(
            all.windows(2).all(|w| w[0].len() < w[1].len()),
            "shortest path first: {all:?}"
        );
        let (best, count, limited) = paths(5);
        assert_eq!((count, limited), (5, true));
        assert_eq!(best, all[..5], "the global best five, from every root");
        let folders: HashSet<_> = best.iter().filter_map(|p| p.split('\\').nth(1)).collect();
        assert_eq!(folders.len(), 3);
    }
}

/// More hits than a frame holds go out in frames of `BATCH`, then one of the rest: searched ranked or not, over one
/// folder, two or two drives, and listed.
#[test]
fn hits_past_a_frames_worth_go_in_frames_of_a_batch() {
    let entry = |dir: bool, parent: u64, name: String| RecordState {
        seq: 1,
        dir,
        attrs: if dir { 0x10 } else { 0x20 },
        modified: 2,
        names: vec![(parent, name.into())],
        ..Default::default()
    };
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
    tree.set_record(100, &entry(true, make_ref(ROOT, 5), "d".into()));
    tree.set_record(101, &entry(true, make_ref(ROOT, 5), "e".into()));
    tree.set_record(102, &entry(false, make_ref(101, 1), "x.txt".into()));
    for n in 0..u32::try_from(BATCH).unwrap() + 3 {
        tree.set_record(200 + n, &entry(false, make_ref(100, 1), format!("x{n}.txt")));
    }
    let mut other = Tree::default();
    other.set_record(100, &entry(false, make_ref(ROOT, 5), "x.txt".into()));
    let engine = Engine::with_trees([('T', tree), ('U', other)]);
    // How many hits each hit frame of an answer holds.
    let frames = |wire: &[u8]| {
        let mut reader = wire;
        let mut sizes = Vec::new();
        while let Some((kind, payload)) = proto::read_frame(&mut reader, proto::MAX_FRAME).unwrap() {
            if kind == FRAME_HITS {
                sizes.push(proto::decode_hits(&payload).unwrap().len());
            }
        }
        sizes
    };
    for (roots, rank, want) in [
        (&[r"T:\d"][..], false, &[BATCH, 3][..]),
        (&[r"T:\d"], true, &[BATCH, 3]),
        (&[r"T:\d", r"T:\e"], false, &[BATCH, 4]),
        (&[r"T:\d", r"T:\e"], true, &[BATCH, 4]),
        (&[r"T:\d", r"U:\"], false, &[BATCH, 3, 1]),
        (&[r"T:\d", r"U:\"], true, &[BATCH, 4]),
    ] {
        let mut request = search("x", false);
        request.roots = roots.iter().map(ToString::to_string).collect();
        request.matching.rank = rank;
        let mut wire = Vec::new();
        engine.search_until(&request, false, &mut wire, &|| false).unwrap();
        assert_eq!(frames(&wire), want, "{roots:?}, rank {rank}");
    }
    let mut wire = Vec::new();
    engine.list(br"T:\d", false, &mut wire).unwrap();
    assert_eq!(frames(&wire), [BATCH, 3]);
}

/// `T:\{A\Fi?le.txt, B\Bfile.txt, Fo?lder\one.txt, Fo?lder\{two.txt, three.txt}}`, where each `?` is another
/// unpaired surrogate, so the two folders' names differ only there. Also returns the three odd names.
fn odd_engine() -> (Arc<Engine>, [Wtf8Buf; 3]) {
    let odd = |text: &str, surrogate: u16| {
        let mut units: Vec<u16> = text.encode_utf16().collect();
        units.insert(2, surrogate);
        Wtf8Buf::from_wide(&units)
    };
    let names = [odd("File.txt", 0xD800), odd("Folder", 0xDC00), odd("Folder", 0xDC01)];
    let entry = |dir: bool, parent: u32, name: &Wtf8Buf, size: u64| RecordState {
        seq: 1,
        dir,
        attrs: if dir { 0x10 } else { 0x20 },
        modified: 2,
        size,
        names: vec![(make_ref(parent, if parent == ROOT { 5 } else { 1 }), name.clone())],
        ..Default::default()
    };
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
    tree.set_record(20, &entry(true, ROOT, &"A".into(), 0));
    tree.set_record(21, &entry(false, 20, &names[0], 5));
    tree.set_record(22, &entry(true, ROOT, &"B".into(), 0));
    tree.set_record(23, &entry(false, 22, &"Bfile.txt".into(), 7));
    tree.set_record(24, &entry(true, ROOT, &names[1], 0));
    tree.set_record(25, &entry(false, 24, &"one.txt".into(), 1));
    tree.set_record(26, &entry(true, ROOT, &names[2], 0));
    tree.set_record(27, &entry(false, 26, &"two.txt".into(), 2));
    tree.set_record(28, &entry(false, 26, &"three.txt".into(), 3));
    (Engine::with_tree('T', tree), names)
}

/// The path below `T:\` that `parts` make.
fn below_t(parts: &[&[u8]]) -> Vec<u8> {
    let mut path = b"T:".to_vec();
    for part in parts {
        path.push(b'\\');
        path.extend_from_slice(part);
    }
    path
}

/// The paths in an answer's hit frames, as the bytes sent, sorted.
fn sent_paths(wire: &[u8]) -> Vec<Vec<u8>> {
    let mut paths = Vec::new();
    let mut reader = wire;
    while let Some((kind, payload)) = proto::read_frame(&mut reader, proto::MAX_FRAME).unwrap() {
        let mut hits = &payload[..];
        while kind == FRAME_HITS && !hits.is_empty() {
            let len = usize::from(u16::from_le_bytes([hits[21], hits[22]]));
            paths.push(hits[23..23 + len].to_vec());
            hits = &hits[23 + len..];
        }
    }
    paths.sort();
    paths
}

/// Searches, listings and maps send a name that isn't valid Unicode as it is to an app that asks with `wtf8`, and
/// as UTF-8 with U+FFFD to one that doesn't. A folder named as the disk has it is told from a sibling whose name
/// differs only in an unpaired surrogate.
#[test]
fn names_that_arent_valid_unicode_are_sent_as_they_are_only_when_asked_for() {
    let (engine, [file, folder, sibling]) = odd_engine();
    let exact = vec![below_t(&[b"A", file.as_bytes()]), below_t(&[b"B", b"Bfile.txt"])];
    let lossy: Vec<Vec<u8>> = exact.iter().map(|p| wtf8::lossy(p).into_owned().into_bytes()).collect();
    let mut ranked = search("le.txt", false);
    ranked.matching.rank = true;
    let ranked_over_two = SearchRequest {
        roots: vec![r"T:\A".into(), r"T:\B".into()],
        ..ranked.clone()
    };
    for request in [search("le.txt", false), ranked, ranked_over_two] {
        for (wtf8, want) in [(true, &exact), (false, &lossy)] {
            let mut wire = Vec::new();
            engine.search_until(&request, wtf8, &mut wire, &|| false).unwrap();
            assert_eq!(&sent_paths(&wire), want, "{request:?}, wtf8: {wtf8}");
        }
    }

    let listed = |path: &[u8], wtf8: bool| {
        let mut wire = Vec::new();
        engine.list(path, wtf8, &mut wire).unwrap();
        sent_paths(&wire)
    };
    assert_eq!(listed(br"T:\A", true), [exact[0].clone()]);
    assert_eq!(listed(br"T:\A", false), [lossy[0].clone()]);
    let (in_folder, in_sibling) = (below_t(&[folder.as_bytes()]), below_t(&[sibling.as_bytes()]));
    assert_eq!(listed(&in_folder, true), [below_t(&[folder.as_bytes(), b"one.txt"])]);
    assert_eq!(
        listed(&in_sibling, true),
        [
            below_t(&[sibling.as_bytes(), b"three.txt"]),
            below_t(&[sibling.as_bytes(), b"two.txt"])
        ]
    );
    let sizes = engine.sizes(&in_sibling, true, false).unwrap();
    assert_eq!(
        (sizes.path.as_str(), sizes.total, sizes.files),
        ("T:\\Fo\u{FFFD}lder", 5, Some(2))
    );

    let mapped = |wtf8: bool| {
        let request = UsageRequest {
            path: r"T:\".into(),
            depth: 1,
            max_items: 100,
            since: None,
            on_disk: false,
        };
        let (payload, _, _) = engine.map(&request, wtf8).unwrap();
        let (mut names, mut nodes) = (Vec::new(), &payload[..]);
        while !nodes.is_empty() {
            let len = usize::from(u16::from_le_bytes([nodes[25], nodes[26]]));
            names.push(nodes[27..27 + len].to_vec());
            nodes = &nodes[27 + len..];
        }
        names.sort();
        names
    };
    let mut both = [folder.as_bytes().to_vec(), sibling.as_bytes().to_vec()];
    both.sort();
    assert_eq!(mapped(true), [&[][..], b"A", b"B", &both[0], &both[1]]);
    let text = "Fo\u{FFFD}lder".as_bytes();
    assert_eq!(mapped(false), [&[][..], b"A", b"B", text, text]);
}

/// A measurement, not a check (`--release -- --ignored --nocapture`): a search of 100,000 hits with its hits
/// and as a count, the service's side of it.
#[test]
#[ignore = "a timing measurement, not a check"]
fn measure_a_count_of_100_000_with_and_without_its_hits() {
    let entry = |dir: bool, parent: u64, name: String| RecordState {
        seq: 1,
        dir,
        attrs: if dir { 0x10 } else { 0x20 },
        modified: 2,
        names: vec![(parent, name.into())],
        ..Default::default()
    };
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
    tree.set_record(20, &entry(true, make_ref(ROOT, 5), "photos".into()));
    for n in 0..100_000u32 {
        tree.set_record(100 + n, &entry(false, make_ref(20, 1), format!("holiday-{n:06}.jpg")));
    }
    let engine = Engine::with_tree('T', tree);
    let mut request = search("holiday", false);
    request.max_results = Some(100_000);
    for count_only in [false, true] {
        request.answer.count_only = count_only;
        let mut wire = Vec::new();
        let started = Instant::now();
        for _ in 0..10 {
            wire.clear();
            engine.search_until(&request, false, &mut wire, &|| false).unwrap();
        }
        eprintln!(
            "count_only={count_only}: {:?} a search, {} bytes to send",
            started.elapsed() / 10,
            wire.len()
        );
    }
}

#[test]
fn a_tag_typed_wrong_finds_the_nearest_tag_only_when_fuzzy_and_says_so() {
    let engine = marked_engine();
    let mut request = search("tag:netpaln", false);
    let (hits, done) = ask(&engine, &request);
    assert_eq!((hits.len(), done), (0, (0, false, false)));
    request.matching.fuzzy = true;
    let (hits, done) = ask(&engine, &request);
    assert_eq!((by(&hits).len(), done), (2, (2, false, true)));
    request.query = "tag:netplan".into();
    let (hits, done) = ask(&engine, &request);
    assert_eq!((hits.len(), done), (2, (2, false, false)));
}

/// A snapshot whose names an older service saved with U+FFFD is set aside, so the drive is read again, but its
/// growth record is kept, as it is for a snapshot the journal no longer reaches.
#[test]
fn a_snapshot_with_lossy_names_is_set_aside_and_its_growth_kept() {
    let journal = Journal {
        id: 7,
        first_usn: 100,
        next_usn: 200,
    };
    let meta = Meta {
        volume_serial: 1,
        journal_id: 7,
        next_usn: 150,
        saved_at: 0,
        lossy_names: false,
    };
    let growth_kept = |meta: &Meta, serial| set_aside(meta, serial, &journal).map(|(_, kept)| kept);
    assert_eq!(growth_kept(&meta, 1), None);
    assert_eq!(growth_kept(&meta, 2), Some(false), "another drive");
    let lossy = Meta {
        lossy_names: true,
        ..meta
    };
    assert_eq!(growth_kept(&lossy, 1), Some(true));
    assert_eq!(growth_kept(&lossy, 2), Some(false), "another drive");
    let behind = Meta { next_usn: 50, ..meta };
    assert_eq!(growth_kept(&behind, 1), Some(true), "a journal that moved on");
}

#[test]
fn after_a_panic_the_snapshot_is_tried_and_then_the_whole_drive() {
    let engine = marked_engine();
    let slot = engine.slots.read().unwrap()[0].clone();
    let mut seen = Vec::new();
    engine.keep_following(&slot, Duration::ZERO, |rescan| {
        // Nothing after the second call may panic here, or this would never return.
        let mut tree = slot.tree.write().unwrap_or_else(PoisonError::into_inner);
        let error = slot.status.lock().unwrap_or_else(PoisonError::into_inner).error.clone();
        seen.push((rescan, slot.ready.load(Ordering::SeqCst), tree.stats().files, error));
        if seen.len() <= 2 {
            tree.recs.clear();
            panic!("on purpose, with the index half changed");
        }
        Ok(())
    });
    let error = Some("the index panicked (see service.log)".to_string());
    assert_eq!(
        seen,
        [
            (false, true, 6, None),
            (false, false, 0, error.clone()),
            (true, false, 0, error)
        ]
    );
    // Other work that panics is caught too.
    assert_eq!(engine.log.catch("a test", || 5), Some(5));
    assert_eq!(engine.log.catch("a test", || -> u32 { panic!("on purpose") }), None);
}

/// A retry starts from a default tree, but the growth record is saved state the next attempt can still use.
#[test]
fn a_failed_index_keeps_the_growth_record_for_the_retry() {
    let engine = marked_engine();
    let slot = engine.slots.read().unwrap()[0].clone();
    slot.tree.write().unwrap().growth.mark(0, 100);
    let mut calls = 0;
    engine.keep_following(&slot, Duration::ZERO, |_| {
        calls += 1;
        if calls == 1 { Err(Restart::Panicked) } else { Ok(()) }
    });
    assert!(
        slot.tree.read().unwrap().growth.tracking(),
        "the daily marks survived the failed index"
    );
}

/// A reset clears readiness and then the tree, under the tree's write lock. A query that already
/// found the drive ready must not read the cleared tree and say the folder is gone.
#[test]
fn a_query_that_waits_for_a_reset_sees_the_drive_as_not_ready() {
    for _ in 0..100 {
        let engine = marked_engine();
        let slot = engine.slots.read().unwrap_or_else(PoisonError::into_inner)[0].clone();
        // The reset is in progress: it holds the tree and has not cleared it yet.
        let mut reset = slot.tree.write().unwrap_or_else(PoisonError::into_inner);
        let barrier = Arc::new(Barrier::new(2));
        let query = {
            let engine = engine.clone();
            let barrier = barrier.clone();
            thread::spawn(move || {
                barrier.wait();
                engine.marks_in(r"T:\docs")
            })
        };
        barrier.wait();
        // A query that checks readiness before the lock may run its check here; one that checks
        // under the lock is still waiting for the reset to finish.
        thread::yield_now();
        slot.ready.store(false, Ordering::SeqCst);
        *reset = Tree::default();
        drop(reset);
        assert_eq!(
            query.join().unwrap().err(),
            Some(FolderError::DriveNotIndexed),
            "a query read a tree cleared after a reset"
        );
    }
}

#[test]
fn a_far_round_over_a_tree_with_nothing_far_takes_nothing_and_the_thread_ends_when_stopped() {
    let engine = marked_engine();
    let before = engine.marks(true, &[]);
    assert_eq!(engine.far_round(), 0);
    assert_eq!(engine.marks(true, &[]), before);
    let dir = marks_dir("far-thread");
    let started = Engine::start(dir.clone(), Some(vec![]), false);
    thread::sleep(Duration::from_millis(50));
    let at = Instant::now();
    started.stop();
    assert!(at.elapsed() < Duration::from_secs(5));
    crate::remove_test_files(&dir);
}

#[test]
fn the_old_tags_file_goes_and_one_that_cant_is_an_error() {
    let dir = marks_dir("stale-tags");
    let marks = dir.join("c.marks");
    write_marks(&marks, b"marks").unwrap();
    remove_stale_tags(&marks).unwrap();
    fs::write(dir.join("c.tags"), b"a\n").unwrap();
    remove_stale_tags(&marks).unwrap();
    assert!(!dir.join("c.tags").exists());
    assert_eq!(fs::read(&marks).unwrap(), b"marks");
    // A folder can't be removed as a file.
    fs::create_dir(dir.join("c.tags")).unwrap();
    assert!(remove_stale_tags(&marks).is_err());
    crate::remove_test_files(&dir);
}

#[test]
fn a_log_that_cant_be_opened_still_takes_lines() {
    let dir = marks_dir("no-log");
    let log = Log::open(&dir.join("missing").join("service.log"), false);
    log.line("nothing to write to");
    crate::remove_test_files(&dir);
}
