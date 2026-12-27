//! Running as a Windows service: the control dispatcher, reporting state to the service manager,
//! and the run loop shared with `glint-index run` in a console.

use crate::engine::{Engine, Stop};
use crate::update::Updater;
use crate::win::{self, os_error, wide};
use crate::{Names, pipe, portable, store};
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use windows::Win32::Foundation::{ERROR_CALL_NOT_IMPLEMENTED, NO_ERROR};
use windows::Win32::System::Services::{
    RegisterServiceCtrlHandlerExW, SERVICE_ACCEPT_SHUTDOWN, SERVICE_ACCEPT_STOP, SERVICE_CONTROL_INTERROGATE,
    SERVICE_CONTROL_SHUTDOWN, SERVICE_CONTROL_STOP, SERVICE_RUNNING, SERVICE_START_PENDING, SERVICE_STATUS,
    SERVICE_STATUS_CURRENT_STATE, SERVICE_STATUS_HANDLE, SERVICE_STOP_PENDING, SERVICE_STOPPED, SERVICE_TABLE_ENTRYW,
    SERVICE_WIN32_OWN_PROCESS, SetServiceStatus, StartServiceCtrlDispatcherW,
};
use windows::Win32::UI::Shell::FOLDERID_ProgramFiles;
use windows::core::{PCWSTR, PWSTR};

/// The registry value, under the service's parameters key ([`Names::parameters_key`]), that lists the users (SIDs) who
/// may use it.
pub(crate) const ALLOWED_USERS: &str = "AllowedUsers";

/// The users (SIDs) the installer allowed, and why the list couldn't be read when it couldn't.
pub(crate) struct Allowed {
    pub users: Vec<String>,
    pub unreadable: Option<io::Error>,
}

impl Allowed {
    /// A list that was read.
    pub(crate) fn users(users: Vec<String>) -> Allowed {
        Allowed {
            users,
            unreadable: None,
        }
    }

    /// What the log says: who may use it, saying when the list couldn't be read (only administrators may then).
    fn line(&self) -> String {
        match (&self.unreadable, self.users.is_empty()) {
            (Some(e), _) => format!("allowed users: administrators only (couldn't read the list: {e})"),
            (None, true) => "allowed users: administrators only".to_string(),
            (None, false) => format!("allowed users: {}", self.users.join(", ")),
        }
    }
}

/// Who may use the service.
pub(crate) fn allowed_users() -> Allowed {
    match win::Key::open(&Names::CURRENT.parameters_key()).and_then(|key| key.strings(ALLOWED_USERS)) {
        Ok(users) => Allowed::users(users),
        Err(e) => Allowed {
            users: Vec::new(),
            unreadable: Some(e),
        },
    }
}

/// The Microsoft Store package that installed the service, if the Store's Glint did (store.rs).
pub(crate) fn store_package() -> Option<String> {
    win::Key::open(&Names::CURRENT.parameters_key())
        .and_then(|key| key.string(store::VALUE))
        .ok()
        .filter(|family| !family.is_empty())
}

/// Held while what the service goes with is read and written, as each connection has a thread of its own.
static GOES_WITH: Mutex<()> = Mutex::new(());

/// An installed Glint uses the service: it stays when the Store's copy goes, or the portable ones. True if it went with
/// one of those until now.
///
/// # Errors
///
/// When the service's registry key can't be opened for writing, or its values can't be deleted.
pub(crate) fn claim() -> io::Result<bool> {
    let _held = GOES_WITH.lock().unwrap_or_else(PoisonError::into_inner);
    let key = win::Key::create(&Names::CURRENT.parameters_key(), true)?;
    let went_with = [key.delete(store::VALUE)?, key.delete(portable::COPIES)?];
    key.delete(portable::UNSEEN)?;
    Ok(went_with.contains(&true))
}

