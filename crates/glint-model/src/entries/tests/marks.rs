use super::*;

type Row<'a> = (&'a str, Option<&'a str>, &'a [&'a str], Option<&'a str>);

fn marked(list: &[Row<'_>]) -> HashMap<String, Marks> {
    list.iter()
        .map(|(n, l, t, c)| {
            let m = Marks {
                label: l.map(String::from),
                tags: t.iter().map(ToString::to_string).collect(),
                comment: c.map(String::from),
            };
            (n.to_string(), m)
        })
        .collect()
}

fn reader(map: &HashMap<String, Marks>) -> Box<MarksOf<'_>> {
    Box::new(move |e| map.get(&e.name))
}

fn passing(query: &str, map: Option<&HashMap<String, Marks>>, files: &[&str]) -> Vec<String> {
    let of = map.map(reader);
    let test = matcher_marks(query, None, of.as_deref(), 0);
    let Some(test) = test else { return vec!["<none>".into()] };
    files
        .iter()
        .filter(|f| test(&entry(f)))
        .map(ToString::to_string)
        .collect()
}

const FILES: [&str; 5] = ["a.txt", "b.txt", "c.txt", "d.txt", "unread.txt"];

fn folder() -> HashMap<String, Marks> {
    marked(&[
        ("a.txt", Some("Red"), &[], None),
        ("b.txt", None, &["Work"], None),
        ("c.txt", Some("Work"), &[], Some("fix the LACP bond")),
        ("d.txt", None, &[], None),
    ])
}

#[test]
fn the_open_folder_is_filtered_by_marks() {
    let m = folder();
    let q = |s: &str| passing(s, Some(&m), &FILES);
    assert_eq!(q("tag:work"), ["b.txt", "c.txt"]);
    assert_eq!(q("label:red;blue"), ["a.txt"]);
    assert_eq!(q("comment:lacp"), ["c.txt"]);
    assert_eq!(q("!has:label"), ["b.txt", "d.txt", "unread.txt"]);
    assert!(!q("label:red").contains(&"unread.txt".to_string()));
    assert_eq!(q("c tag:work"), ["c.txt"]);
    assert_eq!(q("b tag:work"), ["b.txt"]);
    assert_eq!(q("has:mark"), ["a.txt", "b.txt", "c.txt"]);
}

#[test]
fn without_a_reader_marks_terms_accept_everything() {
    assert_eq!(passing("tag:work", None, &FILES).len(), 5);
    assert_eq!(passing("c tag:work", None, &FILES), ["c.txt"]);
    let none = |q: &str| matcher(q, None).map(|t| t(&entry("tag.txt")));
    assert_eq!(none("tag"), Some(true));
    assert_eq!(none("ext:pdf"), Some(false));
    assert!(matcher("", None).is_none());
}

#[test]
fn a_search_holds_a_marks_filter_only_with_a_marks_key() {
    for q in ["holiday TAG:work", "!has:comment", "lbl:red"] {
        assert!(has_marks_filter(q), "{q}");
    }
    for q in ["holiday ext:jpg", "!ext:pdf", "label", ""] {
        assert!(!has_marks_filter(q), "{q}");
    }
}

fn labels() -> Vec<Label> {
    crate::marks::default_labels()
}

fn order_by(key: SortKey, desc: bool, with: Option<&HashMap<String, Marks>>, names: &[&str]) -> Vec<String> {
    let labels = labels();
    let of = with.map(reader);
    let reads = Reads {
        size_of: None,
        taken_of: None,
        facts_of: None,
        marks: of.as_deref().map(|f| MarkReads { of: f, labels: &labels }),
    };
    let cmp = entry_order_by(Sort { key, desc }, false, false, reads, entry_itself, by_name);
    let mut list: Vec<FileEntry> = names.iter().map(|n| entry(n)).collect();
    list.sort_by(&cmp);
    list.iter().map(|e| e.name.clone()).collect()
}

#[test]
fn sorting_by_label_puts_this_pcs_labels_first_then_unknown_ones_by_name_then_none() {
    let m = marked(&[
        ("1", Some("Orange"), &[], None),
        ("2", Some("Zeta"), &[], None),
        ("3", None, &["red"], None),
        ("4", Some("Alpha"), &[], None),
        ("5", None, &[], None),
        ("6", Some("Red"), &[], None),
    ]);
    let all = ["1", "2", "3", "4", "5", "6", "7"];
    assert_eq!(
        order_by(SortKey::Label, false, Some(&m), &all),
        ["3", "6", "1", "4", "2", "5", "7"]
    );
    assert_eq!(
        order_by(SortKey::Label, true, Some(&m), &all),
        ["5", "7", "2", "4", "1", "3", "6"]
    );
}

