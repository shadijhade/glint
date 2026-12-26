use crate::values::{age, range, seconds, size, whole};
use crate::*;

/// A file named `name` of `size` bytes, modified `age_secs` seconds ago.
fn file(name: &[u8], size: u64, age_secs: i64) -> Item<'_> {
    Item {
        name,
        folded: None,
        kind: Kind::File,
        size: Some(size),
        age_secs,
    }
}

/// A folder named `name`, modified `age_secs` seconds ago.
fn folder(name: &[u8], age_secs: i64) -> Item<'_> {
    Item {
        kind: Kind::Folder,
        size: None,
        ..file(name, 0, age_secs)
    }
}

/// Less than `n`.
fn below(n: u64) -> Range {
    Range {
        min: None,
        max: Some(n - 1),
    }
}

/// More than `n`.
fn above(n: u64) -> Range {
    Range {
        min: Some(n + 1),
        max: None,
    }
}

#[test]
fn reads_filters_and_applies_them() {
    let Query { names, filters: f } = parse("report ext:PDF;.docx size:>10mb dm:7d").unwrap();
    assert_eq!(names, ["report"]);
    assert_eq!(f.exts(), ["pdf", "docx"]);
    assert_eq!((f.size(), f.age()), (above(10 << 20), below(7 * 86_400)));
    assert!(f.accepts(file(b"Q3.PDF", 11 << 20, 3600)));
    assert!(!f.accepts(file(b"Q3.pdf", 10 << 20, 3600)), "not bigger than 10 MB");
    assert!(!f.accepts(file(b"Q3.pdf", 11 << 20, 8 * 86_400)), "too old");
    let folder_of = |size| Item {
        kind: Kind::Folder,
        size,
        ..file(b"Q3.pdf", 0, 3600)
    };
    assert!(!f.accepts(folder_of(None)), "a size by itself means files");
    assert!(!f.accepts(folder_of(Some(11 << 20))), "whatever a folder's total is");
    assert!(!f.accepts(file(b"Q3.pdfx", 11 << 20, 3600)));
    let Query { names, filters: f } = parse("folder: dm:>1y size:<=1.5gb").unwrap();
    assert_eq!(names, Vec::<String>::new());
    assert_eq!(
        (f.keeps(Kind::File), f.age(), f.size()),
        (
            false,
            above(365 * 86_400),
            Range {
                min: None,
                max: Some(3 << 29)
            }
        )
    );
    // A folder whose size isn't known matches no size filter.
    assert!(!f.accepts(folder(b"old", 400 * 86_400)));
    assert_eq!(
        parse("C:x \"a:b\"").unwrap().names,
        ["C:x", "a:b"],
        "not filters: names"
    );
    assert!(parse("size:big").is_err() && parse("dm:7").is_err() && parse("size:").is_err());
    assert_eq!(parse("ext: file:"), parse("file:"), "an empty ext: adds nothing");
}

#[test]
fn an_age_reads_its_operator_as_written() {
    let age = |query: &str| parse(query).map(|q| q.filters.age());
    let week = 7 * 86_400;
    assert_eq!(age("dm:7d"), Ok(below(week)));
    assert_eq!(age("dm:<7d"), Ok(below(week)));
    assert_eq!(
        age("dm:<=7d"),
        Ok(Range {
            min: None,
            max: Some(week)
        })
    );
    assert_eq!(age("dm:>7d"), Ok(above(week)));
    assert_eq!(
        age("dm:>=7d"),
        Ok(Range {
            min: Some(week),
            max: None
        })
    );
    // Nothing was modified less than no time ago, and an item is seldom exactly so old.
    for bad in [
        "dm:0d", "dm:<0h", "dm:=7d", "dm:==7d", "dm:<>7d", "dm:=>7d", "dm:>>7d", "dm:><7d", "dm:=<7d",
    ] {
        assert_eq!(parse(bad), Err(QueryError::Modified(bad.into())), "{bad}");
    }
    let taken = |query: &str| parse(query).map(|q| q.filters.props().to_vec());
    assert_eq!(
        taken("taken:>=7d"),
        Ok(vec![Prop::Taken(Taken::Age(Range {
            min: Some(week),
            max: None
        }))])
    );
    for bad in ["taken:=7d", "taken:>>7d", "taken:<>7d", "taken:0d"] {
        assert_eq!(parse(bad), Err(QueryError::Date(bad.into())), "{bad}");
    }
}

