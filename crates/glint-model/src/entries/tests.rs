//! Tests of the entries module.

use super::sort::entry_itself;
use crate::marks::{Label, Marks};
use crate::natural::trim_zeros;
use crate::plugins::OfPlugin;
use chrono::{Local, TimeZone};
use std::cmp::Ordering;
use std::collections::HashMap;

use super::*;

mod cells;
mod filters;
mod marks;
mod query;

fn entry_with(name: &str, size: u64, modified: i64) -> FileEntry {
    let mut e = entry(name);
    e.size = size;
    e.modified = modified;
    e
}

fn names(list: &[FileEntry]) -> String {
    list.iter().map(|e| e.name.as_str()).collect::<Vec<_>>().join(",")
}

const BY_NAME: Sort = Sort {
    key: SortKey::Name,
    desc: false,
};

fn sorted(list: &[FileEntry], sort: Sort, folders_at: FoldersAt, presorted: bool) -> Vec<FileEntry> {
    sort_entries(list.to_vec(), sort, folders_at, presorted, None, None, None)
}

/// The order of names in ASCII, a byte at a time, and a key for it, written apart from the module's own to check them
/// against.
fn bytewise_cmp(a: &str, b: &str) -> Ordering {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        if a[i].is_ascii_digit() && b[j].is_ascii_digit() {
            let (si, sj) = (i, j);
            while i < a.len() && a[i].is_ascii_digit() {
                i += 1;
            }
            while j < b.len() && b[j].is_ascii_digit() {
                j += 1;
            }
            let (na, nb) = (trim_zeros(&a[si..i]), trim_zeros(&b[sj..j]));
            let ord = na.len().cmp(&nb.len()).then_with(|| na.cmp(nb));
            if ord != Ordering::Equal {
                return ord;
            }
        } else {
            if a[i] != b[j] {
                return a[i].cmp(&b[j]);
            }
            i += 1;
            j += 1;
        }
    }
    (a.len() - i).cmp(&(b.len() - j))
}

fn bytewise_key(lower: &str) -> Vec<u8> {
    let bytes = lower.as_bytes();
    let mut key = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let run = bytes[i..]
            .iter()
            .position(u8::is_ascii_digit)
            .map_or(bytes.len(), |p| i + p);
        key.extend(bytes[i..run].iter().map(u8::to_ascii_lowercase));
        i = run;
        if i < bytes.len() {
            let start = i;
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                i += 1;
            }
            let digits = trim_zeros(&bytes[start..i]);
            key.push(b'0');
            key.push(u8::try_from(digits.len()).unwrap_or(u8::MAX));
            key.extend_from_slice(digits);
        }
    }
    key
}

#[test]
fn natural_order_reads_digit_runs_as_numbers() {
    assert_eq!(natural_compare("img9", "img10"), Ordering::Less);
    assert_eq!(natural_compare("v1.10", "v1.9"), Ordering::Greater);
    assert_eq!(natural_compare("file02", "file2"), Ordering::Equal);
}

#[test]
fn natural_order_agrees_with_a_byte_at_a_time_on_tricky_names() {
    let names = [
        "",
        "0",
        "00",
        "000",
        "1",
        "01",
        "001",
        "2",
        "10",
        "a",
        "a0",
        "a00",
        "a1",
        "a01",
        "a2",
        "a10",
        "a1b",
        "a01b",
        "a1c",
        "a10b",
        "a9999999999999999999999",
        "a10000000000000000000000",
        "file2",
        "file02",
        "file10",
        "file2x",
        "file2.txt",
        "file10.txt",
        "file 2",
        "file-2",
        "file_2",
        "v1.9",
        "v1.10",
        "v1.010",
        "e1",
        "z",
        "1a",
        "1.5",
        "1.05",
        "0x10",
        "00x9",
        "a/b",
        "a\\b",
        "a b",
        "a  b",
    ];
    for a in names {
        for b in names {
            let want = bytewise_cmp(a, b);
            assert_eq!(natural_compare(a, b), want, "{a:?} against {b:?}");
            assert_eq!(
                bytewise_key(a).cmp(&bytewise_key(b)),
                want,
                "key of {a:?} against {b:?}"
            );
        }
    }
}

