//! Opens a folder that Windows keeps from a user, such as C:\PerfLogs or another account's profile, the way
//! File Explorer's Continue button does. The user's account gets permanent read access to the folder and
//! everything in it. The app first tries this as the user, who may own the folder, and otherwise runs this
//! executable elevated after the UAC prompt (`grant SID PATH`). Folders that even administrators may not change,
//! such as System Volume Information and `WindowsApps`, are left alone, because taking one over can break
//! Windows or the apps it holds.

#![forbid(unsafe_code)]

use crate::client::{ElevatedError, run_elevated};
use crate::win::{self, Sid};
use std::ffi::{OsStr, OsString};
use std::io;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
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
    #[error("{}", crate::CANCELLED)]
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
fn local_folder(path: &Path) -> Result<(), Failure> {
    let root = drive_root(path).ok_or(Failure::NotAFolder)?;
    if win::drive_type(&root) == win::DRIVE_REMOTE {
        return Err(Failure::NotAFolder);
    }
    // A substituted drive (`subst`) is a link at the root, below which nothing looks like one.
    if !win::drive_is_real(&root) {
        return Err(Failure::NotAFolder);
    }
    let plain_folder = |part: &Path| -> Result<bool, Failure> {
        let attrs = win::file_attributes(part)?;
        Ok(attrs & FILE_ATTRIBUTE_DIRECTORY.0 != 0 && attrs & FILE_ATTRIBUTE_REPARSE_POINT.0 == 0)
    };
    if !plain_folder(path)? {
        return Err(Failure::NotAFolder);
    }
    // A junction above the folder sends the helper to whatever it points at, which isn't what the
    // administrator approving the prompt was asked about, so every part on the way down is checked.
    for part in path.ancestors().skip(1) {
        if part.as_os_str().len() <= root.len() {
            break;
        }
        if !plain_folder(part)? {
            return Err(Failure::NotAFolder);
        }
    }
    Ok(())
}

/// The drive root `path` starts with, such as "C:\", or `None` when it starts with anything else.
fn drive_root(path: &Path) -> Option<String> {
    match path.as_os_str().as_encoded_bytes() {
        [letter, b':', b'\\', ..] if letter.is_ascii_alphabetic() => Some(format!("{}:\\", char::from(*letter))),
        _ => None,
    }
}

/// Gives the account `sid` read access to the folder `path` and everything in it. The rest of its permissions
/// stay as they are, including whether it inherits its parent's and every other entry. A folder with no access
/// list at all (everyone has full control) keeps it, since it already lets `sid` in. What is inside gets no new
/// entry then, so a child with a list of its own may still keep `sid` out.
///
/// # Errors
///
/// `NotAFolder` when `path` isn't a local folder; `Refused` when Windows won't let its permissions change; `Other`
/// when `sid` isn't a SID, isn't the user signed in to this PC, or Windows fails any other way.
pub fn grant(path: &Path, sid: &str) -> Result<(), Failure> {
    let user = Sid::parse(sid)?;
    local_folder(path)?;
    // The helper runs elevated with arguments anyone can write: only the user who is signed in here may be
    // granted, so approving the prompt can't give another account access the administrator wasn't asked about.
    if !win::interactive_user_sid()?.eq_ignore_ascii_case(sid) {
        return Err(Failure::Other(io::Error::from_raw_os_error(
            ERROR_ACCESS_DENIED.0.cast_signed(),
        )));
    }
    win::grant_inherited_access(path, &user, READ_AND_EXECUTE).map_err(failure)
}

