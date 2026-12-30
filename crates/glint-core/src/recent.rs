//! Recent, a place Glint opens like a folder (`shell:Recent`, File Explorer's name for Windows' Recent Items): the
//! files and folders used lately, newest first. Each item is the file itself, at its own path, dated when it was last
//! used; one that's gone, or on a drive that isn't there, is left out.
//!
//! They come from two lists. Glint's own (`own`) has the files that Glint opened, and the ones that other programs
//! opened or saved through Glint's dialog. It is kept and listed while Settings says so ([`keep`]), whatever Windows is
//! set to.
//! Windows' Recent Items, a shortcut each in its Recent folder, have what was opened in any app, while Windows is set to
//! keep them. What is in both is listed once, by its later use. Forgetting an item takes it out of both: of Windows' by
//! deleting its shortcut, as File Explorer's Remove from Recent does.

use crate::fsx::{self, Entry, expand_vars_os};
use crate::host::async_runtime::spawn_blocking;
use crate::shell;
use glint_model::format::now_ms;
use glint_model::location::Moves;
use glint_model::paths::into_text;
use std::cmp::Reverse;
use std::collections::HashSet;
use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

mod own;

/// Recent's path in Glint, as File Explorer's address bar takes it.
pub const PLACE: &str = "shell:Recent";

/// The most it lists: the latest.
const MOST: usize = 300;

/// Whether `path` names the Recent files place ([`PLACE`]), ignoring case.
#[must_use]
pub fn is_place(path: &str) -> bool {
    path.eq_ignore_ascii_case(PLACE)
}

/// Windows' "Show recently opened items in Start, Jump Lists and File Explorer".
fn kept() -> bool {
    let value = glint_win::registry::get(
        r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced",
        "Start_TrackDocs",
    );
    value.is_none_or(|v| v.data.get(..4) != Some(&[0, 0, 0, 0][..]))
}

/// The Recent Items folder, where Windows keeps a shortcut to each.
fn folder() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join(r"Microsoft\Windows\Recent"))
}

/// The shortcuts there, newest first: each with when it was last written (when its file was last opened). None while
/// Windows is set not to keep recently opened items: what it kept before isn't listed, nor looked through.
fn shortcuts() -> Vec<(PathBuf, i64)> {
    if !kept() {
        return Vec::new();
    }
    let Some(folder) = folder() else { return Vec::new() };
    let mut found: Vec<(PathBuf, i64)> = fsx::read_dir(&folder)
        .unwrap_or_default()
        .into_iter()
        .filter(|e| {
            !e.dir
                && Path::new(&e.name)
                    .extension()
                    .is_some_and(|x| x.eq_ignore_ascii_case("lnk"))
        })
        .map(|e| (folder.join(&e.name), e.modified))
        .collect();
    found.sort_by_key(|(_, at)| Reverse(*at));
    found
}

/// Whether Windows keeps recently opened items. Recent lists Glint's own when it doesn't.
#[must_use]
pub fn recent_kept() -> bool {
    kept()
}

/// Whether Glint notes the files it is used on in its own list, and Recent lists them. Not until Settings has said so.
static KEEPS: AtomicBool = AtomicBool::new(false);

/// Says whether Glint keeps its own list, as Settings has it. While it doesn't, nothing is noted and Recent leaves the
/// list out. What the list holds stays in it until it is cleared ([`clear`]).
pub fn keep(on: bool) {
    KEEPS.store(on, Ordering::Relaxed);
}

/// Notes in Glint's own list that the files at `paths` were used now: opened by Glint, or opened or saved by a program
/// through Glint's dialog. One small write, on the thread that calls. Nothing is noted while Settings says not to, nor
/// what Recent wouldn't list: a file that Glint took out of an archive or fetched to open it, which is a copy that goes
/// again, and one on another computer.
pub fn used(paths: &[PathBuf]) {
    if KEEPS.load(Ordering::Relaxed)
        && let Some(record) = own::Record::own()
    {
        note_in(&record, paths, now_ms());
    }
}

