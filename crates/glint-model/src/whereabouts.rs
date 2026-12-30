//! What a long list has come to, in a word: what the label beside the scroll bar says while its thumb is held.

use crate::cut::Cut;
use crate::entries::{FileEntry, SortKey};
use crate::file_types::type_label;
use crate::format::{format_day_shared, format_size};
use crate::i18n;

/// The most letters of a name that are said. Of a longer one they are the last ones, where it differs.
const MOST: usize = 28;

/// What a list sorted `by` something has come to where `here` is at the top of the view: a day, a size, a type, or as much
/// of the name as tells it from `there`, the item a page further on, or a page before at the end of the list.
///
/// `None` for a sort with nothing to say in a word, and for a folder in a list by size.
#[must_use]
pub fn whereabouts(here: &FileEntry, there: Option<&FileEntry>, by: SortKey, now: i64) -> Option<String> {
    let said = match by {
        SortKey::Name => told_apart(&here.name, there.map_or("", |there| there.name.as_str())),
        SortKey::Modified => format_day_shared(here.modified, now, i18n::current()).to_string(),
        SortKey::Type => type_label(here),
        SortKey::Size if !here.dir => format_size(here.size),
        SortKey::OnDisk if !here.dir => format_size(here.on_disk.bytes()?),
        _ => return None,
    };
    (!said.is_empty()).then_some(said)
}

/// The beginning of `name` up to the first letter that `other` has another one for, as the words at the top of a
/// dictionary's pages: "Ma" beside "Me". A number is said whole, so numbered files are told apart too.
fn told_apart(name: &str, other: &str) -> String {
    let same = |(a, b): &(char, char)| a.to_lowercase().eq(b.to_lowercase());
    let alike = name.chars().zip(other.chars()).take_while(same).count();
    let digits = name.chars().skip(alike).take_while(char::is_ascii_digit).count();
    let most = alike + digits.max(1);
    let end = name.char_indices().nth(most).map_or(name.len(), |(at, _)| at);
    let said = name.cut(..end);
    match said.chars().count().checked_sub(MOST) {
        Some(over) if over > 0 => std::iter::once('…').chain(said.chars().skip(over)).collect(),
        _ => said.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entries::{OnDisk, RawEntry, with_details};

    const DAY: i64 = 86_400_000;
    const NOW: i64 = 20_000 * DAY;

    fn entry(name: &str, size: u64, modified: i64) -> FileEntry {
        let raw = RawEntry {
            name: name.into(),
            size,
            modified,
            ..RawEntry::default()
        };
        with_details(raw, "C:\\a")
    }

    #[test]
    fn a_name_is_said_as_far_as_it_tells_the_pages_apart() {
        for (name, other, said) in [
            ("Makefile", "Meadow.txt", "Ma"),
            ("makefile", "Meadow.txt", "ma"),
            ("Zebra", "", "Z"),
            ("IMG_4512.jpg", "IMG_4587.jpg", "IMG_4512"),
            ("IMG_4512.jpg", "IMG_4512.jpg", "IMG_4512.jpg"),
            ("photo 9.jpg", "photo 95.jpg", "photo 9."),
            ("تقرير", "تفاح", "تق"),
            ("", "a", ""),
        ] {
            assert_eq!(told_apart(name, other), said, "{name} beside {other}");
        }
        let long = "Minutes of the meeting of the board on 2026-03-14.docx";
        let next = "Minutes of the meeting of the board on 2026-07-02.docx";
        assert_eq!(told_apart(long, next), "…ting of the board on 2026-03");
    }

    #[test]
    fn a_sort_says_what_it_sorts_by() {
        let (here, there) = (entry("a.txt", 1536, NOW - DAY), entry("b.txt", 0, NOW));
        let said = |by| whereabouts(&here, Some(&there), by, NOW);
        assert_eq!(said(SortKey::Name).as_deref(), Some("a"));
        assert_eq!(said(SortKey::Size), Some(format_size(1536)));
        assert_eq!(said(SortKey::Type), Some(type_label(&here)));
        assert_eq!(said(SortKey::Modified).as_deref(), Some("Yesterday"));
        // A length or an artist isn't known here, and a file can lack its date.
        assert_eq!(said(SortKey::Duration), None);
        assert_eq!(whereabouts(&entry("a", 0, 0), None, SortKey::Modified, NOW), None);
        // What it takes up on the disk is said once it is known.
        assert_eq!(said(SortKey::OnDisk), None);
        let on_disk = OnDisk::of(4096);
        let here = FileEntry { on_disk, ..here };
        assert_eq!(whereabouts(&here, None, SortKey::OnDisk, NOW), Some(format_size(4096)));
        let folder = FileEntry { dir: true, ..here };
        for by in [SortKey::Size, SortKey::OnDisk] {
            assert_eq!(whereabouts(&folder, None, by, NOW), None);
        }
    }
}
