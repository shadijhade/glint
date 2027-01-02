//! The details under a preview: type, size, date and place, and what a photo, video or song says of itself. They
//! fold to one line of what matters most.

mod card;

pub use card::{DetailsCard, DetailsLine, Reading};

use super::choose::readable;
use super::sources::Media;
use crate::{i18n, t};
use glint_core::media::{is_read_by_windows, medium_of};
use glint_model::english;
use glint_model::entries::{FileEntry, is_off_disk, is_recycled};
use glint_model::file_types::type_label;
use glint_model::format::{format_date, format_day_shared, format_full_date, format_size, now_ms, plural};
use glint_model::num::usize_from_u64;
use glint_model::paths::{base_name, into_text, parent_path};
use gpui_kit::SharedString;

/// Photos, videos and songs whose details can be read: on disk as files of their own, and here already, since reading an
/// online-only one would download it.
#[must_use]
pub fn has_details(entry: &FileEntry) -> bool {
    let says_more = || medium_of(entry.ext()).is_some() || is_read_by_windows(entry.ext(), entry.size);
    readable(entry) && !is_off_disk(entry) && says_more()
}

/// Where a row's value leads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Link {
    /// Where a photo or video was taken, to this address on a map.
    Map(String),
    /// The folder the item is in.
    Folder,
}

/// One row: what it is, its label, and its value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// What the row is in any language: its label's English ("Type", "Camera", glint-core's
    /// [`PLACE`](glint_core::media::PLACE)).
    pub key: &'static str,
    /// The label as shown: the key in the interface's language.
    pub label: SharedString,
    pub value: String,
    pub link: Option<Link>,
}

impl Row {
    /// The row called `key`, which is translated.
    pub(in crate::components) fn new(key: &'static str, value: String, link: Option<Link>) -> Self {
        Row {
            key,
            label: i18n::translate(key),
            value,
            link,
        }
    }
}

/// A size and its exact count of bytes: "1.5 KB (1,536 bytes)".
pub(in crate::components) fn size_and_bytes(size: u64) -> SharedString {
    t!(
        "{size} ({bytes})",
        size = format_size(size),
        bytes = plural(usize_from_u64(size), "byte")
    )
}

/// The rows under the preview: what the file says of itself, then Type, Size (not for a folder, except in the
/// Recycle Bin), Size on disk, Modified (Deleted there) and Location (Deleted from there). What isn't known has no row, but
/// for the date, which says so. `in_gallery` is for an item the Gallery lists: its date may be the day it was taken, so it is
/// not called the day it was modified.
pub fn rows(entry: &FileEntry, media: Option<&Media>, in_gallery: bool) -> Vec<Row> {
    let recycled = is_recycled(entry);
    let mut rows = Vec::new();
    if let Some(media) = media {
        rows.extend(media_rows(&media.rows, media.place));
    }
    rows.push(Row::new(english!("Type"), type_label(entry), None));
    if !entry.dir || recycled {
        rows.push(Row::new(english!("Size"), size_and_bytes(entry.size).to_string(), None));
    }
    if let Some(on_disk) = entry.on_disk.bytes().filter(|_| !entry.dir) {
        rows.push(Row::new(
            english!("Size on disk"),
            size_and_bytes(on_disk).to_string(),
            None,
        ));
    }
    let date = if entry.modified == 0 {
        t!("Unknown").to_string()
    } else {
        format_full_date(entry.modified)
    };
    if recycled {
        let origin = entry.origin.as_deref().map(into_text).unwrap_or_default();
        rows.push(Row::new(english!("Deleted"), date, None));
        // The folder may be gone too, so it isn't a link.
        rows.push(Row::new(english!("Deleted from"), origin, None));
    } else {
        let folder = parent_path(&into_text(entry.path.clone()));
        let label = if in_gallery {
            english!("Date")
        } else {
            english!("Modified")
        };
        rows.push(Row::new(label, date, None));
        rows.push(Row::new(english!("Location"), folder, Some(Link::Folder)));
    }
    rows.retain(|row| !row.value.is_empty());
    rows
}

/// What a photo, video or song says of itself, as core reads it. That it was taken at `place` leads to a map.
pub(in crate::components) fn media_rows(
    told: &[(&'static str, String)],
    place: Option<[f64; 2]>,
) -> impl Iterator<Item = Row> {
    told.iter().map(move |&(key, ref value)| {
        let place = place.filter(|_| key == glint_core::media::PLACE);
        Row::new(key, value.clone(), place.map(|place| Link::Map(map_link(place))))
    })
}

/// The folder an item is in, or was in before it was deleted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    /// What the folder is to the item, in the interface's language: its row's label ("Location", "Deleted from").
    pub label: SharedString,
    /// The folder's own name: the last part of its path.
    pub name: String,
    pub path: String,
    /// Whether it can be gone to. The folder a deleted item was in may be gone too.
    pub link: bool,
}

/// What an item's details fold to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Brief {
    /// What it is, how big and when it was changed (or deleted), set apart as the interface's language does: "PNG
    /// image · 279 KB · Dec 13, 2026 3:32 PM".
    pub line: String,
    /// The same without the time of day, for a narrow preview.
    pub short: String,
    /// The folder it is in, when it is in one.
    pub place: Option<Place>,
}

