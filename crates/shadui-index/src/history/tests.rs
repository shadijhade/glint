use super::*;
use crate::tree::RecordState;
use crate::usn::REASON_CLOSE as CLOSE;
use std::fmt::Write as _;

const OLD: u32 = REASON_RENAME_OLD_NAME;
const NEW: u32 = REASON_RENAME_NEW_NAME;
const CREATE: u32 = REASON_FILE_CREATE;
const DELETE: u32 = REASON_FILE_DELETE | CLOSE;
const DIR: u32 = FILE_ATTRIBUTE_DIRECTORY;
const FILE: u32 = 0x20;

/// The snapshot the histories of these tests are saved beside.
const SAVED_WITH: Pair = Pair {
    next_usn: 4_096,
    saved_at: 1_700_000_000_000,
};

/// A journal record of record `file` (sequence number 1) in folder `parent`, at `ms`.
fn r(ms: i64, file: u32, parent: u32, reason: u32, attrs: u32, name: &str) -> UsnRecord {
    let reference = |n: u32| make_ref(n, if n == ROOT { 5 } else { 1 });
    UsnRecord {
        usn: ms,
        file: reference(file),
        parent: reference(parent),
        time: ms * 10_000 + 116_444_736_000_000_000,
        reason,
        attrs,
        name: name.into(),
    }
}

/// C:\Users\me\{Documents, Downloads}, C:\$Recycle.Bin\S-1-5-21-7
fn tree() -> Tree {
    let mut tree = Tree::default();
    tree.set_record(
        ROOT,
        &RecordState {
            seq: 5,
            dir: true,
            ..Default::default()
        },
    );
    let dir = |parent: u32, name: &str| RecordState {
        seq: 1,
        dir: true,
        names: vec![(make_ref(parent, if parent == ROOT { 5 } else { 1 }), name.into())],
        ..Default::default()
    };
    tree.set_record(20, &dir(ROOT, "Users"));
    tree.set_record(21, &dir(20, "me"));
    tree.set_record(22, &dir(21, "Documents"));
    tree.set_record(23, &dir(21, "Downloads"));
    tree.set_record(30, &dir(ROOT, "$Recycle.Bin"));
    tree.set_record(31, &dir(30, "S-1-5-21-7"));
    tree
}

fn feed(history: &mut History, tree: &Tree, records: &[UsnRecord]) {
    let mut paths = Paths::new(tree, 'C');
    paths.learn(records);
    history.feed(records, &mut paths);
}

fn told(history: &History) -> Vec<String> {
    history
        .events
        .iter()
        .map(|e| {
            let mut line = format!("{:?} {}", e.kind, e.path);
            if let Some(to) = &e.to {
                let _ = write!(line, " → {to}");
            }
            if let Some(was) = &e.was {
                let _ = write!(line, " (was {was})");
            }
            if e.items > 0 {
                let _ = write!(line, " +{}", e.items);
            }
            line
        })
        .collect()
}

#[test]
fn tells_renames_moves_and_the_recycle_bin() {
    let tree = tree();
    let mut history = History::default();
    feed(
        &mut history,
        &tree,
        &[
            // Renamed in place, and the rename's reason on the file's next records.
            r(1_000, 100, 22, OLD, FILE, "a.txt"),
            r(1_001, 100, 22, NEW, FILE, "b.txt"),
            r(1_002, 100, 22, NEW | CLOSE, FILE, "b.txt"),
            // Moved to another folder.
            r(2_000, 101, 23, OLD, FILE, "c.pdf"),
            r(2_001, 101, 22, NEW | CLOSE, FILE, "c.pdf"),
            // Put in the Recycle Bin (with its $I record beside it), then restored.
            r(3_000, 102, 22, OLD, FILE, "d.jpg"),
            r(3_001, 102, 31, NEW | CLOSE, FILE, "$RAB12.jpg"),
            r(3_002, 103, 31, CREATE | CLOSE, FILE, "$IAB12.jpg"),
            r(4_000, 102, 31, OLD, FILE, "$RAB12.jpg"),
            r(4_001, 102, 22, NEW | CLOSE, FILE, "d.jpg"),
            // Recycled, then the bin emptied.
            r(5_000, 104, 23, OLD, FILE, "e.txt"),
            r(5_001, 104, 31, NEW | CLOSE, FILE, "$RCD34.txt"),
            r(6_000, 104, 31, DELETE, FILE, "$RCD34.txt"),
            r(6_001, 105, 31, DELETE, FILE, "$ICD34.txt"),
        ],
    );
    let bin = r"C:\$Recycle.Bin\S-1-5-21-7";
    assert_eq!(
        told(&history),
        [
            r"Renamed C:\Users\me\Documents\a.txt → C:\Users\me\Documents\b.txt".to_string(),
            r"Moved C:\Users\me\Downloads\c.pdf → C:\Users\me\Documents\c.pdf".to_string(),
            format!(r"Recycled C:\Users\me\Documents\d.jpg → {bin}\$RAB12.jpg"),
            format!(r"Restored {bin}\$RAB12.jpg → C:\Users\me\Documents\d.jpg (was C:\Users\me\Documents\d.jpg)"),
            format!(r"Recycled C:\Users\me\Downloads\e.txt → {bin}\$RCD34.txt"),
            format!(r"Emptied {bin}\$RCD34.txt (was C:\Users\me\Downloads\e.txt)"),
        ]
    );
    assert_eq!(
        (history.events[0].file, history.events[0].time),
        (make_ref(100, 1), 1_001)
    );
}

