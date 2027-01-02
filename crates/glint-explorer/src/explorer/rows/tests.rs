use super::*;
use glint_model::entries::{OnDisk, RawEntry, attr, with_details};

#[test]
fn a_path_is_found_where_it_is_whichever_row_was_found_last() {
    let entries: Arc<[FileEntry]> = (0..50).map(|i| file(&format!("f{i:02}.txt"), 1, 1)).collect();
    let rows = Rows::identity(entries);
    assert_eq!(rows.position_of(Path::new("C:\\x\\f10.txt")), Some(10));
    // Beside the last one, either way, far from it, and not there at all.
    assert_eq!(rows.position_of(Path::new("C:\\x\\f11.txt")), Some(11));
    assert_eq!(rows.position_of(Path::new("C:\\x\\f10.txt")), Some(10));
    assert_eq!(rows.position_of(Path::new("C:\\x\\f49.txt")), Some(49));
    assert_eq!(rows.position_of(Path::new("C:\\x\\f00.txt")), Some(0));
    assert_eq!(rows.position_of(Path::new("C:\\x\\nope.txt")), None);
    assert_eq!(rows.position_of(Path::new("C:\\x\\f01.txt")), Some(1));
    // A copy, and rows in another order, answer the same.
    let copy = rows.clone();
    assert_eq!(copy.position_of(Path::new("C:\\x\\f02.txt")), Some(2));
    assert_eq!(Rows::empty().position_of(Path::new("C:\\x\\f00.txt")), None);
}

fn file(name: &str, size: u64, modified: i64) -> FileEntry {
    with_details(
        RawEntry {
            name: name.into(),
            size,
            modified,
            ..Default::default()
        },
        "C:\\x",
    )
}

fn folder(name: &str) -> FileEntry {
    with_details(
        RawEntry {
            name: name.into(),
            dir: true,
            attrs: attr::DIRECTORY,
            ..Default::default()
        },
        "C:\\x",
    )
}

fn hidden(name: &str) -> FileEntry {
    with_details(
        RawEntry {
            name: name.into(),
            attrs: attr::HIDDEN,
            ..Default::default()
        },
        "C:\\x",
    )
}

#[test]
fn the_rows_of_a_selection_come_in_display_order_few_or_many() {
    use crate::explorer::Selection;
    let entries: Arc<[FileEntry]> = Arc::from((0..40).map(|i| file(&format!("f{i:02}.txt"), i, 0)).collect::<Vec<_>>());
    // By size, biggest first: the display order is the listing's backwards.
    let spec = RowSpec {
        sort: Sort {
            key: SortKey::Size,
            desc: true,
        },
        ..RowSpec::default()
    };
    let rows = build_rows(&entries, &spec, 0);
    let names = |selection: &Selection| -> Vec<String> {
        rows.chosen(selection).iter().map(|entry| entry.name.clone()).collect()
    };
    assert_eq!(names(&Selection::of([])), Vec::<String>::new());
    // A few: each found by its own path, then put in the rows' order.
    let few = Selection::of(["C:\\x\\f03.txt", "C:\\x\\f30.txt", "C:\\x\\gone.txt"].map(Path::new));
    assert_eq!(names(&few), ["f30.txt", "f03.txt"]);
    // Many: one pass over the rows, which ends at the last of them.
    let paths: Vec<String> = (10..20).map(|i| format!("C:\\x\\f{i}.txt")).collect();
    let many = Selection::of(paths.iter().map(Path::new));
    let found = names(&many);
    assert_eq!(found.len(), 10);
    assert_eq!(found.first().map(String::as_str), Some("f19.txt"));
    assert_eq!(found.last().map(String::as_str), Some("f10.txt"));
}

/// A listing as the engine sends it: folders first, natural name order.
fn listing() -> Arc<[FileEntry]> {
    Arc::from(vec![
        folder("docs"),
        folder("src"),
        file("a2.txt", 30, 300),
        file("a10.txt", 10, 100),
        hidden(".secret"),
        file("zed.md", 20, 200),
    ])
}

fn names(rows: &Rows) -> Vec<String> {
    rows.iter().map(|e| e.name.clone()).collect()
}

