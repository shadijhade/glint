use super::*;
use serde_json::json;
use std::collections::HashSet;

const SHADOW_TOP: &str = r"\\?\GLOBALROOT\Device\HarddiskVolumeShadowCopy7\";

/// `text` with each `|` replaced by the next of `lone`, unpaired surrogates (`|` can't be in a Windows name).
fn with_lone(text: &str, lone: &[u16]) -> OsString {
    let mut lone = lone.iter();
    let units: Vec<u16> = text
        .encode_utf16()
        .map(|unit| match unit {
            0x7C => *lone.next().expect("a surrogate for each |"),
            unit => unit,
        })
        .collect();
    OsString::from_wide(&units)
}

fn names(trail: &[Crumb]) -> Vec<&str> {
    trail.iter().map(|crumb| crumb.name.as_str()).collect()
}

fn locations(trail: &[Crumb]) -> Vec<&Location> {
    trail.iter().map(|crumb| &crumb.location).collect()
}

#[test]
fn the_empty_text_is_this_pc_and_places_go_by_name_in_any_case() {
    assert_eq!(Location::parse(paths::THIS_PC), Location::Place(Place::ThisPc));
    assert_eq!(Location::default(), Location::Place(Place::ThisPc));
    for (text, place) in [
        (paths::RECYCLE_BIN, Place::RecycleBin),
        ("SHELL:recyclebinfolder", Place::RecycleBin),
        (paths::RECENT, Place::Recent),
        ("shell:RECENT", Place::Recent),
        (paths::GALLERY, Place::Gallery),
        ("Shell:gallery", Place::Gallery),
    ] {
        let location = Location::parse(text);
        assert_eq!(location, Location::Place(place), "{text}");
        assert_eq!(location.text(), place.text(), "{text} comes back as Glint spells it");
    }
    for near in [
        "plugin:git",
        "shell:",
        r"shell:Recent\",
        " shell:Recent",
        "shell:RecycleBin",
        r"C:\$Recycle.Bin",
    ] {
        assert!(matches!(Location::parse(near), Location::Disk(_)), "{near}");
    }
}

