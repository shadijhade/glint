//! Opens a folder that Windows keeps from a user, such as C:\PerfLogs or another account's profile, the way
//! File Explorer's Continue button does. The user's account gets permanent read access to the folder and
//! everything in it. The app first tries this as the user, who may own the folder, and otherwise runs this
//! executable elevated after the UAC prompt (`grant SID PATH`). Folders that even administrators may not change,
//! such as System Volume Information and `WindowsApps`, are left alone, because taking one over can break
//! Windows or the apps it holds.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

use crate::client::{ElevatedError, run_elevated};
use crate::win::{self, Sid};
use std::io;
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::ERROR_ACCESS_DENIED;
use windows::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT, FILE_GENERIC_EXECUTE, FILE_GENERIC_READ,
};

/// "Read & execute" on a folder's Security tab: open it and its subfolders, read and run its files.
const READ_AND_EXECUTE: u32 = FILE_GENERIC_READ.0 | FILE_GENERIC_EXECUTE.0;

/// Why a folder can't be opened up to everyone who may read it.
#[derive(Debug, thiserror::Error)]
pub enum Failure {
    /// Not a folder on this PC. It is a file, a link (whose target is what opens), or a network share.
    #[error("Only a folder on this PC can be opened up this way")]
    NotAFolder,
    /// Who may open it can't be changed: by this user (an administrator can try next), or, elevated,
    /// by an administrator either.
    #[error("Even administrators may not change who can open this folder")]
    Refused,
    /// The administrator approval was declined.
    #[error("cancelled")]
    Cancelled,
    /// Any other failure of the underlying call.
    #[error(transparent)]
    Other(#[from] io::Error),
}

impl Failure {
    /// The process exit code. It holds what failed shifted left 16 bits, with the Windows error for anything else.
    #[must_use]
    pub fn exit_code(&self) -> i32 {
        match self {
            Failure::NotAFolder => 2 << 16,
            Failure::Refused => (3 << 16) | ERROR_ACCESS_DENIED.0.cast_signed(),
            Failure::Cancelled => 5 << 16,
            Failure::Other(e) => (4 << 16) | (e.raw_os_error().unwrap_or(0) & 0xFFFF),
        }
    }

    /// Decodes an exit code.
    #[must_use]
    pub fn from_exit_code(code: u32) -> Failure {
        match code >> 16 {
            2 => Failure::NotAFolder,
            3 => Failure::Refused,
            5 => Failure::Cancelled,
            _ => Failure::Other(io::Error::from_raw_os_error((code & 0xFFFF).cast_signed())),
        }
    }
}

/// `Refused` for an access-denied error, and `Other` for any other.
fn failure(error: io::Error) -> Failure {
    if error.raw_os_error() == Some(ERROR_ACCESS_DENIED.0.cast_signed()) {
        Failure::Refused
    } else {
        Failure::Other(error)
    }
}

/// Whether `path` is a folder on a drive of this PC (not a share, not a link to somewhere else).
///
/// # Errors
///
/// `NotAFolder` when `path` isn't a folder on a drive of this PC, or is a link; `Other` when its attributes can't be
/// read.
fn local_folder(path: &str) -> Result<(), Failure> {
    let a_root = |root: &&str| root.starts_with(|c: char| c.is_ascii_alphabetic()) && root.ends_with(":\\");
    let root = path.get(..3).filter(a_root).ok_or(Failure::NotAFolder)?;
    if win::drive_type(root) == win::DRIVE_REMOTE {
        return Err(Failure::NotAFolder);
    }
    let attrs = win::file_attributes(Path::new(path))?;
    if attrs & FILE_ATTRIBUTE_DIRECTORY.0 == 0 || attrs & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
        return Err(Failure::NotAFolder);
    }
    Ok(())
}

/// Gives the account `sid` read access to the folder `path` and everything in it. The rest of its permissions
/// stay as they are, including whether it inherits its parent's and every other entry.
///
/// # Errors
///
/// `NotAFolder` when `path` isn't a local folder; `Refused` when Windows won't let its permissions change; `Other`
/// when `sid` isn't a SID or Windows fails any other way.
pub fn grant(path: &str, sid: &str) -> Result<(), Failure> {
    let user = Sid::parse(sid)?;
    local_folder(path)?;
    win::grant_inherited_access(Path::new(path), &user, READ_AND_EXECUTE).map_err(failure)
}

/// Quotes one command-line argument so the C runtime's rules, which Rust's `args` follow, read it back
/// unchanged. Backslashes before a quote, or before the closing quote, are doubled ("C:\").
pub(crate) fn quote(arg: &str) -> String {
    let mut out = String::from("\"");
    let mut backslashes = 0;
    for c in arg.chars() {
        if c == '\\' {
            backslashes += 1;
            continue;
        }
        let escaped = if c == '"' { backslashes * 2 + 1 } else { backslashes };
        out.extend(std::iter::repeat_n('\\', escaped));
        out.push(c);
        backslashes = 0;
    }
    out.extend(std::iter::repeat_n('\\', backslashes * 2));
    out.push('"');
    out
}

