//! Property tests that a [`Location`] keeps what it was read from, comes back from JSON and from a map key, and
//! answers as the functions of [`crate::paths`] answer for its text.
#![expect(clippy::disallowed_methods, reason = "tests check their own paths as text")]

use super::{Crumb, Location};
use crate::{path_json, paths};
use proptest::prelude::*;
use std::ffi::{OsStr, OsString};
use std::os::windows::ffi::{OsStrExt as _, OsStringExt as _};
use std::path::Path;

/// Pieces of places: separators, the starts of drive, share, long, device, WSL and shadow copy paths, the places' names
/// in several cases, archive extensions and names like them, a map key's prefix, and letters whose lower case has
/// another length, that have no case, or whose lower case depends on the letters around them.
const PIECES: &[&str] = &[
    r"\",
    "/",
    ":",
    ".",
    " ",
    "$",
    r"C:\",
    "c:",
    "D:/",
    "Z:",
    r"\\",
    r"\\nas\",
    r"\\192.168.1.6\share\",
    r"\\?\",
    r"\\?\C:\",
    r"\\?\UNC\nas\share\",
    r"\\.\",
    r"\\wsl.localhost\Ubuntu\",
    r"\\WSL$\Debian\",
    r"\\?\GLOBALROOT\Device\HarddiskVolumeShadowCopy1\",
    r"\\?\globalroot\device\harddiskvolumeshadowcopy12",
    "shell:",
    "shell:RecycleBinFolder",
    "SHELL:RECENT",
    "shell:Gallery",
    r"shell:Devices\Pixel 8\",
    "SHELL:devices/",
    ".zip",
    ".7z",
    ".tar.gz",
    ".docx",
    ".ZIP",
    ".zipper",
    ".exe",
    "photos.zip",
    "old.7z",
    r"backup.tar.gz\",
    "wide:",
    "WIDE:0041",
    "é",
    "公司",
    "İ",
    "ẞ",
    "Σ",
    "\u{212A}",
    "😀",
    "\u{FFFD}",
    "\u{E000}",
    "\n",
];

/// Letters for names, none of them ASCII.
const LETTERS: &[&str] = &["é", "公司", "İ", "ẞ", "Σ", "\u{212A}", "😀", "\u{FFFD}", "\u{E000}"];

/// Unpaired surrogates, among them a high and a low one that make 😀 when they meet.
const SURROGATES: &[u16] = &[0xD800, 0xD83D, 0xDBFF, 0xDC00, 0xDE00, 0xDFFF];

/// Where [`as_text`] reads an unpaired surrogate: plane 15's private-use characters, which no generated text holds,
/// from U+FD800 for the first surrogate.
const SURROGATE_AS_TEXT: u32 = 0xF_0000;

/// Places as saved state holds them and as they are typed, with the edge cases of each kind.
const HAND_PICKED: &[&str] = &[
    "",
    "shell:RecycleBinFolder",
    "SHELL:RECYCLEBINFOLDER",
    "shell:Recent",
    "shell:recent",
    "shell:Gallery",
    "shell:GALLERY",
    "shell:",
    r"shell:Recent\",
    "shell:RecycleBin",
    "shell:Devices",
    r"shell:Devices\",
    r"shell:Devices\\DCIM",
    r"shell:Devices\Pixel 8",
    r"shell:Devices\Pixel 8\",
    "SHELL:devices/Pixel 8/DCIM",
    r"shell:Devices\Pixel 8\Internal shared storage\photos.zip\2024",
    "C:",
    r"C:\",
    "C:/",
    "c:",
    r"C:\Users\me",
    r"C:\Users\me\",
    "C:/Users/me",
    r"C:\\Users",
    r"Z:\a\b\c",
    r"\\nas",
    r"\\nas\",
    r"\\nas\photos",
    r"\\nas\photos\",
    r"\\nas\photos\2024",
    r"\\192.168.1.6\share\docs",
    "\\\\nas\nx\\share",
    r"\\?\C:\long\path",
    r"\\?\UNC\nas\share\docs",
    r"\\?\",
    r"\\.\PhysicalDrive0",
    r"\\?\Volume{0b1c}\",
    r"\\wsl.localhost\Ubuntu\home\me",
    r"\\wsl$\Debian",
    r"\\WSL.LOCALHOST\Ubuntu",
    r"\\?\GLOBALROOT\Device\HarddiskVolumeShadowCopy7",
    r"\\?\GLOBALROOT\Device\HarddiskVolumeShadowCopy7\",
    r"\\?\GLOBALROOT\Device\HarddiskVolumeShadowCopy7\Users\me",
    r"\\?\globalroot\device\harddiskvolumeshadowcopy12\x",
    r"\\?\GLOBALROOT\Device\HarddiskVolumeShadowCopy",
    r"C:\a\photos.zip",
    r"C:\a\photos.zip\",
    r"C:\a\photos.zip\2024",
    r"C:\a\photos.zip\2024\old.7z\summer",
    r"C:\a\B.ZIP/x",
    r"\\nas\share\backup.tar.gz\etc",
    r"\\?\C:\a.7z\b",
    r"C:\a\report.docx\word",
    r"C:\tools\setup.exe",
    r"D:\backups.zip\2024",
    r"C:\a\b.zipper",
    r"C:\a\.zip.txt",
    r"C:\a\zip",
    r"C:\a\.zip",
    "/",
    "/home/me",
    "relative",
    "wide:0041",
    "wide:x",
    r"C:\Dö\公司\😀",
    "C:\\a\u{FFFD}b",
    "C:\\\u{E000}",
];

