//! Recycling by a rename: on its own drive an item only takes a new name in the Recycle Bin's folder, beside a record of
//! what it was, and File Explorer lists and restores it like any other. One item takes a fraction of a millisecond, and
//! a folder little more than reading its files' sizes, where Windows' copy engine is about ten times as slow. What went
//! this way comes back this way.
//!
//! Only what the engine would do without a question is done here. The rest is left to it, and so is what File
//! Explorer's Home lists: the engine takes that off the list, where a rename would leave a pin that leads nowhere.

use super::{in_bin, make_info, record_of};
use crate::fsx::{self, Entry};
use crate::shell::{Back, Done, in_sta};
use glint_model::entries::attr::{CLOUD, OFFLINE, RECALL_ON_DATA_ACCESS, RECALL_ON_OPEN, REPARSE_POINT};
use glint_model::num::usize_from_u64;
use glint_model::paths::{into_text, path_key, same_path};
use glint_win::files::{ExposedPlaceholders, move_no_replace};
use glint_win::shell::{home, recycle_bin};
use glint_win::volumes::{self, DriveType};
use glint_win::{security, time};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::ffi::OsStr;
use std::fs::{self, File};
use std::hash::{BuildHasher, RandomState};
use std::io::{self, Write};
use std::os::windows::ffi::OsStrExt;
use std::path::{Component, Path, PathBuf, Prefix};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use windows_registry::{CURRENT_USER, LOCAL_MACHINE};

/// The longest this may take. What is left then is the engine's, which shows how far it is and can be stopped.
const MOST_TIME: Duration = Duration::from_secs(5);

/// The items in the Recycle Bin that were renamed into it since the app started, by their paths there. These have kept
/// their rights. What the engine recycles gets those of the bin, and needs the engine to get its own back.
static RENAMED: Mutex<BTreeSet<PathBuf>> = Mutex::new(BTreeSet::new());

fn renamed() -> MutexGuard<'static, BTreeSet<PathBuf>> {
    RENAMED.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What became of the items to recycle.
#[derive(Debug, Default)]
pub(crate) struct Recycled {
    /// The items in the Recycle Bin now.
    pub(crate) done: Vec<Done>,
    /// The items with no room in their drive's Recycle Bin, alone or with those before them. They are where they were.
    pub(crate) too_big: Vec<PathBuf>,
    /// The items left to Windows' copy engine.
    pub(crate) left: Vec<PathBuf>,
}

/// Moves to the Recycle Bin each of `paths` that only needs a rename.
pub(crate) fn by_rename(paths: Vec<PathBuf>) -> Recycled {
    let recycled = rename_into(paths, Instant::now() + MOST_TIME, &Bin::on, &home_list());
    if !recycled.done.is_empty() {
        recycle_bin::update_icon();
    }
    recycled
}

/// [`by_rename`] until `until`, with each drive's bin from `bin_on`, which is given the drive's root. What `listed` has
/// by its [`key`] is left to the engine.
fn rename_into(
    mut paths: Vec<PathBuf>,
    until: Instant,
    bin_on: &dyn Fn(&Path) -> Option<Bin>,
    listed: &HashSet<String>,
) -> Recycled {
    // Cloud files are known by their placeholders, which Windows hides from a thread that doesn't ask.
    let _exposed = ExposedPlaceholders::on_this_thread();
    let mut recycled = Recycled::default();
    // What is in a folder to recycle goes with it, and comes back with it. The copies of two folders of one name are one
    // folder, which Undo names twice.
    let mut asked = HashSet::new();
    paths.retain(|path| asked.insert(path.clone()));
    paths.retain(|path| !path.ancestors().skip(1).any(|above| asked.contains(above)));
    // Nothing goes when an item is missing: the engine then says which.
    let Some(found) = paths.iter().map(|path| fsx::stat(path)).collect::<Option<Vec<Entry>>>() else {
        recycled.left = paths;
        return recycled;
    };
    let mut bins: HashMap<PathBuf, Option<Bin>> = HashMap::new();
    for (path, found) in paths.into_iter().zip(found) {
        let bin = root_of(&path).and_then(|root| bins.entry(root).or_insert_with_key(|root| bin_on(root)).as_mut());
        let Some((bin, size)) = bin.and_then(|bin| Some((bin, weigh(&path, found, until)?))) else {
            recycled.left.push(path);
            continue;
        };
        if size > bin.room {
            recycled.too_big.push(path);
            continue;
        }
        if listed.contains(&key(&path)) {
            recycled.left.push(path);
            continue;
        }
        match bin.take(&path, size) {
            Ok(to) => recycled.done.push(Done {
                from: path,
                to: Some(to),
            }),
            Err(_) => recycled.left.push(path),
        }
    }
    recycled
}