/// On ReFS, reading the drive again gives the index's numbers out anew: a record of the file that took a number
/// isn't taken for the file that had it before.
#[test]
fn a_refs_drive_read_again_pairs_no_record_with_a_file_from_before() {
    let tree = tree();
    let mut history = History::default();
    feed(
        &mut history,
        &tree,
        &[
            r(1_000, 102, 22, OLD, FILE, "d.jpg"),
            r(1_001, 102, 31, NEW | CLOSE, FILE, "$RAB12.jpg"),
            // The first half of a rename, whose second half the journal didn't keep.
            r(2_000, 103, 22, OLD, FILE, "e.txt"),
            r(3_000, 104, 22, CREATE | CLOSE, FILE, "f.txt"),
        ],
    );
    history.forget_files();
    assert_eq!(history.events.iter().map(|e| e.file).collect::<Vec<_>>(), [0]);
    // 102, 103 and 104 are other files' now.
    feed(
        &mut history,
        &tree,
        &[
            r(4_000, 102, 31, DELETE, FILE, "$RXY99.jpg"),
            r(4_001, 103, 23, NEW | CLOSE, FILE, "g.txt"),
            r(4_002, 104, 22, DELETE, FILE, "h.txt"),
        ],
    );
    let bin = r"C:\$Recycle.Bin\S-1-5-21-7";
    assert_eq!(
        told(&history),
        [
            format!(r"Recycled C:\Users\me\Documents\d.jpg → {bin}\$RAB12.jpg"),
            format!(r"Emptied {bin}\$RXY99.jpg"),
            r"Deleted C:\Users\me\Documents\h.txt".to_string(),
        ]
    );
}

/// A history whose one event (a file recycled) names its file, `make_ref(102, 1)`.
fn recycled() -> History {
    let mut history = History::default();
    feed(
        &mut history,
        &tree(),
        &[
            r(1_000, 102, 22, OLD, FILE, "d.jpg"),
            r(1_001, 102, 31, NEW | CLOSE, FILE, "$RAB12.jpg"),
        ],
    );
    history
}

fn files(history: &History) -> Vec<u64> {
    history.events.iter().map(|e| e.file).collect()
}

/// A history read back keeps its file references for the snapshot saved beside it alone, and once. A restart after a
/// failure loads that snapshot again, and on ReFS the numbers given out since it was saved are given out anew.
#[test]
fn file_references_are_kept_only_with_the_snapshot_saved_beside_them_and_only_once() {
    let saved = encode(&recycled(), SAVED_WITH);
    let mut history = decode(&saved).unwrap();
    history.keep_files_with(SAVED_WITH);
    assert_eq!(files(&history), [make_ref(102, 1)]);
    history.keep_files_with(SAVED_WITH);
    assert_eq!(files(&history), [0]);
    // Another snapshot, such as one saved after the history's save failed.
    let mut history = decode(&saved).unwrap();
    history.keep_files_with(Pair {
        saved_at: SAVED_WITH.saved_at + 1,
        ..SAVED_WITH
    });
    assert_eq!(files(&history), [0]);
    // One that was never saved.
    let mut history = recycled();
    history.keep_files_with(SAVED_WITH);
    assert_eq!(files(&history), [0]);
}

/// The form before named no snapshot. It still reads, and on ReFS its file references are forgotten, as no snapshot
/// can be told to go with them.
#[test]
fn a_history_in_the_form_before_still_reads() {
    let saved = encode(&recycled(), SAVED_WITH);
    // Form 1, without the snapshot (after the journal's next USN), and its own checksum.
    let mut old = [
        &saved[..8],
        &1u32.to_le_bytes(),
        &saved[12..32],
        &saved[48..saved.len() - 8],
    ]
    .concat();
    let mut sum = Checksum::default();
    sum.update(&old);
    old.extend_from_slice(&sum.finish().to_le_bytes());
    let mut history = decode(&old).unwrap();
    assert_eq!((history.saved_with, history.events.clone()), (None, recycled().events));
    history.keep_files_with(SAVED_WITH);
    assert_eq!(files(&history), [0]);
    let mut later = saved.clone();
    later[8..12].copy_from_slice(&3u32.to_le_bytes());
    assert!(matches!(decode(&later), Err(LoadError::Format)));
}

