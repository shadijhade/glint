//! The encodings a text file can be read as, and what people call them.

use crate::i18n;
use crate::t;
use glint_model::english;
use gpui_kit::SharedString;

/// An encoding a text file can be read as.
#[derive(Debug)]
pub(super) struct Encoding {
    /// `encoding_rs`'s name for it.
    pub(super) label: &'static str,
    /// What it is called.
    pub(super) name: &'static str,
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

/// The encoding with this label. One that isn't to choose from has none: UTF-32, which a file is read as by its mark.
pub(super) fn encoding(label: &str) -> Option<&'static Encoding> {
    ENCODINGS
        .iter()
        .find(|encoding| encoding.label.eq_ignore_ascii_case(label))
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