/// What File Explorer's Home lists, and the folders that is in, by their [`key`]. Nothing when Windows can't say.
fn home_list() -> HashSet<String> {
    let items = in_sta(|| home::items().unwrap_or_default()).unwrap_or_default();
    with_folders(&items)
}

/// `items` and the folders they are in, by their [`key`].
fn with_folders(items: &[PathBuf]) -> HashSet<String> {
    items.iter().flat_map(|item| item.ancestors()).map(key).collect()
}

/// What the item at `path` is known by, however its path is written.
fn key(path: &Path) -> String {
    path_key(&into_text(path))
}

/// Brings back by a rename each of `items` that was renamed into the Recycle Bin. Gives those and what is left to the
/// engine: the others, and each that a rename can't bring back, as when its name is taken or its folder is gone.
pub(crate) fn rename_back(items: Vec<Back>) -> (Vec<Done>, Vec<Back>) {
    let (ours, mut left): (Vec<Back>, Vec<Back>) = {
        let renamed = renamed();
        items.into_iter().partition(|item| renamed.contains(&item.path))
    };
    let mut done = Vec::new();
    for item in ours {
        let to = item.place();
        if move_no_replace(&item.path, &to).is_err() {
            left.push(item);
            continue;
        }
        renamed().remove(&item.path);
        if let Some(record) = record_of(&item.path) {
            fsx::tidy(fs::remove_file(record));
        }
        done.push(Done {
            from: item.path,
            to: Some(to),
        });
    }
    if !done.is_empty() {
        recycle_bin::update_icon();
    }
    (done, left)
}

/// The root of the drive that the item at `path` is on, such as `C:\`. `None` for one that a rename can't move or
/// recycle, or Windows couldn't restore: on a share, in a Recycle Bin already, or with a path Windows doesn't take as
/// it is.
pub(crate) fn root_of(path: &Path) -> Option<PathBuf> {
    /// The most characters in a path that Windows restores, its zero included.
    const MAX_PATH: usize = 260;
    let root = path.ancestors().last()?;
    let on_drive =
        matches!(path.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_)));
    // Windows drops a dot or a space at the end of a name, which then is another item's.
    let exact = std::path::absolute(path).is_ok_and(|absolute| absolute.as_os_str() == path.as_os_str());
    let short = path.as_os_str().encode_wide().count() < MAX_PATH;
    (on_drive && exact && short && path != root && !in_bin(path)).then(|| root.to_path_buf())
}

/// The size of the item at `path`, everything in it included. `None` when it takes past `until`, and for what Windows
/// doesn't just move: a link, a shared folder, a web page and the folder of its files, a cloud file, a program in use,
/// and a folder that has one of the last two or can't be read.
fn weigh(path: &Path, found: Entry, until: Instant) -> Option<u64> {
    const IN_CLOUD: u32 = CLOUD | OFFLINE | RECALL_ON_OPEN | RECALL_ON_DATA_ACCESS;
    if found.attrs & REPARSE_POINT != 0 || is_connected(path, found.dir) || (found.dir && is_shared(path)) {
        return None;
    }
    let mut size = 0u64;
    let mut items = vec![(path.to_path_buf(), found)];
    while let Some((path, found)) = items.pop() {
        if Instant::now() >= until || found.attrs & IN_CLOUD != 0 || (!found.dir && runs(&path)) {
            return None;
        }
        size = size.saturating_add(found.size);
        // A link in a folder goes with it. What it leads to stays.
        if found.dir && found.attrs & REPARSE_POINT == 0 {
            let inside = fsx::read_dir(&path).ok()?;
            items.extend(inside.into_iter().map(|found| (path.join(&found.name), found)));
        }
    }
    Some(size)
}

/// Whether the item at `path` is a web page or the folder of one's files, such as `page.htm` and `page_files`. Windows
/// connects the two, and moves or recycles both when it is asked for either.
pub(crate) fn is_connected(path: &Path, dir: bool) -> bool {
    const PAGES: [&str; 2] = ["htm", "html"];
    if !dir {
        return is_one_of(path, &PAGES);
    }
    // The folder is named after the page, with one of these signs and a word of the language it was saved in.
    let name = path.file_name().and_then(OsStr::to_str);
    let page = name.and_then(|name| name.rsplit_once(['_', '-', '.']));
    page.is_some_and(|(page, _)| {
        let beside = |extension: &&str| path.with_file_name(format!("{page}.{extension}")).exists();
        PAGES.iter().any(beside)
    })
}