#[test]
fn natural_order_has_every_letter_in_its_place_whatever_its_case() {
    assert_eq!(natural_compare("é", "z"), Ordering::Less);
    assert_eq!(natural_compare("É1", "e2"), Ordering::Less);
    assert_eq!(natural_compare("B", "a"), Ordering::Greater);
    assert_eq!(natural_compare("z", "ملف"), Ordering::Less);
    assert_eq!(natural_compare("ملف 2", "ملف 10"), Ordering::Less);
    assert_eq!(natural_compare("a\u{1F600}2", "a\u{1F600}10"), Ordering::Less);
}

#[test]
fn details_fill_path_lower_and_ext() {
    let listing = [entry("b/"), entry("a.txt"), entry("c.md"), entry("B.txt")];
    let paths: Vec<&OsStr> = listing.iter().map(|e| e.path.as_os_str()).collect();
    assert_eq!(paths, ["C:\\x\\b", "C:\\x\\a.txt", "C:\\x\\c.md", "C:\\x\\B.txt"]);
    assert_eq!(listing[1].ext(), "txt");
    assert_eq!(listing[0].ext(), "");
    assert_eq!(listing[3].lower, "b.txt");
    assert_eq!(entry(".gitignore").ext(), "");
    assert_eq!(entry("archive.TAR.GZ").ext(), "gz");
    assert_eq!(entry("sub.d/").ext(), "", "folders have no extension");
}

#[test]
fn only_what_is_in_the_recycle_bin_has_an_original_path() {
    let deleted = FileEntry {
        path: r"C:\$Recycle.Bin\S-1-5-21\$RAB12CD.txt".into(),
        origin: Some(r"C:\docs".into()),
        ..entry("notes.txt")
    };
    assert_eq!(deleted.original_path(), Some(PathBuf::from(r"C:\docs\notes.txt")));
    assert_eq!(entry("notes.txt").original_path(), None);
}

#[test]
fn a_name_with_an_unpaired_surrogate_keeps_every_unit_in_its_path() {
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    let units: Vec<u16> = "a"
        .encode_utf16()
        .chain([0xD800])
        .chain("b.TXT".encode_utf16())
        .collect();
    let raw = RawEntry {
        name: OsString::from_wide(&units),
        ..RawEntry::default()
    };
    let entry = with_details(raw, "C:\\x");
    let wanted: Vec<u16> = "C:\\x\\".encode_utf16().chain(units).collect();
    assert_eq!(entry.path.as_os_str().encode_wide().collect::<Vec<_>>(), wanted);
    assert_eq!(
        (entry.name.as_str(), entry.lower.as_str()),
        ("a\u{FFFD}b.TXT", "a\u{FFFD}b.txt")
    );
    assert_eq!(entry.ext(), "txt");
}

#[test]
fn a_folder_with_an_unpaired_surrogate_keeps_every_unit_in_its_entries_paths() {
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    let folder: Vec<u16> = "C:\\d".encode_utf16().chain([0xDC00]).collect();
    let raw = RawEntry {
        name: "a.txt".into(),
        ..RawEntry::default()
    };
    let entry = with_details(raw, PathBuf::from(OsString::from_wide(&folder)));
    let wanted: Vec<u16> = folder.iter().copied().chain("\\a.txt".encode_utf16()).collect();
    assert_eq!(entry.path.as_os_str().encode_wide().collect::<Vec<_>>(), wanted);
}

#[test]
fn a_name_joins_its_folder_as_join_path_does() {
    for (folder, name) in [
        ("C:\\x", "a"),
        ("C:\\", "a"),
        ("/home", "me"),
        ("C:/x/", "b"),
        ("", "c"),
    ] {
        let raw = RawEntry {
            name: name.into(),
            ..RawEntry::default()
        };
        assert_eq!(
            with_details(raw, folder).path.as_os_str(),
            crate::paths::join_path(folder, name).as_str(),
            "{folder} and {name}"
        );
    }
}

