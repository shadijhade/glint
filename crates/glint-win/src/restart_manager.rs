//! Windows' Restart Manager, asked which processes have files open.

use crate::error::{CallError, Named};
use crate::text::{until_zero, wide};
use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::ptr;
use windows::Win32::Foundation::{ERROR_MORE_DATA, FILETIME, WIN32_ERROR};

const CCH_RM_SESSION_KEY: usize = 32;
const CCH_RM_MAX_APP_NAME: usize = 255;
const CCH_RM_MAX_SVC_NAME: usize = 63;

/// The most files passed to one `RmRegisterResources` call.
const BATCH: usize = 128;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct RmUniqueProcess {
    dw_process_id: u32,
    process_start_time: FILETIME,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct RmProcessInfo {
    process: RmUniqueProcess,
    str_app_name: [u16; CCH_RM_MAX_APP_NAME + 1],
    str_service_short_name: [u16; CCH_RM_MAX_SVC_NAME + 1],
    application_type: u32,
    app_status: u32,
    ts_session_id: u32,
    b_restartable: i32,
}

impl Default for RmProcessInfo {
    fn default() -> Self {
        Self {
            process: RmUniqueProcess::default(),
            str_app_name: [0; CCH_RM_MAX_APP_NAME + 1],
            str_service_short_name: [0; CCH_RM_MAX_SVC_NAME + 1],
            application_type: 0,
            app_status: 0,
            ts_session_id: 0,
            b_restartable: 0,
        }
    }
}

#[link(name = "rstrtmgr")]
unsafe extern "system" {
    fn RmStartSession(p_session_handle: *mut u32, dw_session_flags: u32, str_session_key: *mut u16) -> u32;
    fn RmEndSession(dw_session_handle: u32) -> u32;
    fn RmRegisterResources(
        dw_session_handle: u32,
        n_files: u32,
        rgs_file_names: *const *const u16,
        n_applications: u32,
        rg_applications: *const RmUniqueProcess,
        n_services: u32,
        rgs_service_names: *const *const u16,
    ) -> u32;
    fn RmGetList(
        dw_session_handle: u32,
        pn_proc_info_needed: *mut u32,
        pn_proc_info: *mut u32,
        rg_affected_apps: *mut RmProcessInfo,
        lpdw_reboot_reasons: *mut u32,
    ) -> u32;
}

/// A Restart Manager session, ended when this is dropped.
#[derive(Debug)]
pub struct Session(u32);

impl Session {
    /// Starts a session.
    ///
    /// # Errors
    ///
    /// When Windows can't start one.
    pub fn start() -> Result<Self, CallError> {
        let mut handle = 0u32;
        let mut key = [0u16; CCH_RM_SESSION_KEY + 1];
        // SAFETY: `handle` is a local the call writes, and `key` has the `CCH_RM_SESSION_KEY + 1` units the call asks
        // for.
        let status = unsafe { RmStartSession(&raw mut handle, 0, key.as_mut_ptr()) };
        WIN32_ERROR(status).ok().named("RmStartSession")?;
        Ok(Self(handle))
    }

    /// Registers the files at `paths` with the session. Each path goes as it is, without the `\\?\` prefix, as
    /// Restart Manager refuses a name of `MAX_PATH` units or more with `ERROR_WRITE_FAULT`, prefix or not.
    ///
    /// # Errors
    ///
    /// When Windows refuses a batch of them. The batches before it stay registered.
    ///
    /// # Panics
    ///
    /// Never, since a batch holds at most `BATCH` files.
    pub fn register_files(&self, paths: &[impl AsRef<Path>]) -> Result<(), CallError> {
        let names: Vec<Vec<u16>> = paths.iter().map(|path| wide(path.as_ref())).collect();
        for batch in names.chunks(BATCH) {
            let pointers: Vec<*const u16> = batch.iter().map(Vec::as_ptr).collect();
            let count = u32::try_from(pointers.len()).expect("a batch holds at most BATCH files");
            // SAFETY: `pointers` holds `count` pointers to names that end in a zero and that `names` owns, which
            // outlives the call; no applications or services are passed.
            let status =
                unsafe { RmRegisterResources(self.0, count, pointers.as_ptr(), 0, ptr::null(), 0, ptr::null()) };
            WIN32_ERROR(status).ok().named("RmRegisterResources")?;
        }
        Ok(())
    }

    /// The processes that have the registered files open.
    ///
    /// # Errors
    ///
    /// When Windows can't list them, or keeps saying it has more than it gave room for after four asks.
    pub fn processes(&self) -> Result<Vec<Process>, CallError> {
        let mut reasons = 0u32;
        let infos = gather(|needed, count, room| {
            let room = room.map_or(ptr::null_mut(), <[RmProcessInfo]>::as_mut_ptr);
            // SAFETY: `count` is how many entries `room` has room for when it isn't null, which `gather` sets
            // together with the room; the other pointers are to locals.
            unsafe { RmGetList(self.0, needed, count, room, &raw mut reasons) }
        })?;
        Ok(infos
            .iter()
            .map(|info| Process {
                id: info.process.dw_process_id,
                name: OsString::from_wide(until_zero(&info.str_app_name)),
                kind: AppKind::from_raw(info.application_type),
            })
            .collect())
    }
}

/// The entries `ask` lists, asking again with room for more while Windows says there are more, up to four asks in
/// all. `ask` gets the number of entries it has room for in `count`, fills the room it is given, and returns
/// Windows' status, as `RmGetList` does.
///
/// # Errors
///
/// When Windows can't list them, or still has more after the fourth ask.
fn gather(
    mut ask: impl FnMut(&mut u32, &mut u32, Option<&mut [RmProcessInfo]>) -> u32,
) -> Result<Vec<RmProcessInfo>, CallError> {
    let (mut needed, mut count) = (0u32, 0u32);
    let mut infos: Vec<RmProcessInfo> = Vec::new();
    for _ in 0..4 {
        let room = if infos.is_empty() {
            None
        } else {
            count = u32::try_from(infos.len()).unwrap_or(u32::MAX);
            Some(infos.as_mut_slice())
        };
        let status = ask(&mut needed, &mut count, room);
        if status != ERROR_MORE_DATA.0 {
            WIN32_ERROR(status).ok().named("RmGetList")?;
            infos.truncate(count as usize);
            return Ok(infos);
        }
        count = needed.max(1);
        infos.resize(count as usize, RmProcessInfo::default());
    }
    // Four answers of "more" in a row: Windows never gave the whole list, so what it gave is not trusted.
    Err(windows::core::Error::from(WIN32_ERROR(ERROR_MORE_DATA.0))).named("RmGetList")
}

impl Drop for Session {
    fn drop(&mut self) {
        // SAFETY: the session is the one `RmStartSession` gave, ended once, here.
        let _ = unsafe { RmEndSession(self.0) };
    }
}

/// A process that has a registered file open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Process {
    /// Its ID, which is 0 in an entry Windows didn't fill in.
    pub id: u32,
    /// The name the Restart Manager gives it, which is empty when it gives none.
    pub name: OsString,
    /// What kind of process it is.
    pub kind: AppKind,
}

