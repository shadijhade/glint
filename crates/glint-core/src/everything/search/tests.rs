//! Searches against a stand-in.

use super::super::stand_in::{Known, Reply, StandIn, World, put_text};
use super::*;
use crate::testing::Scratch;
use std::fs;
use std::time::Instant;

/// What a stand-in says in the place of an answer of Everything's.
type Instead = fn(u32, &[u8]) -> Option<Reply>;

/// A folder with files in it, which are also what a stand-in knows.
struct Place {
    scratch: Scratch,
    real: String,
    files: Vec<Known>,
}

impl Place {
    fn new(name: &str, files: &[&str]) -> Self {
        let scratch = Scratch::new(name);
        let real = real_path(scratch.path().to_str().unwrap()).unwrap();
        let mut place = Self {
            scratch,
            real: real.clone(),
            files: vec![Self::known(real, true)],
        };
        for file in files {
            place.add(file);
        }
        place
    }

    fn known(path: String, dir: bool) -> Known {
        Known {
            path,
            dir,
            size: 10,
            modified: 133_500_000_000_000_000,
            attrs: 0,
        }
    }

    /// Makes the file `below`, and the folders it is in.
    fn add(&mut self, below: &str) {
        let mut folder = self.real.clone();
        for name in below.split('\\').rev().skip(1).collect::<Vec<_>>().into_iter().rev() {
            folder = format!("{folder}\\{name}");
            if fs::create_dir(&folder).is_ok() {
                self.files.push(Self::known(folder.clone(), true));
            }
        }
        let path = format!("{}\\{below}", self.real);
        fs::write(&path, [0; 10]).unwrap();
        self.files.push(Self::known(path, false));
    }

    fn root(&self) -> String {
        self.scratch.path().to_str().unwrap().to_owned()
    }

    fn world(&self) -> World {
        World {
            files: self.files.clone(),
            ..World::default()
        }
    }
}

const ALL: Wanted<'static> = Wanted {
    hidden: false,
    exclude: &[],
    most: None,
    best: false,
};

/// What a search told: what it skipped at the beginning, what it found, and how it ended.
struct Told {
    began: Option<Vec<String>>,
    found: Vec<Entry>,
    ended: Result<Option<Answered>, Failure>,
}

impl Told {
    /// The paths below `root`, in order.
    fn below(&self, root: &str) -> Vec<String> {
        let below = |entry: &Entry| {
            let path = entry.path.as_ref().unwrap().to_str().unwrap();
            path.strip_prefix(root).unwrap().trim_start_matches('\\').to_owned()
        };
        self.found.iter().map(below).collect()
    }
}

fn run(stand_in: &StandIn, roots: &[String], query: &str, wanted: Wanted<'_>) -> Told {
    ask(&stand_in.door, roots, query, wanted)
}

fn ask(door: &Door, roots: &[String], query: &str, wanted: Wanted<'_>) -> Told {
    let (mut began, mut found) = (None, Vec::new());
    let ended = search_behind(
        door,
        roots,
        query,
        wanted,
        &AtomicBool::new(false),
        &mut |skipped| began = Some(skipped.to_vec()),
        &mut |entry| found.push(entry),
    );
    Told { began, found, ended }
}

const FILES: [&str; 5] = [
    "Report 2026.pdf",
    r"Work\report.txt",
    r"Work\Reports\one.txt",
    r"Work\Fotos\İstanbul report.jpg",
    r"Notes\отчёт.TXT",
];

/// Queries, and what each finds among [`FILES`] without Everything.
const QUERIES: [(&str, &[&str]); 11] = [
    (
        "report",
        &[
            "Report 2026.pdf",
            r"Work\Reports",
            r"Work\report.txt",
            r"Work\Fotos\İstanbul report.jpg",
        ],
    ),
    ("REPORT 2026", &["Report 2026.pdf"]),
    (
        "report ext:pdf;jpg",
        &["Report 2026.pdf", r"Work\Fotos\İstanbul report.jpg"],
    ),
    (
        "*.txt",
        &[r"Work\report.txt", r"Work\Reports\one.txt", r"Notes\отчёт.TXT"],
    ),
    ("rep*t.txt", &[r"Work\report.txt"]),
    ("folder: report", &[r"Work\Reports"]),
    ("ОТЧЁТ", &[r"Notes\отчёт.TXT"]),
    // As in Glint's index: the dot and the i are one letter.
    ("istanbul", &[r"Work\Fotos\İstanbul report.jpg"]),
    (r"work\reports", &[r"Work\Reports", r"Work\Reports\one.txt"]),
    ("path:fotos", &[r"Work\Fotos", r"Work\Fotos\İstanbul report.jpg"]),
    ("size:>1kb", &[]),
];