/// The line the details of `entry` fold to: its type, its size (not a folder's, except in the Recycle Bin) and its
/// date as the list words it, then the folder it is in. What isn't known is left out. What a photo, video or song
/// says of itself is not on it: the preview has a picture's size and a video's length on a bar of its own.
pub fn brief(entry: &FileEntry) -> Brief {
    let recycled = is_recycled(entry);
    let mut facts = vec![type_label(entry)];
    if !entry.dir || recycled {
        facts.push(format_size(entry.size));
    }
    let with = |date: String| {
        let facts = facts.iter().cloned().chain(Some(date).filter(|date| !date.is_empty()));
        i18n::join(&facts.collect::<Vec<_>>(), i18n::Separator::Dot)
    };
    let line = with(format_date(entry.modified, None, i18n::language()));
    let short = with(format_day_shared(entry.modified, now_ms(), i18n::language()).to_string());
    let (key, path) = if recycled {
        let origin = entry.origin.as_deref().map(into_text).unwrap_or_default();
        (english!("Deleted from"), origin)
    } else {
        (english!("Location"), parent_path(&into_text(entry.path.clone())))
    };
    let place = (!path.is_empty()).then(|| Place {
        label: i18n::translate(key),
        name: base_name(&path).to_string(),
        path,
        link: !recycled,
    });
    Brief { line, short, place }
}

