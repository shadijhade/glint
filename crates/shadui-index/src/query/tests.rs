use super::*;

fn matches(query: &str, name: &str) -> bool {
    let folded = (!name.is_ascii()).then(|| fold(name));
    NameMatcher::new(query)
        .unwrap()
        .matches(name.as_bytes(), folded.as_deref().map(str::as_bytes))
}

#[test]
fn reads_filters_and_applies_them() {
    let (names, f) = parse("report ext:PDF;.docx size:>10mb dm:7d").unwrap();
    assert_eq!(names, ["report"]);
    assert_eq!(f.exts, ["pdf", "docx"]);
    assert_eq!(
        (f.min_size, f.max_size, f.newer_than),
        (Some((10 << 20) + 1), None, Some(7 * 86_400))
    );
    assert!(f.accepts(b"Q3.PDF", None, false, 11 << 20, 3600));
    assert!(
        !f.accepts(b"Q3.pdf", None, false, 10 << 20, 3600),
        "not bigger than 10 MB"
    );
    assert!(!f.accepts(b"Q3.pdf", None, false, 11 << 20, 8 * 86_400), "too old");
    assert!(!f.accepts(b"Q3.pdf", None, true, 11 << 20, 3600), "a size means files");
    assert!(!f.accepts(b"Q3.pdfx", None, false, 11 << 20, 3600));
    let (names, f) = parse("folder: dm:>1y size:<=1.5gb").unwrap();
    assert_eq!(names, Vec::<String>::new());
    assert_eq!(
        (f.kind, f.older_than, f.max_size),
        (Some(Kind::Folders), Some(365 * 86_400), Some(3 << 29))
    );
    // A size makes it files only, so folder: and size: together match nothing.
    assert!(!f.accepts(b"old", None, true, 0, 400 * 86_400));
    assert_eq!(parse("C:x \"a:b\"").unwrap().0, ["C:x", "a:b"], "not filters: names");
    assert!(parse("size:big").is_err() && parse("dm:7").is_err() && parse("size:").is_err());
    assert_eq!(
        parse("ext: file:").unwrap().1,
        Filters {
            kind: Some(Kind::Files),
            ..Default::default()
        }
    );
}

