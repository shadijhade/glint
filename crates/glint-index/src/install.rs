//! Turning instant search on and off (run elevated, once): the service executable is copied to
//! Program Files, where only administrators can change it (a LocalSystem service must never run a
//! file its users could replace), registered to start with Windows, and told who may query it. A service
//! still under the names it had until 0.21 moves to the current ones as this installs (former.rs).

use crate::former::Former;
use crate::service::ALLOWED_USERS;
use crate::win::{self, Key, known_folder, os_error, wide};
use crate::{Names, portable, store};
use std::fs;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{
    ERROR_SERVICE_ALREADY_RUNNING, ERROR_SERVICE_DOES_NOT_EXIST, ERROR_SERVICE_NOT_ACTIVE,
};
use windows::Win32::Storage::FileSystem::{
    MOVE_FILE_FLAGS, MOVEFILE_DELAY_UNTIL_REBOOT, MOVEFILE_REPLACE_EXISTING, MoveFileExW,
};
use windows::Win32::System::Services::{
    ChangeServiceConfig2W, ChangeServiceConfigW, CloseServiceHandle, ControlService, CreateServiceW, DeleteService,
    ENUM_SERVICE_TYPE, OpenSCManagerW, OpenServiceW, QueryServiceStatus, SC_ACTION, SC_ACTION_NONE, SC_ACTION_RESTART,
    SC_HANDLE, SC_MANAGER_ALL_ACCESS, SERVICE_ALL_ACCESS, SERVICE_AUTO_START, SERVICE_CONFIG_DELAYED_AUTO_START_INFO,
    SERVICE_CONFIG_DESCRIPTION, SERVICE_CONFIG_FAILURE_ACTIONS, SERVICE_CONFIG_REQUIRED_PRIVILEGES_INFO,
    SERVICE_CONTROL_STOP, SERVICE_DELAYED_AUTO_START_INFO, SERVICE_DESCRIPTIONW, SERVICE_ERROR, SERVICE_ERROR_NORMAL,
    SERVICE_FAILURE_ACTIONSW, SERVICE_NO_CHANGE, SERVICE_REQUIRED_PRIVILEGES_INFOW, SERVICE_RUNNING,
    SERVICE_START_TYPE, SERVICE_STATUS, SERVICE_STATUS_CURRENT_STATE, SERVICE_STOPPED, SERVICE_WIN32_OWN_PROCESS,
    StartServiceW,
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

/// Which copy of Glint turns the service on, which decides when the service removes itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TurnedOnBy<'a> {
    /// One that an installer looks after. The service stays until it is turned off.
    Installed,
    /// The Microsoft Store's, by its package family. The service goes once that is uninstalled (store.rs).
    Store(&'a str),
    /// A portable one, by the path of its program. The service goes once no such copy is left (portable.rs), unless
    /// it was another Glint's already.
    Portable(&'a str),
}

impl TurnedOnBy<'_> {
    /// What the service goes with once this copy has turned it on, from what the one that is there goes with (`had`,
    /// whose users are left to the caller).
    fn goes_with(self, had: Option<Parameters>) -> Parameters {
        match self {
            Self::Installed => Parameters::default(),
            Self::Store(family) => Parameters {
                package: store::split(family).map(|_| family.to_owned()),
                ..Parameters::default()
            },
            Self::Portable(program) => match had {
                Some(anothers) if anothers.copies.is_empty() => anothers,
                had => Parameters {
                    copies: portable::with(had.unwrap_or_default().copies, program, |_| false),
                    ..Parameters::default()
                },
            },
        }
    }
}

/// What the service records in its registry key ([`Names::parameters_key`]): who may use it, and what it goes with, a
/// Store package or portable copies of Glint, or else nothing.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct Parameters {
    /// The users (SIDs) who may use it; administrators always may.
    pub users: Vec<String>,
    /// The Store package family whose removal removes the service (store.rs).
    pub package: Option<String>,
    /// The programs of the portable copies that the service goes with (portable.rs).
    pub copies: Vec<String>,
}