/// Whether the folder at `path` is shared on the network. Windows ends its share when it recycles it.
pub(crate) fn is_shared(path: &Path) -> bool {
    const SHARES: &str = r"SYSTEM\CurrentControlSet\Services\LanmanServer\Shares";
    let (Some(path), Ok(shares)) = (path.to_str(), LOCAL_MACHINE.open(SHARES)) else {
        return false;
    };
    let lines = shares
        .values()
        .into_iter()
        .flatten()
        .filter_map(|(_, share)| Vec::<String>::try_from(share).ok());
    lines
        .flatten()
        .any(|line| line.strip_prefix("Path=").is_some_and(|folder| same_path(folder, path)))
}

/// Whether the file at `path` is a program in use. Windows lets it be renamed, but its engine won't recycle it.
fn runs(path: &Path) -> bool {
    is_one_of(path, &["exe", "dll"]) && File::options().write(true).open(path).is_err()
}

/// Whether the file at `path` has one of these extensions.
fn is_one_of(path: &Path, extensions: &[&str]) -> bool {
    path.extension()
        .is_some_and(|found| extensions.iter().any(|extension| found.eq_ignore_ascii_case(extension)))
}

/// The user's Recycle Bin on a drive.
struct Bin {
    /// Its folder, where the items and their records go.
    folder: PathBuf,
    /// The bytes it still takes. Windows limits what goes at once, whatever the bin holds already.
    room: u64,
}

impl Bin {
    /// The bin on the drive at `root`. `None` when it is for Windows to say what becomes of the items: the drive has no
    /// bin yet, a policy or the user's settings keep them out of it, or its folder isn't the user's own.
    fn on(root: &Path) -> Option<Self> {
        /// The system's SID and the administrators', who may make the folder for the user.
        const MAKERS: [&str; 2] = ["S-1-5-18", "S-1-5-32-544"];
        const POLICIES: &str = r"Software\Microsoft\Windows\CurrentVersion\Policies\Explorer";
        const VOLUMES: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\BitBucket\Volume";
        if volumes::drive_type(root) != DriveType::Fixed {
            return None;
        }
        let mut policies = [CURRENT_USER, LOCAL_MACHINE]
            .into_iter()
            .filter_map(|hive| hive.open(POLICIES).ok());
        if policies.any(|key| key.get_type("NoRecycleFiles").is_ok() || key.get_type("RecycleBinSize").is_ok()) {
            return None;
        }
        let volume = volumes::volume_guid(root).ok()?;
        let settings = CURRENT_USER.open(format!(r"{VOLUMES}\{volume}")).ok()?;
        if settings.get_u32("NukeOnDelete").is_ok_and(|on| on != 0) {
            return None;
        }
        let megabytes = settings.get_u32("MaxCapacity").ok()?;
        let user = security::user_sid().ok()?;
        // By the name that the disk has for the bin, $Recycle.Bin or $RECYCLE.BIN, as the shell lists its items.
        let bin = fs::read_dir(root).ok()?.flatten().find(|found| in_bin(&found.path()))?;
        let folder = bin.path().join(&user);
        // Anyone may make a folder in there, so one made in the user's name is another's to read.
        let found = fsx::stat(&folder)?;
        let owner = security::owner_sid(&folder).ok()?;
        let trusted = owner == user || MAKERS.contains(&owner.as_str());
        (found.dir && found.attrs & REPARSE_POINT == 0 && trusted).then_some(Self {
            folder,
            room: u64::from(megabytes) << 20,
        })
    }

