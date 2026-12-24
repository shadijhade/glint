//! Marks: a label, tags and a comment that stay with the file (docs/marks.md). Pure: no disk, no
//! clock. glint-core reads and writes the three homes (a file's own streams, `.glint-marks` beside it, the
//! ledger on this PC); this is what they hold and what is done with it.
//!
//! - [`labels`]: the named colors a label is chosen from ([`Label`]), and what a row draws ([`shown`]).
//! - [`lines`]: the text of `.glint-marks`, the ledger and an export ([`read_beside`], [`write_beside`]…).
//! - [`wanted`]: the filter of `label:`, `tag:`, `comment:` and `has:` ([`Wanted`], [`KEYS`]).
//! - [`xyplorer`]: XYplorer's `tag.dat`, read and written ([`XyFile`]).
//!
//! What these read comes from files anyone can write, so nothing here indexes: `clippy::indexing_slicing` is denied.

#![deny(clippy::indexing_slicing)]

pub mod labels;
pub mod lines;
#[cfg(test)]
mod proptests;
pub mod wanted;
pub mod xyplorer;

pub use labels::{Label, Shown, default_labels, label_of, settled, shown, shown_label};
pub use lines::{
    Beside, Export, LedgerRead, Line, NotAnExport, Why, clip_marks, clip_text, ledger_key, read_beside, read_export,
    read_ledger, write_beside, write_export, write_ledger,
};
pub use wanted::{Has, KEYS, Terms, Wanted};
pub use xyplorer::{XyExtra, XyFile, XyItem, XyKind, XyLabel};

use glint_query::is_mark;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// The streams marks live in, after the file's name: `C:\notes.txt:glint.label`. `glint.tags` is 0.16's and keeps
/// its name and format.
pub const STREAM_TAGS: &str = "glint.tags";
/// One line: the label's name.
pub const STREAM_LABEL: &str = "glint.label";
/// The comment, UTF-8, lines ended by `\n`.
pub const STREAM_COMMENT: &str = "glint.comment";
/// More is never read of a label's stream.
pub const LABEL_CAP: usize = 256;
/// Nor of the tags' (0.16's cap).
pub const TAGS_CAP: usize = 4096;
/// Nor of a comment's; the index keeps its first 4 KB.
pub const COMMENT_CAP: usize = 64 * 1024;
/// The hidden file beside the files, on a drive without streams.
pub const BESIDE_NAME: &str = ".glint-marks";
/// No more labels than this; an import's label past it comes in as a tag.
pub const MAX_LABELS: usize = 32;

/// What an item is marked with. Empty everywhere is no marks.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Marks {
    /// The label's name, as the file says it (it may be an old name of one: `Label::was`).
    pub label: Option<String>,
    /// One of each, in the order they were given.
    pub tags: Vec<String>,
    /// The comment's text, with lines ended by `
    /// `.
    pub comment: Option<String>,
}

impl Marks {
    /// No label, no tag, no comment.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.label.is_none() && self.tags.is_empty() && self.comment.is_none()
    }
}

/// A change asked of some items' marks (core's `marks_set`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    /// The label, or none.
    Label(Option<String>),
    /// Tags added and taken off (any case).
    Tags {
        /// The tags to add.
        add: Vec<String>,
        /// The tags to take off.
        remove: Vec<String>,
    },
    /// The comment, or none.
    Comment(Option<String>),
    /// All three at once: undo, a file made in another's place, import, and nothing else.
    Put(Marks),
    /// What was copied from another item (Paste marks): its tags are added, and its label and its comment take
    /// the place of the ones here, each only when it has one.
    Paste(Marks),
    /// No marks at all.
    Clear,
}

impl Change {
    /// What `marks` become with this change.
    #[must_use]
    pub fn apply(&self, marks: &Marks) -> Marks {
        let mut m = marks.clone();
        match self {
            Change::Label(l) => m.label.clone_from(l),
            Change::Tags { add, remove } => {
                let gone: HashSet<String> = remove.iter().map(|r| r.to_lowercase()).collect();
                m.tags.retain(|t| !gone.contains(&t.to_lowercase()));
                let mut seen: HashSet<String> = m.tags.iter().map(|t| t.to_lowercase()).collect();
                for a in add {
                    if seen.insert(a.to_lowercase()) {
                        m.tags.push(a.clone());
                    }
                }
            }
            Change::Comment(c) => m.comment.clone_from(c),
            Change::Put(p) => m = p.clone(),
            Change::Paste(p) => {
                m = Change::Tags {
                    add: p.tags.clone(),
                    remove: Vec::new(),
                }
                .apply(&m);
                m.label = p.label.clone().or(m.label);
                m.comment = p.comment.clone().or(m.comment);
            }
            Change::Clear => m = Marks::default(),
        }
        tidy(&m)
    }
}

