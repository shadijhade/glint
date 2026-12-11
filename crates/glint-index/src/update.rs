//! The service updating itself, so a new version of Glint brings its service along without asking for
//! administrator approval again.
//!
//! Each release signs the service executable with Glint's update key, the key its app updates are
//! signed with (`tauri signer sign --app-version`, scripts/sign-service.mjs). The signature names the
//! file and the version in its trusted comment, which it covers too. The app hands the running service
//! the executable it ships with, and that signature, over the pipe. The service takes it only when the
//! signature holds with the key built into it (update-pubkey.txt), is for the name it runs under, and names
//! a version later than its own. Anything less, and anyone allowed on the pipe could have a LocalSystem
//! service run a program of their choosing, or an older one with a flaw fixed since. (The release's
//! installer is signed with the same key, under its own file name.) Each release signs the executable under
//! both generations' names ([`Names`]): a service under the former ones takes it as `shadui-index.exe`, and
//! its `finish-update` moves the service to the current names (former.rs).
//!
//! The bytes checked are the bytes installed: written next to the running executable in Program Files,
//! where only administrators can write, and swapped in for it while it runs (a running executable can be
//! renamed, not replaced). The service then starts the new executable as `finish-update` and stops.
//! That waits for it to stop (it saves its snapshots), starts the service again from the new executable,
//! and puts the old one back if it doesn't come up.

use crate::Names;
use base64::Engine as _;
use minisign_verify::{PublicKey, Signature};
use std::io;

/// The largest executable the service reads from the pipe (a real one is under 2 MB).
pub const MAX_SIZE: u64 = 16 << 20;

/// The public half of the update key (base64 of minisign's public key), the one Glint's releases are signed with.
const UPDATE_PUBKEY: &str = include_str!("../update-pubkey.txt");

/// The public half of the update key; None in a build without one, which never updates itself.
#[must_use]
pub fn update_key() -> Option<String> {
    let key = UPDATE_PUBKEY.trim();
    (!key.is_empty()).then(|| key.to_string())
}