#[test]
fn a_phone_is_a_root_of_its_own_below_this_pc() {
    for (written, tidy) in [
        ("SHELL:devices/Pixel 8/", Some(r"shell:Devices\Pixel 8")),
        (
            r"shell:Devices\Pixel 8\\DCIM/a.zip",
            Some(r"shell:Devices\Pixel 8\DCIM\a.zip"),
        ),
        (r"shell:Devices\", None),
        (r"C:\DCIM", None),
    ] {
        assert_eq!(paths::device_path(written).as_deref(), tidy, "{written}");
    }
    let folder = Location::parse(r"shell:Devices\Pixel 8\Internal shared storage\backup.zip\DCIM");
    assert!(matches!(&folder, Location::Device(_)) && folder.is_on_device());
    assert!(folder.is_folder_path() && !folder.in_archive_path() && !folder.is_root() && folder.keeper().is_none());
    let trail = folder.crumbs();
    assert_eq!(
        names(&trail),
        ["Pixel 8", "Internal shared storage", "backup.zip", "DCIM"]
    );
    assert!(trail.iter().all(|crumb| crumb.location.is_on_device()));
    assert_eq!(trail[1].location, folder.parent().parent());
    let phone = &trail[0].location;
    assert_eq!(phone.text(), r"shell:Devices\Pixel 8");
    assert!(phone.is_root() && phone.parent().is_this_pc());
    assert_eq!(phone.join("DCIM").text(), r"shell:Devices\Pixel 8\DCIM");
    assert_eq!(json!(phone), json!(r"shell:Devices\Pixel 8"));
    for near in [
        "shell:Devices",
        r"shell:Devices\",
        r"C:\shell:Devices\Pixel 8",
        r"shell:Devices2\Pixel 8",
    ] {
        assert!(!Location::parse(near).is_on_device(), "{near}");
    }
}

#[test]
fn a_page_of_a_plugin_is_a_place_below_this_pc() {
    let projects = OfPlugin::new("projects", "My \u{e4} Projects/All.zip").expect("neither is empty");
    let there = Location::parse("PLUGIN:projects/My \u{e4} Projects/All.zip");
    assert_eq!(there, Location::Place(Place::Plugin(projects)));
    assert_eq!(there.plugin_place(), Some(projects));
    assert_eq!(there.text(), "plugin:projects/My \u{e4} Projects/All.zip");
    assert!(there.is_page() && there.is_root() && !there.is_folder_path() && !there.is_this_pc());
    assert_eq!(there.parent(), Location::default());
    assert_eq!(names(&there.crumbs()), ["My \u{e4} Projects/All.zip"]);
    assert_eq!(locations(&there.crumbs()), [&there]);
    // As it is saved with the tabs.
    let saved = serde_json::to_value(&there).expect("a location is text");
    assert_eq!(serde_json::from_value::<Location>(saved).expect("it was one"), there);
}

#[test]
fn a_disk_path_is_taken_as_it_is_written() {
    for text in [
        r"C:\Users\me",
        "C:",
        "c:/a//b/",
        r"\\nas\photos\2024",
        r"\\nas",
        r"\\?\C:\long\path",
        r"\\?\UNC\nas\share\docs",
        r"\\wsl.localhost\Ubuntu\home",
        r"\\wsl$\Debian",
        SHADOW_TOP,
        r"C:\a\b.zipper",
        r"C:\a\.zip.txt",
        "relative",
        "/home/me",
    ] {
        let location = Location::parse(text);
        assert_eq!(location, Location::Disk(PathBuf::from(text)), "{text}");
        assert_eq!(location.text(), text);
    }
}

#[test]
fn an_archive_path_is_cut_after_its_first_archive_name() {
    let nested = r"C:\Dö\photos.zip\2024\old.7z\summer";
    let location = Location::parse(nested);
    assert_eq!(
        location,
        Location::Archive {
            file: PathBuf::from(r"C:\Dö\photos.zip"),
            inside: r"\2024\old.7z\summer".to_string(),
        }
    );
    assert_eq!(location.text(), nested);
    assert_eq!(
        Location::parse(r"C:\a\b.7z"),
        Location::Archive {
            file: PathBuf::from(r"C:\a\b.7z"),
            inside: String::new(),
        }
    );
    assert_eq!(
        Location::parse("C:/a/B.ZIP/x"),
        Location::Archive {
            file: PathBuf::from("C:/a/B.ZIP"),
            inside: "/x".to_string(),
        }
    );
    assert_eq!(
        Location::parse(r"\\nas\share\backup.tar.gz\etc"),
        Location::Archive {
            file: PathBuf::from(r"\\nas\share\backup.tar.gz"),
            inside: r"\etc".to_string(),
        }
    );
    // A real folder named like an archive reads as one, as `archive_in_path` reads it.
    assert!(Location::parse(r"D:\backups.zip\2024").in_archive_path());
}

#[test]
fn an_archive_top_is_one_location_however_it_was_closed() {
    let top = Location::parse(r"C:\a\photos.zip");
    for closed in [r"C:\a\photos.zip\", r"C:\a\photos.zip\\", "C:\\a\\photos.zip/"] {
        let location = Location::parse(closed);
        assert_eq!(location, top, "{closed}");
        assert_eq!(location.text(), r"C:\a\photos.zip", "{closed}");
        assert_eq!(location.lower_key(), r"c:\a\photos.zip", "{closed}");
    }
    let lone = Location::from_path(with_lone(r"C:\|.zip\", &[0xDC00]));
    assert_eq!(lone, Location::from_path(with_lone(r"C:\|.zip", &[0xDC00])));
    // Saved state holds the top as it reads back, without a closing separator.
    assert_eq!(
        serde_json::to_value(Location::parse(r"C:\a\photos.zip\")).unwrap(),
        json!(r"C:\a\photos.zip")
    );
    // A folder inside keeps what it was written with, as a folder on a disk does.
    let inside = Location::parse(r"C:\a\photos.zip\2024\");
    assert_eq!(inside.text(), r"C:\a\photos.zip\2024\");
    assert!(inside.same(&Location::parse(r"C:\a\photos.zip\2024")));
}

#[test]
fn equal_locations_hold_the_same_units_and_same_ones_name_the_same_folder() {
    let folder = Location::parse(r"C:\Users");
    for other in [r"C:\Users\", "C:/Users", r"c:\users"] {
        assert_ne!(Location::parse(other), folder, "{other}");
    }
    assert!(Location::parse(r"C:\Users\").same(&folder) && Location::parse(r"c:\USERS").same(&folder));
    assert!(!Location::parse("C:/Users").same(&folder), "as `same_path` compares");
    let set: HashSet<Location> = [r"C:\Users", r"C:\Users", r"C:\Users\"].map(Location::parse).into();
    assert_eq!(set.len(), 2);
}

#[test]
fn a_location_is_in_a_folder_by_whole_names_and_in_any_case() {
    let inside = Location::parse(r"C:\Acme\Pack.zip\docs");
    for folder in [r"C:\Acme\Pack.zip\docs", r"c:\acme\pack.ZIP\", r"C:\Acme", r"C:\"] {
        assert!(inside.is_in(folder), "{folder}");
    }
    for folder in [r"C:\Acme\Pack.zip\docs\a", r"C:\Acm", r"C:\Acme\Pack", r"D:\", ""] {
        assert!(!inside.is_in(folder), "{folder}");
    }
    assert!(!Location::parse(r"\\nas\share").is_in("") && !Location::Place(Place::ThisPc).is_in(""));
}

#[test]
fn a_path_that_is_not_valid_unicode_keeps_every_unit() {
    let path = with_lone(r"C:\a|b\c", &[0xD800]);
    let location = Location::from_path(path.clone());
    assert_eq!(location, Location::Disk(path.clone().into()));
    assert_eq!(location.os_text(), path.as_os_str());
    assert_eq!(location.to_path_buf(), Path::new(&path));
    assert_eq!(location.text(), "C:\\a\u{FFFD}b\\c");
    let folder = Location::from_path(with_lone(r"C:\a|b", &[0xD800]));
    assert_eq!(location.parent(), folder);
    assert_eq!(folder.parent(), Location::parse(r"C:\"));
    assert_eq!(folder.base_name(), "a\u{FFFD}b");
    assert_eq!(
        location.join(with_lone("d|", &[0xDC00])),
        Location::from_path(with_lone(r"C:\a|b\c\d|", &[0xD800, 0xDC00]))
    );
    let trail = location.crumbs();
    assert_eq!(names(&trail), [r"C:\", "a\u{FFFD}b", "c"]);
    assert_eq!(locations(&trail), [&Location::parse(r"C:\"), &folder, &location]);
}

#[test]
fn keys_tell_apart_paths_that_differ_in_a_surrogate_but_not_in_case() {
    let high = Location::from_path(with_lone(r"C:\A|", &[0xD800]));
    let other = Location::from_path(with_lone(r"C:\A|", &[0xD801]));
    assert_ne!(high.fold_key(), other.fold_key());
    assert_ne!(high.lower_key(), other.lower_key());
    assert!(!high.same(&other));
    let lower = Location::from_path(with_lone(r"c:\a|\", &[0xD800]));
    assert!(high.same(&lower));
    assert_eq!(high.fold_key(), lower.fold_key());
    assert_eq!(high.lower_key(), path_json::to_key(&with_lone(r"c:\a|", &[0xD800])));
    assert_ne!(
        high.lower_key(),
        lower.lower_key(),
        "the lower-case key keeps a closing separator"
    );
}

#[test]
fn keys_of_valid_text_are_the_text_itself() {
    let folder = Location::parse(r"C:\Users\Dö\");
    assert_eq!(folder.fold_key(), r"c:\users\dö");
    assert_eq!(folder.lower_key(), r"c:\users\dö\");
    assert_eq!(Location::parse(paths::RECENT).lower_key(), "shell:recent");
    assert_eq!(Location::parse(paths::THIS_PC).fold_key(), "");
}

#[test]
fn an_archive_whose_name_is_not_valid_unicode_keeps_its_units() {
    let path = with_lone(r"C:\|.zip\sub", &[0xDC00]);
    let location = Location::from_path(path.clone());
    assert_eq!(
        location,
        Location::Archive {
            file: with_lone(r"C:\|.zip", &[0xDC00]).into(),
            inside: r"\sub".to_string(),
        }
    );
    assert_eq!(location.os_text(), path.as_os_str());
    assert_eq!(location.to_path_buf(), Path::new(&path));
    // Names inside an archive are text.
    assert_eq!(
        Location::from_path(with_lone(r"C:\a.zip\|", &[0xDC00])),
        Location::Archive {
            file: PathBuf::from(r"C:\a.zip"),
            inside: "\\\u{FFFD}".to_string(),
        }
    );
}

#[test]
fn stand_ins_avoid_the_characters_a_path_holds() {
    // A path that holds U+E000, the first private-use character, gets the next one as a stand-in.
    let location = Location::from_path(with_lone("C:\\\u{E000}|\\x", &[0xD800]));
    assert_eq!(
        location.parent(),
        Location::from_path(with_lone("C:\\\u{E000}|", &[0xD800]))
    );
    assert_eq!(
        location.join("\u{E001}"),
        Location::from_path(with_lone("C:\\\u{E000}|\\x\\\u{E001}", &[0xD800]))
    );
}

#[test]
fn a_shadow_copy_top_keeps_its_name_in_the_trail() {
    let path = with_lone(&format!(r"{SHADOW_TOP}Users\|"), &[0xD800]);
    let trail = Location::from_path(path).crumbs_with(|_| "C: on 2 Nov \u{E000}".to_string());
    assert_eq!(names(&trail), ["C: on 2 Nov \u{E000}", "Users", "\u{FFFD}"]);
    assert_eq!(trail.first().map(|top| top.location.text()), Some(SHADOW_TOP.into()));
}

#[test]
fn a_trail_runs_from_the_root_down_to_the_folder() {
    let texts = |text: &str| -> Vec<String> {
        let trail = Location::parse(text).crumbs();
        trail.iter().map(|crumb| crumb.location.text().into_owned()).collect()
    };
    assert_eq!(texts(r"C:\Users\me"), [r"C:\", r"C:\Users", r"C:\Users\me"]);
    assert_eq!(texts(r"\\nas\media\tv"), [r"\\nas", r"\\nas\media", r"\\nas\media\tv"]);
    assert_eq!(texts("/a/b"), ["/", "/a", "/a/b"]);
    assert_eq!(names(&Location::parse("/a/b").crumbs()), ["/", "a", "b"]);
    assert_eq!(names(&Location::parse("relative").crumbs()), ["relative"]);
    // An archive's names are folders like any other.
    assert_eq!(
        names(&Location::parse("C:\\D\u{f6}\\photos.zip\\2024\\old.7z\\summer").crumbs()),
        [r"C:\", "D\u{f6}", "photos.zip", "2024", "old.7z", "summer"]
    );
    // Copy 9, because the paths tests teach Glint a name for copy 7 while these run.
    let shadow = SHADOW_TOP.replace("Copy7", "Copy9");
    assert_eq!(
        names(&Location::parse(&format!(r"{shadow}Users\me")).crumbs()),
        ["Shadow copy 9", "Users", "me"]
    );
}

/// Up, pressed again and again: no place keeps it from This PC.
#[test]
fn the_folders_above_a_folder_end_at_this_pc() {
    let above = |text: &str| -> Vec<String> {
        std::iter::successors(Some(Location::parse(text)), |at| {
            (!at.is_this_pc()).then(|| at.parent())
        })
        .skip(1)
        .map(|at| at.text().into_owned())
        .collect()
    };
    assert_eq!(
        above(r"C:\Users\me\out"),
        [r"C:\Users\me", r"C:\Users", r"C:\", paths::THIS_PC]
    );
    // A share is in its server, which lists its shares.
    assert_eq!(above(r"\\nas\media\tv"), [r"\\nas\media", r"\\nas", paths::THIS_PC]);
    assert_eq!(
        above(r"\\wsl.localhost\Ubuntu\home"),
        [r"\\wsl.localhost\Ubuntu", r"\\wsl.localhost", paths::THIS_PC]
    );
    // Out of an archive in an archive, then out of the folder on disk.
    assert_eq!(
        above(r"C:\D\photos.zip\old.7z\summer"),
        [
            r"C:\D\photos.zip\old.7z",
            r"C:\D\photos.zip",
            r"C:\D",
            r"C:\",
            paths::THIS_PC
        ]
    );
    let shadow_folder = format!("{SHADOW_TOP}Users");
    assert_eq!(
        above(&format!(r"{shadow_folder}\me")),
        [shadow_folder.as_str(), SHADOW_TOP, paths::THIS_PC]
    );
    for place in [Place::RecycleBin, Place::Recent, Place::Gallery] {
        assert_eq!(above(place.text()), [paths::THIS_PC]);
    }
    assert!(above(paths::THIS_PC).is_empty(), "nothing is above This PC");
}

/// Only a server on its own is the list of what it shares: its shares and the folders in them are folders. So is a phone
/// of its storages.
#[test]
fn a_server_on_its_own_is_told_from_the_folders_it_shares() {
    let (nas, phone) = (Keeper::Server("nas"), Keeper::Device("Pixel 8"));
    for (list, item) in [
        (r"\\nas", r"\\nas\media"),
        (r"shell:Devices\Pixel 8", r"shell:Devices\Pixel 8\SD card"),
    ] {
        let list_of_it = Location::parse(list);
        let keeper = list_of_it.keeper();
        assert_eq!(keeper, Some(if list.starts_with('\\') { nas } else { phone }));
        assert_eq!(Location::parse(item).parent().keeper(), keeper);
        assert_eq!(Keeper::of_item(item), keeper);
    }
    assert_eq!(Keeper::of_item(r"shell:Devices\Pixel 8"), Some(phone));
    for other in [
        r"\\nas\media\tv",
        r"\\nas\media\a.zip",
        r"shell:Devices\Pixel 8\SD card\DCIM",
        r"C:\",
        "",
        "recycle-bin:",
    ] {
        assert_eq!(Location::parse(other).keeper(), None, "{other}");
        assert_eq!(Keeper::of_item(other), None, "{other}");
    }
}

#[test]
fn a_place_is_its_own_trail_and_this_pc_has_none() {
    assert_eq!(Location::Place(Place::ThisPc).crumbs(), Vec::<Crumb>::new());
    for (place, name) in [
        (Place::RecycleBin, "Recycle Bin"),
        (Place::Recent, "Recent"),
        (Place::Gallery, "Gallery"),
    ] {
        let trail = Location::Place(place).crumbs();
        assert_eq!(names(&trail), [name]);
        assert_eq!(locations(&trail), [&Location::Place(place)]);
    }
}

#[test]
fn json_holds_the_text_or_the_units_of_a_path_that_is_not_valid_unicode() {
    for text in [
        paths::THIS_PC,
        paths::RECENT,
        r"C:\Users\Dö",
        r"\\nas\photos",
        r"C:\a\photos.zip\2024",
    ] {
        let location = Location::parse(text);
        let value = serde_json::to_value(&location).unwrap();
        assert_eq!(value, json!(text));
        assert_eq!(serde_json::from_value::<Location>(value).unwrap(), location);
    }
    let path = with_lone(r"C:\|.zip\b", &[0xD800]);
    let location = Location::from_path(path.clone());
    let value = serde_json::to_value(&location).unwrap();
    assert_eq!(value, json!({ "wide": path.encode_wide().collect::<Vec<u16>>() }));
    assert_eq!(serde_json::from_value::<Location>(value).unwrap(), location);
}

#[test]
fn json_reads_a_place_in_any_case_and_writes_it_as_glint_spells_it() {
    let location: Location = serde_json::from_str(r#""SHELL:RECYCLEBINFOLDER""#).unwrap();
    assert_eq!(location, Location::Place(Place::RecycleBin));
    assert_eq!(serde_json::to_string(&location).unwrap(), r#""shell:RecycleBinFolder""#);
}

#[test]
fn a_map_key_is_the_text_or_the_units_in_hex() {
    let folder = Location::parse(r"C:\Users");
    assert_eq!(folder.map_key(), r"C:\Users");
    assert!(matches!(folder.map_key(), Cow::Borrowed(_)));
    let lone = Location::from_path(with_lone(r"C:\|", &[0xDC00]));
    assert_eq!(lone.map_key(), "wide:0043003a005cdc00");
    for location in [folder, lone, Location::parse("wide:0041"), Location::default()] {
        assert_eq!(Location::from_map_key(&location.map_key()), location);
    }
}
