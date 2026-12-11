//! Turning instant search on and off (run elevated, once): the service executable is copied to
//! Program Files, where only administrators can change it (a LocalSystem service must never run a
//! file its users could replace), registered to start with Windows, and told who may query it.

use crate::service::{allowed_users, parameters_key};
use crate::store;
use crate::win::{self, Key, known_folder, os_error, wide};
use std::fs;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{
    ERROR_SERVICE_ALREADY_RUNNING, ERROR_SERVICE_DOES_NOT_EXIST, ERROR_SERVICE_NOT_ACTIVE,
};
use windows::Win32::Storage::FileSystem::{MOVEFILE_DELAY_UNTIL_REBOOT, MOVEFILE_REPLACE_EXISTING, MoveFileExW};
use windows::Win32::System::Services::{
    ChangeServiceConfig2W, ChangeServiceConfigW, CloseServiceHandle, ControlService, CreateServiceW, DeleteService,
    OpenSCManagerW, OpenServiceW, QueryServiceStatus, SC_ACTION, SC_ACTION_NONE, SC_ACTION_RESTART, SC_HANDLE,
    SC_MANAGER_ALL_ACCESS, SERVICE_ALL_ACCESS, SERVICE_AUTO_START, SERVICE_CONFIG_DELAYED_AUTO_START_INFO,
    SERVICE_CONFIG_DESCRIPTION, SERVICE_CONFIG_FAILURE_ACTIONS, SERVICE_CONFIG_REQUIRED_PRIVILEGES_INFO,
    SERVICE_CONTROL_STOP, SERVICE_DELAYED_AUTO_START_INFO, SERVICE_DESCRIPTIONW, SERVICE_ERROR_NORMAL,
    SERVICE_FAILURE_ACTIONSW, SERVICE_REQUIRED_PRIVILEGES_INFOW, SERVICE_RUNNING, SERVICE_STATUS,
    SERVICE_STATUS_CURRENT_STATE, SERVICE_STOPPED, SERVICE_WIN32_OWN_PROCESS, StartServiceW,
};
use windows::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject};
use windows::Win32::UI::Shell::FOLDERID_ProgramFiles;
use windows::core::{PCWSTR, PWSTR};

const DESCRIPTION: &str = "Keeps the names and sizes of the files on your NTFS drives in memory so Glint can search them \
                           and size folders instantly. Turn it off in Glint's settings.";

/// The step that failed, reported to the app in the process exit code (step << 16 | Windows error).
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Step {
    #[error("Administrator rights are needed")]
    NotElevated = 2,
    #[error("Couldn't copy the service to Program Files")]
    Copy = 3,
    #[error("Couldn't register the service")]
    Register = 4,
    #[error("The service didn't start")]
    Start = 5,
    #[error("Couldn't remove the service")]
    Remove = 6,
    /// An exit code that names none of these: the process ended some other way.
    #[error("Something went wrong")]
    Unknown = 0,
}

/// A step that failed, and why when Windows said.
#[derive(Debug, thiserror::Error)]
#[error("{step}{}", why.as_ref().map(|why| format!(": {why}")).unwrap_or_default())]
pub struct StepError {
    step: Step,
    why: Option<io::Error>,
}

impl StepError {
    pub fn new(step: Step, why: io::Error) -> Self {
        StepError { step, why: Some(why) }
    }

    pub fn exit_code(&self) -> i32 {
        let error = self.why.as_ref().and_then(io::Error::raw_os_error).unwrap_or(0);
        ((self.step as i32) << 16) | (error & 0xFFFF)
    }

    /// Back from an exit code.
    pub fn from_exit_code(code: u32) -> Self {
        let steps = [Step::NotElevated, Step::Copy, Step::Register, Step::Start, Step::Remove];
        let error = (code & 0xFFFF).cast_signed();
        StepError {
            step: steps
                .into_iter()
                .find(|&step| step as u32 == code >> 16)
                .unwrap_or(Step::Unknown),
            why: (error != 0).then(|| io::Error::from_raw_os_error(error)),
        }
    }
}

struct Sc(SC_HANDLE);

