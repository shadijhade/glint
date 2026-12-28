//! The drives of this PC and its WSL distributions, with their names, file systems and sizes.

use crate::host::async_runtime::{JoinError, spawn_blocking};
use glint_model::paths::into_text;
use glint_win::network::mapped_share;
use glint_win::volumes::{self, DriveLetters, DriveType, NoDiskDialogs};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// What kind of volume a [`Drive`] is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DriveKind {
    /// A fixed disk.
    Fixed,
    /// A removable drive, such as a USB stick or a card.
    Removable,
    /// A mapped network drive.
    Network,
    /// An optical drive.
    Cdrom,
    /// A RAM disk.
    Ram,
    /// A WSL distribution.
    Wsl,
    /// Anything else, or a drive Windows didn't answer for.
    Unknown,
}

/// A drive, or a WSL distribution.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Drive {
    /// Root path, e.g. "C:\" or "\\wsl.localhost\Ubuntu".
    pub path: String,
    /// The volume label. For a mapped drive without one, its share. Empty when unknown.
    pub label: String,
    /// What kind of volume it is.
    pub kind: DriveKind,
    /// The file system's name, such as "NTFS". Empty when unknown.
    pub fs: String,
    /// The volume's size in bytes. 0 when unknown.
    pub total: u64,
    /// The bytes available to this account. 0 when unknown.
    pub free: u64,
}

impl Drive {
    /// The drive of this letter when nothing is known of it.
    fn unknown(letter: char) -> Drive {
        Drive {
            path: format!("{letter}:\\"),
            label: String::new(),
            kind: DriveKind::Unknown,
            fs: String::new(),
            total: 0,
            free: 0,
        }
    }
}

/// The drives of this PC, on a thread of the engine's. A drive that is slow to answer is in the list as it was known
/// before, or without its name and size, and `late` is given what it says once it has answered.
///
/// # Errors
///
/// When the task that lists the drives fails.
pub async fn list_drives(late: impl Fn(Drive) + Clone + Send + 'static) -> Result<Vec<Drive>, JoinError> {
    // Static because a drive's thread can outlive the call that started it.
    static ASKED: Asked = Asked::new();

    spawn_blocking(move || {
        let letters: Vec<char> = DriveLetters::now().iter().collect();
        let mut list = ask_each(&letters, &ASKED, drive_info, &late);
        list.extend(wsl_distros());
        list
    })
    .await
}

/// For each of `paths`, in order, whether [`is_awake`] says that it can be read.
///
/// # Errors
///
/// When the task that asks the drives fails.
pub async fn are_awake(paths: Vec<String>) -> Result<Vec<bool>, JoinError> {
    spawn_blocking(move || {
        let mut asked: HashMap<&str, bool> = HashMap::new();
        let mut is_awake = |path| {
            let root = root_of(path)?;
            Some(*asked.entry(root).or_insert_with(|| is_awake(root)))
        };
        paths.iter().map(|path| is_awake(path).unwrap_or(true)).collect()
    })
    .await
}

/// Whether `path` can be read without starting a hard disk that stands still. A drive that can't tell counts as awake.
#[must_use]
pub fn is_awake(path: &str) -> bool {
    root_of(path).is_none_or(|root| volumes::is_awake(Path::new(root)).unwrap_or(true))
}