/// What installing and moving the service ask of Windows' service manager and of the service's registry key:
/// [`Windows`], or a test's own.
pub(crate) trait Manager {
    /// An open service.
    type Service;
    /// The service called `name`; `None` when there is none.
    ///
    /// # Errors
    ///
    /// When it can't be opened for any reason but that it isn't installed.
    fn open(&self, name: &str) -> io::Result<Option<Self::Service>>;
    /// Whether it runs, or is starting or stopping: anything but stopped.
    ///
    /// # Errors
    ///
    /// When its state can't be read.
    fn running(&self, service: &Self::Service) -> io::Result<bool>;
    /// Stops it and waits until it has; one that isn't running is left as it is.
    ///
    /// # Errors
    ///
    /// When it refuses to stop, or hasn't stopped within a minute.
    fn stop(&self, service: &Self::Service) -> io::Result<()>;
    /// Starts it and waits until it runs.
    ///
    /// # Errors
    ///
    /// When it can't be started, stops before it runs, or doesn't run within a minute.
    fn start(&self, service: &Self::Service) -> io::Result<()>;
    /// Registers the service under `names`, to run `exe` at startup as LocalSystem and go by `display`.
    ///
    /// # Errors
    ///
    /// When Windows refuses, as when another service goes by `display` already.
    fn create(&self, names: &Names, display: &str, exe: &Path) -> io::Result<Self::Service>;
    /// Makes `service` run `exe` at startup, when given, and go by `display`.
    ///
    /// # Errors
    ///
    /// When Windows refuses, as when another service goes by `display` already.
    fn change(&self, service: &Self::Service, exe: Option<&Path>, display: &str) -> io::Result<()>;
    /// Gives `service` its description, a delayed start, restarts after a crash, and only the privileges it uses.
    ///
    /// # Errors
    ///
    /// When Windows refuses any of these settings.
    fn configure(&self, service: &Self::Service) -> io::Result<()>;
    /// Removes `service` from Windows' list: it goes once it has stopped and nothing has it open.
    ///
    /// # Errors
    ///
    /// When Windows refuses.
    fn delete(&self, service: Self::Service) -> io::Result<()>;
    /// What the service under `names` records; nothing when it records nothing.
    ///
    /// # Errors
    ///
    /// When its key or values are there but can't be read.
    fn parameters(&self, names: &Names) -> io::Result<Parameters>;
    /// Records `parameters` for the service under `names`.
    ///
    /// # Errors
    ///
    /// When its key can't be opened for writing, or a value can't be written or deleted.
    fn set_parameters(&self, names: &Names, parameters: &Parameters) -> io::Result<()>;
}

/// Where each generation of the service is installed and keeps its data: Program Files and LocalSystem's local app
/// data ([`Places::windows`]), or a test's folders.
pub(crate) struct Places {
    /// The service under the current names.
    pub current: Place,
    /// The service under the former names.
    pub former: Place,
}

/// Where one generation of the service is installed and keeps its data.
pub(crate) struct Place {
    /// The folder its executable is installed in.
    pub dir: PathBuf,
    /// The folder that holds its snapshots and log.
    pub data: PathBuf,
}

impl Places {
    /// Where Windows has them.
    ///
    /// # Errors
    ///
    /// When Windows can't say where Program Files or LocalSystem's profile is.
    pub(crate) fn windows() -> io::Result<Places> {
        let place = |names: &Names| -> io::Result<Place> {
            Ok(Place {
                dir: install_dir(names)?,
                data: win::data_dir(names)?,
            })
        };
        Ok(Places {
            current: place(&Names::CURRENT)?,
            former: place(&Names::FORMER)?,
        })
    }
}

