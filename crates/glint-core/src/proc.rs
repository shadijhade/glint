use glint_model::num::size_u32;
use std::collections::HashMap;
use std::path::PathBuf;
use std::process::{Child, Command};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// Holds one running sidecar (the text search, or a tab's file search or folder sizing):
/// starting a new run stops the previous one.
#[derive(Clone, Debug, Default)]
pub struct Slot(Arc<Mutex<Option<Child>>>);

impl Slot {
    fn lock(&self) -> MutexGuard<'_, Option<Child>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Stops whatever is running and tracks `child` instead; returns its pid.
    #[must_use]
    pub fn replace(&self, child: Child) -> u32 {
        let pid = child.id();
        let old = self.lock().replace(child);
        if let Some(old) = old {
            stop(old);
        }
        pid
    }

    /// Stops the current process, if any.
    pub fn kill(&self) {
        let child = self.lock().take();
        if let Some(child) = child {
            stop(child);
        }
    }

    /// Tracks `child` instead of what runs, if `current()` (checked with the slot held) says its run is
    /// still the one wanted; otherwise stops `child`. Its pid, or None when it was stopped.
    pub fn replace_if(&self, child: Child, current: impl FnOnce() -> bool) -> Option<u32> {
        let pid = child.id();
        let mut slot = self.lock();
        if !current() {
            drop(slot);
            stop(child);
            return None;
        }
        if let Some(old) = slot.replace(child) {
            stop(old);
        }
        Some(pid)
    }

    /// Stops `pid` unless a newer run already replaced it.
    pub fn kill_if(&self, pid: u32) {
        let mut current = self.lock();
        if let Some(child) = current.take_if(|child| child.id() == pid) {
            stop(child);
        }
    }

    /// Reaps `pid` after it ended on its own, with its exit status. None if it was stopped or
    /// replaced instead.
    #[must_use]
    pub fn finish(&self, pid: u32) -> Option<std::process::ExitStatus> {
        let mut current = self.lock();
        let mut child = current.take_if(|child| child.id() == pid)?;
        child.wait().ok()
    }
}

/// A [`Slot`] per lane, for work each tab runs on its own (folder sizes): a new run stops only the
/// previous one in the same lane.
#[derive(Clone, Debug, Default)]
pub struct Lanes(Arc<Mutex<HashMap<String, Slot>>>);

impl Lanes {
    fn lock(&self) -> MutexGuard<'_, HashMap<String, Slot>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The lane's slot, made on first use.
    #[must_use]
    pub fn slot(&self, lane: &str) -> Slot {
        self.lock().entry(lane.to_string()).or_default().clone()
    }

    /// Stops what runs in the lane and forgets it (a later run makes it again).
    pub fn close(&self, lane: &str) {
        let slot = self.lock().remove(lane);
        if let Some(slot) = slot {
            slot.kill();
        }
    }

    /// Stops every lane's work and forgets the lanes.
    pub fn close_all(&self) {
        let slots: Vec<Slot> = self.lock().drain().map(|(_, slot)| slot).collect();
        for slot in slots {
            slot.kill();
        }
    }
}

/// Processes stopped and still being reaped, which an update waits for ([`wait_stopped`]).
static ENDING: Mutex<Vec<std::thread::JoinHandle<()>>> = Mutex::new(Vec::new());

/// Ends `child` without waiting for it: one in the middle of a read from a share that stopped answering
/// ends only once Windows gives up on that read, which can take a minute, and nothing should wait for
/// that (Stop is called on the UI thread). A thread of its own reaps it.
fn stop(mut child: Child) {
    let _ = child.kill();
    let reaping = std::thread::Builder::new().name("reap".into()).spawn(move || {
        let _ = child.wait();
    });
    if let Ok(reaping) = reaping {
        let mut ending = ENDING.lock().unwrap_or_else(PoisonError::into_inner);
        ending.retain(|r| !r.is_finished());
        ending.push(reaping);
    }
}

/// Waits until every process stopped so far has ended (an update replaces rg, fd and Glint.exe, which
/// the sizing workers run: their files must be free).
pub fn wait_stopped() {
    let ending = std::mem::take(&mut *ENDING.lock().unwrap_or_else(PoisonError::into_inner));
    for reaping in ending {
        let _ = reaping.join();
    }
}

/// Starts a bundled tool's `command` in a Windows job that ends it when Glint ends, however Glint ends: an rg
/// or fd still running after Glint was closed or killed (a search going on) held its exe, and an update's setup couldn't write it ("Error opening file for writing"). Only rg and fd go in it:
/// a winget install mustn't be cut off because Glint closed.
///
/// # Errors
///
/// When the tool can't be started.
pub fn spawn_tool(command: &mut Command) -> std::io::Result<Child> {
    let child = command.spawn()?;
    if let Some(job) = helpers() {
        // A process Windows won't move (one already gone) just stays out.
        let _ = job.assign(&child);
    }
    Ok(child)
}

