//! The drives of this PC and its WSL distributions, with their names, file systems and sizes.

use crate::host::async_runtime::{JoinError, spawn_blocking};
use glint_model::paths::nul_terminated;
use std::sync::atomic::AtomicU32;
use std::time::Instant;

/// What kind of volume a [`Drive`] is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DriveKind {
    Fixed,
    Removable,
    Network,
    Cdrom,
    Ram,
    Wsl,
    Unknown,
}

/// A drive, or a WSL distribution.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Drive {
    /// Root path, e.g. "C:\" or "\\wsl.localhost\Ubuntu".
    pub path: String,
    pub label: String,
    pub kind: DriveKind,
    pub fs: String,
    pub total: u64,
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

pub(crate) fn drives() -> Vec<Drive> {
    use windows::Win32::Storage::FileSystem::GetLogicalDrives;
    // Static because a drive's thread can outlive the call that started it (see `ask_each`).
    static ASKED: AtomicU32 = AtomicU32::new(0);

    // SAFETY: the call takes nothing and returns a bit mask.
    let mask = unsafe { GetLogicalDrives() };
    let letters: Vec<char> = (0..26u8)
        .filter(|i| mask & (1 << i) != 0)
        .map(|i| (b'A' + i) as char)
        .collect();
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
        if let Some(name) = crate::verbs::reg::get_string(&format!(r"{lxss}\{sub}"), "DistributionName") {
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
    use windows::Win32::NetworkManagement::WNet::WNetGetConnectionW;
    use windows::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW, GetVolumeInformationW};
    use windows::Win32::System::Diagnostics::Debug::{SEM_FAILCRITICALERRORS, SetThreadErrorMode};
    use windows::core::{PCWSTR, PWSTR};

    let path = format!("{letter}:\\");
    let root = nul_terminated(&path);
    let mut label = [0u16; 261];
    let mut fs = [0u16; 261];
    let (mut free, mut total) = (0u64, 0u64);
    // SAFETY: `root` is NUL-terminated and outlives the calls; the two name buffers go as slices, with their lengths;
    // `free` and `total` are locals the last call writes.
    let kind = unsafe {
        // No "There is no disk in the drive" dialogs for empty card readers.
        let _ = SetThreadErrorMode(SEM_FAILCRITICALERRORS, None);
        let kind = match GetDriveTypeW(PCWSTR(root.as_ptr())) {
            2 => DriveKind::Removable,
            3 => DriveKind::Fixed,
            4 => DriveKind::Network,
            5 => DriveKind::Cdrom,
            6 => DriveKind::Ram,
            _ => DriveKind::Unknown,
        };
        let _ = GetVolumeInformationW(PCWSTR(root.as_ptr()), Some(&mut label), None, None, None, Some(&mut fs));
        let _ = GetDiskFreeSpaceExW(PCWSTR(root.as_ptr()), Some(&raw mut free), Some(&raw mut total), None);
        kind
    };
    let text = |buf: &[u16]| String::from_utf16_lossy(&buf[..buf.iter().position(|&c| c == 0).unwrap_or(buf.len())]);
    let mut label = text(&label);
    if kind == DriveKind::Network && label.is_empty() {
        // Mapped drives are best known by their share, e.g. \\server\projects.
        let local = nul_terminated(format!("{letter}:"));
        let mut remote = [0u16; 512];
        let mut len = u32::try_from(remote.len()).unwrap_or(u32::MAX);
        // SAFETY: `local` is NUL-terminated and outlives the call; `remote` is 512 units long and `len` says so.
        if unsafe { WNetGetConnectionW(PCWSTR(local.as_ptr()), Some(PWSTR(remote.as_mut_ptr())), &raw mut len) }.is_ok()
        {
            label = text(&remote);
        }
    }
    Drive {
        path,
        label,
        kind,
        fs: text(&fs),
        total,
        free,
    }
}