impl Drop for Sc {
    fn drop(&mut self) {
        // SAFETY: the handle came from the service manager for this value alone, and is closed once.
        unsafe {
            let _ = CloseServiceHandle(self.0);
        }
    }
}

/// Opens the service manager.
///
/// # Errors
///
/// When Windows refuses access to the service manager.
fn open_manager() -> io::Result<Sc> {
    // SAFETY: both names are null (this computer, its active database): the call takes no pointer of ours.
    Ok(Sc(unsafe {
        OpenSCManagerW(PCWSTR::null(), PCWSTR::null(), SC_MANAGER_ALL_ACCESS)
    }
    .map_err(os_error)?))
}

/// Opens the installed service; `None` when there is none.
///
/// # Errors
///
/// When Windows refuses to open the service for any reason but that it isn't installed.
fn open_service(manager: &Sc) -> io::Result<Option<Sc>> {
    // SAFETY: `manager` is open; the service's name ends in a NUL, and the temporary that holds it lives until the call
    // has returned.
    match unsafe {
        OpenServiceW(
            manager.0,
            PCWSTR(wide(crate::SERVICE_NAME).as_ptr()),
            SERVICE_ALL_ACCESS,
        )
    } {
        Ok(service) => Ok(Some(Sc(service))),
        Err(e) if e.code() == ERROR_SERVICE_DOES_NOT_EXIST.to_hresult() => Ok(None),
        Err(e) => Err(os_error(e)),
    }
}

/// The service's current state.
///
/// # Errors
///
/// When the service's status can't be read.
fn state(service: &Sc) -> io::Result<SERVICE_STATUS_CURRENT_STATE> {
    let mut status = SERVICE_STATUS::default();
    // SAFETY: `service` is open, and `status` is a local the call fills.
    unsafe { QueryServiceStatus(service.0, &raw mut status) }.map_err(os_error)?;
    Ok(status.dwCurrentState)
}

/// Waits for the service to reach `wanted`, or gives up as soon as it reaches `failed` instead (a start
/// that didn't take), or when `timeout` passes.
///
/// # Errors
///
/// `TimedOut` when the service reaches neither state within `timeout`, an error saying the service stopped
/// when it reaches `failed`, and any error from reading its state.
fn wait_until(
    mut state: impl FnMut() -> io::Result<SERVICE_STATUS_CURRENT_STATE>,
    wanted: SERVICE_STATUS_CURRENT_STATE,
    failed: Option<SERVICE_STATUS_CURRENT_STATE>,
    timeout: Duration,
) -> io::Result<()> {
    let started = Instant::now();
    loop {
        let now = state()?;
        if now == wanted {
            return Ok(());
        }
        if Some(now) == failed {
            return Err(io::Error::other("the service stopped before it started"));
        }
        if started.elapsed() > timeout {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "the service didn't respond in time",
            ));
        }
        thread::sleep(Duration::from_millis(100));
    }
}

/// Waits for the service to reach `wanted`.
///
/// # Errors
///
/// `TimedOut` when the service isn't in the `wanted` state after `timeout`, and any error from reading its state.
fn wait_for(service: &Sc, wanted: SERVICE_STATUS_CURRENT_STATE, timeout: Duration) -> io::Result<()> {
    wait_until(|| state(service), wanted, None, timeout)
}

/// Stops the service and waits for it to stop; one that isn't running is left as it is.
///
/// # Errors
///
/// When the stop request is refused for any reason but that the service isn't running, or the service hasn't stopped
/// within a minute.
fn stop(service: &Sc) -> io::Result<()> {
    let mut status = SERVICE_STATUS::default();
    // SAFETY: `service` is open, and `status` is a local the call fills.
    match unsafe { ControlService(service.0, SERVICE_CONTROL_STOP, &raw mut status) } {
        Ok(()) => {}
        Err(e) if e.code() == ERROR_SERVICE_NOT_ACTIVE.to_hresult() => return Ok(()),
        Err(e) => return Err(os_error(e)),
    }
    wait_for(service, SERVICE_STOPPED, Duration::from_secs(60))
}