/// The job [`spawn_tool`] puts rg and fd in: held until Glint ends, when Windows ends what's in it.
fn helpers() -> Option<&'static Job> {
    static HELPERS: std::sync::LazyLock<Option<Job>> = std::sync::LazyLock::new(|| Job::ending().ok());
    HELPERS.as_ref()
}

/// A bundled tool that isn't anywhere [`locate`] looks.
#[derive(Debug, thiserror::Error)]
#[error("{0}.exe is missing next to the app; reinstall the app")]
pub struct Missing(&'static str);

/// A bundled CLI tool (`rg`, `fd`), run without a console window. Start it with [`spawn_tool`].
///
/// # Errors
///
/// When the tool can't be found ([`Missing`]).
pub fn tool(name: &'static str) -> Result<Command, Missing> {
    let (exe, _) = locate(name).ok_or(Missing(name))?;
    let mut command = Command::new(exe);
    no_window(&mut command);
    Ok(command)
}

/// Where the copy of a program that runs came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    /// Next to the app: the setup program puts rg and fd there, crates/glint/build.rs next to every dev build.
    Bundled,
    /// Glint's own tools folder, where it unpacks the optional tools it downloads (tools.rs).
    Downloaded,
    /// Installed on the PC: winget's, Scoop's, Cargo's, Chocolatey's or one on PATH.
    Installed,
}

/// Where a program runs from (`rg`, or an optional tool such as `difft`). The copy that came with the
/// app wins; only when it's missing (a security tool quarantined it, a portable copy) does one Glint
/// downloaded or one installed on the PC run.
///
/// Where each program was found is kept: finding one looks in thirty folders or so, and availability checks
/// ask often. A copy found is looked at (one check) before it's given again; a program that wasn't found is
/// looked for again after `NOT_FOUND_FOR` (one installed outside Glint turns up), and at once after Glint
/// installs or removes a tool ([`forget_locations`]).
#[must_use]
pub fn locate(name: &str) -> Option<(PathBuf, Origin)> {
    let key = name.to_ascii_lowercase();
    let kept = located().get(&key).cloned();
    if let Some((found, at)) = kept {
        match &found {
            Some((path, _)) if path.is_file() => return found,
            None if at.elapsed() < NOT_FOUND_FOR => return None,
            _ => {}
        }
    }
    let tool = crate::tools::by_exe(name);
    let found = find(
        name,
        tool.map_or(name, |t| t.package),
        tool.and_then(|t| crate::tools::folder_of(t.id)).as_deref(),
    );
    located().insert(key, (found.clone(), std::time::Instant::now()));
    found
}

/// How long a program not found stays not found before it's looked for again.
const NOT_FOUND_FOR: std::time::Duration = std::time::Duration::from_secs(30);

type Located = HashMap<String, (Option<(PathBuf, Origin)>, std::time::Instant)>;

fn located() -> MutexGuard<'static, Located> {
    // Shared by every caller, so that running a program again doesn't look for it again.
    static LOCATED: std::sync::LazyLock<Mutex<Located>> = std::sync::LazyLock::new(Mutex::default);
    LOCATED.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Forgets where programs were found: a tool was just installed or removed.
pub fn forget_locations() {
    located().clear();
}

fn find(name: &str, package: &str, downloaded: Option<&std::path::Path>) -> Option<(PathBuf, Origin)> {
    let file = format!("{name}.exe");
    let bundled = std::env::current_exe().ok()?.with_file_name(&file);
    if bundled.is_file() {
        return Some((bundled, Origin::Bundled));
    }
    // This crate's tests run from target/<profile>/deps, where nothing is bundled: they use the official rg and
    // fd the installer packs, so a PC (or GitHub's runner) with neither on its PATH runs them too.
    #[cfg(test)]
    {
        let packed = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../glint/binaries")
            .join(format!("{name}-x86_64-pc-windows-msvc.exe"));
        if packed.is_file() {
            return Some((packed, Origin::Bundled));
        }
    }
    if let Some(own) = downloaded.map(|d| d.join(&file)).filter(|p| p.is_file()) {
        return Some((own, Origin::Downloaded));
    }
    let env = |var: &str| std::env::var_os(var).map(PathBuf::from);
    // Relative PATH entries would resolve against wherever the app was started from. A Store package's folder
    // (Program Files\WindowsApps\<package>) is skipped: Windows puts the Store Glint's there for any Glint.exe the
    // shell starts (its App Paths entry), and other processes may not run what is inside it (Access is denied).
    let packaged = env("ProgramFiles").map(|d| d.join("WindowsApps").to_string_lossy().to_lowercase());
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|p| {
            std::env::split_paths(&p)
                .filter(|d| d.is_absolute())
                .filter(|d| {
                    packaged
                        .as_ref()
                        .is_none_or(|apps| !d.to_string_lossy().to_lowercase().starts_with(apps.as_str()))
                })
                .collect()
        })
        .unwrap_or_default();
    let winget = env("LOCALAPPDATA").map(|d| d.join(r"Microsoft\WinGet"));
    dirs.extend(winget.iter().map(|w| w.join("Links")));
    dirs.extend(
        env("USERPROFILE")
            .into_iter()
            .flat_map(|home| [home.join(r"scoop\shims"), home.join(r".cargo\bin")]),
    );
    dirs.extend(env("ProgramData").map(|d| d.join(r"chocolatey\bin")));
    // 7-Zip's own installer doesn't put it on PATH.
    dirs.extend(env("ProgramFiles").map(|d| d.join("7-Zip")));
    if let Some(found) = dirs.iter().map(|d| d.join(&file)).find(|p| p.is_file()) {
        return Some((found, Origin::Installed));
    }
    in_winget_packages(&winget?.join("Packages"), package, &file).map(|p| (p, Origin::Installed))
}