#[test]
fn a_taken_age_reads_as_a_modified_one() {
    for value in ["7d", "<7d", "<=7d", ">1y", ">=1y", "12h"] {
        let modified = parse(&format!("dm:{value}")).unwrap().filters.age();
        let taken = parse(&format!("taken:{value}")).unwrap().filters;
        assert_eq!(taken.props(), [Prop::Taken(Taken::Age(modified))], "{value}");
    }
}

#[test]
fn a_time_after_now_is_newer_than_any_age() {
    let newer = parse("dm:7d").unwrap().filters;
    let older = parse("dm:>=0h").unwrap().filters;
    assert!(newer.accepts(file(b"x", 1, -5)) && !older.accepts(file(b"x", 1, -5)));
    assert!(older.accepts(file(b"x", 1, 0)));
}

#[test]
fn an_age_is_counted_in_whole_seconds_of_either_unit_and_saturates_at_the_ends() {
    assert_eq!(age_secs(1_999, 0, TimeUnit::Millis), 1);
    assert_eq!(age_secs(0, 10_000_000, TimeUnit::Ticks), -1);
    assert_eq!(age_secs(5, i64::MIN, TimeUnit::Millis), i64::MAX / 1_000);
    assert_eq!(age_secs(-5, i64::MAX, TimeUnit::Ticks), i64::MIN / 10_000_000);
    let (recent, old) = (parse("dm:7d").unwrap().filters, parse("dm:>1y").unwrap().filters);
    let modified = |at| file(b"x", 1, age_secs(1_765_000_000_000, at, TimeUnit::Millis));
    assert!(!recent.accepts(modified(i64::MIN)) && old.accepts(modified(i64::MIN)));
    assert!(recent.accepts(modified(i64::MAX)) && !old.accepts(modified(i64::MAX)));
}

#[test]
fn a_size_below_0_bytes_is_refused_rather_than_read_as_empty_files() {
    for bad in ["size:<0", "size:<0b", "size:<0kb"] {
        assert_eq!(parse(bad), Err(QueryError::Size(bad.into())), "{bad}");
    }
    assert_eq!(parse("size:<1").unwrap().filters.size().max, Some(0));
}

#[test]
fn a_size_takes_only_the_operators_it_names() {
    for bad in ["size:=>5", "size:<>5", "size:==5", "size:>>5", "size:=<5", "size:><5"] {
        assert_eq!(parse(bad), Err(QueryError::Size(bad.into())), "{bad}");
    }
    let size = |query: &str| parse(query).unwrap().filters.size();
    assert_eq!(size("size:=5kb"), size("size:5kb"));
}

#[test]
fn every_size_dm_file_and_folder_term_holds() {
    let f = |query: &str| parse(query).unwrap().filters;
    assert_eq!(f("size:>2mb size:>1mb").size(), above(2 << 20));
    assert_eq!(f("size:>1mb size:>2mb").size(), above(2 << 20));
    let exactly = |n| Range {
        min: Some(n),
        max: Some(n),
    };
    assert_eq!(f("size:10 size:<25").size(), exactly(10));
    let apart = f("size:30 size:20");
    assert!(!apart.accepts(file(b"a", 20, 0)) && !apart.accepts(file(b"a", 30, 0)));
    assert_eq!(f("dm:1d dm:2w").age(), below(86_400));
    assert_eq!(f("dm:2w dm:1d").age(), below(86_400));
    assert_eq!(
        f("dm:>1d dm:<2w").age(),
        Range {
            min: Some(86_401),
            max: Some(14 * 86_400 - 1)
        }
    );
    for both in ["file: folder:", "folder: file:"] {
        let both = f(both);
        assert!(!both.keeps(Kind::File) && !both.keeps(Kind::Folder));
    }
    assert_eq!(f("ext:txt ext:md").exts(), ["txt", "md"], "ext: terms add extensions");
}

