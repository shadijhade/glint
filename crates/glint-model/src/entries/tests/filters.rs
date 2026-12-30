use super::*;

fn matches_in(list: &[FileEntry], query: &str) -> String {
    let hits: Vec<FileEntry> = match matcher(query, None) {
        Some(test) => list.iter().filter(|e| test(e)).cloned().collect(),
        None => list.to_vec(),
    };
    names(&hits)
}

fn the_sorted_listing() -> Vec<FileEntry> {
    the_listing()
}

#[test]
fn terms_split_on_spaces_but_not_inside_quotes() {
    assert_eq!(terms("report \"q3 final\"  pdf"), ["report", "q3 final", "pdf"]);
    assert_eq!(terms(""), Vec::<String>::new());
    assert_eq!(terms("  \u{a0}\u{3000} "), Vec::<String>::new());
    assert_eq!(terms("\"unclosed quote"), ["unclosed quote"]);
    assert_eq!(terms("a\"b c\"d"), ["ab cd"]);
}

#[test]
fn a_filter_without_its_value_is_left_out_of_the_query_run_as_you_type() {
    for unfinished in [
        "ext:",
        "size:>",
        "dm:<=",
        "PATH:",
        "taken:",
        "album:",
        "label:",
        "!label:",
        "HAS:",
        "cmt:",
        "comment:",
        "!comment:",
    ] {
        assert_eq!(ready_query(unfinished), "", "{unfinished}");
        assert_eq!(ready_query(&format!("{unfinished} report")), "report");
    }
    // `tag:` alone stays.
    for finished in [
        "ext:pdf",
        "size:>1mb",
        "file:",
        "folder:",
        "report",
        "tag:",
        "label:red",
        "LBL:red",
        "!tag:old",
        "has:comment",
        "cmt:x",
        "tags:a",
    ] {
        assert_eq!(ready_query(finished), finished);
    }
    assert_eq!(ready_query("ext:pdf size:>"), "ext:pdf");
    assert_eq!(ready_query("label:red cmt: !tag:old"), "label:red !tag:old");
}