/// Text made of [`PIECES`] and short runs of ASCII letters and digits.
fn any_text() -> impl Strategy<Value = String> {
    let piece = prop_oneof![
        2 => "[a-zA-Z0-9]{1,3}",
        5 => prop::sample::select(PIECES).prop_map(str::to_string),
    ];
    prop::collection::vec(piece, 0..10).prop_map(|pieces| pieces.concat())
}

/// A name for [`Location::join`]: any text without a separator, and not empty.
fn any_name() -> impl Strategy<Value = String> {
    any_text()
        .prop_map(|text| text.replace(['\\', '/'], ""))
        .prop_filter("a name isn't empty", |name| !name.is_empty())
}

/// A path that may hold unpaired surrogates: runs of [`any_text`] with surrogates between them.
fn any_wide_path() -> impl Strategy<Value = OsString> {
    let piece = prop_oneof![
        3 => any_text().prop_map(|text| text.encode_utf16().collect::<Vec<u16>>()),
        1 => prop::sample::select(SURROGATES).prop_map(|unit| vec![unit]),
    ];
    prop::collection::vec(piece, 0..5).prop_map(|pieces| OsString::from_wide(&pieces.concat()))
}

/// A name with unpaired surrogates among its letters, not empty, and with no separator and no dot, so that it never
/// names an archive.
fn any_wide_name() -> impl Strategy<Value = OsString> {
    let piece = prop_oneof![
        3 => "[a-zA-Z0-9 ]{1,3}".prop_map(|text| text.encode_utf16().collect::<Vec<u16>>()),
        1 => prop::sample::select(LETTERS).prop_map(|text| text.encode_utf16().collect()),
        2 => prop::sample::select(SURROGATES).prop_map(|unit| vec![unit]),
    ];
    prop::collection::vec(piece, 1..6).prop_map(|pieces| OsString::from_wide(&pieces.concat()))
}

/// `path` as text, with each unpaired surrogate read as a character of its own.
fn as_text(path: &OsStr) -> String {
    char::decode_utf16(path.encode_wide())
        .map(|unit| {
            unit.unwrap_or_else(|lone| {
                char::from_u32(SURROGATE_AS_TEXT + u32::from(lone.unpaired_surrogate()))
                    .expect("plane 15 holds no surrogates")
            })
        })
        .collect()
}

/// The path that [`as_text`] reads as `text`.
fn from_text(text: &str) -> OsString {
    let mut units = Vec::new();
    for c in text.chars() {
        let surrogate = u32::from(c)
            .checked_sub(SURROGATE_AS_TEXT)
            .and_then(|unit| u16::try_from(unit).ok())
            .filter(|unit| (0xD800..=0xDFFF).contains(unit));
        match surrogate {
            Some(unit) => units.push(unit),
            None => units.extend_from_slice(c.encode_utf16(&mut [0; 2])),
        }
    }
    OsString::from_wide(&units)
}

/// A shadow copy's top named after its path, so that the names in a trail show which path they were given.
fn shadow_name(path: &str) -> String {
    format!("copy at {}", paths::shadow_root_of(path))
}

