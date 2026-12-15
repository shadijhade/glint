use super::*;

fn marked_file(label: &str, tags: &str, comment: &str) -> RecordState {
    let opt = |s: &str| (!s.is_empty()).then(|| s.to_string());
    RecordState {
        label: opt(label),
        tags: opt(tags),
        comment: opt(comment),
        ..file(1, &[(ROOT, "m.txt")])
    }
}

#[test]
fn a_records_marks_come_and_go_with_it() {
    let mut tree = sample();
    tree.set_record(50, &marked_file("Red", "a", ""));
    assert_eq!(
        tree.marked(50),
        Some(&Marked {
            label: "Red".into(),
            tags: "a".into(),
            comment: "".into()
        })
    );
    tree.set_record(50, &marked_file("", "", ""));
    assert_eq!(tree.marked(50), None);
    tree.set_record(50, &marked_file("Red", "", "c"));
    tree.remove_record(50);
    assert_eq!(tree.marked(50), None);
}

#[test]
fn tags_and_labels_and_comments_are_counted_from_the_marks() {
    let low = |v: Vec<(String, u64)>| v.into_iter().map(|(t, c)| (t.to_lowercase(), c)).collect::<Vec<_>>();
    let mut tree = sample();
    tree.set_record(50, &marked_file("Red", "Work\nhome\nwork", "c"));
    tree.set_record(51, &marked_file("red", "work", ""));
    tree.set_record(52, &marked_file("Blue", "WORK", "d"));
    // 50 has work twice, and is one item that has it.
    assert_eq!(
        low(tree.tag_counts(every())),
        [("work".to_string(), 3), ("home".to_string(), 1)]
    );
    assert_eq!(
        low(tree.label_counts(every())),
        [("red".to_string(), 2), ("blue".to_string(), 1)]
    );
    assert_eq!(tree.comments(every()), 2);
    // Alike in any case is one, spelled as most items spell it, and of spellings used alike as the first in code
    // point order.
    tree.remove_record(51);
    tree.remove_record(52);
    assert_eq!(
        tree.tag_counts(every()),
        [("home".to_string(), 1), ("Work".to_string(), 1)]
    );
    assert_eq!(tree.label_counts(every()), [("Red".to_string(), 1)]);
    tree.remove_record(50);
    assert!(tree.tag_counts(every()).is_empty() && tree.label_counts(every()).is_empty());
    assert_eq!(tree.comments(every()), 0);
}

/// A record can be in use with no name a search reaches: its folder's record now holds another file, it waits in
/// `$Extend\$Deleted` for its last handle to close, or its folder went first. The sidebar says how many items a
/// search for the tag finds, so the counts leave such records out, and an item counts once for a tag it has twice.
#[test]
fn the_counts_are_of_what_a_search_finds() {
    let mut tree = sample();
    let marked = |state: RecordState| RecordState {
        label: Some("Red".into()),
        tags: Some("work".into()),
        comment: Some("c".into()),
        ..state
    };
    tree.set_record(22, &marked(file(1, &[(21, "a.txt")])));
    tree.set_record(26, &marked(file(1, &[(25, "c.pdf")])));
    tree.set_record(
        60,
        &marked(RecordState {
            names: vec![(make_ref(21, 9), "stale.txt".into())],
            ..file(1, &[])
        }),
    );
    tree.set_record(29, &dir(1, &[(11, "$Deleted")]));
    tree.set_record(61, &marked(file(1, &[(29, "$DeleteA1B2")])));
    tree.set_record(40, &dir(1, &[(30, "Shoot")]));
    tree.set_record(62, &marked(file(1, &[(40, "take.png")])));
    tree.remove_record(40);
    tree.set_record(
        63,
        &RecordState {
            label: Some("Work".into()),
            tags: Some("work\nWork".into()),
            ..file(1, &[(30, "twice.txt")])
        },
    );
    // `tag:work` finds an item labelled Work too, and one labelled Blue is no tag's.
    tree.set_record(
        64,
        &RecordState {
            label: Some("work".into()),
            ..file(1, &[(30, "labelled.txt")])
        },
    );
    tree.set_record(
        65,
        &RecordState {
            label: Some("Blue".into()),
            ..file(1, &[(30, "blue.txt")])
        },
    );
    // c.pdf is in a hidden folder, below docs; twice.txt, labelled.txt and blue.txt are in Data.
    for hidden in [true, false] {
        for excluded in [&[][..], &["docs"], &["Data"], &[r"Users\me\docs"]] {
            let excludes = Excludes::new(&excluded.iter().map(ToString::to_string).collect::<Vec<_>>());
            let counting = Counting {
                hidden,
                excludes: &excludes,
            };
            let found = |query: &str| find(&tree, query, ROOT, hidden, excluded).len() as u64;
            let case = format!("hidden {hidden}, excluded {excluded:?}");
            let one = |name: &str, n: u64| if n == 0 { vec![] } else { vec![(name.to_string(), n)] };
            assert_eq!(tree.tag_counts(counting), one("work", found("tag:work")), "{case}");
            let mut labels = [
                one("Red", found("label:red")),
                one("Work", found("label:work")),
                one("Blue", found("label:blue")),
            ]
            .concat();
            labels.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.to_lowercase().cmp(&b.0.to_lowercase())));
            assert_eq!(tree.label_counts(counting), labels, "{case}");
            assert_eq!(tree.comments(counting), found("has:comment"), "{case}");
        }
    }
    assert_eq!(
        find(&tree, "tag:work", ROOT, true, &[]),
        [
            r"Data\labelled.txt",
            r"Data\twice.txt",
            r"Users\me\a.txt",
            r"Users\me\docs\.hidden\c.pdf"
        ]
    );
}