/// Quotes one command-line argument so the C runtime's rules, which Rust's `args` follow, read it back
/// unchanged. Backslashes before a quote, or before the closing quote, are doubled ("C:\"). It reads UTF-16 units,
/// so a name that isn't valid Unicode stays whole.
pub(crate) fn quote(arg: &OsStr) -> OsString {
    let (backslash, quote_mark) = (u16::from(b'\\'), u16::from(b'"'));
    let mut out = vec![quote_mark];
    let mut backslashes = 0;
    for unit in arg.encode_wide() {
        if unit == backslash {
            backslashes += 1;
            continue;
        }
        let escaped = if unit == quote_mark {
            backslashes * 2 + 1
        } else {
            backslashes
        };
        out.extend(std::iter::repeat_n(backslash, escaped));
        out.push(unit);
        backslashes = 0;
    }
    out.extend(std::iter::repeat_n(backslash, backslashes * 2));
    out.push(quote_mark);
    OsString::from_wide(&out)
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
pub fn request(
    bundled: impl FnOnce() -> io::Result<PathBuf>,
    path: &Path,
    owner: Option<isize>,
) -> Result<(), Failure> {
    let sid = win::current_user_sid()?;
    match grant(path, &sid) {
        Err(Failure::Refused) => {}
        done => return done,
    }
    let exe = bundled()?;
    let mut args = OsString::from(format!("grant {sid} "));
    args.push(quote(path.as_os_str()));
    match run_elevated(&exe, &args, owner) {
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
        let quoted = |arg: &str| quote(OsStr::new(arg));
        assert_eq!(quoted(r"C:\PerfLogs"), r#""C:\PerfLogs""#);
        assert_eq!(quoted(r"C:\"), r#""C:\\""#);
        assert_eq!(quoted(r"C:\My Folder\sub\"), r#""C:\My Folder\sub\\""#);
        assert_eq!(quoted(r#"a\"b"#), r#""a\\\"b""#);
        // "C:\a\u{D800}\", with an unpaired surrogate, which stays as it is.
        let arg = OsString::from_wide(&[0x43, 0x3A, 0x5C, 0x61, 0xD800, 0x5C]);
        let units: Vec<u16> = quote(&arg).encode_wide().collect();
        assert_eq!(units, [0x22, 0x43, 0x3A, 0x5C, 0x61, 0xD800, 0x5C, 0x5C, 0x22]);
    }

    #[test]
    fn a_local_folder_starts_with_a_drive_letter() {
        assert_eq!(drive_root(Path::new(r"C:\PerfLogs")).as_deref(), Some(r"C:\"));
        assert_eq!(drive_root(Path::new(r"d:\")).as_deref(), Some(r"d:\"));
        for path in [
            r"\\server\share",
            r"\\?\C:\PerfLogs",
            "C:",
            "C:PerfLogs",
            r"1:\PerfLogs",
            "PerfLogs",
        ] {
            assert_eq!(drive_root(Path::new(path)), None, "{path}");
        }
    }

    #[test]
    fn opens_a_folder_whose_name_isnt_valid_unicode() {
        // "glint-access-<pid>-\u{D800}", with an unpaired surrogate. The test owns it, so it may change who opens it.
        let mut name: Vec<u16> = format!("glint-access-{}-", std::process::id()).encode_utf16().collect();
        name.push(0xD800);
        let dir = std::env::temp_dir().join(OsString::from_wide(&name));
        crate::remove_test_files(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let me = win::current_user_sid().unwrap();
        let result = grant(&dir, &me);
        crate::remove_test_files(&dir);
        result.unwrap();
    }

    fn icacls(path: &Path, args: &[&str]) -> String {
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

        let result = grant(&dir, &me);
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
    fn grants_only_to_the_user_who_is_signed_in() {
        let dir = std::env::temp_dir().join(format!("glint-access-only-{}", std::process::id()));
        crate::remove_test_files(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let me = win::current_user_sid().unwrap();
        let other = if me == "S-1-5-18" { "S-1-5-19" } else { "S-1-5-18" };
        let refused = grant(&dir, other);
        let mine = grant(&dir, &me);
        crate::remove_test_files(&dir);
        assert!(
            matches!(&refused, Err(Failure::Other(e)) if e.raw_os_error() == Some(5)),
            "{refused:?}"
        );
        mine.unwrap();
    }

    #[test]
    fn a_junction_on_the_way_to_the_folder_is_not_opened() {
        // The folder itself is a plain one, but reaching it through a junction would have the
        // helper change who may open what the junction points at instead.
        let dir = std::env::temp_dir().join(format!("glint-access-junction-{}", std::process::id()));
        crate::remove_test_files(&dir);
        std::fs::create_dir_all(dir.join("real").join("deep")).unwrap();
        let link = dir.join("link");
        let made = Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&link)
            .arg(dir.join("real"))
            .output()
            .unwrap();
        assert!(made.status.success(), "the junction couldn't be made: {made:?}");
        let me = win::current_user_sid().unwrap();
        let through = grant(&link.join("deep"), &me);
        crate::remove_test_files(&dir);
        assert!(matches!(through, Err(Failure::NotAFolder)), "{through:?}");
    }

    #[test]
    fn a_substituted_drive_is_not_opened() {
        // `subst` makes a drive letter lead to a folder anywhere, a link at the root that the walk
        // below it can't see.
        let dir = std::env::temp_dir().join(format!("glint-access-subst-{}", std::process::id()));
        crate::remove_test_files(&dir);
        std::fs::create_dir_all(dir.join("deep")).unwrap();
        // `subst` says no to a letter already in use, so no drive is probed (an empty one could raise a box).
        let mut used = None;
        for letter in ('D'..='Z').rev() {
            let made = Command::new("cmd")
                .args(["/C", "subst"])
                .arg(format!("{letter}:"))
                .arg(&dir)
                .output()
                .unwrap();
            if made.status.success() {
                used = Some(letter);
                break;
            }
        }
        let letter = used.expect("a free drive letter");
        let me = win::current_user_sid().unwrap();
        let through = grant(&PathBuf::from(format!("{letter}:\\deep")), &me);
        let real = win::drive_is_real(&format!("{letter}:\\"));
        let _ = Command::new("cmd")
            .args(["/C", "subst"])
            .arg(format!("{letter}:"))
            .arg("/D")
            .status();
        crate::remove_test_files(&dir);
        assert!(!real, "a substituted drive is no volume");
        assert!(matches!(through, Err(Failure::NotAFolder)), "{through:?}");
        assert!(win::drive_is_real(r"C:\"));
    }

    #[test]
    fn leaves_files_links_and_shares_alone() {
        let dir = std::env::temp_dir().join(format!("glint-access-{}-file", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a.txt");
        std::fs::write(&file, "x").unwrap();
        let me = win::current_user_sid().unwrap();
        let file_result = grant(&file, &me);
        let bad_sid = grant(&dir, "S-1-5-21)(A;;GA;;;WD");
        crate::remove_test_files(&dir);
        assert!(matches!(file_result, Err(Failure::NotAFolder)));
        assert!(matches!(
            grant(Path::new(r"\\server\share\folder"), &me),
            Err(Failure::NotAFolder)
        ));
        assert!(matches!(bad_sid, Err(Failure::Other(_))));
    }
}