/// What a row or a tile holds of a comment, for its tooltip and for a screen reader: all of a short one, the
/// first kilobyte of a long one (cut on a character). The whole of it is in Edit comment… and in the preview. A
/// row is made again every frame it is on screen, and a comment can be 64 KB.
#[must_use]
pub fn comment_brief(comment: &str) -> std::borrow::Cow<'_, str> {
    const MOST: usize = 1024;
    if comment.len() <= MOST {
        return comment.into();
    }
    let (brief, _) = comment.split_at(comment.floor_char_boundary(MOST));
    format!("{brief}…").into()
}

/// A comment as it is kept: `\n` line ends, no NULs, and nothing blank at its end.
#[must_use]
pub fn tidy_comment(comment: &str) -> String {
    comment
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace('\0', "")
        .trim_end()
        .to_string()
}

/// What any marks become before they are kept: one-line label (cut to `LABEL_CAP`), trimmed tags without
/// doubles (any case), a [tidy comment](tidy_comment), each only with something to see in it ([`is_mark`]). A comment is
/// never cut here: core refuses one over `COMMENT_CAP` with words.
pub fn tidy(marks: &Marks) -> Marks {
    fn line(s: &str) -> String {
        s.replace(['\r', '\n'], " ").trim().to_string()
    }
    let label = marks.label.as_deref().map(line).map(|mut l| {
        if l.len() > LABEL_CAP {
            let mut end = LABEL_CAP;
            while !l.is_char_boundary(end) {
                end -= 1;
            }
            l.truncate(end);
            l = l.trim().to_string();
        }
        l
    });
    let mut tags: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for t in marks.tags.iter().map(|t| line(t)).filter(|t| is_mark(t)) {
        if seen.insert(t.to_lowercase()) {
            tags.push(t);
        }
    }
    let comment = marks.comment.as_deref().map(tidy_comment);
    Marks {
        label: label.filter(|l| is_mark(l)),
        tags,
        comment: comment.filter(|c| is_mark(c)),
    }
}

/// Where an item's marks are kept: its own streams, the folder's `.glint-marks`, or the ledger on this PC.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Home {
    /// The item's own alternate data streams.
    Stream,
    /// The `.glint-marks` file beside the items, for a drive without streams.
    Beside,
    /// The ledger on this PC.
    Ledger,
}

/// What a change did to one item: its marks before, and after with where they are now, or why not.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    /// The item's path.
    pub path: String,
    /// The item's marks before the change.
    pub before: Marks,
    /// The marks after the change and where they are kept, or why they weren't changed.
    pub after: Result<(Marks, Home), NotMarked>,
}

/// Why an item's marks weren't changed, said in the interface's language. The error's text from Windows that some
/// carry is in Windows' language.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NotMarked {
    /// A drive's root has no marks.
    Drive,
    /// Nor has a whole share, a root like a drive's to Windows.
    Share,
    /// The label's name is longer than [`LABEL_CAP`] bytes.
    LongLabel,
    /// The tags don't fit in a file's 4 KB.
    TooManyTags,
    /// The comment is longer than 64 KB.
    LongComment,
    /// Windows refused the write to the item's own streams.
    Streams {
        /// The kind of the error Windows returned.
        kind: std::io::ErrorKind,
        /// The error's text.
        message: String,
    },
    /// A stream of the item couldn't be written, and the streams the change wrote couldn't all be put back, so the item
    /// holds some of the new marks and some of the old. Its marks are to be read again to show what it holds.
    Partly {
        /// The kind of the error the stream's write failed with.
        kind: std::io::ErrorKind,
        /// The error's text.
        message: String,
    },
    /// The ledger on this PC couldn't be saved.
    Ledger {
        /// The kind of the error the save failed with.
        kind: std::io::ErrorKind,
        /// The error's text.
        message: String,
    },
    /// The item's folder keeps its marks in a `.glint-marks` that goes past the caps of what is read, so it can't be
    /// changed, and marks kept on this PC instead would be hidden behind the line it holds for the item.
    BesideTooBig,
    /// The item's folder keeps its marks in a `.glint-marks` that couldn't be changed, and marks kept on this PC
    /// instead would be hidden behind the line it holds for the item, or may hold when it can't be read.
    Beside {
        /// The kind of the error reading or writing the file gave.
        kind: std::io::ErrorKind,
        /// The error's text.
        message: String,
    },
    /// The import's journal couldn't be written, so the import stopped before it changed the item, as the change
    /// couldn't have been taken back.
    Journal {
        /// The kind of the error the journal's write failed with.
        kind: std::io::ErrorKind,
        /// The error's text.
        message: String,
    },
}

