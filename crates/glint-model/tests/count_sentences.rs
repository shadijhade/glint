//! Arabic's forms of a count's whole sentence, read from a catalog file. The file stands in for the built-in
//! catalog for the whole process, so the test has a binary of its own that the unit tests don't share.

// A test panics when it fails. clippy.toml's check-private-items, there so that private unsafe functions document
// their safety, also makes missing_panics_doc ask every test function for a section saying so.
#![cfg_attr(test, allow(clippy::missing_panics_doc, reason = "a test panics when it fails"))]

use glint_model::format::plural_sentence;
use glint_model::i18n::{self, Language};

/// A count's two sentences as the extractor notes them, with the forms two and few of the other one. The text for
/// one and the form two leave `{n}` out, since the number is known.
const CATALOG: &str = "msgid \"\"\nmsgstr \"Language: ar\\n\"\n\n\
    #. a count of one: {n} is 1\nmsgid \"{n} day ago\"\nmsgstr \"منذ يوم\"\n\n\
    #. a count other than one: {n} is the number\nmsgid \"{n} days ago\"\nmsgstr \"منذ {n} يوم\"\n\n\
    msgctxt \"two\"\nmsgid \"{n} days ago\"\nmsgstr \"منذ يومين\"\n\n\
    msgctxt \"few\"\nmsgid \"{n} days ago\"\nmsgstr \"منذ {n} أيام\"\n";

#[test]
fn each_count_reads_the_sentence_its_form_asks_for() {
    let folder = std::env::temp_dir().join(format!("glint-count-sentences-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join("ar.po");
    std::fs::write(&file, CATALOG).unwrap();
    let read = i18n::use_catalog_file(&file).unwrap();
    std::fs::remove_dir_all(&folder).ok();
    assert_eq!(read.left_out, Vec::<String>::new());
    assert_eq!(read.translated, 4);

    let ago = |n| i18n::speaking(Language::Ar, || plural_sentence(n, "{n} day ago", "{n} days ago", &[]));
    assert_eq!(ago(1), "منذ يوم");
    assert_eq!(ago(2), "منذ يومين");
    assert_eq!(ago(3), "منذ 3 أيام");
    // The form many (11 to 99) isn't in the file, so the other sentence is used.
    assert_eq!(ago(11), "منذ 11 يوم");
    assert_eq!(ago(101), "منذ 101 يوم");
}
