//! Sorts by what a plugin's column has in each row.

use super::*;
use crate::plugins::value::Value;

/// The names of `rows` in the order a sort by their values puts them, where they stand by name before.
fn sorted(rows: &[(&str, Value)], desc: bool) -> String {
    let column = OfPlugin::new("git", "Last commit").expect("neither is empty");
    let mut list: Vec<FileEntry> = rows.iter().map(|(name, _)| entry(name)).collect();
    let of = |e: &FileEntry| rows.iter().find(|(name, _)| *name == e.name).map(|(_, value)| value);
    let reads = Reads {
        cell_of: Some(&of),
        ..Reads::default()
    };
    let sort = Sort {
        key: SortKey::Plugin(column),
        desc,
    };
    list.sort_by(entry_order_by(
        sort,
        FoldersAt::First,
        false,
        reads,
        entry_itself,
        by_name,
    ));
    names(&list)
}

#[test]
fn a_plugins_column_sorts_by_what_its_values_are() {
    let dates = [
        ("a", Value::Date(300)),
        ("b", Value::Nothing),
        ("c", Value::Date(100)),
        ("d", Value::Date(200)),
    ];
    assert_eq!(sorted(&dates, false), "c,d,a,b");
    assert_eq!(
        sorted(&dates, true),
        "a,d,c,b",
        "what has nothing in it is last here too"
    );
    let texts = [
        ("a", Value::Text("Zed 10".into())),
        ("b", Value::Chip("zed 9".into(), None)),
        ("c", Value::Text("Äbc".into())),
        ("d", Value::Number(5.)),
    ];
    assert_eq!(sorted(&texts, false), "d,c,b,a");
    assert_eq!(sorted(&texts, true), "a,b,c,d");
}

/// Until its values are read, and once the plugin is gone.
#[test]
fn a_column_nobody_fills_keeps_the_order_of_the_names() {
    let list = ["b", "a", "c"].map(entry).to_vec();
    let column = OfPlugin::new("git", "Last commit").expect("neither is empty");
    for desc in [false, true] {
        let sort = Sort {
            key: SortKey::Plugin(column),
            desc,
        };
        let by = sort_entries(list.clone(), sort, FoldersAt::First, false, None, None, None);
        assert_eq!(names(&by), "a,b,c");
    }
}