#[test]
fn the_default_view_is_the_listing_itself_with_no_order_built() {
    let entries = listing();
    let spec = RowSpec {
        show_hidden: true,
        ..Default::default()
    };
    let rows = build_rows(&entries, &spec, 0);
    assert!(rows.is_identity());
    assert_eq!(rows.len(), 6);
    assert_eq!(rows.hidden, 0);
}

#[test]
fn hidden_items_are_left_out_and_counted() {
    let rows = build_rows(&listing(), &RowSpec::default(), 0);
    assert_eq!(names(&rows), ["docs", "src", "a2.txt", "a10.txt", "zed.md"]);
    assert_eq!(rows.hidden, 1);
    assert!(!rows.is_identity());
}

#[test]
fn sorting_matches_sort_entries_which_the_web_list_used() {
    let entries = listing();
    for (key, desc, folders_at) in [
        (SortKey::Size, false, FoldersAt::First),
        (SortKey::Size, true, FoldersAt::Last),
        (SortKey::Modified, true, FoldersAt::Among),
        (SortKey::Type, false, FoldersAt::First),
        (SortKey::Name, true, FoldersAt::First),
        (SortKey::Name, false, FoldersAt::Among),
        (SortKey::Name, false, FoldersAt::Last),
    ] {
        let sort = Sort { key, desc };
        let spec = RowSpec {
            sort,
            folders_at,
            show_hidden: true,
            ..Default::default()
        };
        let ours = names(&build_rows(&entries, &spec, 0));
        let theirs: Vec<String> =
            glint_model::entries::sort_entries(entries.to_vec(), sort, folders_at, true, None, None, None)
                .into_iter()
                .map(|e| e.name)
                .collect();
        assert_eq!(ours, theirs, "{key:?} desc={desc} {folders_at:?}");
    }
}

#[test]
fn sort_by_size_descending_puts_folders_first_then_the_biggest() {
    let spec = RowSpec {
        sort: Sort {
            key: SortKey::Size,
            desc: true,
        },
        show_hidden: true,
        ..Default::default()
    };
    let rows = build_rows(&listing(), &spec, 0);
    assert_eq!(names(&rows), ["docs", "src", "a2.txt", "zed.md", "a10.txt", ".secret"]);
}

/// A frozen tab hands over its listing in the order on screen, whatever that came from.
#[test]
fn a_held_listing_is_taken_as_it_is_and_its_group_of_folders_goes_where_folders_are() {
    let entries: Arc<[FileEntry]> = vec![file("b.txt", 1, 1), folder("sub"), file("a.png", 2, 2)].into();
    let held = RowSpec {
        folders_at: FoldersAt::Last,
        held: true,
        ..Default::default()
    };
    assert!(build_rows(&entries, &held, 0).is_identity());
    let grouped = |folders_at| {
        let spec = RowSpec {
            folders_at,
            group: GroupBy::Kind,
            ..held.clone()
        };
        names(&build_rows(&entries, &spec, 0))
    };
    let last = grouped(FoldersAt::Last);
    assert_eq!(last.last().map(String::as_str), Some("sub"), "{last:?}");
    let first = grouped(FoldersAt::First);
    assert_eq!(first.first().map(String::as_str), Some("sub"), "{first:?}");
}

#[test]
fn the_filter_narrows_and_keeps_the_engines_order() {
    let spec = RowSpec {
        filter: "a".into(),
        show_hidden: true,
        ..Default::default()
    };
    let rows = build_rows(&listing(), &spec, 0);
    assert_eq!(names(&rows), ["a2.txt", "a10.txt"]);
    assert_eq!(rows.position_of(Path::new("C:\\x\\a10.txt")), Some(1));
    assert_eq!(rows.get(5), None);
}

