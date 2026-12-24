//! The search box's words and rules, without any window: which filters it offers, and what is a path typed in it.

/// A filter the box offers when it is empty: what choosing one types, an example, and what it means.
pub(super) type Offer = (&'static str, &'static str, &'static str);

/// The search box's filters, as it offers them when empty.
pub(super) const FILTERS: [Offer; 7] = [
    (
        "ext:",
        "ext:pdf",
        glint_model::english!("of a type (ext:jpg,png for more)"),
    ),
    (
        "tag:",
        "tag:work",
        glint_model::english!("with that tag (tag:red;blue for either)"),
    ),
    (
        "path:",
        "path:src\\lib",
        glint_model::english!("matching folder or file path (or type \\ or /)"),
    ),
    (
        "size:>",
        "size:>10mb",
        glint_model::english!("bigger than (size:<1kb smaller)"),
    ),
    (
        "dm:",
        "dm:7d",
        glint_model::english!("changed in the last 7 days (dm:>1y before)"),
    ),
    ("file:", "file:", glint_model::english!("files only")),
    ("folder:", "folder:", glint_model::english!("folders only")),
];

/// What photos, videos and songs say of themselves (media.rs reads it): as you type.
pub(super) const PROP_FILTERS: [Offer; 5] = [
    (
        "width:>",
        "width:>1920",
        glint_model::english!("wider than (height:<1080 too), photos and videos"),
    ),
    (
        "taken:",
        "taken:2024",
        glint_model::english!("taken in 2024 (taken:2024-06, taken:>2023, taken:7d)"),
    ),
    (
        "camera:",
        "camera:pixel",
        glint_model::english!("taken with that camera"),
    ),
    (
        "duration:>",
        "duration:>5m",
        glint_model::english!("longer than 5 minutes (1:30, 90s), videos and songs"),
    ),
    (
        "artist:",
        "artist:beatles",
        glint_model::english!("songs by (album: too)"),
    ),
];

/// Whether the text starts with a drive letter and a separator (`C:\`, `d:/`): a path typed in the box.
pub(super) fn starts_with_drive(text: &str) -> bool {
    let b = text.as_bytes();
    b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_typed_drive_path_starts_with_a_letter_and_a_separator() {
        assert!(starts_with_drive("C:\\Users"));
        assert!(starts_with_drive("d:/x"));
        assert!(!starts_with_drive("C:"));
        assert!(!starts_with_drive("report"));
    }

    #[test]
    fn the_filter_offers_and_their_examples_match() {
        assert_eq!(FILTERS.len(), 7);
        assert_eq!(PROP_FILTERS.len(), 5);
        assert!(FILTERS.iter().all(|(start, example, _)| example.starts_with(start)));
        assert!(
            PROP_FILTERS
                .iter()
                .all(|(start, example, _)| example.starts_with(start))
        );
    }
}