#[test]
fn a_number_takes_no_sign() {
    for bad in [
        "width:+5",
        "width:>=+5",
        "height:+1080",
        "duration:1:+5",
        "duration:+1:30",
        "duration:+5",
        "size:+5",
        "dm:+7d",
        "taken:+7d",
        "taken:+2024",
    ] {
        assert!(parse(bad).is_err(), "{bad}");
    }
}

#[test]
fn a_number_past_the_largest_is_refused() {
    for bad in [
        "size:99999999999999999999",
        "size:<=99999999999999999999",
        "size:16777216tb",
        "size:18446744073709551615.5",
        "size:>18446744073709551615",
        "width:>18446744073709551615",
        "duration:99999999999999999999",
        "duration:5124095576030432h",
        "duration:5124095576030432.5h",
        "duration:>18446744073709551615",
    ] {
        assert!(parse(bad).is_err(), "{bad}");
    }
    let size = |query: &str| parse(query).unwrap().filters.size();
    assert_eq!(size("size:18446744073709551615").max, Some(u64::MAX));
    assert_eq!(size("size:>=16777215tb").min, Some(16_777_215 << 40));
    assert_eq!(
        parse("duration:5124095576030431h").unwrap().filters.props(),
        [Prop::Duration(Range {
            min: Some(18_446_744_073_709_551_600),
            max: Some(18_446_744_073_709_551_600)
        })]
    );
}

#[test]
fn the_filters_say_which_kinds_of_item_can_pass() {
    let keeps = |query: &str| {
        let f = parse(query).unwrap().filters;
        (f.keeps(Kind::File), f.keeps(Kind::Folder))
    };
    assert_eq!(keeps("ext:pdf dm:7d label:red"), (true, true));
    assert_eq!(keeps("file:"), (true, false));
    assert_eq!(keeps("size:>1kb"), (true, false), "a size by itself means files");
    assert_eq!(keeps("width:>1"), (true, false), "or a width");
    assert_eq!(keeps("folder:"), (false, true));
    assert_eq!(keeps("folder: size:>1kb"), (false, true), "a folder's total is a size");
}

#[test]
fn a_size_filter_keeps_a_folder_only_by_a_known_size() {
    let below = parse("folder: size:<1kb").unwrap().filters;
    let sized_folder = |size| Item {
        kind: Kind::Folder,
        size,
        ..file(b"x", 0, 0)
    };
    assert!(below.accepts(sized_folder(Some(512))), "a total under 1 KB");
    assert!(!below.accepts(sized_folder(Some(2 * 1024))));
    assert!(!below.accepts(sized_folder(None)), "an unknown size is not 0 bytes");
    assert!(
        Filters::default().accepts(sized_folder(None)),
        "no size filter keeps every folder"
    );
}

#[test]
fn ext_size_dm_file_and_folder_are_the_filter_terms() {
    for query in ["ext:pdf", "size:>1", "dm:7d", "file:", "folder:"] {
        let filters = parse(query).unwrap().filters;
        assert!(filters.has_filter_terms() && !filters.is_empty(), "{query}");
    }
    for query in ["width:>1", "label:red", "has:tag"] {
        let filters = parse(query).unwrap().filters;
        assert!(!filters.has_filter_terms() && !filters.is_empty(), "{query}");
    }
    let filters = parse("ext:pdf label:red").unwrap().filters;
    let without = filters.clone().with_marks(MarksFilter::default());
    assert_eq!((without.exts(), without.marks().is_empty()), (filters.exts(), true));
}