#[test]
fn folders_sort_by_their_measured_size_and_one_with_none_comes_before_an_empty_one() {
    let entries: Arc<[FileEntry]> = Arc::from(vec![folder("big"), folder("none"), folder("empty"), folder("small")]);
    let sizes = RowSizes {
        version: 1,
        sizes: Arc::new(HashMap::from([
            ("big".to_string(), 9000),
            ("small".to_string(), 5),
            ("empty".to_string(), 0),
        ])),
        on_disk: None,
    };
    let spec = RowSpec {
        sort: Sort {
            key: SortKey::Size,
            desc: false,
        },
        show_hidden: true,
        sizes: Some(sizes),
        ..Default::default()
    };
    assert_eq!(
        names(&build_rows(&entries, &spec, 0)),
        ["none", "empty", "small", "big"]
    );
    let descending = RowSpec {
        sort: Sort {
            key: SortKey::Size,
            desc: true,
        },
        ..spec.clone()
    };
    assert_eq!(
        names(&build_rows(&entries, &descending, 0)),
        ["big", "small", "empty", "none"]
    );
    // Without the sizes every folder is 0 and the engine's name order stays.
    let unmeasured = RowSpec { sizes: None, ..spec };
    assert_eq!(
        names(&build_rows(&entries, &unmeasured, 0)),
        ["big", "none", "empty", "small"]
    );
}

#[test]
fn a_sort_by_size_on_disk_goes_by_what_is_taken_up_and_not_by_the_size() {
    let packed = |name: &str, size, on_disk| FileEntry {
        on_disk: OnDisk::of(on_disk),
        ..file(name, size, 1)
    };
    let entries: Arc<[FileEntry]> = Arc::from(vec![
        folder("big"),
        folder("packed"),
        folder("unread"),
        packed("a.bin", 10, 4096),
        packed("online.bin", 9000, 0),
        packed("packed.bin", 5000, 512),
        file("unread.bin", 7000, 1),
    ]);
    let sizes = [("big".to_string(), 100), ("packed".to_string(), 9000)];
    let on_disk = [("big".to_string(), 8192), ("packed".to_string(), 64)];
    let spec = |key, on_disk| RowSpec {
        sort: Sort { key, desc: true },
        show_hidden: true,
        sizes: Some(RowSizes {
            version: 1,
            sizes: Arc::new(HashMap::from(sizes.clone())),
            on_disk,
        }),
        ..Default::default()
    };
    let known = spec(SortKey::OnDisk, Some(Arc::new(HashMap::from(on_disk))));
    assert_eq!(
        names(&build_rows(&entries, &known, 0)),
        [
            "big",
            "packed",
            "unread",
            "a.bin",
            "packed.bin",
            "online.bin",
            "unread.bin"
        ]
    );
    // While the index still reads it, the folders are alike.
    let reading = spec(SortKey::OnDisk, None);
    assert_eq!(
        names(&build_rows(&entries, &reading, 0))[..3],
        ["big", "packed", "unread"]
    );
    let by_size = names(&build_rows(&entries, &spec(SortKey::Size, None), 0));
    assert_eq!(by_size[..4], ["packed", "big", "unread", "online.bin"]);
}

#[test]
fn grouping_by_size_puts_a_measured_folder_in_its_size_group() {
    let entries: Arc<[FileEntry]> = Arc::from(vec![folder("big"), folder("unmeasured"), file("a.txt", 20, 1)]);
    let spec = RowSpec {
        group: GroupBy::Size,
        show_hidden: true,
        sizes: Some(RowSizes {
            version: 1,
            sizes: Arc::new(HashMap::from([("big".to_string(), 200 << 20)])),
            on_disk: None,
        }),
        ..Default::default()
    };
    let rows = build_rows(&entries, &spec, 0);
    let labels: Vec<String> = rows
        .groups()
        .map(|g| g.headers.iter().map(|h| h.label.clone()).collect())
        .unwrap_or_default();
    assert!(
        labels.iter().any(|l| l == "Folders"),
        "{labels:?}: an unmeasured folder stays a plain folder"
    );
    assert!(labels.iter().any(|l| l.starts_with("Large")), "{labels:?}");
}

#[test]
fn grouping_orders_rows_group_by_group_with_headers() {
    let spec = RowSpec {
        group: GroupBy::Kind,
        show_hidden: true,
        ..Default::default()
    };
    let rows = build_rows(&listing(), &spec, 0);
    let layout = rows.groups().map(|g| g.headers.len());
    assert!(
        layout.is_some_and(|n| n >= 2),
        "folders and documents/other make groups"
    );
    assert_eq!(rows.len(), 6);
    // Every row is on a line, and the lines hold one entry per row plus one per header.
    let groups = rows.groups().map(|g| (g.lines.len(), g.headers.len()));
    assert_eq!(groups.map(|(lines, headers)| lines - headers), Some(6));
}

