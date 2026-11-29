//! The small file kinds with their own previews (contacts, calendars, design files...). The table is kept here, away
//! from the UI crate, so telling which kind a file is needs none of the preview's code.

use serde::{Deserialize, Serialize};

/// The kinds of file the small previews show. The serialized names are lowercase ("contact", "calendar", ...).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SmallKind {
    /// vCard contacts (.vcf, .vcard).
    Contact,
    /// Calendar entries (.ics, .ical).
    Calendar,
    /// Paint and design files that are archives of layers (.kra, .ora, .procreate, .sketch).
    Design,
}

/// The small preview kind of a file extension, or `None` when no small preview handles it.
///
/// The extension is lowercased and has no dot (`FileEntry.ext`), and the match is exact.
///
/// An extension the table doesn't list (`constructor`, `toString`...) has no kind: `None`.
pub fn small_kind_of(ext: &str) -> Option<SmallKind> {
    match ext {
        "vcf" | "vcard" => Some(SmallKind::Contact),
        "ics" | "ical" => Some(SmallKind::Calendar),
        "kra" | "ora" | "procreate" | "sketch" => Some(SmallKind::Design),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // The check files do not assert smallKind, so these tests cover the table itself: one case per group.
    #[test]
    fn small_kind_of_maps_each_extension_group() {
        assert_eq!(small_kind_of("vcf"), Some(SmallKind::Contact));
        assert_eq!(small_kind_of("vcard"), Some(SmallKind::Contact));
        assert_eq!(small_kind_of("ics"), Some(SmallKind::Calendar));
        assert_eq!(small_kind_of("ical"), Some(SmallKind::Calendar));
        // Mail has had no preview of its own since 0.14.
        assert_eq!(small_kind_of("eml"), None);
        assert_eq!(small_kind_of("msg"), None);
        assert_eq!(small_kind_of("kra"), Some(SmallKind::Design));
        assert_eq!(small_kind_of("ora"), Some(SmallKind::Design));
        assert_eq!(small_kind_of("procreate"), Some(SmallKind::Design));
        assert_eq!(small_kind_of("sketch"), Some(SmallKind::Design));
        // Graphviz and Mermaid files are text since 0.14 and 0.12.
        assert_eq!(small_kind_of("dot"), None);
        assert_eq!(small_kind_of("gv"), None);
        assert_eq!(small_kind_of("mmd"), None);
    }

    #[test]
    fn small_kind_of_is_exact_and_ignores_unknown_extensions() {
        assert_eq!(small_kind_of("VCF"), None);
        assert_eq!(small_kind_of(""), None);
        assert_eq!(small_kind_of("txt"), None);
        assert_eq!(small_kind_of("constructor"), None);
        assert_eq!(small_kind_of("__proto__"), None);
    }

    #[test]
    fn small_kind_serializes_to_the_ts_names() {
        assert_eq!(
            serde_json::to_string(&SmallKind::Calendar).ok().as_deref(),
            Some("\"calendar\"")
        );
        assert_eq!(
            serde_json::from_str::<SmallKind>("\"design\"").ok(),
            Some(SmallKind::Design)
        );
    }
}