/// [`used`], in `record` at `at`.
fn note_in(record: &own::Record, paths: &[PathBuf], at: i64) {
    let is_listed = |path: &&PathBuf| {
        path.is_absolute()
            && !crate::archive::extract::is_ours(path)
            // Its drive or its share is read as text.
            && !fsx::on_other_computer(&into_text(path.as_path()))
    };
    let files: Vec<PathBuf> = paths.iter().filter(is_listed).cloned().collect();
    if let Err(error) = record.note(&files, at) {
        crate::crash::note(format_args!("couldn't note what was used for Recent: {error}"));
    }
}

/// Glint opened the file at `path`: it goes into Windows' recent items, as File Explorer puts what it opens there
/// (Windows leaves it out when it's set not to keep them), and into Glint's own list ([`used`]). Not a copy that Glint
/// extracted or downloaded to open.
pub(crate) fn opened(path: &Path) {
    if crate::archive::extract::is_ours(path) {
        return;
    }
    glint_win::shell::open::add_to_recent(path);
    used(&[path.to_path_buf()]);
}

/// Takes Glint's own list along with what was renamed or moved: a file among `moves`, or in a folder among them, is
/// listed where it is now. Windows' shortcuts are Windows' to follow.
pub fn follow(moves: &Moves) {
    if let Some(record) = own::Record::own()
        && let Err(error) = record.follow(moves)
    {
        crate::crash::note(format_args!("Recent couldn't follow what was moved: {error}"));
    }
}

/// How many files Glint's own list has, for Settings to say.
#[must_use]
pub fn count() -> usize {
    own::Record::own().map_or(0, |record| record.read().len())
}

/// Empties Glint's own list, and gives what it held: its file's lines, which [`put_back`] takes. Windows' recent
/// items are Windows' to clear, in File Explorer's options.
///
/// # Errors
///
/// When another Glint holds the list's file for too long, or it can't be read or removed.
pub fn clear() -> io::Result<Vec<u8>> {
    own::Record::own().map_or_else(|| Ok(Vec::new()), |record| record.clear())
}

/// Puts back the `lines` that [`clear`] gave, beside what was noted since.
///
/// # Errors
///
/// When another Glint holds the list's file for too long, or it can't be written.
pub fn put_back(lines: &[u8]) -> io::Result<()> {
    own::Record::own().map_or(Ok(()), |record| record.put_back(lines))
}

/// Where a shortcut (.lnk) points: a file's or a folder's path; None for one to something else, or one that
/// can't be read. Asked in an apartment of its own, as the shell wants; a probe lane's thread has COM already (the
/// multithreaded apartment, which Windows' shortcut object takes), so a selection of shortcuts starts no thread and
/// no apartment for each.
#[must_use]
pub fn link_target(shortcut: &Path) -> Option<PathBuf> {
    if crate::aware::pool::in_mta() {
        return imp::target(shortcut);
    }
    let shortcut = shortcut.to_path_buf();
    shell::in_sta(move || imp::target(&shortcut)).ok().flatten()
}

/// Recent as a listing: each item at its own path, newest first.
///
/// # Errors
///
/// When the shell can't read Windows' recent items.
pub fn listing(started: Instant) -> Result<fsx::Listing, shell::Error> {
    let own = own::Record::own().filter(|_| KEEPS.load(Ordering::Relaxed));
    let own = own.map(|record| record.read()).unwrap_or_default();
    let mut entries = items_of(own, shortcuts())?;
    fsx::add_sizes_on_disk(&mut entries);
    Ok(fsx::Listing::Items {
        location: PLACE.into(),
        entries,
        origins: Vec::new(),
        elapsed: fsx::ms_since(started),
    })
}

/// The items of Glint's `own` list and of Windows' `shortcuts`, each with when it was used: the ones still there,
/// newest first, each once.
///
/// # Errors
///
/// When the shell can't read the shortcuts.
fn items_of(own: Vec<(PathBuf, i64)>, shortcuts: Vec<(PathBuf, i64)>) -> Result<Vec<Entry>, shell::Error> {
    // The shell reads a shortcut, on a thread with an apartment of its own. Without one there is no thread to start.
    let asks_the_shell = !shortcuts.is_empty();
    let own = own.into_iter().map(|(file, at)| (imp::Used::File(file), at));
    let shortcuts = shortcuts.into_iter().map(|(link, at)| (imp::Used::Shortcut(link), at));
    let mut used: Vec<(imp::Used, i64)> = own.chain(shortcuts).collect();
    // A file that Glint opened is in both, noted by Windows a moment later. Either way it is listed once.
    used.sort_by_key(|(_, at)| Reverse(*at));
    if asks_the_shell {
        shell::in_sta(move || imp::items(&used))
    } else {
        Ok(imp::items(&used))
    }
}