/// What `told` found below `root`, and what was expected, both by name.
fn by_name(told: &Told, root: &str, expected: &[&str]) -> (Vec<String>, Vec<String>) {
    let mut found = told.below(root);
    let mut expected: Vec<String> = expected.iter().map(ToString::to_string).collect();
    found.sort();
    expected.sort();
    (found, expected)
}

#[test]
fn a_query_finds_what_it_finds_without_everything() {
    let place = Place::new("everything-find", &FILES);
    let root = place.root();
    // Small enough that every result comes in more than one message.
    let stand_in = StandIn::start(World {
        piece: 7,
        ..place.world()
    });
    // The stand-in's files are old.
    for (query, expected) in QUERIES.into_iter().chain([("dm:<1h", &[][..])]) {
        let told = run(&stand_in, std::slice::from_ref(&root), query, ALL);
        let (found, expected) = by_name(&told, &root, expected);
        assert_eq!(found, expected, "{query}");
        assert_eq!(told.began, Some(Vec::new()), "{query}");
        assert_eq!(told.ended.unwrap(), Some(Answered::default()), "{query}");
    }
}

/// The same of an Everything that runs on this PC and indexes the drive of the temporary folder: for Windows Sandbox.
/// `GLINT_EVERYTHING_NOT` has folders that it doesn't index, parted by `;`, which have to be left to others. Prints all
/// that it says before it fails.
#[test]
#[ignore = "asks the Everything that runs on this PC"]
fn the_everything_that_runs_finds_the_same() {
    let door = Door::of_this_session();
    let place = Place::new("everything-real", &FILES);
    let root = place.root();
    println!("it is {:?}", super::super::info(&door));
    let began = Instant::now();
    let knows = || ask(&door, std::slice::from_ref(&root), "one.txt", ALL).found.len() == 1;
    while !knows() && began.elapsed().as_secs() < 30 {
        std::thread::sleep(TICK);
    }
    println!("it knew the new files after {:?}", began.elapsed());
    let mut wrong = Vec::new();
    for (query, expected) in QUERIES {
        let told = ask(&door, std::slice::from_ref(&root), query, ALL);
        let (found, expected) = by_name(&told, &root, expected);
        println!("{query}: {found:?}, {:?}", told.ended);
        if found != expected {
            wrong.push((query, expected));
        }
    }
    let unknown = std::env::var("GLINT_EVERYTHING_NOT").unwrap_or_default();
    for folder in unknown.split(';').filter(|folder| !folder.is_empty()) {
        let told = ask(&door, &[folder.to_owned()], "a", ALL);
        let sizes = super::super::sizes_behind(&door, folder);
        println!("{folder}: {:?}, {} found, {sizes:?}", told.began, told.found.len());
        if told.began.is_some() || sizes.is_some() {
            wrong.push(("a", vec![folder.to_owned()]));
        }
    }
    let sizes = super::super::sizes_behind(&door, &root);
    println!("sizes: {sizes:?}");
    assert_eq!(wrong, []);
    let sizes = sizes.expect("it knows them");
    assert_eq!((sizes.total, sizes.folders.len()), (50, 2));
}

#[test]
fn an_entry_says_what_the_file_is() {
    let mut place = Place::new("everything-entry", &["song.mp3"]);
    place.files.last_mut().unwrap().attrs = 0x20;
    let root = place.root();
    let one = |indexed: Vec<u32>| {
        let stand_in = StandIn::start(World {
            indexed,
            ..place.world()
        });
        let mut told = run(&stand_in, std::slice::from_ref(&root), "song", ALL);
        assert_eq!(told.found.len(), 1);
        told.found.remove(0)
    };
    // Everything's time for it isn't the disk's, which is when the test made it.
    let entry = one(vec![2, 5, 8]);
    assert_eq!(
        (entry.name.to_str(), entry.dir, entry.size),
        (Some("song.mp3"), false, 10)
    );
    assert_eq!((entry.modified, entry.attrs), (1_705_526_400_000, 0x20));
    // What isn't in Everything's index is read from the file.
    let there = stat(&place.scratch.path().join("song.mp3")).unwrap();
    let entry = one(Vec::new());
    assert_eq!(
        (entry.size, entry.modified, entry.attrs),
        (10, there.modified, there.attrs)
    );
}

