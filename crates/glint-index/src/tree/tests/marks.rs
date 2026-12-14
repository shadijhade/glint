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
    assert_eq!(
        low(tree.tag_counts()),
        [("work".to_string(), 4), ("home".to_string(), 1)]
    );
    assert_eq!(
        low(tree.label_counts()),
        [("red".to_string(), 2), ("blue".to_string(), 1)]
    );
    assert_eq!(tree.comments(), 2);
    // Alike in any case is one, spelled as most items spell it, and of spellings used alike as the first in code
    // point order.
    tree.remove_record(51);
    tree.remove_record(52);
    assert_eq!(tree.tag_counts(), [("Work".to_string(), 2), ("home".to_string(), 1)]);
    assert_eq!(tree.label_counts(), [("Red".to_string(), 1)]);
    tree.remove_record(50);
    assert!(tree.tag_counts().is_empty() && tree.label_counts().is_empty());
    assert_eq!(tree.comments(), 0);
}

/// Each tree's map of marks meets its records in an order of its own, as the index does each time it starts.
#[test]
fn a_name_spelled_two_ways_is_shown_the_same_way_every_time() {
    let counts = |tags: &[&str]| {
        let mut tree = sample();
        for (n, tags) in (50..).zip(tags) {
            tree.set_record(n, &marked_file("", tags, ""));
        }
        tree.tag_counts()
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
