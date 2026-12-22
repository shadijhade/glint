//! The folders that cloud drives keep on this PC (iCloud Drive, Google Drive, OneDrive…), as File Explorer shows them.
//!
//! A cloud's program puts its folder beside This PC with a few registry keys
//! (<https://learn.microsoft.com/windows/win32/shell/integrate-cloud-storage>), which is how iCloud and most others are
//! found. Google Drive writes none of them, so it is found by its own settings and by the icon it gives its folder.
//! Nothing is written, and what is in a cloud isn't read: that could download it.

use crate::host::async_runtime::{JoinError, spawn_blocking};
use glint_model::location::Location;
use glint_model::paths::into_text;
use glint_win::registry;
use glint_win::shell::{KnownFolder, known_folder};
use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt as _;
use std::os::windows::fs::MetadataExt as _;
use std::path::{Path, PathBuf};
use windows::Win32::UI::Shell::FOLDERID_SkyDrive;
use windows_registry::{CLASSES_ROOT, CURRENT_USER, Key};

/// A cloud drive's folder on this PC.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CloudDrive {
    /// What File Explorer calls it, such as "iCloud Drive".
    pub name: String,
    /// The folder.
    pub path: PathBuf,
}

/// The cloud drives of this account whose folder is there, on a thread of the engine's.
///
/// # Errors
///
/// When the task that looks for them fails.
pub async fn cloud_drives() -> Result<Vec<CloudDrive>, JoinError> {
    spawn_blocking(|| {
        let mut found = registered();
        found.extend(google_drive());
        present(found)
    })
    .await
}

/// What a program registered as a place beside This PC.
#[derive(Default)]
struct Registered {
    name: Option<String>,
    /// The folder it shows. The places that aren't folders (the Recycle Bin, Home) have none.
    folder: Option<PathBuf>,
    /// File Explorer was told to leave it out.
    left_out: bool,
}

impl Registered {
    fn cloud(self) -> Option<CloudDrive> {
        let folder = self.folder.filter(|_| !self.left_out)?;
        // A name that starts with "@" is where to read it from, not the name.
        match self.name.filter(|name| !name.is_empty() && !name.starts_with('@')) {
            Some(name) => Some(CloudDrive { name, path: folder }),
            None => named_as_its_folder(folder),
        }
    }
}

/// The clouds registered with File Explorer for this account.
fn registered() -> Vec<CloudDrive> {
    let places = CURRENT_USER.open(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Desktop\NameSpace");
    let ids = places.and_then(|places| places.keys().map(|ids| ids.take(256).collect::<Vec<_>>()));
    ids.unwrap_or_default()
        .iter()
        .filter_map(|id| read_registered(id).cloud())
        .collect()
}

/// What is registered under the class `id`.
fn read_registered(id: &str) -> Registered {
    let class = format!(r"CLSID\{id}");
    let instance = format!(r"{class}\Instance\InitPropertyBag");
    let folder = string(CLASSES_ROOT, &instance, "TargetFolderPath").map(PathBuf::from);
    Registered {
        name: string(CLASSES_ROOT, &class, "").map(into_text),
        folder: folder.or_else(|| {
            // OneDrive says that it is the known folder of its own, by the id of `FOLDERID_SkyDrive`.
            string(CLASSES_ROOT, &instance, "TargetKnownFolder")
                .filter(|known| known.eq_ignore_ascii_case("{a52bba46-e9e1-435f-b3d9-28daa648c0f6}"))
                .and_then(|_| known_folder(&FOLDERID_SkyDrive).ok())
        }),
        left_out: CLASSES_ROOT
            .open(&class)
            .and_then(|class| class.get_u32("System.IsPinnedToNameSpaceTree"))
            .is_ok_and(|pinned| pinned == 0),
    }
}

/// A string value of `key` under `root`, with its environment variables filled in. It may be a path, so every unit is
/// kept.
fn string(root: &Key, key: &str, name: &str) -> Option<OsString> {
    let data = registry::get_expanded(root, key, name)?.data;
    let units = data.as_chunks::<2>().0.iter().map(|unit| u16::from_le_bytes(*unit));
    let text: Vec<u16> = units.take_while(|&unit| unit != 0).collect();
    (!text.is_empty()).then(|| OsString::from_wide(&text))
}

/// Google Drive's folders: those it mirrors, then those it streams into.
fn google_drive() -> Vec<CloudDrive> {
    let key = r"Software\Google\DriveFS";
    if !registry::exists(key) {
        return Vec::new();
    }
    let mut folders = KnownFolder::Profile
        .path()
        .map(|home| mirrored(&home))
        .unwrap_or_default();
    if let Some(preferences) = string(CURRENT_USER, key, "PerAccountPreferences") {
        folders.extend(streamed(&into_text(preferences)));
    }
    folders.into_iter().filter_map(named_as_its_folder).collect()
}

/// Where Google Drive streams each account to, from its preferences. They name the accounts too, which isn't read.
fn streamed(preferences: &str) -> Vec<PathBuf> {
    #[derive(serde::Deserialize)]
    struct Preferences {
        per_account_preferences: Vec<Account>,
    }
    #[derive(serde::Deserialize)]
    struct Account {
        value: Values,
    }
    #[derive(serde::Deserialize)]
    struct Values {
        mount_point_path: Option<PathBuf>,
    }
    serde_json::from_str::<Preferences>(preferences)
        .map(|read| read.per_account_preferences)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|account| account.value.mount_point_path)
        .collect()
}

