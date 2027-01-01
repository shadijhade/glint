//! Names for columns and tables, where a file has none or the same one twice.

use glint_plugin::{js, letters};
use std::collections::{HashMap, HashSet};

/// Makes each of the names another one: "size", "`size_2`".
#[must_use]
pub fn unique<Name: AsRef<str>>(names: &[Name]) -> Vec<String> {
    let mut taken: HashSet<String> = HashSet::with_capacity(names.len());
    // The number that a name would get next. A broken file can have thousands of the same.
    let mut numbers: HashMap<&str, usize> = HashMap::new();
    let free = names.iter().map(|name| {
        let name = name.as_ref();
        let mut free = name.to_owned();
        while taken.contains(&free) {
            let number = numbers.entry(name).or_insert(2);
            free = format!("{name}_{number}");
            *number += 1;
        }
        taken.insert(free.clone());
        free
    });
    free.collect()
}

/// What a file is called in a question: "Sales 2024 (new)" is "`Sales_2024_new`", so that it needs no quotes.
#[must_use]
pub fn short_name(stem: &str) -> String {
    let is_kept = |letter: char| letters::is_letter(letter) || letters::is_mark(letter) || letters::is_number(letter);
    let parts: Vec<&str> = stem
        .split(|letter| !is_kept(letter))
        .filter(|part| !part.is_empty())
        .collect();
    if parts.is_empty() && !stem.is_empty() {
        return "_".into();
    }
    parts.join("_")
}

/// The name of a file for a table, without what Windows allows in none.
#[must_use]
pub fn file_name(name: &str) -> String {
    let allowed: String = name
        .chars()
        .map(|letter| {
            if r#"\/:*?"<>|"#.contains(letter) || letters::is_control(letter) {
                '_'
            } else {
                letter
            }
        })
        .collect();
    let free = js::first(&allowed, 100).trim_end_matches(['.', ' ']);
    if is_device(free) {
        format!("_{free}")
    } else {
        free.to_owned()
    }
}

/// Whether a file can't be called so, as it is the name of a device. An empty name is none either.
fn is_device(name: &str) -> bool {
    let first = name.split('.').next().unwrap_or_default().to_ascii_lowercase();
    let is_port = |kind: &str| {
        first
            .strip_prefix(kind)
            .is_some_and(|rest| rest.len() == 1 && rest.as_bytes()[0].is_ascii_digit())
    };
    name.is_empty() || matches!(&*first, "con" | "prn" | "aux" | "nul") || is_port("com") || is_port("lpt")
}

/// The name of a column by its place, the first of which is 0.
#[must_use]
pub fn name_at(place: usize) -> String {
    format!("column{}", place + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_differ_and_need_no_quotes() {
        assert_eq!(unique(&["a", "b", "a", "a_2", "a"]), ["a", "b", "a_2", "a_2_2", "a_3"]);
        for (stem, short) in [
            ("Sales 2024 (new)", "Sales_2024_new"),
            ("_a__b_", "a_b"),
            ("—", "_"),
            ("", ""),
            ("Ünï 数据", "Ünï_数据"),
        ] {
            assert_eq!(short_name(stem), short);
        }
    }

    #[test]
    fn a_file_can_be_called_as_a_table_is() {
        for (name, file) in [
            ("a/b:c", "a_b_c"),
            ("tab\tle", "tab_le"),
            ("dots. . ", "dots"),
            ("", "_"),
            ("...", "_"),
            ("CON", "_CON"),
            ("com1.txt", "_com1.txt"),
            ("come", "come"),
            ("com10", "com10"),
        ] {
            assert_eq!(file_name(name), file);
        }
        assert_eq!(file_name(&"x".repeat(300)).len(), 100);
    }
}