/// Checks that the location `text` names gives that text back, with a place spelled as Glint writes it and an archive's
/// top without the separators that closed it.
///
/// # Errors
///
/// The first check that fails.
fn keeps_its_text(text: &str) -> Result<(), TestCaseError> {
    let location = Location::parse(text);
    let own = location.text().into_owned();
    match &location {
        Location::Place(place) => prop_assert!(text.eq_ignore_ascii_case(place.text()), "{text:?} read as {place:?}"),
        Location::Archive { inside, .. } if inside.is_empty() => {
            prop_assert_eq!(own.as_str(), text.trim_end_matches(['\\', '/']));
        }
        _ => prop_assert_eq!(&own, text),
    }
    prop_assert_eq!(location.os_text(), OsStr::new(&own));
    prop_assert_eq!(&Location::parse(&own), &location);
    round_trips(&location)
}

/// Checks that the location `path` names keeps every unit of it, except that an unpaired surrogate inside an archive
/// becomes U+FFFD and an archive's top loses the separators that closed it, and that it reads as the text of the path
/// reads.
///
/// # Errors
///
/// The first check that fails.
fn keeps_its_units(path: &OsStr) -> Result<(), TestCaseError> {
    let location = Location::from_path(path);
    let shown = path.to_string_lossy();
    match &location {
        Location::Disk(kept) | Location::Device(kept) => prop_assert_eq!(kept.as_os_str(), path),
        Location::Archive { file, inside } => {
            let units: Vec<u16> = path.encode_wide().collect();
            let file: Vec<u16> = file.as_os_str().encode_wide().collect();
            let rest = units.strip_prefix(file.as_slice()).map(String::from_utf16_lossy);
            prop_assert!(rest.is_some(), "the archive's units start the path");
            let rest = rest.unwrap_or_default();
            let rest = if rest.trim_start_matches(['\\', '/']).is_empty() {
                ""
            } else {
                rest.as_str()
            };
            prop_assert_eq!(rest, inside.as_str());
        }
        Location::Place(place) => prop_assert!(shown.eq_ignore_ascii_case(place.text())),
    }
    let read = Location::parse(&shown);
    prop_assert_eq!(std::mem::discriminant(&location), std::mem::discriminant(&read));
    prop_assert_eq!(location.text(), read.text());
    round_trips(&location)
}

/// Checks that `location` comes back from JSON and from a map key, both of which hold its text when it is valid
/// Unicode.
///
/// # Errors
///
/// The first check that fails.
fn round_trips(location: &Location) -> Result<(), TestCaseError> {
    let path = location.os_text();
    let value = serde_json::to_value(location).expect("a location is JSON");
    let key = location.map_key();
    if let Some(text) = path.to_str() {
        prop_assert_eq!(&value, &serde_json::Value::from(text));
        prop_assert_eq!(key == text, !text.starts_with("wide:"), "{:?} for {:?}", key, text);
    } else {
        let units: Vec<u16> = path.encode_wide().collect();
        prop_assert_eq!(&value, &serde_json::json!({ "wide": units }));
    }
    let read: Location = serde_json::from_value(value).expect("the JSON of a location");
    prop_assert_eq!(&read, location);
    prop_assert_eq!(&Location::from_map_key(&key), location);
    Ok(())
}

/// Checks that the location `path` names answers as `paths` answers for its text, where an unpaired surrogate is read
/// as a character of its own.
///
/// # Errors
///
/// The first check that fails.
fn agrees(path: &OsStr, other: &OsStr, name: &OsStr) -> Result<(), TestCaseError> {
    let location = Location::from_path(path);
    let text = as_text(&location.os_text());
    let read = |text: &str| Location::from_path(from_text(text));
    prop_assert_eq!(location.is_this_pc(), text == paths::THIS_PC);
    prop_assert_eq!(location.is_recycle_bin(), paths::is_recycle_bin(&text));
    prop_assert_eq!(location.is_recent(), paths::is_recent(&text));
    prop_assert_eq!(location.is_gallery(), paths::is_gallery(&text));
    prop_assert_eq!(location.is_folder_path(), paths::is_folder_path(&text));
    prop_assert_eq!(location.in_archive_path(), paths::in_archive_path(&text));
    prop_assert_eq!(location.is_on_device(), paths::is_device_path(&text));
    prop_assert_eq!(location.is_root(), paths::is_root(&text));
    prop_assert_eq!(location.parent(), read(&paths::parent_path(&text)));
    prop_assert_eq!(location.join(name), read(&paths::join_path(&text, &as_text(name))));
    let base_name = from_text(paths::base_name(&text)).to_string_lossy().into_owned();
    prop_assert_eq!(location.base_name(), base_name);
    let trail: Vec<Crumb> = paths::crumbs_with(&text, shadow_name)
        .into_iter()
        .map(|crumb| Crumb {
            name: from_text(&crumb.name).to_string_lossy().into_owned(),
            location: read(&crumb.path),
        })
        .collect();
    prop_assert_eq!(location.crumbs_with(shadow_name), trail);
    let fold_key = path_json::to_key(&from_text(&paths::path_key(&text))).into_owned();
    prop_assert_eq!(location.fold_key(), fold_key);
    let lower_key = path_json::to_key(&from_text(&text.to_lowercase())).into_owned();
    prop_assert_eq!(location.lower_key(), lower_key);
    let other_location = Location::from_path(other);
    let other_text = as_text(&other_location.os_text());
    prop_assert_eq!(location.same(&other_location), paths::same_path(&text, &other_text));
    let droppable = !paths::droppable(&[as_text(other)], &text).is_empty();
    prop_assert_eq!(location.droppable(Path::new(other)), droppable);
    Ok(())
}

