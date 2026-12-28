#![expect(clippy::disallowed_methods, reason = "tests check their own paths as text")]
use super::drives::{Asked, Late, WAITS, ask_each, devices};
use super::listing::read_listing;
use super::lossy::resolve;
use super::network::shares;
use super::paths::normalize_path;
use super::sort::natural_cmp;
use super::text_preview::decode_text;
use super::*;
use crate::testing::{Scratch, name_with, surrogate_names};
use glint_model::natural::natural_key_into;
use glint_model::num::usize_from_u64;
use glint_win::volumes::{DriveType, drive_type};
use std::cmp::Ordering;
use std::ffi::OsStr;
use std::os::windows::ffi::{OsStrExt, OsStringExt};

fn names(list: &[&str]) -> Vec<String> {
    let mut entries: Vec<Entry> = list
        .iter()
        .map(|n| Entry {
            name: n.trim_end_matches('/').into(),
            path: None,
            dir: n.ends_with('/'),
            size: 0,
            modified: 0,
            attrs: 0,
        })
        .collect();
    sort_entries(&mut entries);
    entries.into_iter().map(|e| e.name.into_string().unwrap()).collect()
}

#[test]
fn listings_keep_names_that_are_not_valid_unicode() {
    let dir = std::env::temp_dir().join(format!("glint-surrogates-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (file, folder) = surrogate_names(&dir);
    let text = dir.to_string_lossy().into_owned();
    let listing = crate::host::async_runtime::block_on(list_folder(text.clone(), |listing| listing)).unwrap();
    let Listing::Folder { entries, .. } = listing else {
        panic!("a folder lists as a folder")
    };
    let names: Vec<&OsStr> = entries.iter().map(|e| e.name.as_os_str()).collect();
    assert_eq!(names, [folder.as_os_str(), file.as_os_str()]);
    // A path made of the folder and a listed name reaches the item.
    assert_eq!(stat(&dir.join(&entries[1].name)).map(|e| e.size), Some(4));
    assert!(stat(&dir.join(&entries[0].name)).is_some_and(|e| e.dir));
    // The sidebar's tree and a search result keep them too.
    let subfolders = crate::host::async_runtime::block_on(list_subfolders(text, false)).unwrap();
    let names: Vec<&OsStr> = subfolders.iter().map(|s| s.name.as_os_str()).collect();
    assert_eq!(names, [folder.as_os_str()]);
    let found = entry_for_path(&dir.join(&file), false);
    assert_eq!(
        (found.name.as_os_str(), found.path.as_deref(), found.size),
        (file.as_os_str(), Some(dir.join(&file).as_path()), 4)
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn paths_past_max_path_keep_their_names() {
    let dir = std::env::temp_dir().join(format!("glint-surrogates-long-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let deep = dir.join("x".repeat(120)).join("y".repeat(120));
    std::fs::create_dir_all(&deep).unwrap();
    let (file, folder) = surrogate_names(&deep);
    assert!(deep.join(&file).as_os_str().encode_wide().count() > 260);
    assert_eq!(stat(&deep.join(&file)).map(|e| e.size), Some(4));
    let mut names: Vec<OsString> = read_dir(&deep).unwrap().into_iter().map(|e| e.name).collect();
    names.sort();
    assert_eq!(names, [file, folder]);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn link_targets_keep_their_names() {
    let dir = std::env::temp_dir().join(format!("glint-surrogates-link-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (_, folder) = surrogate_names(&dir);
    let target = dir.join(&folder);
    let mut trailing = target.clone().into_os_string();
    trailing.push(r"\");
    assert_eq!(normalize_path(Path::new(&trailing)).unwrap(), target);
    assert_eq!(normalize_path(Path::new(r"c:\")).unwrap(), Path::new(r"C:\"));
    let link = dir.join("link");
    let made = std::process::Command::new("cmd")
        .args([OsStr::new("/C"), OsStr::new("mklink"), OsStr::new("/J")])
        .args([&link, &target])
        .output()
        .unwrap();
    assert!(made.status.success(), "{made:?}");
    assert_eq!(link_target(&link), Some(target));
    // The listing tells the link from the folder.
    for entry in read_dir(&dir).unwrap().iter().filter(|entry| entry.dir) {
        let is_link = entry.attrs & glint_model::entries::attr::LINK != 0;
        assert_eq!(is_link, entry.name == "link", "{:?}", entry.name);
    }
    std::fs::remove_dir(&link).unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn variables_in_a_path_are_expanded_and_every_unit_kept() {
    let root = std::env::var("SystemRoot").expect("SystemRoot is set");
    let units = |text: &str| text.encode_utf16().collect::<Vec<u16>>();
    let path = OsString::from_wide(&[units(r"%SystemRoot%\a"), vec![0xD800], units("b %NOPE_NOT_SET%")].concat());
    let expanded = OsString::from_wide(&[units(&root), units(r"\a"), vec![0xD800], units("b %NOPE_NOT_SET%")].concat());
    assert_eq!(expand_vars_os(&path), expanded);
    assert_eq!(expand_vars_os(OsStr::new("100% done %%")), "100% done %%");
}

#[test]
fn a_lowered_key_keeps_every_unpaired_surrogate() {
    assert_eq!(lowercase(OsStr::new("\u{C9}T\u{C9}.TXT")), "\u{E9}t\u{E9}.txt");
    // A sigma at a word's end lowers to the final form, as str::to_lowercase lowers it.
    assert_eq!(
        lowercase(OsStr::new("\u{39F}\u{394}\u{39F}\u{3A3}")),
        "\u{3BF}\u{3B4}\u{3BF}\u{3C2}"
    );
    let upper = name_with("A\u{3A3}", 0xD800, "\u{3A3}B");
    assert_eq!(lowercase(&upper), name_with("a\u{3C2}", 0xD800, "\u{3C3}b"));
    assert_ne!(lowercase(&upper), lowercase(&name_with("A\u{3A3}", 0xDBFF, "\u{3A3}B")));
}

/// An empty folder for one test of [`real_paths`], with `surrogate_names`' two items in it.
fn lossy_scratch(test: &str) -> (PathBuf, OsString, OsString) {
    let dir = std::env::temp_dir().join(format!("glint-lossy-{test}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (file, folder) = surrogate_names(&dir);
    (dir, file, folder)
}

/// `name` as text, with U+FFFD for each unpaired surrogate, as ripgrep and JSON give it.
fn lossy_text(name: &OsStr) -> String {
    glint_model::paths::into_text(name)
}

#[test]
fn a_path_that_exists_is_its_own_real_path() {
    let (dir, file, _) = lossy_scratch("exists");
    std::fs::write(dir.join("plain.txt"), "").unwrap();
    assert_eq!(real_paths(&dir.join("plain.txt")), [dir.join("plain.txt")]);
    assert_eq!(real_paths(&dir.join(&file)), [dir.join(&file)]);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_name_given_with_u_fffd_finds_the_name_on_the_disk() {
    let (dir, file, folder) = lossy_scratch("one");
    assert_eq!(real_paths(&dir.join(lossy_text(&file))), [dir.join(&file)]);
    assert_eq!(real_paths(&dir.join(lossy_text(&folder))), [dir.join(&folder)]);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_folder_and_a_file_in_it_given_with_u_fffd_are_both_found() {
    let (dir, file, folder) = lossy_scratch("two");
    std::fs::write(dir.join(&folder).join(&file), "inside").unwrap();
    let given = dir.join(lossy_text(&folder)).join(lossy_text(&file));
    assert_eq!(real_paths(&given), [dir.join(&folder).join(&file)]);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_name_below_a_found_folder_is_kept_as_given() {
    let (dir, _, folder) = lossy_scratch("below");
    std::fs::write(dir.join(&folder).join("plain.txt"), "").unwrap();
    let given = dir.join(lossy_text(&folder)).join("plain.txt");
    assert_eq!(real_paths(&given), [dir.join(&folder).join("plain.txt")]);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn names_that_differ_only_in_an_unpaired_surrogate_are_all_found_in_order() {
    let (dir, file, _) = lossy_scratch("twins");
    let twin = name_with("a", 0xDBFF, "b.txt");
    std::fs::write(dir.join(&twin), "twin").unwrap();
    assert_eq!(lossy_text(&twin), lossy_text(&file));
    assert_eq!(
        real_paths(&dir.join(lossy_text(&file))),
        [dir.join(&file), dir.join(&twin)]
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_name_that_matches_nothing_finds_nothing() {
    let (dir, file, folder) = lossy_scratch("none");
    assert_eq!(real_paths(&dir.join("z\u{FFFD}.txt")), Vec::<PathBuf>::new());
    assert_eq!(
        real_paths(&dir.join("nowhere").join(lossy_text(&file))),
        Vec::<PathBuf>::new()
    );
    let below_nothing = dir.join("z\u{FFFD}").join(lossy_text(&folder));
    assert_eq!(real_paths(&below_nothing), Vec::<PathBuf>::new());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_name_that_holds_a_real_u_fffd_is_not_looked_up() {
    let (dir, _, _) = lossy_scratch("real");
    let (real, lookalike) = (OsString::from("r\u{FFFD}.txt"), name_with("r", 0xD800, ".txt"));
    std::fs::write(dir.join(&real), "real").unwrap();
    std::fs::write(dir.join(&lookalike), "lookalike").unwrap();
    assert_eq!(real_paths(&dir.join(&real)), [dir.join(&real)]);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn only_the_folders_of_names_with_u_fffd_are_listed() {
    let (dir, file, folder) = lossy_scratch("listed");
    std::fs::create_dir(dir.join(&folder).join("sub")).unwrap();
    std::fs::write(dir.join(&folder).join("sub").join(&file), "deep").unwrap();
    let resolved = |given: &Path| {
        let mut listed = Vec::new();
        let found = resolve(given, |folder| {
            listed.push(folder.to_path_buf());
            Ok(read_dir(folder)?.into_iter().map(|entry| entry.name).collect())
        });
        (found, listed)
    };
    let (found, listed) = resolved(&dir.join(lossy_text(&folder)).join("sub").join(lossy_text(&file)));
    assert_eq!(found, [dir.join(&folder).join("sub").join(&file)]);
    assert_eq!(listed, [dir.clone(), dir.join(&folder).join("sub")]);
    // Nothing is listed after a name that matches nothing.
    let (found, listed) = resolved(&dir.join("z\u{FFFD}").join(lossy_text(&file)));
    assert_eq!((found, listed), (Vec::new(), vec![dir.clone()]));
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Reading folders for real (FOLDERS=a;b), and a made-up one of 100,000 files when MAKE=1. Prints the best of 9.
#[test]
#[ignore = "times real folders, which FOLDERS names"]
fn read_dir_speed_on_real_folders() {
    let mut folders: Vec<String> = std::env::var("FOLDERS")
        .unwrap_or_default()
        .split(';')
        .filter(|f| !f.is_empty())
        .map(String::from)
        .collect();
    let made = std::env::temp_dir().join(format!("glint-100k-{}", std::process::id()));
    if std::env::var("MAKE").is_ok() {
        std::fs::create_dir_all(&made).unwrap();
        let started = Instant::now();
        for i in 0..100_000 {
            std::fs::File::create(made.join(format!("IMG_{i:06}_holiday.JPG"))).unwrap();
        }
        println!("made 100,000 files in {:.1} s", started.elapsed().as_secs_f64());
        folders.push(made.to_string_lossy().into_owned());
    }
    for folder in &folders {
        let mut best = f64::MAX;
        let mut count = 0;
        for run in 0..9 {
            let started = Instant::now();
            count = read_dir(Path::new(folder)).unwrap().len();
            let took = ms_since(started);
            if run == 0 {
                println!("{folder}: first read {took:.1} ms");
            }
            best = best.min(took);
        }
        println!("{folder} ({count} items): best of 9 {best:.1} ms");
    }
    if made.exists() {
        let _ = std::fs::remove_dir_all(&made);
    }
}

#[test]
fn a_folder_on_disk_is_counted_and_anything_else_is_left_to_its_listing() {
    let dir = std::env::temp_dir().join(format!("glint-count-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    std::fs::create_dir_all(dir.join(".git")).unwrap();
    std::fs::write(dir.join("a.txt"), "12345").unwrap();
    std::fs::write(dir.join("b.bin"), vec![0u8; 100]).unwrap();
    let counted = crate::host::async_runtime::block_on(count_dir(dir.to_string_lossy().into_owned())).unwrap();
    assert_eq!(
        counted,
        Some(DirCounts {
            folders: 2,
            files: 2,
            bytes: 105
        })
    );
    let missing = dir.join("nope").to_string_lossy().into_owned();
    assert_eq!(crate::host::async_runtime::block_on(count_dir(missing)).unwrap(), None);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn sorts_folders_first_in_natural_order() {
    assert_eq!(
        names(&["file10.txt", "File2.txt", "b/", "file1.txt", "A/", "file02.txt", "zeta"]),
        ["A", "b", "file1.txt", "File2.txt", "file02.txt", "file10.txt", "zeta"]
    );
}

/// The sort as it was: whole entries moved, each with its own key.
fn sort_by_whole_keys(entries: &mut Vec<Entry>) {
    let key = |name: &str| {
        if name.is_ascii() {
            natural_key(name)
        } else {
            natural_key(&name.to_lowercase())
        }
    };
    let mut keyed: Vec<(Vec<u8>, Entry)> = entries.drain(..).map(|e| (key(&e.name.to_string_lossy()), e)).collect();
    keyed.sort_unstable_by(|(ka, a), (kb, b)| {
        b.dir
            .cmp(&a.dir)
            .then_with(|| ka.cmp(kb))
            .then_with(|| a.name.cmp(&b.name))
    });
    entries.extend(keyed.into_iter().map(|(_, e)| e));
}

fn entry(name: String, dir: bool) -> Entry {
    Entry {
        name: name.into(),
        path: None,
        dir,
        size: 0,
        modified: 0,
        attrs: 0,
    }
}

/// Small and big (several threads) lists of names that differ only late, by digits, case or
/// accents, sort exactly as before.
#[test]
fn sorts_as_the_whole_key_sort_did() {
    let mut seed = 0x2545_f491_4f6c_dd1du64;
    let mut next = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    let parts = [
        "amd64_microsoft-windows-",
        "file",
        "File",
        "IMG_",
        "é",
        "z",
        "0",
        "007",
        "10",
        "9",
        ".",
        " ",
        "-",
        "a",
        "ß",
        "日本",
    ];
    for count in [0, 1, 7, 500, 25_000] {
        let names: Vec<Entry> = (0..count)
            .map(|_| {
                let name: String = (0..=(next() % 6))
                    .map(|_| parts[usize_from_u64(next() % parts.len() as u64)])
                    .collect();
                entry(name, next() % 5 == 0)
            })
            .collect();
        let (mut new, mut old) = (names.clone(), names);
        sort_entries(&mut new);
        sort_by_whole_keys(&mut old);
        let names = |list: &[Entry]| list.iter().map(|e| (e.dir, e.name.clone())).collect::<Vec<_>>();
        assert_eq!(names(&new), names(&old), "{count} names");
    }
}

/// The sort's time on real folders (FOLDERS=a;b), as it was and as it is.
#[test]
#[ignore = "times real folders, which FOLDERS names"]
fn sort_speed_on_real_folders() {
    for folder in std::env::var("FOLDERS").expect("FOLDERS").split(';') {
        let entries = read_dir(Path::new(folder)).unwrap();
        let time = |sort: &dyn Fn(&mut Vec<Entry>)| {
            let mut best = f64::MAX;
            for _ in 0..7 {
                let mut copy = entries.clone();
                let started = Instant::now();
                sort(&mut copy);
                best = best.min(ms_since(started));
            }
            best
        };
        let keys = time(&|list: &mut Vec<Entry>| {
            let mut buffer = Vec::new();
            for e in list.iter() {
                natural_key_into(&e.name.to_string_lossy(), &mut buffer);
            }
            std::hint::black_box(&buffer);
        });
        let moves = time(&|list: &mut Vec<Entry>| {
            let mut slots: Vec<Option<Entry>> = list.drain(..).map(Some).collect();
            list.extend(slots.iter_mut().rev().filter_map(Option::take));
        });
        println!(
            "{folder} ({} items): as it was {:.2} ms, now {:.2} ms (keys {keys:.2} ms, moving entries {moves:.2} ms)",
            entries.len(),
            time(&sort_by_whole_keys),
            time(&sort_entries)
        );
    }
}

#[test]
fn compares_digit_runs_as_numbers() {
    assert_eq!(natural_cmp("img9", "img10"), Ordering::Less);
    assert_eq!(natural_cmp("v1.10", "v1.9"), Ordering::Greater);
    assert_eq!(natural_cmp("a", "a1"), Ordering::Less);
    assert_eq!(
        natural_cmp("99999999999999999999999", "100000000000000000000000"),
        Ordering::Less
    );
    assert_eq!(natural_cmp("é", "z"), Ordering::Greater);
}

#[test]
fn sort_keys_order_like_natural_cmp() {
    let samples = [
        "", "a", "a1", "a01", "a1b", "a12", "a2", "a/", "a:", "a 1", "a-1", "a.1", "a_1", "file9", "file10", "file010",
        "v1.9", "v1.10", "0", "00", "000x", "9", "10", "1a", "x99y", "x100y", "é", "z", "~", "ab", "a1.txt", "a1-copy",
    ];
    for a in samples {
        for b in samples {
            assert_eq!(natural_key(a).cmp(&natural_key(b)), natural_cmp(a, b), "{a:?} vs {b:?}");
        }
    }
}

#[test]
fn expands_variables() {
    let root = std::env::var("SystemRoot").expect("SystemRoot is set");
    assert_eq!(expand_vars("%SystemRoot%\\a"), format!("{root}\\a"));
    assert_eq!(expand_vars("%NOPE_NOT_SET%\\a%"), "%NOPE_NOT_SET%\\a%");
    assert_eq!(expand_vars("100% done"), "100% done");
}

/// A stick that was out made everything on it gone: the basket, and the step that Ctrl+Z takes back.
#[test]
fn what_is_on_a_drive_that_isnt_there_isnt_gone() {
    let (dir, file, _) = lossy_scratch("gone");
    let (there, deleted) = (dir.join(file), dir.join("deleted.txt"));
    let no_drive = ('A'..='Z')
        .map(|letter| PathBuf::from(format!(r"{letter}:\")))
        .find(|drive| drive_type(drive) == DriveType::NoRoot)
        .expect("a letter that no drive has");
    let paths = vec![there, deleted.clone(), no_drive.join("a.txt"), no_drive];
    assert_eq!(gone(paths), [deleted]);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn what_is_in_a_folder_among_the_paths_goes_along_with_it() {
    let scratch = Scratch::new("outermost");
    let paths = |names: &[&str]| -> Vec<PathBuf> { names.iter().map(|name| scratch.path().join(name)).collect() };
    let some = [r"docs\2025\a.txt", "Docs", r"docs\b.txt", "docs 2", r"other\c.txt"];
    assert_eq!(outermost(paths(&some)), paths(&["Docs", "docs 2", r"other\c.txt"]));
    // A drive itself doesn't go, and a link goes without what is where it points.
    let drive = scratch.path().ancestors().last().expect("a drive").to_path_buf();
    let on_it = vec![drive.join("a"), drive];
    assert_eq!(outermost(on_it.clone()), on_it);
    for folder in ["real", "docs"] {
        std::fs::create_dir(scratch.path().join(folder)).unwrap();
    }
    for link in ["link", r"docs\link"] {
        glint_win::files::make_junction(&scratch.path().join(link), &scratch.path().join("real")).unwrap();
    }
    let through = paths(&["link", r"link\in it", "docs", r"docs\link\in it"]);
    assert_eq!(outermost(through.clone()), through);
}

#[test]
fn normalizes_paths() {
    assert_eq!(normalize("c:").unwrap(), "C:\\");
    assert_eq!(normalize(" \"C:/Windows/\" ").unwrap(), "C:\\Windows");
    assert_eq!(normalize("C:\\Windows\\System32\\..").unwrap(), "C:\\Windows");
    assert_eq!(normalize("C:\\").unwrap(), "C:\\");
    assert!(matches!(normalize("  "), Err(Error::NoFolder)));
    assert!(matches!(normalize_exact("  "), Err(Error::NoFolder)));
    assert_eq!(normalize("C:\\Windows. ").unwrap(), "C:\\Windows");
    assert_eq!(normalize_exact("c:/Windows. /").unwrap(), "C:\\Windows. ");
    let shadow = r"\\?\GLOBALROOT\Device\HarddiskVolumeShadowCopy3\";
    assert_eq!(normalize(shadow).unwrap(), shadow);
    assert_eq!(normalize(shadow.trim_end_matches('\\')).unwrap(), shadow);
    assert_eq!(
        normalize(&format!("{shadow}Users\\")).unwrap(),
        format!("{shadow}Users")
    );
}

/// Each opens as itself, beside a folder that Windows would open in its place.
#[test]
fn a_folder_whose_name_ends_in_a_space_or_a_dot_opens() {
    let dir = archive::extract::testing::Scratch::new("exact");
    let top = dir.to_string_lossy().into_owned();
    std::fs::create_dir(dir.join("foo")).unwrap();
    let resolve = |path: &str| {
        let found = crate::host::async_runtime::block_on(resolve_path(path.to_owned())).unwrap();
        assert!(found.dir);
        found.path
    };
    for name in ["foo ", "foo."] {
        let path = format!("{top}\\{name}");
        assert_eq!(
            resolve(&path),
            format!("{top}\\foo"),
            "not there yet, so as Windows reads it"
        );
        let on_disk = PathBuf::from(format!(r"\\?\{path}"));
        std::fs::create_dir_all(on_disk.join("sub")).unwrap();
        std::fs::write(on_disk.join("in.txt"), name).unwrap();
        let Ok(Listing::Folder {
            path: listed, entries, ..
        }) = read_listing(&path)
        else {
            panic!("{name:?} is listed");
        };
        assert_eq!(listed, path);
        let names: Vec<_> = entries.iter().map(|entry| entry.name.to_str().unwrap()).collect();
        assert_eq!(names, ["sub", "in.txt"]);
        assert_eq!(resolve(&path), path);
        assert_eq!(resolve(&format!("\"{path}\"")), path);
        assert!(folder_modified(&path).is_ok());
        assert_eq!(stat(&Path::new(&path).join("in.txt")).map(|found| found.size), Some(4));
        std::fs::remove_dir_all(on_disk).unwrap();
        assert!(read_listing(&path).is_err(), "gone, though the other folder is there");
    }
}

/// A path that leads nowhere is not offered. One on another computer is, and no server is asked about it: this one's
/// name can't exist.
#[test]
fn a_copied_path_is_offered_when_something_is_there() {
    let peek = |path: &str| crate::host::async_runtime::block_on(peek_path(path.to_owned()));
    let dir = archive::extract::testing::Scratch::new("peek");
    std::fs::write(dir.join("a.txt"), "a").unwrap();
    std::fs::write(dir.join("pack.zip"), "not read").unwrap();
    let folder = dir.to_string_lossy().into_owned();
    assert_eq!(peek(&folder), Some(folder.clone()));
    assert_eq!(peek(&format!("{folder}\\")), Some(folder.clone()), "as Glint opens it");
    for there in ["a.txt", "pack.zip", "pack.zip\\inner\\b.txt"] {
        let path = format!("{folder}\\{there}");
        assert_eq!(peek(&path), Some(path.clone()));
    }
    for missing in ["b.txt", "a.txt\\b.txt", "missing.zip\\b.txt"] {
        assert_eq!(peek(&format!("{folder}\\{missing}")), None, "{missing}");
    }
    let unused = ('D'..='Z')
        .map(|letter| format!("{letter}:\\"))
        .find(|root| drive_type(Path::new(root)) == DriveType::NoRoot);
    if let Some(root) = unused {
        assert_eq!(peek(&root), None);
    }
    let share = r"\\no such server.invalid\share";
    assert_eq!(peek(share).as_deref(), Some(share));
}

#[test]
fn a_server_on_its_own_opens_as_what_it_shares() {
    use crate::host::async_runtime::block_on;
    // Windows has no item at `\\server`, so the address opens and the listing says what is wrong with it.
    let opened = block_on(resolve_path(r"\\no such server.invalid\".into())).unwrap();
    assert_eq!((opened.path.as_str(), opened.dir), (r"\\no such server.invalid", true));
    // This PC's own shares (where its Server service runs): folders, the administrative ones hidden.
    if let Ok(shares) = shares("localhost") {
        assert!(
            shares
                .iter()
                .all(|s| s.dir && (s.attrs & 0x2 != 0) == s.name.to_string_lossy().ends_with('$')),
            "{:?}",
            shares.iter().map(|s| &s.name).collect::<Vec<_>>()
        );
        // The sidebar's tree has them too, the administrative ones only with hidden folders.
        let tree = |hidden| block_on(list_subfolders(r"\\localhost".into(), hidden)).unwrap();
        assert_eq!(tree(true).len(), shares.len());
        assert!(
            tree(false).iter().all(|s| !s.name.to_string_lossy().ends_with('$')),
            "{:?}",
            tree(false)
        );
    }
}

#[test]
fn decodes_text_previews() {
    assert_eq!(decode_text(b"\xEF\xBB\xBFhi", false).text, "hi");
    assert_eq!(decode_text(b"\xFF\xFEh\0i\0", false).text, "hi");
    assert!(decode_text(b"MZ\0\0\x03", false).binary);
}

#[test]
fn lists_subfolders_for_the_tree() {
    let dir = std::env::temp_dir().join(format!("glint-tree-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("b").join("inner")).unwrap();
    std::fs::create_dir_all(dir.join("a")).unwrap();
    std::fs::create_dir_all(dir.join("10")).unwrap();
    std::fs::create_dir_all(dir.join("9")).unwrap();
    std::fs::write(dir.join("file.txt"), "x").unwrap();
    std::fs::write(dir.join("a").join("only a file.txt"), "x").unwrap();
    let listed =
        crate::host::async_runtime::block_on(list_subfolders(dir.to_string_lossy().into_owned(), false)).unwrap();
    let names: Vec<(&str, Option<bool>)> = listed.iter().map(|s| (s.name.to_str().unwrap(), s.children)).collect();
    assert_eq!(
        names,
        [
            ("9", Some(false)),
            ("10", Some(false)),
            ("a", Some(false)),
            ("b", Some(true))
        ]
    );
    assert_eq!(has_subfolder(&dir.join("missing"), false), None);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn lists_and_stats_a_folder() {
    let dir = std::env::temp_dir().join(format!("glint-fsx-test-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    std::fs::write(dir.join("a.txt"), b"hello").unwrap();
    let mut entries = read_dir(&dir).unwrap();
    sort_entries(&mut entries);
    assert_eq!(
        entries
            .iter()
            .map(|e| (e.name.to_str().unwrap(), e.dir, e.size))
            .collect::<Vec<_>>(),
        [("sub", true, 0), ("a.txt", false, 5)]
    );
    assert!(entries[1].modified > 1_600_000_000_000);
    let file = entry_for_path(&dir.join("a.txt"), false);
    assert_eq!((file.name.to_str().unwrap(), file.size, file.dir), ("a.txt", 5, false));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_fingerprint_stays_through_moves_and_tells_a_changed_file_and_another_folder() {
    let dir = std::env::temp_dir().join(format!("glint-fingerprint-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (folder, file) = (dir.join("folder"), dir.join("file.txt"));
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(&file, "as it was").unwrap();
    let before = (fingerprint(&folder), fingerprint(&file));
    assert!(before.0.is_some() && before.1.is_some());

    // The file goes into the folder and out again, and the folder has another name for a while.
    std::fs::rename(&file, folder.join("file.txt")).unwrap();
    assert_eq!(fingerprint(&folder.join("file.txt")), before.1);
    std::fs::rename(&folder, dir.join("other")).unwrap();
    std::fs::rename(dir.join("other"), &folder).unwrap();
    std::fs::rename(folder.join("file.txt"), &file).unwrap();
    assert_eq!((fingerprint(&folder), fingerprint(&file)), before);

    std::fs::write(&file, "as it is now").unwrap();
    std::fs::remove_dir(&folder).unwrap();
    // Windows' clock goes on in steps of up to 16 ms.
    std::thread::sleep(std::time::Duration::from_millis(50));
    std::fs::create_dir(&folder).unwrap();
    assert_ne!(fingerprint(&file), before.1);
    assert_ne!(fingerprint(&folder), before.0);
    assert_eq!(fingerprint(&dir.join("gone")), None);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_start_of_a_folder_is_read_without_the_rest() {
    let dir = std::env::temp_dir().join(format!("glint-some-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    for n in 0..20 {
        std::fs::write(dir.join(format!("{n:02}.jpg")), "x").unwrap();
    }
    let some = read_some(&dir, 5).unwrap();
    assert_eq!(some.len(), 5, "the two names that every folder has aren't counted");
    let all = read_some(&dir, 1000).unwrap();
    assert_eq!(all.len(), 21);
    assert_eq!(all.len(), read_dir(&dir).unwrap().len());
    assert!(some.iter().zip(&all).all(|(a, b)| a.name == b.name));
    assert!(read_some(&dir.join("gone"), 5).is_err());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_new_entry_is_the_folder_or_empty_file_asked_for_numbered_when_taken() {
    let dir = std::env::temp_dir().join(format!("glint-new-entry-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let parent = dir.to_string_lossy().into_owned();
    let create = |name: &str, item| {
        crate::host::async_runtime::block_on(create_entry(parent.clone(), name.to_string(), item)).unwrap()
    };
    let folder = create("New folder", NewItem::Folder);
    let again = create("New folder", NewItem::Folder);
    let file = create("New text.txt", NewItem::File);
    assert!(Path::new(&folder).is_dir() && Path::new(&again).is_dir());
    assert_eq!(Path::new(&again), dir.join("New folder (2)"));
    assert_eq!(
        std::fs::metadata(&file).map(|m| (m.is_file(), m.len())).unwrap(),
        (true, 0)
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_taken_name_is_numbered_before_a_files_extension_and_after_a_folders_whole_name() {
    let name = |text: &str, item, n| numbered(text, item, n).into_string().unwrap();
    assert_eq!(name("notes.txt", NewItem::File, 1), "notes.txt");
    assert_eq!(name("notes.txt", NewItem::File, 2), "notes (2).txt");
    assert_eq!(name("v1.2", NewItem::Folder, 2), "v1.2 (2)");
    assert_eq!(name("New folder", NewItem::Folder, 3), "New folder (3)");
    // A name's first character starts no extension, and a name without one is numbered at its end.
    assert_eq!(name(".gitignore", NewItem::File, 2), ".gitignore (2)");
    assert_eq!(name("README", NewItem::File, 2), "README (2)");
    let small = before_extension(OsStr::new("photo.jpg"), "-small");
    assert_eq!(small.to_str(), Some("photo-small.jpg"));
}

/// `describe` and `file_error` read the kind and code of a failed call, so an error from Windows keeps its code, even
/// one that isn't a Win32 error.
#[test]
fn a_file_that_could_not_be_read_is_told_in_words_where_there_are_some() {
    let of = |code| why_unread(&io::Error::from_raw_os_error(code));
    // ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND.
    for code in [2, 3] {
        assert_eq!(of(code).as_deref(), Some("This file doesn't exist (anymore)."));
    }
    assert_eq!(of(5).as_deref(), Some("You don't have permission to read this file."));
    // ERROR_SHARING_VIOLATION, ERROR_LOCK_VIOLATION.
    for code in [32, 33] {
        assert_eq!(
            of(code).as_deref(),
            Some("Another app is using this file, so it can't be read right now.")
        );
    }
    // ERROR_CRC: Windows' own words say it, where there are no better.
    assert_eq!(of(23), None);
    let crc = io::Error::from_raw_os_error(23);
    assert_eq!(file_error(&crc), words(&crc));
}

/// Bug: a full disk was told as "There is not enough space on the disk. (os error 112)", in every language.
#[test]
fn windows_errors_are_said_without_their_number() {
    // ERROR_CRC, ERROR_SHARING_VIOLATION, ERROR_DISK_FULL, and E_ACCESSDENIED, which has no number of the old kind.
    for code in [23, 32, 112, 0x8007_0005_u32.cast_signed()] {
        let error = io::Error::from_raw_os_error(code);
        let said = words(&error);
        assert!(error.to_string().starts_with(&said), "{said} for {error}");
        assert!(!said.is_empty() && !said.contains("os error"), "{said}");
    }
    assert_eq!(words(&io::Error::other("no code")), "no code");
}

#[test]
fn a_failed_call_keeps_the_code_windows_gave() {
    use windows::Win32::Foundation::{E_FAIL, ERROR_PATH_NOT_FOUND};
    let missing = std::env::temp_dir().join("glint-no-such-folder").join("deeper");
    let error = read_dir(&missing).expect_err("a missing folder can't be listed");
    assert_eq!(error.kind(), io::ErrorKind::NotFound);
    assert_eq!(error.raw_os_error(), Some(ERROR_PATH_NOT_FOUND.0.cast_signed()));
    let other = io::Error::from(windows::core::Error::from(E_FAIL));
    assert_eq!(other.raw_os_error(), Some(E_FAIL.0));
}

#[test]
fn a_folder_is_handed_over_as_it_was_read() {
    let dir = std::env::temp_dir().join(format!("glint-listing-test-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    std::fs::write(dir.join("b.txt"), b"hello").unwrap();
    std::fs::write(dir.join("a10.txt"), b"x").unwrap();
    std::fs::write(dir.join("a2.txt"), b"xy").unwrap();
    let path = dir.to_str().unwrap().to_string();
    let Ok(Listing::Folder {
        path: listed,
        entries,
        from_index,
        archive,
        ..
    }) = read_listing(&path)
    else {
        panic!("a folder on disk comes as its entries");
    };
    assert_eq!(listed, normalize(&path).unwrap());
    assert!(!from_index && archive.is_none());
    // Sorted as the list shows them: folders first, then natural order.
    assert_eq!(
        entries.iter().map(|e| e.name.to_str().unwrap()).collect::<Vec<_>>(),
        ["sub", "a2.txt", "a10.txt", "b.txt"]
    );
    // A folder that isn't there is an error that says so, and that it's gone.
    let missing = read_listing(&dir.join("missing").to_string_lossy());
    assert!(matches!(missing, Err(ref e) if e.kind == ListKind::Gone && !e.message.is_empty()));
    let below = read_listing(&dir.join("missing").join("below").to_string_lossy());
    assert!(matches!(below, Err(ref e) if e.kind == ListKind::Gone), "{below:?}");
    // A file where the folder was isn't a folder that's gone.
    let file = read_listing(&dir.join("b.txt").to_string_lossy());
    assert!(matches!(file, Err(ref e) if e.kind == ListKind::Other), "{file:?}");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn an_archive_that_couldnt_be_read_says_what_its_listing_calls_for() {
    use archive::Failure;
    let kind = |failure: Failure| ListError::of_archive(r"C:\a.7z", &failure).kind;
    assert_eq!(kind(Failure::Cancelled), ListKind::Cancelled);
    for wanted in [
        Failure::Encrypted,
        Failure::EncryptedList(String::new()),
        Failure::WrongPassword(String::new()),
    ] {
        assert!(Error::InArchive(wanted.clone()).wants_password(), "{wanted:?}");
        assert_eq!(kind(wanted), ListKind::Password);
    }
    assert_eq!(kind(Failure::NoSevenZip), ListKind::NoSevenZip);
    assert_eq!(kind(Failure::NotFound), ListKind::Gone);
    assert_eq!(kind(Failure::NotAFolder), ListKind::Other);
    // The failure's kind decides, not its words.
    let worded = || Failure::from(io::Error::other("password-protected"));
    assert_eq!(kind(worded()), ListKind::Other);
    assert!(!Error::InArchive(worded()).wants_password());
    assert!(!Error::NoFolder.wants_password());
}

/// Bug: a drive that was slow to answer once, such as a disk that had to start first, had no name and no size until the
/// drives were listed for another reason.
#[test]
fn a_drive_whose_lookup_is_still_out_is_not_asked_again_and_is_told_of_once_it_answers() {
    use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
    use std::sync::{Arc, Mutex, mpsc};
    use std::time::Duration;
    const SOON: Duration = Duration::from_secs(30);
    // Static, as `ask_each` wants what outlives the drives' threads.
    static ASKED: Asked<char, Drive> = Asked::new();

    let asks = Arc::new(AtomicU64::new(0));
    let (let_go, held) = mpsc::channel::<()>();
    let held = Arc::new(Mutex::new(held));
    let info = move |&letter: &char, so_far: &dyn Fn(&Drive)| {
        let mut drive = Drive {
            path: format!("{letter}:\\"),
            label: String::new(),
            kind: DriveKind::Fixed,
            fs: String::new(),
            total: 1,
            free: 0,
        };
        // Its free space says which question of Z's this is. Its answer waits until the test lets go.
        if letter == 'Z' {
            so_far(&drive);
            drive.free = asks.fetch_add(1, SeqCst) + 1;
            let _ = held.lock().unwrap().recv();
        }
        drive
    };
    let (tell, told) = mpsc::channel();
    let late = move |drive: Drive| tell.send(drive.free).unwrap();
    let list = |letters: &[char]| {
        let drives = ask_each(letters, &ASKED, info.clone(), &late, WAITS);
        let known = |at: usize| Some(drives.get(at)?.as_ref().expect("what the drive said"));
        assert_eq!(known(0).map(|drive| drive.kind), Some(DriveKind::Fixed));
        known(1).map(|drive| (drive.kind, drive.free))
    };
    let both = ['C', 'Z'];
    // What kind of drive it is is known before its disk has started.
    assert_eq!(list(&both), Some((DriveKind::Fixed, 0)));
    let asked = Instant::now();
    assert_eq!(list(&both), Some((DriveKind::Fixed, 0)));
    assert!(
        asked.elapsed() < Duration::from_millis(500),
        "nobody waits for it twice"
    );

    let_go.send(()).unwrap();
    // Both lists went out without it, and it was asked once.
    assert_eq!((told.recv_timeout(SOON), told.recv_timeout(SOON)), (Ok(1), Ok(1)));
    // Slow again. It is known by now, and what changed since is told all the same.
    assert_eq!(list(&both), Some((DriveKind::Fixed, 1)));
    let_go.send(()).unwrap();
    assert_eq!(told.recv_timeout(SOON), Ok(2));

    // It is taken out before it has answered, and another drive gets its letter: the answer isn't that one's.
    assert_eq!(list(&both), Some((DriveKind::Fixed, 2)));
    assert_eq!(list(&['C']), None);
    assert_eq!(list(&both), Some((DriveKind::Fixed, 0)));
    let_go.send(()).unwrap();
    let_go.send(()).unwrap();
    assert_eq!(told.recv_timeout(SOON), Ok(4));
    assert_eq!(told.try_recv(), Err(mpsc::TryRecvError::Empty));
}

/// Bug (issue #141): only what has a drive letter was looked for, which a phone hasn't.
#[test]
fn a_phone_is_among_the_drives() {
    use glint_win::shell::device::stage::StagedDevice;
    let folder = Scratch::new("phone among the drives");
    let _phone = StagedDevice::plug_in("Pixel 8", folder.path());
    let (tell, told) = std::sync::mpsc::channel();
    let found = devices(&move |late: Late| tell.send(late).unwrap());
    // Other tests plug in their own. What Windows is slow to find comes later.
    let come = std::iter::from_fn(|| told.recv_timeout(std::time::Duration::from_secs(30)).ok());
    let come = come.flat_map(|late| match late {
        Late::Drive(drive) => vec![drive],
        Late::Devices(devices) => devices,
    });
    let phone = found.into_iter().chain(come).find(|drive| drive.label == "Pixel 8");
    let phone = phone.map(|drive| (drive.path, drive.kind));
    assert_eq!(phone, Some((r"shell:Devices\Pixel 8".to_owned(), DriveKind::Device)));
}

/// Bug: Glint lists the drives when it starts and again when it then shows This PC. The second list had each drive that the
/// first was still asking without its name and size, and it is the one that stays.
#[test]
fn a_list_waits_for_the_drives_that_another_one_is_asking() {
    use std::sync::{Arc, Mutex, mpsc};

    // Tried again where the PC was so busy that the time a list waits was over before the drive answered.
    for _ in 0..20 {
        let asked: &'static Asked<char, Drive> = Box::leak(Box::new(Asked::new()));
        let (tell, told) = mpsc::channel();
        let (let_go, held) = mpsc::channel::<()>();
        let held = Arc::new(Mutex::new(held));
        let info = move |&letter: &char, _: &dyn Fn(&Drive)| {
            tell.send(letter).unwrap();
            // Z answers when the test lets it go.
            if letter == 'Z' {
                let _ = held.lock().unwrap().recv();
            }
            Drive {
                path: format!("{letter}:\\"),
                label: String::new(),
                kind: DriveKind::Fixed,
                fs: String::new(),
                total: 0,
                free: 0,
            }
        };
        let list = |letters: &'static [char]| {
            let info = info.clone();
            std::thread::spawn(move || ask_each(letters, asked, info, &|_| {}, WAITS))
        };
        let began = Instant::now();
        let first = list(&['Z']);
        assert_eq!(told.recv(), Ok('Z'));
        let second = list(&['Y', 'Z']);
        assert_eq!(told.recv(), Ok('Y'));
        let_go.send(()).unwrap();
        let known = |list: Vec<Option<Drive>>| list.iter().all(Option::is_some);
        let both = (known(first.join().unwrap()), known(second.join().unwrap()));
        if began.elapsed() < WAITS {
            assert_eq!(both, (true, true));
            return;
        }
    }
    panic!("the PC was too busy to tell");
}

/// A phone is plugged in while Windows is still looking for those that were there before.
#[test]
fn a_list_that_wants_the_phones_while_they_are_looked_for_has_them_looked_for_again() {
    use std::sync::{Arc, Mutex, mpsc};
    use std::time::Duration;

    let asked: &'static Asked<(), usize> = Box::leak(Box::new(Asked::again_for_each()));
    let (looks, looking) = mpsc::channel();
    let (go_on, held) = mpsc::channel::<usize>();
    let held = Arc::new(Mutex::new(held));
    let look = move |(): &(), _: &dyn Fn(&usize)| {
        looks.send(()).unwrap();
        held.lock().unwrap().recv().unwrap()
    };
    let (tell, told) = mpsc::channel();
    let list = || {
        let (tell, look) = (tell.clone(), look.clone());
        ask_each(
            &[()],
            asked,
            look,
            &move |found| tell.send(found).unwrap(),
            Duration::ZERO,
        )
    };
    assert_eq!(list(), [None]);
    looking.recv().unwrap();
    assert_eq!(list(), [None]);
    // The first look has none of them, and the one that begins now has the new one.
    go_on.send(0).unwrap();
    looking.recv().unwrap();
    go_on.send(1).unwrap();
    assert_eq!([told.recv(), told.recv()], [Ok(1), Ok(1)]);
}

/// Glint's words for a file or folder it couldn't find, read or name are in the interface's language. Windows' words
/// go in as it gives them.
#[test]
fn what_went_wrong_with_a_file_or_folder_is_said_in_the_interfaces_language() {
    use glint_model::i18n::{Language, speaking};
    let kinds = [io::ErrorKind::NotFound, io::ErrorKind::PermissionDenied];
    let said = speaking(Language::Pseudo, || {
        let mut said = [
            Error::NoFolder,
            Error::NotFound(r"C:\nope".into()),
            Error::Archive {
                path: r"C:\a.zip".into(),
                error: archive::Failure::NotFound,
            },
            Error::ReadOnlyArchive,
            Error::OnlyOnServer("nas".into()),
            Error::BadName,
            Error::NoFreeName,
            Error::File(io::Error::from_raw_os_error(32)),
        ]
        .map(|error| error.to_string())
        .to_vec();
        said.extend(kinds.map(|kind| Error::Folder(io::Error::from(kind)).to_string()));
        said.extend(kinds.map(|kind| Error::File(io::Error::from(kind)).to_string()));
        said
    });
    for text in said {
        assert!(text.starts_with('[') && text.ends_with(']'), "{text}");
    }
    let windows = io::Error::other("The disk is full.");
    assert_eq!(
        speaking(Language::Pseudo, || Error::File(windows).to_string()),
        "The disk is full."
    );
    assert_eq!(speaking(Language::Pseudo, || Error::Cancelled.to_string()), "cancelled");
}