/// Where the installed service lives.
///
/// # Errors
///
/// When Windows can't say where Program Files is.
pub(crate) fn install_dir() -> io::Result<PathBuf> {
    Ok(known_folder(&FOLDERID_ProgramFiles)?.join("ShadUI Ripgrep"))
}

fn same_file(a: &Path, b: &Path) -> bool {
    matches!((fs::canonicalize(a), fs::canonicalize(b)), (Ok(a), Ok(b)) if a == b)
}

/// Refuses an explicitly allowed SID that isn't the user signed in to this PC.
///
/// # Errors
///
/// `PermissionDenied` naming the first SID that isn't `signed_in`.
fn only_signed_in(allowed: &[String], signed_in: &str) -> io::Result<()> {
    match allowed.iter().find(|sid| !sid.eq_ignore_ascii_case(signed_in)) {
        Some(other) => Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!("{other} isn't the user signed in to this PC"),
        )),
        None => Ok(()),
    }
}

/// The command line the service manager runs: `target` quoted, then `service`. Built from the path's own
/// UTF-16 units, so a path that isn't valid Unicode names the same file.
fn service_command(target: &Path) -> Vec<u16> {
    let mut command: Vec<u16> = Vec::new();
    command.push(u16::from(b'"'));
    command.extend(target.as_os_str().encode_wide());
    command.push(u16::from(b'"'));
    command.extend(" service".encode_utf16());
    command.push(0);
    command
}

/// Copies, retrying while a just-stopped service's executable is still being released.
///
/// # Errors
///
/// When copying fails for any reason but the destination being in use, or it still is in use after about five seconds
/// of retries.
fn copy(from: &Path, to: &Path) -> io::Result<()> {
    let mut tries = 0;
    loop {
        match fs::copy(from, to) {
            Ok(_) => return Ok(()),
            Err(e) if tries < 50 && e.raw_os_error() == Some(32) => {
                tries += 1;
                thread::sleep(Duration::from_millis(100));
            }
            Err(e) => return Err(e),
        }
    }
}