/// What a search of the whole drive finds: hidden items too, nothing excluded.
fn every() -> Counting<'static> {
    static NOTHING: std::sync::LazyLock<Excludes> = std::sync::LazyLock::new(Excludes::default);
    Counting {
        hidden: true,
        excludes: &NOTHING,
    }
}

/// Each tree's map of marks meets its records in an order of its own, as the index does each time it starts.
#[test]
fn a_name_spelled_two_ways_is_shown_the_same_way_every_time() {
    let counts = |tags: &[&str]| {
        let mut tree = sample();
        for (n, tags) in (50..).zip(tags) {
            tree.set_record(n, &marked_file("", tags, ""));
        }
        tree.tag_counts(every())
    };
    for _ in 0..64 {
        assert_eq!(counts(&["work", "Work"]), [("Work".to_string(), 2)]);
        assert_eq!(counts(&["Work", "work", "work"]), [("work".to_string(), 3)]);
    }
}

#[test]
fn a_far_record_keeps_what_was_read_for_it() {
    let mut tree = sample();
    tree.set_marks(
        50,
        Marked {
            label: "L".into(),
            tags: "old".into(),
            comment: "read".into(),
        },
    );
    tree.set_record(
        50,
        &RecordState {
            far: true,
            ..marked_file("", "new", "")
        },
    );
    assert_eq!(
        tree.marked(50),
        Some(&Marked {
            label: "L".into(),
            tags: "new".into(),
            comment: "read".into()
        })
    );
    assert!(tree.far.contains(&50));
    tree.set_record(50, &marked_file("", "new", ""));
    assert_eq!(
        tree.marked(50),
        Some(&Marked {
            tags: "new".into(),
            ..Default::default()
        })
    );
    assert!(!tree.far.contains(&50));
}

#[test]
fn set_marks_with_nothing_removes_the_marks_and_the_far() {
    let mut tree = sample();
    tree.set_record(
        50,
        &RecordState {
            far: true,
            ..marked_file("", "t", "")
        },
    );
    assert!(tree.far.contains(&50));
    tree.set_marks(50, Marked::default());
    assert_eq!(tree.marked(50), None);
    assert!(!tree.far.contains(&50));
}

#[test]
fn the_builder_adds_up_a_records_tags_and_an_extensions_comment_and_remembers_far() {
    let mut builder = Builder::new(100);
    builder.record(50, 1, false, 0x20, 0);
    builder.tags(50, "a".into());
    builder.comment(50, "note".into());
    builder.far(50);
    let tree = builder.tree;
    assert_eq!(
        tree.marked(50),
        Some(&Marked {
            label: "".into(),
            tags: "a".into(),
            comment: "note".into()
        })
    );
    assert!(tree.far.contains(&50));
}

/// What `search_marks` finds for `query`'s names and filters and these `words`: each path with how it was found.
fn found_by_marks(
    tree: &Tree,
    query: &str,
    words: &[&str],
    scope: u32,
    hidden: bool,
    excl: &[&str],
) -> Vec<(String, u8)> {
    let glint_query::Query { names, filters } = glint_query::parse(query).unwrap();
    let matcher = NameMatcher::from_terms(names);
    let excludes = Excludes::new(&excl.iter().map(ToString::to_string).collect::<Vec<_>>());
    let words: Vec<String> = words.iter().map(|w| fold(w)).collect();
    let search = Search {
        matcher: &matcher,
        filters: &filters,
        now: 134_116_992_000_000_000,
        scopes: &[scope],
        hidden,
        excludes: &excludes,
    };
    let mut cache = HashMap::new();
    tree.search_marks(&search, &words, &|| false)
        .into_iter()
        .map(|(id, by)| (text(tree.path(id, &mut cache)), by))
        .collect()
}