/// Why the service doesn't take an update.
#[derive(Debug, thiserror::Error)]
pub enum UpdateError {
    /// The key or the signature, as the field names it, isn't base64.
    #[error("{0} isn't base64")]
    NotBase64(&'static str),
    /// The key or the signature, as the field names it, decodes to bytes that aren't UTF-8.
    #[error("{0} isn't text")]
    NotText(&'static str),
    /// The key can't be read as a minisign public key.
    #[error("the update key can't be read: {0}")]
    Key(minisign_verify::Error),
    /// The signature can't be read as a minisign signature.
    #[error("the signature can't be read: {0}")]
    Signature(minisign_verify::Error),
    /// The signature isn't of the data made with the key.
    #[error("the signature doesn't hold: {0}")]
    DoesNotHold(minisign_verify::Error),
    /// The signature holds, but the file its trusted comment names, empty when it names none, isn't the service's
    /// executable.
    #[error("its signature is for \"{0}\", not {service}", service = Names::CURRENT.exe)]
    OtherFile(String),
    /// The signature holds and is for the service's executable, but its trusted comment names no version.
    #[error("its signature doesn't say which version it is")]
    NoVersion,
    /// The signed version isn't a release later than the running service's.
    #[error("it's version {version}, not later than {running}")]
    NotLater {
        /// The version the signature names.
        version: String,
        /// The running service's version.
        running: String,
    },
    /// This build of the service has no update key, so it never updates itself.
    #[error("this build of the service has no update key")]
    NoKey,
    /// This process isn't running as the installed service, so it doesn't update itself.
    #[error("this one doesn't update itself (it isn't running as the installed service)")]
    NotInstalled,
    /// The executable, of the size the field holds, is larger than [`MAX_SIZE`], so none of it is read.
    #[error("an executable of {0} bytes isn't the service")]
    TooBig(u64),
    /// Another connection's executable is still being read.
    #[error("another update is arriving")]
    AnotherArriving,
    /// The executable didn't all arrive, as when the client closed the pipe or took too long.
    #[error("it didn't all arrive: {0}")]
    CutShort(io::Error),
    /// Another update is being put in place, or already is.
    #[error("an update is already under way")]
    UnderWay,
    /// Writing the executable, swapping it in or starting `finish-update` failed, and what was there is put back.
    #[error("couldn't put it in place: {0}")]
    NotInPlace(io::Error),
}

/// Decodes base64 `value` into text.
///
/// # Errors
///
/// `NotBase64` when `value` isn't base64, and `NotText` when what it decodes to isn't UTF-8 (`what` says what it was).
fn base64_text(value: &str, what: &'static str) -> Result<String, UpdateError> {
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(value.trim())
        .map_err(|_| UpdateError::NotBase64(what))?;
    String::from_utf8(bytes).map_err(|_| UpdateError::NotText(what))
}

/// What a signature that holds says in its trusted comment: the file it was made for, and the version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Signed {
    /// The file the signature was made for, or empty when the trusted comment names none.
    pub file: String,
    /// The version the trusted comment names, if it names one.
    pub version: Option<String>,
}

/// Checks `data` against `signature` with `key` (as a .sig file and update-pubkey.txt hold them); what the signature
/// says, once it holds.
///
/// # Errors
///
/// `NotBase64` or `NotText` when the key or the signature isn't base64 text, `Key` or `Signature` when either can't be
/// read, and `DoesNotHold` when the signature isn't of `data` made with the key.
pub fn check(data: &[u8], signature: &str, key: &str) -> Result<Signed, UpdateError> {
    let key = PublicKey::decode(&base64_text(key, "the update key")?).map_err(UpdateError::Key)?;
    let signature = Signature::decode(&base64_text(signature, "the signature")?).map_err(UpdateError::Signature)?;
    key.verify(data, &signature, false).map_err(UpdateError::DoesNotHold)?;
    let field = |name: &str| {
        signature
            .trusted_comment()
            .split('\t')
            .find_map(|f| f.strip_prefix(name)?.strip_prefix(':'))
            .map(str::to_string)
    };
    Ok(Signed {
        file: field("file").unwrap_or_default(),
        version: field("version"),
    })
}

/// Whether `version` is later than `than`, both of them releases (`0.10.0`, no pre-release or build part); false
/// when either isn't.
#[must_use]
pub fn newer(version: &str, than: &str) -> bool {
    let release = |text| {
        let version = semver::Version::parse(text).ok()?;
        (version.pre.is_empty() && version.build.is_empty()).then_some(version)
    };
    matches!((release(version), release(than)), (Some(a), Some(b)) if a > b)
}

/// Checks a service executable sent to replace the running one, whose version is `running`: signed with
/// `key`, for the service's executable, from a later version. That version, if so.
///
/// # Errors
///
/// As `check`; `OtherFile` when the signature is for another file, `NoVersion` when it names no version, and `NotLater`
/// when its version isn't later than `running`.
pub fn verify(exe: &[u8], signature: &str, key: &str, running: &str) -> Result<String, UpdateError> {
    let signed = check(exe, signature, key)?;
    if signed.file != Names::CURRENT.exe {
        return Err(UpdateError::OtherFile(signed.file));
    }
    let version = signed.version.ok_or(UpdateError::NoVersion)?;
    if !newer(&version, running) {
        let running = running.to_string();
        return Err(UpdateError::NotLater { version, running });
    }
    Ok(version)
}

#[cfg(windows)]
pub use installing::{Updater, finish};

#[cfg(windows)]
mod installing {
    use super::UpdateError;
    use crate::Names;
    use crate::engine::{Log, Stop};
    use crate::win::{os_error, wide};
    use std::fs;
    use std::io::{self, Write};
    use std::path::{Path, PathBuf};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::thread;
    use std::time::Duration;
    use windows::Win32::Storage::FileSystem::{
        MOVEFILE_DELAY_UNTIL_REBOOT, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW,
    };
    use windows::core::PCWSTR;

    /// What the installed service needs to update itself: the key it trusts, its folder, how it starts
    /// `finish-update`, and how it stops.
    #[derive(Debug)]
    pub struct Updater {
        key: Option<String>,
        dir: PathBuf,
        finisher: fn(&Path) -> io::Result<()>,
        /// The service's stop signal, which the pipe sets once it has told the client that an update is in place.
        pub stop: Arc<Stop>,
        under_way: AtomicBool,
    }

    impl Updater {
        /// For the service installed in `dir`, trusting the update key it was built with.
        #[must_use]
        pub fn new(dir: PathBuf, stop: Arc<Stop>) -> Updater {
            Updater {
                key: super::update_key(),
                dir,
                finisher: start_finisher,
                stop,
                under_way: AtomicBool::new(false),
            }
        }

        /// One that trusts `key` and calls `finisher` in place of starting `finish-update`: for tests.
        #[cfg(test)]
        pub(crate) fn for_test(key: &str, dir: PathBuf, finisher: fn(&Path) -> io::Result<()>) -> Updater {
            Updater {
                key: Some(key.into()),
                dir,
                finisher,
                stop: Arc::default(),
                under_way: AtomicBool::new(false),
            }
        }