/// The portable copy of Glint whose program is `program` uses the service. It is recorded when the service goes with
/// such copies, and true then, unless it was already.
///
/// # Errors
///
/// When the service's registry key can't be opened for writing, or its values can't be read or written.
pub(crate) fn used_by(program: &str, engine: &Engine) -> io::Result<bool> {
    let _held = GOES_WITH.lock().unwrap_or_else(PoisonError::into_inner);
    let key = win::Key::create(&Names::CURRENT.parameters_key(), true)?;
    let copies = key.listed(portable::COPIES)?;
    if copies.is_empty() {
        return Ok(false);
    }
    let gone = |copy: &str| engine.has_file(copy.as_bytes()) == Some(false);
    let now = portable::with(copies.clone(), program, gone);
    if now == copies {
        return Ok(false);
    }
    key.set_strings(portable::COPIES, &now)?;
    Ok(true)
}

/// Looks once for the portable copies that the service goes with, and counts the looks in a row without a sign of any.
/// True when that is enough, and the service removes itself.
///
/// # Errors
///
/// As [`used_by`].
fn look_for_copies(engine: &Engine) -> io::Result<bool> {
    let _held = GOES_WITH.lock().unwrap_or_else(PoisonError::into_inner);
    let key = win::Key::create(&Names::CURRENT.parameters_key(), true)?;
    let copies = key.listed(portable::COPIES)?;
    let was_asked = engine.asked.swap(false, Ordering::Relaxed);
    if copies.is_empty() {
        return Ok(false);
    }
    let before = key
        .string(portable::UNSEEN)
        .map_or(0, |looks| looks.parse().unwrap_or(0));
    let there = if was_asked {
        Some(true)
    } else {
        portable::any(copies.iter().map(|copy| engine.has_file(copy.as_bytes())))
    };
    let unseen = if there == Some(true) { 0 } else { before + 1 };
    if unseen != before {
        key.set_string(portable::UNSEEN, &unseen.to_string())?;
    }
    Ok(portable::goes(there, unseen))
}

/// Once no portable copy of Glint is left that the service goes with (portable.rs), sets `remove` and stops the
/// service.
fn watch_copies(engine: Arc<Engine>, stop: Arc<Stop>, remove: Arc<AtomicBool>) {
    std::thread::spawn(move || {
        while !stop.sleep(portable::EVERY) {
            match look_for_copies(&engine) {
                Ok(false) => {}
                Ok(true) => {
                    engine
                        .log
                        .line("no portable Glint uses the service any more: removing it");
                    remove.store(true, Ordering::SeqCst);
                    stop.set();
                }
                Err(e) => engine
                    .log
                    .line(&format!("couldn't look for the portable copies of Glint: {e}")),
            }
        }
    });
}

/// Whether Windows has the package family installed for any account (which only an administrator, or
/// LocalSystem, may ask); None when it can't tell.
fn registered(family: &str) -> Option<bool> {
    use windows::Management::Deployment::PackageManager;
    let packages = PackageManager::new()
        .ok()?
        .FindPackagesByPackageFamilyName(&family.into())
        .ok()?;
    packages.First().ok()?.HasCurrent().ok()
}

/// Once the Microsoft Store package that installed the service is gone for every account (looked for
/// now and then, store.rs), sets `remove` and stops the service.
fn watch_package(stop: Arc<Stop>, remove: Arc<AtomicBool>) {
    let Ok(apps) = win::known_folder(&FOLDERID_ProgramFiles).map(|dir| dir.join("WindowsApps")) else {
        return;
    };
    std::thread::spawn(move || {
        let present = || match store_package() {
            Some(family) => store::present(registered(&family), store::installed_in(&apps, &family).ok()),
            None => Some(true),
        };
        if store::watch(present, |time| stop.sleep(time), store::EVERY, store::AGAIN) {
            remove.store(true, Ordering::SeqCst);
            stop.set();
        }
    });
}

