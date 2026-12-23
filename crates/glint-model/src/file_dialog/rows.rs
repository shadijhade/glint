//! The name box of Glint's window and the rows it lists, kept in step: what the selected rows are called in the box, the
//! row that a name typed so far is meant for, and the file that saving under a name would replace.

use super::{FileKind, SEPARATORS, WILD, Wants};
use crate::entries::FileEntry;

/// The most names that the box is given. More files are said by their number.
const MOST_NAMES: usize = 20;

/// What the selected rows put in the name box.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Chosen {
    /// Nothing: none of them is what the dialog asks for.
    Nothing,
    /// This text: the name of the one, or the names of several, each in quotes.
    Named(String),
    /// This many files, which is more than a box shows.
    Many(usize),
    /// Several, where the program takes one.
    TooMany,
}

impl Wants {
    /// What `selected` puts in the name box.
    #[must_use]
    pub fn chosen(self, selected: &[&FileEntry]) -> Chosen {
        let folders = self == Self::Folder;
        let mut meant = selected.iter().filter(|entry| entry.dir == folders);
        let Some(first) = meant.next() else {
            return Chosen::Nothing;
        };
        let more = meant.clone().count();
        match self {
            _ if more == 0 => Chosen::Named(first.name.clone()),
            // A file is saved under one name, so several say nothing about it.
            Self::Save => Chosen::Nothing,
            Self::Folder | Self::Open { several: false } => Chosen::TooMany,
            Self::Open { several: true } if more >= MOST_NAMES => Chosen::Many(more + 1),
            Self::Open { several: true } => {
                let mut names = format!("\"{}\"", first.name);
                for entry in meant {
                    names.push_str(" \"");
                    names.push_str(&entry.name);
                    names.push('"');
                }
                Chosen::Named(names)
            }
        }
    }
}

/// The row that `typed` is meant for, the start of a name in any case, and what is left of the name. The row of just
/// that name comes before the first one that only starts with it. `None` for text that is more than a name, such as a
/// path or a pattern.
pub fn completed<'a>(typed: &str, rows: impl Iterator<Item = &'a FileEntry> + Clone) -> Option<(usize, &'a str)> {
    if typed.is_empty() || typed.contains(SEPARATORS) || typed.contains(WILD) || typed.contains(['"', ':']) {
        return None;
    }
    let lower = typed.to_lowercase();
    if let Some(at) = rows.clone().position(|entry| entry.lower == lower) {
        return Some((at, ""));
    }
    let (at, entry) = rows.enumerate().find(|(_, entry)| entry.lower.starts_with(&lower))?;
    Some((at, rest_of(&entry.name, &lower)?))
}

/// What is left of `name` after `start`, which is in lower case. `None` when `name` doesn't start with it.
fn rest_of<'a>(name: &'a str, start: &str) -> Option<&'a str> {
    let mut left = start;
    for (at, letter) in name.char_indices() {
        if left.is_empty() {
            return name.get(at..);
        }
        // One letter can be several in lower case.
        for lower in letter.to_lowercase() {
            left = left.strip_prefix(lower)?;
        }
    }
    left.is_empty().then_some("")
}