impl NotMarked {
    /// Why the root `path` has no marks: it is a whole share, else a drive.
    #[must_use]
    pub fn root(path: &std::path::Path) -> NotMarked {
        match crate::paths::share_name(path) {
            Some(_) => NotMarked::Share,
            None => NotMarked::Drive,
        }
    }
}

impl std::fmt::Display for NotMarked {
    /// Why, in the interface's language; Windows' own text as Windows gives it.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        use crate::english;
        let language = crate::i18n::current();
        let said = |text, vars: &[(&str, &str)]| crate::i18n::t(language, text, vars);
        let why = match self {
            NotMarked::Drive => said(english!("A drive itself can't be marked"), &[]),
            NotMarked::Share => said(english!("A shared folder itself can't be marked"), &[]),
            NotMarked::LongLabel => said(
                english!("A label's name can be {max} bytes at most"),
                &[("max", &crate::format::format_count(LABEL_CAP))],
            ),
            NotMarked::TooManyTags => said(english!("These are more tags than a file can hold (4 KB)"), &[]),
            NotMarked::LongComment => said(english!("A comment can be 64 KB at most"), &[]),
            NotMarked::Streams { message, .. } => return f.write_str(message),
            NotMarked::Partly { message, .. } => said(
                english!("Some of the marks changed and some didn't: {message}"),
                &[("message", message)],
            ),
            NotMarked::Ledger { message, .. } => said(
                english!("Couldn't keep the marks on this PC: {message}"),
                &[("message", message)],
            ),
            NotMarked::BesideTooBig => said(english!("This folder's marks file is too big to change"), &[]),
            NotMarked::Beside { message, .. } => said(
                english!("Couldn't change this folder's marks file: {message}"),
                &[("message", message)],
            ),
            NotMarked::Journal { message, .. } => said(
                english!("The import stopped, as it couldn't keep the marks before to take back: {message}"),
                &[("message", message)],
            ),
        };
        f.write_str(&why)
    }
}

/// How an import meets the marks an item already has in Glint.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Meet {
    /// The label if it has none, the tags added, the comment if it has none.
    #[default]
    Fill,
    /// The source's replace Glint's, all three.
    Replace,
}

