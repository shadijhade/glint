//! The marks filter of the open folder and fd's drives: `label:important`, `label:red;orange`, `tag:netplan`,
//! `comment:lacp`, `has:label|tag|comment|mark`, and `!` before any of them for not. It is `glint_query`'s filter,
//! the one the instant search service runs, read leniently and asked of a file's [`Marks`].

use super::Marks;
use glint_query::MarksFilter;

pub use glint_query::{Has, MarkTerms as Terms};

/// The filter keys marks add, for the lists of keys the interface keeps (the search box, the sidebar…).
pub const KEYS: [&str; 7] = glint_query::MARK_KEYS;

/// A marks filter: what must hold, and what must not (`!`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Wanted {
    filter: MarksFilter,
    readable: Readable,
}

/// Whether every marks term read right.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Readable {
    /// Every term read: the filter is used.
    #[default]
    Read,
    /// A term didn't read right, so nothing is wanted.
    Unreadable,
}

impl Wanted {
    /// The marks filter in `terms` (a search's words, as `glint_model::entries` splits them), and the terms that
    /// are not about marks.
    ///
    /// A term that doesn't read right (no value left, or a `has:` that is none of the four) matches nothing here, as
    /// every filter of `entries/filter.rs` does (the service answers an error).
    #[must_use]
    pub fn parse(terms: &[String]) -> (Wanted, Vec<String>) {
        let mut wanted = Wanted::default();
        let mut rest = Vec::new();
        for term in terms {
            match wanted.filter.add_term(term) {
                Ok(true) => {}
                Ok(false) => rest.push(term.clone()),
                Err(_) => wanted.readable = Readable::Unreadable,
            }
        }
        (wanted, rest)
    }

    /// Nothing asked about marks.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.filter.is_empty() && self.readable == Readable::Read
    }

    /// Whether an item with `marks` is wanted.
    #[must_use]
    pub fn accepts(&self, marks: &Marks) -> bool {
        self.readable == Readable::Read && passes(&self.filter, marks)
    }
}

/// Whether an item with `marks` passes `filter`.
pub(crate) fn passes(filter: &MarksFilter, marks: &Marks) -> bool {
    filter.accepts_tags(
        marks.label.as_deref().unwrap_or(""),
        marks.tags.iter().map(String::as_str),
        marks.comment.as_deref().unwrap_or(""),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entries::terms;

    fn marks(label: &str, tags: &str, comment: &str) -> Marks {
        Marks {
            label: (!label.is_empty()).then(|| label.to_string()),
            tags: tags
                .split(',')
                .map(str::trim)
                .filter(|t| !t.is_empty())
                .map(String::from)
                .collect(),
            comment: (!comment.is_empty()).then(|| comment.replace("\\n", "\n")),
        }
    }

    fn parse(q: &str) -> (Wanted, Vec<String>) {
        Wanted::parse(&terms(q))
    }

    #[test]
    fn parse_leaves_the_terms_that_are_not_about_marks_untouched() {
        let (w, rest) = parse("!ext:pdf report !label:red");
        assert_eq!(rest, ["!ext:pdf", "report"]);
        assert_eq!(w.filter.no().labels(), [["red"]]);
        let (w, _) = parse("LABEL:Red");
        assert_eq!(w.filter.yes().labels(), [["red"]]);
        let (a, _) = parse("lbl:x tags:y cmt:z");
        let (b, _) = parse("label:x tag:y comment:z");
        assert_eq!(a, b);
    }

    #[test]
    fn a_term_that_does_not_read_right_matches_nothing() {
        for q in ["label:", "!comment:", "has:size", "tag:;"] {
            let (w, rest) = parse(q);
            assert!(rest.is_empty() && !w.is_empty(), "{q}");
            assert!(
                !w.accepts(&marks("Red", "a", "b")) && !w.accepts(&Marks::default()),
                "{q}"
            );
        }
    }

    #[test]
    fn a_term_that_does_not_read_right_spoils_the_terms_beside_it() {
        let (w, _) = parse("label:red has:size");
        assert!(!w.accepts(&marks("Red", "", "")));
        let (w, _) = parse("label:red");
        assert!(w.accepts(&marks("Red", "", "")));
    }

    #[test]
    fn a_quoted_label_and_another_are_one_group_of_two() {
        let (w, _) = parse("label:\"in review\";red");
        assert_eq!(w.filter.yes().labels(), [["in review", "red"]]);
    }

    #[test]
    fn the_tags_are_asked_one_by_one() {
        let (w, _) = parse("tag:b !tag:c");
        assert!(w.accepts(&marks("", "a, b", "")));
        assert!(!w.accepts(&marks("", "b, c", "")));
        assert!(!w.accepts(&marks("", "a", "")));
        let (w, _) = parse("has:tag");
        assert!(!w.accepts(&marks("", " , ", "")), "blank tags are none");
    }

    #[test]
    fn an_empty_filter_accepts_everything_and_odd_text_does_not_panic() {
        let big = "x".repeat(70_000);
        for m in [
            Marks::default(),
            marks("", "", &big),
            marks("مهم", "وسم", "تعليق"),
            marks(" ", " , ", " "),
        ] {
            assert!(Wanted::default().accepts(&m));
            let (w, _) = parse("label:مهم tag:x comment:y has:mark !has:tag");
            let _ = w.accepts(&m);
        }
    }
}