#[test]
fn what_is_hidden_or_excluded_stays_out() {
    let place = Place::new(
        "everything-hidden",
        &[
            "a.txt",
            r"Secret\deep\a.txt",
            r"node_modules\pack\a.txt",
            r"Work\build\out\a.txt",
            r".git\a.txt",
        ],
    );
    let hide = std::process::Command::new("attrib")
        .arg("+h")
        .arg(place.scratch.path().join("Secret"))
        .status()
        .unwrap();
    assert!(hide.success());
    let root = place.root();
    let exclude = ["node_modules".to_owned(), r"work\build".to_owned()];
    // Whether or not Everything has the attributes in its index.
    for indexed in [vec![2, 5, 8], vec![2, 5]] {
        let stand_in = StandIn::start(World {
            indexed,
            ..place.world()
        });
        let found = |wanted| {
            let mut found = run(&stand_in, std::slice::from_ref(&root), "a.txt", wanted).below(&root);
            found.sort();
            found
        };
        assert_eq!(
            found(Wanted {
                exclude: &exclude,
                ..ALL
            }),
            ["a.txt"]
        );
        let hidden = Wanted {
            hidden: true,
            exclude: &exclude,
            ..ALL
        };
        assert_eq!(found(hidden), [r".git\a.txt", r"Secret\deep\a.txt", "a.txt"]);
    }
    // A hidden folder that is searched itself is searched.
    let secret = format!(r"{root}\Secret");
    let stand_in = StandIn::start(place.world());
    assert_eq!(
        run(&stand_in, std::slice::from_ref(&secret), "a", ALL).below(&secret),
        [r"deep\a.txt"]
    );
}

#[test]
fn the_best_come_first_and_the_rest_is_said_to_be_there() {
    let place = Place::new(
        "everything-best",
        &[
            r"Work\my notes.txt",
            "unnoted.txt",
            r"Work\Deep\notes.txt",
            "notes.txt",
            "notes of May.txt",
        ],
    );
    let root = place.root();
    let stand_in = StandIn::start(place.world());
    let best = |most| {
        let wanted = Wanted {
            most: Some(most),
            best: true,
            ..ALL
        };
        let told = run(&stand_in, std::slice::from_ref(&root), "note", wanted);
        (told.below(&root), told.ended.unwrap().unwrap().limited)
    };
    let all = [
        "notes.txt",
        "notes of May.txt",
        r"Work\Deep\notes.txt",
        r"Work\my notes.txt",
        "unnoted.txt",
    ];
    assert_eq!(best(9), (all.map(str::to_owned).to_vec(), false));
    assert!(!best(5).1);
    assert_eq!(best(2), (all[..2].iter().map(|&name| name.to_owned()).collect(), true));
    // Enough are found that most are let go of on the way.
    let told = run(
        &stand_in,
        std::slice::from_ref(&root),
        "note",
        Wanted { most: Some(3), ..ALL },
    );
    assert_eq!((told.found.len(), told.ended.unwrap().unwrap().limited), (3, true));
}

#[test]
fn folders_it_doesnt_know_are_left_to_others() {
    let place = Place::new("everything-known", &["a.txt"]);
    let other = Scratch::new("everything-unknown");
    let (root, unknown) = (place.root(), other.path().to_str().unwrap().to_owned());
    let stand_in = StandIn::start(place.world());
    let told = run(&stand_in, &[unknown.clone(), root.clone()], "a", ALL);
    assert_eq!(told.began, Some(vec![unknown.clone()]));
    assert_eq!(told.below(&root), ["a.txt"]);
    assert_eq!(told.ended.unwrap().unwrap().skipped, std::slice::from_ref(&unknown));
    // It knows none, or it can't answer what is asked.
    for (root, query) in [(&unknown, "a"), (&root, "tag:work"), (&root, "size:huge")] {
        let told = run(&stand_in, std::slice::from_ref(root), query, ALL);
        assert!(told.began.is_none() && matches!(told.ended, Ok(None)), "{query}");
    }
}