/// A 100,000-name listing's details cost: heap allocations (counted by construction: `path` and `lower`, and the
/// old extension `String`) and time to fill in `path`, `lower` and the extension, against the old way (the
/// extension a `String` of its own). Prints the numbers.
#[test]
fn listing_details_cost_little() {
    let raws = |n: usize| -> Vec<RawEntry> {
        (0..n)
            .map(|i| RawEntry {
                name: if i % 10 == 0 {
                    format!("Folder {i}")
                } else {
                    format!("Report_{i}.PDF")
                }
                .into(),
                dir: i % 10 == 0,
                ..Default::default()
            })
            .collect()
    };
    let (mut old_best, mut new_best) = (f64::MAX, f64::MAX);
    let (mut old_allocs, mut new_allocs) = (0, 0);
    for _ in 0..5 {
        let input = raws(100_000);
        let start = std::time::Instant::now();
        let old: Vec<(FileEntry, String)> = input
            .into_iter()
            .map(|raw| {
                // What `with_details` did when `ext` was a String.
                let dir = raw.dir;
                let entry = with_details(raw, "C:/x");
                let ext = match entry.lower.rfind('.') {
                    Some(dot) if !dir && dot > 0 => entry.lower.get(dot + 1..).unwrap_or("").to_string(),
                    _ => String::new(),
                };
                (entry, ext)
            })
            .collect();
        old_best = old_best.min(start.elapsed().as_secs_f64() * 1000.0);
        old_allocs = old
            .iter()
            .map(|(e, x)| 2 + usize::from(!x.is_empty()) + usize::from(e.origin.is_some()))
            .sum::<usize>();
        drop(old);
        let input = raws(100_000);
        let start = std::time::Instant::now();
        let new: Vec<FileEntry> = input.into_iter().map(|raw| with_details(raw, "C:/x")).collect();
        new_best = new_best.min(start.elapsed().as_secs_f64() * 1000.0);
        new_allocs = new.iter().map(|e| 2 + usize::from(e.origin.is_some())).sum::<usize>();
        assert_eq!(new[1].ext(), "pdf");
    }
    println!(
        "100,000 entries: old way {old_allocs} allocations, {old_best:.1} ms; ext as an offset {new_allocs} allocations, {new_best:.1} ms (FileEntry is {} bytes)",
        size_of::<FileEntry>()
    );
    assert!(new_allocs < old_allocs);
}

fn the_listing() -> Vec<FileEntry> {
    vec![
        entry("b/"),
        entry_with("a.txt", 30, 3),
        entry_with("c.md", 10, 1),
        entry_with("B.txt", 20, 2),
    ]
}

#[test]
fn sorting_by_every_key() {
    let presorted = sorted(&the_listing(), BY_NAME, FoldersAt::First, false);
    assert_eq!(names(&presorted), "b,a.txt,B.txt,c.md");
    let again = presorted.clone();
    let pointer = presorted.as_ptr();
    let kept = sort_entries(presorted, BY_NAME, FoldersAt::First, true, None, None, None);
    assert_eq!(kept.as_ptr(), pointer, "default view must not copy");
    assert_eq!(kept, again);
    let sort = |key, desc, at| names(&sorted(&again, Sort { key, desc }, at, true));
    assert_eq!(sort(SortKey::Name, true, FoldersAt::First), "b,c.md,B.txt,a.txt");
    assert_eq!(sort(SortKey::Size, true, FoldersAt::First), "b,a.txt,B.txt,c.md");
    assert_eq!(sort(SortKey::Modified, false, FoldersAt::Among), "b,c.md,B.txt,a.txt");
    assert_eq!(sort(SortKey::Type, false, FoldersAt::First), "b,c.md,a.txt,B.txt");
    let folder_size = |e: &FileEntry| if e.dir { 100 } else { e.size };
    let by_size = sort_entries(
        again,
        Sort {
            key: SortKey::Size,
            desc: true,
        },
        FoldersAt::First,
        true,
        Some(&folder_size),
        None,
        None,
    );
    assert_eq!(names(&by_size), "b,a.txt,B.txt,c.md");
}