#[test]
fn reads_what_photos_videos_and_songs_say() {
    let props = |query: &str| parse(query).unwrap().1.props;
    let range = |min, max| Range { min, max };
    assert_eq!(
        props("width:>1920 height:<=1080"),
        [
            Prop::Width(range(Some(1921), None)),
            Prop::Height(range(None, Some(1080)))
        ]
    );
    assert_eq!(props("width:4000"), [Prop::Width(range(Some(4000), Some(4000)))]);
    assert_eq!(
        props("duration:>5m duration:<=1:30 duration:<1.5h duration:90"),
        [
            Prop::Duration(range(Some(301), None)),
            Prop::Duration(range(None, Some(90))),
            Prop::Duration(range(None, Some(5399))),
            Prop::Duration(range(Some(90), Some(90))),
        ]
    );
    let days = |from, to| Prop::Taken(Taken::Days { from, to });
    assert_eq!(props("taken:2024"), [days(Some((2024, 1, 1)), Some((2025, 1, 1)))]);
    assert_eq!(props("taken:2024-12"), [days(Some((2024, 12, 1)), Some((2025, 1, 1)))]);
    assert_eq!(
        props("taken:2024-02-29"),
        [days(Some((2024, 2, 29)), Some((2024, 3, 1)))],
        "a leap day"
    );
    assert_eq!(
        props("taken:2023-12-31"),
        [days(Some((2023, 12, 31)), Some((2024, 1, 1)))]
    );
    assert_eq!(
        props("taken:>2023-06 taken:<=2024"),
        [days(Some((2023, 7, 1)), None), days(None, Some((2025, 1, 1)))]
    );
    assert_eq!(
        props("taken:>=2024-06-15 taken:<2020"),
        [days(Some((2024, 6, 15)), None), days(None, Some((2020, 1, 1)))]
    );
    assert_eq!(
        props("taken:7d taken:>1y"),
        [
            Prop::Taken(Taken::Within(7 * 86_400)),
            Prop::Taken(Taken::Before(365 * 86_400))
        ]
    );
    assert_eq!(
        props(r#"Camera:"EOS R5" artist:Beatles album:"#),
        [
            Prop::Camera("eos r5".into()),
            Prop::Artist("beatles".into()),
            Prop::Album(String::new())
        ]
    );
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
        assert!(parse(bad).is_err(), "{bad}");
    }
    let (names, filters) = parse("holiday width:>1000 ext:jpg").unwrap();
    assert_eq!(
        (names, filters.exts.clone(), filters.files_only()),
        (vec!["holiday".to_string()], vec!["jpg".to_string()], true)
    );
    assert_eq!(
        without_props(r#"holiday "q3 final" width:>1000 ext:jpg Taken:2024 "camera:eos r5""#),
        r#"holiday "q3 final" ext:jpg"#
    );
    assert_eq!(without_props("artist:x"), "");
}

#[test]
fn path_terms_match_where_items_are() {
    assert!(
        is_path_term(r"src\lib") && is_path_term("src/lib") && is_path_term("PATH:docs") && !is_path_term("report.pdf")
    );
    assert_eq!(clean_term("path:C://Users//me/"), r"C:\Users\me");
    assert_eq!(clean_term(r"\\?\C:\"), r"C:\", "a root keeps its backslash");
    assert_eq!(clean_term("report"), "report", "names are left alone");
    assert_eq!(parse("path:src main").unwrap().0, ["path:src", "main"]);
    assert!(parse("path:").is_err());
    // An item's path as the index builds it: its folders below the root and its name, by `\`.
    let m = NameMatcher::new("src/lib main").unwrap();
    assert!(m.has_paths() && m.wants_drive('c'));
    assert!(m.matches_in(b"main.rs", None, br"Repo\SRC\lib\main.rs"));
    assert!(!m.matches_in(b"main.rs", None, br"Repo\src\main.rs"));
    // A drive keeps to that drive, and a glob is matched against the whole path.
    let m = NameMatcher::new(r"D:\photos\*.jpg").unwrap();
    assert!(m.wants_drive('d') && !m.wants_drive('C'));
    assert!(m.matches_path(br"photos\2024\beach.jpg") && !m.matches_path(br"music\beach.jpg"));
}

#[test]
fn splits_terms_with_quotes() {
    assert_eq!(terms(r#"  report "q3 final"  pdf "#), ["report", "q3 final", "pdf"]);
    assert_eq!(terms("   "), Vec::<String>::new());
    assert!(NameMatcher::new(" \t ").is_none());
}

#[test]
fn every_term_must_match_anywhere_ignoring_case() {
    assert!(matches("budget 2026", "Budget-2026.xlsx"));
    assert!(matches("BUDGET", "q1 budget.xlsx"));
    assert!(!matches("budget 2025", "Budget-2026.xlsx"));
    assert!(matches(r#""q3 final""#, "Report Q3 Final.pdf"));
    assert!(!matches(r#""q3 final""#, "q3-final.pdf"));
    assert!(matches("a", "A"));
    assert!(!matches("abc", "ab"));
}

#[test]
fn globs_match_the_whole_name() {
    assert!(matches("*.pdf", "Report.PDF"));
    assert!(!matches("*.pdf", "report.pdf.bak"));
    assert!(matches("report*", "Report final.docx"));
    assert!(!matches("report*", "old report.docx"));
    assert!(matches("img_????.jpg", "IMG_0042.JPG"));
    assert!(!matches("img_????.jpg", "IMG_42.JPG"));
    assert!(matches("*a*b*c*", "xxAyyBzzC"));
    assert!(!matches("*a*b*c*", "xxCyyBzzA"));
    assert!(matches("*", "anything"));
    // A plain term next to a glob still matches anywhere, as fd's --glob '*term*' does.
    assert!(matches("*.pdf draft", "Draft v2.pdf"));
    assert!(!matches("*.pdf draft", "Final v2.pdf"));
    // Brackets are literal, unlike fd's glob mode.
    assert!(matches("[1080p]*", "[1080p] Movie.mkv"));
}

#[test]
fn non_ascii_names_and_terms() {
    assert!(matches("résumé", "Mon RÉSUMÉ.pdf"));
    assert!(matches("ÉTÉ", "photos été 2026"));
    assert!(matches("*.PDF", "Ünïcödé.pdf"));
    assert!(matches("ü?er*", "Über alles.txt"));
    assert!(matches("مرحبا", "ملف مرحبا.txt"));
    assert!(!matches("résumé", "resume.pdf"));
    // An ASCII term still finds the ASCII part of a non-ASCII name.
    assert!(matches("pdf", "Ünïcödé.PDF"));
}

#[test]
fn excludes_names_and_paths() {
    let excludes = Excludes::new(&[
        "node_modules".into(),
        " *.TMP ".into(),
        "build/cache".into(),
        "  ".into(),
    ]);
    assert!(excludes.name(b"node_modules", None));
    assert!(excludes.name(b"Node_Modules", None));
    assert!(!excludes.name(b"node_modules_old", None));
    assert!(excludes.name(b"x.tmp", None));
    assert!(excludes.has_paths());
    assert!(excludes.path(r"Build\Cache"));
    assert!(!excludes.path(r"src\build\cache"));
    assert!(!Excludes::new(&[]).has_paths());
}

#[test]
fn hidden_by_attribute_or_dot() {
    assert!(is_hidden(0x2, b"AppData"));
    assert!(is_hidden(0, b".git"));
    assert!(!is_hidden(0x4, b"pagefile.sys"));
}

fn near(query: &str, name: &str) -> Option<u32> {
    let folded = (!name.is_ascii()).then(|| fold(name));
    NameMatcher::near(terms(query))?.distance(name.as_bytes(), folded.as_deref().map(str::as_bytes))
}

#[test]
fn close_matches_allow_a_typo_or_two_at_a_word_start() {
    assert_eq!(
        near("reprot", "Q3 Report.pdf"),
        Some(1),
        "two letters swapped are one edit"
    );
    assert_eq!(near("dowloads", "Downloads"), Some(1), "a letter missing");
    assert_eq!(near("donwloads", "Downloads"), Some(1));
    assert_eq!(near("downlaods", "my-downloads-old"), Some(1));
    assert_eq!(
        near("invoise", "Invoices 2026"),
        Some(1),
        "a letter changed, and the name's word goes on"
    );
    assert_eq!(near("buget", "budget.xlsx"), Some(1));
    assert_eq!(
        near("reprot", "MyReportFinal.docx"),
        Some(1),
        "a word starting at a capital"
    );
    assert_eq!(near("reprot", "report2026.docx"), Some(1), "letters then digits");
    assert_eq!(near("photgraphs", "Photographs"), Some(1));
    assert_eq!(near("phtograhps", "Photographs"), Some(2), "two edits from 8 letters");
    assert_eq!(near("reprot", "Reports"), Some(1));
    assert_eq!(near("erport", "report"), Some(1), "the first two letters swapped");
    assert_eq!(near("rpeort", "report"), Some(1));
    assert_eq!(near("eport", "report"), None, "nor a typo in the first letter");
    assert_eq!(near("report", "the report"), Some(0), "a word as typed is no edit");
    assert_eq!(near("reprot", "freport.txt"), None, "only at a word's start");
    assert_eq!(near("reprot", "Replay.mp4"), None, "too far");
    assert_eq!(
        near("bdget 2026", "budget-2025.xlsx"),
        None,
        "a number must be there as typed"
    );
    assert_eq!(near("bdget cat", "budget dog.xlsx"), None, "and a short word");
    assert_eq!(near("bdget 2026", "budget-2026.xlsx"), Some(1));
    assert_eq!(near("résumé", "Mon résume.pdf"), Some(1), "non-ASCII names");
    assert_eq!(near("café", "CAFÉ menu"), Some(0));
    assert!(
        NameMatcher::near(terms("cat *.pdf")).is_none(),
        "no word long enough to look for typos in"
    );
    assert!(NameMatcher::near(terms("reprot")).unwrap().is_near() && !NameMatcher::new("reprot").unwrap().is_near());
}

/// The edit table, filled whole: the reference `prefix_distance` is checked against.
fn table_distance(word: &[char], text: &[char]) -> u8 {
    let (m, n) = (word.len(), text.len());
    let mut d = vec![vec![0u8; n + 1]; m + 1];
    for (i, row) in d.iter_mut().enumerate() {
        row[0] = u8::try_from(i).unwrap();
    }
    for (j, cell) in d[0].iter_mut().enumerate() {
        *cell = u8::try_from(j).unwrap();
    }
    for i in 1..=m {
        for j in 1..=n {
            let mut v = (d[i - 1][j] + 1)
                .min(d[i][j - 1] + 1)
                .min(d[i - 1][j - 1] + u8::from(word[i - 1] != text[j - 1]));
            if i > 1 && j > 1 && word[i - 1] == text[j - 2] && word[i - 2] == text[j - 1] {
                v = v.min(d[i - 2][j - 2] + 1);
            }
            d[i][j] = v;
        }
    }
    (0..=n).map(|j| d[m][j]).min().unwrap()
}

#[test]
fn prefix_distance_is_the_edit_tables() {
    // Every pair of short words over a small alphabet, where edits collide most.
    let mut seed = 0x9E37_79B9_7F4A_7C15u64;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    for _ in 0..20_000 {
        let word: Vec<char> = (0..=(next() % 8))
            .map(|_| (b'a' + (next() % 3) as u8) as char)
            .collect();
        let text: Vec<char> = (0..next() % 12).map(|_| (b'a' + (next() % 3) as u8) as char).collect();
        let expected = table_distance(&word, &text);
        for k in 0..3 {
            assert_eq!(
                prefix_distance(&word, text.len(), |j| text[j], k),
                (expected <= k).then_some(expected),
                "{word:?} in {text:?}"
            );
        }
    }
}

/// An ASCII name read where it is gives what its laid-out words give: over random words and names
/// (small and capital letters, digits, a space and other signs, where word starts differ most).
#[test]
fn ascii_names_read_in_place_as_laid_out() {
    const WORD: &[u8] = b"aberp1";
    const NAME: &[u8] = b"abeRPA1 -._";
    let mut seed = 0x2545_F491_4F6C_DD1Du64;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    let mut found = 0;
    for _ in 0..200_000 {
        let word: Vec<char> = (0..4 + next() % 6)
            .map(|_| WORD[num::usize_from_u64(next() % WORD.len() as u64)] as char)
            .collect();
        let name: Vec<u8> = (0..next() % 20)
            .map(|_| NAME[num::usize_from_u64(next() % NAME.len() as u64)])
            .collect();
        let near = Near::new(word.clone(), edits(word.len()));
        let laid_out = Words::of(&name, None).map(|words| near.distance(&words));
        assert_eq!(
            Some(near.distance_ascii(&name)),
            laid_out,
            "{word:?} in {:?}",
            String::from_utf8_lossy(&name)
        );
        found += usize::from(near.distance_ascii(&name).is_some());
    }
    assert!(found > 1000, "{found}");
}

/// Ruling names out by their characters never loses a close match: over random words and names
/// (a few letters, a digit, a space, capitals and non-ASCII characters, where it's most likely to go
/// wrong), the answer is the same with and without it.
#[test]
fn character_bits_never_rule_out_a_match() {
    const ALPHABET: [&str; 10] = ["a", "b", "c", "R", "e", "1", " ", "é", "Ä", "ß"];
    let mut seed = 0x51AF_D7ED_558C_CD3Fu64;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    let mut checked = 0;
    for _ in 0..200_000 {
        let word: String = (0..4 + next() % 6)
            .map(|_| ALPHABET[(next() % 8) as usize])
            .collect::<String>()
            .replace(' ', "");
        let name: String = (0..next() % 16).map(|_| ALPHABET[(next() % 10) as usize]).collect();
        let Some(matcher) = NameMatcher::near(vec![word.clone()]) else {
            continue;
        };
        let folded = fold(&name);
        let folded = (!name.is_ascii()).then_some(folded.as_bytes());
        assert_eq!(
            matcher.distance(name.as_bytes(), folded),
            matcher.distance_unfiltered(name.as_bytes(), folded),
            "{word:?} in {name:?}"
        );
        checked += 1;
    }
    assert!(checked > 100_000);
    // And it does rule out what lacks the word's characters.
    let near = NameMatcher::near(vec!["report".into()]).unwrap();
    assert_eq!(near.distance(b"zzzzzz.txt", None), None);
    assert_eq!(near.distance(b"Q3 Reprot.pdf", None), Some(1));
    assert_eq!(near.distance(b"Rport.pdf", None), Some(1), "a dropped letter lacks one");
}

#[test]
fn ascii_search_finds_every_position() {
    assert!(contains_ascii(b"aaab", b"ab"));
    assert!(contains_ascii(b"xYz", b"yz"));
    assert!(contains_ascii(b"ab", b""));
    assert!(!contains_ascii(b"", b"a"));
    assert!(!contains_ascii(b"ba", b"ab"));
}

const MARKS_FIXTURE: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tests/fixtures/marks-filter.txt"
));

fn marks(query: &str) -> MarksFilter {
    let (names, filters) = parse(query).unwrap();
    assert!(names.is_empty(), "{query}");
    filters.marks
}

#[test]
fn the_marks_fixture_cases_all_hold() {
    let mut ran = 0;
    for (n, line) in MARKS_FIXTURE.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let f: Vec<&str> = line.split('|').map(str::trim).collect();
        assert_eq!(f.len(), 5, "line {}", n + 1);
        let (names, filters) = parse(f[0]).unwrap_or_else(|e| panic!("line {}: {e}", n + 1));
        assert!(names.is_empty(), "line {}", n + 1);
        let (tags, comment) = (f[2].replace(',', "\n"), f[3].replace("\\n", "\n"));
        assert_eq!(
            filters.marks.accepts(f[1], &tags, &comment),
            f[4] == "yes",
            "line {}: {line}",
            n + 1
        );
        ran += 1;
    }
    assert!(ran >= 60, "only {ran} cases ran");
}

#[test]
fn parse_reads_marks_keys_and_leaves_other_bangs_alone() {
    let (names, filters) = parse("!ext:pdf").unwrap();
    assert_eq!(names, vec!["!ext:pdf".to_string()]);
    assert!(filters.is_empty());
    assert_eq!(marks("LABEL:Red"), marks("label:red"));
    assert_eq!(marks("LABEL:Red").yes.labels, vec![vec!["red".to_string()]]);
    for bad in ["label:", "!comment:", "has:size"] {
        let e = parse(bad).unwrap_err().to_string();
        assert!(e.contains(bad.trim_start_matches('!')), "{e}");
    }
    assert_eq!(parse("tag:work").unwrap().1.tags, vec![vec!["work".to_string()]]);
    assert_eq!(parse("!tag:work").unwrap().1.tags, Vec::<Vec<String>>::new());
    assert!(!parse("has:comment").unwrap().1.is_empty());
}

#[test]
fn without_marks_keeps_the_rest_in_order() {
    assert_eq!(
        without_marks("report label:red !tag:old \"my file\" has:comment ext:pdf"),
        "report \"my file\" ext:pdf"
    );
    assert_eq!(without_marks("a \"b c\" ext:pdf"), "a \"b c\" ext:pdf");
}

#[test]
fn nearest_swaps_typos_for_the_names_that_exist() {
    let (labels, tags) = (["Important", "Pending"], ["work", "workshop", "netplan"]);
    let near = |q: &str| marks(q).nearest(&labels, &tags);
    assert_eq!(near("tag:wrok").unwrap().yes.tags, vec![vec!["work".to_string()]]);
    assert_eq!(near("tag:netpaln").unwrap().yes.tags, vec![vec!["netplan".to_string()]]);
    assert_eq!(
        near("label:importnat").unwrap().yes.labels,
        vec![vec!["important".to_string()]]
    );
    assert_eq!(
        near("tag:importnat").unwrap().yes.tags,
        vec![vec!["important".to_string()]]
    );
    for q in ["tag:work", "tag:abc", "tag:xyzw", "!tag:wrok", "tag:wrok;netplan"] {
        assert_eq!(near(q), None, "{q}");
    }
}

#[test]
fn an_empty_marks_filter_accepts_anything_and_odd_text_does_not_panic() {
    let none = MarksFilter::default();
    assert!(none.accepts("", "", ""));
    assert!(none.accepts("Red", "a\nb", "x"));
    let f = marks("label:red tag:work comment:x has:mark !tag:\u{0645}\u{0647}\u{0645}");
    assert!(!f.accepts("", "", ""));
    assert!(!f.accepts(
        "\u{0645}\u{0647}\u{0645}",
        "\u{0645}\u{0647}\u{0645}",
        &"x".repeat(4096)
    ));
    assert!(marks("comment:x").accepts("", "", &"x".repeat(4096)));
}

/// A whole number of plain digits, nothing else.
fn digits(text: &str) -> Option<u64> {
    text.bytes()
        .all(|b| b.is_ascii_digit())
        .then(|| text.parse::<u32>().ok().map(u64::from))
        .flatten()
}

/// `5`, or `-` for none.
fn end(text: &str) -> Option<u64> {
    (text != "-").then(|| u64::from(text.parse::<u32>().unwrap()))
}

#[test]
fn the_filter_syntax_fixture_is_answered_as_the_app_answers_it() {
    let text = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/fixtures/filter-syntax.txt"
    ));
    let mut ran = 0;
    for (n, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let f: Vec<&str> = line.split('|').map(str::trim).collect();
        let at = format!("line {}: {line}", n + 1);
        match f[0] {
            "terms" => {
                assert_eq!(f.len(), 3, "{at}");
                let want: Vec<&str> = if f[2].is_empty() {
                    vec![]
                } else {
                    f[2].split(" ; ").collect()
                };
                assert_eq!(terms(f[1]), want, "{at}");
            }
            "range" => {
                assert_eq!(f.len(), 4, "{at}");
                let got = match f[1] {
                    "digits" => range(f[2], digits),
                    "seconds" => range(f[2], seconds),
                    other => panic!("{at}: number {other}"),
                };
                let got = got.map_or("none".to_string(), |r| {
                    let show = |n: Option<u64>| n.map_or("-".to_string(), |n| n.to_string());
                    format!("{}..{}", show(r.min), show(r.max))
                });
                assert_eq!(got, f[3], "{at}");
            }
            "holds" => {
                assert_eq!(f.len(), 5, "{at}");
                let r = Range {
                    min: end(f[1]),
                    max: end(f[2]),
                };
                assert_eq!(r.holds(end(f[3]).unwrap()), f[4] == "yes", "{at}");
            }
            other => panic!("{at}: case {other}"),
        }
        ran += 1;
    }
    assert!(ran >= 75, "only {ran} cases ran");
}