#[test]
fn only_the_first_part_of_a_length_has_more_than_two_digits() {
    for bad in ["duration:0:120", "duration:00:00:300", "duration:1:120"] {
        assert_eq!(parse(bad), Err(QueryError::Duration(bad.into())), "{bad}");
    }
    let exactly = |n| {
        Prop::Duration(Range {
            min: Some(n),
            max: Some(n),
        })
    };
    assert_eq!(parse("duration:120:00").unwrap().filters.props(), [exactly(7200)]);
    assert_eq!(parse("duration:0:59").unwrap().filters.props(), [exactly(59)]);
}

#[test]
fn reads_what_photos_videos_and_songs_say() {
    let props = |query: &str| parse(query).unwrap().filters.props().to_vec();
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
    assert_eq!(props("taken:2024"), [days(Day::new(2024, 1, 1), Day::new(2025, 1, 1))]);
    assert_eq!(
        props("taken:2024-12"),
        [days(Day::new(2024, 12, 1), Day::new(2025, 1, 1))]
    );
    assert_eq!(
        props("taken:2024-02-29"),
        [days(Day::new(2024, 2, 29), Day::new(2024, 3, 1))],
        "a leap day"
    );
    assert_eq!(
        props("taken:2023-12-31"),
        [days(Day::new(2023, 12, 31), Day::new(2024, 1, 1))]
    );
    assert_eq!(
        props("taken:>2023-06 taken:<=2024"),
        [days(Day::new(2023, 7, 1), None), days(None, Day::new(2025, 1, 1))]
    );
    assert_eq!(
        props("taken:>=2024-06-15 taken:<2020"),
        [days(Day::new(2024, 6, 15), None), days(None, Day::new(2020, 1, 1))]
    );
    assert_eq!(
        props("taken:7d taken:>1y"),
        [
            Prop::Taken(Taken::Age(below(7 * 86_400))),
            Prop::Taken(Taken::Age(above(365 * 86_400)))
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
        "duration:999999999999999999:00",
        "taken:2023-02-29",
        "taken:2024-13",
        "taken:24",
        "taken:yesterday",
    ] {
        assert!(parse(bad).is_err(), "{bad}");
    }
    let Query { names, filters } = parse("holiday width:>1000 ext:jpg").unwrap();
    assert_eq!(
        (names, filters.exts().to_vec(), filters.keeps(Kind::Folder)),
        (vec!["holiday".to_string()], vec!["jpg".to_string()], false)
    );
    assert_eq!(
        without_props(r#"holiday "q3 final" width:>1000 ext:jpg Taken:2024 "camera:eos r5""#),
        r#"holiday "q3 final" ext:jpg"#
    );
    assert_eq!(without_props("artist:x"), "");
}

#[test]
fn a_day_is_one_the_calendar_has() {
    let day = Day::new(2024, 2, 29).unwrap();
    assert_eq!((day.year(), day.month(), day.day()), (2024, 2, 29));
    for (year, month, day) in [(2023, 2, 29), (2024, 13, 1), (2024, 0, 1), (2024, 4, 31), (2024, 1, 0)] {
        assert_eq!(Day::new(year, month, day), None, "{year}-{month}-{day}");
    }
    assert_eq!(day.next(), Day::new(2024, 3, 1));
    assert_eq!(Day::new(1999, 12, 31).unwrap().next(), Day::new(2000, 1, 1));
    assert_eq!(Day::new(i32::MAX, 12, 31).unwrap().next(), None);
    assert!(Day::new(2024, 1, 31) < Day::new(2024, 2, 1));
}

const MARKS_FIXTURE: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tests/fixtures/marks-filter.txt"
));