        /// Checks `exe` and, when it's a later service signed with the update key, puts it in place of
        /// the running one and starts `finish-update`: this service must stop then. Its version if so.
        ///
        /// # Errors
        ///
        /// `NoKey` when this build has no update key, what `verify` refuses, `UnderWay` when another update is being
        /// put in place, and `NotInPlace` when putting it in place fails.
        pub fn take(&self, exe: &[u8], signature: &str) -> Result<String, UpdateError> {
            let key = self.key.as_deref().ok_or(UpdateError::NoKey)?;
            let version = super::verify(exe, signature, key, crate::VERSION)?;
            if self.under_way.swap(true, Ordering::SeqCst) {
                return Err(UpdateError::UnderWay);
            }
            install(exe, &self.dir, self.finisher).map_err(|e| {
                self.under_way.store(false, Ordering::SeqCst);
                UpdateError::NotInPlace(e)
            })?;
            Ok(version)
        }
    }

    /// The file beside the executable `exe` in `dir` that an update uses: `suffix` .new, .old or .failed.
    fn sibling(dir: &Path, exe: &str, suffix: &str) -> PathBuf {
        dir.join(format!("{exe}{suffix}"))
    }

    /// Renames `from` to `to`, replacing what is there, and writes it through.
    ///
    /// # Errors
    ///
    /// When Windows refuses the move.
    fn rename(from: &Path, to: &Path) -> io::Result<()> {
        // SAFETY: both paths end in a NUL, and the temporaries that hold them live until the call has returned.
        unsafe {
            MoveFileExW(
                PCWSTR(wide(from).as_ptr()),
                PCWSTR(wide(to).as_ptr()),
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
            )
        }
        .map_err(os_error)
    }

    /// Asks Windows to rename `from` to `to` at the next restart, for a move it refuses now (a file an antivirus
    /// or a process still holds).
    ///
    /// # Errors
    ///
    /// When Windows refuses to record the move, as when the caller isn't an administrator.
    fn rename_at_reboot(from: &Path, to: &Path) -> io::Result<()> {
        // SAFETY: both paths end in a NUL, and the temporaries that hold them live until the call has returned.
        unsafe {
            MoveFileExW(
                PCWSTR(wide(from).as_ptr()),
                PCWSTR(wide(to).as_ptr()),
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_DELAY_UNTIL_REBOOT,
            )
        }
        .map_err(os_error)
    }

    /// What failed while putting the executable from before back, each as it happened.
    #[derive(Default)]
    struct Restore {
        failures: Vec<String>,
    }

    impl Restore {
        /// Renames `from` back to `to`. When Windows refuses, has it done at the next restart and keeps that error
        /// too. True when the executable is back now.
        fn put_back(&mut self, from: &Path, to: &Path, later: &dyn Fn(&Path, &Path) -> io::Result<()>) -> bool {
            match rename(from, to) {
                Ok(()) => true,
                Err(e) => {
                    self.failures.push(format!("couldn't put the one before back: {e}"));
                    if let Err(e) = later(from, to) {
                        self.failures
                            .push(format!("couldn't put it back at the next restart either: {e}"));
                    }
                    false
                }
            }
        }

        /// `error`, the one that started this, with what couldn't be put back in its message.
        fn keep(self, error: io::Error) -> io::Error {
            if self.failures.is_empty() {
                error
            } else {
                io::Error::new(error.kind(), format!("{error}; {}", self.failures.join("; ")))
            }
        }
    }

    /// Puts the executable from before back after a power loss between the two renames left only .old and .new:
    /// `exe` missing and .old there. A failure is returned, after asking for the move at the next restart.
    fn recover(dir: &Path, exe: &str, later: &dyn Fn(&Path, &Path) -> io::Result<()>) -> Option<String> {
        let (installed, old) = (dir.join(exe), sibling(dir, exe, ".old"));
        if installed.exists() || !old.exists() {
            return None;
        }
        let mut restore = Restore::default();
        restore.put_back(&old, &installed, later);
        restore.failures.into_iter().next()
    }