#[test]
fn the_query_run_as_you_type_keeps_quoted_terms_whole() {
    assert_eq!(ready_query("\"two words\" ext:"), "\"two words\"");
    assert_eq!(
        ready_query(r#"ext: "id":  \d+"#),
        r#""id":  \d+"#,
        "as typed, for a regular expression"
    );
    // The search splits terms on U+0085 (next line), which isn't one of the spaces the box trims.
    let ready = ready_query("\"a\u{85}b\" c");
    assert_eq!(terms(&ready), ["a\u{85}b", "c"]);
}

#[test]
fn matching_mirrors_fd() {
    let listing = the_sorted_listing();
    let find = |q: &str| matches_in(&listing, q);
    assert_eq!(find("TXT"), "a.txt,B.txt");
    assert_eq!(find("*.md"), "c.md");
    assert_eq!(find("b txt"), "B.txt");
    assert_eq!(find("b"), "b,B.txt");
    assert_eq!(find("?.txt"), "a.txt,B.txt");
    assert_eq!(find("*.t"), "");
    assert!(matcher("   ", None).is_none());
    assert!(matcher("", None).is_none());
}

#[test]
fn path_terms_match_the_whole_path() {
    let listing = the_sorted_listing();
    let find = |q: &str| matches_in(&listing, q);
    assert_eq!(find("x/b"), "b,B.txt");
    assert_eq!(find("path:X\\*.MD"), "c.md");
    assert_eq!(find("c:/x/ txt"), "a.txt,B.txt");
    assert_eq!(find("y\\b"), "");
    // Squeezed and trimmed separators and the extended-length prefix.
    assert_eq!(find("x\\\\\\b"), "b,B.txt");
    assert_eq!(find("\\\\?\\c:\\x\\a.txt"), "a.txt");
    assert_eq!(find("c:\\x\\"), "b,a.txt,c.md,B.txt");
    // Each of two path terms asks for the one path folded.
    assert_eq!(find("x\\b path:B.TXT"), "B.txt");
    assert_eq!(find("x\\b path:c.md"), "");
}

#[test]
fn filters_as_the_index_and_fd_read_them() {
    // a.txt is 30 B, B.txt 20 B, c.md 10 B; b is a folder.
    let listing = the_sorted_listing();
    let find = |q: &str| matches_in(&listing, q);
    assert_eq!(find("ext:TXT"), "a.txt,B.txt");
    assert_eq!(find("size:>=20 ext:txt;md"), "a.txt,B.txt");
    assert_eq!(find("size:<20"), "c.md");
    assert_eq!(find("folder:"), "b");
    assert_eq!(find("file: b"), "B.txt");
    assert_eq!(find("dm:>1y"), "b,a.txt,c.md,B.txt");
    assert_eq!(find("dm:7d"), "");
    assert_eq!(find("size:big"), "");
    assert_eq!(find("size:20"), "B.txt");
    assert_eq!(find("size:0.02kb"), "B.txt", "20.48 bytes round down to 20");
    assert_eq!(find("size:1kb"), "");
    assert_eq!(find("ext:"), "b,a.txt,c.md,B.txt", "no extension named: everything");
    assert_eq!(find("ext:\".md, .txt\""), "a.txt,c.md,B.txt");
    assert_eq!(find("files:x"), "", "a name term, and nothing is named that");
}

#[test]
fn a_folder_is_sized_only_where_its_source_knows_its_total() {
    let folder_of = |name: &str, size: u64| {
        with_details(
            RawEntry {
                name: name.into(),
                dir: true,
                size,
                ..RawEntry::default()
            },
            "C:\\x",
        )
    };
    // The index (or an archive) sends a folder's total; a listing has only its entry, 0.
    let list = [
        folder_of("empty", 0),
        folder_of("sized", 2048),
        entry_with("big.txt", 4096, 0),
    ];
    assert_eq!(matches_in(&list, "folder: size:>1kb"), "sized");
    assert_eq!(matches_in(&list, "folder: size:<1kb"), "", "0 is no size known");
    // A size by itself still means files.
    assert_eq!(matches_in(&list, "size:>1kb"), "big.txt");
    assert_eq!(matches_in(&list, "folder:"), "empty,sized");
}

#[test]
fn age_filters_use_the_given_time() {
    let day = 86_400_000;
    let now = 100 * day;
    let list = [
        entry_with("new.txt", 1, now - day),
        entry_with("old.txt", 1, now - 10 * day),
    ];
    let find = |q: &str| {
        let test = matcher_at(q, None, now).unwrap();
        names(&list.iter().filter(|e| test(e)).cloned().collect::<Vec<_>>())
    };
    assert_eq!(find("dm:7d"), "new.txt");
    assert_eq!(find("dm:<7d"), "new.txt");
    assert_eq!(find("dm:>7d"), "old.txt");
    assert_eq!(find("dm:2w"), "new.txt,old.txt");
    assert_eq!(find("dm:7x"), "");
    assert_eq!(find("dm:d"), "");
}

/// Bug: the names that a Mac writes have the mark of a letter as a character of its own, and a keyboard types the two as
/// one: "ü" found none of them.
#[test]
fn a_letter_with_a_mark_finds_the_names_that_a_mac_wrote() {
    let list = [entry("U\u{0308}bersicht.pdf"), entry("Über.txt"), entry("Uber.txt")];
    let find = |q: &str| matches_in(&list, q);
    assert_eq!(find("über"), "U\u{0308}bersicht.pdf,Über.txt");
    assert_eq!(find("uber"), "Uber.txt");
}

#[test]
fn globs_take_a_character_and_escape_the_rest() {
    let list = [
        entry("a.txt"),
        entry("a+b(1).txt"),
        entry("\u{1F600}.txt"),
        entry("axtxt"),
    ];
    let find = |q: &str| matches_in(&list, q);
    assert_eq!(find("a.txt"), "a.txt");
    assert_eq!(find("a?txt"), "a.txt,axtxt");
    assert_eq!(find("a+b(*"), "a+b(1).txt");
    assert_eq!(find("?.txt"), "a.txt,\u{1F600}.txt");
    assert_eq!(find("[a]*"), "");
}

fn day(y: i32, m: u32, d: u32) -> i64 {
    Local
        .with_ymd_and_hms(y, m, d, 0, 0, 0)
        .earliest()
        .unwrap()
        .timestamp_millis()
}

fn photo() -> MediaFacts {
    MediaFacts {
        taken: Some(day(2024, 6, 15) + 3_600_000),
        width: Some(4032),
        height: Some(3024),
        duration: None,
        frame_rate: None,
        camera: Some("canon eos r5".into()),
        artist: None,
        album: None,
    }
}

fn hold_all(facts: &MediaFacts, query: &str) -> bool {
    let today = day(2026, 10, 23);
    terms(&query.to_lowercase()).iter().all(|t| {
        let Some((key, value)) = t.split_once(':') else {
            return false;
        };
        prop_test(key, value, today).is_some_and(|test| test(facts))
    })
}

#[test]
fn property_filters_read_what_files_say() {
    let (photo, song) = (photo(), song());
    assert!(hold_all(&photo, "width:>4000 height:>=3024 camera:eos"));
    assert!(!hold_all(&photo, "width:>4032"));
    assert!(hold_all(
        &photo,
        "taken:2024 taken:2024-06 taken:2024-06-15 taken:>2023 taken:<2025-01 taken:>1y"
    ));
    assert!(
        !hold_all(&photo, "taken:2024-06-16") && !hold_all(&photo, "taken:>2024") && !hold_all(&photo, "taken:30d")
    );
    assert!(hold_all(
        &song,
        "duration:>3m duration:<=3:07 artist:beatles album:\"abbey road\""
    ));
    assert!(!hold_all(&song, "duration:>3:07") && !hold_all(&song, "width:>1") && !hold_all(&photo, "artist:"));
    assert!(hold_all(&song, "album:"), "a word left out: any album");
}

#[test]
fn property_filters_that_do_not_read_right_are_none() {
    for bad in [
        "width:wide",
        "width:<0",
        "height:>",
        "duration:5x",
        "duration:1:300",
        "taken:2023-02-29",
        "taken:2024-13",
        "taken:24",
        "taken:yesterday",
    ] {
        let (key, value) = bad.split_once(':').unwrap();
        assert!(prop_test(key, value, 0).is_none(), "{bad}");
    }
    assert!(prop_test("colour", "red", 0).is_none());
}

#[test]
fn property_filter_edges() {
    let song = song();
    assert!(hold_all(&song, "duration:187"));
    assert!(hold_all(&song, "duration:3:07"));
    assert!(hold_all(&song, "duration:<=187s"));
    assert!(hold_all(&song, "duration:>=2min duration:<1hr"));
    let photo = photo();
    assert!(hold_all(&photo, "width:4032") && hold_all(&photo, "width:=4032") && !hold_all(&photo, "width:<4032"));
    assert!(hold_all(&photo, "width:<=4032 width:>=4032 width:<4033"));
    // A leap day exists in 2024, and an unknown value is not read.
    assert!(prop_test("taken", "2024-02-29", 0).is_some());
    assert!(prop_test("taken", "2024-00", 0).is_none());
    assert!(prop_test("taken", "2024-06-00", 0).is_none());
    assert!(prop_test("taken", "2024-06-31", 0).is_none());
    // A file that says nothing of a field never passes its filter.
    assert!(!hold_all(&MediaFacts::default(), "width:>0") && !hold_all(&MediaFacts::default(), "taken:2024"));
}

#[test]
fn has_prop_filter_and_has_filter_or_path() {
    assert!(has_prop_filter("holiday Width:>10") && !has_prop_filter("holiday ext:jpg"));
    // What an older instant search service doesn't read: filters and paths, not names.
    for query in [
        "report EXT:pdf",
        "size:>1mb",
        "dm:7d",
        "files:",
        "folder:",
        "src\\lib main",
        "src/lib",
        "PATH:docs",
        "D:\\photos",
    ] {
        assert!(has_filter_or_path(query), "{query}");
    }
    for query in ["budget 2026", "*.pdf -draft", "\"q3 final\"", "taken:2024"] {
        assert!(!has_filter_or_path(query), "{query}");
    }
}

#[test]
fn the_extensions_kept_are_the_last_ones_of_every_ext_filter() {
    for (query, kept) in [
        ("budget", &[][..]),
        ("ext:pdf budget", &["pdf"]),
        ("EXT:.PDF;docx size:>1mb ext:txt", &["pdf", "docx", "txt"]),
        ("ext:tar.gz", &["gz"]),
        ("ext:", &[]),
        // Such a search finds nothing, and says why.
        ("ext:pdf size:big", &[]),
    ] {
        assert_eq!(extensions_kept(query), kept, "{query}");
    }
}

fn facts_of_map<'a>(
    said: &'a HashMap<String, Option<MediaFacts>>,
) -> impl Fn(&FileEntry) -> Option<&'a MediaFacts> + 'a {
    move |e| said.get(&e.name).and_then(|f| f.as_ref())
}