/// A winget install this session hasn't seen on PATH yet: `Packages\<id>\[<release>\[bin\]]rg.exe`
/// (FFmpeg's builds keep theirs in bin).
fn in_winget_packages(packages: &std::path::Path, package: &str, file: &str) -> Option<PathBuf> {
    std::fs::read_dir(packages)
        .ok()?
        .flatten()
        .filter(|p| p.file_name().to_string_lossy().to_ascii_lowercase().contains(package))
        .flat_map(|p| {
            std::iter::once(p.path()).chain(
                std::fs::read_dir(p.path())
                    .into_iter()
                    .flatten()
                    .flatten()
                    .flat_map(|sub| [sub.path(), sub.path().join("bin")]),
            )
        })
        .map(|dir| dir.join(file))
        .find(|p| p.is_file())
}

/// A Windows job holding processes Glint started: closing it (dropping this) ends them, as Glint's own
/// end does, however it ends.
pub(crate) struct Job(windows::Win32::Foundation::HANDLE);

// SAFETY: a job's handle is good on any thread; all this value does to it on its own is close it, once, when it
// drops.
unsafe impl Send for Job {}
// SAFETY: `assign` is all a shared `Job` does, and Windows lets any thread assign a process to a job.
unsafe impl Sync for Job {}

impl Job {
    /// One that also holds its process to `memory` and to no child processes of its own: jq's, the RAR
    /// worker's and Documents search's workers' (doctext.rs).
    ///
    /// # Errors
    ///
    /// When Windows can't make the job or limit it.
    pub(crate) fn new(memory: usize) -> windows::core::Result<Self> {
        use windows::Win32::System::JobObjects::{
            CreateJobObjectW, JOB_OBJECT_LIMIT_ACTIVE_PROCESS, JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION,
            JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOB_OBJECT_LIMIT_PROCESS_MEMORY, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
            JobObjectExtendedLimitInformation, SetInformationJobObject,
        };
        // SAFETY: the job handle is new and owned by `job` (closed when it drops, also on the error path); `info` is a
        // local, passed with its own size.
        unsafe {
            let job = Job(CreateJobObjectW(None, windows::core::PCWSTR::null())?);
            let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_PROCESS_MEMORY
                | JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
                | JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION
                | JOB_OBJECT_LIMIT_ACTIVE_PROCESS;
            info.BasicLimitInformation.ActiveProcessLimit = 1;
            info.ProcessMemoryLimit = memory;
            SetInformationJobObject(
                job.0,
                JobObjectExtendedLimitInformation,
                (&raw const info).cast(),
                size_u32::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>(),
            )?;
            Ok(job)
        }
    }

    /// One that only ends what it holds: programs that mustn't outlive Glint.
    ///
    /// # Errors
    ///
    /// When Windows can't make the job or set it up.
    pub(crate) fn ending() -> windows::core::Result<Self> {
        use windows::Win32::System::JobObjects::{
            CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
            JobObjectExtendedLimitInformation, SetInformationJobObject,
        };
        // SAFETY: the job handle is new and owned by `job` (closed when it drops, also on the error path); `info` is a
        // local, passed with its own size.
        unsafe {
            let job = Job(CreateJobObjectW(None, windows::core::PCWSTR::null())?);
            let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            SetInformationJobObject(
                job.0,
                JobObjectExtendedLimitInformation,
                (&raw const info).cast(),
                size_u32::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>(),
            )?;
            Ok(job)
        }
    }