fn labels_of(names: &[&str]) -> Arc<[glint_model::marks::Label]> {
    names
        .iter()
        .map(|name| glint_model::marks::Label {
            name: name.to_string(),
            color: 0,
            was: Vec::new(),
        })
        .collect()
}

fn marked_with(items: &[(&str, Option<&str>, &[&str])], labels: &[&str]) -> RowFileMarks {
    let map: HashMap<PathBuf, glint_model::marks::Marks> = items
        .iter()
        .map(|(name, label, tags)| {
            (
                PathBuf::from(format!("C:\\x\\{name}")),
                glint_model::marks::Marks {
                    label: label.map(String::from),
                    tags: tags.iter().map(ToString::to_string).collect(),
                    comment: None,
                },
            )
        })
        .collect();
    RowFileMarks {
        marks: Arc::new(map),
        labels: labels_of(labels),
    }
}

fn marks_listing() -> Arc<[FileEntry]> {
    Arc::from(vec![
        folder("dir"),
        file("a.txt", 1, 1),
        file("b.txt", 1, 1),
        file("c.txt", 1, 1),
        file("d.txt", 1, 1),
        file("report.txt", 1, 1),
    ])
}

fn sample_marks() -> RowFileMarks {
    marked_with(
        &[
            ("a.txt", Some("Blue"), &[]),
            ("b.txt", Some("Red"), &[]),
            ("c.txt", Some("Zed"), &["home"]),
            ("d.txt", Some("Alpha"), &[]),
            ("report.txt", None, &["work"]),
        ],
        &["Red", "Blue"],
    )
}

#[test]
fn marks_filters_keep_what_the_marks_say_and_without_marks_they_keep_every_row() {
    let entries = marks_listing();
    let kept = |filter: &str, marked: Option<RowFileMarks>| {
        names(&build_rows(
            &entries,
            &RowSpec {
                filter: filter.into(),
                marked,
                ..Default::default()
            },
            0,
        ))
    };
    let marks = marked_with(
        &[
            ("a.txt", None, &["work"]),
            ("b.txt", Some("Work"), &[]),
            ("c.txt", Some("Red"), &["home"]),
        ],
        &["Work", "Red"],
    );
    assert_eq!(kept("tag:work", Some(marks.clone())), ["a.txt", "b.txt"]);
    assert_eq!(kept("!has:label", Some(marks)), ["dir", "a.txt", "d.txt", "report.txt"]);
    let with_report = marked_with(&[("a.txt", None, &["work"]), ("report.txt", None, &["work"])], &[]);
    assert_eq!(kept("report tag:work", Some(with_report)), ["report.txt"]);
    assert_eq!(kept("tag:work", None).len(), entries.len(), "left to the search");
}

#[test]
fn sorted_by_label_the_labels_order_comes_first_then_unknown_ones_by_name_then_none_and_descending_reverses() {
    let entries = marks_listing();
    let by = |desc: bool| {
        names(&build_rows(
            &entries,
            &RowSpec {
                sort: Sort {
                    key: SortKey::Label,
                    desc,
                },
                marked: Some(sample_marks()),
                ..Default::default()
            },
            0,
        ))
    };
    assert_eq!(by(false), ["dir", "b.txt", "a.txt", "d.txt", "c.txt", "report.txt"]);
    assert_eq!(by(true), ["dir", "report.txt", "c.txt", "d.txt", "a.txt", "b.txt"]);
}

#[test]
fn grouped_by_label_the_headers_follow_the_labels_with_no_label_last_and_rows_keep_their_order() {
    let entries = marks_listing();
    let rows = build_rows(
        &entries,
        &RowSpec {
            group: GroupBy::Label,
            marked: Some(marked_with(
                &[
                    ("a.txt", Some("Blue"), &[]),
                    ("b.txt", Some("Red"), &[]),
                    ("c.txt", Some("Blue"), &[]),
                ],
                &["Red", "Blue"],
            )),
            ..Default::default()
        },
        0,
    );
    let layout = rows.groups.as_ref().expect("grouped");
    let heads: Vec<(&str, usize)> = layout.headers.iter().map(|h| (h.label.as_str(), h.count)).collect();
    assert_eq!(heads, [("Red", 1), ("Blue", 2), ("No label", 3)]);
    assert_eq!(names(&rows), ["b.txt", "a.txt", "c.txt", "dir", "d.txt", "report.txt"]);
}