    /// Moves the item at `path`, of `size` bytes, into the bin, and gives its path there.
    ///
    /// # Errors
    ///
    /// When a rename can't move it, as when it is open, not the user's to delete, or on a volume mounted in a folder of
    /// the drive. It is then where it was.
    fn take(&mut self, path: &Path, size: u64) -> io::Result<PathBuf> {
        let name = new_name();
        // As Windows does, an extension with a space in it is left out.
        let extension = path
            .extension()
            .filter(|extension| !extension.as_encoded_bytes().contains(&b' '));
        let at = |kind: &str| {
            self.folder
                .join(format!("{kind}{name}"))
                .with_extension(extension.unwrap_or_default())
        };
        let (item, record) = (at("$R"), at("$I"));
        // The record goes first: an item without one can't be restored, and a record without one is nothing.
        let recorded = File::create_new(&record)?.write_all(&make_info(size, time::now(), path));
        if let Err(error) = recorded.and_then(|()| move_no_replace(path, &item)) {
            fsx::tidy(fs::remove_file(&record));
            return Err(error);
        }
        self.room = self.room.saturating_sub(size);
        renamed().insert(item.clone());
        Ok(item)
    }
}

/// Six random letters or digits, which an item in the bin has for a name.
fn new_name() -> String {
    const SIGNS: &[u8; 36] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
    // Every `RandomState` has keys of its own.
    let random = RandomState::new().hash_one(());
    (0..6)
        .map(|place| char::from(SIGNS[usize_from_u64(random / 36u64.pow(place) % 36)]))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recycle::{read_info, record_of};
    use std::os::windows::fs::OpenOptionsExt;

    /// A folder for a test, deleted with everything in it at its end. Items go from it into its folder `bin`.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(test: &str) -> Scratch {
            let folder = std::env::temp_dir().join(format!("glint-by-rename-{test}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&folder);
            fs::create_dir_all(folder.join("bin")).unwrap();
            // The temp folder may be named by a short path.
            let folder = fs::canonicalize(folder).unwrap();
            Scratch(PathBuf::from(folder.to_str().unwrap().trim_start_matches(r"\\?\")))
        }

        /// A file of `size` bytes, and the folders it is in.
        fn file(&self, name: &str, size: usize) -> PathBuf {
            let file = self.0.join(name);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(&file, vec![b'x'; size]).unwrap();
            file
        }

        /// Recycles `paths` into `bin`, which takes `room` bytes.
        fn recycle(&self, paths: &[&Path], room: u64) -> Recycled {
            self.recycle_listed(paths, room, &[])
        }

        /// [`Scratch::recycle`], with `listed` in File Explorer's Home.
        fn recycle_listed(&self, paths: &[&Path], room: u64, listed: &[PathBuf]) -> Recycled {
            let bin = |_: &Path| {
                Some(Bin {
                    folder: self.0.join("bin"),
                    room,
                })
            };
            rename_into(
                paths.iter().map(|path| path.to_path_buf()).collect(),
                Instant::now() + MOST_TIME,
                &bin,
                &with_folders(listed),
            )
        }

        /// How many items and records are in `bin`.
        fn in_bin(&self) -> usize {
            fs::read_dir(self.0.join("bin")).unwrap().count()
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// The items recycled, as they were.
    fn gone(recycled: &Recycled) -> Vec<&Path> {
        recycled.done.iter().map(|done| done.from.as_path()).collect()
    }

    #[test]
    fn an_item_goes_beside_a_record_of_what_it_was() {
        let scratch = Scratch::new("record");
        let file = scratch.file("notes.TXT", 5);
        let recycled = scratch.recycle(&[&file], 5);
        let [Done { from, to: Some(to) }] = &recycled.done[..] else {
            panic!("{recycled:?}")
        };
        assert!(*from == file && !file.exists());
        assert_eq!(fs::read(to).unwrap(), b"xxxxx");
        let name = to.file_stem().unwrap().to_str().unwrap();
        assert!(name.len() == 8 && name.starts_with("$R"), "{name}");
        assert_eq!(to.extension(), file.extension());
        let (size, deleted, path) = read_info(&fs::read(record_of(to).unwrap()).unwrap()).unwrap();
        assert_eq!((size, path), (5, file));
        let now = time::unix_ms(time::now()).unwrap();
        assert!((now - 60_000..=now).contains(&deleted), "{deleted} and {now}");
    }

    /// What undoes it.
    fn back(recycled: Recycled) -> Vec<Back> {
        let items = recycled.done.into_iter().map(|done| Back {
            path: done.to.unwrap(),
            folder: done.from.parent().unwrap().to_path_buf(),
            name: done.from.file_name().unwrap().to_os_string(),
        });
        items.collect()
    }

    #[test]
    fn what_was_renamed_into_the_bin_is_renamed_back() {
        let scratch = Scratch::new("back");
        let (file, song) = (scratch.file("notes.txt", 5), scratch.file(r"album\song", 4));
        let album = scratch.0.join("album");
        let items = back(scratch.recycle(&[&file, &album], 10));
        let (done, left) = rename_back(items);
        let to: Vec<&Path> = done.iter().filter_map(|done| done.to.as_deref()).collect();
        assert_eq!((to, left.len()), (vec![file.as_path(), &album], 0));
        assert_eq!((fs::read(&file).unwrap().len(), fs::read(&song).unwrap().len()), (5, 4));
        assert_eq!(scratch.in_bin(), 0, "the records went too");
    }

    #[test]
    fn what_a_rename_cannot_bring_back_is_left_to_the_engine() {
        let scratch = Scratch::new("stays");
        let (taken, lost) = (scratch.file("taken", 1), scratch.file(r"gone\lost", 1));
        let mut items = back(scratch.recycle(&[&taken, &lost], 10));
        scratch.file("taken", 2);
        fs::remove_dir(scratch.0.join("gone")).unwrap();
        // One that the engine recycled.
        scratch.file(r"bin\$IABCDEF", 1);
        items.push(Back {
            path: scratch.file(r"bin\$RABCDEF", 1),
            folder: scratch.0.clone(),
            name: "theirs".into(),
        });
        let (done, left) = rename_back(items);
        assert_eq!((done.len(), left.len()), (0, 3));
        assert_eq!(scratch.in_bin(), 6, "each is there, with its record");
        assert_eq!(fs::read(&taken).unwrap().len(), 2);
        // It still comes back by a rename once its name is free.
        fs::remove_file(&taken).unwrap();
        assert_eq!(rename_back(left).0.len(), 1);
        assert_eq!(fs::read(&taken).unwrap().len(), 1);
    }

    #[test]
    fn what_has_no_room_stays_and_the_rest_goes() {
        let scratch = Scratch::new("room");
        let (first, second, third) = (scratch.file("a", 6), scratch.file("b", 6), scratch.file(r"c\d\e", 4));
        let folder = scratch.0.join("c");
        let recycled = scratch.recycle(&[&first, &second, &folder], 10);
        assert_eq!(gone(&recycled), [first.as_path(), &folder]);
        assert_eq!((&recycled.too_big[..], recycled.left.len()), (&[second.clone()][..], 0));
        assert!(second.exists() && !third.exists());
        // A folder's size is everything in it.
        let record = record_of(recycled.done[1].to.as_deref().unwrap()).unwrap();
        assert_eq!(read_info(&fs::read(record).unwrap()).unwrap().0, 4);
    }

    #[test]
    fn what_is_in_a_folder_goes_with_it() {
        let scratch = Scratch::new("inside");
        let (file, other) = (scratch.file(r"folder\in\file", 1), scratch.file("folder 2", 1));
        let folder = scratch.0.join("folder");
        // Bug: the copies of two folders of one name are one folder, which Undo named twice. The second time it was missing.
        let recycled = scratch.recycle(&[&file, &folder, &other, &folder], 10);
        assert_eq!(
            (gone(&recycled), recycled.left.len()),
            (vec![folder.as_path(), &other], 0)
        );
        assert_eq!(scratch.in_bin(), 4);
    }

    #[test]
    fn a_missing_item_leaves_all_of_them_to_the_engine() {
        let scratch = Scratch::new("missing");
        let (file, missing) = (scratch.file("file", 1), scratch.0.join("missing"));
        let recycled = scratch.recycle(&[&file, &missing], 10);
        assert_eq!(recycled.left, [file.clone(), missing]);
        assert!(file.exists() && scratch.in_bin() == 0);
    }

    #[test]
    fn what_windows_does_not_just_move_is_left_to_the_engine() {
        let scratch = Scratch::new("left");
        let file = scratch.file("file", 1);
        let link = scratch.0.join("link");
        glint_win::files::make_junction(&link, &scratch.0).unwrap();
        // Open as a program that runs is: others may read and rename it, and not write it.
        let program = scratch.file(r"app\in\program.EXE", 1);
        let running = File::options().read(true).share_mode(0x1 | 0x4).open(&program).unwrap();
        let app = scratch.0.join("app");
        let recycled = scratch.recycle(&[&link, &app, &file], 10);
        assert_eq!(gone(&recycled), [file.as_path()]);
        assert_eq!(recycled.left, [link, app.clone()]);
        drop(running);
        assert_eq!(gone(&scratch.recycle(&[&app], 10)), [app.as_path()]);
        // Past the time it may take.
        let late = scratch.file("late", 1);
        let bin = |_: &Path| {
            Some(Bin {
                folder: scratch.0.join("bin"),
                room: 10,
            })
        };
        let recycled = rename_into(vec![late.clone()], Instant::now(), &bin, &HashSet::new());
        assert_eq!(recycled.left, [late]);
    }

    #[test]
    fn what_home_lists_is_left_to_the_engine_with_the_folders_it_is_in() {
        let scratch = Scratch::new("home");
        let (pinned, inside) = (scratch.file("Pinned.txt", 1), scratch.file(r"folder\in\song", 1));
        let (beside, under) = (scratch.file("Pinned", 1), scratch.file(r"album\song", 1));
        let (folder, album) = (scratch.0.join("folder"), scratch.0.join("album"));
        // Windows has the path as it was written when the item was pinned.
        let listed = [scratch.0.join("PINNED.TXT"), inside, album.clone()];
        let recycled = scratch.recycle_listed(&[&pinned, &folder, &beside, &under], 10, &listed);
        assert_eq!(gone(&recycled), [beside.as_path(), &under]);
        assert_eq!(recycled.left, [pinned.clone(), folder]);
        // The engine would ask about one that the bin has no room for, as Glint does.
        assert_eq!(scratch.recycle_listed(&[&pinned], 0, &listed).too_big, [pinned]);
    }

    #[test]
    fn a_web_page_and_the_folder_of_its_files_are_left_to_the_engine() {
        let scratch = Scratch::new("page");
        let page = scratch.file("a page.HTM", 1);
        scratch.file(r"a page-Dateien\picture.png", 1);
        scratch.file(r"other_files\picture.png", 1);
        let (files, other) = (scratch.0.join("a page-Dateien"), scratch.0.join("other_files"));
        let recycled = scratch.recycle(&[&page, &files, &other], 10);
        assert_eq!(gone(&recycled), [other.as_path()]);
        assert_eq!(recycled.left, [page, files]);
    }

    #[test]
    fn a_link_in_a_folder_goes_with_it_and_what_it_leads_to_stays() {
        let scratch = Scratch::new("link");
        let (inside, outside) = (scratch.file(r"folder\file", 1), scratch.file(r"other\big", 100));
        let folder = scratch.0.join("folder");
        glint_win::files::make_junction(&folder.join("link"), &scratch.0.join("other")).unwrap();
        assert_eq!(gone(&scratch.recycle(&[&folder], 1)), [folder.as_path()]);
        assert!(!inside.exists() && outside.exists());
    }

    #[test]
    fn an_item_that_cannot_be_moved_leaves_no_record() {
        let scratch = Scratch::new("open");
        let file = scratch.file("file", 1);
        // Open without leave to rename it.
        let open = File::options().read(true).share_mode(0x1).open(&file).unwrap();
        let recycled = scratch.recycle(&[&file], 10);
        assert_eq!((gone(&recycled).len(), scratch.in_bin()), (0, 0));
        assert!(file.exists());
        assert_eq!(recycled.left, [file]);
        drop(open);
    }

    #[test]
    fn only_an_item_on_a_drive_by_its_own_path_goes() {
        let long = format!(r"C:\{}", "x".repeat(256));
        assert_eq!(root_of(Path::new(r"C:\a\b.txt")), Some(PathBuf::from(r"C:\")));
        assert_eq!(root_of(Path::new(&long)), Some(PathBuf::from(r"C:\")));
        for path in [
            r"C:\",
            "C:a",
            r"a\b",
            r"\\server\share\a",
            r"\\?\C:\a",
            r"C:\$RECYCLE.BIN\S-1-5-21\$RABCDEF.txt",
            r"C:\a\..\b",
            "C:/a",
            r"C:\a.",
            r"C:\a ",
            &format!("{long}x"),
        ] {
            assert_eq!(root_of(Path::new(path)), None, "{path}");
        }
    }

    #[test]
    fn an_extension_with_a_space_is_left_out() {
        let scratch = Scratch::new("names");
        let files = [scratch.file("a.b c", 1), scratch.file("fold.er", 1)];
        let recycled = scratch.recycle(&[&files[0], &files[1]], 10);
        let extensions = recycled.done.iter().map(|done| done.to.as_deref().unwrap().extension());
        assert_eq!(extensions.collect::<Vec<_>>(), [None, Some("er".as_ref())]);
    }
}