/// Gets the user running the app into the folder: as themselves when they may change its
/// permissions, else elevated with the `bundled` executable (Windows asks for administrator approval
/// over `owner`).
///
/// # Errors
///
/// Any error from `grant` but `Refused`, which is tried again elevated: then `Cancelled` when the administrator
/// approval is declined, what the elevated run failed with (`NotAFolder`, `Refused` or `Other`), and `Other` when the
/// user's SID or the bundled executable can't be had or the run can't start.
pub fn request(bundled: impl FnOnce() -> io::Result<PathBuf>, path: &str, owner: Option<isize>) -> Result<(), Failure> {
    let sid = win::current_user_sid()?;
    match grant(path, &sid) {
        Err(Failure::Refused) => {}
        done => return done,
    }
    let exe = bundled()?;
    match run_elevated(&exe, &format!("grant {sid} {}", quote(path)), owner) {
        Ok(0) => Ok(()),
        Ok(code) => Err(Failure::from_exit_code(code)),
        Err(ElevatedError::Cancelled) => Err(Failure::Cancelled),
        Err(ElevatedError::Io(e)) => Err(Failure::Other(e)),
        Err(e) => Err(Failure::Other(io::Error::other(e))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    #[test]
    fn exit_codes_round_trip() {
        for failure in [Failure::NotAFolder, Failure::Refused, Failure::Cancelled] {
            let back = Failure::from_exit_code(failure.exit_code().cast_unsigned());
            assert_eq!(back.to_string(), failure.to_string());
        }
        let other = Failure::from_exit_code(
            Failure::Other(io::Error::from_raw_os_error(32))
                .exit_code()
                .cast_unsigned(),
        );
        assert!(matches!(other, Failure::Other(e) if e.raw_os_error() == Some(32)));
    }

    #[test]
    fn quotes_arguments_as_the_runtime_reads_them() {
        assert_eq!(quote(r"C:\PerfLogs"), r#""C:\PerfLogs""#);
        assert_eq!(quote(r"C:\"), r#""C:\\""#);
        assert_eq!(quote(r"C:\My Folder\sub\"), r#""C:\My Folder\sub\\""#);
        assert_eq!(quote(r#"a\"b"#), r#""a\\\"b""#);
    }

    fn icacls(path: &std::path::Path, args: &[&str]) -> String {
        let out = Command::new("icacls").arg(path).args(args).output().unwrap();
        assert!(
            out.status.success(),
            "icacls {args:?}: {}",
            String::from_utf8_lossy(&out.stdout)
        );
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    #[test]
    fn opens_a_folder_up_for_its_owner_and_keeps_the_rest() {
        // A folder of the test's own that keeps its owner out, as C:\PerfLogs keeps users out, with a
        // subfolder and a file that inherit that. As the owner, the test may still change who may open it.
        let dir = std::env::temp_dir().join(format!("glint-access-{}", std::process::id()));
        crate::remove_test_files(&dir);
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("sub").join("notes.txt"), "hi").unwrap();
        icacls(&dir, &["/grant:r", "*S-1-5-18:(OI)(CI)F", "*S-1-5-32-544:(OI)(CI)F"]);
        icacls(&dir, &["/inheritance:r"]);
        // Where new folders get an entry of their own for whoever made them (GitHub's runners), that one goes
        // too: the folder keeps its owner out however it came by its permissions.
        let me = win::current_user_sid().unwrap();
        icacls(&dir, &["/remove", &format!("*{me}")]);
        // Elevated, the test runs as an administrator, whom the folder lets in anyway.
        if !win::is_elevated() {
            assert!(std::fs::read_dir(&dir).is_err(), "the folder starts out locked");
        }

        let result = grant(&dir.to_string_lossy(), &me);
        let acl = icacls(&dir, &[]);
        let inside = std::fs::read_to_string(dir.join("sub").join("notes.txt"));
        // Restored before anything can fail, so the folder can be deleted.
        icacls(&dir, &["/reset", "/T", "/Q"]);
        crate::remove_test_files(&dir);

        result.unwrap();
        assert!(acl.contains("(OI)(CI)(RX)"), "{acl}");
        assert!(acl.contains("(OI)(CI)(F)"), "the other entries stay: {acl}");
        assert!(
            !acl.contains("(I)"),
            "it still doesn't inherit its parent's permissions: {acl}"
        );
        assert_eq!(inside.unwrap(), "hi", "what's inside opens too");
    }

    #[test]
    fn leaves_files_links_and_shares_alone() {
        let dir = std::env::temp_dir().join(format!("glint-access-{}-file", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a.txt");
        std::fs::write(&file, "x").unwrap();
        let me = win::current_user_sid().unwrap();
        let file_result = grant(&file.to_string_lossy(), &me);
        let bad_sid = grant(&dir.to_string_lossy(), "S-1-5-21)(A;;GA;;;WD");
        crate::remove_test_files(&dir);
        assert!(matches!(file_result, Err(Failure::NotAFolder)));
        assert!(matches!(grant(r"\\server\share\folder", &me), Err(Failure::NotAFolder)));
        assert!(matches!(bad_sid, Err(Failure::Other(_))));
    }
}
