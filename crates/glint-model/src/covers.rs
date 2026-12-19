//! What stands for a folder on its picture: the first few files in it that have a picture of their own.
//!
//! [`covers`] chooses them from a listing, or from the start of one ([`LOOKED_AT`]). It reads nothing.

use crate::entries::{FileEntry, is_hidden, is_online_only};
use crate::file_types::{TYPE_GROUPS, type_group};
use crate::natural::natural_key;

/// How many items of a folder are looked at, so that a folder of a hundred thousand photos costs what a small one
/// does. NTFS lists a folder by name, so there these are its first ones anyway.
pub const LOOKED_AT: usize = 1000;

/// How many files are given: two are shown, and the others stand in for one whose picture can't be made.
const GIVEN: usize = 5;

/// What a file that is a folder's cover is called, whatever picture it is.
const COVER_NAMES: [&str; 4] = ["cover", "folder", "front", "poster"];

/// Pictures that are drawings or icons rather than photos: cut to a print they say nothing.
const DRAWINGS: [&str; 9] = ["svg", "svgz", "ico", "cur", "ani", "icns", "emf", "wmf", "cast"];

/// The files that stand for a folder.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Covers {
    /// The files, the best first. More than are shown: a later one takes the place of one that has no picture.
    pub files: Vec<FileEntry>,
    /// What they all are.
    pub sort: CoverSort,
}

impl Covers {
    /// How many of them are shown at once.
    #[must_use]
    pub fn shown(&self) -> usize {
        match self.sort {
            CoverSort::Picture | CoverSort::Page => 2,
            // The songs of an album all show the same cover.
            CoverSort::Song => 1,
        }
    }
}

/// What shows a folder, best first. A folder shows files of one sort only.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum CoverSort {
    /// Photos, pictures and videos.
    #[default]
    Picture,
    /// Documents, which show their first page.
    Page,
    /// Songs, which show their album's cover.
    Song,
}

/// What sort of cover `entry` is; `None` for what is none.
fn sort_of(entry: &FileEntry) -> Option<CoverSort> {
    if entry.dir || is_hidden(entry) || entry.size == 0 {
        return None;
    }
    let group = type_group(entry);
    if *group == TYPE_GROUPS.images || *group == TYPE_GROUPS.video {
        return (!DRAWINGS.contains(&entry.ext())).then_some(CoverSort::Picture);
    }
    if entry.ext() == "pdf" {
        return Some(CoverSort::Page);
    }
    (*group == TYPE_GROUPS.audio).then_some(CoverSort::Song)
}

/// Whether `entry` is named as a folder's cover is: `cover.jpg`, `folder.jpg`, `poster.png`.
fn is_named_cover(entry: &FileEntry) -> bool {
    let stem = entry
        .lower
        .rsplit_once('.')
        .map_or(entry.lower.as_str(), |(stem, _)| stem);
    COVER_NAMES.contains(&stem)
}

/// The files that stand for a folder that holds `entries`: its pictures and videos, or without any its PDFs, or
/// without those its songs. A picture named as a cover goes first, then they are by name; those that are online only
/// come last, since they may have no picture here.
#[must_use]
pub fn covers(entries: impl IntoIterator<Item = FileEntry>) -> Covers {
    let mut best = None;
    let mut files: Vec<FileEntry> = Vec::new();
    for entry in entries {
        let Some(sort) = sort_of(&entry) else { continue };
        match best {
            Some(best) if sort > best => continue,
            Some(best) if sort == best => {}
            _ => {
                best = Some(sort);
                files.clear();
            }
        }
        files.push(entry);
    }
    files.sort_by_cached_key(|file| (is_online_only(file), !is_named_cover(file), natural_key(&file.lower)));
    files.truncate(GIVEN);
    Covers {
        files,
        sort: best.unwrap_or_default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entries::{RawEntry, attr, with_details};

    fn file(name: &str, attrs: u32) -> FileEntry {
        with_details(
            RawEntry {
                name: name.into(),
                size: 10,
                attrs,
                ..RawEntry::default()
            },
            r"C:\x",
        )
    }

    fn names(covers: &Covers) -> Vec<&str> {
        covers.files.iter().map(|file| file.name.as_str()).collect()
    }

    fn of(names: &[&str]) -> Covers {
        covers(names.iter().map(|name| file(name, 0)))
    }

    #[test]
    fn a_folder_is_stood_for_by_its_first_pictures_in_the_order_the_list_has() {
        let found = of(&["IMG_10.jpg", "notes.txt", "IMG_2.jpg", "clip.mp4", "IMG_1.PNG"]);
        assert_eq!(names(&found), ["clip.mp4", "IMG_1.PNG", "IMG_2.jpg", "IMG_10.jpg"]);
        assert_eq!(found.shown(), 2);
    }

    #[test]
    fn a_picture_named_as_a_cover_goes_first() {
        assert_eq!(
            names(&of(&["back.jpg", "Folder.jpg", "a.png"])),
            ["Folder.jpg", "a.png", "back.jpg"]
        );
        assert_eq!(
            names(&of(&["Dune.mkv", "fanart.jpg", "poster.jpg"])),
            ["poster.jpg", "Dune.mkv", "fanart.jpg"]
        );
        // Only the whole name.
        assert_eq!(names(&of(&["covers.jpg", "a.jpg"])), ["a.jpg", "covers.jpg"]);
    }

    #[test]
    fn pictures_go_before_documents_and_documents_before_songs() {
        assert_eq!(names(&of(&["a.pdf", "b.mp3", "z.jpg"])), ["z.jpg"]);
        let pages = of(&["a.mp3", "b.pdf", "c.pdf"]);
        assert_eq!((names(&pages), pages.sort), (vec!["b.pdf", "c.pdf"], CoverSort::Page));
        let songs = of(&["02.mp3", "01.mp3", "cue.txt"]);
        assert_eq!(names(&songs), ["01.mp3", "02.mp3"]);
        assert_eq!(songs.shown(), 1, "an album's songs all show one cover");
    }

    #[test]
    fn what_says_nothing_as_a_print_is_left_out() {
        assert_eq!(of(&["logo.svg", "app.ico", "notes.txt", "a.zip"]).files, []);
        let hidden = covers([file("AlbumArtSmall.jpg", attr::HIDDEN | attr::SYSTEM)]);
        assert_eq!(hidden.files, []);
        let folder = FileEntry {
            dir: true,
            ..file("holiday.jpg", attr::DIRECTORY)
        };
        assert_eq!(covers([folder]).files, []);
        let empty = FileEntry {
            size: 0,
            ..file("a.jpg", 0)
        };
        assert_eq!(covers([empty]).files, [], "an empty file has no picture");
        assert_eq!(covers([]).files, []);
    }

    #[test]
    fn a_picture_that_is_only_online_comes_after_those_on_this_pc() {
        let found = covers([
            file("a.jpg", attr::RECALL_ON_DATA_ACCESS),
            file("b.jpg", 0),
            file("c.jpg", 0),
        ]);
        assert_eq!(names(&found), ["b.jpg", "c.jpg", "a.jpg"]);
    }

    #[test]
    fn a_few_are_given_and_no_more() {
        let many: Vec<String> = (0..500).map(|n| format!("{n}.jpg")).collect();
        let found = covers(many.iter().rev().map(|name| file(name, 0)));
        assert_eq!(names(&found), ["0.jpg", "1.jpg", "2.jpg", "3.jpg", "4.jpg"]);
    }
}