/// Installs (or updates) the service and starts it. `allow` users are added to those who may use it.
/// `package` is the Microsoft Store copy's package family, when that's what installs it: the service
/// then goes once that package does (store.rs). Any other install clears it, as that copy relies on
/// the service too.
///
/// # Errors
///
/// `NotElevated` when this isn't run as an administrator, `Copy` when stopping the old service or putting the
/// executable in Program Files fails, `Register` when registering or configuring the service or recording its users
/// fails, and `Start` when it isn't running within a minute.
pub(crate) fn install(allow: &[String], package: Option<&str>) -> Result<(), StepError> {
    let fail = |step| move |e: io::Error| StepError::new(step, e);
    if !win::is_elevated() {
        return Err(StepError::new(Step::NotElevated, io::Error::from_raw_os_error(5)));
    }
    let manager = open_manager().map_err(fail(Step::Register))?;
    let existing = open_service(&manager).map_err(fail(Step::Register))?;
    if let Some(service) = &existing {
        stop(service).map_err(fail(Step::Copy))?;
    }

    let dir = install_dir().map_err(fail(Step::Copy))?;
    let target = dir.join(crate::SERVICE_EXE);
    let exe = std::env::current_exe().map_err(fail(Step::Copy))?;
    fs::create_dir_all(&dir).map_err(fail(Step::Copy))?;
    if !same_file(&exe, &target) {
        copy(&exe, &target).map_err(fail(Step::Copy))?;
    }

    // Quoted, so a path with spaces can't be read as another program.
    let command = service_command(&target);
    let name = wide(crate::SERVICE_NAME);
    let display = wide(crate::SERVICE_DISPLAY_NAME);
    let service = match existing {
        Some(service) => {
            // SAFETY: `service` is open; `command` and `display` end in a NUL and outlive the call; the fields left as
            // they are are null.
            unsafe {
                ChangeServiceConfigW(
                    service.0,
                    SERVICE_WIN32_OWN_PROCESS,
                    SERVICE_AUTO_START,
                    SERVICE_ERROR_NORMAL,
                    PCWSTR(command.as_ptr()),
                    PCWSTR::null(),
                    None,
                    PCWSTR::null(),
                    PCWSTR::null(),
                    PCWSTR::null(),
                    PCWSTR(display.as_ptr()),
                )
            }
            .map_err(|e| StepError::new(Step::Register, os_error(e)))?;
            service
        }
        // SAFETY: `manager` is open; `name`, `display` and `command` end in a NUL and outlive the call.
        None => Sc(unsafe {
            CreateServiceW(
                manager.0,
                PCWSTR(name.as_ptr()),
                PCWSTR(display.as_ptr()),
                SERVICE_ALL_ACCESS,
                SERVICE_WIN32_OWN_PROCESS,
                SERVICE_AUTO_START,
                SERVICE_ERROR_NORMAL,
                PCWSTR(command.as_ptr()),
                PCWSTR::null(),
                None,
                PCWSTR::null(),
                PCWSTR::null(), // LocalSystem: reading volumes needs it
                PCWSTR::null(),
            )
        }
        .map_err(|e| StepError::new(Step::Register, os_error(e)))?),
    };
    configure(&service).map_err(fail(Step::Register))?;

    // Without --allow-sid (the NSIS installer's /INSTANTSEARCH), whoever approved the prompt may use it.
    let me = win::current_user_sid().ok();
    if !allow.is_empty() {
        // The elevated helper takes arguments anyone can write: only the user who is signed in may be allowed.
        let signed_in = win::interactive_user_sid().map_err(fail(Step::Register))?;
        only_signed_in(allow, &signed_in).map_err(fail(Step::Register))?;
    }
    let allow = if allow.is_empty() { me.as_slice() } else { allow };
    let mut users = allowed_users().users;
    for sid in allow {
        if win::is_sid(sid) && !users.contains(sid) {
            users.push(sid.clone());
        }
    }
    let parameters = Key::create(&parameters_key(), true).map_err(fail(Step::Register))?;
    parameters
        .set_strings("AllowedUsers", &users)
        .map_err(fail(Step::Register))?;
    match package.filter(|family| store::split(family).is_some()) {
        Some(family) => parameters.set_string(store::VALUE, family),
        None => parameters.delete(store::VALUE).map(drop),
    }
    .map_err(fail(Step::Register))?;

    start(&service).map_err(fail(Step::Start))
}

/// Starts the service and waits for it to run.
///
/// # Errors
///
/// When the start request is refused for any reason but that the service is running already, or it isn't running within
/// a minute.
fn start(service: &Sc) -> io::Result<()> {
    // SAFETY: `service` is open, and no arguments are passed.
    match unsafe { StartServiceW(service.0, None) } {
        Ok(()) => {}
        Err(e) if e.code() == ERROR_SERVICE_ALREADY_RUNNING.to_hresult() => {}
        Err(e) => return Err(os_error(e)),
    }
    wait_until(
        || state(service),
        SERVICE_RUNNING,
        Some(SERVICE_STOPPED),
        Duration::from_secs(60),
    )
}

/// Opens the installed service.
///
/// # Errors
///
/// When the service manager can't be opened, or the service isn't installed.
fn installed_service() -> io::Result<Sc> {
    let manager = open_manager()?;
    open_service(&manager)?.ok_or_else(|| io::Error::from_raw_os_error(ERROR_SERVICE_DOES_NOT_EXIST.0.cast_signed()))
}

/// For `finish-update` (update.rs): once the service's old process (`pid`) has stopped, starts the
/// service again, from the executable now in place.
///
/// # Errors
///
/// When the service isn't installed, its state can't be read, it hasn't stopped within five minutes, or starting it
/// fails.
pub(crate) fn start_after(pid: u32) -> io::Result<()> {
    let service = installed_service()?;
    // SAFETY: the call takes no pointers; a process that is gone makes it fail.
    let process = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, pid) }
        .ok()
        // SAFETY: `OpenProcess` just returned this handle, which nothing else owns or closes.
        .map(|process| unsafe { win::Handle::from_raw(process) });
    // Stopping saves the snapshots, which takes a while on big drives.
    let started = Instant::now();
    while state(&service)? != SERVICE_STOPPED {
        if started.elapsed() > Duration::from_secs(300) {
            return Err(io::Error::new(io::ErrorKind::TimedOut, "the service didn't stop"));
        }
        thread::sleep(Duration::from_millis(100));
    }
    if let Some(process) = process {
        // SAFETY: `process` is the handle opened above, still held.
        unsafe { WaitForSingleObject(process.raw(), 30_000) };
    }
    start(&service)
}