/// Takes items out of Recent: out of Glint's own list, and out of Windows' by deleting their shortcuts, as File
/// Explorer's Remove from Recent does. The files themselves stay where they are.
///
/// # Errors
///
/// When Glint's list can't be written, or the task fails. A shortcut that can't be deleted is noted in the log.
pub async fn recent_forget(paths: Vec<String>) -> Result<(), shell::Error> {
    spawn_blocking(move || {
        let wanted: HashSet<String> = paths.iter().map(|p| p.to_lowercase()).collect();
        if let Some(record) = own::Record::own() {
            record.forget(&wanted)?;
        }
        let shortcuts = shortcuts();
        if shortcuts.is_empty() {
            return Ok(());
        }
        shell::in_sta(move || imp::forget(&shortcuts, &wanted))
    })
    .await?
}

mod imp {
    use super::{Entry, MOST, OsString, into_text};
    use glint_win::shell::Shortcut;
    use std::collections::HashSet;
    use std::path::{Path, PathBuf};

    /// Something that was used: a file by its path, as Glint's own list has it, or by the shortcut that Windows keeps
    /// to it.
    pub(super) enum Used {
        /// The file's path.
        File(PathBuf),
        /// The shortcut in Windows' Recent folder.
        Shortcut(PathBuf),
    }

    /// Where `shortcut` points, read through a shell link object that is reused from one shortcut to the next.
    fn target_with(link: &Shortcut, shortcut: &Path) -> Option<PathBuf> {
        link.load(shortcut).ok()?;
        let expanded = super::expand_vars_os(&link.raw_target()?);
        let bytes = expanded.as_encoded_bytes();
        (bytes.len() > 3 && (bytes.get(1) == Some(&b':') || bytes.starts_with(br"\\"))).then(|| expanded.into())
    }

    /// Where a shortcut points: a file or folder's path (None for one to something else, such as a
    /// control panel or a web page).
    pub(super) fn target(shortcut: &Path) -> Option<PathBuf> {
        target_with(&Shortcut::new().ok()?, shortcut)
    }

    pub(super) fn forget(shortcuts: &[(PathBuf, i64)], wanted: &HashSet<String>) {
        if wanted.is_empty() {
            return;
        }
        let Ok(link) = Shortcut::new() else {
            return;
        };
        for (shortcut, _) in shortcuts {
            let target = target_with(&link, shortcut);
            // The paths wanted come as text.
            if target.is_some_and(|t| wanted.contains(&into_text(t).to_lowercase()))
                && let Err(error) = std::fs::remove_file(shortcut)
            {
                crate::crash::note(format_args!(
                    "couldn't remove {} from Recent: {error}",
                    shortcut.display()
                ));
            }
        }
    }

    /// The items that were `used`, each with when, in the order given, each once: the ones still there. A shortcut is
    /// read through one shell link object, made when the first comes, so the thread needs an apartment only for those.
    pub(super) fn items(used: &[(Used, i64)]) -> Vec<Entry> {
        let mut seen = HashSet::new();
        let mut items = Vec::new();
        let mut drive_ok = [None::<bool>; 26];
        let mut link: Option<Option<Shortcut>> = None;
        for (used, opened) in used {
            if items.len() >= MOST {
                break;
            }
            let path = match used {
                Used::File(path) => path.clone(),
                Used::Shortcut(shortcut) => {
                    let link = link.get_or_insert_with(|| Shortcut::new().ok());
                    let Some(path) = link.as_ref().and_then(|link| target_with(link, shortcut)) else {
                        continue;
                    };
                    path
                }
            };
            // Each once, in any case: by its text in lower case, or as it is when it holds what a String can't.
            let key: OsString = path
                .to_str()
                .map_or_else(|| path.as_os_str().to_owned(), |text| text.to_lowercase().into());
            if !seen.insert(key) {
                continue;
            }
            // A share or a drive that isn't there now isn't waited for: its items are left out.
            // Cache per drive letter so we probe each drive at most once across the shortcut list.
            let is_reachable = match path.as_os_str().as_encoded_bytes() {
                [letter, b':', b'\\' | b'/', ..] if letter.is_ascii_alphabetic() => {
                    let idx = (letter.to_ascii_uppercase() - b'A') as usize;
                    *drive_ok[idx].get_or_insert_with(|| super::reachable(&path))
                }
                _ => super::reachable(&path),
            };
            if !is_reachable {
                continue;
            }
            let Some(found) = crate::fsx::stat(&path) else {
                continue;
            };
            items.push(Entry {
                name: path.file_name().unwrap_or(path.as_os_str()).to_os_string(),
                path: Some(path),
                dir: found.dir,
                size: found.size,
                modified: *opened,
                attrs: found.attrs,
                ..Entry::default()
            });
        }
        items
    }
}