/// A place on OpenStreetMap.
fn map_link([lat, lon]: [f64; 2]) -> String {
    format!("https://www.openstreetmap.org/?mlat={lat}&mlon={lon}#map=16/{lat}/{lon}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::explorer::fake::{file, folder};
    use glint_model::entries::attr;

    /// The exact count of bytes is said in the forms the interface's language has for a count, such as Arabic's for
    /// two.
    #[test]
    fn the_exact_bytes_take_the_forms_of_the_interfaces_language() {
        use glint_model::i18n::{Language, speaking};
        let _guard = crate::testing::lock();
        let (said, two) = speaking(Language::Ar, || (size_and_bytes(2), plural(2, "byte")));
        assert!(said.contains(&two), "{said}");
    }

    #[test]
    fn a_file_has_type_size_date_and_location() {
        let entry = file("C:\\Users\\a", "notes.txt", 1536, 0);
        let rows = rows(&entry, None, false);
        let labels: Vec<_> = rows.iter().map(|r| r.label.to_string()).collect();
        assert_eq!(labels, ["Type", "Size", "Modified", "Location"]);
        assert_eq!(rows[1].value, "1.5 KB (1,536 bytes)");
        assert_eq!(rows[3].value, "C:\\Users\\a");
        let links: Vec<_> = rows.iter().map(|row| row.link.clone()).collect();
        assert_eq!(links, [None, None, None, Some(Link::Folder)]);
    }

    #[test]
    fn what_a_file_takes_up_on_the_disk_follows_its_size_where_it_is_known() {
        let mut entry = file("C:\\x", "a.txt", 1536, 0);
        entry.on_disk = glint_model::entries::OnDisk::of(4096);
        let said = rows(&entry, None, false);
        assert_eq!((said[1].key, said[2].key), ("Size", "Size on disk"));
        assert_eq!(said[2].value, "4.0 KB (4,096 bytes)");
        entry.on_disk = glint_model::entries::OnDisk::of(0);
        assert_eq!(
            rows(&entry, None, false)[2].value,
            "0 B (0 bytes)",
            "a file in the cloud"
        );
        let mut sub = folder("C:\\x", "sub");
        sub.on_disk = glint_model::entries::OnDisk::of(0);
        assert!(rows(&sub, None, false).iter().all(|row| row.key != "Size on disk"));
    }

    #[test]
    fn what_isnt_known_is_said_or_left_out_and_never_an_empty_row() {
        let value = |entry: &FileEntry, key| {
            rows(entry, None, false)
                .into_iter()
                .find(|row| row.key == key)
                .map(|row| row.value)
        };
        let undated = file("C:\\x", "a.txt", 1, 0);
        assert_eq!(value(&undated, "Modified").as_deref(), Some("Unknown"));
        let dated = file("C:\\x", "a.txt", 1, 1_700_000_000_000);
        assert!(value(&dated, "Modified").is_some_and(|date| date.contains("2023")));
        // In the Gallery it may be the day it was taken.
        let listed = rows(&dated, None, true);
        assert!(listed.iter().any(|row| row.key == "Date" && row.value.contains("2023")));
        assert!(listed.iter().all(|row| row.key != "Modified"));
        // An item in the Recycle Bin whose own record couldn't be read.
        let mut binned = undated;
        binned.attrs |= attr::RECYCLED;
        assert_eq!(value(&binned, "Deleted").as_deref(), Some("Unknown"));
        assert_eq!(value(&binned, "Deleted from"), None);
        // A drive is in no folder.
        let drive = FileEntry {
            path: "C:\\".into(),
            ..folder("", "C:")
        };
        assert_eq!(value(&drive, "Location"), None);
        assert!(rows(&drive, None, false).iter().all(|row| !row.value.is_empty()));
    }

    #[test]
    fn a_folder_has_no_size_unless_it_is_in_the_recycle_bin() {
        let labels = |entry: &FileEntry| {
            rows(entry, None, false)
                .iter()
                .map(|r| r.label.to_string())
                .collect::<Vec<_>>()
        };
        assert_eq!(labels(&folder("C:\\x", "sub")), ["Type", "Modified", "Location"]);
        let mut binned = folder("C:\\x", "sub");
        binned.attrs |= attr::RECYCLED;
        binned.origin = Some("C:\\Users\\a".into());
        assert_eq!(labels(&binned), ["Type", "Size", "Deleted", "Deleted from"]);
        assert_eq!(rows(&binned, None, false)[3].value, "C:\\Users\\a");
        assert_eq!(rows(&binned, None, false)[3].link, None, "that folder may be gone");
    }

    #[test]
    fn the_line_says_type_size_and_date_briefly_and_names_the_folder() {
        let _guard = crate::testing::lock();
        let entry = file("C:\\Users\\a", "notes.txt", 1536, 1_700_000_000_000);
        let said = brief(&entry);
        let date = format_date(1_700_000_000_000, None, i18n::language());
        assert!(date.contains("2023"), "{date}");
        let facts = [type_label(&entry), "1.5 KB".to_string(), date];
        assert_eq!(said.line, i18n::join(&facts, i18n::Separator::Dot));
        assert!(!said.line.contains("bytes"), "the exact size is a row's: {}", said.line);
        let place = said.place.expect("it is in a folder");
        assert_eq!(
            (
                place.label.as_ref(),
                place.name.as_str(),
                place.path.as_str(),
                place.link
            ),
            ("Location", "a", "C:\\Users\\a", true)
        );
    }

    #[test]
    fn the_line_leaves_out_what_is_not_known_and_what_a_folder_has_not() {
        let _guard = crate::testing::lock();
        // A folder has no size, and one whose date isn't known none of that.
        let sub = folder("C:\\x", "sub");
        assert_eq!(brief(&sub).line, type_label(&sub));
        let undated = file("C:\\x", "a.txt", 1, 0);
        assert_eq!(
            brief(&undated).line,
            i18n::join(&[type_label(&undated), "1 B".to_string()], i18n::Separator::Dot)
        );
        // A drive is in no folder.
        let drive = FileEntry {
            path: "C:\\".into(),
            ..folder("", "C:")
        };
        assert_eq!(brief(&drive).place, None);
        // A file at a drive's top is in the drive.
        let top = brief(&file("C:\\", "a.txt", 1, 0)).place.expect("the drive");
        assert_eq!((top.name.as_str(), top.path.as_str()), ("C:", "C:\\"));
    }

    #[test]
    fn the_line_of_an_item_in_the_recycle_bin_says_where_it_was_and_does_not_lead_there() {
        let _guard = crate::testing::lock();
        let mut binned = folder("C:\\$Recycle.Bin\\S-1", "$RAB12");
        binned.attrs |= attr::RECYCLED;
        binned.size = 2048;
        binned.origin = Some("C:\\Users\\a\\Documents".into());
        let said = brief(&binned);
        assert!(
            said.line.contains("2.0 KB") || said.line.contains("2 KB"),
            "a folder there has a size: {}",
            said.line
        );
        let place = said.place.expect("where it was");
        assert_eq!(
            (place.label.as_ref(), place.name.as_str(), place.link),
            ("Deleted from", "Documents", false),
            "that folder may be gone"
        );
        // Its own record couldn't be read: nothing is known of where it was.
        binned.origin = None;
        assert_eq!(brief(&binned).place, None);
    }

    #[test]
    fn the_line_is_in_the_interfaces_language() {
        use glint_model::i18n::{Language, speaking, translate};
        let _guard = crate::testing::lock();
        let entry = file("C:\\Users\\a", "notes.txt", 1536, 0);
        for language in [
            Language::ZhHans,
            Language::De,
            Language::Ar,
            Language::Ru,
            Language::Es,
            Language::Pl,
            Language::PtBr,
            Language::He,
            Language::Vi,
            Language::Uk,
        ] {
            let said = speaking(language, || brief(&entry));
            let place = said.place.expect("it is in a folder");
            assert_eq!(place.label, translate(language, "Location"), "{language:?}");
            assert_eq!(place.name, "a", "a folder's name is its own in every language");
        }
    }

    #[test]
    fn what_a_photo_says_comes_first() {
        let media = Media {
            rows: vec![("Camera", "Canon EOS".into()), ("Taken", "Today".into())],
            place: Some([51.5, -0.12]),
            ..Media::default()
        };
        let rows = rows(&file("C:\\x", "a.jpg", 10, 0), Some(&media), false);
        assert_eq!(rows[0].label, "Camera");
        assert_eq!(rows[1].value, "Today");
        assert_eq!(rows[2].label, "Type");
        assert!(map_link([51.5, -0.12]).starts_with("https://www.openstreetmap.org/?mlat=51.5&mlon=-0.12#map=16/"));
    }

    #[test]
    fn details_are_read_of_files_that_are_here_and_open_to_this_account() {
        let photo = file("C:\\x", "a.jpg", 1, 0);
        assert!(has_details(&photo));
        assert!(!has_details(&file("C:\\x", "a.txt", 1, 0)));
        assert!(!has_details(&folder("C:\\x", "a.jpg")));
        let with = |attrs| FileEntry { attrs, ..photo.clone() };
        // The Recycle Bin keeps the file under another name, which its entry's path has.
        assert!(has_details(&with(attr::RECYCLED)));
        assert!(
            has_details(&with(attr::CLOUD | attr::PINNED)),
            "a cloud file that is here"
        );
        for attrs in [
            attr::OFFLINE,
            attr::RECALL_ON_OPEN,
            attr::RECALL_ON_DATA_ACCESS,
            attr::CLOSED,
            attr::IN_ARCHIVE,
            attr::IN_ARCHIVE | attr::ENCRYPTED,
            attr::IN_ARCHIVE | attr::UNREADABLE,
        ] {
            assert!(!has_details(&with(attrs)), "{attrs:#x}");
        }
    }

    #[test]
    fn the_labels_are_in_the_interfaces_language_and_the_keys_stay_english() {
        use glint_model::i18n::{Language, speaking, translate};
        let media = Media {
            rows: vec![
                ("Taken", "2024-05-01 10:00:00".into()),
                ("Camera", "Canon EOS".into()),
                (glint_core::media::PLACE, "51.50000, -0.12000".into()),
            ],
            place: Some([51.5, -0.12]),
            ..Media::default()
        };
        let photo = file("C:\\x", "a.jpg", 10, 0);
        let english = rows(&photo, Some(&media), false);
        assert!(english.iter().all(|row| row.label == row.key));
        for language in [
            Language::ZhHans,
            Language::De,
            Language::Ar,
            Language::Ru,
            Language::Es,
            Language::Pl,
            Language::PtBr,
            Language::He,
            Language::Vi,
            Language::Uk,
        ] {
            let rows = speaking(language, || rows(&photo, Some(&media), false));
            let keys: Vec<_> = rows.iter().map(|row| row.key).collect();
            assert_eq!(
                keys,
                ["Taken", "Camera", "Place", "Type", "Size", "Modified", "Location"]
            );
            for row in &rows {
                let label = translate(language, row.key);
                assert_ne!(label, row.key, "{language:?} has no translation of {:?}", row.key);
                assert_eq!(row.label, label);
            }
            let link = rows
                .iter()
                .find(|row| row.key == "Place")
                .and_then(|row| row.link.clone());
            assert_eq!(link, Some(Link::Map(map_link([51.5, -0.12]))), "{language:?}");
        }
    }

    #[test]
    fn every_label_glint_core_gives_a_photo_video_or_song_is_translated() {
        use glint_model::i18n::{Language, translate};
        // As crates/glint-core/src/media.rs writes them.
        let labels = [
            "Taken",
            "Camera",
            "Lens",
            "Exposure",
            "Recorded",
            "Length",
            "Dimensions",
            glint_core::media::PLACE,
            "Title",
            "Artist",
            "Album",
            "Track",
            "Genre",
            "Quality",
        ];
        for language in [
            Language::ZhHans,
            Language::De,
            Language::Ar,
            Language::Ru,
            Language::Es,
            Language::Pl,
            Language::PtBr,
            Language::He,
            Language::Vi,
            Language::Uk,
        ] {
            for label in labels {
                // German writes these two as English does, and Polish and Vietnamese write "Album" the same way.
                let same = (language == Language::De && matches!(label, "Album" | "Genre"))
                    || (matches!(language, Language::Pl | Language::Vi) && label == "Album");
                assert!(
                    same || translate(language, label) != label,
                    "{language:?} has no translation of {label:?}"
                );
            }
        }
    }
}
