//! The filter reads a query as `glint_query` does, in each case where the window once read it its own way.

use super::*;
use glint_query::{Day, Item, Kind, Prop, QueryError, Taken, parse};

const DAY: i64 = 86_400_000;

/// The names of the entries in `list` that `query` keeps at `now`, without facts or marks.
fn kept_at(list: &[FileEntry], query: &str, now: i64) -> String {
    let hits: Vec<FileEntry> = match matcher_at(query, None, now) {
        Some(test) => list.iter().filter(|e| test(e)).cloned().collect(),
        None => list.to_vec(),
    };
    names(&hits)
}

fn kept(list: &[FileEntry], query: &str) -> String {
    kept_at(list, query, 0)
}

fn midnight(y: i32, m: u32, d: u32) -> i64 {
    Local
        .with_ymd_and_hms(y, m, d, 0, 0, 0)
        .earliest()
        .unwrap()
        .timestamp_millis()
}

#[test]
fn a_path_term_with_nothing_after_it_is_refused_and_keeps_nothing() {
    assert_eq!(parse("path:"), Err(QueryError::NoPath));
    assert_eq!(kept(&the_listing(), "path:"), "");
}

#[test]
fn spaces_around_a_path_value_are_trimmed() {
    assert_eq!(parse("\"path: x\\b \"").unwrap().names, ["path:x\\b"]);
    assert_eq!(kept(&the_listing(), "\"path: x\\b \""), "b,B.txt");
}

#[test]
fn each_term_is_folded_on_its_own() {
    // Folded with the rest of the query, the Σ before the quote would become a final sigma (ς).
    assert_eq!(terms("ΑΣ\"Β\""), ["ΑΣΒ"]);
    assert_eq!(kept(&[entry("ΑΣΒ.txt")], "ΑΣ\"Β\""), "ΑΣΒ.txt");
}

#[test]
fn next_line_separates_terms_and_a_byte_order_mark_does_not() {
    assert_eq!(terms("a\u{85}txt"), ["a", "txt"]);
    assert_eq!(terms("a\u{feff}b"), ["a\u{feff}b"]);
    let list = [entry("a.txt"), entry("a b.txt")];
    assert_eq!(kept(&list, "a\u{85}txt"), "a.txt,a b.txt");
    assert_eq!(kept(&list, "a\u{feff}b"), "");
    // The same white space is trimmed from a value.
    let photo = MediaFacts {
        camera: Some("Canon EOS".into()),
        ..MediaFacts::default()
    };
    assert!(prop_test("camera", "eos\u{85}", 0).is_some_and(|t| t(&photo)));
    assert!(!prop_test("camera", "\u{feff}eos", 0).is_some_and(|t| t(&photo)));
}

#[test]
fn a_line_break_in_a_filter_value_is_read_as_glint_query_reads_it() {
    assert_eq!(parse("\"ext:md\n\"").unwrap().filters.exts(), ["md"]);
    assert_eq!(kept(&the_listing(), "\"ext:md\n\""), "c.md");
    assert!(has_prop_filter("\"camera:eos\n\""));
    assert!(parse("\"size:10\n\"").is_err());
    assert_eq!(kept(&the_listing(), "\"size:10\n\""), "");
}

#[test]
fn every_ext_term_adds_extensions() {
    assert_eq!(parse("ext:txt ext:md").unwrap().filters.exts(), ["txt", "md"]);
    assert_eq!(kept(&the_listing(), "ext:txt ext:md"), "a.txt,c.md,B.txt");
}

#[test]
fn every_filter_term_of_the_same_key_must_hold() {
    let listing = the_listing();
    assert_eq!(kept(&listing, "size:10 size:<25"), "c.md");
    assert_eq!(kept(&listing, "size:30 size:20"), "");
    assert_eq!(kept(&listing, "file: folder:"), "");
    assert_eq!(kept(&listing, "folder: file:"), "");
    let now = 100 * DAY;
    assert_eq!(kept_at(&[entry_with("x", 1, now - 3 * DAY)], "dm:1d dm:2w", now), "");
    assert_eq!(kept_at(&[entry_with("x", 1, now - 3 * DAY)], "dm:2w dm:1d", now), "");
}

#[test]
fn keys_and_units_ignore_ascii_case_only() {
    // The Kelvin sign (U+212A) folds to k, yet it is not the k of kb.
    let term = "size:1\u{212A}b";
    assert_eq!(parse(term), Err(QueryError::Size(term.into())));
    let list = [entry_with("1kb.bin", 1024, 0)];
    assert_eq!(kept(&list, term), "");
    assert_eq!(kept(&list, "SIZE:1KB"), "1kb.bin");
    assert!(!has_prop_filter("ta\u{212A}en:2024") && has_prop_filter("TAKEN:2024"));
}

#[test]
fn ages_are_counted_in_whole_seconds() {
    let older = parse("dm:>7d").unwrap().filters;
    let modified = |age_secs| Item {
        name: b"x",
        folded: None,
        kind: Kind::File,
        size: Some(1),
        age_secs,
    };
    assert!(!older.accepts(modified(7 * 86_400)));
    assert!(older.accepts(modified(7 * 86_400 + 1)));
    let now = 100 * DAY;
    let list = [
        entry_with("7 days and half a second", 1, now - 7 * DAY - 500),
        entry_with("7 days and a second", 1, now - 7 * DAY - 1000),
    ];
    assert_eq!(kept_at(&list, "dm:>7d", now), "7 days and a second");
    assert_eq!(kept_at(&list, "dm:7d", now), "");
}