/// The folders in `home` that Google Drive mirrors an account in. Their names are in the account's language, but each
/// has Google Drive's icon, which its `desktop.ini` says.
fn mirrored(home: &Path) -> Vec<PathBuf> {
    const FILE_ATTRIBUTE_READONLY: u32 = 0x1;
    const FILE_ATTRIBUTE_SYSTEM: u32 = 0x4;
    const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x10;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    let Ok(entries) = std::fs::read_dir(home) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter(|entry| {
            // Windows reads a folder's desktop.ini only when it is read-only or a system one. A link, or another
            // cloud's folder, isn't looked into.
            entry.metadata().is_ok_and(|meta| {
                let attributes = meta.file_attributes();
                attributes & (FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT) == FILE_ATTRIBUTE_DIRECTORY
                    && attributes & (FILE_ATTRIBUTE_READONLY | FILE_ATTRIBUTE_SYSTEM) != 0
            })
        })
        .map(|entry| entry.path())
        .filter(|folder| start_of(&folder.join("desktop.ini")).is_ok_and(has_googles_icon))
        .collect()
}

/// The first [`INI_READ`] bytes of the file at `path`. A folder's `desktop.ini` isn't always Google Drive's, and one
/// that is large or damaged is not read whole each time the clouds are looked for.
///
/// # Errors
///
/// When the file can't be opened or read.
fn start_of(path: &Path) -> std::io::Result<Vec<u8>> {
    use std::io::Read as _;
    let mut start = Vec::new();
    std::fs::File::open(path)?.take(INI_READ).read_to_end(&mut start)?;
    Ok(start)
}

/// How much of a `desktop.ini` is read: Google Drive's is a few lines, its icon near the top.
const INI_READ: u64 = 8 * 1024;

/// Whether a `desktop.ini` gives its folder Google Drive's icon. The file is in the PC's code page or in UTF-16, and
/// what is looked for is ASCII, so without its NULs either reads the same.
fn has_googles_icon(mut ini: Vec<u8>) -> bool {
    ini.retain(|&byte| byte != 0);
    ini.make_ascii_lowercase();
    ini.split(|&byte| byte == b'\n').any(|line| {
        let program = b"googledrivefs.exe";
        line.starts_with(b"icon") && line.windows(program.len()).any(|part| part == program)
    })
}

fn named_as_its_folder(path: PathBuf) -> Option<CloudDrive> {
    let name = into_text(path.file_name()?);
    Some(CloudDrive { name, path })
}