#[test]
fn a_linked_folder_is_searched_where_it_leads() {
    let place = Place::new("everything-linked", &[r"Work\a.txt"]);
    let links = Scratch::new("everything-links");
    let link = links.path().join("Linked");
    let made = std::process::Command::new("cmd")
        .args(["/d", "/c", "mklink", "/j"])
        .args([&link, place.scratch.path()])
        .output()
        .unwrap();
    assert!(made.status.success());
    let link = link.to_str().unwrap().to_owned();
    let stand_in = StandIn::start(place.world());
    let told = run(&stand_in, std::slice::from_ref(&link), "a.txt", ALL);
    assert_eq!(told.below(&link), [r"Work\a.txt"], "written as below the link");
}

#[test]
fn one_that_isnt_ready_or_fails_at_once_leaves_all_to_others() {
    let place = Place::new("everything-unready", &["a.txt"]);
    let answers: [Instead; 5] = [
        |ask, _| (ask == 8).then(|| Reply::Say(vec![(200, vec![0; 4])])),
        |ask, _| (ask == 8).then_some(Reply::Silence),
        |ask, _| (ask == 19).then(|| Reply::Say(vec![(500, Vec::new())])),
        |ask, _| (ask == 19).then(|| Reply::Break(Vec::new())),
        // More than any answer has.
        |ask, _| (ask == 19).then(|| Reply::Raw([200_u32, u32::MAX].map(u32::to_le_bytes).concat())),
    ];
    for (number, instead) in answers.into_iter().enumerate() {
        let stand_in = StandIn::start(World {
            instead,
            ..place.world()
        });
        let told = run(&stand_in, &[place.root()], "a", ALL);
        assert!(told.began.is_none() && matches!(told.ended, Ok(None)), "{number}");
    }
}

#[test]
fn one_that_stops_in_the_middle_fails() {
    /// The head of an answer with two results that have only paths, and one of them.
    fn begun(second: &[u8]) -> Vec<u8> {
        let mut out = 0x4000_u32.to_le_bytes().to_vec();
        for number in [0_u64, 2, 0, 2] {
            out.extend(number.to_le_bytes());
        }
        out.extend([0, 1]);
        out.extend(240_u32.to_le_bytes());
        out.extend([0, 0, 0, 0, 10, 0]);
        put_text(&mut out, r"C:\elsewhere\a.txt");
        out.extend(second);
        out
    }
    type Answer = (Instead, fn(&Failure) -> bool);

    let place = Place::new("everything-stops", &["a.txt"]);
    let answers: [Answer; 6] = [
        (
            |ask, _| (ask == 7).then_some(Reply::Silence),
            |failure| matches!(failure, Failure::Silent),
        ),
        (
            |ask, _| (ask == 7).then(|| Reply::Break(vec![(100, begun(&[]))])),
            |failure| matches!(failure, Failure::Broken(_)),
        ),
        (
            |ask, _| (ask == 7).then(|| Reply::Say(vec![(100, begun(&[])), (401, Vec::new())])),
            |failure| matches!(failure, Failure::Refused(401)),
        ),
        // It ends before all have come.
        (
            |ask, _| (ask == 7).then(|| Reply::Say(vec![(200, begun(&[]))])),
            |failure| matches!(failure, Failure::Garbled),
        ),
        // A path that is longer than any.
        (
            |ask, _| (ask == 7).then(|| Reply::Say(vec![(100, begun(&[0, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0]))])),
            |failure| matches!(failure, Failure::Garbled),
        ),
        // Something that wasn't asked for.
        (
            |ask, _| (ask == 7).then(|| Reply::Say(vec![(200, vec![0xee; 200])])),
            |failure| matches!(failure, Failure::Garbled),
        ),
    ];
    for (number, (instead, is_expected)) in answers.into_iter().enumerate() {
        let stand_in = StandIn::start(World {
            instead,
            indexed: Vec::new(),
            ..place.world()
        });
        let told = run(&stand_in, &[place.root()], "a", ALL);
        assert!(told.began.is_some() && told.found.is_empty(), "{number}");
        let failure = told.ended.unwrap_err();
        assert!(is_expected(&failure), "{number}: {failure:?}");
    }
}

