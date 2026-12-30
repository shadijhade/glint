//! The bundled command-line tools (`rg`, `fd`) and the processes that they and the sizing worker (sizes.rs) run as. It
//! finds the tools, starts them all in a job that ends them with Glint, and stops them.

use crate::said;
use glint_model::english;
use glint_model::paths::into_text;
use glint_win::job_objects::Job;
use std::collections::HashMap;
use std::path::PathBuf;
use std::process::{Child, Command};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// What a [`Slot`] holds, under one lock so that a close and a start can't pass each other.
#[derive(Debug, Default)]
struct Held {
    child: Option<Child>,
    /// Set by [`Slot::close`]: a run that starts after it is stopped at once.
    closed: bool,
}

/// Holds one running sidecar (the text search, or a tab's file search or folder sizing):
/// starting a new run stops the previous one.
#[derive(Clone, Debug, Default)]
pub struct Slot {
    held: Arc<Mutex<Held>>,
    /// How many runs [began](Slot::begin) in it.
    begun: Arc<AtomicU64>,
}

impl Slot {
    fn lock(&self) -> MutexGuard<'_, Held> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Begins a run that may have to wait, or to look elsewhere, before it starts a process, if it starts one at all. It is
    /// over once a newer one begins. What an older one started runs on until this one [takes its place](Turn::takes_over).
    #[must_use]
    pub(crate) fn begin(&self) -> Turn {
        Turn {
            slot: self.clone(),
            number: self.begun.fetch_add(1, Ordering::SeqCst) + 1,
        }
    }

    /// Stops whatever is running and tracks `child` instead; returns its pid. A slot its lane closed
    /// stops `child` at once: the run it was made for is no longer wanted.
    #[must_use]
    pub fn replace(&self, child: Child) -> u32 {
        let pid = child.id();
        let mut held = self.lock();
        if held.closed {
            drop(held);
            stop(child);
            return pid;
        }
        let old = held.child.replace(child);
        drop(held);
        if let Some(old) = old {
            stop(old);
        }
        pid
    }

    /// Stops the current process, if any.
    pub fn kill(&self) {
        let child = self.lock().child.take();
        if let Some(child) = child {
            stop(child);
        }
    }

    /// Tracks `child` instead of what runs, if `current()` (checked with the slot held) says its run is
    /// still the one wanted; otherwise stops `child`. Its pid, or None when it was stopped.
    pub fn replace_if(&self, child: Child, current: impl FnOnce() -> bool) -> Option<u32> {
        let pid = child.id();
        let mut held = self.lock();
        if held.closed || !current() {
            drop(held);
            stop(child);
            return None;
        }
        let old = held.child.replace(child);
        drop(held);
        if let Some(old) = old {
            stop(old);
        }
        Some(pid)
    }

    /// Stops the current process, if any, if `current()` (checked with the slot held) says that no newer run came
    /// since the stop was asked for.
    pub(crate) fn kill_while(&self, current: impl FnOnce() -> bool) {
        let child = self.lock().child.take_if(|_| current());
        if let Some(child) = child {
            stop(child);
        }
    }

    /// Reaps `pid` after it ended on its own, with its exit status. None if it was stopped or
    /// replaced instead. Waits without the slot held, so a stop of it doesn't wait for the exit.
    #[must_use]
    pub fn finish(&self, pid: u32) -> Option<std::process::ExitStatus> {
        let mut child = self.lock().child.take_if(|child| child.id() == pid)?;
        child.wait().ok()
    }

    /// Marks the slot closed and stops what runs in it. A process that its run starts after this is stopped at once.
    pub(crate) fn close(&self) {
        let child = {
            let mut held = self.lock();
            held.closed = true;
            held.child.take()
        };
        if let Some(child) = child {
            stop(child);
        }
    }
}

/// A run in a [`Slot`], which is over once a newer one begins there or the slot's lane closes it.
#[derive(Clone, Debug)]
pub struct Turn {
    slot: Slot,
    number: u64,
}

impl Turn {
    fn is_newest(&self) -> bool {
        self.slot.begun.load(Ordering::SeqCst) == self.number
    }