#[test]
fn specs_with_the_very_same_marks_are_equal_and_with_other_maps_are_not() {
    let one = sample_marks();
    let a = RowSpec {
        marked: Some(one.clone()),
        ..Default::default()
    };
    assert_eq!(
        a,
        RowSpec {
            marked: Some(one.clone()),
            ..Default::default()
        }
    );
    let other = marked_with(&[("a.txt", None, &["x"])], &["Red", "Blue"]);
    assert_ne!(
        a,
        RowSpec {
            marked: Some(other),
            ..Default::default()
        }
    );
    let other_labels = RowFileMarks {
        labels: labels_of(&["Blue"]),
        ..one
    };
    assert_ne!(
        a,
        RowSpec {
            marked: Some(other_labels),
            ..Default::default()
        }
    );
    assert_ne!(a, RowSpec::default());
}

#[test]
fn a_filter_a_sort_or_a_group_by_a_mark_reads_marks_and_nothing_else_does() {
    let by_name = Sort {
        key: SortKey::Name,
        desc: false,
    };
    assert!(reads_marks("x label:red", by_name, GroupBy::None));
    assert!(reads_marks(
        "",
        Sort {
            key: SortKey::Tags,
            desc: false
        },
        GroupBy::None
    ));
    assert!(reads_marks(
        "",
        Sort {
            key: SortKey::Label,
            desc: true
        },
        GroupBy::None
    ));
    assert!(reads_marks("", by_name, GroupBy::Label) && reads_marks("", by_name, GroupBy::Tags));
    assert!(!reads_marks("x ext:pdf", by_name, GroupBy::None));
    assert!(!reads_marks(
        "",
        Sort {
            key: SortKey::Size,
            desc: false
        },
        GroupBy::Kind
    ));
}

/// A folder, three photos and a text file: each photo's date taken, pixels and artist put them in another order
/// than their names and dates modified do.
fn media_listing() -> Arc<[FileEntry]> {
    Arc::from(vec![
        folder("album"),
        file("a.jpg", 1, 30),
        file("b.jpg", 1, 20),
        file("c.jpg", 1, 500),
        file("notes.txt", 1, 400),
    ])
}

/// What the photos of [`media_listing`] say. c.jpg's date taken is 0, which says nothing.
fn sample_media() -> RowFileMedia {
    let said = |taken, side, artist: &str| MediaFacts {
        taken: Some(taken),
        width: Some(side),
        height: Some(side),
        artist: Some(artist.into()),
        ..MediaFacts::default()
    };
    let map = [
        ("a.jpg", said(50, 100, "Zed")),
        ("b.jpg", said(300, 400, "Muse")),
        ("c.jpg", said(0, 200, "abba")),
    ]
    .into_iter()
    .map(|(name, facts)| (PathBuf::from(format!("C:\\x\\{name}")), facts))
    .collect();
    RowFileMedia(Arc::new(map))
}

#[test]
fn a_sort_by_what_files_say_goes_by_the_map_handed_in_and_without_it_by_dates_modified_or_names() {
    let entries = media_listing();
    let by = |key, media: Option<RowFileMedia>| {
        let spec = RowSpec {
            sort: Sort { key, desc: false },
            media,
            ..Default::default()
        };
        names(&build_rows(&entries, &spec, 0))
    };
    let said = || Some(sample_media());
    // c.jpg says 0, so its date modified counts, as the Date taken column shows it.
    assert_eq!(
        by(SortKey::Taken, said()),
        ["album", "a.jpg", "b.jpg", "notes.txt", "c.jpg"]
    );
    assert_eq!(
        by(SortKey::Dimensions, said()),
        ["album", "notes.txt", "a.jpg", "c.jpg", "b.jpg"]
    );
    assert_eq!(
        by(SortKey::Artist, said()),
        ["album", "notes.txt", "c.jpg", "b.jpg", "a.jpg"]
    );
    // Nothing handed in yet: when each was modified, and the names' order.
    assert_eq!(
        by(SortKey::Taken, None),
        ["album", "b.jpg", "a.jpg", "notes.txt", "c.jpg"]
    );
    assert_eq!(
        by(SortKey::Dimensions, None),
        ["album", "a.jpg", "b.jpg", "c.jpg", "notes.txt"]
    );
}