/// Those of `found` whose folder is there, each folder once. A cloud that is a whole drive (Google Drive as `G:`) is
/// among the drives already.
fn present(found: Vec<CloudDrive>) -> Vec<CloudDrive> {
    let mut clouds: Vec<CloudDrive> = Vec::new();
    for cloud in found {
        // Without a separator at its end.
        let path: PathBuf = cloud.path.components().collect();
        let place = Location::from_path(&path);
        let listed = clouds.iter().any(|other| Location::from_path(&other.path).same(&place));
        if path.is_absolute() && path.file_name().is_some() && !listed && path.is_dir() {
            clouds.push(CloudDrive { path, ..cloud });
        }
    }
    clouds
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::extract::testing::Scratch;

    fn cloud(name: &str, path: impl Into<PathBuf>) -> CloudDrive {
        CloudDrive {
            name: name.into(),
            path: path.into(),
        }
    }

    #[test]
    fn a_registered_place_is_a_cloud_when_it_shows_a_folder_and_was_not_left_out() {
        let folder = || Some(PathBuf::from(r"C:\Users\me\iCloudDrive"));
        let named = |name: &str| Registered {
            name: Some(name.into()),
            folder: folder(),
            left_out: false,
        };
        let icloud = cloud("iCloud Drive", r"C:\Users\me\iCloudDrive");
        assert_eq!(named("iCloud Drive").cloud(), Some(icloud));
        let by_folder = cloud("iCloudDrive", r"C:\Users\me\iCloudDrive");
        assert_eq!(named("@shell32.dll,-1").cloud(), Some(by_folder));
        let recycle_bin = Registered {
            name: Some("Recycle Bin".into()),
            ..Registered::default()
        };
        assert_eq!(recycle_bin.cloud(), None);
        let left_out = Registered {
            left_out: true,
            ..named("iCloud Drive")
        };
        assert_eq!(left_out.cloud(), None);
    }

    #[test]
    fn google_drives_streaming_folders_are_read_from_its_preferences() {
        let preferences = r#"{"per_account_preferences":[
            {"key":"1","value":{"mount_point_path":"C:\\Users\\me\\Transmissão no Google Drive"}},
            {"key":"2","value":{"mount_point_path":"G"}},
            {"key":"3","value":{"something_else":true}}]}"#;
        assert_eq!(
            streamed(preferences),
            [r"C:\Users\me\Transmissão no Google Drive", "G"].map(PathBuf::from)
        );
        for damaged in ["", "{}", "[]", "not JSON"] {
            assert_eq!(streamed(damaged), Vec::<PathBuf>::new(), "{damaged}");
        }
    }

    #[test]
    fn google_drives_mirrored_folder_is_told_by_its_icon_whatever_it_is_called() {
        let home = Scratch::new("clouds-mirrored");
        let folder = |name: &str, ini: &[u8], read_only: bool| {
            let folder = home.join(name);
            std::fs::create_dir(&folder).unwrap();
            std::fs::write(folder.join("desktop.ini"), ini).unwrap();
            let mut permissions = std::fs::metadata(&folder).unwrap().permissions();
            permissions.set_readonly(read_only);
            std::fs::set_permissions(&folder, permissions).unwrap();
            folder
        };
        let google = "[.ShellClassInfo]\r\nIconResource=C:\\Program Files\\Google\\GoogleDriveFS.exe,128\r\n";
        let wide: Vec<u8> = google.encode_utf16().flat_map(u16::to_le_bytes).collect();
        // Only the start of a desktop.ini is read: an icon there counts however long the file is, one past it doesn't.
        let padding = ";".repeat(64 * 1024);
        let mut wanted = vec![
            folder("Meu Drive", google.as_bytes(), true),
            folder("ملفاتي", &wide, true),
            folder("Long", format!("{google}{padding}").as_bytes(), true),
        ];
        folder("Late", format!("{padding}\r\n{google}").as_bytes(), true);
        folder(
            "Music",
            b"[.ShellClassInfo]\r\nIconResource=imageres.dll,-108\r\n",
            true,
        );
        folder("Notes", b"[.ShellClassInfo]\r\nInfoTip=Not GoogleDriveFS.exe\r\n", true);
        // Windows doesn't read this one's.
        folder("Copy", google.as_bytes(), false);
        std::fs::create_dir(home.join("Plain")).unwrap();
        let mut found = mirrored(&home);
        found.sort();
        wanted.sort();
        assert_eq!(found, wanted);
        assert_eq!(mirrored(&home.join("gone")), Vec::<PathBuf>::new());
    }

    #[test]
    fn a_cloud_without_its_folder_a_whole_drive_and_a_folder_found_twice_are_left_out() {
        let home = Scratch::new("clouds-present");
        let folder = home.join("iCloudDrive");
        std::fs::create_dir(&folder).unwrap();
        let mut again = folder.clone().into_os_string();
        again.push("\\");
        let found = vec![
            cloud("Gone", home.join("Dropbox")),
            cloud("Google Drive", std::env::var_os("SystemDrive").unwrap()),
            cloud("Google Drive", r"C:\"),
            cloud("Google Drive", "G"),
            cloud("iCloud Drive", again),
            cloud("iCloudDrive", into_text(&folder).to_uppercase()),
        ];
        assert_eq!(present(found), [cloud("iCloud Drive", folder)]);
    }

    #[test]
    #[ignore = "reads this PC's registry"]
    fn lists_this_pcs_clouds() {
        for cloud in crate::host::async_runtime::block_on(cloud_drives()).unwrap() {
            println!("{} at {}", cloud.name, cloud.path.display());
        }
    }
}