/// The installed service can update itself (update.rs), from the folder it runs in: Program Files,
/// where only administrators can write. A copy run from anywhere else can't.
fn updater(stop: &Arc<Stop>) -> Option<Arc<Updater>> {
    let exe = std::env::current_exe().ok()?;
    let installed = crate::install::installed_exe(&Names::CURRENT).ok()?;
    let same = matches!((std::fs::canonicalize(&exe), std::fs::canonicalize(&installed)), (Ok(a), Ok(b)) if a == b);
    let dir = exe.parent().filter(|_| same)?.to_path_buf();
    Some(Arc::new(Updater::new(dir, stop.clone())))
}

/// Runs the index until `stop` is set: answers on the pipe once it's listening (the drives fill
/// in as they're read), then stops the workers, which save their snapshots. `installed` when it's the
/// Windows service, which can update itself, and which stops and sets this when it is to be removed.
///
/// # Errors
///
/// When the data folder can't be found, or the pipe can't be served (`pipe::serve`).
pub(crate) fn run(
    stop: &Arc<Stop>,
    allowed: &Allowed,
    only: Option<Vec<char>>,
    echo: bool,
    installed: Option<&Arc<AtomicBool>>,
    ready: impl FnOnce(),
) -> io::Result<()> {
    // The pool's threads go through every name for each search: at high quality of service, so Windows
    // lets them use every core (win::high_qos). Built before anything uses it.
    let _ = rayon::ThreadPoolBuilder::new()
        .start_handler(|_| win::high_qos())
        .build_global();
    let engine = Engine::start(win::data_dir(&Names::CURRENT)?, only, echo);
    engine.log.line(&allowed.line());
    let updater = installed.and_then(|_| updater(stop));
    if installed.is_some() && updater.is_none() {
        engine
            .log
            .line("not running from Program Files: it won't update itself");
    }
    let server = match pipe::serve(engine.clone(), &allowed.users, updater) {
        Ok(server) => server,
        Err(e) => {
            engine.log.line(&format!("can't open the pipe: {e}"));
            engine.stop();
            return Err(e);
        }
    };
    if let Some(remove) = installed {
        watch_copies(engine.clone(), stop.clone(), remove.clone());
    }
    ready();
    stop.wait();
    server.stop();
    engine.stop();
    Ok(())
}

struct Control {
    status: SERVICE_STATUS_HANDLE,
    stop: Arc<Stop>,
}

// SAFETY: the handle is a token the service manager hands out, good on any thread.
unsafe impl Send for Control {}

/// What the control handler needs, set once by `service_main`. The service manager calls the handler on a thread
/// of its own, and a static keeps that free of the raw context pointer the handler could take instead.
static CONTROL: OnceLock<Mutex<Control>> = OnceLock::new();

fn report(status: SERVICE_STATUS_HANDLE, state: SERVICE_STATUS_CURRENT_STATE, exit: u32, wait_hint: u32) {
    let accepted = if state == SERVICE_RUNNING {
        SERVICE_ACCEPT_STOP | SERVICE_ACCEPT_SHUTDOWN
    } else {
        0
    };
    let status_info = SERVICE_STATUS {
        dwServiceType: SERVICE_WIN32_OWN_PROCESS,
        dwCurrentState: state,
        dwControlsAccepted: accepted,
        dwWin32ExitCode: exit,
        dwServiceSpecificExitCode: 0,
        dwCheckPoint: 0,
        dwWaitHint: wait_hint,
    };
    // SAFETY: the handle goes by value (one the service manager no longer knows makes the call fail), and `status_info`
    // is a local.
    unsafe {
        let _ = SetServiceStatus(status, &raw const status_info);
    }
}