/// What an item gets when `incoming` meets what it `has`, and whether a different comment of Glint's was
/// kept (the report says so).
#[must_use]
pub fn meet(has: &Marks, incoming: &Marks, how: Meet) -> (Marks, bool) {
    let (has, incoming) = (tidy(has), tidy(incoming));
    match how {
        Meet::Replace => (incoming, false),
        Meet::Fill => {
            let mut tags = has.tags.clone();
            let mut seen: HashSet<String> = tags.iter().map(|t| t.to_lowercase()).collect();
            for t in &incoming.tags {
                if seen.insert(t.to_lowercase()) {
                    tags.push(t.clone());
                }
            }
            let differ = matches!((&has.comment, &incoming.comment), (Some(a), Some(b)) if a != b);
            let out = Marks {
                label: has.label.or(incoming.label),
                tags,
                comment: has.comment.or(incoming.comment),
            };
            (out, differ)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refusal_says_why_in_words() {
        let ledger = NotMarked::Ledger {
            kind: std::io::ErrorKind::PermissionDenied,
            message: "Access is denied.".into(),
        };
        assert_eq!(
            ledger.to_string(),
            "Couldn't keep the marks on this PC: Access is denied."
        );
        let root = |path: &str| NotMarked::root(std::path::Path::new(path)).to_string();
        assert_eq!(root("C:\\"), "A drive itself can't be marked");
        assert_eq!(root(r"\\nas\photos"), "A shared folder itself can't be marked");
        let beside = NotMarked::Beside {
            kind: std::io::ErrorKind::PermissionDenied,
            message: "Access is denied.".into(),
        };
        assert_eq!(
            beside.to_string(),
            "Couldn't change this folder's marks file: Access is denied."
        );
        assert_eq!(
            NotMarked::BesideTooBig.to_string(),
            "This folder's marks file is too big to change"
        );
        let partly = NotMarked::Partly {
            kind: std::io::ErrorKind::StorageFull,
            message: "There is not enough space on the disk.".into(),
        };
        assert_eq!(
            partly.to_string(),
            "Some of the marks changed and some didn't: There is not enough space on the disk."
        );
        assert_eq!(
            NotMarked::LongLabel.to_string(),
            "A label's name can be 256 bytes at most"
        );
        let journal = NotMarked::Journal {
            kind: std::io::ErrorKind::StorageFull,
            message: "There is not enough space on the disk.".into(),
        };
        assert_eq!(
            journal.to_string(),
            "The import stopped, as it couldn't keep the marks before to take back: There is not enough space on the disk."
        );
    }

    /// Why an item wasn't marked is said in the interface's language: each of Glint's texts comes from the catalog,
    /// which the pseudo-language marks with brackets. They were English whatever the language.
    #[test]
    fn a_refusal_says_why_in_the_language_shown() {
        use crate::i18n::{Language, speaking};
        let windows = |kind| (kind, "Access is denied.".to_string());
        let (kind, message) = windows(std::io::ErrorKind::PermissionDenied);
        let all = [
            NotMarked::Drive,
            NotMarked::Share,
            NotMarked::LongLabel,
            NotMarked::TooManyTags,
            NotMarked::LongComment,
            NotMarked::Partly {
                kind,
                message: message.clone(),
            },
            NotMarked::Ledger {
                kind,
                message: message.clone(),
            },
            NotMarked::BesideTooBig,
            NotMarked::Beside {
                kind,
                message: message.clone(),
            },
            NotMarked::Journal {
                kind,
                message: message.clone(),
            },
        ];
        for why in all {
            let said = speaking(Language::Pseudo, || why.to_string());
            assert!(said.starts_with('[') && said.ends_with(']'), "{said}");
        }
        // Windows' own words are as Windows gives them, in its language.
        let streams = NotMarked::Streams { kind, message };
        assert_eq!(speaking(Language::Pseudo, || streams.to_string()), "Access is denied.");
    }

    fn m(label: Option<&str>, tags: &[&str], comment: Option<&str>) -> Marks {
        Marks {
            label: label.map(String::from),
            tags: tags.iter().map(ToString::to_string).collect(),
            comment: comment.map(String::from),
        }
    }

    #[test]
    fn tidy_makes_a_label_one_trimmed_line() {
        assert_eq!(
            tidy(&m(Some("  In\nreview "), &[], None)).label.as_deref(),
            Some("In review")
        );
        assert_eq!(tidy(&m(Some(" \n "), &[], None)).label, None);
    }

    #[test]
    fn tidy_cuts_a_long_label_on_a_character_boundary() {
        let l = tidy(&m(Some(&"\u{e9}".repeat(300)), &[], None))
            .label
            .unwrap_or_default();
        assert!(l.len() <= LABEL_CAP && !l.is_empty());
        assert!(l.chars().all(|c| c == '\u{e9}'));
    }

    #[test]
    fn tidy_keeps_one_trimmed_tag_of_each_in_any_case() {
        let t = tidy(&m(None, &[" a ", "", "A", "b\nc"], None));
        assert_eq!(t.tags, vec!["a", "b c"]);
    }

    #[test]
    fn tidy_ends_a_comments_lines_with_newlines_and_trims_its_end() {
        assert_eq!(
            tidy(&m(None, &[], Some("one\r\ntwo\r  \n\n"))).comment.as_deref(),
            Some("one\ntwo")
        );
        assert_eq!(tidy(&m(None, &[], Some("a\0b"))).comment.as_deref(), Some("ab"));
    }

    #[test]
    fn tidy_turns_a_comment_of_spaces_into_none() {
        assert_eq!(tidy(&m(None, &[], Some("  \n "))).comment, None);
    }

    #[test]
    fn tidy_leaves_out_what_has_nothing_to_see_in_it() {
        let unseen = m(Some("\0\0"), &["\u{200B}", "a", "\0"], Some("\u{FEFF}"));
        assert_eq!(tidy(&unseen), m(None, &["a"], None));
    }

    #[test]
    fn tidy_never_cuts_a_comment() {
        let c = "x".repeat(70_000);
        assert_eq!(tidy(&m(None, &[], Some(&c))).comment.map(|c| c.len()), Some(70_000));
    }

    #[test]
    fn tidying_twice_changes_nothing() {
        let a = tidy(&m(Some(" x\ny "), &["A", "a", " b"], Some("c\r\nd \n")));
        assert_eq!(tidy(&a), a);
    }

    fn full() -> Marks {
        m(Some("Red"), &["Work", "old"], Some("note"))
    }

    #[test]
    fn a_change_sets_or_takes_off_the_label() {
        assert_eq!(
            Change::Label(Some("Blue".into())).apply(&full()).label.as_deref(),
            Some("Blue")
        );
        let none = Change::Label(None).apply(&full());
        assert_eq!(
            (none.label, none.tags, none.comment),
            (None, full().tags, full().comment)
        );
    }

    #[test]
    fn a_change_adds_and_takes_off_tags_in_any_case() {
        let c = Change::Tags {
            add: vec!["New".into(), "work".into()],
            remove: vec!["OLD".into()],
        };
        assert_eq!(c.apply(&full()).tags, vec!["Work", "New"]);
        assert_eq!(c.apply(&full()).label.as_deref(), Some("Red"));
    }

    #[test]
    fn a_change_sets_or_takes_off_the_comment() {
        assert_eq!(
            Change::Comment(Some("hi".into())).apply(&full()).comment.as_deref(),
            Some("hi")
        );
        let none = Change::Comment(None).apply(&full());
        assert_eq!((none.comment, none.label), (None, full().label));
    }

    #[test]
    fn put_and_label_tidy_what_they_are_given() {
        let put = Change::Put(m(Some("a\nb"), &["x", "X"], None)).apply(&full());
        assert_eq!(put, m(Some("a b"), &["x"], None));
        assert_eq!(
            Change::Label(Some("a\nb".into())).apply(&full()).label.as_deref(),
            Some("a b")
        );
    }

    #[test]
    fn paste_adds_the_tags_and_replaces_a_label_and_a_comment_only_with_one() {
        let all = Change::Paste(m(Some("Blue"), &["New", "work"], Some("hi"))).apply(&full());
        assert_eq!(all, m(Some("Blue"), &["Work", "old", "New"], Some("hi")));
        let tags_only = Change::Paste(m(None, &["New"], None)).apply(&full());
        assert_eq!(tags_only, m(Some("Red"), &["Work", "old", "New"], Some("note")));
    }

    #[test]
    fn a_long_comment_is_brief_in_a_row_and_a_short_one_is_whole() {
        assert_eq!(comment_brief("hi\nthere"), "hi\nthere");
        let long = "é".repeat(5000);
        let brief = comment_brief(&long);
        assert!(brief.len() <= 1024 + '…'.len_utf8() && brief.ends_with('…'));
        assert!(brief.trim_end_matches('…').chars().all(|c| c == 'é'));
    }

    #[test]
    fn clear_leaves_no_marks() {
        assert!(Change::Clear.apply(&full()).is_empty());
    }

    #[test]
    fn fill_takes_a_label_only_when_there_is_none() {
        let inc = m(Some("Blue"), &[], None);
        assert_eq!(
            meet(&m(None, &[], None), &inc, Meet::Fill).0.label.as_deref(),
            Some("Blue")
        );
        assert_eq!(
            meet(&m(Some("Red"), &[], None), &inc, Meet::Fill).0.label.as_deref(),
            Some("Red")
        );
    }

    #[test]
    fn fill_adds_tags_without_doubles_in_any_case() {
        let (out, _) = meet(&m(None, &["Work"], None), &m(None, &["work", "new"], None), Meet::Fill);
        assert_eq!(out.tags, vec!["Work", "new"]);
    }

    #[test]
    fn fill_takes_a_comment_only_when_there_is_none() {
        let inc = m(None, &[], Some("theirs"));
        assert_eq!(meet(&Marks::default(), &inc, Meet::Fill), (inc.clone(), false));
        assert_eq!(
            meet(&m(None, &[], Some("mine")), &inc, Meet::Fill).0.comment.as_deref(),
            Some("mine")
        );
    }

    #[test]
    fn fill_says_so_when_two_different_comments_met() {
        let (out, differ) = meet(&m(None, &[], Some("mine")), &m(None, &[], Some("theirs")), Meet::Fill);
        assert!(differ && out.comment.as_deref() == Some("mine"));
        let (_, same) = meet(&m(None, &[], Some("a")), &m(None, &[], Some("a")), Meet::Fill);
        assert!(!same);
    }

    #[test]
    fn replace_gives_the_incoming_marks_even_when_empty() {
        assert_eq!(
            meet(&full(), &Marks::default(), Meet::Replace),
            (Marks::default(), false)
        );
        let inc = m(Some("Blue"), &["z"], None);
        assert_eq!(meet(&full(), &inc, Meet::Replace), (inc, false));
    }
}
