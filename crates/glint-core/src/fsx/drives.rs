//! The drives of this PC, the phones that are plugged in and its WSL distributions, with their names, file systems and
//! sizes.

use crate::host::async_runtime::{JoinError, spawn_blocking};
use glint_model::paths::{base_name, into_text};
use glint_win::com::Sta;
use glint_win::disks::{self, Bus, Connection};
use glint_win::network::mapped_share;
use glint_win::shell::device;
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
    /// A fixed disk to Windows that can be taken out, such as a USB hard disk or SSD, with the number that Windows has for
    /// the disk. The drives with the same one are its partitions, and go together.
    External(u32),
    /// A removable drive, such as a USB stick or a card.
    Removable,
    /// A mapped network drive.
    Network,
    /// An optical drive.
    Cdrom,
    /// A RAM disk.
    Ram,
    /// A phone, a camera or a player.
    Device,
    /// A WSL distribution.
    Wsl,
    /// Anything else, or a drive Windows didn't answer for.
    Unknown,
}

impl DriveKind {
    /// Whether it is on a hard disk or an SSD of this PC, one that can be taken out too.
    #[must_use]
    pub const fn is_hard_disk(self) -> bool {
        matches!(self, Self::Fixed | Self::External(_))
    }
}

/// A drive, a phone or a WSL distribution.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Drive {
    /// Root path, e.g. "C:\", "shell:Devices\Pixel 8" or "\\wsl.localhost\Ubuntu".
    pub path: String,
    /// The volume label, or a phone's name. For a mapped drive without one, its share. Empty when unknown.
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

    /// The phone, camera or player at `path` when only its name is known.
    fn device(path: &str) -> Drive {
        Drive {
            path: path.to_owned(),
            label: base_name(path).to_owned(),
            kind: DriveKind::Device,
            fs: String::new(),
            total: 0,
            free: 0,
        }
    }
}

/// What wasn't quick enough for the list of the drives.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Late {
    /// A drive or a phone that is in the list, with what it says of itself.
    Drive(Drive),
    /// All the phones that are plugged in. The list has those that were found before.
    Devices(Vec<Drive>),
}

/// The drives of this PC, on a thread of the engine's. A drive that is slow to answer is in the list as it was known
/// before, or without its name and size, and `late` is given what it says once it has answered. So it is given the phones
/// when Windows is slow to find them.
///
/// # Errors
///
/// When the task that lists the drives fails.
pub async fn list_drives(late: impl Fn(Late) + Clone + Send + 'static) -> Result<Vec<Drive>, JoinError> {
    // Static because a drive's thread can outlive the call that started it.
    static ASKED: Asked<char, Drive> = Asked::new();

    spawn_blocking(move || {
        let letters: Vec<char> = DriveLetters::now().iter().collect();
        // The two are looked for at the same time, as either can take as long as a list waits.
        let (mut list, found) = std::thread::scope(|scope| {
            let late_too = late.clone();
            let found = scope.spawn(move || devices(&late_too));
            let answered = move |drive| late(Late::Drive(drive));
            let info = |&letter: &char, so_far: &dyn Fn(&Drive)| drive_info(letter, so_far);
            let drives = ask_each(&letters, &ASKED, info, &answered, WAITS);
            (drives, found.join().unwrap_or_default())
        });
        for (drive, &letter) in list.iter_mut().zip(&letters) {
            drive.get_or_insert_with(|| Drive::unknown(letter));
        }
        list.into_iter().flatten().chain(found).chain(wsl_distros()).collect()
    })
    .await
}