/// Hands the process to the service manager; returns when the service has stopped.
///
/// # Errors
///
/// When the service manager refuses the dispatch, as when this isn't started as a service.
pub(crate) fn dispatch() -> io::Result<()> {
    let mut name = wide(Names::CURRENT.service);
    let table = [
        SERVICE_TABLE_ENTRYW {
            lpServiceName: PWSTR(name.as_mut_ptr()),
            lpServiceProc: Some(service_main),
        },
        SERVICE_TABLE_ENTRYW::default(),
    ];
    // SAFETY: `table` ends with the empty entry the call reads up to, and its one name ends in a NUL; both outlive the
    // call, which returns only once the service has stopped.
    unsafe { StartServiceCtrlDispatcherW(table.as_ptr()) }.map_err(os_error)
}

/// The service's main function: the service manager calls it, on a thread of its own, once `dispatch` has connected.
///
/// # Safety
/// For the service control dispatcher to call.
unsafe extern "system" fn service_main(_argc: u32, _argv: *mut PWSTR) {
    let name = wide(Names::CURRENT.service);
    // SAFETY: `name` ends in a NUL and outlives the call; `control` takes no context, so none is given.
    let Ok(status) = (unsafe { RegisterServiceCtrlHandlerExW(PCWSTR(name.as_ptr()), Some(control), None) }) else {
        return;
    };
    let stop = Arc::new(Stop::default());
    let _ = CONTROL.set(Mutex::new(Control {
        status,
        stop: stop.clone(),
    }));
    report(status, SERVICE_START_PENDING, 0, 10_000);
    let remove = Arc::new(AtomicBool::new(false));
    watch_package(stop.clone(), remove.clone());
    let result = run(&stop, &allowed_users(), None, false, Some(&remove), || {
        report(status, SERVICE_RUNNING, 0, 0);
    });
    let exit = match result {
        Ok(()) => 0,
        Err(e) => e.raw_os_error().map_or(1, i32::cast_unsigned),
    };
    if remove.load(Ordering::SeqCst) {
        report(status, SERVICE_STOP_PENDING, 0, 30_000);
        // Nowhere to report a failure: the log is in the data folder this deletes.
        let _ = crate::install::remove_self();
    }
    report(status, SERVICE_STOPPED, exit, 0);
}

/// What the service manager asks of the running service: to stop (at shutdown too), or how it is.
///
/// # Safety
/// For the service manager to call, as the handler `service_main` registers.
unsafe extern "system" fn control(
    code: u32,
    _kind: u32,
    _data: *mut core::ffi::c_void,
    _context: *mut core::ffi::c_void,
) -> u32 {
    match code {
        SERVICE_CONTROL_STOP | SERVICE_CONTROL_SHUTDOWN => {
            if let Some(control) = CONTROL.get() {
                let control = control.lock().unwrap_or_else(PoisonError::into_inner);
                // Saving snapshots takes a moment on big drives.
                report(control.status, SERVICE_STOP_PENDING, 0, 30_000);
                control.stop.set();
            }
            NO_ERROR.0
        }
        SERVICE_CONTROL_INTERROGATE => NO_ERROR.0,
        _ => ERROR_CALL_NOT_IMPLEMENTED.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_when_the_allowed_users_couldnt_be_read() {
        assert_eq!(Allowed::users(Vec::new()).line(), "allowed users: administrators only");
        assert_eq!(
            Allowed::users(vec!["S-1-5-18".into()]).line(),
            "allowed users: S-1-5-18"
        );
        let unreadable = Allowed {
            users: Vec::new(),
            unreadable: Some(io::Error::from_raw_os_error(5)),
        };
        assert!(
            unreadable.line().contains("couldn't read the list"),
            "{}",
            unreadable.line()
        );
    }

    #[test]
    fn asks_windows_whether_a_package_is_installed() {
        // Every account's packages are an administrator's to read: unelevated, it can't tell (which
        // keeps the service), never that it's gone.
        let nothing = registered("Glint.NotInstalled_0000000000000");
        assert_eq!(nothing, win::is_elevated().then_some(false));
    }
}