/// For `finish-update`, once the executable from before is back in place: starts it.
///
/// # Errors
///
/// When the service isn't installed, or starting it fails.
pub(crate) fn start_again() -> io::Result<()> {
    let service = installed_service()?;
    let _ = wait_for(&service, SERVICE_STOPPED, Duration::from_secs(30));
    start(&service)
}

/// Description, a delayed start (so it never slows down booting), restarts after a crash, and only
/// the privileges it uses.
///
/// # Errors
///
/// When Windows refuses any of these settings.
fn configure(service: &Sc) -> io::Result<()> {
    let mut description = wide(DESCRIPTION);
    let info = SERVICE_DESCRIPTIONW {
        lpDescription: PWSTR(description.as_mut_ptr()),
    };
    // SAFETY: `service` is open; `info` is a local that points to `description`, a NUL-terminated buffer: both outlive
    // the call, which copies the text.
    unsafe { ChangeServiceConfig2W(service.0, SERVICE_CONFIG_DESCRIPTION, Some((&raw const info).cast())) }
        .map_err(os_error)?;

    let delayed = SERVICE_DELAYED_AUTO_START_INFO {
        fDelayedAutostart: true.into(),
    };
    // SAFETY: `service` is open, and `delayed` is a local that outlives the call.
    unsafe {
        ChangeServiceConfig2W(
            service.0,
            SERVICE_CONFIG_DELAYED_AUTO_START_INFO,
            Some((&raw const delayed).cast()),
        )
    }
    .map_err(os_error)?;

    let mut actions = [
        SC_ACTION {
            Type: SC_ACTION_RESTART,
            Delay: 5_000,
        },
        SC_ACTION {
            Type: SC_ACTION_RESTART,
            Delay: 60_000,
        },
        SC_ACTION {
            Type: SC_ACTION_NONE,
            Delay: 0,
        },
    ];
    let failure = SERVICE_FAILURE_ACTIONSW {
        dwResetPeriod: 86_400,
        cActions: u32::try_from(actions.len()).unwrap_or(u32::MAX),
        lpsaActions: actions.as_mut_ptr(),
        ..Default::default()
    };
    // SAFETY: `service` is open; `failure` is a local that points to `actions`, with its length: both outlive the call.
    unsafe {
        ChangeServiceConfig2W(
            service.0,
            SERVICE_CONFIG_FAILURE_ACTIONS,
            Some((&raw const failure).cast()),
        )
    }
    .map_err(os_error)?;

    // Opening a volume takes membership in Administrators (LocalSystem has it), not a privilege.
    // Everything else LocalSystem holds (debug, impersonate, load driver, act as the OS…) is dropped.
    let mut privileges: Vec<u16> = Vec::new();
    for privilege in [
        "SeChangeNotifyPrivilege",
        "SeBackupPrivilege",
        "SeManageVolumePrivilege",
    ] {
        privileges.extend(privilege.encode_utf16());
        privileges.push(0);
    }
    privileges.push(0);
    let required = SERVICE_REQUIRED_PRIVILEGES_INFOW {
        pmszRequiredPrivileges: PWSTR(privileges.as_mut_ptr()),
    };
    // SAFETY: `service` is open; `required` is a local that points to `privileges`, names each ending in a NUL with one
    // more NUL after the last, as the call reads them: both outlive the call.
    unsafe {
        ChangeServiceConfig2W(
            service.0,
            SERVICE_CONFIG_REQUIRED_PRIVILEGES_INFO,
            Some((&raw const required).cast()),
        )
    }
    .map_err(os_error)
}