    /// Writes `exe` next to the installed executable in `dir` and swaps the two, keeping the running
    /// one aside as .old; then `finisher` starts the new one. Whatever fails, what was there is put back.
    ///
    /// # Errors
    ///
    /// When writing the new executable, moving either one aside or `finisher` fails; whatever was moved is put back
    /// first, and what couldn't be goes back at the next restart.
    pub(crate) fn install(exe: &[u8], dir: &Path, finisher: impl FnOnce(&Path) -> io::Result<()>) -> io::Result<()> {
        install_with(exe, dir, finisher, &rename_at_reboot)
    }

    /// `install`, asking `later` to do the moves Windows refuses now.
    ///
    /// # Errors
    ///
    /// As `install`, and when a move left from an earlier attempt can't be put back.
    fn install_with(
        exe: &[u8],
        dir: &Path,
        finisher: impl FnOnce(&Path) -> io::Result<()>,
        later: &dyn Fn(&Path, &Path) -> io::Result<()>,
    ) -> io::Result<()> {
        let name = Names::CURRENT.exe;
        if let Some(failure) = recover(dir, name, later) {
            return Err(io::Error::other(failure));
        }
        let (installed, new, old) = (dir.join(name), sibling(dir, name, ".new"), sibling(dir, name, ".old"));
        let written = fs::File::create(&new).and_then(|mut file| {
            file.write_all(exe)?;
            file.sync_all()
        });
        if let Err(e) = written {
            let _ = fs::remove_file(&new);
            return Err(e);
        }
        if let Err(e) = rename(&installed, &old) {
            let _ = fs::remove_file(&new);
            return Err(e);
        }
        if let Err(e) = rename(&new, &installed) {
            let mut restore = Restore::default();
            if restore.put_back(&old, &installed, later) {
                let _ = fs::remove_file(&new);
            }
            return Err(restore.keep(e));
        }
        if let Err(e) = finisher(&installed) {
            let mut restore = Restore::default();
            if let Err(e) = rename(&installed, &new) {
                restore.failures.push(format!("couldn't move the new one aside: {e}"));
            }
            if restore.put_back(&old, &installed, later) {
                let _ = fs::remove_file(&new);
            }
            return Err(restore.keep(e));
        }
        Ok(())
    }