#[test]
fn a_search_that_nobody_waits_for_ends_at_once() {
    let place = Place::new("everything-stopped", &["a.txt"]);
    let stand_in = StandIn::start(World {
        instead: |ask, _| (ask == 7).then_some(Reply::Silence),
        ..place.world()
    });
    let (stop, began) = (AtomicBool::new(false), Instant::now());
    let ended = search_behind(
        &stand_in.door,
        &[place.root()],
        "a",
        ALL,
        &stop,
        &mut |_| stop.store(true, Ordering::SeqCst),
        &mut |_| {},
    );
    assert!(matches!(ended, Ok(None)));
    // Before it would have given up by itself.
    assert!(began.elapsed() < Duration::from_millis(350), "{:?}", began.elapsed());
}

#[test]
fn only_paths_below_the_folder_are_believed() {
    for (path, expected) in [
        (r"D:\Docs\a.txt", Some("a.txt")),
        (r"d:\DOCS\Work\a.txt", Some(r"Work\a.txt")),
        (r"D:\Docs", None),
        (r"D:\Docs\", None),
        (r"D:\Docs2\a.txt", None),
        (r"C:\Windows\a.txt", None),
        (r"D:\Docs\..\a.txt", None),
        (r"D:\Docs\.\a.txt", None),
        (r"D:\Docs\\a.txt", None),
        (r"D:\Docs\a.txt:hidden", None),
        (r"D:\Docs\Work/a.txt", None),
        ("D:\\Docs\\a\0.txt", None),
        ("D:\\Döcs\\a.txt", None),
        ("", None),
    ] {
        assert_eq!(below(r"D:\Docs", path), expected, "{path}");
    }
    assert_eq!(below("D:", r"D:\a.txt"), Some("a.txt"));
}

#[test]
fn everything_is_asked_for_no_less_than_the_query_wants() {
    let root = |real: &str| Root {
        given: real.to_owned(),
        real: real.to_owned(),
    };
    let one = [root(r"D:\My Docs")];
    for (query, expected) in [
        ("report", r#"path:"D:\My Docs\" "report""#),
        ("annual report", r#"path:"D:\My Docs\" "annual" "report""#),
        ("*.pdf", r#"path:"D:\My Docs\" ".pdf""#),
        ("a?c*", r#"path:"D:\My Docs\" "a" "c""#),
        // What means something to Everything never gets there.
        ("a|b", r#"path:"D:\My Docs\" "a" "b""#),
        ("!a", r#"path:"D:\My Docs\" "a""#),
        ("regex:x", r#"path:"D:\My Docs\" "x""#),
        ("#1&2", r#"path:"D:\My Docs\" "1" "2""#),
        ("??", r#"path:"D:\My Docs\""#),
        (r"src\lib", r#"path:"D:\My Docs\" path:"src" path:"lib""#),
        (r"path:D:\src", r#"path:"D:\My Docs\" path:"src""#),
        ("ext:pdf;docx", r#"path:"D:\My Docs\" ext:pdf;docx"#),
        ("folder:", r#"path:"D:\My Docs\" folder:"#),
        ("file: size:>1mb", r#"path:"D:\My Docs\" file:"#),
        ("ılık", r#"path:"D:\My Docs\""#),
    ] {
        assert_eq!(asked(&one, &parse(query).unwrap()), expected, "{query}");
    }
    let two = [root("C:"), root(r"D:\Docs")];
    assert_eq!(asked(&two, &parse("a").unwrap()), r#"<path:"C:\"|path:"D:\Docs\"> "a""#);
}

#[test]
fn names_are_ranked_as_glints_index_ranks_them() {
    for (name, expected) in [
        ("notes", 0),
        ("Notes.txt", 0),
        ("notes of May.txt", 1),
        ("my-notes.txt", 2),
        ("keynotes.txt", 3),
    ] {
        assert_eq!(rank(name, "notes"), expected, "{name}");
    }
    assert_eq!(rank("anything", ""), 0);
}