/// Stops and removes the service, its snapshots and the installed executable.
///
/// # Errors
///
/// `NotElevated` when this isn't run as an administrator, and `Remove` when finding Program Files, opening, stopping or
/// deleting the service, or deleting the installed executable (after about five seconds of retries) fails.
pub(crate) fn uninstall() -> Result<(), StepError> {
    let fail = |e: io::Error| StepError::new(Step::Remove, e);
    if !win::is_elevated() {
        return Err(StepError::new(Step::NotElevated, io::Error::from_raw_os_error(5)));
    }
    let manager = open_manager().map_err(fail)?;
    if let Some(service) = open_service(&manager).map_err(fail)? {
        stop(&service).map_err(fail)?;
        // SAFETY: `service` is open.
        unsafe { DeleteService(service.0) }.map_err(|e| fail(os_error(e)))?;
    }
    // The service is gone already, so snapshots left behind are reported, not a failed uninstall.
    if let Err(e) = remove_data() {
        eprintln!("Couldn't delete the service's data folder: {e}");
    }
    let dir = install_dir().map_err(fail)?;
    let installed = dir.join(crate::SERVICE_EXE);
    let exe = std::env::current_exe().map_err(fail)?;
    if installed.exists() && !same_file(&exe, &installed) {
        // The process that just stopped may still hold the file for a moment.
        let mut tries = 0;
        while let Err(e) = fs::remove_file(&installed) {
            tries += 1;
            if tries > 50 {
                return Err(fail(e));
            }
            thread::sleep(Duration::from_millis(100));
        }
        if let Err(e) = remove_if_empty(&dir) {
            eprintln!("Couldn't delete {}: {e}", dir.display());
        }
    }
    Ok(())
}

/// Deletes the service's data folder, whose snapshots hold every file name, and the folder above it if that is
/// left empty.
///
/// # Errors
///
/// When the data folder is there but can't be deleted, as when something holds a file in it open.
fn remove_data() -> io::Result<()> {
    let Ok(data) = win::data_dir() else {
        return Ok(());
    };
    match fs::remove_dir_all(&data) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        other => other?,
    }
    data.parent().map_or(Ok(()), remove_if_empty)
}

/// Deletes `dir` if nothing is left in it. A folder that still holds something stays, and that isn't a failure.
///
/// # Errors
///
/// When `dir` can't be deleted for any other reason, as when access to it is denied.
fn remove_if_empty(dir: &Path) -> io::Result<()> {
    match fs::remove_dir(dir) {
        Err(e) if !matches!(e.kind(), io::ErrorKind::DirectoryNotEmpty | io::ErrorKind::NotFound) => Err(e),
        _ => Ok(()),
    }
}