/// Issue #152: the bar that offers them doesn't change with each letter of a filter.
#[test]
fn the_media_sorts_stay_while_a_filter_leaves_the_photos_out() {
    let entries = media_listing();
    let rows = |filter: &str| {
        let spec = RowSpec {
            filter: filter.into(),
            ..Default::default()
        };
        build_rows(&entries, &spec, 0)
    };
    let offered = rows("").media_sorts();
    assert_eq!(offered.first(), Some(&SortKey::Dimensions));
    let notes = rows("notes");
    assert_eq!(
        (names(&notes), notes.media_sorts()),
        (vec!["notes.txt".to_string()], offered)
    );
    assert_eq!(Rows::empty().media_sorts(), []);
}

#[test]
fn specs_with_the_very_same_media_map_are_equal_and_only_the_media_sorts_read_one() {
    let one = sample_media();
    let spec = |media| RowSpec {
        media,
        ..Default::default()
    };
    assert_eq!(spec(Some(one.clone())), spec(Some(one.clone())));
    assert_ne!(
        spec(Some(one)),
        spec(Some(sample_media())),
        "another map, though it says the same"
    );
    let sort = |key| Sort { key, desc: true };
    for key in glint_model::columns::MEDIA_SORTS {
        assert!(reads_media(sort(key)), "{key:?}");
    }
    for key in [SortKey::Name, SortKey::Modified, SortKey::Size, SortKey::Label] {
        assert!(!reads_media(sort(key)), "{key:?}");
    }
}

#[test]
fn a_sort_by_a_plugins_column_goes_by_what_was_handed_in_for_it() {
    let column = |label| OfPlugin::new("git", label).expect("neither is empty");
    let cells = |label| {
        let values = [
            ("a.jpg", Value::Date(300)),
            ("b.jpg", Value::Date(100)),
            ("notes.txt", Value::Date(200)),
        ];
        let values = values.map(|(name, value)| (PathBuf::from(format!("C:\\x\\{name}")), value));
        RowCells {
            column: column(label),
            values: Arc::new(values.into_iter().collect()),
        }
    };
    let entries = media_listing();
    let by = |desc, cells: Option<RowCells>| {
        let spec = RowSpec {
            sort: Sort {
                key: SortKey::Plugin(column("Last commit")),
                desc,
            },
            cells,
            ..Default::default()
        };
        names(&build_rows(&entries, &spec, 0))
    };
    // c.jpg has no commit: it is last whichever way it goes.
    let commits = cells("Last commit");
    assert_eq!(
        by(false, Some(commits.clone())),
        ["album", "b.jpg", "notes.txt", "a.jpg", "c.jpg"]
    );
    assert_eq!(
        by(true, Some(commits.clone())),
        ["album", "a.jpg", "notes.txt", "b.jpg", "c.jpg"]
    );
    assert_eq!(by(true, None), ["album", "a.jpg", "b.jpg", "c.jpg", "notes.txt"]);
    // The very same map is the same; another isn't, though it has the same in it.
    assert_eq!(commits, commits.clone());
    assert_ne!(commits, cells("Last commit"));
    let sort = |key| Sort { key, desc: true };
    let last_commit = SortKey::Plugin(column("Last commit"));
    assert_eq!(reads_cells(sort(last_commit)), Some(column("Last commit")));
    assert_eq!(reads_cells(sort(SortKey::Taken)), None);
}