/// Whether a path's drive is a local one that is there. What is on another computer is left out, as asking a share that is
/// gone can take half a minute.
fn reachable(path: &Path) -> bool {
    // Only its drive or its share is read as text.
    let path = into_text(path);
    if path.starts_with(r"\\") || fsx::on_other_computer(&path) {
        return false;
    }
    path.get(..3).is_some_and(|root| Path::new(root).exists())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_shortcuts_paths() {
        assert!(is_place("shell:recent") && !is_place(r"C:\Recent"));
        let mut root = std::env::var_os("SystemRoot").expect("SystemRoot is set");
        root.push(r"\a.txt");
        assert_eq!(expand_vars_os(std::ffi::OsStr::new(r"%SystemRoot%\a.txt")), root);
        assert!(!reachable(Path::new(r"\\server\share\a.txt")));
        assert!(reachable(Path::new(r"C:\Windows")));
    }

    /// The paths of `items`, as text.
    fn paths(items: &[Entry]) -> Vec<String> {
        let path = |item: &Entry| item.path.as_deref().map(into_text).unwrap_or_default();
        items.iter().map(path).collect()
    }

    #[test]
    fn glints_own_list_is_listed_without_windows_newest_first_and_only_what_is_there() {
        let scratch = crate::testing::Scratch::new("recent-own-items");
        let file = |name: &str| {
            let file = scratch.path().join(name);
            std::fs::write(&file, name).unwrap();
            file
        };
        let (old, new, big) = (file("old.txt"), file("new.txt"), file("a longer one.txt"));
        let gone = scratch.path().join("gone.txt");
        let own = vec![
            (new.clone(), 30),
            (gone, 25),
            (big.clone(), 20),
            (PathBuf::from(r"\\server\share\far.txt"), 15),
            (old.clone(), 10),
        ];
        // No shortcut: nothing asks the shell, so this thread needs no apartment.
        let items = items_of(own, Vec::new()).unwrap();
        assert_eq!(paths(&items), [into_text(&new), into_text(&big), into_text(&old)]);
        let dated: Vec<(i64, u64, bool)> = items.iter().map(|item| (item.modified, item.size, item.dir)).collect();
        assert_eq!(
            dated,
            [(30, 7, false), (20, 16, false), (10, 7, false)],
            "each is dated when it was used, and is as large as the file is"
        );
        assert_eq!(items[1].name, "a longer one.txt");
    }

    #[test]
    fn a_file_in_both_lists_is_listed_once_by_its_later_use() {
        let scratch = crate::testing::Scratch::new("recent-both");
        // Spelled as a shortcut spells it: %TEMP% can be an 8.3 path, and a shortcut keeps the long one.
        let long = std::fs::canonicalize(scratch.path()).unwrap();
        let folder = PathBuf::from(into_text(&long).trim_start_matches(r"\\?\"));
        let file = |name: &str| {
            let file = folder.join(name);
            std::fs::write(&file, name).unwrap();
            file
        };
        let (here, there, both) = (file("glint.txt"), file("windows.txt"), file("both.txt"));
        let links: Vec<PathBuf> = ["windows", "both"]
            .iter()
            .map(|name| scratch.path().join(format!("{name}.lnk")))
            .collect();
        let made = {
            let (links, targets) = (links.clone(), [there.clone(), both.clone()]);
            shell::in_sta(move || {
                for (link, target) in links.iter().zip(&targets) {
                    let shortcut = glint_win::shell::Shortcut::new().unwrap();
                    shortcut.set_target(target).unwrap();
                    shortcut.save(link).unwrap();
                }
            })
        };
        made.unwrap();
        let own = vec![(both.clone(), 40), (here.clone(), 20)];
        let shortcuts = vec![(links[1].clone(), 41), (links[0].clone(), 30)];
        let items = items_of(own, shortcuts).unwrap();
        assert_eq!(paths(&items), [into_text(&both), into_text(&there), into_text(&here)]);
        let dates: Vec<i64> = items.iter().map(|item| item.modified).collect();
        assert_eq!(dates, [41, 30, 20]);
    }

    #[test]
    fn what_recent_would_not_list_is_not_noted() {
        let scratch = crate::testing::Scratch::new("recent-noted");
        let record = own::Record::at(scratch.path().join("recent.jsonl"));
        let copy = crate::archive::extract::new_out_folder().unwrap().join("inside.txt");
        assert!(crate::archive::extract::is_ours(&copy));
        let real = PathBuf::from(r"C:\Work\real.txt");
        // A copy that Glint made to open it, a name without a folder, and a file on another computer.
        let others = [
            copy,
            PathBuf::from("bare.txt"),
            PathBuf::from(r"\\server\share\far.txt"),
        ];
        note_in(&record, &others, 4);
        assert!(
            !scratch.path().join("recent.jsonl").exists(),
            "nothing is written for them"
        );
        note_in(&record, &[&others[..], std::slice::from_ref(&real)].concat(), 5);
        assert_eq!(record.read(), vec![(real, 5)]);
    }

    #[test]
    fn nothing_is_kept_until_settings_says_so_and_never_in_a_test() {
        // Without a data folder, which only the app's start sets, there is no list of this PC's to write.
        assert!(own::Record::own().is_none());
        keep(true);
        used(&[PathBuf::from(r"C:\Work\real.txt")]);
        keep(false);
        assert_eq!(count(), 0);
        assert_eq!(clear().unwrap(), Vec::<u8>::new());
        assert!(put_back(b"{}").is_ok());
    }

    #[test]
    #[ignore = "a timing measurement: run it with --ignored --nocapture"]
    fn noting_a_use_following_a_rename_and_listing_a_full_list_cost_this_much() {
        let scratch = crate::testing::Scratch::new("recent-timing");
        let record = own::Record::at(scratch.path().join("recent.jsonl"));
        let file = |n: usize| {
            scratch
                .path()
                .join(format!("a file with a name of some length {n}.txt"))
        };
        for n in 0..500 {
            std::fs::write(file(n), "x").unwrap();
        }
        // The list is written anew on the way, which is the longest that one use can take.
        let mut noted: Vec<std::time::Duration> = (0..2_000)
            .map(|use_| {
                let used = [file(use_ % 500)];
                let started = Instant::now();
                note_in(&record, &used, i64::try_from(use_).unwrap());
                started.elapsed()
            })
            .collect();
        noted.sort_unstable();
        println!(
            "noting a use: {:?} in the middle, {:?} at most",
            noted[1_000], noted[1_999]
        );
        let moves: Moves = [(r"C:\Elsewhere\old.txt", r"C:\Elsewhere\new.txt")]
            .into_iter()
            .collect();
        let started = Instant::now();
        record.follow(&moves).unwrap();
        println!("a rename of a file that isn't in it: {:?}", started.elapsed());
        let started = Instant::now();
        let own = record.read();
        println!("reading a list of {}: {:?}", own.len(), started.elapsed());
        let started = Instant::now();
        let items = items_of(own, Vec::new()).unwrap();
        println!("looking for {} of its files: {:?}", items.len(), started.elapsed());
        assert_eq!(items.len(), MOST);
    }

    #[test]
    #[ignore = "reads this account's Recent Items"]
    fn lists_this_accounts_recent_items() {
        let items = items_of(Vec::new(), shortcuts()).unwrap();
        for item in items.iter().take(10) {
            println!("{} {} {:?}", item.modified, item.dir, item.path);
        }
        assert!(
            items
                .iter()
                .all(|i| i.path.as_ref().is_some_and(|p| Path::new(p).exists()))
        );
    }
}