    /// Starts `finish-update` from the new executable, told this process's ID.
    ///
    /// # Errors
    ///
    /// When the process can't be started.
    fn start_finisher(installed: &Path) -> io::Result<()> {
        use std::os::windows::process::CommandExt;
        use std::process::{Command, Stdio};
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        Command::new(installed)
            .args(["finish-update", &std::process::id().to_string()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map(drop)
    }

    /// Deletes a file whose process may still be letting go of it, or at the next restart.
    fn remove_soon(path: &Path) {
        for _ in 0..50 {
            match fs::remove_file(path) {
                Ok(()) => return,
                Err(e) if e.kind() == io::ErrorKind::NotFound => return,
                Err(_) => thread::sleep(Duration::from_millis(100)),
            }
        }
        // SAFETY: the path ends in a NUL, and the temporary that holds it lives until the call has returned; a null new
        // name, with `MOVEFILE_DELAY_UNTIL_REBOOT`, asks for a delete at the next restart.
        unsafe {
            let _ = MoveFileExW(PCWSTR(wide(path).as_ptr()), PCWSTR::null(), MOVEFILE_DELAY_UNTIL_REBOOT);
        }
    }

    /// Once the old service has stopped: `first` starts the service from the new executable, installed in `dir` under
    /// `names`. If that fails, the old executable goes back in place (the new one kept as .failed, to look at) and
    /// `again` starts it. Err when the new one didn't take.
    ///
    /// # Errors
    ///
    /// The error of `first`, with what couldn't be put back or started in its message; and when there was
    /// nothing to put back and `again` fails, that error.
    pub(crate) fn finish_in(
        dir: &Path,
        names: &Names,
        first: impl FnOnce() -> io::Result<()>,
        again: impl FnOnce() -> io::Result<()>,
        note: &dyn Fn(&str),
    ) -> io::Result<()> {
        finish_with(dir, names.exe, first, again, note, &rename_at_reboot)
    }

    /// `finish_in`, asking `later` to do the moves Windows refuses now.
    ///
    /// # Errors
    ///
    /// As `finish_in`.
    fn finish_with(
        dir: &Path,
        exe: &str,
        first: impl FnOnce() -> io::Result<()>,
        again: impl FnOnce() -> io::Result<()>,
        note: &dyn Fn(&str),
        later: &dyn Fn(&Path, &Path) -> io::Result<()>,
    ) -> io::Result<()> {
        let (installed, old) = (dir.join(exe), sibling(dir, exe, ".old"));
        if let Some(failure) = recover(dir, exe, later) {
            note(&failure);
        }
        let Err(e) = first() else {
            remove_soon(&old);
            return Ok(());
        };
        note(&format!(
            "the updated service didn't start ({e}): going back to the one before"
        ));
        let mut restore = Restore::default();
        if old.exists() {
            if let Err(e) = rename(&installed, &sibling(dir, exe, ".failed")) {
                restore.failures.push(format!("couldn't move the new one aside: {e}"));
            }
            restore.put_back(&old, &installed, later);
        }
        if let Err(e) = again() {
            restore.failures.push(format!("couldn't start the service again: {e}"));
        }
        Err(restore.keep(e))
    }

    /// `finish-update PID`, run from the new executable by the service it replaces (process `pid`):
    /// starts the service again once that has stopped, or the one before if the new one doesn't come up.
    /// Run from the former names' executable, it moves the service to the current names in the same way
    /// (former.rs). 0 when the new one runs.
    #[must_use]
    pub fn finish(pid: u32) -> i32 {
        let Ok(exe) = std::env::current_exe() else {
            return 1;
        };
        let Some(dir) = exe.parent() else {
            return 1;
        };
        let result = if exe.file_name() == Some(std::ffi::OsStr::new(Names::FORMER.exe)) {
            let again = || crate::install::start_again(Names::FORMER.service);
            finish_in(
                dir,
                &Names::FORMER,
                || crate::former::take_over(pid, &note),
                again,
                &note,
            )
        } else {
            let again = || crate::install::start_again(Names::CURRENT.service);
            finish_in(dir, &Names::CURRENT, || crate::install::start_after(pid), again, &note)
        };
        match result {
            Ok(()) => {
                note(&format!("updated: {} {} runs", Names::CURRENT.service, crate::VERSION));
                0
            }
            Err(e) => {
                note(&format!("the update to {} didn't take: {e}", crate::VERSION));
                1
            }
        }
    }

    /// Adds `text` to the service's log, in the data folder there is, the current names' first. A move to them takes
    /// the former names' folder along (former.rs), so the log is opened for each line, never held.
    fn note(text: &str) {
        let dirs = Names::ALL.map(crate::win::data_dir);
        if let Some(dir) = dirs.into_iter().flatten().find(|dir| dir.is_dir()) {
            Log::open(&dir.join("service.log"), false).line(text);
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::cell::Cell;
        use std::process::{Command, Stdio};

        fn scratch(tag: &str) -> PathBuf {
            let dir = std::env::temp_dir().join(format!("glint-index-update-{tag}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            dir
        }

        #[test]
        fn swaps_the_executable_and_puts_the_old_one_back_when_needed() {
            let dir = scratch("swap");
            let (installed, new, old, failed) = (
                dir.join(Names::CURRENT.exe),
                sibling(&dir, Names::CURRENT.exe, ".new"),
                sibling(&dir, Names::CURRENT.exe, ".old"),
                sibling(&dir, Names::CURRENT.exe, ".failed"),
            );
            fs::write(&installed, b"0.9").unwrap();

            // finish-update couldn't start: everything as it was.
            assert!(install(b"1.0", &dir, |_| Err(io::Error::other("no"))).is_err());
            assert_eq!(fs::read(&installed).unwrap(), b"0.9");
            assert!(!new.exists() && !old.exists());

            // In place, with the old one aside, and finish-update started from where the service runs.
            let mut started = None;
            install(b"1.0", &dir, |exe| {
                started = Some(exe.to_path_buf());
                Ok(())
            })
            .unwrap();
            assert_eq!(
                (fs::read(&installed).unwrap(), fs::read(&old).unwrap()),
                (b"1.0".to_vec(), b"0.9".to_vec())
            );
            assert_eq!(started.as_ref(), Some(&installed));
            assert!(!new.exists());

            // The new one runs: the old one goes.
            finish_in(&dir, &Names::CURRENT, || Ok(()), || unreachable!(), &|_| {}).unwrap();
            assert!(!old.exists());

            // A later one that doesn't come up: the one before is back, and started.
            install(b"1.1", &dir, |_| Ok(())).unwrap();
            let (again, notes) = (Cell::new(0), Cell::new(0));
            let start_again = || {
                again.set(again.get() + 1);
                Ok(())
            };
            let result = finish_in(
                &dir,
                &Names::CURRENT,
                || Err(io::Error::other("crashed")),
                start_again,
                &|_| {
                    notes.set(notes.get() + 1);
                },
            );
            assert!(result.is_err());
            assert_eq!(
                (fs::read(&installed).unwrap(), fs::read(&failed).unwrap()),
                (b"1.0".to_vec(), b"1.1".to_vec())
            );
            assert_eq!((again.get(), notes.get()), (1, 1));
            assert!(!old.exists());
            let _ = fs::remove_dir_all(&dir);
        }

        #[test]
        fn a_move_that_fails_puts_the_former_executable_back() {
            // finish-update from the former names' executable: the service didn't come up under the current names,
            // so the former executable is back under its own name, and its service started again.
            let dir = scratch("former");
            let name = Names::FORMER.exe;
            let (installed, old, failed) = (
                dir.join(name),
                sibling(&dir, name, ".old"),
                sibling(&dir, name, ".failed"),
            );
            fs::write(&installed, b"0.22").unwrap();
            fs::write(&old, b"0.21").unwrap();
            let again = Cell::new(0);
            let start_again = || {
                again.set(again.get() + 1);
                Ok(())
            };
            let result = finish_in(
                &dir,
                &Names::FORMER,
                || Err(io::Error::other("didn't move")),
                start_again,
                &|_| {},
            );
            assert!(result.is_err());
            assert_eq!(
                (fs::read(&installed).unwrap(), fs::read(&failed).unwrap()),
                (b"0.21".to_vec(), b"0.22".to_vec())
            );
            assert_eq!(again.get(), 1);
            let _ = fs::remove_dir_all(&dir);
        }

        #[test]
        fn the_running_executable_is_swapped_out_from_under_it() {
            // What the service does to itself: a program that's running is renamed aside, and the new
            // one takes its name.
            let dir = scratch("running");
            let installed = dir.join(Names::CURRENT.exe);
            let system = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
            fs::copy(Path::new(&system).join(r"System32\PING.EXE"), &installed).unwrap();
            let mut running = Command::new(&installed)
                .args(["-n", "30", "127.0.0.1"])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .unwrap();
            let result = install(b"new", &dir, |_| Ok(()));
            let _ = running.kill();
            let _ = running.wait();
            result.unwrap();
            assert_eq!(fs::read(&installed).unwrap(), b"new");
            assert!(sibling(&dir, Names::CURRENT.exe, ".old").exists());
            let _ = fs::remove_dir_all(&dir);
        }

        /// Opens `path` so that Windows refuses to rename it: shared for reading only, never for deleting.
        fn hold(path: &Path) -> fs::File {
            use std::os::windows::fs::OpenOptionsExt;
            const FILE_SHARE_READ: u32 = 1;
            fs::OpenOptions::new()
                .read(true)
                .share_mode(FILE_SHARE_READ)
                .open(path)
                .unwrap()
        }

        #[test]
        fn a_failed_restore_still_starts_the_service_again() {
            let dir = scratch("restore-fails");
            let (installed, old) = (dir.join(Names::CURRENT.exe), sibling(&dir, Names::CURRENT.exe, ".old"));
            fs::write(&installed, b"1.0").unwrap();
            fs::write(&old, b"0.9").unwrap();
            // Both renames are refused while this is held.
            let held = hold(&installed);
            let (again, scheduled) = (Cell::new(0), Cell::new(0));
            let result = finish_with(
                &dir,
                Names::CURRENT.exe,
                || Err(io::Error::other("didn't start")),
                || {
                    again.set(again.get() + 1);
                    Ok(())
                },
                &|_| {},
                &|from, to| {
                    assert_eq!((from, to), (old.as_path(), installed.as_path()));
                    scheduled.set(scheduled.get() + 1);
                    Ok(())
                },
            );
            drop(held);
            let error = result.unwrap_err();
            assert_eq!(
                (again.get(), scheduled.get()),
                (1, 1),
                "the service is started again and the move kept for the next restart"
            );
            assert!(error.to_string().contains("didn't start"), "{error}");
            assert!(error.to_string().contains("put the one before back"), "{error}");
            let _ = fs::remove_dir_all(&dir);
        }

        #[test]
        fn a_failed_restore_keeps_the_new_executable() {
            let dir = scratch("install-restore");
            let (installed, old, new) = (
                dir.join(Names::CURRENT.exe),
                sibling(&dir, Names::CURRENT.exe, ".old"),
                sibling(&dir, Names::CURRENT.exe, ".new"),
            );
            fs::write(&installed, b"0.9").unwrap();
            let held = std::cell::RefCell::new(None);
            let scheduled = Cell::new(0);
            let result = install_with(
                b"1.0",
                &dir,
                |_| {
                    // The one before can't be renamed back while this is held, but the new one can be moved aside.
                    *held.borrow_mut() = Some(hold(&old));
                    Err(io::Error::other("didn't start"))
                },
                &|_, _| {
                    scheduled.set(scheduled.get() + 1);
                    Ok(())
                },
            );
            drop(held.into_inner());
            let error = result.unwrap_err();
            assert!(error.to_string().contains("didn't start"), "{error}");
            assert!(error.to_string().contains("put the one before back"), "{error}");
            assert_eq!(scheduled.get(), 1);
            assert!(new.exists(), "the new executable is kept for the next restart");
            assert!(old.exists());
            let _ = fs::remove_dir_all(&dir);
        }

        #[test]
        fn puts_the_one_before_back_after_a_power_loss_between_the_renames() {
            let dir = scratch("recover");
            let (installed, old) = (dir.join(Names::CURRENT.exe), sibling(&dir, Names::CURRENT.exe, ".old"));
            fs::write(&old, b"0.9").unwrap();
            finish_with(
                &dir,
                Names::CURRENT.exe,
                || Ok(()),
                || unreachable!(),
                &|_| {},
                &|_, _| Ok(()),
            )
            .unwrap();
            assert_eq!(fs::read(&installed).unwrap(), b"0.9");
            assert!(!old.exists());
            let _ = fs::remove_dir_all(&dir);
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A key made for these tests (used for nothing else; its private half wasn't kept), and what it signed as `tauri
    /// signer sign` signs (scripts/lib/minisign.mjs).
    pub(crate) const KEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDE5MEMzNUIyNUUzNkI4RjgKUldUNHVEWmVzalVNR2YxKzVhdTlQQWhxcFlCb0dURWNLQ08wL1RyZmFoMWc0aDVvbnNZZ2xpdWYK";
    pub(crate) const EXE: &[u8] = b"MZ a test build of the instant search service";
    /// `tauri signer sign --app-version 999.0.0 glint-index.exe`
    pub(crate) const SIGNED: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVUNHVEWmVzalVNR2ZUNm9mekNZbTI1MXJhcVR4aU1Dbyt5a3NkS0JmcUlFaFhZeFoxTzZIWmxFT0JhZ3JJMjU5MTJsaEdoM2h1RjdaUzQ0YWNvbmdYbjJ4OUlPaUt5a0FJPQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzk0MDgxNzgyCWZpbGU6Z2xpbnQtaW5kZXguZXhlCXZlcnNpb246OTk5LjAuMAo3YXU4cHdRc2F1blNQOER6MW41c0hSd0hCUmVhRW9NWDR2YXlXL1QwNGptdmJ0TjV3enJnWFBNcG5QS1pkT2FzU3ZQbUtyYXlseTdzQ2wxc2taV2RDdz09Cg==";
    /// The same bytes signed under the former names, as a service under them takes them: `--app-version 999.0.0
    /// shadui-index.exe`.
    pub(crate) const FORMER_SIGNED: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVUNHVEWmVzalVNR2ZUNm9mekNZbTI1MXJhcVR4aU1Dbyt5a3NkS0JmcUlFaFhZeFoxTzZIWmxFT0JhZ3JJMjU5MTJsaEdoM2h1RjdaUzQ0YWNvbmdYbjJ4OUlPaUt5a0FJPQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzk0MDgxNzgyCWZpbGU6c2hhZHVpLWluZGV4LmV4ZQl2ZXJzaW9uOjk5OS4wLjAKdG5wS3N4ZFBzaGg5cmw4aEgrYUsrSkdwbW8yUmpiczdEV3p1QjRURHRsb0VrL2p6S0oyK1JUR3VJcDZMakxuQjM5eHltWElpRnBSZlAyZmVyaE1OQWc9PQo=";
    /// The same bytes signed as a release installer is: `--app-version 999.0.0 Glint_0.99.0_x64-setup.exe`.
    const INSTALLER: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVUNHVEWmVzalVNR2ZUNm9mekNZbTI1MXJhcVR4aU1Dbyt5a3NkS0JmcUlFaFhZeFoxTzZIWmxFT0JhZ3JJMjU5MTJsaEdoM2h1RjdaUzQ0YWNvbmdYbjJ4OUlPaUt5a0FJPQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzk0MDgxNzgyCWZpbGU6R2xpbnRfMC45OS4wX3g2NC1zZXR1cC5leGUJdmVyc2lvbjo5OTkuMC4wCldOK0paT0xweFQ3WVpwUFo1eG9PTFJicyt0SU9pZnBNYTVBMG9ZOFIyVVBNYUJYTUQ4NmUzMExqMVYrMmw5TytlN2dYWnNhUUFOUmhIMjVVa1hzbkRBPT0K";
    /// Signed without a version.
    const UNVERSIONED: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVUNHVEWmVzalVNR2ZUNm9mekNZbTI1MXJhcVR4aU1Dbyt5a3NkS0JmcUlFaFhZeFoxTzZIWmxFT0JhZ3JJMjU5MTJsaEdoM2h1RjdaUzQ0YWNvbmdYbjJ4OUlPaUt5a0FJPQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzk0MDgxNzgyCWZpbGU6Z2xpbnQtaW5kZXguZXhlCmh3VjcvSlZleG1SS2lnczI2OWIrMXRvaExrcnNSUm5Fc1BUQS9haDBWUERNdkFnZkhNNE03L05pZUpZWm1EbTVOZXd0RnZCS1V2eHFmU1ZIaXVCRURRPT0K";

    #[test]
    fn takes_a_later_service_signed_with_the_key() {
        assert_eq!(
            check(EXE, SIGNED, KEY).unwrap(),
            Signed {
                file: "glint-index.exe".into(),
                version: Some("999.0.0".into())
            }
        );
        assert_eq!(verify(EXE, SIGNED, KEY, "0.9.0").unwrap(), "999.0.0");
        assert_eq!(verify(EXE, SIGNED, KEY, "998.99.99").unwrap(), "999.0.0");
        // The same bytes signed for a service under the former names hold too, for the name that service takes.
        assert_eq!(
            check(EXE, FORMER_SIGNED, KEY).unwrap(),
            Signed {
                file: Names::FORMER.exe.into(),
                version: Some("999.0.0".into())
            }
        );
    }

    #[test]
    fn refuses_anything_else() {
        use UpdateError::*;
        let refused = |exe: &[u8], signature: &str, key: &str| verify(exe, signature, key, "0.9.0").unwrap_err();
        for running in ["999.0.0", "1000.0.0"] {
            let e = verify(EXE, SIGNED, KEY, running).unwrap_err();
            assert_eq!(e.to_string(), format!("it's version 999.0.0, not later than {running}"));
        }
        let mut changed = EXE.to_vec();
        changed[3] ^= 1;
        assert!(matches!(refused(&changed, SIGNED, KEY), DoesNotHold(_)));
        assert!(matches!(refused(&EXE[1..], SIGNED, KEY), DoesNotHold(_)));
        assert!(matches!(refused(EXE, INSTALLER, KEY), OtherFile(file) if file == "Glint_0.99.0_x64-setup.exe"));
        // What a service under the former names takes isn't this one's.
        assert!(matches!(refused(EXE, FORMER_SIGNED, KEY), OtherFile(file) if file == "shadui-index.exe"));
        assert!(matches!(refused(EXE, UNVERSIONED, KEY), NoVersion));
        // Glint's own key didn't make these.
        assert!(matches!(refused(EXE, SIGNED, &update_key().unwrap()), DoesNotHold(_)));
        assert!(matches!(
            refused(EXE, "not a signature", KEY),
            NotBase64("the signature")
        ));
        assert!(matches!(refused(EXE, "", KEY), Signature(_)));
        assert!(matches!(refused(EXE, SIGNED, ""), Key(_)));
    }

    #[test]
    fn compares_versions_as_numbers() {
        assert!(newer("0.10.0", "0.9.0"));
        assert!(newer("1.0.0", "0.99.99"));
        assert!(newer("0.9.1", "0.9.0"));
        assert!(!newer("0.9.0", "0.9.0"));
        assert!(!newer("0.8.9", "0.9.0"));
        for odd in [
            "",
            "1",
            "1.2",
            "1.2.3.4",
            "1.2.x",
            "1.2.+3",
            "1..2",
            "-1.0.0",
            "0.10.0-beta",
            "0.10.0+build",
            " 1.0.0",
        ] {
            assert!(!newer(odd, "0.0.1"), "{odd}");
            assert!(!newer("9.9.9", odd), "{odd}");
        }
    }

    #[test]
    fn trusts_the_key_the_apps_updates_are_signed_with() {
        let key = update_key().expect("tauri.conf.json has plugins.updater.pubkey");
        assert!(PublicKey::decode(&base64_text(&key, "the key").unwrap()).is_ok());
    }
}
