//! The encodings a text file can be read as, what people call them, and how a preview's foot offers them.

use super::foot::{choice, menu_button};
use crate::components::menus::{Choice, Node};
use crate::kit::prelude::*;
use crate::theme::{Tokens, Tone};
use crate::{i18n, t};
use glint_model::english;
use std::iter;

/// An encoding a text file can be read as.
#[derive(Debug)]
pub(super) struct Encoding {
    /// `encoding_rs`'s name for it.
    pub(super) label: &'static str,
    /// What it is called.
    name: &'static str,
    /// The writing it is for.
    writing: &'static str,
}

impl Encoding {
    const fn new(label: &'static str, name: &'static str, writing: &'static str) -> Self {
        Self { label, name, writing }
    }

    /// Its name with the writing it is for: "Arabic (Windows-1256)".
    pub(super) fn full_name(&self) -> SharedString {
        // For translators: an encoding of text files, as in "Arabic (Windows-1256)".
        t!(
            "{writing} ({encoding})",
            writing = i18n::translate(self.writing),
            encoding = self.name
        )
    }
}

/// The encodings to choose from, the likeliest of each writing first.
pub(super) const ENCODINGS: [Encoding; 22] = [
    Encoding::new("UTF-8", "UTF-8", english!("Unicode")),
    Encoding::new("UTF-16LE", "UTF-16 LE", english!("Unicode")),
    Encoding::new("UTF-16BE", "UTF-16 BE", english!("Unicode")),
    Encoding::new("windows-1256", "Windows-1256", english!("Arabic")),
    Encoding::new("ISO-8859-6", "ISO-8859-6", english!("Arabic")),
    Encoding::new("windows-1252", "Windows-1252", english!("Western")),
    Encoding::new("windows-1250", "Windows-1250", english!("Central European")),
    Encoding::new("windows-1251", "Windows-1251", english!("Cyrillic")),
    Encoding::new("KOI8-R", "KOI8-R", english!("Cyrillic")),
    Encoding::new("IBM866", "DOS 866", english!("Cyrillic")),
    Encoding::new("windows-1253", "Windows-1253", english!("Greek")),
    Encoding::new("windows-1254", "Windows-1254", english!("Turkish")),
    Encoding::new("windows-1255", "Windows-1255", english!("Hebrew")),
    Encoding::new("windows-1257", "Windows-1257", english!("Baltic")),
    Encoding::new("windows-1258", "Windows-1258", english!("Vietnamese")),
    Encoding::new("windows-874", "Windows-874", english!("Thai")),
    Encoding::new("Shift_JIS", "Shift_JIS", english!("Japanese")),
    Encoding::new("EUC-JP", "EUC-JP", english!("Japanese")),
    Encoding::new("gb18030", "GB18030", english!("Chinese, simplified")),
    Encoding::new("GBK", "GBK", english!("Chinese, simplified")),
    Encoding::new("Big5", "Big5", english!("Chinese, traditional")),
    Encoding::new("EUC-KR", "EUC-KR", english!("Korean")),
];

/// What a file is in that nothing is said of.
const PLAIN: &str = "UTF-8";

/// The encoding with this label. One that isn't to choose from has none: UTF-32, which a file is read as by its mark.
fn encoding(label: &str) -> Option<&'static Encoding> {
    ENCODINGS
        .iter()
        .find(|encoding| encoding.label.eq_ignore_ascii_case(label))
}

/// The button that says which encoding a file was read in, and opens the menu of [`encoding_rows`]. `label` is None for
/// plain UTF-8.
pub(super) fn encoding_button(id: &'static str, label: Option<&str>, guessed: bool, open: bool, t: &Tokens) -> Button {
    let label = label.unwrap_or(PLAIN);
    let (name, full_name) = match encoding(label) {
        Some(encoding) => (encoding.name.into(), encoding.full_name()),
        None => (SharedString::from(label.to_owned()), label.to_owned().into()),
    };
    let hint = if guessed {
        t!("Detected as {name}: choose another", name = full_name)
    } else {
        t!("Read as {name}: choose another", name = full_name)
    };
    menu_button(id, name, hint, open, t)
        // A guess can be wrong, which shows in the text.
        .when(guessed, |button| button.text_color(Tone::Amber.bar_text(t.dark)))
}

/// The encodings to choose from, of a file read in the one with this label (None: plain UTF-8). A row carries what
/// `pick` makes of its encoding's label.
pub(super) fn encoding_rows<P: Choice>(label: Option<&str>, pick: impl Fn(&'static str) -> P) -> Vec<Node> {
    let label = label.unwrap_or(PLAIN);
    let encodings = ENCODINGS.iter().map(|encoding| {
        let on = encoding.label.eq_ignore_ascii_case(label);
        choice(encoding.full_name(), pick(encoding.label), on)
    });
    iter::once(Node::Heading(t!("Read as"))).chain(encodings).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn an_encoding_is_found_by_its_label_in_any_case() {
        let name = |label| encoding(label).map(|encoding| encoding.name);
        assert_eq!(name("windows-1256"), Some("Windows-1256"));
        assert_eq!(name("GB18030"), Some("GB18030"));
        assert_eq!(name("ibm866"), Some("DOS 866"));
        assert_eq!(name("UTF-32LE"), None, "read by its mark alone");
        let labels: HashSet<_> = ENCODINGS.iter().map(|encoding| encoding.label).collect();
        assert_eq!(labels.len(), ENCODINGS.len());
    }

    /// The engine reads a file as detected when it doesn't know the encoding it is given, and nobody would be told.
    #[test]
    fn every_encoding_is_one_the_engine_reads() {
        for encoding in &ENCODINGS {
            let read = glint_core::textenc::decode_as(b"", encoding.label, false);
            assert_eq!(read.as_deref(), Some(""), "{}", encoding.label);
        }
    }

    #[test]
    fn a_full_name_says_what_writing_it_is_for() {
        let names = ["UTF-8", "windows-1256"].map(|label| encoding(label).map(Encoding::full_name));
        assert_eq!(names[0].as_deref(), Some("Unicode (UTF-8)"));
        assert_eq!(names[1].as_deref(), Some("Arabic (Windows-1256)"));
    }
}