/// Where the service under `names` is installed.
///
/// # Errors
///
/// When Windows can't say where Program Files is.
pub(crate) fn install_dir(names: &Names) -> io::Result<PathBuf> {
    Ok(known_folder(&FOLDERID_ProgramFiles)?.join(names.folder))
}

/// The installed executable of the service under `names`.
///
/// # Errors
///
/// When Windows can't say where Program Files is.
pub(crate) fn installed_exe(names: &Names) -> io::Result<PathBuf> {
    Ok(install_dir(names)?.join(names.exe))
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

/// Retries `work` while what it touches is still in use (a just-stopped service's executable being released), for
/// about five seconds.
///
/// # Errors
///
/// What `work` fails with for any reason but a sharing violation, or still fails with after the retries.
pub(crate) fn retrying<T>(mut work: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    let mut tries = 0;
    loop {
        match work() {
            Err(e) if tries < 50 && e.raw_os_error() == Some(32) => {
                tries += 1;
                thread::sleep(Duration::from_millis(100));
            }
            done => return done,
        }
    }
}

/// `users`, then those of `more` that are SIDs and aren't in it yet.
fn with_users(mut users: Vec<String>, more: &[String]) -> Vec<String> {
    for sid in more {
        if win::is_sid(sid) && !users.contains(sid) {
            users.push(sid.clone());
        }
    }
    users
}

/// What an install records for the service, besides the users it had.
pub(crate) enum Record<'a> {
    /// Installing from the app: `allow` may use it too, and it goes with the copy that turns it on, or with none.
    Install {
        /// The users added to those who may use it.
        allow: &'a [String],
        /// The copy of Glint that turns it on.
        by: TurnedOnBy<'a>,
    },
    /// Moving a former service: who may use it and what it goes with stay as they were.
    Keep,
}

/// Installs (or updates) the service and starts it. `allow` users are added to those who may use it. `by` is the copy
/// of Glint that turns it on, which the service may go with. An installed Glint's service goes with none, whatever it
/// went with before, as that copy relies on it too.
///
/// # Errors
///
/// `NotElevated` when this isn't run as an administrator; `Copy` when stopping a service there is or putting the
/// executable in Program Files fails; `Register` when an explicitly allowed user isn't the one signed in, or reading,
/// registering or configuring the service or recording its users fails; and `Start` when it isn't running within a
/// minute.
pub(crate) fn install(allow: &[String], by: TurnedOnBy) -> Result<(), StepError> {
    let fail = |step| move |e: io::Error| StepError::new(step, e);
    if !win::is_elevated() {
        return Err(StepError::new(Step::NotElevated, io::Error::from_raw_os_error(5)));
    }
    if !allow.is_empty() {
        // The elevated helper takes arguments anyone can write: only the user who is signed in may be allowed.
        let signed_in = win::interactive_user_sid().map_err(fail(Step::Register))?;
        only_signed_in(allow, &signed_in).map_err(fail(Step::Register))?;
    }
    // Without --allow-sid (the NSIS installer's /INSTANTSEARCH), whoever approved the prompt may use it.
    let me = win::current_user_sid().ok();
    let allow = if allow.is_empty() { me.as_slice() } else { allow };
    let manager = Windows::open().map_err(fail(Step::Register))?;
    let places = Places::windows().map_err(fail(Step::Copy))?;
    let exe = std::env::current_exe().map_err(fail(Step::Copy))?;
    let note = |text: &str| eprintln!("{text}");
    put_in_place(&manager, &places, &exe, &Record::Install { allow, by }, &note)
}

/// What `put_in_place` changed, to undo when a later step fails.
#[derive(Default)]
struct Changes {
    /// It registered the service under the current names.
    created: bool,
    /// It copied the executable to where there was none.
    copied: bool,
}