#[test]
fn sorting_by_what_files_take_up_on_the_disk() {
    let mut list = the_listing();
    // The biggest one is compressed, and of one it isn't known. The folder has none of its own.
    for (name, on_disk) in [("a.txt", 4), ("B.txt", 20)] {
        let entry = list.iter_mut().find(|entry| entry.name == name).expect("it is listed");
        entry.on_disk = OnDisk::of(on_disk);
    }
    let by = |desc, on_disk_of: Option<&SizeOf>| {
        let sort = Sort {
            key: SortKey::OnDisk,
            desc,
        };
        let reads = Reads {
            on_disk_of,
            ..Reads::default()
        };
        let mut sorted = list.clone();
        sorted.sort_by(entry_order_by(
            sort,
            FoldersAt::Among,
            false,
            reads,
            entry_itself,
            by_name,
        ));
        names(&sorted)
    };
    assert_eq!(by(false, None), "b,c.md,a.txt,B.txt");
    assert_eq!(by(true, None), "B.txt,a.txt,b,c.md");
    let measured = |e: &FileEntry| if e.dir { 10 } else { e.on_disk.bytes().unwrap_or(0) };
    assert_eq!(by(false, Some(&measured)), "c.md,a.txt,b,B.txt");
}

#[test]
fn what_a_file_takes_up_is_kept_in_the_room_of_a_number() {
    assert_eq!(size_of::<OnDisk>(), size_of::<u64>());
    assert_eq!(OnDisk::default(), OnDisk::UNKNOWN);
    assert_eq!(OnDisk::UNKNOWN.bytes(), None);
    // A file may take up nothing: an empty one, one that is only online.
    for bytes in [0, 1, 4096, u64::MAX - 1] {
        assert_eq!(OnDisk::of(bytes).bytes(), Some(bytes));
    }
    assert_eq!(format!("{:?}", OnDisk::of(4096)), "OnDisk(Some(4096))");
    // It stays with a file that is renamed.
    let named = FileEntry {
        on_disk: OnDisk::of(8192),
        ..entry("a.txt")
    };
    assert_eq!(named.at("C:\\x\\b.txt".into()).on_disk, named.on_disk);
}

#[test]
fn folders_come_before_the_files_after_them_or_among_them_whatever_the_sort() {
    let mut list = the_listing();
    list.push(entry("d/"));
    let by = |key, desc, at| names(&sorted(&list, Sort { key, desc }, at, false));
    assert_eq!(by(SortKey::Name, false, FoldersAt::First), "b,d,a.txt,B.txt,c.md");
    assert_eq!(by(SortKey::Name, false, FoldersAt::Last), "a.txt,B.txt,c.md,b,d");
    assert_eq!(by(SortKey::Name, false, FoldersAt::Among), "a.txt,b,B.txt,c.md,d");
    // Descending turns each part round, and neither changes its place.
    assert_eq!(by(SortKey::Name, true, FoldersAt::First), "d,b,c.md,B.txt,a.txt");
    assert_eq!(by(SortKey::Name, true, FoldersAt::Last), "c.md,B.txt,a.txt,d,b");
    // The biggest files at the top, and the folders at the foot.
    assert_eq!(by(SortKey::Size, true, FoldersAt::Last), "a.txt,B.txt,c.md,b,d");
    assert_eq!(by(SortKey::Type, false, FoldersAt::Last), "c.md,a.txt,B.txt,b,d");
    // What the engine lists comes with its folders first: only that order is taken as it is.
    let listed = sorted(&list, BY_NAME, FoldersAt::First, false);
    for at in FoldersAt::ALL {
        let again = names(&sorted(&listed, BY_NAME, at, true));
        assert_eq!(again, by(SortKey::Name, false, at), "{at:?}");
    }
}