#[test]
fn sorting_by_tags_and_comment_puts_none_last_and_leaves_a_color_tag_out() {
    let m = marked(&[
        ("1", None, &["b"], Some("zed\nfirst")),
        ("2", None, &["a", "c"], Some("apple\nzzz")),
        ("3", None, &["Red", "a"], None),
        ("4", None, &[], Some("")),
    ]);
    let all = ["1", "2", "3", "4"];
    // "a" (3, its red is the label) then "a, c" then "b", none last.
    assert_eq!(order_by(SortKey::Tags, false, Some(&m), &all), ["3", "2", "1", "4"]);
    assert_eq!(order_by(SortKey::Comment, false, Some(&m), &all), ["2", "1", "3", "4"]);
    assert_eq!(order_by(SortKey::Comment, true, Some(&m), &all), ["3", "4", "1", "2"]);
}

#[test]
fn without_marks_the_three_keys_keep_the_names_order() {
    for key in [SortKey::Label, SortKey::Tags, SortKey::Comment] {
        assert_eq!(order_by(key, false, None, &["b", "a", "c"]), ["a", "b", "c"]);
    }
}

/// `n` rows with a label (cycling the starting ones, some unknown, every seventh none), two tags and a comment,
/// and their marks.
fn many_marked(n: usize) -> (Vec<FileEntry>, HashMap<String, Marks>) {
    let names = ["Red", "Orange", "Zeta", "Green", "Alpha", "blue"];
    let list: Vec<FileEntry> = (0..n).map(|i| entry(&format!("f{:05}", (i * 7919) % n))).collect();
    let map = list
        .iter()
        .enumerate()
        .map(|(i, e)| {
            let marks = Marks {
                label: (i % 7 != 0).then(|| names[i % names.len()].to_string()),
                tags: vec![format!("t{}", i % 13), "x".into()],
                comment: Some(format!("c{}\nmore", i % 31)),
            };
            (e.name.clone(), marks)
        })
        .collect();
    (list, map)
}

#[test]
fn a_sort_by_label_asks_for_a_rows_marks_once_a_row_not_once_a_comparison() {
    let (mut list, map) = many_marked(1_000);
    let asked = std::cell::Cell::new(0usize);
    let of = |e: &FileEntry| {
        asked.set(asked.get() + 1);
        map.get(&e.name)
    };
    let labels = labels();
    let reads = Reads {
        size_of: None,
        taken_of: None,
        facts_of: None,
        marks: Some(MarkReads {
            of: &of,
            labels: &labels,
        }),
    };
    let cmp = entry_order_by(
        Sort {
            key: SortKey::Label,
            desc: false,
        },
        false,
        false,
        reads,
        entry_itself,
        by_name,
    );
    list.sort_by(&cmp);
    assert_eq!(asked.get(), 1_000, "once a row");
    // And the order is the one the unmemoized sort gave: this PC's labels first, in their order.
    let first = |e: &FileEntry| map.get(&e.name).and_then(|m| m.label.clone());
    assert_eq!(first(&list[0]).as_deref(), Some("Red"));
    assert_eq!(first(&list[999]), None);
}

/// Prints the milliseconds of 10,000 marked rows sorted by label.
#[test]
#[ignore = "a measurement"]
fn how_long_ten_thousand_marked_rows_take_to_sort_by_label() {
    let (mut list, map) = many_marked(10_000);
    let of = reader(&map);
    let labels = labels();
    let reads = Reads {
        size_of: None,
        taken_of: None,
        facts_of: None,
        marks: Some(MarkReads {
            of: &*of,
            labels: &labels,
        }),
    };
    let cmp = entry_order_by(
        Sort {
            key: SortKey::Label,
            desc: false,
        },
        false,
        false,
        reads,
        entry_itself,
        by_name,
    );
    let start = std::time::Instant::now();
    list.sort_by(&cmp);
    println!("10,000 marked rows by label: {} ms", start.elapsed().as_millis());
}