/// Puts `exe` in place as the service under the current names, records `record`, and starts it. A service there is
/// stopped and updated. A service under the former names is stopped and moved over: who may use it and its snapshots
/// go to the new service, and it is removed once that runs. Until then it stays, so that when a step fails, what
/// changed is undone and it is started again if it ran. `note` says what failed after the new service runs.
///
/// # Errors
///
/// As [`install`], for all but its checks of who runs it.
pub(crate) fn put_in_place<M: Manager>(
    manager: &M,
    places: &Places,
    exe: &Path,
    record: &Record,
    note: &dyn Fn(&str),
) -> Result<(), StepError> {
    let fail = |step| move |e: io::Error| StepError::new(step, e);
    let mut former = Former::find(manager).map_err(fail(Step::Register))?;
    let mut changes = Changes::default();
    let result = put_in_place_with(manager, places, exe, record, former.as_mut(), &mut changes);
    match (result, former) {
        (Ok(()), Some(former)) => {
            for failure in former.remove(manager, places, exe) {
                note(&failure);
            }
            Ok(())
        }
        (Ok(()), None) => Ok(()),
        (Err(e), former) => {
            for failure in undo(manager, places, &changes, former) {
                note(&failure);
            }
            Err(e)
        }
    }
}

/// `put_in_place`'s steps up to the new service running, recording in `changes` what it changed.
///
/// # Errors
///
/// As [`put_in_place`].
fn put_in_place_with<M: Manager>(
    manager: &M,
    places: &Places,
    exe: &Path,
    record: &Record,
    mut former: Option<&mut Former<M::Service>>,
    changes: &mut Changes,
) -> Result<(), StepError> {
    let fail = |step| move |e: io::Error| StepError::new(step, e);
    let existing = manager.open(Names::CURRENT.service).map_err(fail(Step::Register))?;
    let had = match &existing {
        Some(_) => manager.parameters(&Names::CURRENT).map_err(fail(Step::Register))?,
        None => Parameters::default(),
    };
    if let Some(former) = former.as_deref() {
        former.stop(manager).map_err(fail(Step::Copy))?;
    }
    if let Some(service) = &existing {
        manager.stop(service).map_err(fail(Step::Copy))?;
    }

    let target = places.current.dir.join(Names::CURRENT.exe);
    fs::create_dir_all(&places.current.dir).map_err(fail(Step::Copy))?;
    if !same_file(exe, &target) {
        changes.copied = !target.exists();
        retrying(|| fs::copy(exe, &target)).map_err(fail(Step::Copy))?;
    }

    if let Some(former) = former.as_deref_mut() {
        // Windows keeps display names unique, and the new service takes the former one's.
        former.free_display_name(manager).map_err(fail(Step::Register))?;
        former.move_data(places);
    }
    let service = if let Some(service) = existing {
        manager
            .change(&service, Some(&target), crate::SERVICE_DISPLAY_NAME)
            .map_err(fail(Step::Register))?;
        service
    } else {
        let service = manager
            .create(&Names::CURRENT, crate::SERVICE_DISPLAY_NAME, &target)
            .map_err(fail(Step::Register))?;
        changes.created = true;
        service
    };
    manager.configure(&service).map_err(fail(Step::Register))?;

    let formerly = former.as_deref().map(Former::parameters);
    let users = with_users(had.users.clone(), formerly.map_or(&[][..], |p| &p.users));
    // What the service there goes with, or for a new one what the former one did.
    let had = if changes.created { formerly.cloned() } else { Some(had) };
    let parameters = match record {
        Record::Install { allow, by } => Parameters {
            users: with_users(users, allow),
            ..by.goes_with(had)
        },
        Record::Keep => Parameters {
            users,
            ..had.unwrap_or_default()
        },
    };
    manager
        .set_parameters(&Names::CURRENT, &parameters)
        .map_err(fail(Step::Register))?;

    manager.start(&service).map_err(fail(Step::Start))
}