#[test]
fn leaves_out_what_programs_do_with_their_own_files() {
    let tree = tree();
    let mut history = History::default();
    feed(
        &mut history,
        &tree,
        &[
            // Deleted for good: told.
            r(1_000, 110, 22, DELETE, FILE, "old.log"),
            // A folder deleted with what was in it: one event, counting them.
            r(2_000, 121, 120, DELETE, FILE, "x.rs"),
            r(2_001, 122, 120, DELETE, FILE, "y.rs"),
            r(2_002, 120, 22, DELETE, DIR, "Project"),
            // Made and gone again: a scratch file.
            r(3_000, 130, 22, CREATE, FILE, "draft.txt"),
            r(4_000, 130, 22, DELETE | CREATE, FILE, "draft.txt"),
            // Office's owner file, and a temporary one.
            r(5_000, 131, 22, DELETE, FILE, "~$report.docx"),
            r(5_001, 132, 22, DELETE, FILE | FILE_ATTRIBUTE_TEMPORARY, "data.bin"),
            // A save: the old file deleted, and a scratch file renamed to its name at once.
            r(6_000, 140, 22, DELETE, FILE, "report.docx"),
            r(6_001, 141, 22, OLD, FILE, "~WRL0001.tmp"),
            r(6_002, 141, 22, NEW | CLOSE, FILE, "report.docx"),
            // A new folder getting its name.
            r(8_000, 160, 22, CREATE | CLOSE, DIR, "New folder"),
            r(8_001, 160, 22, OLD, DIR, "New folder"),
            r(8_002, 160, 22, NEW | CLOSE, DIR, "Photos"),
        ],
    );
    assert_eq!(
        told(&history),
        [
            r"Deleted C:\Users\me\Documents\old.log",
            r"Deleted C:\Users\me\Documents\Project +2"
        ]
    );
    assert!(history.events[1].dir);
    // AppData, Windows', caches, packages and Git's: left out; a folder of one's own named Temp isn't.
    for path in [
        r"C:\Users\me\AppData\Local\x.dat",
        r"C:\Windows\Temp\a.etl",
        r"C:\Users\me\Documents\node_modules\a.js",
        r"C:\src\.git\objects\ab\cd",
        r"C:\x\Cache\f_0001",
    ] {
        assert!(noise(path), "{path}");
    }
    for path in [
        r"C:\Users\me\Documents\Temp",
        r"C:\Users\me\Desktop\notes.txt",
        r"D:\Photos\cache.jpg",
    ] {
        assert!(!noise(path), "{path}");
    }
}

#[test]
fn a_folder_deleted_while_open_is_moved_aside_first() {
    // As a real journal tells PowerShell's Remove-Item -Recurse: what's in a folder is deleted,
    // then the folder (still open) is moved into $Extend\$Deleted, and deleted there once closed.
    let mut tree = tree();
    let dir = |parent: u32, name: &str| RecordState {
        seq: 1,
        dir: true,
        names: vec![(make_ref(parent, 1), name.into())],
        ..Default::default()
    };
    tree.set_record(29, &dir(u32::try_from(EXTEND).unwrap(), "$Deleted"));
    tree.set_record(40, &dir(22, "Proj"));
    tree.set_record(41, &dir(40, "src"));
    let mut history = History::default();
    feed(
        &mut history,
        &tree,
        &[
            r(1_000, 50, 41, DELETE, FILE, "f1.rs"),
            r(1_001, 51, 41, DELETE, FILE, "f2.rs"),
            r(1_002, 41, 40, OLD, DIR, "src"),
            r(1_003, 41, 29, NEW, DIR, "$DeleteA1B2"),
            r(1_004, 52, 40, DELETE, FILE, "README.md"),
            r(1_005, 40, 22, OLD, DIR, "Proj"),
            r(1_006, 40, 29, NEW, DIR, "$DeleteC3D4"),
            r(1_007, 40, 29, DELETE | NEW, DIR, "$DeleteC3D4"),
            r(1_008, 41, 29, DELETE | NEW, DIR, "$DeleteA1B2"),
        ],
    );
    assert_eq!(told(&history), [r"Deleted C:\Users\me\Documents\Proj +4"]);
    assert!(set_aside(r"C:\$Extend\$Deleted\x") && !set_aside(r"C:\$Extend\x") && !set_aside(r"C:\Users\$Deleted"));
}