#[test]
fn date_taken_is_when_a_photo_says_else_the_date_modified() {
    let shots = [
        entry_with("a.jpg", 0, 50),
        entry_with("b.jpg", 0, 10),
        entry_with("c.txt", 0, 30),
    ];
    let taken = Sort {
        key: SortKey::Taken,
        desc: false,
    };
    let five = |e: &FileEntry| (e.name == "a.jpg").then_some(5);
    let by = sort_entries(shots.to_vec(), taken, FoldersAt::First, false, None, Some(&five), None);
    assert_eq!(names(&by), "a.jpg,b.jpg,c.txt");
    let desc = Sort {
        key: SortKey::Taken,
        desc: true,
    };
    let by = sort_entries(shots.to_vec(), desc, FoldersAt::First, false, None, Some(&five), None);
    assert_eq!(names(&by), "c.txt,b.jpg,a.jpg");
}

#[test]
fn sorting_by_what_songs_and_photos_say() {
    let named = |names: &[&str]| -> Vec<FileEntry> {
        names
            .iter()
            .map(|n| {
                with_details(
                    RawEntry {
                        name: (*n).into(),
                        size: 1,
                        ..RawEntry::default()
                    },
                    "D:/music",
                )
            })
            .collect()
    };
    let facts = |width, height, duration, artist: &str| MediaFacts {
        width: Some(width),
        height: Some(height),
        duration: Some(duration),
        artist: Some(artist.into()),
        ..MediaFacts::default()
    };
    let songs = named(&["a.mp3", "b.mp3", "c.mp3"]);
    let said: HashMap<PathBuf, MediaFacts> = [
        (songs[0].path.clone(), facts(0, 0, 200.0, "Zed")),
        (songs[1].path.clone(), facts(0, 0, 90.0, "abba")),
        (songs[2].path.clone(), facts(0, 0, 300.0, "Muse")),
    ]
    .into_iter()
    .collect();
    let of = |e: &FileEntry| said.get(&e.path);
    let by = |key, desc| {
        let first = FoldersAt::First;
        let sorted = sort_entries(songs.clone(), Sort { key, desc }, first, false, None, None, Some(&of));
        sorted.iter().map(|e| e.name.clone()).collect::<Vec<_>>()
    };
    assert_eq!(by(SortKey::Duration, false), ["b.mp3", "a.mp3", "c.mp3"]);
    assert_eq!(
        by(SortKey::Artist, false),
        ["b.mp3", "c.mp3", "a.mp3"],
        "artists in any case"
    );
    assert_eq!(by(SortKey::Artist, true), ["a.mp3", "c.mp3", "b.mp3"]);
}

#[test]
fn sorting_by_dimensions_and_missing_facts() {
    let pictures = named_files(&["big.png", "small.png", "unread.png"]);
    let said: HashMap<String, MediaFacts> = [
        (
            "big.png".to_string(),
            MediaFacts {
                width: Some(4000),
                height: Some(3000),
                ..MediaFacts::default()
            },
        ),
        (
            "small.png".to_string(),
            MediaFacts {
                width: Some(800),
                height: Some(600),
                ..MediaFacts::default()
            },
        ),
    ]
    .into_iter()
    .collect();
    let of = |e: &FileEntry| said.get(&e.name);
    let by = |key, desc| {
        let sort = Sort { key, desc };
        names(&sort_entries(
            pictures.clone(),
            sort,
            FoldersAt::First,
            false,
            None,
            None,
            Some(&of),
        ))
    };
    assert_eq!(by(SortKey::Dimensions, false), "unread.png,small.png,big.png");
    assert_eq!(by(SortKey::Dimensions, true), "big.png,small.png,unread.png");
    // Duration: nothing read sorts before everything (-1), and ties fall back to the name.
    assert_eq!(by(SortKey::Duration, false), "big.png,small.png,unread.png");
}