#[test]
fn a_taken_age_leaves_its_edge_out_as_a_modified_one_does() {
    let now = 100 * DAY;
    let photo = |ms| MediaFacts {
        taken: Some(ms),
        ..MediaFacts::default()
    };
    let this_week = prop_test("taken", "7d", now).unwrap();
    assert!(!this_week(&photo(now - 7 * DAY)) && this_week(&photo(now - 7 * DAY + 1)));
    assert_eq!(kept_at(&[entry_with("x", 1, now - 7 * DAY)], "dm:7d", now), "");
}

#[test]
fn a_property_filter_keeps_files_only_before_facts_are_read() {
    assert!(!parse("width:>1920").unwrap().filters.keeps(Kind::Folder));
    assert_eq!(kept(&the_listing(), "width:>1920"), "a.txt,c.md,B.txt");
}

#[test]
fn a_property_or_marks_filter_that_glint_query_refuses_keeps_nothing_without_a_reader() {
    for bad in ["width:wide", "taken:yesterday", "label:", "has:size"] {
        assert!(parse(bad).is_err(), "{bad}");
        assert_eq!(kept(&the_listing(), bad), "", "{bad}");
    }
}

#[test]
fn a_plus_sign_is_refused_as_glint_query_refuses_it() {
    for (key, value) in [
        ("width", "+5"),
        ("width", ">=+5"),
        ("duration", "1:+5"),
        ("duration", "+5"),
    ] {
        assert!(prop_test(key, value, 0).is_none(), "{key}:{value}");
    }
}

#[test]
fn a_number_past_what_glint_query_holds_is_refused() {
    for bad in [
        "width:<99999999999999999999",
        "duration:<999999999999999999:00",
        "taken:99999999999999999999d",
    ] {
        let (key, value) = bad.split_once(':').unwrap();
        assert!(parse(bad).is_err() && prop_test(key, value, 0).is_none(), "{bad}");
    }
    for bad in ["dm:99999999999999999999d", "size:<=99999999999999999999"] {
        assert!(parse(bad).is_err(), "{bad}");
        assert_eq!(kept(&the_listing(), bad), "", "{bad}");
    }
}

#[test]
fn years_below_100_are_those_years() {
    let taken = |ms| MediaFacts {
        taken: Some(ms),
        ..MediaFacts::default()
    };
    let in_24 = prop_test("taken", "0024", 0).unwrap();
    assert!(in_24(&taken(midnight(24, 3, 1))) && !in_24(&taken(midnight(1924, 7, 1))));
    let leap_day = Taken::Days {
        from: Day::new(0, 2, 29),
        to: Day::new(0, 3, 1),
    };
    assert_eq!(
        parse("taken:0000-02-29").unwrap().filters.props(),
        [Prop::Taken(leap_day)]
    );
    assert!(prop_test("taken", "0000-02-29", 0).unwrap()(&taken(
        midnight(0, 2, 29) + 1
    )));
}

#[test]
fn file_and_folder_with_a_value_are_name_terms() {
    assert_eq!(parse("files:x").unwrap().names, ["files:x"]);
    assert!(!has_filter_or_path("files:x") && !has_filter_or_path("folder:x"));
}

#[test]
fn a_property_key_has_any_ascii_case() {
    let photo = MediaFacts {
        width: Some(5),
        ..MediaFacts::default()
    };
    assert!(prop_test("Width", "5", 0).is_some_and(|t| t(&photo)));
}

#[test]
fn a_size_below_0_or_a_long_part_after_a_colon_keeps_nothing() {
    for bad in ["size:<0", "duration:0:120"] {
        assert!(parse(bad).is_err(), "{bad}");
        assert_eq!(kept(&[entry("empty.txt")], bad), "", "{bad}");
    }
}

#[test]
fn an_i_is_found_with_or_without_its_dot() {
    let list = [
        entry("İstanbul.txt"),
        entry("istanbul.md"),
        entry("IŞIK.txt"),
        entry("ılık.txt"),
    ];
    assert_eq!(kept(&list, "istanbul"), "İstanbul.txt,istanbul.md");
    assert_eq!(kept(&list, "İSTANBUL"), "İstanbul.txt,istanbul.md");
    assert_eq!(kept(&list, "?stanbul.*"), "İstanbul.txt,istanbul.md");
    assert_eq!(kept(&list, "ışık"), "IŞIK.txt");
    assert_eq!(kept(&list, "ILIK ext:txt"), "ılık.txt");
    // The listing's own lowercase names tell files apart, so they stay as Windows has them.
    assert_ne!(list[0].lower, "istanbul.txt");
    let song = MediaFacts {
        artist: Some("İbrahim".into()),
        ..MediaFacts::default()
    };
    for typed in ["ibrahim", "İBRAHİM"] {
        assert!(prop_test("artist", typed, 0).is_some_and(|t| t(&song)), "{typed}");
    }
}