/// The root of the drive that `path` is on, if it begins with a letter.
fn root_of(path: &str) -> Option<&str> {
    path.get(..3).filter(|root| root.ends_with(r":\"))
}

/// How long a list of the drives waits for each of them.
pub(super) const WAITS: Duration = Duration::from_millis(800);

/// What the drives were asked and what they said, over all calls.
pub(super) struct Asked {
    drives: Mutex<BTreeMap<char, Asking>>,
    /// Told whenever a drive's thread is back.
    back: Condvar,
}

/// A drive in [`Asked`].
#[derive(Default)]
struct Asking {
    /// Since when its thread is out, while it is.
    out: Option<Instant>,
    /// What it said last, or as much as its thread knows before the first answer.
    said: Option<Drive>,
    /// The lists that didn't wait for its thread, to be told what it says.
    lists: Vec<Box<dyn Fn(Drive) + Send>>,
}

impl Asked {
    pub(super) const fn new() -> Self {
        Asked {
            drives: Mutex::new(BTreeMap::new()),
            back: Condvar::new(),
        }
    }

    fn drives(&self) -> MutexGuard<'_, BTreeMap<char, Asking>> {
        self.drives.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The thread that went out for `letter` at `since` knows this much, and still waits for the disk.
    fn knows(&self, letter: char, since: Instant, so_far: &Drive) {
        let mut drives = self.drives();
        if let Some(drive) = drives.get_mut(&letter).filter(|drive| drive.out == Some(since)) {
            drive.said.get_or_insert_with(|| so_far.clone());
        }
    }

    /// The thread that went out for `letter` at `since` is back, with what the drive said.
    fn heard(&self, letter: char, since: Instant, said: Option<Drive>) {
        let mut drives = self.drives();
        // The letter can stand for another drive by now, which has a thread of its own.
        let Some(drive) = drives.get_mut(&letter).filter(|drive| drive.out == Some(since)) else {
            return;
        };
        // The letter can be asked again however this ended.
        drive.out = None;
        let lists = std::mem::take(&mut drive.lists);
        if said.is_some() {
            drive.said.clone_from(&said);
        }
        drop(drives);
        self.back.notify_all();
        if let Some(said) = said {
            for late in lists {
                late(said.clone());
            }
        }
    }
}

/// Asks `info` about each drive on a thread of its own, and waits at most [`WAITS`] for it: a sleeping network share or
/// an empty card reader can take seconds to answer, and shouldn't hold up the others. A drive that hasn't answered by
/// then is given as it was known before, or with as much as `info` has told of it, and `late` is given what it says once
/// it has. One whose thread is still out from an earlier call isn't asked again: a server that doesn't answer keeps the
/// thread for some 20 seconds, and every call in that time would leave one more waiting.
pub(super) fn ask_each(
    letters: &[char],
    asked: &'static Asked,
    info: impl Fn(char, &dyn Fn(&Drive)) -> Drive + Clone + Send + 'static,
    late: &(impl Fn(Drive) + Clone + Send + 'static),
) -> Vec<Drive> {
    let mut drives = asked.drives();
    // Under the letter of a drive that was taken out there can be another one next time.
    drives.retain(|letter, _| letters.contains(letter));
    for &letter in letters {
        let drive = drives.entry(letter).or_default();
        if drive.out.is_none() {
            let since = Instant::now();
            drive.out = Some(since);
            let info = info.clone();
            crate::named_thread("drive-info", move || {
                let so_far = |drive: &Drive| asked.knows(letter, since, drive);
                let said = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| info(letter, &so_far)));
                asked.heard(letter, since, said.ok());
            });
        }
    }
    loop {
        let left = drives.values().filter_map(|drive| drive.out);
        let left = left.map(|since| WAITS.saturating_sub(since.elapsed())).max();
        let Some(left) = left.filter(|left| !left.is_zero()) else {
            break;
        };
        let waited = asked.back.wait_timeout(drives, left);
        drives = waited.unwrap_or_else(PoisonError::into_inner).0;
    }
    let given = |&letter: &char| {
        let drive = drives.entry(letter).or_default();
        if drive.out.is_some() {
            drive.lists.push(Box::new(late.clone()));
        }
        drive.said.clone().unwrap_or_else(|| Drive::unknown(letter))
    };
    letters.iter().map(given).collect()
}

/// Installed WSL Linux distributions (`\\wsl.localhost\<name>`), read directly from the registry in
/// sub-millisecond time without waking the WSL2 VM.
fn wsl_distros() -> Vec<Drive> {
    use windows_registry::CURRENT_USER;

    let lxss = r"Software\Microsoft\Windows\CurrentVersion\Lxss";
    let Ok(root) = CURRENT_USER.open(lxss) else {
        return Vec::new();
    };
    let mut distros = Vec::new();
    for sub in root.keys().into_iter().flatten().take(64) {
        if !sub.starts_with('{') {
            continue;
        }
        if let Some(name) = glint_win::registry::get_string(&format!(r"{lxss}\{sub}"), "DistributionName") {
            let trimmed = name.trim();
            if !trimmed.is_empty() && !trimmed.to_ascii_lowercase().starts_with("docker-desktop") {
                distros.push(Drive {
                    path: format!(r"\\wsl.localhost\{trimmed}"),
                    label: trimmed.to_string(),
                    kind: DriveKind::Wsl,
                    fs: "WSL".into(),
                    total: 0,
                    free: 0,
                });
            }
        }
    }
    distros.sort_by_key(|d| d.label.to_ascii_lowercase());
    distros
}

/// What a drive says of itself. `so_far` is told its kind, for which no disk has to start.
fn drive_info(letter: char, so_far: &dyn Fn(&Drive)) -> Drive {
    let mut drive = Drive::unknown(letter);
    let path = drive.path.clone();
    let root = Path::new(&path);
    // No "There is no disk in the drive" dialogs for empty card readers.
    let _dialogs = NoDiskDialogs::on_this_thread();
    drive.kind = match volumes::drive_type(root) {
        DriveType::Removable => DriveKind::Removable,
        DriveType::Fixed => DriveKind::Fixed,
        DriveType::Remote => DriveKind::Network,
        DriveType::CdRom => DriveKind::Cdrom,
        DriveType::RamDisk => DriveKind::Ram,
        DriveType::Unknown | DriveType::NoRoot => DriveKind::Unknown,
    };
    so_far(&drive);
    let names = volumes::volume_names(root).unwrap_or_default();
    let space = volumes::space(root).unwrap_or_default();
    // A drive's names are shown, so they are text.
    drive.label = into_text(names.label);
    if drive.kind == DriveKind::Network && drive.label.is_empty() {
        // Mapped drives are best known by their share, e.g. \\server\projects.
        if let Some(share) = mapped_share(letter) {
            drive.label = into_text(share);
        }
    }
    drive.fs = into_text(names.file_system);
    drive.total = space.total;
    drive.free = space.available;
    drive
}