/// Every sort key. (The match makes a key added to `SortKey` fail to build here until it is listed, so that the test
/// of which sorts go by what files say asks it too.)
fn every_sort_key() -> [SortKey; 17] {
    use SortKey as K;
    let commit = OfPlugin::new("git", "Last commit").expect("neither is empty");
    let listed = |key: K| match key {
        K::Name
        | K::Modified
        | K::Taken
        | K::Type
        | K::Size
        | K::OnDisk
        | K::Dimensions
        | K::Width
        | K::Height
        | K::Duration
        | K::FrameRate
        | K::Artist
        | K::Album
        | K::Label
        | K::Tags
        | K::Comment
        | K::Plugin(_) => key,
    };
    [
        K::Name,
        K::Modified,
        K::Taken,
        K::Type,
        K::Size,
        K::OnDisk,
        K::Dimensions,
        K::Width,
        K::Height,
        K::Duration,
        K::FrameRate,
        K::Artist,
        K::Album,
        K::Label,
        K::Tags,
        K::Comment,
        K::Plugin(commit),
    ]
    .map(listed)
}

/// Three photos whose dates taken, sides, pixels, lengths, frame rates, artists and albums each put them in another order
/// than their names and dates modified do, and what each says (by name).
fn three_said() -> (Vec<FileEntry>, HashMap<String, MediaFacts>) {
    let said = |taken, (width, height), (duration, rate), artist: &str, album: &str| MediaFacts {
        taken: Some(taken),
        width: Some(width),
        height: Some(height),
        duration: Some(duration),
        frame_rate: Some(rate),
        artist: Some(artist.into()),
        album: Some(album.into()),
        ..MediaFacts::default()
    };
    let list = vec![
        entry_with("a.jpg", 1, 30),
        entry_with("b.jpg", 2, 20),
        entry_with("c.jpg", 3, 10),
    ];
    let facts = [
        ("a.jpg", said(300, (300, 100), (30.0, 59_940), "Zed", "Zulu")),
        ("b.jpg", said(100, (200, 500), (10.0, 29_970), "Muse", "alpha")),
        ("c.jpg", said(200, (100, 400), (20.0, 24_000), "abba", "Mid")),
    ]
    .into_iter()
    .map(|(name, facts)| (name.to_string(), facts))
    .collect();
    (list, facts)
}

/// The names of `list` in the order of `sort`, reading what each file says out of `said` the way the rows do.
fn order_reading(list: &[FileEntry], sort: Sort, said: Option<&HashMap<String, MediaFacts>>) -> String {
    let facts_of = said.map(|said| move |e: &FileEntry| said.get(&e.name));
    let taken_of = said.map(|said| move |e: &FileEntry| said.get(&e.name).and_then(|f| f.taken));
    let reads = Reads {
        taken_of: taken_of.as_ref().map(|f| -> &TakenOf { f }),
        facts_of: facts_of.as_ref().map(|f| -> &FactsOf { f }),
        ..Reads::default()
    };
    let mut sorted = list.to_vec();
    sorted.sort_by(entry_order_by(
        sort,
        FoldersAt::First,
        false,
        reads,
        entry_itself,
        by_name,
    ));
    names(&sorted)
}

#[test]
fn the_media_sorts_go_by_what_files_say_and_no_other_sort_does() {
    let (list, said) = three_said();
    // When each was taken (not modified), then the pixels, each side, the length, the frame rate, the artist and the album
    // (case ignored).
    let wanted = |key| match key {
        SortKey::Taken | SortKey::Duration | SortKey::Album => Some("b.jpg,c.jpg,a.jpg"),
        SortKey::Dimensions | SortKey::Height => Some("a.jpg,c.jpg,b.jpg"),
        SortKey::Width | SortKey::FrameRate | SortKey::Artist => Some("c.jpg,b.jpg,a.jpg"),
        _ => None,
    };
    for key in every_sort_key() {
        let up = Sort { key, desc: false };
        let (read, unread) = (order_reading(&list, up, Some(&said)), order_reading(&list, up, None));
        assert_eq!(
            read != unread,
            crate::columns::MEDIA_SORTS.contains(&key),
            "{key:?}: {read} with what the files say, {unread} without"
        );
        if let Some(order) = wanted(key) {
            assert_eq!(read, order, "{key:?}");
            let down = order_reading(&list, Sort { key, desc: true }, Some(&said));
            assert_eq!(
                down,
                order.rsplit(',').collect::<Vec<_>>().join(","),
                "{key:?} descending"
            );
        }
    }
}

