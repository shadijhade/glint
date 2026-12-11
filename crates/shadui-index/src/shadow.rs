//! Windows' shadow copies, which are System Restore's restore points and backups' snapshots. Each is a whole
//! volume as it was, readable at its own device path (\\?\GLOBALROOT\Device\HarddiskVolumeShadowCopyN\) with
//! every file's own permissions. VSS lists them only for an administrator, so the service answers
//! (`Request::Snapshots`). Without it, `probe` finds the copies' devices by name, which any user may see,
//! matches each to its drive by serial number and dates it by the newest entry at its top.

#![forbid(unsafe_code)]

use serde::{Deserialize, Serialize};

/// Where shadow copies' devices are, as a path.
pub const DEVICES: &str = r"\\?\GLOBALROOT\Device\";

/// A shadow copy of one volume.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    /// Its top: \\?\GLOBALROOT\Device\HarddiskVolumeShadowCopyN\.
    pub root: String,
    /// The drive it's a copy of ("C:"), "" for a volume without a letter.
    pub drive: String,
    /// When it was taken (Unix ms, 0 when unknown).
    pub created: i64,
    /// VSS's own time; false when it's from the copy's newest entry (a little before, at most).
    pub exact: bool,
}

/// Newest first, each copy once.
#[must_use]
pub fn sorted(mut all: Vec<Snapshot>) -> Vec<Snapshot> {
    all.sort_by(|a, b| {
        b.created
            .cmp(&a.created)
            .then_with(|| number(&b.root).cmp(&number(&a.root)))
    });
    let mut seen = std::collections::HashSet::new();
    all.retain(|s| seen.insert(s.root.to_ascii_lowercase()));
    all
}

/// The N of `HarddiskVolumeShadowCopyN`: Windows numbers them as they're made (and again from 1 at boot).
fn number(root: &str) -> u64 {
    let digits: String = root
        .trim_end_matches('\\')
        .chars()
        .rev()
        .take_while(char::is_ascii_digit)
        .collect();
    digits.chars().rev().collect::<String>().parse().unwrap_or(0)
}

#[cfg(windows)]
pub use imp::{ListError, devices, list, probe};

#[cfg(windows)]
mod imp {
    use super::{DEVICES, Snapshot, sorted};
    use crate::proto::unix_ms;
    use crate::win;
    use std::os::windows::fs::MetadataExt;
    use windows::Win32::Foundation::E_ACCESSDENIED;

    /// Why VSS doesn't list the shadow copies.
    #[derive(Debug, thiserror::Error)]
    pub enum ListError {
        /// The caller isn't an administrator.
        #[error("Listing shadow copies takes an administrator")]
        NotAdministrator,
        /// VSS returned an error.
        #[error("Windows' shadow copies can't be listed: {}", .0.message())]
        Vss(#[from] windows::core::Error),
    }

    /// Through VSS: every shadow copy of every volume, with the time VSS took it. Takes an administrator
    /// (the service).
    ///
    /// # Errors
    ///
    /// `NotAdministrator` when the caller isn't one, and `Vss` when VSS fails to list the copies.
    pub fn list() -> Result<Vec<Snapshot>, ListError> {
        let vss = win::Vss::open()?;
        collect(win::volume_names(), |volume| {
            vss.copies_of(volume)
                .map(|copies| copies.into_iter().map(|copy| (copy.device, copy.created)).collect())
        })
    }

    /// Every copy of each volume, asking `copies_of` for one volume's (its device and when it was taken).
    /// A volume with no copies, or one Windows doesn't copy, adds none; any other failure is kept and
    /// returned after every volume was asked, so a broken VSS isn't read as no copies.
    ///
    /// # Errors
    ///
    /// `NotAdministrator` as soon as a volume's copies can't be listed for that, and `Vss` with the
    /// first failure of any other kind.
    pub(super) fn collect(
        volumes: Vec<String>,
        mut copies_of: impl FnMut(&str) -> windows::core::Result<Vec<(String, i64)>>,
    ) -> Result<Vec<Snapshot>, ListError> {
        use windows::Win32::Storage::Vss::{
            VSS_E_OBJECT_NOT_FOUND, VSS_E_VOLUME_NOT_SUPPORTED, VSS_E_VOLUME_NOT_SUPPORTED_BY_PROVIDER,
        };
        let mut out = Vec::new();
        let mut failure = None;
        for volume in volumes {
            let copies = match copies_of(&volume) {
                Ok(copies) => copies,
                Err(e) if e.code() == E_ACCESSDENIED => {
                    return Err(ListError::NotAdministrator);
                }
                // No copies for this volume, or a volume Windows doesn't copy.
                Err(e)
                    if [
                        VSS_E_OBJECT_NOT_FOUND,
                        VSS_E_VOLUME_NOT_SUPPORTED,
                        VSS_E_VOLUME_NOT_SUPPORTED_BY_PROVIDER,
                    ]
                    .contains(&e.code()) =>
                {
                    continue;
                }
                Err(e) => {
                    failure.get_or_insert(e);
                    continue;
                }
            };
            let drive = drive_of(&volume);
            for (device, created) in copies.into_iter().filter(|(device, _)| !device.is_empty()) {
                out.push(Snapshot {
                    root: format!("{}\\", device.trim_end_matches('\\')),
                    drive: drive.clone(),
                    created: unix_ms(created),
                    exact: true,
                });
            }
        }
        match failure {
            Some(e) => Err(ListError::Vss(e)),
            None => Ok(sorted(out)),
        }
    }