/// The file among `entries`, all that is in the folder shown, that saving as `typed` would replace: the one of that
/// name, or of that name with an extension of `kind`, which the dialog gives a name without one.
#[must_use]
pub fn taken<'a>(typed: &str, kind: &FileKind, entries: &'a [FileEntry]) -> Option<&'a FileEntry> {
    let typed = typed.trim();
    let quoted = typed.strip_prefix('"').and_then(|rest| rest.strip_suffix('"'));
    let name = quoted.unwrap_or(typed).to_lowercase();
    if name.is_empty() || name.contains(SEPARATORS) {
        return None;
    }
    let of_name = |name: &str| entries.iter().find(|entry| !entry.dir && entry.lower == name);
    of_name(&name).or_else(|| {
        // In quotes it is the whole name.
        let mut extensions = kind.extensions().filter(|_| quoted.is_none());
        extensions.find_map(|extension| of_name(&format!("{name}.{extension}")))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entries::{RawEntry, with_details};

    fn entry(name: &str, dir: bool) -> FileEntry {
        let raw = RawEntry {
            name: name.into(),
            dir,
            ..Default::default()
        };
        with_details(raw, "C:\\Work")
    }

    fn files(names: &[&str]) -> Vec<FileEntry> {
        names.iter().map(|name| entry(name, false)).collect()
    }

    #[test]
    fn the_box_says_what_is_selected_as_far_as_the_dialog_asks_for_it() {
        let open = Wants::Open { several: true };
        let one_only = Wants::Open { several: false };
        let (folder, a, b) = (entry("Old", true), entry("a.txt", false), entry("b c.txt", false));
        let named = |name: &str| Chosen::Named(name.to_owned());
        for wants in [open, one_only, Wants::Save, Wants::Folder] {
            assert_eq!(wants.chosen(&[]), Chosen::Nothing);
        }
        for wants in [open, one_only, Wants::Save] {
            assert_eq!(wants.chosen(&[&folder]), Chosen::Nothing, "a folder is gone into");
            assert_eq!(wants.chosen(&[&folder, &a]), named("a.txt"));
        }
        assert_eq!(open.chosen(&[&a, &folder, &b]), named("\"a.txt\" \"b c.txt\""));
        assert_eq!(one_only.chosen(&[&a, &b]), Chosen::TooMany);
        assert_eq!(Wants::Save.chosen(&[&a, &b]), Chosen::Nothing);
        assert_eq!(Wants::Folder.chosen(&[&folder]), named("Old"));
        assert_eq!(Wants::Folder.chosen(&[&folder, &folder]), Chosen::TooMany);
    }

    #[test]
    fn many_files_are_said_by_their_number() {
        let open = Wants::Open { several: true };
        let files = files(&["a.txt"; 21]);
        let all: Vec<&FileEntry> = files.iter().collect();
        assert_eq!(open.chosen(&all), Chosen::Many(21));
        assert!(matches!(open.chosen(&all[1..]), Chosen::Named(_)));
    }

    #[test]
    fn a_name_typed_so_far_is_meant_for_the_first_row_that_starts_with_it() {
        let rows = files(&["Report old.txt", "report", "Résumé.pdf", "ملف.txt"]);
        let found = |typed: &str| completed(typed, rows.iter());
        assert_eq!(found("rep"), Some((0, "ort old.txt")));
        assert_eq!(found("REPORT "), Some((0, "old.txt")));
        // The one of just that name, though another that starts with it comes first.
        assert_eq!(found("Report"), Some((1, "")));
        assert_eq!(found("rÉ"), Some((2, "sumé.pdf")));
        assert_eq!(found("م"), Some((3, "لف.txt")));
        for none in ["", "x", "report old.txt2", "C:\\", "..\\rep", "r*", "\"rep", "c:"] {
            assert_eq!(found(none), None, "{none}");
        }
    }

    #[test]
    fn a_letter_that_is_two_in_lower_case_is_never_cut() {
        let rows = files(&["İstanbul.txt"]);
        // `İ` is `i` and a dot above it in lower case, so `i` alone is half of it.
        assert_eq!(completed("i", rows.iter()), None);
        assert_eq!(completed("İ", rows.iter()), Some((0, "stanbul.txt")));
    }

    #[test]
    fn saving_replaces_the_file_of_that_name_or_of_that_name_with_the_kinds_extension() {
        let mut entries = files(&["Report.txt", "notes", "photo.jpeg"]);
        entries.push(entry("folder.txt", true));
        let text = FileKind::read("Text (*.txt)");
        let picture = FileKind::read("JPEG (*.jpg;*.jpeg)");
        let found = |typed: &str, kind: &FileKind| taken(typed, kind, &entries).map(|entry| entry.name.as_str());
        assert_eq!(found(" report.TXT ", &text), Some("Report.txt"));
        assert_eq!(found("report", &text), Some("Report.txt"));
        assert_eq!(found("report", &picture), None);
        assert_eq!(found("photo", &picture), Some("photo.jpeg"));
        assert_eq!(found("\"report\"", &text), None, "in quotes it is the whole name");
        assert_eq!(found("\"notes\"", &text), Some("notes"));
        for none in ["", "  ", "folder", "folder.txt", "Old\\report.txt", "new.txt"] {
            assert_eq!(found(none, &text), None, "{none}");
        }
    }
}