    /// Puts `child` in the job.
    ///
    /// # Errors
    ///
    /// When Windows can't assign the process to the job.
    pub(crate) fn assign(&self, child: &Child) -> windows::core::Result<()> {
        use std::os::windows::io::AsRawHandle;
        // SAFETY: the job's handle is open as long as `self`, and the child's as long as the borrowed `Child`.
        unsafe {
            windows::Win32::System::JobObjects::AssignProcessToJobObject(
                self.0,
                windows::Win32::Foundation::HANDLE(child.as_raw_handle()),
            )
        }
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        // SAFETY: the handle came from `CreateJobObjectW`, belongs to this value alone and is closed once, here.
        unsafe {
            let _ = windows::Win32::Foundation::CloseHandle(self.0);
        }
    }
}

/// The command-line arguments without the program path. Invalid Unicode, which Windows allows in paths, becomes
/// U+FFFD. `std::env::args` panics on it.
pub fn args() -> impl Iterator<Item = String> {
    std::env::args_os()
        .skip(1)
        .map(|arg| arg.to_string_lossy().into_owned())
}

pub(crate) fn no_window(command: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    command.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// rg started for a search is in the job that ends it with Glint: one left running held rg.exe, and an
    /// update's setup couldn't replace it.
    #[test]
    fn rg_and_fd_end_with_glint() {
        use std::os::windows::io::AsRawHandle;
        use std::process::Stdio;
        // rg waits for what it reads on its standard input until that closes, so it runs while this looks.
        let mut command = tool("rg").unwrap();
        command
            .arg("never-there")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let mut child = spawn_tool(&mut command).unwrap();
        let job = helpers().expect("the helpers' job");
        let mut inside = windows::core::BOOL::default();
        // SAFETY: both handles are open (the child isn't waited for yet, the job is borrowed), and `inside` is a local
        // the call writes.
        let looked = unsafe {
            windows::Win32::System::JobObjects::IsProcessInJob(
                windows::Win32::Foundation::HANDLE(child.as_raw_handle()),
                Some(job.0),
                &raw mut inside,
            )
        };
        let _ = child.kill();
        let _ = child.wait();
        looked.unwrap();
        assert!(inside.as_bool(), "rg isn't in the job that ends it with Glint");
    }

    #[test]
    fn names_a_missing_tool() {
        let missing = tool("glint-no-such-tool").unwrap_err();
        assert_eq!(
            missing.to_string(),
            "glint-no-such-tool.exe is missing next to the app; reinstall the app"
        );
    }

    #[test]
    fn where_a_program_is_kept_and_checked_and_forgotten_after_an_install() {
        let missing = "glint-no-such-program-anywhere";
        assert_eq!(locate(missing), None);
        assert!(
            located().get(missing).is_some_and(|(found, _)| found.is_none()),
            "kept as not found"
        );
        assert_eq!(locate(missing), None);
        forget_locations();
        assert!(located().get(missing).is_none());
        // A copy kept but gone since is looked for again.
        let gone = std::env::temp_dir().join("glint-gone-program.exe");
        located().insert(
            "glint-gone-program".into(),
            (Some((gone, Origin::Installed)), std::time::Instant::now()),
        );
        assert_eq!(locate("glint-gone-program"), None);
    }

    #[test]
    fn finds_what_winget_installed_without_path() {
        let packages = std::env::temp_dir().join(format!("glint-winget-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&packages);
        let release = packages
            .join("BurntSushi.ripgrep.MSVC_Microsoft.Winget.Source_8wekyb3d8bbwe")
            .join("ripgrep-15.2.0-x86_64-pc-windows-msvc");
        std::fs::create_dir_all(&release).unwrap();
        std::fs::create_dir_all(packages.join("sharkdp.fd_Microsoft.Winget.Source_8wekyb3d8bbwe")).unwrap();
        assert_eq!(in_winget_packages(&packages, "ripgrep", "rg.exe"), None);
        std::fs::write(release.join("rg.exe"), "").unwrap();
        assert_eq!(
            in_winget_packages(&packages, "ripgrep", "rg.exe"),
            Some(release.join("rg.exe"))
        );
        assert_eq!(in_winget_packages(&packages, "fd", "fd.exe"), None);
        // FFmpeg's builds: Packages\Gyan.FFmpeg…\ffmpeg-9.0.2-full_build\bin\ffmpeg.exe.
        let bin = packages
            .join("Gyan.FFmpeg_Microsoft.Winget.Source_8wekyb3d8bbwe")
            .join("ffmpeg-9.0.2-full_build")
            .join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(bin.join("ffmpeg.exe"), "").unwrap();
        assert_eq!(
            in_winget_packages(&packages, "gyan.ffmpeg", "ffmpeg.exe"),
            Some(bin.join("ffmpeg.exe"))
        );
        std::fs::remove_dir_all(&packages).unwrap();
    }
}