    /// Whether nobody waits for it any more.
    pub(crate) fn is_over(&self) -> bool {
        !self.is_newest() || self.slot.lock().closed
    }

    /// Stops what an older run started, unless this one is over, which it says.
    pub(crate) fn takes_over(&self) -> bool {
        self.slot.kill_while(|| self.is_newest());
        !self.is_over()
    }

    /// Tracks `child` instead of what an older run started. Its pid, or None when this run is over, which stops `child`.
    pub(crate) fn tracks(&self, child: Child) -> Option<u32> {
        self.slot.replace_if(child, || self.is_newest())
    }

    /// Reaps `pid` after it ended on its own ([`Slot::finish`]).
    #[must_use]
    pub(crate) fn finish(&self, pid: u32) -> Option<std::process::ExitStatus> {
        self.slot.finish(pid)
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

    /// Stops what runs in the lane and forgets it (a later run makes it again). A run that starts
    /// after this, holding the old slot, is stopped at once.
    pub fn close(&self, lane: &str) {
        if let Some(slot) = self.take(lane) {
            slot.close();
        }
    }

    /// Forgets the lane, for whoever [closes](Slot::close) its slot on a thread that can wait for that. What is begun in the
    /// lane after this has a slot of its own.
    #[must_use]
    pub(crate) fn take(&self, lane: &str) -> Option<Slot> {
        self.lock().remove(lane)
    }

    /// Stops every lane's work and forgets the lanes.
    pub fn close_all(&self) {
        let slots: Vec<Slot> = self.lock().drain().map(|(_, slot)| slot).collect();
        for slot in slots {
            slot.close();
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

/// Starts `command`, a bundled tool or the sizing worker (sizes.rs), in a Windows job that ends it when Glint ends,
/// however Glint ends. One still running after Glint was closed or killed (a search going on) held its exe, and an
/// update's setup couldn't write it ("Error opening file for writing"); a sizing worker kept the disk busy until it had
/// read the whole folder. Only what works for Glint alone goes in it: a winget install mustn't be cut off because Glint
/// closed.
///
/// # Errors
///
/// When the program can't be started.
pub fn spawn_tool(command: &mut Command) -> std::io::Result<Child> {
    let child = command.spawn()?;
    if let Some(job) = helpers() {
        // A process Windows won't move (one already gone) just stays out.
        let _ = job.assign(&child);
    }
    Ok(child)
}

/// The job [`spawn_tool`] puts what it starts in: held until Glint ends, when Windows ends what's in it.
pub(crate) fn helpers() -> Option<&'static Job> {
    // Process-wide because one job holds them all, and it ends them when the process ends.
    static HELPERS: std::sync::LazyLock<Option<Job>> = std::sync::LazyLock::new(|| Job::ending().ok());
    HELPERS.as_ref()
}

/// A bundled tool that isn't anywhere [`locate`] looks.
#[derive(Debug, thiserror::Error)]
#[error("{}", missing(&[*.0, ".exe"].concat()))]
pub struct Missing(&'static str);

/// That `exe`, a program Glint brings, isn't next to the app.
pub(crate) fn missing(exe: &str) -> String {
    said(
        english!("{exe} is missing next to the app; reinstall the app"),
        &[("exe", exe)],
    )
}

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
    // The tests of this crate and of those above it run from the build's own folders, where nothing is bundled: they
    // use the official rg and fd the installer packs, so a PC (or GitHub's runner) with neither on its PATH runs them
    // too.
    #[cfg(any(test, feature = "test-support"))]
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
    let packaged = env("ProgramFiles").map(|d| crate::fsx::lowercase(d.join("WindowsApps").as_os_str()));
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|p| {
            std::env::split_paths(&p)
                .filter(|d| d.is_absolute())
                .filter(|d| {
                    packaged.as_ref().is_none_or(|apps| {
                        !crate::fsx::lowercase(d.as_os_str())
                            .as_encoded_bytes()
                            .starts_with(apps.as_encoded_bytes())
                    })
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
        // A package's folder is found by its id, which is text.
        .filter(|p| into_text(p.file_name()).to_ascii_lowercase().contains(package))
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

/// The command-line arguments without the program path. Invalid Unicode, which Windows allows in paths, becomes
/// U+FFFD. `std::env::args` panics on it.
pub fn args() -> impl Iterator<Item = String> {
    std::env::args_os().skip(1).map(into_text)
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
    /// Whether a process with `pid` runs, as `tasklist` shows it.
    fn running(pid: u32) -> bool {
        Command::new("tasklist")
            .args(["/FI", &format!("PID eq {pid}"), "/NH"])
            .output()
            .is_ok_and(|out| String::from_utf8_lossy(&out.stdout).contains(&pid.to_string()))
    }

    fn wait_until_gone(pid: u32) -> bool {
        for _ in 0..40 {
            if !running(pid) {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        false
    }

    #[test]
    fn a_run_that_starts_after_its_lane_closed_is_stopped_at_once() {
        use std::process::Stdio;
        let lanes = Lanes::default();
        let slot = lanes.slot("tab");
        lanes.close("tab");
        let child = Command::new("ping")
            .args(["-n", "30", "127.0.0.1"])
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let pid = child.id();
        let _ = slot.replace(child);
        let gone = wait_until_gone(pid);
        let _ = Command::new("taskkill").args(["/PID", &pid.to_string(), "/F"]).output();
        assert!(gone, "a worker started after its lane closed kept running");
    }

    /// A program that runs until it is stopped, or for half a minute.
    fn waits() -> Child {
        Command::new("ping")
            .args(["-n", "30", "127.0.0.1"])
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap()
    }

    #[test]
    fn what_begins_in_a_lane_that_was_taken_is_not_stopped_with_it() {
        let lanes = Lanes::default();
        let stopped = lanes.slot("tab").begin();
        let first = stopped.tracks(waits()).expect("it is the newest");
        let taken = lanes.take("tab").expect("something runs in it");
        let begun = lanes.slot("tab").begin();
        let second = begun.tracks(waits()).expect("it is the newest");
        // Stop is carried out only now, on another thread.
        taken.close();
        assert!(stopped.is_over() && wait_until_gone(first));
        assert!(!begun.is_over() && running(second));
        assert!(lanes.take("other").is_none());
        lanes.close("tab");
        assert!(wait_until_gone(second));
    }

    #[test]
    fn an_older_run_stops_nothing_of_a_newer_one() {
        let lanes = Lanes::default();
        let older = lanes.slot("tab").begin();
        assert!(older.takes_over() && !older.is_over());
        let first = older.tracks(waits()).expect("it is the newest");
        // The newer one lets it run until it has something better.
        let newer = lanes.slot("tab").begin();
        assert!(older.is_over() && !older.takes_over());
        assert!(running(first));
        let second = newer.tracks(waits()).expect("it is the newest");
        assert!(wait_until_gone(first), "the older run's process kept running");
        // What the older one still has to say changes nothing.
        assert!(!older.takes_over());
        assert_eq!(older.tracks(waits()), None);
        assert!(running(second));
        // Another tab's run isn't told from here.
        let other = lanes.slot("other").begin();
        lanes.close("tab");
        assert!(newer.is_over() && !newer.takes_over() && !other.is_over());
        assert!(wait_until_gone(second), "the closed lane's process kept running");
    }

    #[test]
    fn rg_and_fd_end_with_glint() {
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
        let inside = job.holds(&child);
        let _ = child.kill();
        let _ = child.wait();
        assert!(inside.unwrap(), "rg isn't in the job that ends it with Glint");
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

    /// A missing tool is said in the interface's language, by its program's name.
    #[test]
    fn a_missing_tool_is_said_in_the_interfaces_language() {
        use glint_model::i18n::{Language, speaking};
        let said = speaking(Language::Pseudo, || Missing("rg").to_string());
        assert!(said.starts_with('[') && said.ends_with(']'), "{said}");
        assert!(said.contains("rg.exe"), "{said}");
    }
}
