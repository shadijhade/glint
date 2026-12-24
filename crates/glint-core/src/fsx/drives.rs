//! The drives of this PC and its WSL distributions, with their names, file systems and sizes.

use crate::host::async_runtime::{JoinError, spawn_blocking};
use glint_model::paths::into_text;
use glint_win::network::mapped_share;
use glint_win::volumes::{self, DriveLetters, DriveType, NoDiskDialogs};
use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::AtomicU32;
use std::time::Instant;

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

/// The drives of this PC, on a thread of the engine's.
///
/// # Errors
///
/// When the task that lists the drives fails.
pub async fn list_drives() -> Result<Vec<Drive>, JoinError> {
    spawn_blocking(drives).await
}

/// For each of `paths`, in order, whether it can be read without starting a hard disk that stands still. A drive that
/// can't tell counts as awake.
///
/// # Errors
///
/// When the task that asks the drives fails.
pub async fn are_awake(paths: Vec<String>) -> Result<Vec<bool>, JoinError> {
    spawn_blocking(move || {
        let mut asked: HashMap<&str, bool> = HashMap::new();
        let mut is_awake = |path| {
            let Some(root) = <str>::get(path, ..3).filter(|root| root.ends_with(r":\")) else {
                return true;
            };
            *asked
                .entry(root)
                .or_insert_with(|| volumes::is_awake(Path::new(root)).unwrap_or(true))
        };
        paths.iter().map(|path| is_awake(path.as_str())).collect()
    })
    .await
}

pub(crate) fn drives() -> Vec<Drive> {
    // Static because a drive's thread can outlive the call that started it (see `ask_each`).
    static ASKED: AtomicU32 = AtomicU32::new(0);

    let letters: Vec<char> = DriveLetters::now().iter().collect();
    let mut list = ask_each(&letters, &ASKED, drive_info);
    list.extend(wsl_distros());
    list
}

/// Asks `info` about each drive on a thread of its own, for 800 ms in all: a sleeping network share or an empty
/// card reader can take seconds to answer, and shouldn't hold up the others. A drive that hasn't answered by then is
/// given without its name and size. So is one whose thread is still out from an earlier call (its bit in `asked`),
/// at once and without being asked again: a server that doesn't answer keeps the thread for some 20 seconds, and
/// every call in that time would leave one more waiting.
pub(super) fn ask_each(
    letters: &[char],
    asked: &'static AtomicU32,
    info: impl Fn(char) -> Drive + Clone + Send + 'static,
) -> Vec<Drive> {
    use std::sync::atomic::Ordering::SeqCst;
    use std::sync::mpsc;
    use std::time::Duration;

    let (tx, rx) = mpsc::channel();
    for (index, &letter) in letters.iter().enumerate() {
        let bit = 1 << (u32::from(letter) - u32::from('A'));
        if asked.fetch_or(bit, SeqCst) & bit != 0 {
            continue;
        }
        let (tx, info) = (tx.clone(), info.clone());
        crate::named_thread("drive-info", move || {
            // The letter can be asked again however this ended.
            let drive = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| info(letter)));
            asked.fetch_and(!bit, SeqCst);
            if let Ok(drive) = drive {
                let _ = tx.send((index, drive));
            }
        });
    }
    drop(tx);
    let deadline = Instant::now() + Duration::from_millis(800);
    let mut found: Vec<Option<Drive>> = letters.iter().map(|_| None).collect();
    while let Ok((index, drive)) = rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
        found[index] = Some(drive);
    }
    letters
        .iter()
        .zip(found)
        .map(|(letter, drive)| {
            drive.unwrap_or_else(|| Drive {
                path: format!("{letter}:\\"),
                label: String::new(),
                kind: DriveKind::Unknown,
                fs: String::new(),
                total: 0,
                free: 0,
            })
        })
        .collect()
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

fn drive_info(letter: char) -> Drive {
    let path = format!("{letter}:\\");
    let root = Path::new(&path);
    // No "There is no disk in the drive" dialogs for empty card readers.
    let _dialogs = NoDiskDialogs::on_this_thread();
    let kind = match volumes::drive_type(root) {
        DriveType::Removable => DriveKind::Removable,
        DriveType::Fixed => DriveKind::Fixed,
        DriveType::Remote => DriveKind::Network,
        DriveType::CdRom => DriveKind::Cdrom,
        DriveType::RamDisk => DriveKind::Ram,
        DriveType::Unknown | DriveType::NoRoot => DriveKind::Unknown,
    };
    let names = volumes::volume_names(root).unwrap_or_default();
    let space = volumes::space(root).unwrap_or_default();
    // A drive's names are shown, so they are text.
    let mut label = into_text(names.label);
    if kind == DriveKind::Network && label.is_empty() {
        // Mapped drives are best known by their share, e.g. \\server\projects.
        if let Some(share) = mapped_share(letter) {
            label = into_text(share);
        }
    }
    Drive {
        path,
        label,
        kind,
        fs: into_text(names.file_system),
        total: space.total,
        free: space.available,
    }
}
