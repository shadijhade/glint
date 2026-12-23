//! The name a file is saved under, kept while something else is in the name box.

use super::{SEPARATORS, WILD};
use crate::paths::extension_start;

/// The name of the file to save, which the program gave or the person typed. It outlasts what takes its place in the box
/// for a while: the name of a row that was selected, or the path of a folder that was typed over it to go there.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OwnName {
    /// The name to go back to.
    kept: String,
    /// What the box says.
    text: String,
}

impl OwnName {
    /// The box says `name`, which the program or its dialog gave.
    #[must_use]
    pub fn new(name: &str) -> Self {
        Self {
            kept: name.to_owned(),
            text: name.to_owned(),
        }
    }

    /// The person made the box say `text`. When a good part of a name went at once, as when a path is pasted over it,
    /// that name is kept.
    pub fn typed(&mut self, text: &str) {
        if replaced(&self.text, text) > 1 {
            self.keep();
        }
        text.clone_into(&mut self.text);
    }

    /// Something else is put in the box, and the name that is there is kept.
    pub fn keep(&mut self) {
        if is_name(&self.text) {
            self.kept.clone_from(&self.text);
        }
    }

    /// The name goes back into the box.
    pub fn back(&mut self) -> &str {
        self.text.clone_from(&self.kept);
        &self.kept
    }
}

/// What a name box says when the start of a name, `before`, was typed in the program's own dialog and the rest, `since`,
/// in Glint's, which came while the person was writing: both together, and where the caret stands in it. The extension of
/// the name `given`, which stays while the rest is typed over, comes once and at the end.
#[must_use]
pub fn typed_on(given: &str, before: &str, since: &str) -> (String, usize) {
    let extension = extension_start(given, false)
        .and_then(|at| given.get(at..))
        .unwrap_or_default();
    let mut kept = "";
    let mut typed = String::with_capacity(before.len() + since.len());
    for name in [before, since] {
        let rest = name.strip_suffix(extension);
        if rest.is_some() {
            kept = extension;
        }
        typed.push_str(rest.unwrap_or(name));
    }
    let caret = typed.len();
    typed.push_str(kept);
    (typed, caret)
}

/// Whether `text` can be a name, and not a path or a pattern.
fn is_name(text: &str) -> bool {
    !text.trim().is_empty() && !text.contains(SEPARATORS) && !text.contains(WILD) && !text.contains(':')
}

/// How many letters of `old` were replaced at once to make `new`: those between what both start with and what both end
/// with.
fn replaced(old: &str, new: &str) -> usize {
    let same = |pairs: &mut dyn Iterator<Item = (char, char)>| pairs.take_while(|(a, b)| a == b).count();
    let at_start = same(&mut old.chars().zip(new.chars()));
    let rest = old.chars().count().min(new.chars().count()) - at_start;
    let at_end = same(&mut old.chars().rev().zip(new.chars().rev())).min(rest);
    old.chars().count() - at_start - at_end
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cut::Cut as _;

    /// The name that is kept once each of `texts` was in the box, one after the other.
    fn after(texts: &[&str]) -> String {
        let mut name = OwnName::new("Untitled.txt");
        for text in texts {
            name.typed(text);
        }
        name.back().to_owned()
    }

    #[test]
    fn a_path_typed_or_pasted_over_the_name_gives_it_back() {
        assert_eq!(after(&["D:\\Work"]), "Untitled.txt");
        assert_eq!(after(&["D", "D:", "D:\\", "D:\\W"]), "Untitled.txt");
        // A name typed over the program's, and a path over that one.
        assert_eq!(after(&["t.txt", "tr.txt", "trip.txt", "D:\\Work"]), "trip.txt");
        assert_eq!(after(&["t.txt", "tr.txt", "trip.txt", "D", "D:"]), "trip.txt");
        assert_eq!(after(&["مرحبا.txt", "D:\\"]), "مرحبا.txt");
    }

    #[test]
    fn a_name_that_is_deleted_letter_by_letter_is_not_kept_in_pieces() {
        let letters: Vec<&str> = (0.."Untitled.txt".len())
            .rev()
            .map(|end| "Untitled.txt".cut(..end))
            .collect();
        assert_eq!(after(&letters), "Untitled.txt");
        // Nor is a path that is deleted or replaced a name.
        assert_eq!(after(&["D:\\Work", "", "*.txt", "E:\\"]), "Untitled.txt");
    }

    #[test]
    fn what_is_put_in_the_box_for_a_while_keeps_the_name_that_was_typed() {
        let mut name = OwnName::new("Untitled.txt");
        for text in ["t.txt", "tr.txt", "trip.txt"] {
            name.typed(text);
        }
        name.keep();
        assert_eq!(name.back(), "trip.txt");
        // Going back twice gives the same name.
        assert_eq!(name.back(), "trip.txt");
    }

    #[test]
    fn a_name_typed_in_two_dialogs_is_one_name() {
        for (given, before, since, text, caret) in [
            // Nothing was given, as when a file is opened.
            ("", "rep", "", "rep", 3),
            ("", "rep", "ort.t", "report.t", 8),
            // The stem was typed over, in the one or in both.
            ("Untitled.txt", "rep.txt", "", "rep.txt", 3),
            ("Untitled.txt", "rep.txt", "ort.txt", "report.txt", 6),
            ("backup.tar.gz", "ma.tar.gz", "y.tar.gz", "may.tar.gz", 3),
            // Or the extension with it.
            ("Untitled.txt", "rep", "ort.txt", "report.txt", 6),
            ("Untitled.txt", "v1.2", "5", "v1.25", 5),
            ("صورة.png", "رحلة.png", " إلى", "رحلة إلى.png", "رحلة إلى".len()),
        ] {
            assert_eq!(
                typed_on(given, before, since),
                (text.to_owned(), caret),
                "{before:?} and {since:?} over {given:?}"
            );
        }
    }

    #[test]
    fn letters_replaced_are_those_between_the_same_start_and_end() {
        for (old, new, letters) in [
            ("", "", 0),
            ("", "a", 0),
            ("a", "", 1),
            ("ab", "abc", 0),
            ("aa", "aaa", 0),
            ("aaa", "aa", 1),
            ("Untitled.txt", "t.txt", 8),
            ("trip.txt", "D:\\Work", 8),
            ("صورة", "صور", 1),
        ] {
            assert_eq!(replaced(old, new), letters, "{old:?} to {new:?}");
        }
    }
}
