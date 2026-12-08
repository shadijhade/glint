//! Tests of the entries module.

use super::sort::{entry_itself, trim_zeros};
use crate::marks::{Label, Marks};
use chrono::{Local, TimeZone};
use std::cmp::Ordering;
use std::collections::HashMap;

use super::*;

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

fn sorted(list: &[FileEntry], sort: Sort, folders_first: bool, presorted: bool) -> Vec<FileEntry> {
    sort_entries(list.to_vec(), sort, folders_first, presorted, None, None, None)
}

/// The core's `natural_cmp` and `natural_key` (glint-core's fsx.rs), copied to check this module's order against
/// them.
fn core_natural_cmp(a: &str, b: &str) -> Ordering {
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

fn core_natural_key(lower: &str) -> Vec<u8> {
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
fn natural_order_agrees_with_the_core_on_tricky_names() {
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
        "é",
        "é1",
        "e1",
        "z",
        "ä",
        "日本1",
        "日本2",
        "日本10",
        "日本",
        "\u{1F600}",
        "\u{1F600}1",
        "\u{1F600}10",
        "\u{ffff}",
        "\u{e000}1",
        "1a",
        "1.5",
        "1.05",
        "0x10",
        "00x9",
        "a/b",
        "a\\b",
        "a b",
        "a  b",
        "عربي1",
        "عربي10",
        "عربي2",
    ];
    for a in names {
        for b in names {
            let want = core_natural_cmp(a, b);
            assert_eq!(natural_compare(a, b), want, "{a:?} against {b:?}");
            assert_eq!(
                core_natural_key(a).cmp(&core_natural_key(b)),
                want,
                "key of {a:?} against {b:?}"
            );
        }
    }
}

#[test]
fn natural_order_puts_astral_characters_by_code_point() {
    // The core compares UTF-8 bytes: U+1F600 comes after U+FFFF, where UTF-16 units put it before.
    assert_eq!(natural_compare("\u{1F600}", "\u{ffff}"), Ordering::Greater);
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

/// A 100,000-name listing's details cost: heap allocations (counted by construction: `path` and `lower`, and the old extension `String`) and time to fill in `path`, `lower` and the
/// extension, against the old way (the extension a `String` of its own). Prints the numbers.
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
        std::mem::size_of::<FileEntry>()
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
    let presorted = sorted(&the_listing(), BY_NAME, true, false);
    assert_eq!(names(&presorted), "b,a.txt,B.txt,c.md");
    let again = presorted.clone();
    let pointer = presorted.as_ptr();
    let kept = sort_entries(presorted, BY_NAME, true, true, None, None, None);
    assert_eq!(kept.as_ptr(), pointer, "default view must not copy");
    assert_eq!(kept, again);
    let sort = |key, desc, first| names(&sorted(&again, Sort { key, desc }, first, true));
    assert_eq!(sort(SortKey::Name, true, true), "b,c.md,B.txt,a.txt");
    assert_eq!(sort(SortKey::Size, true, true), "b,a.txt,B.txt,c.md");
    assert_eq!(sort(SortKey::Modified, false, false), "b,c.md,B.txt,a.txt");
    assert_eq!(sort(SortKey::Type, false, true), "b,c.md,a.txt,B.txt");
    let folder_size = |e: &FileEntry| if e.dir { 100 } else { e.size };
    let by_size = sort_entries(
        again,
        Sort {
            key: SortKey::Size,
            desc: true,
        },
        true,
        true,
        Some(&folder_size),
        None,
        None,
    );
    assert_eq!(names(&by_size), "b,a.txt,B.txt,c.md");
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
    let by = sort_entries(shots.to_vec(), taken, true, false, None, Some(&five), None);
    assert_eq!(names(&by), "a.jpg,b.jpg,c.txt");
    let desc = Sort {
        key: SortKey::Taken,
        desc: true,
    };
    let by = sort_entries(shots.to_vec(), desc, true, false, None, Some(&five), None);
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
        let sorted = sort_entries(songs.clone(), Sort { key, desc }, true, false, None, None, Some(&of));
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
            true,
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
fn every_sort_key() -> [SortKey; 12] {
    use SortKey as K;
    let listed = |key: K| match key {
        K::Name
        | K::Modified
        | K::Taken
        | K::Type
        | K::Size
        | K::Dimensions
        | K::Duration
        | K::Artist
        | K::Album
        | K::Label
        | K::Tags
        | K::Comment => key,
    };
    [
        K::Name,
        K::Modified,
        K::Taken,
        K::Type,
        K::Size,
        K::Dimensions,
        K::Duration,
        K::Artist,
        K::Album,
        K::Label,
        K::Tags,
        K::Comment,
    ]
    .map(listed)
}

/// Three photos whose dates taken, pixels, lengths, artists and albums each put them in another order than their
/// names and dates modified do, and what each says (by name).
fn three_said() -> (Vec<FileEntry>, HashMap<String, MediaFacts>) {
    let said = |taken, side, duration, artist: &str, album: &str| MediaFacts {
        taken: Some(taken),
        width: Some(side),
        height: Some(side),
        duration: Some(duration),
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
        ("a.jpg", said(300, 100, 30.0, "Zed", "Zulu")),
        ("b.jpg", said(100, 400, 10.0, "Muse", "alpha")),
        ("c.jpg", said(200, 200, 20.0, "abba", "Mid")),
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
        size_of: None,
        taken_of: taken_of.as_ref().map(|f| -> &TakenOf { f }),
        facts_of: facts_of.as_ref().map(|f| -> &FactsOf { f }),
        marks: None,
    };
    let mut sorted = list.to_vec();
    sorted.sort_by(entry_order_by(sort, true, false, reads, entry_itself, by_name));
    names(&sorted)
}

#[test]
fn the_media_sorts_go_by_what_files_say_and_no_other_sort_does() {
    let (list, said) = three_said();
    // When each was taken (not modified), then the pixels, the length, the artist and the album (case ignored).
    let wanted = |key| match key {
        SortKey::Taken | SortKey::Duration | SortKey::Album => Some("b.jpg,c.jpg,a.jpg"),
        SortKey::Dimensions => Some("a.jpg,c.jpg,b.jpg"),
        SortKey::Artist => Some("c.jpg,b.jpg,a.jpg"),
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
            size_of: None,
            taken_of: None,
            facts_of: Some(&of),
            marks: None,
        };
        let mut sorted = list.clone();
        sorted.sort_by(entry_order_by(
            Sort { key, desc: false },
            false,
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

/// Prints the milliseconds of 10,000 songs sorted by artist.
#[test]
#[ignore = "a measurement"]
fn how_long_ten_thousand_songs_take_to_sort_by_artist() {
    let (mut list, said) = many_songs(10_000);
    let of = |e: &FileEntry| said.get(&e.name);
    let reads = Reads {
        size_of: None,
        taken_of: None,
        facts_of: Some(&of),
        marks: None,
    };
    let cmp = entry_order_by(
        Sort {
            key: SortKey::Artist,
            desc: false,
        },
        false,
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

fn matches_in(list: &[FileEntry], query: &str) -> String {
    let hits: Vec<FileEntry> = match matcher(query, None) {
        Some(test) => list.iter().filter(|e| test(e)).cloned().collect(),
        None => list.to_vec(),
    };
    names(&hits)
}

fn the_sorted_listing() -> Vec<FileEntry> {
    the_listing()
}

#[test]
fn terms_split_on_spaces_but_not_inside_quotes() {
    assert_eq!(terms("report \"q3 final\"  pdf"), ["report", "q3 final", "pdf"]);
    assert_eq!(terms(""), Vec::<String>::new());
    assert_eq!(terms("  \u{a0}\u{3000} "), Vec::<String>::new());
    assert_eq!(terms("\"unclosed quote"), ["unclosed quote"]);
    assert_eq!(terms("a\"b c\"d"), ["ab cd"]);
}

#[test]
fn matching_mirrors_fd() {
    let listing = the_sorted_listing();
    let find = |q: &str| matches_in(&listing, q);
    assert_eq!(find("TXT"), "a.txt,B.txt");
    assert_eq!(find("*.md"), "c.md");
    assert_eq!(find("b txt"), "B.txt");
    assert_eq!(find("b"), "b,B.txt");
    assert_eq!(find("?.txt"), "a.txt,B.txt");
    assert_eq!(find("*.t"), "");
    assert!(matcher("   ", None).is_none());
    assert!(matcher("", None).is_none());
}

#[test]
fn path_terms_match_the_whole_path() {
    let listing = the_sorted_listing();
    let find = |q: &str| matches_in(&listing, q);
    assert_eq!(find("x/b"), "b,B.txt");
    assert_eq!(find("path:X\\*.MD"), "c.md");
    assert_eq!(find("c:/x/ txt"), "a.txt,B.txt");
    assert_eq!(find("y\\b"), "");
    // Squeezed and trimmed separators, the extended-length prefix, and path: with nothing after it.
    assert_eq!(find("x\\\\\\b"), "b,B.txt");
    assert_eq!(find("\\\\?\\c:\\x\\a.txt"), "a.txt");
    assert_eq!(find("path:"), "b,a.txt,c.md,B.txt");
    assert_eq!(find("c:\\x\\"), "b,a.txt,c.md,B.txt");
}

#[test]
fn filters_as_the_index_and_fd_read_them() {
    // a.txt is 30 B, B.txt 20 B, c.md 10 B; b is a folder.
    let listing = the_sorted_listing();
    let find = |q: &str| matches_in(&listing, q);
    assert_eq!(find("ext:TXT"), "a.txt,B.txt");
    assert_eq!(find("size:>=20 ext:txt;md"), "a.txt,B.txt");
    assert_eq!(find("size:<20"), "c.md");
    assert_eq!(find("folder:"), "b");
    assert_eq!(find("file: b"), "B.txt");
    assert_eq!(find("dm:>1y"), "b,a.txt,c.md,B.txt");
    assert_eq!(find("dm:7d"), "");
    assert_eq!(find("size:big"), "");
    assert_eq!(find("size:20"), "B.txt");
    assert_eq!(find("size:0.02kb"), "B.txt", "20.48 bytes round down to 20");
    assert_eq!(find("size:1kb"), "");
    assert_eq!(find("ext:"), "b,a.txt,c.md,B.txt", "no extension named: everything");
    assert_eq!(find("ext:\".md, .txt\""), "a.txt,c.md,B.txt");
    assert_eq!(find("files:x"), "", "a name term, and nothing is named that");
}

#[test]
fn age_filters_use_the_given_time() {
    let day = 86_400_000;
    let now = 100 * day;
    let list = [
        entry_with("new.txt", 1, now - day),
        entry_with("old.txt", 1, now - 10 * day),
    ];
    let find = |q: &str| {
        let test = matcher_at(q, None, now).unwrap();
        names(&list.iter().filter(|e| test(e)).cloned().collect::<Vec<_>>())
    };
    assert_eq!(find("dm:7d"), "new.txt");
    assert_eq!(find("dm:<7d"), "new.txt");
    assert_eq!(find("dm:>7d"), "old.txt");
    assert_eq!(find("dm:2w"), "new.txt,old.txt");
    assert_eq!(find("dm:7x"), "");
    assert_eq!(find("dm:d"), "");
}

#[test]
fn globs_take_a_character_and_escape_the_rest() {
    let list = [
        entry("a.txt"),
        entry("a+b(1).txt"),
        entry("\u{1F600}.txt"),
        entry("axtxt"),
    ];
    let find = |q: &str| matches_in(&list, q);
    assert_eq!(find("a.txt"), "a.txt");
    assert_eq!(find("a?txt"), "a.txt,axtxt");
    assert_eq!(find("a+b(*"), "a+b(1).txt");
    assert_eq!(find("?.txt"), "a.txt,\u{1F600}.txt");
    assert_eq!(find("[a]*"), "");
}

fn day(y: i32, m: u32, d: u32) -> i64 {
    Local
        .with_ymd_and_hms(y, m, d, 0, 0, 0)
        .earliest()
        .unwrap()
        .timestamp_millis()
}

fn photo() -> MediaFacts {
    MediaFacts {
        taken: Some(day(2024, 6, 15) + 3_600_000),
        width: Some(4032),
        height: Some(3024),
        duration: None,
        camera: Some("canon eos r5".into()),
        artist: None,
        album: None,
    }
}

fn song() -> MediaFacts {
    MediaFacts {
        duration: Some(187.4),
        artist: Some("the beatles".into()),
        album: Some("abbey road".into()),
        ..MediaFacts::default()
    }
}

fn hold_all(facts: &MediaFacts, query: &str) -> bool {
    let today = day(2026, 10, 23);
    terms(&query.to_lowercase()).iter().all(|t| {
        let Some((key, value)) = t.split_once(':') else {
            return false;
        };
        prop_test(key, value, today).is_some_and(|test| test(facts))
    })
}

#[test]
fn property_filters_read_what_files_say() {
    let (photo, song) = (photo(), song());
    assert!(hold_all(&photo, "width:>4000 height:>=3024 camera:eos"));
    assert!(!hold_all(&photo, "width:>4032"));
    assert!(hold_all(
        &photo,
        "taken:2024 taken:2024-06 taken:2024-06-15 taken:>2023 taken:<2025-01 taken:>1y"
    ));
    assert!(
        !hold_all(&photo, "taken:2024-06-16") && !hold_all(&photo, "taken:>2024") && !hold_all(&photo, "taken:30d")
    );
    assert!(hold_all(
        &song,
        "duration:>3m duration:<=3:07 artist:beatles album:\"abbey road\""
    ));
    assert!(!hold_all(&song, "duration:>3:07") && !hold_all(&song, "width:>1") && !hold_all(&photo, "artist:"));
    assert!(hold_all(&song, "album:"), "a word left out: any album");
}

#[test]
fn property_filters_that_do_not_read_right_are_none() {
    for bad in [
        "width:wide",
        "width:<0",
        "height:>",
        "duration:5x",
        "duration:1:300",
        "taken:2023-02-29",
        "taken:2024-13",
        "taken:24",
        "taken:yesterday",
    ] {
        let (key, value) = bad.split_once(':').unwrap();
        assert!(prop_test(key, value, 0).is_none(), "{bad}");
    }
    assert!(prop_test_now("colour", "red").is_none());
}

#[test]
fn property_filter_edges() {
    let song = song();
    assert!(hold_all(&song, "duration:187"));
    assert!(hold_all(&song, "duration:3:07"));
    assert!(hold_all(&song, "duration:<=187s"));
    assert!(hold_all(&song, "duration:>=2min duration:<1hr"));
    let photo = photo();
    assert!(hold_all(&photo, "width:4032") && hold_all(&photo, "width:=4032") && !hold_all(&photo, "width:<4032"));
    assert!(hold_all(&photo, "width:<=4032 width:>=4032 width:<4033"));
    // A leap day exists in 2024, and an unknown value is not read.
    assert!(prop_test("taken", "2024-02-29", 0).is_some());
    assert!(prop_test("taken", "2024-00", 0).is_none());
    assert!(prop_test("taken", "2024-06-00", 0).is_none());
    assert!(prop_test("taken", "2024-06-31", 0).is_none());
    // Years 0000 to 0099 mean 1900 to 1999, as in JavaScript's Date.
    let old = prop_test("taken", "0024", 0).unwrap();
    assert!(old(&MediaFacts {
        taken: Some(day(1924, 7, 1)),
        ..MediaFacts::default()
    }));
    // A file that says nothing of a field never passes its filter.
    assert!(!hold_all(&MediaFacts::default(), "width:>0") && !hold_all(&MediaFacts::default(), "taken:2024"));
}

#[test]
fn has_prop_filter_and_has_filter_or_path() {
    assert!(has_prop_filter("holiday Width:>10") && !has_prop_filter("holiday ext:jpg"));
    // What an older instant search service doesn't read: filters and paths, not names.
    for query in [
        "report EXT:pdf",
        "size:>1mb",
        "dm:7d",
        "files:",
        "folder:",
        "src\\lib main",
        "src/lib",
        "PATH:docs",
        "D:\\photos",
    ] {
        assert!(has_filter_or_path(query), "{query}");
    }
    for query in ["budget 2026", "*.pdf -draft", "\"q3 final\"", "taken:2024"] {
        assert!(!has_filter_or_path(query), "{query}");
    }
}

fn facts_of_map<'a>(
    said: &'a HashMap<String, Option<MediaFacts>>,
) -> impl Fn(&FileEntry) -> Option<&'a MediaFacts> + 'a {
    move |e| said.get(&e.name).and_then(|f| f.as_ref())
}

#[test]
fn in_a_folder_a_file_shows_once_what_it_says_is_read() {
    let pictures = named_files(&["big.png", "small.png", "unread.png", "notes.txt"]);
    let mut said: HashMap<String, Option<MediaFacts>> = HashMap::new();
    said.insert(
        "big.png".into(),
        Some(MediaFacts {
            width: Some(3000),
            ..photo()
        }),
    );
    said.insert(
        "small.png".into(),
        Some(MediaFacts {
            width: Some(800),
            ..photo()
        }),
    );
    said.insert("notes.txt".into(), None);
    let of = facts_of_map(&said);
    let test = matcher("width:>1920", Some(&of)).unwrap();
    let hits: Vec<FileEntry> = pictures.iter().filter(|e| test(e)).cloned().collect();
    assert_eq!(names(&hits), "big.png");
    // In search results (no facts) the search checked them: left to the search.
    let test = matcher("width:>1920 big", None).unwrap();
    let hits: Vec<FileEntry> = pictures.iter().filter(|e| test(e)).cloned().collect();
    assert_eq!(names(&hits), "big.png", "without facts, left to the search");
    // A folder has nothing to read.
    let folder = entry("wide/");
    assert!(!matcher("width:>1", Some(&of)).unwrap()(&folder));
}

#[test]
fn attribute_predicates() {
    let with = |name: &str, attrs: u32| {
        let mut e = entry(name);
        e.attrs = attrs;
        e
    };
    assert!(!is_closed(&entry("plain.txt")) && is_closed(&with("a", attr::CLOSED | 0x20)));
    assert!(!is_recycled(&entry("plain.txt")) && is_recycled(&with("a", attr::RECYCLED)));
    assert!(!is_archived(&entry("plain.txt")) && is_archived(&with("a", attr::IN_ARCHIVE)));
    assert!(is_hidden(&with("a", attr::HIDDEN)) && !is_hidden(&entry("a")));
    assert!(is_locked(&with("a", attr::IN_ARCHIVE | attr::ENCRYPTED)) && is_locked(&with("a", attr::UNREADABLE)));
}

#[test]
fn archives_and_files_that_are_archives_by_another_name() {
    assert!(is_archive_file(&entry("x.Zip")) && is_archive_file(&entry("y.7z")));
    assert!(!is_archive_file(&entry("z.zip/")) && !is_archive_file(&entry("w.docx")));
    assert!(is_archive_file(&entry("backup.RAR")) && is_archive_file(&entry("drivers.cab")));
    assert!(is_browsable(&entry("setup.msi")) && !is_archive_file(&entry("setup.msi")));
    assert!(is_browsable(&entry("report.DOCX")) && is_browsable(&entry("lib.jar")));
    assert!(!is_browsable(&entry("x.zip")) && !is_browsable(&entry("dir.docx/")));
}

#[test]
fn cloud_states() {
    let with = |attrs: u32| FileEntry {
        attrs,
        ..entry("a.txt")
    };
    assert_eq!(cloud_state(&with(0)), None);
    assert_eq!(cloud_state(&with(attr::CLOUD)), Some(CloudState::Local));
    assert_eq!(cloud_state(&with(attr::UNPINNED)), Some(CloudState::Local));
    assert_eq!(cloud_state(&with(attr::PINNED)), Some(CloudState::Kept));
    assert_eq!(cloud_state(&with(attr::OFFLINE)), Some(CloudState::Online));
    assert_eq!(
        cloud_state(&with(attr::RECALL_ON_DATA_ACCESS)),
        Some(CloudState::Online)
    );
    assert_eq!(
        cloud_state(&with(attr::OFFLINE | attr::PINNED)),
        Some(CloudState::Pending)
    );
    assert_eq!(
        cloud_state(&with(attr::CLOUD | attr::CLOUD_PENDING)),
        Some(CloudState::Pending)
    );
    assert!(is_cloud_file(&with(attr::PINNED)) && !is_cloud_file(&with(attr::HIDDEN)));
    assert!(is_online_only(&with(attr::RECALL_ON_OPEN)));
}

type Row<'a> = (&'a str, Option<&'a str>, &'a [&'a str], Option<&'a str>);

fn marked(list: &[Row<'_>]) -> HashMap<String, Marks> {
    list.iter()
        .map(|(n, l, t, c)| {
            let m = Marks {
                label: l.map(String::from),
                tags: t.iter().map(ToString::to_string).collect(),
                comment: c.map(String::from),
            };
            (n.to_string(), m)
        })
        .collect()
}

fn reader(map: &HashMap<String, Marks>) -> Box<MarksOf<'_>> {
    Box::new(move |e| map.get(&e.name))
}

fn passing(query: &str, map: Option<&HashMap<String, Marks>>, files: &[&str]) -> Vec<String> {
    let of = map.map(reader);
    let test = matcher_marks(query, None, of.as_deref(), 0);
    let Some(test) = test else { return vec!["<none>".into()] };
    files
        .iter()
        .filter(|f| test(&entry(f)))
        .map(ToString::to_string)
        .collect()
}

const FILES: [&str; 5] = ["a.txt", "b.txt", "c.txt", "d.txt", "unread.txt"];

fn folder() -> HashMap<String, Marks> {
    marked(&[
        ("a.txt", Some("Red"), &[], None),
        ("b.txt", None, &["Work"], None),
        ("c.txt", Some("Work"), &[], Some("fix the LACP bond")),
        ("d.txt", None, &[], None),
    ])
}

#[test]
fn the_open_folder_is_filtered_by_marks() {
    let m = folder();
    let q = |s: &str| passing(s, Some(&m), &FILES);
    assert_eq!(q("tag:work"), ["b.txt", "c.txt"]);
    assert_eq!(q("label:red;blue"), ["a.txt"]);
    assert_eq!(q("comment:lacp"), ["c.txt"]);
    assert_eq!(q("!has:label"), ["b.txt", "d.txt", "unread.txt"]);
    assert!(!q("label:red").contains(&"unread.txt".to_string()));
    assert_eq!(q("c tag:work"), ["c.txt"]);
    assert_eq!(q("b tag:work"), ["b.txt"]);
    assert_eq!(q("has:mark"), ["a.txt", "b.txt", "c.txt"]);
}

#[test]
fn without_a_reader_marks_terms_accept_everything() {
    assert_eq!(passing("tag:work", None, &FILES).len(), 5);
    assert_eq!(passing("c tag:work", None, &FILES), ["c.txt"]);
    let none = |q: &str| matcher(q, None).map(|t| t(&entry("tag.txt")));
    assert_eq!(none("tag"), Some(true));
    assert_eq!(none("ext:pdf"), Some(false));
    assert!(matcher("", None).is_none());
}

#[test]
fn a_search_holds_a_marks_filter_only_with_a_marks_key() {
    for q in ["holiday TAG:work", "!has:comment", "lbl:red"] {
        assert!(has_marks_filter(q), "{q}");
    }
    for q in ["holiday ext:jpg", "!ext:pdf", "label", ""] {
        assert!(!has_marks_filter(q), "{q}");
    }
}

fn labels() -> Vec<Label> {
    crate::marks::default_labels()
}

fn order_by(key: SortKey, desc: bool, with: Option<&HashMap<String, Marks>>, names: &[&str]) -> Vec<String> {
    let labels = labels();
    let of = with.map(reader);
    let reads = Reads {
        size_of: None,
        taken_of: None,
        facts_of: None,
        marks: of.as_deref().map(|f| MarkReads { of: f, labels: &labels }),
    };
    let cmp = entry_order_by(Sort { key, desc }, false, false, reads, entry_itself, by_name);
    let mut list: Vec<FileEntry> = names.iter().map(|n| entry(n)).collect();
    list.sort_by(&cmp);
    list.iter().map(|e| e.name.clone()).collect()
}

#[test]
fn sorting_by_label_puts_this_pcs_labels_first_then_unknown_ones_by_name_then_none() {
    let m = marked(&[
        ("1", Some("Orange"), &[], None),
        ("2", Some("Zeta"), &[], None),
        ("3", None, &["red"], None),
        ("4", Some("Alpha"), &[], None),
        ("5", None, &[], None),
        ("6", Some("Red"), &[], None),
    ]);
    let all = ["1", "2", "3", "4", "5", "6", "7"];
    assert_eq!(
        order_by(SortKey::Label, false, Some(&m), &all),
        ["3", "6", "1", "4", "2", "5", "7"]
    );
    assert_eq!(
        order_by(SortKey::Label, true, Some(&m), &all),
        ["5", "7", "2", "4", "1", "3", "6"]
    );
}

#[test]
fn sorting_by_tags_and_comment_puts_none_last_and_leaves_a_color_tag_out() {
    let m = marked(&[
        ("1", None, &["b"], Some("zed\nfirst")),
        ("2", None, &["a", "c"], Some("apple\nzzz")),
        ("3", None, &["Red", "a"], None),
        ("4", None, &[], Some("")),
    ]);
    let all = ["1", "2", "3", "4"];
    // "a" (3, its red is the label) then "a, c" then "b", none last.
    assert_eq!(order_by(SortKey::Tags, false, Some(&m), &all), ["3", "2", "1", "4"]);
    assert_eq!(order_by(SortKey::Comment, false, Some(&m), &all), ["2", "1", "3", "4"]);
    assert_eq!(order_by(SortKey::Comment, true, Some(&m), &all), ["3", "4", "1", "2"]);
}

#[test]
fn without_marks_the_three_keys_keep_the_names_order() {
    for key in [SortKey::Label, SortKey::Tags, SortKey::Comment] {
        assert_eq!(order_by(key, false, None, &["b", "a", "c"]), ["a", "b", "c"]);
    }
}

/// `n` rows with a label (cycling the starting ones, some unknown, every seventh none), two tags and a comment, and their marks.
fn many_marked(n: usize) -> (Vec<FileEntry>, HashMap<String, Marks>) {
    let names = ["Red", "Orange", "Zeta", "Green", "Alpha", "blue"];
    let list: Vec<FileEntry> = (0..n).map(|i| entry(&format!("f{:05}", (i * 7919) % n))).collect();
    let map = list
        .iter()
        .enumerate()
        .map(|(i, e)| {
            let marks = Marks {
                label: (i % 7 != 0).then(|| names[i % names.len()].to_string()),
                tags: vec![format!("t{}", i % 13), "x".into()],
                comment: Some(format!("c{}\nmore", i % 31)),
            };
            (e.name.clone(), marks)
        })
        .collect();
    (list, map)
}

#[test]
fn a_sort_by_label_asks_for_a_rows_marks_once_a_row_not_once_a_comparison() {
    let (mut list, map) = many_marked(1_000);
    let asked = std::cell::Cell::new(0usize);
    let of = |e: &FileEntry| {
        asked.set(asked.get() + 1);
        map.get(&e.name)
    };
    let labels = labels();
    let reads = Reads {
        size_of: None,
        taken_of: None,
        facts_of: None,
        marks: Some(MarkReads {
            of: &of,
            labels: &labels,
        }),
    };
    let cmp = entry_order_by(
        Sort {
            key: SortKey::Label,
            desc: false,
        },
        false,
        false,
        reads,
        entry_itself,
        by_name,
    );
    list.sort_by(&cmp);
    assert_eq!(asked.get(), 1_000, "once a row");
    // And the order is the one the unmemoized sort gave: this PC's labels first, in their order.
    let first = |e: &FileEntry| map.get(&e.name).and_then(|m| m.label.clone());
    assert_eq!(first(&list[0]).as_deref(), Some("Red"));
    assert_eq!(first(&list[999]), None);
}

/// Prints the milliseconds of 10,000 marked rows sorted by label.
#[test]
#[ignore = "a measurement"]
fn how_long_ten_thousand_marked_rows_take_to_sort_by_label() {
    let (mut list, map) = many_marked(10_000);
    let of = reader(&map);
    let labels = labels();
    let reads = Reads {
        size_of: None,
        taken_of: None,
        facts_of: None,
        marks: Some(MarkReads {
            of: &*of,
            labels: &labels,
        }),
    };
    let cmp = entry_order_by(
        Sort {
            key: SortKey::Label,
            desc: false,
        },
        false,
        false,
        reads,
        entry_itself,
        by_name,
    );
    let start = std::time::Instant::now();
    list.sort_by(&cmp);
    println!("10,000 marked rows by label: {} ms", start.elapsed().as_millis());
}