    /// The drive letter a volume has ("C:"), or "".
    fn drive_of(volume: &str) -> String {
        win::volume_mount_paths(volume)
            .unwrap_or_default()
            .into_iter()
            .find(|p| p.len() == 3 && p.ends_with(":\\"))
            .map(|p| p.trim_end_matches('\\').to_ascii_uppercase())
            .unwrap_or_default()
    }

    /// Without an administrator: the copies' devices by name, each matched to its drive by serial number
    /// (a copy has its volume's) and dated by the newest entry at its top.
    #[must_use]
    pub fn probe() -> Vec<Snapshot> {
        let drives: Vec<(u32, String)> = win::fixed_drives()
            .filter_map(|letter| Some((serial(&format!(r"{letter}:\"))?, format!("{letter}:"))))
            .collect();
        let mut out = Vec::new();
        for name in devices() {
            let root = format!("{DEVICES}{name}\\");
            let Some(serial) = serial(&root) else { continue };
            let drive = drives
                .iter()
                .find(|(s, _)| *s == serial)
                .map(|(_, d)| d.clone())
                .unwrap_or_default();
            out.push(Snapshot {
                created: newest_entry(&root),
                root,
                drive,
                exact: false,
            });
        }
        sorted(out)
    }

    fn serial(root: &str) -> Option<u32> {
        win::volume_information(root).ok().map(|(serial, _)| serial)
    }

    /// The names in \Device that are shadow copies (`HarddiskVolumeShadowCopyN`), sorted: one read that any user may
    /// make, and a name comes or goes as a copy is made or deleted (Windows doesn't use a number again until it
    /// restarts).
    #[must_use]
    pub fn devices() -> Vec<String> {
        let mut out: Vec<String> = win::object_directory(r"\Device")
            .unwrap_or_default()
            .into_iter()
            .filter(|name| name.starts_with("HarddiskVolumeShadowCopy"))
            .collect();
        out.sort();
        out
    }

    /// The newest last-written time among what's at a copy's top (System Volume Information, where VSS
    /// writes as it takes one, among them): when the copy was taken, or a little before.
    fn newest_entry(root: &str) -> i64 {
        let entries = std::fs::read_dir(root).into_iter().flatten().flatten();
        let written = entries.filter_map(|entry| i64::try_from(entry.metadata().ok()?.last_write_time()).ok());
        unix_ms(written.max().unwrap_or(0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn newest_first_each_once() {
        let at = |n: u32, created: i64| Snapshot {
            root: format!(r"{DEVICES}HarddiskVolumeShadowCopy{n}\"),
            drive: "C:".into(),
            created,
            exact: true,
        };
        let got = sorted(vec![at(2, 10), at(11, 30), at(3, 20), at(11, 30), at(9, 0), at(10, 0)]);
        let order: Vec<u64> = got.iter().map(|s| number(&s.root)).collect();
        assert_eq!(
            order,
            [11, 3, 2, 10, 9],
            "by time, then the later number first when a time isn't known"
        );
    }

    /// What this PC has (often none): each found the same way either way, its drive known.
    #[cfg(windows)]
    #[test]
    fn probes_without_an_administrator() {
        for snapshot in probe() {
            assert!(
                snapshot.root.starts_with(DEVICES) && snapshot.root.ends_with('\\'),
                "{snapshot:?}"
            );
            assert!(snapshot.created > 0, "{snapshot:?}");
        }
        // Without an administrator VSS says no; as one, it agrees with the probe on the copies there are.
        if let Ok(listed) = list() {
            let mut a: Vec<String> = listed.iter().map(|s| s.root.to_ascii_lowercase()).collect();
            let mut b: Vec<String> = probe().iter().map(|s| s.root.to_ascii_lowercase()).collect();
            a.sort();
            b.sort();
            assert_eq!(a, b);
        }
    }

    /// A volume's failure other than access denied is a failure of the list, not an empty one.
    #[cfg(windows)]
    #[test]
    fn a_broken_vss_is_an_error_not_no_copies() {
        use windows::Win32::Foundation::{E_ACCESSDENIED, E_FAIL};
        use windows::Win32::Storage::Vss::VSS_E_OBJECT_NOT_FOUND;
        let volumes = || vec![r"\\?\Volume{1}\".to_string(), r"\\?\Volume{2}\".to_string()];
        let broken = imp::collect(volumes(), |_| Err(windows::core::Error::from(E_FAIL)));
        assert!(matches!(broken, Err(ListError::Vss(_))), "{broken:?}");
        // No copies for a volume, or a volume Windows doesn't copy, is not a failure.
        let none = imp::collect(volumes(), |_| Err(windows::core::Error::from(VSS_E_OBJECT_NOT_FOUND)));
        assert!(matches!(none, Ok(ref all) if all.is_empty()), "{none:?}");
        // Access denied still says an administrator is needed.
        let denied = imp::collect(volumes(), |_| Err(windows::core::Error::from(E_ACCESSDENIED)));
        assert!(matches!(denied, Err(ListError::NotAdministrator)), "{denied:?}");
    }
}
