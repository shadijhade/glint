#![expect(clippy::disallowed_methods, reason = "tests check their own paths as text")]
use super::*;
use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use windows::Win32::Foundation::GENERIC_READ;

pub(crate) fn v3(usn: i64, file: u128, parent: u128, reason: u32, name: &str) -> Vec<u8> {
    v3_wide(usn, file, parent, reason, &name.encode_utf16().collect::<Vec<_>>())
}

/// A version 3 record whose name is `name`, which may hold unpaired surrogates.
fn v3_wide(usn: i64, file: u128, parent: u128, reason: u32, name: &[u16]) -> Vec<u8> {
    let units: Vec<u8> = name.iter().copied().flat_map(u16::to_le_bytes).collect();
    let len = (76 + units.len()).div_ceil(8) * 8;
    let mut r = vec![0u8; len];
    r[0..4].copy_from_slice(&u32::try_from(len).unwrap().to_le_bytes());
    r[4..6].copy_from_slice(&3u16.to_le_bytes());
    r[8..24].copy_from_slice(&file.to_le_bytes());
    r[24..40].copy_from_slice(&parent.to_le_bytes());
    r[40..48].copy_from_slice(&usn.to_le_bytes());
    r[56..60].copy_from_slice(&reason.to_le_bytes());
    r[68..72].copy_from_slice(&0x20u32.to_le_bytes());
    r[72..74].copy_from_slice(&u16::try_from(units.len()).unwrap().to_le_bytes());
    r[74..76].copy_from_slice(&76u16.to_le_bytes());
    r[76..76 + units.len()].copy_from_slice(&units);
    r
}

/// A file's record gives its folder and name; a record of another version or cut short gives none, and a handle
/// the call doesn't work on fails, so `record_state` leaves the record as it is rather than guess.
#[test]
fn a_files_place_comes_from_its_own_record_and_fails_rather_than_guess() {
    let record = v3(1, 7, 42, 0, "naïve.txt");
    assert_eq!(usn_place(&record), Some((42, Wtf8Buf::from("naïve.txt"))));
    let mut v2 = record.clone();
    v2[4] = 2;
    assert_eq!(usn_place(&v2), None);
    assert_eq!(usn_place(&record[..80]), None, "a name past the end");
    let nul = SyncHandle::open("NUL", GENERIC_READ.0, 0).unwrap();
    assert!(place_of(&nul, &mut Ids::with_root(1)).is_err());
}

/// A name that isn't valid UTF-16 comes from a listing, the journal and a file's own record as it is, and only
/// a name that one entry can have is opened to check a hard link.
#[test]
fn names_that_arent_valid_unicode_are_kept() {
    let units = [u16::from(b'a'), 0xD800, u16::from(b'b')];
    let name = Wtf8Buf::from_wide(&units);
    assert_eq!(usn_place(&v3_wide(1, 7, 42, 0, &units)), Some((42, name.clone())));

    let mut page = 1i64.to_le_bytes().to_vec();
    page.extend(v3_wide(2, 7, 1, crate::usn::REASON_FILE_CREATE, &units));
    let mut ids = Ids::with_root(1);
    let len = page.len();
    translate_page(&mut page, len, &mut ids);
    let file = ids.number(7);
    assert_eq!(ids.names.get(&file), Some(&(ROOT, name.clone())));

    let mut raw = vec![0u8; 256];
    raw[60..64].copy_from_slice(&6u32.to_le_bytes());
    for (i, unit) in units.iter().enumerate() {
        raw[ENTRY_NAME + 2 * i..ENTRY_NAME + 2 * i + 2].copy_from_slice(&unit.to_le_bytes());
    }
    let (mut found, mut subfolders) = (Vec::new(), Vec::new());
    entries(&raw, 1, &mut found, &mut subfolders);
    assert_eq!(found.iter().map(|f| &f.name).collect::<Vec<_>>(), [&name]);

    assert!(is_entry_name(&name) && is_entry_name(&"a.txt".into()));
    for name in ["", ".", "..", "a/b", "a\\b", "a:stream"] {
        assert!(!is_entry_name(&name.into()), "{name}");
    }
}