/// `n` songs whose artists and albums mix case, accents and numbers (every fifth names none), and what each says.
fn song() -> MediaFacts {
    MediaFacts {
        duration: Some(187.4),
        artist: Some("the beatles".into()),
        album: Some("abbey road".into()),
        ..MediaFacts::default()
    }
}

fn many_songs(n: usize) -> (Vec<FileEntry>, HashMap<String, MediaFacts>) {
    let artists = ["Zed", "abba", "Muse", "Élan", "muse", "Track 7", "Track 13", "elan"];
    let list: Vec<FileEntry> = (0..n).map(|i| entry(&format!("s{:05}.mp3", (i * 7919) % n))).collect();
    let said = list
        .iter()
        .enumerate()
        .map(|(i, e)| {
            let facts = MediaFacts {
                artist: (i % 5 != 0).then(|| artists[i % artists.len()].to_string()),
                album: (i % 5 != 0).then(|| format!("Album {}", i % 17)),
                ..song()
            };
            (e.name.clone(), facts)
        })
        .collect();
    (list, said)
}

#[test]
fn a_sort_by_artist_or_album_reads_a_rows_facts_once_a_row_not_once_a_comparison() {
    let (list, said) = many_songs(1_000);
    for key in [SortKey::Artist, SortKey::Album] {
        let asked = std::cell::Cell::new(0usize);
        let of = |e: &FileEntry| {
            asked.set(asked.get() + 1);
            said.get(&e.name)
        };
        let reads = Reads {
            facts_of: Some(&of),
            ..Reads::default()
        };
        let mut sorted = list.clone();
        sorted.sort_by(entry_order_by(
            Sort { key, desc: false },
            FoldersAt::Among,
            false,
            reads,
            entry_itself,
            by_name,
        ));
        assert_eq!(asked.get(), 1_000, "{key:?}: once a row");
        // In the order Windows compares the texts in, a song that names none first.
        let text = |e: &FileEntry| {
            let facts = said.get(&e.name);
            let named = facts.and_then(|f| match key {
                SortKey::Artist => f.artist.clone(),
                _ => f.album.clone(),
            });
            named.unwrap_or_default()
        };
        assert!(
            sorted.windows(2).all(
                |pair| crate::collate::compare_base_numeric(&text(&pair[0]), &text(&pair[1])) != Ordering::Greater
            ),
            "{key:?}"
        );
        assert_eq!(text(&sorted[0]), "", "{key:?}");
    }
}

#[test]
fn a_sort_by_size_or_date_taken_reads_a_rows_value_once_a_row_not_once_a_comparison() {
    let list: Vec<FileEntry> = (0..1_000)
        .map(|i| {
            let n = u64::try_from(i).unwrap_or(u64::MAX);
            entry_with(&format!("f{i:05}.jpg"), n * 37 % 500, i64::from(i))
        })
        .collect();
    let taken: HashMap<String, i64> = list.iter().map(|e| (e.name.clone(), -e.modified)).collect();

    let asked = std::cell::Cell::new(0usize);
    let size_of = |e: &FileEntry| {
        asked.set(asked.get() + 1);
        e.size
    };
    let reads = Reads {
        size_of: Some(&size_of),
        ..Reads::default()
    };
    let mut sorted = list.clone();
    sorted.sort_by(entry_order_by(
        Sort {
            key: SortKey::Size,
            desc: false,
        },
        FoldersAt::Among,
        false,
        reads,
        entry_itself,
        by_name,
    ));
    assert_eq!(asked.get(), 1_000, "size: once a row");
    assert!(sorted.windows(2).all(|pair| pair[0].size <= pair[1].size));

    asked.set(0);
    let taken_of = |e: &FileEntry| {
        asked.set(asked.get() + 1);
        taken.get(&e.name).copied()
    };
    let reads = Reads {
        taken_of: Some(&taken_of),
        ..Reads::default()
    };
    let mut sorted = list.clone();
    sorted.sort_by(entry_order_by(
        Sort {
            key: SortKey::Taken,
            desc: false,
        },
        FoldersAt::Among,
        false,
        reads,
        entry_itself,
        by_name,
    ));
    assert_eq!(asked.get(), 1_000, "taken: once a row");
    assert!(
        sorted
            .windows(2)
            .all(|pair| taken[&pair[0].name] <= taken[&pair[1].name])
    );
}