/// Undoes what `put_in_place` changed before a step failed, and puts a former service back as it was. What
/// couldn't be undone, each as it happened.
fn undo<M: Manager>(
    manager: &M,
    places: &Places,
    changes: &Changes,
    former: Option<Former<M::Service>>,
) -> Vec<String> {
    let mut failures = Vec::new();
    if changes.created {
        match manager.open(Names::CURRENT.service) {
            Ok(Some(service)) => {
                // In case it came up after all: stopped, it lets go of the snapshots before they move back, and
                // doesn't run beside the former service.
                if let Err(e) = manager.stop(&service) {
                    failures.push(format!("couldn't stop {}: {e}", Names::CURRENT.service));
                }
                if let Err(e) = manager.delete(service) {
                    failures.push(format!("couldn't remove {}: {e}", Names::CURRENT.service));
                }
            }
            Ok(None) => {}
            Err(e) => failures.push(format!("couldn't remove {}: {e}", Names::CURRENT.service)),
        }
    }
    if changes.copied
        && let Err(e) = fs::remove_file(places.current.dir.join(Names::CURRENT.exe))
    {
        failures.push(format!("couldn't delete the copy of {}: {e}", Names::CURRENT.exe));
    }
    if changes.copied
        && let Err(e) = remove_if_empty(&places.current.dir)
    {
        failures.push(format!("couldn't delete {}: {e}", places.current.dir.display()));
    }
    if let Some(former) = former {
        failures.extend(former.restore(manager, places));
    }
    failures
}

/// Opens the installed service.
///
/// # Errors
///
/// When the service manager can't be opened, or the service isn't installed.
fn installed_service(name: &str) -> io::Result<Sc> {
    let manager = Windows::open()?;
    manager
        .open(name)?
        .ok_or_else(|| io::Error::from_raw_os_error(ERROR_SERVICE_DOES_NOT_EXIST.0.cast_signed()))
}

/// Waits for the service called `name`, whose process is `pid`, to stop: it saves its snapshots as it does, which
/// takes a while on big drives.
///
/// # Errors
///
/// When the service isn't installed, its state can't be read, or it hasn't stopped within five minutes.
pub(crate) fn wait_until_stopped(name: &str, pid: u32) -> io::Result<()> {
    let service = installed_service(name)?;
    // SAFETY: the call takes no pointers; a process that is gone makes it fail.
    let process = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, pid) }
        .ok()
        // SAFETY: `OpenProcess` just returned this handle, which nothing else owns or closes.
        .map(|process| unsafe { win::Handle::from_raw(process) });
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
    Ok(())
}

/// For `finish-update` (update.rs): once the service's old process (`pid`) has stopped, starts the
/// service again, from the executable now in place.
///
/// # Errors
///
/// When the service isn't installed, its state can't be read, it hasn't stopped within five minutes, or starting it
/// fails.
pub(crate) fn start_after(pid: u32) -> io::Result<()> {
    wait_until_stopped(Names::CURRENT.service, pid)?;
    start(&installed_service(Names::CURRENT.service)?)
}

/// For `finish-update`, once the executable from before is back in place: starts the service called `name`.
///
/// # Errors
///
/// When the service isn't installed, or starting it fails.
pub(crate) fn start_again(name: &str) -> io::Result<()> {
    let service = installed_service(name)?;
    let _ = wait_for(&service, SERVICE_STOPPED, Duration::from_secs(30));
    start(&service)
}

/// Stops and removes the service, its snapshots and the installed executable, under the current names and the
/// former ones.
///
/// # Errors
///
/// `NotElevated` when this isn't run as an administrator, and `Remove` when finding where it is installed, or opening,
/// stopping or deleting either service, fails.
pub(crate) fn uninstall() -> Result<(), StepError> {
    let fail = |e: io::Error| StepError::new(Step::Remove, e);
    if !win::is_elevated() {
        return Err(StepError::new(Step::NotElevated, io::Error::from_raw_os_error(5)));
    }
    let manager = Windows::open().map_err(fail)?;
    let places = Places::windows().map_err(fail)?;
    let exe = std::env::current_exe().map_err(fail)?;
    // The services are gone by then, so files left behind are reported, not a failed uninstall.
    for failure in remove_both(&manager, &places, &exe)? {
        eprintln!("{failure}");
    }
    Ok(())
}