#[test]
fn in_a_folder_a_taken_filter_keeps_the_files_taken_in_its_days() {
    let pictures = named_files(&["june.png", "july.png", "undated.png"]);
    let mut said: HashMap<String, Option<MediaFacts>> = HashMap::new();
    said.insert("june.png".into(), Some(photo()));
    let july = MediaFacts {
        taken: Some(day(2024, 7, 1)),
        ..photo()
    };
    said.insert("july.png".into(), Some(july));
    let undated = MediaFacts { taken: None, ..photo() };
    said.insert("undated.png".into(), Some(undated));
    let of = facts_of_map(&said);
    let find = |query: &str| {
        let test = matcher(query, Some(&of)).unwrap();
        let hits: Vec<FileEntry> = pictures.iter().filter(|e| test(e)).cloned().collect();
        names(&hits)
    };
    assert_eq!(find("taken:2024-06-15"), "june.png");
    assert_eq!(find("taken:2024-06"), "june.png");
    assert_eq!(find("taken:>=2024-06-16"), "july.png");
    assert_eq!(find("taken:2024 width:>4000"), "june.png,july.png");
    assert_eq!(find("taken:<2024-06-15 taken:>2024-07"), "");
}

#[test]
fn in_a_folder_a_file_shows_once_what_it_says_is_read() {
    let pictures = named_files(&["big.png", "small.png", "unread.png", "notes.txt"]);
    let mut said: HashMap<String, Option<MediaFacts>> = HashMap::new();
    said.insert(
        "big.png".into(),
        Some(MediaFacts {
            width: Some(3000),
            ..photo()
        }),
    );
    said.insert(
        "small.png".into(),
        Some(MediaFacts {
            width: Some(800),
            ..photo()
        }),
    );
    said.insert("notes.txt".into(), None);
    let of = facts_of_map(&said);
    let test = matcher("width:>1920", Some(&of)).unwrap();
    let hits: Vec<FileEntry> = pictures.iter().filter(|e| test(e)).cloned().collect();
    assert_eq!(names(&hits), "big.png");
    // In search results (no facts) the search checked them: left to the search.
    let test = matcher("width:>1920 big", None).unwrap();
    let hits: Vec<FileEntry> = pictures.iter().filter(|e| test(e)).cloned().collect();
    assert_eq!(names(&hits), "big.png", "without facts, left to the search");
    // A folder has nothing to read.
    let folder = entry("wide/");
    assert!(!matcher("width:>1", Some(&of)).unwrap()(&folder));
}