/// Removes the service from inside it, once the Microsoft Store package that installed it is gone
/// (store.rs): Windows deletes the service as it stops, its snapshots go now, and its executable, which
/// is running, is moved aside and deleted at the next restart (as is its folder, if nothing is in it
/// by then: turning instant search on again before that puts a new one there).
///
/// # Errors
///
/// When the service manager can't be opened, the service can't be marked for deletion, or the executable can't be moved
/// aside or its deletion scheduled.
pub(crate) fn remove_self() -> io::Result<()> {
    let manager = open_manager()?;
    if let Some(service) = open_service(&manager)? {
        // SAFETY: `service` is open.
        unsafe { DeleteService(service.0) }.map_err(os_error)?;
    }
    // Nowhere to report a failure: the service is stopping, and its log is in that folder.
    let _ = remove_data();
    let dir = install_dir()?;
    let removed = dir.join(format!("{}.removed", crate::SERVICE_EXE));
    let (exe, removed_w, dir_w) = (wide(dir.join(crate::SERVICE_EXE)), wide(&removed), wide(&dir));
    // SAFETY: the three paths end in a NUL and outlive the calls; a null new name, with `MOVEFILE_DELAY_UNTIL_REBOOT`,
    // is how a delete at the next restart is asked for.
    unsafe {
        MoveFileExW(
            PCWSTR(exe.as_ptr()),
            PCWSTR(removed_w.as_ptr()),
            MOVEFILE_REPLACE_EXISTING,
        )
        .map_err(os_error)?;
        MoveFileExW(PCWSTR(removed_w.as_ptr()), PCWSTR::null(), MOVEFILE_DELAY_UNTIL_REBOOT).map_err(os_error)?;
        let _ = MoveFileExW(PCWSTR(dir_w.as_ptr()), PCWSTR::null(), MOVEFILE_DELAY_UNTIL_REBOOT);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_explicit_sid_is_the_user_who_is_signed_in() {
        let signed_in = "S-1-5-21-1-2-3-1001".to_string();
        assert!(only_signed_in(&[], &signed_in).is_ok());
        assert!(only_signed_in(std::slice::from_ref(&signed_in), &signed_in).is_ok());
        let other = vec!["S-1-5-21-1-2-3-1002".to_string()];
        assert!(only_signed_in(&other, &signed_in).is_err());
    }

    #[test]
    fn a_service_that_stopped_is_not_waited_for() {
        use std::cell::Cell;
        use windows::Win32::System::Services::SERVICE_START_PENDING;
        let states = [SERVICE_START_PENDING, SERVICE_STOPPED];
        let asked = Cell::new(0);
        let result = wait_until(
            || {
                let at = asked.get();
                asked.set(at + 1);
                Ok(states[at.min(states.len() - 1)])
            },
            SERVICE_RUNNING,
            Some(SERVICE_STOPPED),
            Duration::from_millis(250),
        );
        let error = result.unwrap_err();
        assert!(error.to_string().contains("stopped"), "{error}");
    }

    #[test]
    fn the_service_command_line_keeps_a_path_that_isnt_valid_unicode() {
        use std::os::windows::ffi::OsStringExt;
        // "C:\\Program Files\\x\u{D800}\\shadui-index.exe", with an unpaired surrogate.
        let mut units: Vec<u16> = r"C:\Program Files\x".encode_utf16().collect();
        units.push(0xD800);
        units.extend(r"\shadui-index.exe".encode_utf16());
        let path = PathBuf::from(std::ffi::OsString::from_wide(&units));
        let command = service_command(&path);
        assert_eq!(command.first(), Some(&u16::from(b'"')));
        assert_eq!(command.last(), Some(&0));
        assert!(!command.contains(&0xFFFD), "no unit is replaced");
        assert!(
            command.windows(units.len()).any(|window| window == units),
            "the path stays whole"
        );
    }

    #[test]
    fn exit_codes_carry_the_step_and_the_error() {
        let failed = StepError::new(Step::Copy, io::Error::from_raw_os_error(5));
        assert_eq!(failed.exit_code(), 0x0003_0005);
        assert!(
            failed
                .to_string()
                .starts_with("Couldn't copy the service to Program Files: ")
        );
        for failed in [failed, StepError::new(Step::Remove, io::Error::from_raw_os_error(2))] {
            let back = StepError::from_exit_code(failed.exit_code().cast_unsigned());
            assert_eq!(back.to_string(), failed.to_string());
        }
        // Without a Windows error, the step alone; a code of no step (a crash's) says only that.
        assert_eq!(
            StepError::from_exit_code(4 << 16).to_string(),
            "Couldn't register the service"
        );
        assert_eq!(
            StepError::from_exit_code(0xC000_0000).to_string(),
            "Something went wrong"
        );
    }

    #[test]
    fn a_folder_goes_only_when_it_is_empty_and_one_that_isnt_is_no_failure() {
        let dir = std::env::temp_dir().join(format!("shadui-index-install-{}", std::process::id()));
        crate::remove_test_files(&dir);
        fs::create_dir_all(dir.join("inner")).unwrap();
        fs::write(dir.join("inner").join("kept.txt"), b"x").unwrap();
        remove_if_empty(&dir).unwrap();
        assert!(dir.join("inner").join("kept.txt").exists());
        fs::remove_file(dir.join("inner").join("kept.txt")).unwrap();
        remove_if_empty(&dir.join("inner")).unwrap();
        remove_if_empty(&dir).unwrap();
        assert!(!dir.exists());
        // A folder that is gone already is no failure either.
        remove_if_empty(&dir).unwrap();
    }
}