#[test]
fn rows_no_longer_wanted_are_not_finished_and_wanted_ones_are_the_same_rows() {
    let entries = tricky_listing(20_000);
    let spec = RowSpec {
        filter: "a".into(),
        sort: Sort {
            key: SortKey::Size,
            desc: true,
        },
        ..RowSpec::default()
    };
    let whole = build_rows(&entries, &spec, 0);
    assert!(whole.len() < entries.len(), "the filter leaves some out");
    assert_eq!(names(&build_rows_while(&entries, &spec, 0, &|| true)), names(&whole));
    // Told no at the first asking, it stops there: the listing as it is, after one question.
    let asked = std::cell::Cell::new(0);
    let dropped = build_rows_while(&entries, &spec, 0, &|| {
        asked.set(asked.get() + 1);
        false
    });
    assert_eq!((dropped.len(), asked.get()), (entries.len(), 1));
    // Told no only once the entries are gone through, it stops before the sort.
    let unsorted = build_rows_while(&entries, &spec, 0, &|| asked.replace(asked.get() + 1) < 4);
    assert_eq!(unsorted.len(), entries.len());
}

/// Sorts and filters of a 10,000-row folder by names and sizes, then by label with every row marked. By hand:
/// `cargo test --release -p glint-explorer --lib building_ten_thousand_rows -- --ignored --nocapture`
#[test]
#[ignore = "timing: run in release"]
fn building_ten_thousand_rows_costs_the_same_without_marks_and_this_much_by_label() {
    let entries = tricky_listing(10_000);
    let median = |spec: &RowSpec| {
        let mut times: Vec<f64> = (0..11)
            .map(|_| {
                let started = std::time::Instant::now();
                std::hint::black_box(build_rows(&entries, spec, 0).len());
                started.elapsed().as_secs_f64() * 1000.0
            })
            .collect();
        times.sort_by(f64::total_cmp);
        times[5]
    };
    let sort = |key, desc| RowSpec {
        sort: Sort { key, desc },
        presorted: false,
        ..RowSpec::default()
    };
    println!("default spec: {:.2} ms", median(&RowSpec::default()));
    println!("name descending: {:.2} ms", median(&sort(SortKey::Name, true)));
    println!("size: {:.2} ms", median(&sort(SortKey::Size, false)));
    let map: HashMap<PathBuf, glint_model::marks::Marks> = entries
        .iter()
        .enumerate()
        .map(|(i, e)| {
            (
                e.path.clone(),
                glint_model::marks::Marks {
                    label: Some(["Red", "Blue", "Zed"][i % 3].to_string()),
                    ..Default::default()
                },
            )
        })
        .collect();
    let by_label = RowSpec {
        marked: Some(RowFileMarks {
            marks: Arc::new(map),
            labels: labels_of(&["Red", "Blue"]),
        }),
        ..sort(SortKey::Label, false)
    };
    println!("label, every row marked: {:.2} ms", median(&by_label));
}

/// 100,000 files grouped by type, then every group folded and unfolded again, which has to be nothing beside it. By hand:
/// `cargo test -p glint-explorer --lib folding_a_hundred_thousand -- --ignored --nocapture`
#[test]
#[ignore = "timing: run in release"]
fn folding_a_hundred_thousand_rows_costs_little() {
    let entries = tricky_listing(100_000);
    let spec = RowSpec {
        group: GroupBy::Type,
        ..RowSpec::default()
    };
    let started = std::time::Instant::now();
    let rows = build_rows(&entries, &spec, 0);
    println!("{} groups: {:?}", rows.headers().len(), started.elapsed());
    let all = Arc::new(rows.headers().iter().map(|header| header.key.clone()).collect());
    for (what, folds) in [("folded", all), ("unfolded", Folds::default())] {
        let started = std::time::Instant::now();
        let laid = rows.folded_as(&folds).expect("in groups");
        println!("{what}: {:?}, {} lines", started.elapsed(), laid.line_count());
    }
}

/// Names that are hard for a key: digit runs and leading zeros, case, accents, scripts, a long shared start
/// (differing only after 32 bytes of key) and digit runs longer than a length byte holds.
fn tricky_names(count: usize) -> Vec<String> {
    let mut seed = 0x2545_f491_4f6c_dd1du64;
    let mut next = move |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        glint_model::num::usize_from_u64(seed % n as u64)
    };
    let parts = [
        "amd64_microsoft-windows-",
        "File",
        "IMG_",
        "é",
        "ß",
        "z",
        "0",
        "007",
        "10",
        "9",
        ".",
        " ",
        "-",
        "a",
        "日本",
        "\u{1F600}",
        "Σ",
        "_copy",
        ".txt",
    ];
    let mut names: Vec<String> = (0..count)
        .map(|_| (0..=next(6)).map(|_| parts[next(parts.len())]).collect::<String>())
        .collect();
    let long = "windows-component-store-assembly-".repeat(2);
    for i in 0..30 {
        names.push(format!("{long}{i}"));
        names.push(format!("{long}{i:03}.dll"));
    }
    for digits in [254usize, 255, 256, 300] {
        names.push(format!("n{}1x", "9".repeat(digits)));
        names.push(format!("n{}2x", "9".repeat(digits)));
        names.push(format!("n0{}", "1".repeat(digits)));
    }
    names
}