#[test]
fn rows_that_share_an_empty_path_do_not_share_a_cached_value() {
    // Two rows with no path have no buffer to tell them apart, so the memo must not take them for one row.
    let mut big = entry_with("big.jpg", 20, 1);
    let mut small = entry_with("small.jpg", 10, 1);
    big.path = PathBuf::new();
    small.path = PathBuf::new();
    let size_of = |e: &FileEntry| e.size;
    let reads = Reads {
        size_of: Some(&size_of),
        ..Reads::default()
    };
    let mut list = vec![big, small];
    list.sort_by(entry_order_by(
        Sort {
            key: SortKey::Size,
            desc: false,
        },
        FoldersAt::Among,
        false,
        reads,
        entry_itself,
        by_name,
    ));
    assert_eq!(names(&list), "small.jpg,big.jpg");
}

/// Prints the milliseconds of 10,000 songs sorted by artist.
#[test]
#[ignore = "a measurement"]
fn how_long_ten_thousand_songs_take_to_sort_by_artist() {
    let (mut list, said) = many_songs(10_000);
    let of = |e: &FileEntry| said.get(&e.name);
    let reads = Reads {
        facts_of: Some(&of),
        ..Reads::default()
    };
    let cmp = entry_order_by(
        Sort {
            key: SortKey::Artist,
            desc: false,
        },
        FoldersAt::Among,
        false,
        reads,
        entry_itself,
        by_name,
    );
    let start = std::time::Instant::now();
    list.sort_by(&cmp);
    println!("10,000 songs by artist: {} ms", start.elapsed().as_millis());
}

fn named_files(list: &[&str]) -> Vec<FileEntry> {
    list.iter().map(|n| entry_with(n, 1, 0)).collect()
}

#[test]
fn of_two_files_the_older_one_is_first_when_their_dates_tell() {
    let first = |one: i64, other: i64| {
        let (one, other) = (entry_with("one", 1, one), entry_with("other", 1, other));
        older_first(&one, &other).0.name.clone()
    };
    assert_eq!(first(1000, 2000), "one");
    assert_eq!(first(2000, 1000), "other");
    assert_eq!(first(1000, 1000), "one");
    assert_eq!((first(1000, 0), first(0, 1000)), ("one".into(), "one".into()));
}

#[test]
fn dual_pane_comparison() {
    let own = |size, modified| entry_with("a.txt", size, modified);
    assert_eq!(compare_entries(&own(10, 5000), None, None, None), DiffStatus::Unique);
    assert_eq!(
        compare_entries(&own(10, 8000), Some(&own(10, 5000)), None, None),
        DiffStatus::Newer
    );
    assert_eq!(
        compare_entries(&own(10, 5000), Some(&own(10, 8000)), None, None),
        DiffStatus::Older
    );
    assert_eq!(
        compare_entries(&own(20, 5000), Some(&own(10, 5000)), None, None),
        DiffStatus::Differ
    );
    assert_eq!(
        compare_entries(&own(10, 5000), Some(&own(10, 5500)), None, None),
        DiffStatus::Same
    );
    assert_eq!(
        compare_entries(&entry("sub/"), Some(&entry("sub/")), Some(100), Some(200)),
        DiffStatus::Differ
    );
    assert_eq!(
        compare_entries(&entry("sub/"), Some(&entry("sub/")), Some(100), Some(100)),
        DiffStatus::Same
    );
    assert_eq!(
        compare_entries(&entry("sub/"), Some(&entry("sub/")), None, Some(1)),
        DiffStatus::Same
    );
    assert_eq!(
        compare_entries(&entry("sub/"), Some(&own(1, 1)), None, None),
        DiffStatus::Unique
    );
}