/// `uninstall`'s work: removes the service under the current names and the former ones, each with its data folder and
/// installed executable. What couldn't be deleted once the services were gone, each as it happened.
///
/// # Errors
///
/// `Remove` when opening, stopping or deleting either service fails.
fn remove_both<M: Manager>(manager: &M, places: &Places, exe: &Path) -> Result<Vec<String>, StepError> {
    let fail = |e: io::Error| StepError::new(Step::Remove, e);
    let mut failures = Vec::new();
    for (names, place) in [(&Names::CURRENT, &places.current), (&Names::FORMER, &places.former)] {
        if let Some(service) = manager.open(names.service).map_err(fail)? {
            manager.stop(&service).map_err(fail)?;
            manager.delete(service).map_err(fail)?;
        }
        if let Err(e) = remove_data(&place.data) {
            failures.push(format!("couldn't delete the service's data folder: {e}"));
        }
        failures.extend(remove_installed(&place.dir, names, exe));
    }
    Ok(failures)
}

/// Deletes a service's data folder, whose snapshots hold every file name, and the folder above it if that is left
/// empty.
///
/// # Errors
///
/// When the data folder is there but can't be deleted, as when something holds a file in it open.
pub(crate) fn remove_data(data: &Path) -> io::Result<()> {
    match fs::remove_dir_all(data) {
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
pub(crate) fn remove_if_empty(dir: &Path) -> io::Result<()> {
    match fs::remove_dir(dir) {
        Err(e) if !matches!(e.kind(), io::ErrorKind::DirectoryNotEmpty | io::ErrorKind::NotFound) => Err(e),
        _ => Ok(()),
    }
}

/// What an update leaves beside the installed executable (update.rs), and a removal that waits for a restart.
const SIBLINGS: [&str; 5] = ["", ".new", ".old", ".failed", ".removed"];

/// Deletes the executable of the service under `names` installed in `dir`, what its updates left beside it, and the
/// folder once nothing else is in it. `own` is the executable this process runs, which can't be deleted: it is moved
/// aside and deleted at the next restart, as is the folder if nothing is in it by then (a service installed there again
/// before that puts its executable back under its own name). What couldn't be deleted, each as it happened.
pub(crate) fn remove_installed(dir: &Path, names: &Names, own: &Path) -> Vec<String> {
    remove_installed_with(dir, names, own, &|path| {
        move_file(path, None, MOVEFILE_DELAY_UNTIL_REBOOT)
    })
}

/// `remove_installed`, asking `at_restart` to delete at the next restart what can't be deleted now.
fn remove_installed_with(
    dir: &Path,
    names: &Names,
    own: &Path,
    at_restart: &dyn Fn(&Path) -> io::Result<()>,
) -> Vec<String> {
    let mut failures = Vec::new();
    let mut running = None;
    for suffix in SIBLINGS {
        let file = dir.join(format!("{}{suffix}", names.exe));
        if !file.exists() {
            continue;
        }
        if same_file(&file, own) {
            // Set aside until the rest, a .removed from before included, is gone: moved there now, it would come up
            // again in this loop as a leftover to delete.
            running = Some(file);
        } else if let Err(e) = retrying(|| fs::remove_file(&file)) {
            failures.push(format!("couldn't delete {}: {e}", file.display()));
        }
    }
    let Some(running) = running else {
        if let Err(e) = remove_if_empty(dir) {
            failures.push(format!("couldn't delete {}: {e}", dir.display()));
        }
        return failures;
    };
    let aside = dir.join(format!("{}.removed", names.exe));
    if let Err(e) = move_file(&running, Some(&aside), MOVEFILE_REPLACE_EXISTING).and_then(|()| at_restart(&aside)) {
        failures.push(format!("couldn't delete {}: {e}", running.display()));
    }
    if let Err(e) = at_restart(dir) {
        failures.push(format!(
            "couldn't have {} deleted at the next restart: {e}",
            dir.display()
        ));
    }
    failures
}

/// Moves `from` to `to`, or deletes it when `to` is `None` and `flags` holds `MOVEFILE_DELAY_UNTIL_REBOOT` (which only
/// an administrator may ask, for a file or an empty folder).
///
/// # Errors
///
/// When Windows refuses the move.
fn move_file(from: &Path, to: Option<&Path>, flags: MOVE_FILE_FLAGS) -> io::Result<()> {
    let from = wide(from);
    let to = to.map(wide);
    // SAFETY: both paths end in a NUL and outlive the call; a null new name, with `MOVEFILE_DELAY_UNTIL_REBOOT`, is how
    // a delete at the next restart is asked for.
    unsafe {
        MoveFileExW(
            PCWSTR(from.as_ptr()),
            to.as_ref().map_or(PCWSTR::null(), |to| PCWSTR(to.as_ptr())),
            flags,
        )
    }
    .map_err(os_error)
}

/// Removes the service from inside it, once the Microsoft Store package or the portable copies it goes with are gone
/// (store.rs, portable.rs): Windows deletes the service as it stops, its snapshots go now, and its executable, which
/// is running, is moved aside and deleted at the next restart (as is its folder, if nothing is in it
/// by then: turning instant search on again before that puts a new one there).
///
/// # Errors
///
/// When the service manager can't be opened, or the service can't be marked for deletion.
pub(crate) fn remove_self() -> io::Result<()> {
    let manager = Windows::open()?;
    if let Some(service) = manager.open(Names::CURRENT.service)? {
        manager.delete(service)?;
    }
    // Nowhere to report a failure: the service is stopping, and its log is in that folder.
    let places = Places::windows()?;
    let _ = remove_data(&places.current.data);
    let _ = remove_installed(&places.current.dir, &Names::CURRENT, &std::env::current_exe()?);
    Ok(())
}

/// An open handle from the service manager, closed when dropped.
pub(crate) struct Sc(SC_HANDLE);

impl Drop for Sc {
    fn drop(&mut self) {
        // SAFETY: the handle came from the service manager for this value alone, and is closed once.
        unsafe {
            let _ = CloseServiceHandle(self.0);
        }
    }
}

/// Windows' service manager, opened with every right (an administrator's or SYSTEM's), and the service's registry key.
pub(crate) struct Windows(Sc);

impl Windows {
    /// Opens the service manager.
    ///
    /// # Errors
    ///
    /// When Windows refuses access to the service manager, as when this isn't run as an administrator.
    pub(crate) fn open() -> io::Result<Windows> {
        // SAFETY: both names are null (this computer, its active database): the call takes no pointer of ours.
        let manager =
            unsafe { OpenSCManagerW(PCWSTR::null(), PCWSTR::null(), SC_MANAGER_ALL_ACCESS) }.map_err(os_error)?;
        Ok(Windows(Sc(manager)))
    }

    /// `ChangeServiceConfigW` with the type, start and error control given, and `command` when not null.
    ///
    /// # Errors
    ///
    /// When Windows refuses the change.
    fn change_config(
        service: &Sc,
        kind: (ENUM_SERVICE_TYPE, SERVICE_START_TYPE, SERVICE_ERROR),
        command: PCWSTR,
        display: &str,
    ) -> io::Result<()> {
        let display = wide(display);
        // SAFETY: `service` is open; `command` is null or ends in a NUL and outlives the call, as does `display`; the
        // fields left as they are are null.
        unsafe {
            ChangeServiceConfigW(
                service.0,
                kind.0,
                kind.1,
                kind.2,
                command,
                PCWSTR::null(),
                None,
                PCWSTR::null(),
                PCWSTR::null(),
                PCWSTR::null(),
                PCWSTR(display.as_ptr()),
            )
        }
        .map_err(os_error)
    }
}

impl Manager for Windows {
    type Service = Sc;

    fn open(&self, name: &str) -> io::Result<Option<Sc>> {
        let name = wide(name);
        // SAFETY: the manager is open; `name` ends in a NUL and outlives the call.
        match unsafe { OpenServiceW((self.0).0, PCWSTR(name.as_ptr()), SERVICE_ALL_ACCESS) } {
            Ok(service) => Ok(Some(Sc(service))),
            Err(e) if e.code() == ERROR_SERVICE_DOES_NOT_EXIST.to_hresult() => Ok(None),
            Err(e) => Err(os_error(e)),
        }
    }

    fn running(&self, service: &Sc) -> io::Result<bool> {
        Ok(state(service)? != SERVICE_STOPPED)
    }

    fn stop(&self, service: &Sc) -> io::Result<()> {
        stop(service)
    }

    fn start(&self, service: &Sc) -> io::Result<()> {
        start(service)
    }

    fn create(&self, names: &Names, display: &str, exe: &Path) -> io::Result<Sc> {
        // Quoted, so a path with spaces can't be read as another program.
        let command = service_command(exe);
        let (name, display) = (wide(names.service), wide(display));
        // SAFETY: the manager is open; `name`, `display` and `command` end in a NUL and outlive the call.
        let service = unsafe {
            CreateServiceW(
                (self.0).0,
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
        .map_err(os_error)?;
        Ok(Sc(service))
    }

    fn change(&self, service: &Sc, exe: Option<&Path>, display: &str) -> io::Result<()> {
        if let Some(exe) = exe {
            let command = service_command(exe);
            let kind = (SERVICE_WIN32_OWN_PROCESS, SERVICE_AUTO_START, SERVICE_ERROR_NORMAL);
            Windows::change_config(service, kind, PCWSTR(command.as_ptr()), display)
        } else {
            let unchanged = (
                ENUM_SERVICE_TYPE(SERVICE_NO_CHANGE),
                SERVICE_START_TYPE(SERVICE_NO_CHANGE),
                SERVICE_ERROR(SERVICE_NO_CHANGE),
            );
            Windows::change_config(service, unchanged, PCWSTR::null(), display)
        }
    }

    fn configure(&self, service: &Sc) -> io::Result<()> {
        configure(service)
    }

    fn delete(&self, service: Sc) -> io::Result<()> {
        // SAFETY: `service` is open.
        unsafe { DeleteService(service.0) }.map_err(os_error)
    }

    fn parameters(&self, names: &Names) -> io::Result<Parameters> {
        let key = match Key::open(&names.parameters_key()) {
            Ok(key) => key,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Parameters::default()),
            Err(e) => return Err(e),
        };
        let package = match key.string(store::VALUE) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            other => Some(other?).filter(|family| !family.is_empty()),
        };
        Ok(Parameters {
            users: key.listed(ALLOWED_USERS)?,
            package,
            copies: key.listed(portable::COPIES)?,
        })
    }

    fn set_parameters(&self, names: &Names, parameters: &Parameters) -> io::Result<()> {
        let key = Key::create(&names.parameters_key(), true)?;
        key.set_strings(ALLOWED_USERS, &parameters.users)?;
        match &parameters.package {
            Some(family) => key.set_string(store::VALUE, family)?,
            None => drop(key.delete(store::VALUE)?),
        }
        key.delete(portable::UNSEEN)?;
        if parameters.copies.is_empty() {
            key.delete(portable::COPIES).map(drop)
        } else {
            key.set_strings(portable::COPIES, &parameters.copies)
        }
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

#[cfg(test)]
pub(crate) mod tests;