fn marks(query: &str) -> MarksFilter {
    let Query { names, filters } = parse(query).unwrap();
    assert!(names.is_empty(), "{query}");
    filters.marks().clone()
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
        let Query { names, filters } = parse(f[0]).unwrap_or_else(|e| panic!("line {}: {e}", n + 1));
        assert!(names.is_empty(), "line {}", n + 1);
        let (tags, comment) = (f[2].replace(',', "\n"), f[3].replace("\\n", "\n"));
        assert_eq!(
            filters.marks().accepts_tags(f[1], tags.lines(), &comment),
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
    let Query { names, filters } = parse("!ext:pdf").unwrap();
    assert_eq!(names, vec!["!ext:pdf".to_string()]);
    assert!(filters.is_empty());
    assert_eq!(marks("LABEL:Red"), marks("label:red"));
    assert_eq!(marks("LABEL:Red").yes.labels, vec![vec!["red".to_string()]]);
    for bad in ["label:", "!comment:", "has:size"] {
        let e = parse(bad).unwrap_err().to_string();
        assert!(e.contains(bad.trim_start_matches('!')), "{e}");
    }
    assert!(!parse("has:comment").unwrap().filters.is_empty());
}

/// A window translates a malformed filter's text by its template and puts the term in itself.
#[test]
fn a_malformed_filters_text_is_its_template_with_the_term_in_it() {
    let size = parse("size:big").unwrap_err();
    assert_eq!(size.term(), "size:big");
    assert_eq!(size.template(), "“{term}”: a size goes like size:>10mb or size:<=1gb");
    assert_eq!(
        size.to_string(),
        "“size:big”: a size goes like size:>10mb or size:<=1gb"
    );
    let path = parse("path:").unwrap_err();
    assert_eq!((path.term(), path.to_string()), ("", path.template().to_string()));
    assert!(path.template().contains(r"path:Users\me"), "{}", path.template());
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
    assert!(none.accepts_tags("", "".lines(), ""));
    assert!(none.accepts_tags("Red", "a\nb".lines(), "x"));
    let f = marks("label:red tag:work comment:x has:mark !tag:\u{0645}\u{0647}\u{0645}");
    assert!(!f.accepts_tags("", "".lines(), ""));
    assert!(!f.accepts_tags(
        "\u{0645}\u{0647}\u{0645}",
        "\u{0645}\u{0647}\u{0645}".lines(),
        &"x".repeat(4096)
    ));
    assert!(marks("comment:x").accepts_tags("", "".lines(), &"x".repeat(4096)));
}

/// `5`, or `-` for none.
fn end(text: &str) -> Option<u64> {
    (text != "-").then(|| u64::from(text.parse::<u32>().unwrap()))
}

#[test]
fn the_filter_syntax_fixture_cases_all_hold() {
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
                    "whole" => range(f[2], whole),
                    "seconds" => range(f[2], seconds),
                    "size" => range(f[2], size),
                    "age" => age(f[2]),
                    other => panic!("{at}: number {other}"),
                };
                let got = got.map_or_else(
                    || "none".to_string(),
                    |r| {
                        let show = |n: Option<u64>| n.map_or_else(|| "-".to_string(), |n| n.to_string());
                        format!("{}..{}", show(r.min), show(r.max))
                    },
                );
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

#[test]
fn path_terms_are_cleaned_and_a_path_filter_is_kept() {
    assert!(
        is_path_term(r"src\lib") && is_path_term("src/lib") && is_path_term("PATH:docs") && !is_path_term("report.pdf")
    );
    assert_eq!(clean_term("path:C://Users//me/"), r"C:\Users\me");
    assert_eq!(clean_term(r"\\?\C:\"), r"C:\", "a root keeps its backslash");
    assert_eq!(clean_term("report"), "report", "names are left alone");
    assert_eq!(parse("path:src main").unwrap().names, ["path:src", "main"]);
    assert!(parse("path:").is_err());
}

#[test]
fn terms_are_told_apart_by_their_keys_whatever_their_values() {
    for t in ["width:>1920", "Taken:2024", "width:wide", "album:"] {
        assert!(is_prop_term(t) && !is_filter_term(t) && !is_marks_term(t), "{t}");
    }
    for t in ["ext:pdf", "EXT:", "size:big", "dm:7d", "file:", "Folders:"] {
        assert!(is_filter_term(t) && !is_prop_term(t) && !is_marks_term(t), "{t}");
    }
    for t in ["label:", "!TAG:old", "has:size", "cmt:x"] {
        assert!(is_marks_term(t) && !is_filter_term(t) && !is_prop_term(t), "{t}");
    }
    for t in ["report", "files:x", "!ext:pdf", "!width:5", "path:docs", r"C:\x"] {
        assert!(!is_filter_term(t) && !is_prop_term(t) && !is_marks_term(t), "{t}");
    }
}

#[test]
fn the_term_tests_agree_with_parse_and_the_without_functions() {
    let query = r#"report width:>1 label:red ext:pdf files:x !ext:pdf dm:7d "q 3" size:<1kb folder: path:a has:tag
        "camera:eos r5" album:"#;
    for t in terms(query) {
        let alone = format!("\"{t}\"");
        let read_as_filter = parse(&alone).unwrap().names.is_empty();
        assert_eq!(
            read_as_filter,
            is_filter_term(&t) || is_prop_term(&t) || is_marks_term(&t),
            "{t}"
        );
        assert_eq!(without_props(&alone).is_empty(), is_prop_term(&t), "{t}");
        assert_eq!(without_marks(&alone).is_empty(), is_marks_term(&t), "{t}");
    }
}

#[test]
fn a_property_reads_alone_as_it_reads_in_a_query() {
    for query in [
        "width:>1920",
        "Height:<=1080",
        "duration:1:30",
        "taken:>2023-06",
        "taken:7d",
        "artist: The Beatles ",
    ] {
        let (key, value) = query.split_once(':').unwrap();
        let in_query = parse(&format!("\"{query}\"")).unwrap().filters.props().to_vec();
        assert_eq!(Prop::read(key, value), Some(Ok(in_query[0].clone())), "{query}");
    }
    assert_eq!(
        Prop::read("width", "wide"),
        Some(Err(QueryError::Pixels("width:wide".into())))
    );
    assert_eq!(Prop::read("ext", "pdf"), None);
    assert_eq!(Prop::read("label", "red"), None);
}

#[test]
fn splits_terms_with_quotes() {
    assert_eq!(terms(r#"  report "q3 final"  pdf "#), ["report", "q3 final", "pdf"]);
    assert_eq!(terms("   "), Vec::<String>::new());
}

#[test]
fn terms_split_on_white_space_as_rust_defines_it() {
    assert_eq!(terms("a\u{85}b\u{a0}c\u{3000}d"), ["a", "b", "c", "d"]);
    assert_eq!(terms("a\u{feff}b"), ["a\u{feff}b"]);
}

#[test]
fn a_mark_is_text_with_something_to_see_in_it() {
    for text in ["a", " b ", "\0c", ".", "مهم", "重要", "\u{2764}\u{FE0F}", "\u{FFFD}"] {
        assert!(is_mark(text), "{text:?}");
    }
    for text in [
        "",
        " \t\r\n\u{A0}\u{3000}",
        "\0\0\0",
        "\u{7F}\u{85}",
        "\u{200B}\u{200F}\u{FEFF}",
        "\u{AD}\u{2060}\u{3164}\u{2800}",
        "\u{E0041}",
    ] {
        assert!(!is_mark(text), "{text:?}");
    }
}

#[test]
fn a_term_is_added_to_the_filter_only_when_it_is_about_marks() {
    let mut filter = MarksFilter::default();
    assert_eq!(filter.add_term("report"), Ok(false));
    assert_eq!(filter.add_term("ext:pdf"), Ok(false));
    assert_eq!(filter.add_term("!size:>1mb"), Ok(false));
    assert!(filter.is_empty());
    assert_eq!(filter.add_term("!LBL:Red;Blue"), Ok(true));
    assert_eq!(filter.no.labels, [["red", "blue"]]);
    assert_eq!(filter.add_term("tag:"), Err(QueryError::NoTag));
    assert_eq!(filter.add_term("has:size"), Err(QueryError::Has("has:size".into())));
    assert_eq!(
        filter.yes,
        MarkTerms::default(),
        "a term that doesn't read right adds nothing"
    );
}

#[test]
fn tags_are_taken_one_by_one_and_all_of_a_group_must_match() {
    let filter = marks("tag:work !tag:old label:red");
    for (label, tags, passes) in [
        ("Red", "work", true),
        ("red", "a\nwork", true),
        ("Red", "old\nwork", false),
        ("", "work", false),
        ("Red", "", false),
    ] {
        assert_eq!(
            filter.accepts_tags(label, tags.lines(), ""),
            passes,
            "{label:?} {tags:?}"
        );
    }
    assert!(filter.accepts_tags("Red", ["a", "work"].into_iter(), ""));
    assert!(!filter.accepts_tags("Red", ["old", "work"].into_iter(), ""));
}

#[test]
fn every_i_folds_to_the_same_letter() {
    // Turkish has a dotted and a dotless i, each in both cases, and a Mac writes the dotted capital as I and a dot.
    for text in ["ISIK", "ısık", "İSİK", "isik", "I\u{307}sI\u{307}k"] {
        assert_eq!(fold(text), "isik", "{text}");
    }
    // Other marks and letters stay.
    assert_eq!(fold("ÉTÉ IŞIK î Ï e\u{307}"), "été işik î ï e\u{307}");
    let f = parse("ext:KAYIT").unwrap().filters;
    let of = |name: &'static str| {
        let folded: &'static str = fold(name).leak();
        f.accepts(Item {
            folded: Some(folded.as_bytes()),
            ..file(name.as_bytes(), 0, 0)
        })
    };
    assert!(of("ses.kayıt") && of("ses.KAYIT") && !of("ses.kayak"));
}

/// Each character of a folded text is made of one that is written: `unfolded` and `places` count on it.
#[test]
fn only_a_dotted_i_is_two_characters_in_lowercase() {
    let longer = (char::MIN..=char::MAX).filter(|c| c.to_lowercase().count() != 1);
    assert_eq!(longer.collect::<Vec<_>>(), ['İ']);
    for text in ["", "İ", "I\u{307}\u{307}ı\u{307}", "e\u{307}i", "ΟΔΟΣ"] {
        assert_eq!(unfolded(text).count(), fold(text).chars().count(), "{text:?}");
    }
}

#[test]
fn a_word_is_marked_as_it_is_written() {
    for (text, words, marked) in [
        (
            "İstanbul, I\u{307}stanbul, ISTANBUL",
            &["istanbul"][..],
            &["İstanbul", "I\u{307}stanbul", "ISTANBUL"][..],
        ),
        // The places of one word come before the next one's.
        ("Işık ve ışık", &["ışık", "ve"], &["Işık", "ışık", "ve"]),
        // An i takes its dot along, and another letter leaves it.
        ("ALI\u{307}, caz\u{307}", &["ali", "caz"], &["ALI\u{307}", "caz"]),
        // Ⱥ takes three bytes in lowercase, and two as it is.
        ("Ⱥlfa beta", &["beta"], &["beta"]),
        ("beta", &["", "gamma"], &[]),
    ] {
        let words: Vec<String> = words.iter().map(|word| fold(word)).collect();
        let found: Vec<&str> = places(text, &words)
            .into_iter()
            .map(|at| text.get(at).unwrap())
            .collect();
        assert_eq!(found, marked, "{text}");
    }
}
