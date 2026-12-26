use super::*;
use crate::num;

fn matches(query: &str, name: &str) -> bool {
    let folded = (!name.is_ascii()).then(|| fold(name));
    NameMatcher::new(query)
        .unwrap()
        .matches(name.as_bytes(), folded.as_deref().map(str::as_bytes))
}

#[test]
fn path_terms_match_where_items_are() {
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
fn folded_contains_ignores_case_for_ascii_and_folds_the_rest() {
    assert!(contains_folded("Reports 2026", "reports"));
    assert!(!contains_folded("Reports", "ports 2"));
    assert!(contains_folded("ÉTÉ photos", "été"));
    assert!(!contains_folded("ÉTÉ", "ete"));
    assert!(contains_folded("anything", ""));
}

#[test]
fn matches_checks_names_only_and_leaves_path_terms_to_matches_in() {
    let m = NameMatcher::new("src/lib main").unwrap();
    // A name alone has no path, so the path terms are not tested against it.
    assert!(m.matches(b"main.rs", None));
    assert!(!m.matches(b"other.rs", None));
    assert!(m.matches_in(b"main.rs", None, br"Repo\src\lib\main.rs"));
}

#[test]
fn a_query_without_terms_has_no_matcher() {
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
fn a_glob_that_only_compares_text_matches_what_the_walk_over_characters_does() {
    let patterns = [
        "Report.pdf",
        "*.PDF",
        "*port*",
        "rep*",
        "*r*t*",
        "?eport.pdf",
        "*.???",
        "*",
        "**",
        "***",
        "?",
        "été",
        "*é",
        "*É*",
        "*ß",
    ];
    let names = [
        "",
        "r",
        "f",
        ".pdf",
        "report.pdf",
        "REPORT.PDF",
        "report.pdf.bak",
        "my report.pdf",
        "Port",
        "ort",
        "é",
        "ÉTÉ",
        "été.pdf",
        "Café",
        "cafe\u{301}",
        "Straße",
        "\u{FFFD}port\u{FFFD}",
    ];
    for pattern in patterns {
        let walked = tokens(&fold(pattern));
        for name in names {
            let folded = (!name.is_ascii()).then(|| fold(name));
            let folded = folded.as_deref().map(str::as_bytes);
            assert_eq!(
                Glob::new(pattern).matches(name.as_bytes(), folded),
                glob_walk(&walked, folded.unwrap_or(name.as_bytes())),
                "{pattern} on {name}"
            );
        }
    }
}

/// Whether it matches, and how many comparisons the glob matcher made.
fn steps(matched: impl FnOnce() -> bool) -> (bool, usize) {
    STEPS.with(|steps| steps.set(0));
    let answer = matched();
    (answer, STEPS.with(std::cell::Cell::get))
}

#[test]
fn a_pattern_longer_than_a_name_still_matches_a_folded_one() {
    // A pattern of the longest name's every character, and stars besides, has more tokens than the name has characters.
    let name = "İ".repeat(255);
    let pattern = format!("*{}?*", "i".repeat(254));
    assert!(matches(&pattern, &name));
}

#[test]
fn a_pattern_asking_for_more_than_a_name_holds_is_never_walked() {
    // More letters than the longest folded name has: no name can match it.
    let pattern = format!("a*{}", "a".repeat(4 * MAX_NAME + 1));
    assert!(matches!(Glob::for_name(&pattern).0, Pattern::Never));
    let (matched, steps) = steps(|| matches(&pattern, &"a".repeat(255)));
    assert!(!matched);
    assert!(steps < 10_000, "{steps} steps to rule it out");
}

#[test]
fn a_mib_of_stars_is_walked_once() {
    // A MiB of stars between two letters is one token, not a million.
    let pattern = format!("a{}b", "*".repeat(1 << 20));
    assert_eq!(tokens(&fold(&pattern)), [Token::Lit('a'), Token::Star, Token::Lit('b')]);
}

#[test]
fn a_long_tail_is_matched_once_not_at_every_place() {
    // The last segment is matched at the end of the name, so the one before it is searched only up to there.
    let pattern = format!("*{}*{}b", "a".repeat(100), "a".repeat(100));
    let (matched, steps) = steps(|| matches(&pattern, &"a".repeat(255)));
    assert!(!matched);
    assert!(steps < 10_000, "{steps} steps to rule it out");
}

#[test]
fn the_segmented_glob_matches_what_the_walk_does() {
    let mut seed = 0x1234_5678_9ABC_DEF1u64;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    let alphabet = ['a', 'A', 'b', '*', '?', 'é'];
    let name_alphabet = ['a', 'A', 'b', 'é'];
    for _ in 0..20_000 {
        let pattern: String = (0..next() % 10).map(|_| alphabet[(next() % 6) as usize]).collect();
        let tokens = tokens(&fold(&pattern));
        let name: String = (0..next() % 12).map(|_| name_alphabet[(next() % 4) as usize]).collect();
        let folded = (!name.is_ascii()).then(|| fold(&name));
        let text = folded.as_deref().unwrap_or(&name).as_bytes();
        assert_eq!(glob(&tokens, text), glob_walk(&tokens, text), "{pattern} on {name}");
    }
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
fn an_exclusion_tells_the_letters_i_apart() {
    // A search finds each of them by the others, but what is left out is the folder named, as with fd.
    let excludes = Excludes::new(&["ilik".into(), "İzmir*".into(), "a/ışık".into()]);
    let name = |name: &str| excludes.name(name.as_bytes(), Some(fold(name).as_bytes()));
    assert!(name("ilik") && name("ILIK"));
    assert!(!name("ılık") && !name("İLİK") && !name("i\u{307}li\u{307}k"));
    assert!(name("İzmir") && name("İZMIR 2026") && !name("ızmir") && !excludes.name(b"izmir", None));
    assert!(excludes.path(r"A\ışık") && !excludes.path(r"a\isik") && !excludes.path(r"a\işik"));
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

#[test]
fn an_i_matches_with_or_without_its_dot() {
    for query in [
        "istanbul",
        "İSTANBUL",
        "ISTANBUL",
        "ıstanbul",
        "istanbul*",
        "?stanbul.txt",
        "path:istanbul",
    ] {
        for name in ["İstanbul.txt", "istanbul.txt", "ISTANBUL.TXT", "I\u{307}stanbul.txt"] {
            let path = fold(name);
            let folded = (!name.is_ascii()).then_some(path.as_bytes());
            let matcher = NameMatcher::new(query).unwrap();
            assert!(
                matcher.matches_in(name.as_bytes(), folded, path.as_bytes()),
                "{query} in {name}"
            );
        }
    }
    assert!(matches("ışık", "IŞIK.txt") && matches("IŞIK", "ışık.txt"));
    assert!(!matches("istanbul", "Ístanbul.txt"), "an accent is another letter");
}