#[test]
fn attribute_predicates() {
    let with = |name: &str, attrs: u32| {
        let mut e = entry(name);
        e.attrs = attrs;
        e
    };
    assert!(!is_closed(&entry("plain.txt")) && is_closed(&with("a", attr::CLOSED | 0x20)));
    assert!(!is_recycled(&entry("plain.txt")) && is_recycled(&with("a", attr::RECYCLED)));
    assert!(!is_archived(&entry("plain.txt")) && is_archived(&with("a", attr::IN_ARCHIVE)));
    let on_phone = with("photos.zip", attr::ON_DEVICE);
    assert!(is_on_device(&on_phone) && is_off_disk(&on_phone) && !is_archive_file(&on_phone));
    assert!(is_archive_file(&entry("photos.zip")) && !is_off_disk(&entry("photos.zip")));
    assert!(is_off_disk(&with("a", attr::IN_ARCHIVE)));
    assert!(is_hidden(&with("a", attr::HIDDEN)) && !is_hidden(&entry("a")));
    assert!(is_locked(&with("a", attr::IN_ARCHIVE | attr::ENCRYPTED)));
    assert!(is_locked(&with("a", attr::IN_ARCHIVE | attr::UNREADABLE)));
    // Bug: a file that Windows encrypts, as on many a company's laptop, was called password-protected, and its preview asked
    // for a password that doesn't exist.
    assert!(!is_locked(&with("a", attr::ENCRYPTED)));
}

#[test]
fn archives_and_files_that_are_archives_by_another_name() {
    assert!(is_archive_file(&entry("x.Zip")) && is_archive_file(&entry("y.7z")));
    assert!(!is_archive_file(&entry("z.zip/")) && !is_archive_file(&entry("w.docx")));
    assert!(is_archive_file(&entry("backup.RAR")) && is_archive_file(&entry("drivers.cab")));
    assert!(is_browsable(&entry("setup.msi")) && !is_archive_file(&entry("setup.msi")));
    assert!(is_browsable(&entry("report.DOCX")) && is_browsable(&entry("lib.jar")));
    assert!(!is_browsable(&entry("x.zip")) && !is_browsable(&entry("dir.docx/")));
}

#[test]
fn cloud_states() {
    let with = |attrs: u32| FileEntry {
        attrs,
        ..entry("a.txt")
    };
    assert_eq!(cloud_state(&with(0)), None);
    assert_eq!(cloud_state(&with(attr::CLOUD)), Some(CloudState::Local));
    assert_eq!(cloud_state(&with(attr::UNPINNED)), Some(CloudState::Local));
    assert_eq!(cloud_state(&with(attr::PINNED)), Some(CloudState::Kept));
    assert_eq!(cloud_state(&with(attr::OFFLINE)), Some(CloudState::Online));
    assert_eq!(
        cloud_state(&with(attr::RECALL_ON_DATA_ACCESS)),
        Some(CloudState::Online)
    );
    assert_eq!(
        cloud_state(&with(attr::OFFLINE | attr::PINNED)),
        Some(CloudState::Pending)
    );
    assert_eq!(
        cloud_state(&with(attr::CLOUD | attr::CLOUD_PENDING)),
        Some(CloudState::Pending)
    );
    assert!(is_cloud_file(&with(attr::PINNED)) && !is_cloud_file(&with(attr::HIDDEN)));
    assert!(is_online_only(&with(attr::RECALL_ON_OPEN)));
}