/// The listing as entries: every fifth one a folder, sizes and dates that tie often.
fn tricky_listing(count: usize) -> Arc<[FileEntry]> {
    tricky_names(count)
        .iter()
        .enumerate()
        .map(|(i, name)| {
            if i % 5 == 0 {
                folder(name)
            } else {
                file(name, (i % 7) as u64, i64::try_from(i % 11).unwrap())
            }
        })
        .collect()
}

/// What the rows were before they used name keys: `entry_order` over the indices.
fn order_by_comparing_names(entries: &Arc<[FileEntry]>, spec: &RowSpec) -> Vec<usize> {
    let compare = glint_model::entries::entry_order(spec.sort, spec.folders_at, spec.presorted, None, None, None);
    let mut order: Vec<usize> = (0..entries.len()).filter(|&i| !is_hidden(&entries[i])).collect();
    order.sort_by(|&a, &b| compare(&entries[a], &entries[b]));
    order
}

fn sorted_by_comparing_names(entries: &Arc<[FileEntry]>, spec: &RowSpec) -> Vec<PathBuf> {
    let order = order_by_comparing_names(entries, spec);
    order.into_iter().map(|i| entries[i].path.clone()).collect()
}

/// Rows sort exactly as comparing the names did, for every key, either direction, with and without the
/// engine's presorting, wherever the folders are.
#[test]
fn rows_sorted_with_name_keys_are_in_the_order_comparing_names_gives() {
    let entries = tricky_listing(1_500);
    for key in [SortKey::Name, SortKey::Modified, SortKey::Size, SortKey::Type] {
        for desc in [false, true] {
            for presorted in [false, true] {
                for folders_at in FoldersAt::ALL {
                    let spec = RowSpec {
                        sort: Sort { key, desc },
                        folders_at,
                        presorted,
                        ..RowSpec::default()
                    };
                    let want = sorted_by_comparing_names(&entries, &spec);
                    let rows = build_rows(&entries, &spec, 0);
                    let got: Vec<PathBuf> = rows.iter().map(|entry| entry.path.clone()).collect();
                    assert_eq!(got.len(), want.len());
                    // Without the engine's order the listing here is not in it, so the shortcut
                    // (which keeps the listing as it is) is not what is being compared.
                    if !spec.is_as_listed() {
                        assert_eq!(
                            got, want,
                            "{key:?} desc={desc} presorted={presorted} folders={folders_at:?}"
                        );
                    }
                }
            }
        }
    }
}

/// Sorting 20,000 rows by name, by the old way (comparing names) and by name keys. Run in release:
/// `cargo test --release -p glint-explorer --lib sorting_twenty_thousand_rows -- --ignored --nocapture`
#[test]
#[ignore = "timing: run in release"]
fn sorting_twenty_thousand_rows_costs_less_with_name_keys() {
    let entries = tricky_listing(20_000);
    let spec = RowSpec {
        sort: Sort {
            key: SortKey::Name,
            desc: true,
        },
        presorted: false,
        ..RowSpec::default()
    };
    let best = |work: &dyn Fn() -> usize| {
        (0..9)
            .map(|_| {
                let started = std::time::Instant::now();
                std::hint::black_box(work());
                started.elapsed().as_secs_f64() * 1000.0
            })
            .fold(f64::MAX, f64::min)
    };
    let before = best(&|| order_by_comparing_names(&entries, &spec).len());
    let after = best(&|| build_rows(&entries, &spec, 0).len());
    println!(
        "{} rows, name sort: comparing names {before:.2} ms, name keys {after:.2} ms",
        entries.len()
    );
}