#[test]
fn names_folders_as_they_were_at_each_change() {
    let mut tree = tree();
    let mut history = History::default();
    // Documents is renamed Docs between two deletes in it.
    let records = [
        r(1_000, 170, 22, DELETE, FILE, "a.txt"),
        r(1_001, 22, 21, OLD, DIR, "Documents"),
        r(1_002, 22, 21, NEW | CLOSE, DIR, "Docs"),
        r(1_003, 171, 22, DELETE, FILE, "b.txt"),
    ];
    feed(&mut history, &tree, &records);
    let expected = [
        r"Deleted C:\Users\me\Documents\a.txt",
        r"Renamed C:\Users\me\Documents → C:\Users\me\Docs",
        r"Deleted C:\Users\me\Docs\b.txt",
    ];
    assert_eq!(told(&history), expected);
    // Read later, when the index already has the new name: the records still tell the old one.
    tree.set_record(
        22,
        &RecordState {
            seq: 1,
            dir: true,
            names: vec![(make_ref(21, 1), "Docs".into())],
            ..Default::default()
        },
    );
    let mut later = History::default();
    feed(&mut later, &tree, &records);
    assert_eq!(told(&later), expected);
    // A folder in neither: nothing to say where it was.
    let mut unknown = History::default();
    feed(&mut unknown, &tree, &[r(1_000, 180, 999, DELETE, FILE, "lost.txt")]);
    assert!(unknown.is_empty());
}

#[test]
fn counts_a_burst_of_deletes_past_its_first() {
    let tree = tree();
    let mut history = History::default();
    let records: Vec<UsnRecord> = (0..60)
        .map(|i| {
            r(
                1_000 + i * 100,
                200 + u32::try_from(i).unwrap(),
                23,
                DELETE,
                FILE,
                &format!("f{i}.bin"),
            )
        })
        .collect();
    feed(&mut history, &tree, &records);
    assert_eq!(history.len(), 51);
    assert_eq!(told(&history).last().unwrap(), r"Deleted C:\Users\me\Downloads +10");
    assert!(history.events[50].burst);
    // Half a minute later, a new burst: listed again.
    feed(&mut history, &tree, &[r(100_000, 300, 23, DELETE, FILE, "later.bin")]);
    assert_eq!(
        told(&history).last().unwrap(),
        r"Deleted C:\Users\me\Downloads\later.bin"
    );
    // The folder deleted after all: everything in it folds into it.
    feed(&mut history, &tree, &[r(101_000, 23, 21, DELETE, DIR, "Downloads")]);
    assert_eq!(told(&history), [r"Deleted C:\Users\me\Downloads +61"]);
}

#[test]
fn finds_keeps_and_saves() {
    let tree = tree();
    let mut history = History {
        journal: 7,
        next_usn: 99,
        ..Default::default()
    };
    feed(
        &mut history,
        &tree,
        &[
            r(1_000, 100, 22, OLD, FILE, "Été.txt"),
            r(1_001, 100, 22, NEW | CLOSE, FILE, "summer.txt"),
            r(2_000, 101, 22, DELETE, FILE, "report.pdf"),
            r(3_000, 102, 23, DELETE, FILE, "setup.exe"),
        ],
    );
    let paths = |(found, limited): (Vec<&Event>, bool)| {
        (
            found.iter().map(|e| name_of(&e.path).to_string()).collect::<Vec<_>>(),
            limited,
        )
    };
    assert_eq!(
        paths(history.find("", 0, 10)),
        (
            vec!["setup.exe".to_string(), "report.pdf".into(), "Été.txt".into()],
            false
        )
    );
    assert_eq!(paths(history.find("été", 0, 10)), (vec!["Été.txt".to_string()], false));
    assert_eq!(
        paths(history.find("SUMMER", 0, 10)),
        (vec!["Été.txt".to_string()], false)
    );
    assert_eq!(
        paths(history.find("documents", 0, 1)),
        (vec!["report.pdf".to_string()], true)
    );
    assert_eq!(
        paths(history.find("", 2_500, 10)),
        (vec!["setup.exe".to_string()], false)
    );

    let dir = std::env::temp_dir().join(format!("shadui-index-history-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let file = dir.join("C.hist");
    write_encoded(&file, &encode(&history, SAVED_WITH)).unwrap();
    let back = load(&file).unwrap();
    assert_eq!(
        (
            back.journal,
            back.next_usn,
            back.events.clone(),
            back.bytes,
            back.saved_with
        ),
        (7, 99, history.events.clone(), history.bytes, Some(SAVED_WITH))
    );
    let mut bytes = fs::read(&file).unwrap();
    bytes[60] ^= 1;
    assert!(matches!(decode(&bytes), Err(LoadError::Checksum)));
    assert!(decode(&bytes[..30]).is_err());
    fs::remove_dir_all(&dir).unwrap();

    // Kept 30 days.
    feed(
        &mut history,
        &tree,
        &[r(KEEP_MS + 2_500, 103, 22, DELETE, FILE, "new.txt")],
    );
    assert_eq!(paths(history.find("", 0, 10)).0, ["new.txt", "setup.exe"]);
}