/// The phones, cameras and players that are plugged in, which have no letter. How much there is on one is known a little
/// later, as it has to be asked, and `late` is given it then.
pub(super) fn devices(late: &(impl Fn(Late) + Clone + Send + 'static)) -> Vec<Drive> {
    // What is plugged in while Windows looks for them may be missed, and the list that is wanted then is for that one.
    static FOUND: Asked<(), Vec<String>> = Asked::again_for_each();
    static ASKED: Asked<String, Drive> = Asked::new();

    /// Each of `found` with the space it had when it was asked last, while it is asked again.
    fn shown(found: &[String], late: &(impl Fn(Late) + Clone + Send + 'static)) -> Vec<Drive> {
        let late = late.clone();
        let answered = move |drive| late(Late::Drive(drive));
        let known = ask_each(found, &ASKED, |path, _| device_info(path), &answered, Duration::ZERO);
        let drives = known.into_iter().zip(found);
        drives
            .map(|(drive, path)| drive.unwrap_or_else(|| Drive::device(path)))
            .collect()
    }
    /// The paths of those that Windows finds.
    fn find() -> Vec<String> {
        let found = Sta::enter().and_then(|_apartment| device::devices());
        let found = found.unwrap_or_else(|error| {
            crate::crash::note(format_args!("phones can't be listed: {error}"));
            Vec::new()
        });
        found.into_iter().map(into_text).collect()
    }
    let come = {
        let late = late.clone();
        move |found: Vec<String>| late(Late::Devices(shown(&found, &late)))
    };
    let found = ask_each(&[()], &FOUND, |(), _| find(), &come, WAITS);
    shown(&found.into_iter().flatten().flatten().collect::<Vec<_>>(), late)
}

/// What the phone at `path` says of itself: the space of all its storages. It has none while it is locked.
fn device_info(path: &str) -> Drive {
    let mut drive = Drive::device(path);
    let storages = Sta::enter().and_then(|_apartment| device::list(Path::new(path)));
    for space in storages.iter().flatten().filter_map(|storage| storage.space) {
        drive.total = drive.total.saturating_add(space.total);
        drive.free = drive.free.saturating_add(space.available);
    }
    drive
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

/// What the drives were asked and what they said, over all calls: a `T` for each, by the `K` that it goes by.
pub(super) struct Asked<K, T> {
    drives: Mutex<BTreeMap<K, Asking<T>>>,
    /// Told whenever a drive's thread is back.
    back: Condvar,
    /// Whether a thread that is out asks again when another list wants the drive meanwhile.
    again_for_each: bool,
}

/// A drive in [`Asked`].
struct Asking<T> {
    /// Since when its thread is out, while it is.
    out: Option<Instant>,
    /// Whether that thread has to ask again.
    again: bool,
    /// What it said last, or as much as its thread knows before the first answer.
    said: Option<T>,
    /// The lists that didn't wait for its thread, to be told what it says.
    lists: Vec<Box<dyn Fn(T) + Send>>,
}

impl<T> Default for Asking<T> {
    fn default() -> Self {
        Asking {
            out: None,
            again: false,
            said: None,
            lists: Vec::new(),
        }
    }
}

impl<K: Ord, T: Clone> Asked<K, T> {
    pub(super) const fn new() -> Self {
        Self::with(false)
    }

    /// One whose thread, while it is out, asks again for each list that wants what is so by then.
    pub(super) const fn again_for_each() -> Self {
        Self::with(true)
    }

    const fn with(again_for_each: bool) -> Self {
        Asked {
            drives: Mutex::new(BTreeMap::new()),
            back: Condvar::new(),
            again_for_each,
        }
    }

    fn drives(&self) -> MutexGuard<'_, BTreeMap<K, Asking<T>>> {
        self.drives.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The thread that went out for `key` at `since` knows this much, and still waits for the disk.
    fn knows(&self, key: &K, since: Instant, so_far: &T) {
        let mut drives = self.drives();
        if let Some(drive) = drives.get_mut(key).filter(|drive| drive.out == Some(since)) {
            drive.said.get_or_insert_with(|| so_far.clone());
        }
    }

    /// The thread that went out for `key` at `since` is back, with what the drive said. False when it has to ask again.
    fn heard(&self, key: &K, since: Instant, said: Option<T>) -> bool {
        let mut drives = self.drives();
        // A letter can stand for another drive by now, which has a thread of its own.
        let Some(drive) = drives.get_mut(key).filter(|drive| drive.out == Some(since)) else {
            return true;
        };
        if std::mem::take(&mut drive.again) {
            return false;
        }
        // The drive can be asked again however this ended.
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
        true
    }
}

/// Asks `info` about each drive on a thread of its own, and waits for it at most as long as `waits`: a sleeping network
/// share or an empty card reader can take seconds to answer, and shouldn't hold up the others. A drive that hasn't
/// answered by then is given as it was known before, or with as much as `info` has told of it, or as `None`, and `late` is
/// given what it says once it has. One whose thread is still out from an earlier call isn't asked again: a server that
/// doesn't answer keeps the thread for some 20 seconds, and every call in that time would leave one more waiting.
pub(super) fn ask_each<K: Ord + Clone + Send + 'static, T: Clone + Send + 'static>(
    keys: &[K],
    asked: &'static Asked<K, T>,
    info: impl Fn(&K, &dyn Fn(&T)) -> T + Clone + Send + 'static,
    late: &(impl Fn(T) + Clone + Send + 'static),
    waits: Duration,
) -> Vec<Option<T>> {
    let mut drives = asked.drives();
    // Under the letter of a drive that was taken out there can be another one next time.
    drives.retain(|key, _| keys.contains(key));
    for key in keys {
        let drive = drives.entry(key.clone()).or_default();
        if drive.out.is_some() {
            drive.again = asked.again_for_each;
        } else {
            let since = Instant::now();
            drive.out = Some(since);
            let (key, info) = (key.clone(), info.clone());
            crate::named_thread("drive-info", move || {
                let so_far = |drive: &T| asked.knows(&key, since, drive);
                let ask = || std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| info(&key, &so_far)));
                while !asked.heard(&key, since, ask().ok()) {}
            });
        }
    }
    loop {
        let left = drives.values().filter_map(|drive| drive.out);
        let left = left.map(|since| waits.saturating_sub(since.elapsed())).max();
        let Some(left) = left.filter(|left| !left.is_zero()) else {
            break;
        };
        let waited = asked.back.wait_timeout(drives, left);
        drives = waited.unwrap_or_else(PoisonError::into_inner).0;
    }
    let given = |key: &K| {
        let drive = drives.entry(key.clone()).or_default();
        if drive.out.is_some() {
            drive.lists.push(Box::new(late.clone()));
        }
        drive.said.clone()
    };
    keys.iter().map(given).collect()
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

/// The number of the disk that the volume at `root` is on, if that disk can be taken out while the PC runs.
pub(crate) fn external_disk(root: &Path) -> Option<u32> {
    let disk = disks::number(root).ok()?;
    let windows = std::env::var_os("SystemRoot")?;
    let runs_windows = disks::number(Path::new(&windows).ancestors().last()?).is_ok_and(|number| number == disk);
    can_be_taken_out(disks::connection(root).ok()?, runs_windows).then_some(disk)
}

/// Whether a disk that is connected so can be taken out while the PC runs. `runs_windows` is for the one with Windows on
/// it, which a stick or a USB disk can be as well.
///
/// Windows' word alone isn't enough. It also expects a SATA disk in the PC to leave where the port can do that, which many
/// mainboards say of all their ports, so only what is made for being plugged in and out counts.
const fn can_be_taken_out(disk: Connection, runs_windows: bool) -> bool {
    let is_plugged_in = matches!(disk.bus, Bus::Usb | Bus::FireWire | Bus::Sd);
    is_plugged_in && disk.leaves && !runs_windows
}

/// What a drive says of itself. `so_far` is told its kind, for which no disk has to start: of a fixed one not yet whether
/// it can be taken out, as the disk is asked for that.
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
    if drive.kind == DriveKind::Fixed
        && let Some(disk) = external_disk(root)
    {
        drive.kind = DriveKind::External(disk);
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_disk_that_is_plugged_in_can_be_taken_out() {
        let can = |bus, leaves, runs_windows| can_be_taken_out(Connection { bus, leaves }, runs_windows);
        assert!(can(Bus::Usb, true, false), "a USB hard disk");
        assert!(can(Bus::FireWire, true, false) && can(Bus::Sd, true, false));
        assert!(!can(Bus::Usb, false, false), "a USB disk that is built in");
        assert!(!can(Bus::Usb, true, true), "Windows runs from it");
        // As Windows says of every disk at a SATA port that can be plugged while the PC runs.
        assert!(!can(Bus::Other, true, false), "a disk in the PC");
        assert!(!can(Bus::Other, false, false));
    }

    #[test]
    fn windows_own_disk_stays() {
        let windows = std::env::var_os("SystemRoot").expect("SystemRoot is set");
        let root = Path::new(&windows).ancestors().last().expect("a root");
        assert_eq!(external_disk(root), None);
        assert!(DriveKind::External(1).is_hard_disk() && !DriveKind::Removable.is_hard_disk());
    }
}