/// On a real folder, such a name is listed, read from the file's own record and opened as itself to check the
/// name a hard link change gave.
#[test]
fn a_name_that_isnt_valid_unicode_is_read_from_the_disk_as_it_is() {
    // NTFS supports the same calls as ReFS, so this reads a temporary folder.
    let dir = std::env::temp_dir().join(format!("shadui-index-refs-wtf8-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let units = [u16::from(b'a'), 0xD800, u16::from(b'b')];
    fs::write(dir.join(OsString::from_wide(&units)), b"1").unwrap();
    let path = fs::canonicalize(&dir).unwrap().to_string_lossy().into_owned();
    let folder = open_dir(&path).unwrap();
    let root = id_of(&folder).unwrap();
    let (mut found, mut subfolders) = (Vec::new(), Vec::new());
    list(&folder, root, &mut found, &mut subfolders).unwrap();
    let name = Wtf8Buf::from_wide(&units);
    assert_eq!(found.iter().map(|f| &f.name).collect::<Vec<_>>(), [&name]);

    let mut ids = Ids::with_root(root);
    let file = ids.number(found[0].id);
    let in_root = (make_ref(ROOT, ROOT_SEQ), name.clone());
    let state = record_state(&folder, &mut ids, file).unwrap().unwrap();
    assert_eq!(state.names, std::slice::from_ref(&in_root));

    let mut page = 1i64.to_le_bytes().to_vec();
    let reason = crate::usn::REASON_HARD_LINK_CHANGE | crate::usn::REASON_CLOSE;
    page.extend(v3_wide(2, found[0].id, root, reason, &units));
    let len = page.len();
    translate_page(&mut page, len, &mut ids);
    // Asked only when the journal's name doesn't open as the file.
    let fails: fn(&SyncHandle, &mut Ids) -> io::Result<(u32, Wtf8Buf)> = |_, _| Err(io::ErrorKind::Other.into());
    let state = state_with(&folder, &mut ids, file, fails).unwrap().unwrap();
    assert_eq!(state.names, [in_root]);
    drop(folder);
    fs::remove_dir_all(&dir).unwrap();
}

/// A log names a record by its file id, as `fsutil file queryfileid` prints it, so the file can be found.
#[test]
fn a_record_is_named_by_its_file_id() {
    let mut ids = Ids::with_root(5);
    let number = ids.number(0x000a_0000_0000_0a8c);
    assert_eq!(ids.label(number), "file id 0x0000000000000000000a000000000a8c");
    assert_eq!(ids.label(ROOT), "file id 0x00000000000000000000000000000005");
    assert_eq!(ids.label(number + 1), format!("record {}", number + 1));
}

/// A file whose folder can't be read fails, so the engine leaves its record as it is rather than take it out of
/// its folder; one the journal named isn't asked about.
#[test]
fn a_file_whose_folder_cant_be_read_fails_rather_than_lose_its_name() {
    let dir = std::env::temp_dir().join(format!("shadui-index-refs-unplaced-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("f.txt"), b"x").unwrap();
    let path = fs::canonicalize(&dir).unwrap().to_string_lossy().into_owned();
    let folder = open_dir(&path).unwrap();
    let root = id_of(&folder).unwrap();
    let (mut found, mut subfolders) = (Vec::new(), Vec::new());
    list(&folder, root, &mut found, &mut subfolders).unwrap();

    let mut ids = Ids::with_root(root);
    let file = ids.number(found[0].id);
    let fails: fn(&SyncHandle, &mut Ids) -> io::Result<(u32, Wtf8Buf)> = |_, _| Err(io::ErrorKind::Other.into());
    let failed = state_with(&folder, &mut ids, file, fails).map(drop);
    assert_eq!(failed.unwrap_err().kind(), io::ErrorKind::Other);
    ids.names.insert(file, (ROOT, "f.txt".into()));
    let state = state_with(&folder, &mut ids, file, fails).unwrap().unwrap();
    assert_eq!(state.names, [(make_ref(ROOT, ROOT_SEQ), Wtf8Buf::from("f.txt"))]);
    drop(folder);
    fs::remove_dir_all(&dir).unwrap();
}

/// The journal's record of a hard link change names the link given or the one taken away: a name given is kept
/// without asking the file system, and a name taken away gives way to one the file still has, however many it has.
#[test]
fn a_hard_link_change_keeps_a_name_the_file_has() {
    let dir = std::env::temp_dir().join(format!("shadui-index-refs-links-{}", std::process::id()));
    let [one, two, three] = [("a", "one.txt"), ("b", "twö.txt"), ("c", "three.txt")].map(|(folder, name)| {
        fs::create_dir_all(dir.join(folder)).unwrap();
        dir.join(folder).join(name)
    });
    fs::write(&one, b"12").unwrap();
    let path = fs::canonicalize(&dir).unwrap().to_string_lossy().into_owned();
    let folder = open_dir(&path).unwrap();
    let root = id_of(&folder).unwrap();
    let (mut found, mut subfolders) = (Vec::new(), Vec::new());
    list(&folder, root, &mut found, &mut subfolders).unwrap();
    let [a_id, b_id, c_id] = ["a", "b", "c"].map(|name| found.iter().find(|f| f.name == name).unwrap().id);
    let (mut in_a, mut deeper) = (Vec::new(), Vec::new());
    list(&folder, a_id, &mut in_a, &mut deeper).unwrap();
    let file_id = in_a[0].id;

    let mut ids = Ids::with_root(root);
    let file = ids.number(file_id);
    let [a, b, c] = [a_id, b_id, c_id].map(|id| ids.number(id));
    let link_change = |ids: &mut Ids, usn: i64, parent: u128, name: &str| {
        let mut page = 1i64.to_le_bytes().to_vec();
        let reason = crate::usn::REASON_HARD_LINK_CHANGE | crate::usn::REASON_CLOSE;
        page.extend(v3(usn, file_id, parent, reason, name));
        let len = page.len();
        translate_page(&mut page, len, ids);
    };
    let fails: fn(&SyncHandle, &mut Ids) -> io::Result<(u32, Wtf8Buf)> = |_, _| Err(io::ErrorKind::Other.into());
    let names = |state: Option<RecordState>| state.unwrap().names;
    let [in_a, in_b, in_c] = [(a, "one.txt"), (b, "twö.txt"), (c, "three.txt")]
        .map(|(parent, name)| (make_ref(parent, 1), Wtf8Buf::from(name)));

    fs::hard_link(&one, &two).unwrap();
    link_change(&mut ids, 2, b_id, "twö.txt");
    assert_eq!(
        names(state_with(&folder, &mut ids, file, fails).unwrap()),
        std::slice::from_ref(&in_b)
    );
    fs::hard_link(&one, &three).unwrap();
    link_change(&mut ids, 3, c_id, "three.txt");
    assert_eq!(names(state_with(&folder, &mut ids, file, fails).unwrap()), [in_c]);
    // Taken away with two names left: one of those.
    fs::remove_file(&three).unwrap();
    link_change(&mut ids, 4, c_id, "three.txt");
    let left = names(record_state(&folder, &mut ids, file).unwrap());
    assert!(left == [in_a.clone()] || left == [in_b], "{left:?}");
    fs::remove_file(&two).unwrap();
    link_change(&mut ids, 5, b_id, "twö.txt");
    assert_eq!(names(record_state(&folder, &mut ids, file).unwrap()), [in_a]);

    // Only one entry of the folder opened by its id is looked at.
    assert!(leads_to(&folder, &ids, &(a, "one.txt".into()), file_id));
    assert!(!leads_to(&folder, &ids, &(b, "twö.txt".into()), file_id), "gone");
    assert!(
        !leads_to(&folder, &ids, &(ROOT, r"a\one.txt".into()), file_id),
        "a path"
    );
    assert!(
        !leads_to(&folder, &ids, &(a, "one.txt::$DATA".into()), file_id),
        "a stream"
    );
    assert!(!leads_to(&folder, &ids, &(c, "..".into()), file_id));
    drop(folder);
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn lists_a_folder_and_reads_its_items_by_id() {
    // NTFS supports the same calls as ReFS, so this reads a temporary folder.
    let dir = std::env::temp_dir().join(format!("shadui-index-refs-{}", std::process::id()));
    fs::create_dir_all(dir.join("sub")).unwrap();
    fs::write(dir.join("ünï.txt"), b"12345").unwrap();
    let path = fs::canonicalize(&dir).unwrap().to_string_lossy().into_owned();
    let folder = open_dir(&path).unwrap();
    let root = id_of(&folder).unwrap();

    let (mut found, mut subfolders) = (Vec::new(), Vec::new());
    list(&folder, root, &mut found, &mut subfolders).unwrap();
    found.sort_by(|a, b| a.name.as_bytes().cmp(b.name.as_bytes()));
    let items: Vec<(&[u8], u64, u128)> = found.iter().map(|f| (f.name.as_bytes(), f.size, f.parent)).collect();
    assert_eq!(items, [(b"sub".as_slice(), 0, root), ("ünï.txt".as_bytes(), 5, root)]);
    assert_eq!(subfolders, [found[0].id]);

    let mut ids = Ids::with_root(1);
    let (sub, file) = (ids.number(found[0].id), ids.number(found[1].id));
    // The journal hasn't named them: each one's name and folder come from the file system's record of it.
    let sub = record_state(&folder, &mut ids, sub).unwrap().unwrap();
    let state = record_state(&folder, &mut ids, file).unwrap().unwrap();
    assert!(sub.dir && sub.size == 0 && sub.names[0].1 == "sub");
    assert!(!state.dir && state.size == 5 && state.names[0].1 == "ünï.txt");
    assert_eq!((state.modified, state.attrs), (found[1].modified, found[1].attrs));
    assert_eq!((sub.modified, sub.attrs), (found[0].modified, found[0].attrs));
    assert_eq!(state.names[0].0, sub.names[0].0, "both are in the same folder");
    assert_eq!(state.names[0].0, make_ref(ids.number(root), 1), "the folder listed");
    // Made only now: a file made in `sub` changes its date, which its folder's listing shows only a little later.
    fs::write(dir.join("sub").join("deep.txt"), b"1").unwrap();
    let (mut inside, mut deeper) = (Vec::new(), Vec::new());
    list(&folder, found[0].id, &mut inside, &mut deeper).unwrap();
    let deep = ids.number(inside[0].id);
    let deep = record_state(&folder, &mut ids, deep).unwrap().unwrap();
    assert_eq!(
        deep.names,
        [(make_ref(ids.number(found[0].id), 1), Wtf8Buf::from("deep.txt"))]
    );

    let missing = ids.number(u128::MAX >> 1);
    assert!(record_state(&folder, &mut ids, missing).unwrap().is_none());
    let missing = open_dir(&format!(r"{path}\missing")).map(drop);
    assert_eq!(missing.unwrap_err().kind(), io::ErrorKind::NotFound);
    drop(folder);
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_junction_is_read_as_itself_never_as_the_folder_it_points_to() {
    // Any user can make a junction (a symbolic link needs a privilege or developer mode), on NTFS as on ReFS.
    let dir = std::env::temp_dir().join(format!("shadui-index-refs-junction-{}", std::process::id()));
    fs::create_dir_all(dir.join("target")).unwrap();
    fs::write(dir.join("target").join("inside.txt"), b"x").unwrap();
    let made = std::process::Command::new("cmd")
        .args(["/c", "mklink", "/J"])
        .arg(dir.join("link"))
        .arg(dir.join("target"))
        .output()
        .unwrap();
    assert!(made.status.success(), "{}", String::from_utf8_lossy(&made.stderr));
    let path = fs::canonicalize(&dir).unwrap().to_string_lossy().into_owned();
    let folder = open_dir(&path).unwrap();
    let root = id_of(&folder).unwrap();

    let (mut found, mut subfolders) = (Vec::new(), Vec::new());
    list(&folder, root, &mut found, &mut subfolders).unwrap();
    let [link, target] = ["link", "target"].map(|name| found.iter().find(|f| f.name == name).unwrap());
    assert_ne!(link.attrs & FILE_ATTRIBUTE_REPARSE_POINT, 0);
    assert_eq!(subfolders, [target.id], "the walk doesn't go into a junction");

    // Listed by its id (a folder turned into a junction after the walk saw it), it shows nothing of the target.
    let (mut inside, mut deeper) = (Vec::new(), Vec::new());
    let listed = list(&folder, link.id, &mut inside, &mut deeper);
    let names: Vec<&Wtf8Buf> = inside.iter().map(|f| &f.name).collect();
    assert!(listed.is_err() || names.is_empty(), "{names:?}");

    // Read again by its id, as after a journal record: the junction's own attributes and name.
    let mut ids = Ids::with_root(1);
    let number = ids.number(link.id);
    let state = record_state(&folder, &mut ids, number).unwrap().unwrap();
    assert_ne!(state.attrs & FILE_ATTRIBUTE_REPARSE_POINT, 0);
    assert_eq!(state.names[0], (make_ref(ids.number(root), 1), Wtf8Buf::from("link")));
    drop(folder);
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_folder_swapped_for_a_junction_after_the_walk_listed_it_is_not_followed() {
    let dir = std::env::temp_dir().join(format!("shadui-index-refs-swap-{}", std::process::id()));
    let (p, t) = (dir.join("P"), dir.join("T"));
    fs::create_dir_all(p.join("F").join("G")).unwrap();
    fs::create_dir_all(t.join("G")).unwrap();
    fs::write(p.join("F").join("G").join("real.txt"), b"r").unwrap();
    fs::write(t.join("G").join("planted.txt"), b"p").unwrap();
    let path = fs::canonicalize(&p).unwrap().to_string_lossy().into_owned();
    let volume = open_dir(&path).unwrap();
    let root = id_of(&volume).unwrap();

    // The walk lists P, then F (its id comes from P's listing), and so learns G's id from F's listing.
    let (mut in_p, mut in_f, mut in_g) = (Vec::new(), Vec::new(), Vec::new());
    let (mut sub_p, mut sub_f, mut sub_g) = (Vec::new(), Vec::new(), Vec::new());
    list(&volume, root, &mut in_p, &mut sub_p).unwrap();
    list(&volume, sub_p[0], &mut in_f, &mut sub_f).unwrap();
    let g = sub_f[0];

    // Then F is renamed and a junction to T takes its place.
    fs::rename(p.join("F"), p.join("F2")).unwrap();
    let made = std::process::Command::new("cmd")
        .args(["/c", "mklink", "/J"])
        .arg(p.join("F"))
        .arg(&t)
        .output()
        .unwrap();
    assert!(made.status.success(), "{}", String::from_utf8_lossy(&made.stderr));

    list(&volume, g, &mut in_g, &mut sub_g).unwrap();
    let names: Vec<&Wtf8Buf> = in_g.iter().map(|f| &f.name).collect();
    assert_eq!(names, ["real.txt"]);
    drop(volume);
    fs::remove_dir_all(&dir).unwrap();
}

/// The whole walk, from a folder as from a drive's root: every item in the index once, in its folder.
#[test]
fn walks_a_folder_and_indexes_each_item_once() {
    let dir = std::env::temp_dir().join(format!("shadui-index-refs-walk-{}", std::process::id()));
    fs::create_dir_all(dir.join("a").join("b")).unwrap();
    fs::create_dir_all(dir.join("a").join("c")).unwrap();
    fs::write(dir.join("a").join("b").join("x.txt"), b"12").unwrap();
    fs::write(dir.join("y.txt"), b"1").unwrap();
    let path = fs::canonicalize(&dir).unwrap().to_string_lossy().into_owned();

    let (tree, _) = walk(&path, &|_, _| true).unwrap();
    let mut cache = HashMap::new();
    let mut paths: Vec<String> = (0..u32::try_from(tree.recs.len()).unwrap())
        .flat_map(|n| tree.links_of(n))
        .filter_map(|link| tree.path(link, &mut cache))
        .map(|path| String::from_utf8(path).unwrap())
        .collect();
    paths.sort();
    assert_eq!(paths, ["a", r"a\b", r"a\b\x.txt", r"a\c", "y.txt"]);
    fs::remove_dir_all(&dir).unwrap();
}

/// A root that opens but can't be listed (here a file) fails the walk, rather than giving an index with nothing
/// in it.
#[test]
fn a_root_that_cant_be_listed_fails_the_walk() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), r"\Cargo.toml");
    id_of(&open_dir(path).unwrap()).unwrap();
    assert!(walk(path, &|_, _| true).is_err());
}

/// A folder found again (moved during the walk, from a folder listed to one not listed yet), or the root found
/// below itself, is queued once.
#[test]
fn a_folder_found_twice_is_queued_once() {
    let mut queue = Queue {
        folders: VecDeque::new(),
        queued: HashSet::from([1]),
        busy: 0,
        stopped: false,
    };
    queue.add(vec![2, 3, 2, 1]);
    queue.add(vec![3, 4]);
    assert_eq!(Vec::from(queue.folders), [2, 3, 4]);
}

#[test]
fn a_damaged_journal_record_is_left_out_and_the_rest_of_the_page_is_read() {
    let root = 0xAAAA_0000_0000_0000_0000_0000_0000_0001u128;
    let file = 0x9999_0000_0000_0000_0000_0000_0000_0002u128;
    let mut page = 777i64.to_le_bytes().to_vec();
    // A version 3 record shorter than its own fixed part...
    let mut short = vec![0u8; 16];
    short[0..4].copy_from_slice(&16u32.to_le_bytes());
    short[4..6].copy_from_slice(&3u16.to_le_bytes());
    page.extend(short);
    // ...one whose name is said to start inside that part...
    let mut inside = v3(10, file, root, crate::usn::REASON_FILE_CREATE, "a.txt");
    inside[74..76].copy_from_slice(&0u16.to_le_bytes());
    page.extend(inside);
    // ...and one whose name runs past its end.
    let mut past = v3(11, file, root, crate::usn::REASON_FILE_CREATE, "b.txt");
    past[72..74].copy_from_slice(&4000u16.to_le_bytes());
    page.extend(past);
    page.extend(v3(12, file, root, crate::usn::REASON_FILE_CREATE, "kept.txt"));
    let (len, mut again) = (page.len(), page.clone());

    let new_len = translate_page(&mut page, len, &mut Ids::with_root(root));
    let (_, records) = crate::usn::parse_page(&page[..new_len]).unwrap();
    let names: Vec<&str> = records.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(names, ["kept.txt"]);
    // A length past the page's own end reads no further than the page.
    assert_eq!(
        translate_page(&mut again, len + 4096, &mut Ids::with_root(root)),
        new_len
    );
}

#[test]
fn a_file_of_ids_whose_count_cannot_be_right_is_refused() {
    let path = std::env::temp_dir().join(format!("glint-ids-test-{}.bin", std::process::id()));
    let mut bytes = b"GLINTIDS".to_vec();
    bytes.extend(u64::MAX.to_le_bytes());
    bytes.extend([0u8; 16]);
    fs::write(&path, &bytes).unwrap();
    let loaded = Ids::load(&path);
    crate::remove_test_files(&path);
    assert_eq!(loaded.err().map(|e| e.kind()), Some(io::ErrorKind::InvalidData));
}

#[test]
fn a_file_of_ids_that_gives_an_id_twice_is_refused() {
    let file = |root: u128, ids: &[u128]| {
        let mut bytes = b"GLINTIDS".to_vec();
        bytes.extend((ids.len() as u64).to_le_bytes());
        bytes.extend(root.to_le_bytes());
        bytes.extend(ids.iter().flat_map(|id| id.to_le_bytes()));
        bytes
    };
    let read = Ids::decode(&file(1, &[7, 8, 9])).expect("a file of ids");
    assert_eq!(
        [7, 8, 9].map(|id| read.numbers.get(&id).copied()),
        [16, 17, 18].map(Some)
    );
    // A damaged file would give 9 the number 17, which is 8's in the snapshot.
    assert!(Ids::decode(&file(1, &[7, 7, 9])).is_none());
    assert!(
        Ids::decode(&file(1, &[7, 1, 9])).is_none(),
        "the root's id among the records'"
    );
}

#[test]
fn a_page_shorter_than_its_head_stays_as_short() {
    // The `refs_journal` fuzz target's first find: no bytes at all came back as a page of 8, which the
    // index would have read out of what the buffer held before.
    for len in 0..8 {
        let mut page = vec![0xAB; len];
        assert_eq!(translate_page(&mut page, len, &mut Ids::with_root(1)), len);
    }
    let mut page = vec![0u8; 64];
    assert_eq!(translate_page(&mut page, 3, &mut Ids::with_root(1)), 3);
}

#[test]
fn an_entry_whose_next_is_inside_it_ends_the_listing() {
    let mut raw = vec![0u8; 256];
    raw[0..4].copy_from_slice(&8u32.to_le_bytes());
    raw[60..64].copy_from_slice(&2u32.to_le_bytes());
    raw[88] = b'a';
    let (mut found, mut subfolders) = (Vec::new(), Vec::new());
    entries(&raw, 1, &mut found, &mut subfolders);
    // The zeroes 8 bytes on are not read as another entry, one with no name.
    assert_eq!(found.iter().map(|f| &f.name).collect::<Vec<_>>(), ["a"]);
}

#[test]
fn translates_refs_journal_pages_for_the_index() {
    let root = 0xAAAA_0000_0000_0000_0000_0000_0000_0001u128;
    let mut ids = Ids::with_root(root);
    let folder = 0x1234_5678_9ABC_DEF0_1111_2222_3333_4444u128;
    let file = 0x9999_0000_0000_0000_0000_0000_0000_0002u128;
    let mut page = 777i64.to_le_bytes().to_vec();
    page.extend(v3(10, folder, root, crate::usn::REASON_FILE_CREATE, "src"));
    page.extend(v3(
        11,
        file,
        folder,
        crate::usn::REASON_FILE_CREATE | crate::usn::REASON_CLOSE,
        "main.rs",
    ));
    page.extend(v3(12, file, folder, crate::usn::REASON_RENAME_OLD_NAME, "main.rs"));
    page.extend(v3(13, file, folder, crate::usn::REASON_RENAME_NEW_NAME, "lib.rs"));
    let len = page.len();
    let new_len = translate_page(&mut page, len, &mut ids);
    let (next, records) = crate::usn::parse_page(&page[..new_len]).unwrap();
    assert_eq!(next, 777);
    let refs: Vec<_> = records
        .iter()
        .map(|r| {
            (
                crate::tree::split_ref(r.file),
                crate::tree::split_ref(r.parent),
                r.name.as_str(),
                r.usn,
            )
        })
        .collect();
    assert_eq!(
        refs,
        [
            ((16, 1), (u64::from(ROOT), ROOT_SEQ), "src", 10),
            ((17, 1), (16, 1), "main.rs", 11),
            ((17, 1), (16, 1), "main.rs", 12),
            ((17, 1), (16, 1), "lib.rs", 13)
        ]
    );
    assert_eq!(
        ids.names.get(&17),
        Some(&(16, Wtf8Buf::from("lib.rs"))),
        "the latest name, not the old one"
    );
    // Saved and read back, the numbers stay.
    let path = std::env::temp_dir().join(format!("glint-refs-ids-{}.ids", std::process::id()));
    ids.save(&path).unwrap();
    let mut back = Ids::load(&path).unwrap();
    assert_eq!(
        (back.number(folder), back.number(file), back.number(root)),
        (16, 17, ROOT)
    );
    crate::remove_test_files(&path);
}