impl Process {
    /// The path of the program the process runs. `None` when the process has ended or Windows won't say.
    #[must_use]
    pub fn image_path(&self) -> Option<PathBuf> {
        crate::process::image_path(self.id)
    }
}

/// What kind of process has a file open, as `RM_APP_TYPE` says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppKind {
    /// A kind Windows doesn't name.
    Unknown,
    /// An app of its own process, with a top-level window.
    MainWindow,
    /// An app that has no process of its own or no top-level window.
    OtherWindow,
    /// A Windows service.
    Service,
    /// File Explorer.
    Explorer,
    /// A console app of its own process.
    Console,
    /// A process that may be critical to Windows, which can't be shut down.
    Critical,
}

impl AppKind {
    /// The kind that an `RM_APP_TYPE` value names.
    fn from_raw(value: u32) -> Self {
        match value {
            1 => Self::MainWindow,
            2 => Self::OtherWindow,
            3 => Self::Service,
            4 => Self::Explorer,
            5 => Self::Console,
            1000 => Self::Critical,
            _ => Self::Unknown,
        }
    }
}

#[cfg(test)]
#[expect(clippy::disallowed_methods, reason = "tests check their own paths as text")]
mod tests {
    use super::*;

    #[test]
    fn kinds_are_read_from_their_values() {
        assert_eq!(
            [0, 1, 2, 3, 4, 5, 6, 1000].map(AppKind::from_raw),
            [
                AppKind::Unknown,
                AppKind::MainWindow,
                AppKind::OtherWindow,
                AppKind::Service,
                AppKind::Explorer,
                AppKind::Console,
                AppKind::Unknown,
                AppKind::Critical,
            ]
        );
    }

    /// After four answers of "more", the entries are not a finished list, so they must not come back as processes.
    #[test]
    fn a_list_that_keeps_growing_is_an_error_not_made_up_entries() {
        let asks = std::cell::Cell::new(0);
        let result = gather(|needed, _, _| {
            asks.set(asks.get() + 1);
            *needed = u32::try_from(asks.get()).expect("a small count") + 1;
            ERROR_MORE_DATA.0
        });
        assert_eq!(asks.get(), 4, "it gives up after four asks");
        assert!(result.is_err(), "the entries are not a finished list");
    }

    /// A list Windows finished is returned as it wrote it.
    #[test]
    fn a_finished_answer_is_the_list() {
        let asks = std::cell::Cell::new(0);
        let entries = gather(|needed, count, room| {
            asks.set(asks.get() + 1);
            *needed = 1;
            if asks.get() == 1 {
                return ERROR_MORE_DATA.0;
            }
            if let Some(room) = room {
                room[0] = RmProcessInfo::default();
            }
            *count = 1;
            0
        })
        .expect("a list");
        assert_eq!(entries.len(), 1);
    }

    #[test]
    fn a_file_this_process_holds_open_is_found_with_its_program() {
        let dir = std::env::temp_dir().join(format!("glint-win-restart-manager-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a test folder");
        let file = dir.join("held.txt");
        std::fs::write(&file, b"held").expect("a file");
        // The long path, without the \\?\ prefix, where the temp folder has an 8.3 name, as a CI runner's does.
        let file = std::fs::canonicalize(&file)
            .map(|path| PathBuf::from(path.to_string_lossy().trim_start_matches(r"\\?\")))
            .expect("the file's path");
        let held = std::fs::File::open(&file).expect("the file opens");
        let session = Session::start().expect("a session");
        session.register_files(&[&file]).expect("the file is registered");
        let processes = session.processes().expect("the processes");
        drop(held);
        let _ = std::fs::remove_dir_all(&dir);
        let this = processes
            .iter()
            .find(|process| process.id == std::process::id())
            .expect("this process is among them");
        let program = std::env::current_exe().expect("this program's path");
        assert_eq!(
            this.image_path()
                .and_then(|path| path.file_name().map(ToOwned::to_owned)),
            program.file_name().map(ToOwned::to_owned)
        );
    }
}