#[test]
fn hand_picked_places_keep_their_text_and_answer_as_paths() {
    for (text, name) in HAND_PICKED.iter().zip(["x", "photos.zip", "公司"].iter().cycle()) {
        keeps_its_text(text).unwrap_or_else(|error| panic!("{text:?}: {error}"));
        for other in HAND_PICKED {
            agrees(OsStr::new(text), OsStr::new(other), OsStr::new(name))
                .unwrap_or_else(|error| panic!("{text:?} with {other:?}: {error}"));
        }
    }
}

proptest! {
    #[test]
    fn a_location_keeps_its_text_and_answers_as_paths(text in any_text(), other in any_text(), name in any_name()) {
        keeps_its_text(&text)?;
        agrees(OsStr::new(&text), OsStr::new(&other), OsStr::new(&name))?;
    }

    #[test]
    fn a_path_that_is_not_valid_unicode_keeps_its_units_and_answers_as_paths(
        path in any_wide_path(),
        other in any_wide_path(),
        name in any_wide_name(),
    ) {
        keeps_its_units(&path)?;
        agrees(&path, &other, &name)?;
    }

    #[test]
    fn a_folder_and_a_name_keep_their_units(
        folders in prop::collection::vec(any_wide_name(), 0..4),
        last in any_wide_name(),
    ) {
        let root = Location::parse(r"C:\");
        let mut units: Vec<u16> = r"C:\".encode_utf16().collect();
        let mut trail = vec![Crumb { name: r"C:\".to_string(), location: root.clone() }];
        let mut folder = root;
        for (at, name) in folders.iter().chain([&last]).enumerate() {
            if at > 0 {
                units.push(u16::from(b'\\'));
            }
            units.extend(name.encode_wide());
            let path = OsString::from_wide(&units);
            let location = Location::from_path(&path);
            prop_assert_eq!(location.os_text(), path.as_os_str());
            prop_assert_eq!(location.parent(), folder.clone());
            prop_assert_eq!(folder.join(name), location.clone());
            prop_assert_eq!(location.base_name(), name.to_string_lossy());
            trail.push(Crumb { name: name.to_string_lossy().into_owned(), location: location.clone() });
            folder = location;
        }
        prop_assert_eq!(folder.crumbs(), trail);
    }

    #[test]
    fn the_folders_above_any_place_end_at_this_pc(path in any_wide_path()) {
        // Every folder above is a shorter path, so there are no more of them than the path has units.
        let most = path.encode_wide().count() + 1;
        let top = (0..most).fold(Location::from_path(&path), |at, _| at.parent());
        prop_assert!(top.is_this_pc(), "{:?} is above {:?}", top, path);
    }

    #[test]
    fn paths_that_differ_in_a_surrogate_have_different_keys(
        before in any_text(),
        surrogate in prop::sample::select(SURROGATES),
        after in any_text(),
    ) {
        // Between two runs of text a surrogate is unpaired, and flipping its last bit keeps it unpaired.
        let path_with = |surrogate: u16| {
            let units: Vec<u16> = before.encode_utf16().chain([surrogate]).chain(after.encode_utf16()).collect();
            OsString::from_wide(&units)
        };
        let path = path_with(surrogate);
        let location = Location::from_path(&path);
        let other = Location::from_path(path_with(surrogate ^ 1));
        // A name inside an archive is text, so there both surrogates are U+FFFD.
        if location.os_text() == path.as_os_str() {
            prop_assert_ne!(location.fold_key(), other.fold_key());
            prop_assert_ne!(location.lower_key(), other.lower_key());
            prop_assert!(!location.same(&other));
            prop_assert_ne!(location, other);
        }
    }
}