#[test]
fn a_word_in_a_comment_or_a_tag_or_the_label_finds_the_file_and_says_how() {
    let mut tree = sample();
    tree.set_marks(22, marks_of("", "", "LACP rate fast"));
    tree.set_marks(24, marks_of("", "Net\nWork", "slow"));
    tree.set_marks(31, marks_of("Netplan", "", ""));
    tree.set_marks(26, marks_of("", "شبكة المنزل", "ملاحظة عن الشبكة"));
    let find = |words: &[&str]| found_by_marks(&tree, "zzq", words, ROOT, true, &[]);
    let one = |path: &str, by| vec![(path.to_string(), by)];
    assert_eq!(find(&["lacp"]), one(r"Users\me\a.txt", HIT_BY_COMMENT));
    assert_eq!(find(&["ACP", "FAST"]), one(r"Users\me\a.txt", HIT_BY_COMMENT));
    assert_eq!(find(&["work"]), one(r"Users\me\docs\b.pdf", HIT_BY_TAG));
    assert_eq!(find(&["plan"]), one(r"Data\big.bin", HIT_BY_TAG));
    assert_eq!(
        find(&["net", "slow"]),
        one(r"Users\me\docs\b.pdf", HIT_BY_COMMENT | HIT_BY_TAG)
    );
    assert_eq!(find(&["lacp", "work"]), vec![]);
    assert_eq!(find(&["nothing"]), vec![]);
    assert_eq!(
        find(&["شبكة"]),
        one(r"Users\me\docs\.hidden\c.pdf", HIT_BY_COMMENT | HIT_BY_TAG)
    );
    assert_eq!(find(&["منزل"]), one(r"Users\me\docs\.hidden\c.pdf", HIT_BY_TAG));
}

#[test]
fn a_name_that_holds_the_word_is_left_out_and_no_words_find_nothing() {
    let mut tree = sample();
    tree.set_marks(22, marks_of("", "", "a note"));
    tree.set_marks(24, marks_of("", "", "a note"));
    let by_a = found_by_marks(&tree, "a", &["a"], ROOT, true, &[]);
    assert_eq!(
        by_a,
        vec![(r"Users\me\docs\b.pdf".to_string(), HIT_BY_COMMENT)],
        "a.txt is the name search's"
    );
    let both = found_by_marks(&tree, "pdf", &["note"], ROOT, true, &[]);
    assert_eq!(
        both,
        vec![(r"Users\me\a.txt".to_string(), HIT_BY_COMMENT)],
        "b.pdf is the name search's"
    );
    assert_eq!(found_by_marks(&tree, "a", &[], ROOT, true, &[]), vec![]);
}

#[test]
fn marks_found_obey_scope_hidden_excludes_filters_removal_and_every_name() {
    fn paths(tree: &Tree, query: &str, scope: u32, hidden: bool, excl: &[&str]) -> Vec<String> {
        found_by_marks(tree, query, &["kw"], scope, hidden, excl)
            .into_iter()
            .map(|(p, _)| p)
            .collect()
    }
    let mut tree = sample();
    tree.set_marks(22, marks_of("Red", "", "kw"));
    tree.set_marks(24, marks_of("Blue", "", "kw"));
    tree.set_marks(26, marks_of("Red", "", "kw"));
    assert_eq!(paths(&tree, "zzq", ROOT, true, &[]).len(), 3);
    assert_eq!(
        paths(&tree, "zzq", 23, true, &[]),
        [r"Users\me\docs\b.pdf", r"Users\me\docs\.hidden\c.pdf"]
    );
    assert_eq!(
        paths(&tree, "zzq", ROOT, false, &[]),
        [r"Users\me\a.txt", r"Users\me\docs\b.pdf"]
    );
    assert_eq!(paths(&tree, "zzq", ROOT, true, &["docs"]), [r"Users\me\a.txt"]);
    assert_eq!(
        paths(&tree, "zzq ext:pdf", ROOT, true, &[]),
        [r"Users\me\docs\b.pdf", r"Users\me\docs\.hidden\c.pdf"]
    );
    assert_eq!(
        paths(&tree, "zzq label:red", ROOT, true, &[]),
        [r"Users\me\a.txt", r"Users\me\docs\.hidden\c.pdf"]
    );
    tree.remove_record(22);
    assert_eq!(paths(&tree, "zzq", ROOT, true, &[]).len(), 2);
    // Two names (hard links): found by each in scope.
    let twice = RecordState {
        comment: Some("kw".into()),
        ..file(1, &[(21, "x1.txt"), (23, "x2.txt")])
    };
    tree.set_record(50, &twice);
    assert_eq!(paths(&tree, "zzq", ROOT, true, &[]).len(), 4);
    assert_eq!(
        paths(&tree, "x1", ROOT, true, &[]).len(),
        3,
        "x1.txt is the name search's"
    );
    assert_eq!(paths(&tree, "zzq", 23, true, &[]).len(), 3);
    assert_eq!(
        paths(&tree, "zzq", 21, true, &[]).len(),
        4,
        "21 is me: both names are below it"
    );
}
