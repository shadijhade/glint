//! Optional tools: programs Glint drives for a feature or two but doesn't ship, so the download stays
//! small for everyone who never uses those features. Each installs when asked, on any PC: with winget
//! where the PC has it and winget has the tool, else (or when winget can't) from the tool's own release
//! on GitHub, pinned by its SHA-256 and checked before anything is unpacked. Their arguments are built in
//! Rust from typed options, like rg's and fd's. (pdu's engine is built in: sizes.rs.)

use crate::archive;
use crate::checksums::hex;
use crate::host::State;
use crate::host::async_runtime::{JoinError, spawn_blocking};
use crate::host::ipc::Channel;
use crate::proc::{self, Lanes, Origin};
use glint_model::num::{nearest_f64, saturating_u64};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

/// Why something in this module failed. The window shows the text, and so does the installer ([`cli`]).
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("No tool is called {0}")]
    Unknown(String),
    #[error("{0} isn't installed. Settings → Tools installs it.")]
    NotInstalled(&'static str),
    #[error("{0} was installed, but Glint can't find it yet (restarting Glint may help)")]
    NotFound(&'static str),
    #[error("cancelled")]
    Cancelled,
    /// Why each way to install a tool failed, in the order they were tried.
    #[error("{}", joined(.0))]
    AllFailed(Vec<Error>),
    /// What winget said last, or why it didn't run.
    #[error("winget: {0}")]
    Winget(String),
    #[error("Glint's data folder isn't available")]
    NoDataFolder,
    /// The server couldn't be reached.
    #[error("Couldn't download {name}: {error}")]
    Unreachable { name: &'static str, error: reqwest::Error },
    /// The server answered with an error.
    #[error("Couldn't download {name}: {error}")]
    Refused { name: &'static str, error: reqwest::Error },
    #[error("The download of {name} broke off: {error}")]
    BrokeOff { name: &'static str, error: reqwest::Error },
    /// The server said how big it is.
    #[error("{0}'s download is bigger than expected, so it wasn't downloaded")]
    TooBig(&'static str),
    #[error("{0}'s download is bigger than expected, so it was stopped")]
    GrewTooBig(&'static str),
    #[error("The download didn't match {0}'s published checksum, so it was thrown away")]
    WrongChecksum(&'static str),
    #[error("The download holds no 7z archive Glint can open")]
    NoArchive,
    #[error("{0} isn't in the download")]
    NotInDownload(String),
    #[error("{0} is too big")]
    FileTooBig(String),
    #[error("The copy there now is in use, so it can't be replaced yet ({0})")]
    InUse(io::Error),
    #[error("Glint didn't download {0}, so it leaves it alone")]
    NotDownloaded(&'static str),
    #[error("Couldn't remove {name} (is it running?): {error}")]
    NotRemoved { name: &'static str, error: io::Error },
    /// The HTTP client couldn't be made.
    #[error(transparent)]
    Client(reqwest::Error),
    #[error(transparent)]
    Zip(#[from] zip::result::ZipError),
    #[error(transparent)]
    Tar(#[from] archive::MemberError),
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error(transparent)]
    Task(#[from] JoinError),
}

/// Whether `name` ends in `.ext`, in any letter case.
fn has_extension(name: &str, ext: &str) -> bool {
    Path::new(name).extension().is_some_and(|e| e.eq_ignore_ascii_case(ext))
}

fn joined(errors: &[Error]) -> String {
    let texts: Vec<String> = errors.iter().map(Error::to_string).collect();
    texts.join("; then ")
}

/// A program Glint can use, and where it comes from: winget, where the PC has it and winget has the tool
/// (so it's on PATH, where terminals find it too), else the tool's own release, so every tool installs on
/// every PC, with or without winget.
pub struct Tool {
    pub id: &'static str,
    pub name: &'static str,
    /// Its file name, without `.exe`.
    pub exe: &'static str,
    /// Part of its winget package folder's name (`Packages\<id>_<source>`, lowercase), to find a copy
    /// winget installed before this session's PATH knew about it.
    pub package: &'static str,
    /// It comes with Glint, next to the app: installing it puts back a copy a security tool removed, from its
    /// release first (the very build Glint ships).
    pub bundled: bool,
    /// Its winget package; "" when winget hasn't got it (or not at the version Glint is tested with).
    pub winget: &'static str,
    /// Its own release, installed where winget isn't on the PC or can't install it.
    pub release: Release,
    /// What it does in Glint, as Settings says it.
    pub used_for: &'static str,
}

/// A release on GitHub: the version it holds, its address and SHA-256, the program's path in the zip or
/// tarball ("" when the download is the program itself), and any other file it needs beside it.
pub struct Release {
    pub version: &'static str,
    pub url: &'static str,
    pub sha256: &'static str,
    pub member: &'static str,
    pub with: &'static [&'static str],
}

const fn release(version: &'static str, url: &'static str, sha256: &'static str, member: &'static str) -> Release {
    Release {
        version,
        url,
        sha256,
        member,
        with: &[],
    }
}

pub static TOOLS: &[Tool] = &[
    Tool {
        id: "ripgrep",
        name: "ripgrep",
        exe: "rg",
        package: "ripgrep",
        bundled: true,
        winget: "BurntSushi.ripgrep.MSVC",
        release: release(
            "15.2.0",
            "https://github.com/BurntSushi/ripgrep/releases/download/15.2.0/ripgrep-15.2.0-x86_64-pc-windows-msvc.zip",
            "71b2fef860abe467217a538ff31de02f5258807c0129f771846f87bd029aafc5",
            "ripgrep-15.2.0-x86_64-pc-windows-msvc/rg.exe",
        ),
        used_for: "Searching inside files",
    },
    Tool {
        id: "fd",
        name: "fd",
        exe: "fd",
        package: "sharkdp.fd",
        bundled: true,
        winget: "sharkdp.fd",
        release: release(
            "10.5.2",
            "https://github.com/sharkdp/fd/releases/download/v10.5.2/fd-v10.5.2-x86_64-pc-windows-msvc.zip",
            "7edac75ef96b7e9a01ebb251a21ee86ea365a09adcfb865f1ec3346a906153b6",
            "fd-v10.5.2-x86_64-pc-windows-msvc/fd.exe",
        ),
        used_for: "Finding files by name where instant search doesn't",
    },
    Tool {
        id: "difftastic",
        name: "Difftastic",
        exe: "difft",
        package: "wilfred.difftastic",
        bundled: false,
        winget: "Wilfred.difftastic",
        release: release(
            "0.72.0",
            "https://github.com/Wilfred/difftastic/releases/download/0.72.0/difft-0.72.0-x86_64-pc-windows-msvc.zip",
            "7b6295a9a433ba79978b02ad4b4b27f955423b8eb379927409b9ff4e5156379e",
            "difft.exe",
        ),
        used_for: "Comparing code by its structure (Compare two files): what changed in it, not its layout",
    },
    // Any FFmpeg found is used; a new install is the smaller build, which reads every common video. The ffprobe
    // beside it says what a video holds.
    Tool {
        id: "ffmpeg",
        name: "FFmpeg",
        exe: "ffmpeg",
        package: "gyan.ffmpeg",
        bundled: false,
        winget: "Gyan.FFmpeg.Essentials",
        release: Release {
            version: "9.0.2",
            url: "https://github.com/GyanD/codexffmpeg/releases/download/9.0.2/ffmpeg-9.0.2-essentials_build.zip",
            sha256: "60f467265b1e312373dbcd92200c2618a74850f98d3d078e94296bb3fa2047ba",
            member: "ffmpeg-9.0.2-essentials_build/bin/ffmpeg.exe",
            with: &["ffmpeg-9.0.2-essentials_build/bin/ffprobe.exe"],
        },
        used_for: "A copy that plays of a video the preview can't play",
    },
    Tool {
        id: "jaq",
        name: "jaq",
        exe: "jaq",
        package: "01mf02.jaq",
        bundled: false,
        winget: "",
        release: release(
            "3.1.2",
            "https://github.com/01mf02/jaq/releases/download/v3.1.2/jaq-x86_64-pc-windows-msvc.exe",
            "8159fcd68008e0dbaeca5c48afcf89acbbf15ccec36d1de9b1bd8658d07143ed",
            "",
        ),
        used_for: "jq filters over JSON, YAML and TOML files, in their preview (jq, rewritten in Rust)",
    },
    // winget's installs it for every user (UAC); the release's installer is a 7z self-extractor whose
    // payload Glint unpacks itself: 7z.exe and the 7z.dll that reads every format.
    Tool {
        id: "7zip",
        name: "7-Zip",
        exe: "7z",
        package: "7zip.7zip",
        bundled: false,
        winget: "",
        release: Release {
            version: "26.06",
            url: "https://github.com/ip7z/7zip/releases/download/26.06/7z2606-x64.exe",
            sha256: "9b697f65ecc2d9b0152f5ee96d72dde522a7827690349d9307935dacf40f42ec",
            member: "7z.exe",
            with: &["7z.dll"],
        },
        used_for: "Disk images and installers opened like folders: ISO, VHD and VHDX, VMDK, DMG, WIM, ext4 and APFS images, installers, Debian and RPM packages",
    },
];

#[must_use]
pub fn get(id: &str) -> Option<&'static Tool> {
    TOOLS.iter().find(|t| t.id == id)
}

#[must_use]
pub fn by_exe(exe: &str) -> Option<&'static Tool> {
    TOOLS.iter().find(|t| t.exe.eq_ignore_ascii_case(exe))
}

/// Glint's own tools folder: `tools` in the app's local data folder, per user. Set at start.
static DIR: OnceLock<PathBuf> = OnceLock::new();

pub fn set_dir(dir: PathBuf) {
    let _ = DIR.set(dir);
}

/// Glint's data folder for a process of its own that isn't the app (an uninstaller's clean-up), as the app's is:
/// so its downloaded tools, models and indexes are found there too.
pub fn init_outside_app() {
    if DIR.get().is_none()
        && let Some(data) = std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join(identifier()))
    {
        set_dir(data.join("tools"));
    }
}

/// Where Glint keeps a tool it downloaded itself: `tools\<id>`.
pub fn folder_of(id: &str) -> Option<PathBuf> {
    DIR.get().map(|d| d.join(id))
}

/// A tool, ready to run without a console window; an error that says it isn't installed otherwise.
///
/// # Errors
///
/// When no tool has that id, or it isn't installed.
pub fn command(id: &str) -> Result<Command, Error> {
    let tool = get(id).ok_or_else(|| Error::Unknown(id.into()))?;
    let (exe, _) = proc::locate(tool.exe).ok_or(Error::NotInstalled(tool.name))?;
    let mut command = Command::new(exe);
    proc::no_window(&mut command);
    Ok(command)
}

#[derive(Clone, Debug)]
pub struct ToolStatus {
    pub id: &'static str,
    pub name: &'static str,
    pub used_for: &'static str,
    /// What Install tries first: always "release", the tool's own pinned download (winget only when that
    /// can't be had; see [`install`]). Kept for the window's hint.
    pub source: &'static str,
    /// Where the copy that runs came from: "bundled", "downloaded" or "installed"; None when it's missing.
    pub origin: Option<&'static str>,
    pub path: Option<String>,
    pub version: Option<String>,
    /// The version its release download gets.
    pub pinned: Option<&'static str>,
    /// The version an update would bring: set only for a copy Glint downloaded whose version is known and
    /// older than the pinned one. A version Glint can't read never offers an update (it used to, forever).
    pub update: Option<&'static str>,
    /// Glint downloaded this copy, so it can remove it.
    pub removable: bool,
}

/// The file in a downloaded tool's folder that says which release Glint put there, so its version is known
/// without running it (some don't say theirs to `--version`, and the first run of a new download can be slow
/// while Windows' antivirus looks at it).
const VERSION_FILE: &str = "glint-version.txt";

fn status(tool: &'static Tool) -> ToolStatus {
    let found = proc::locate(tool.exe);
    let pinned = tool.release.version;
    let origin = found.as_ref().map(|(_, origin)| match origin {
        Origin::Bundled => "bundled",
        Origin::Downloaded => "downloaded",
        Origin::Installed => "installed",
    });
    let downloaded = matches!(found, Some((_, Origin::Downloaded)));
    let version = found.as_ref().and_then(|(path, origin)| {
        let recorded = matches!(origin, Origin::Downloaded)
            .then(|| recorded_version(path))
            .flatten();
        recorded.or_else(|| version_of(path))
    });
    let update = (downloaded && version.as_deref().is_some_and(|v| older(v, pinned))).then_some(pinned);
    ToolStatus {
        id: tool.id,
        name: tool.name,
        used_for: tool.used_for,
        source: "release",
        origin,
        version,
        path: found.map(|(path, _)| path.display().to_string()),
        pinned: Some(pinned),
        update,
        removable: downloaded,
    }
}

/// The version [`VERSION_FILE`] beside a downloaded program says, if Glint wrote one.
fn recorded_version(program: &Path) -> Option<String> {
    let text = fs::read_to_string(program.with_file_name(VERSION_FILE)).ok()?;
    let version = text.trim();
    (!version.is_empty() && version.len() < 40).then(|| version.to_string())
}

/// Whether version `have` is older than `pinned`, comparing their numbers in order ("0.9.10" < "0.10.0", "b5000"
/// < "b5454"). Versions without numbers are only told apart by being different.
fn older(have: &str, pinned: &str) -> bool {
    let numbers = |v: &str| -> Vec<u64> {
        v.split(|c: char| !c.is_ascii_digit())
            .filter(|p| !p.is_empty())
            .filter_map(|p| p.parse().ok())
            .collect()
    };
    let (a, b) = (numbers(have), numbers(pinned));
    if a.is_empty() || b.is_empty() {
        return have != pinned;
    }
    a < b
}

/// Every tool, where it runs from and its version (each asked at once, so a slow one doesn't hold the rest).
///
/// # Errors
///
/// When the task that asks for the versions fails.
pub async fn tools_status() -> Result<Vec<ToolStatus>, JoinError> {
    spawn_blocking(|| {
        std::thread::scope(|scope| {
            TOOLS
                .iter()
                .map(|tool| scope.spawn(move || status(tool)))
                .collect::<Vec<_>>()
                .into_iter()
                .filter_map(|h| h.join().ok())
                .collect()
        })
    })
    .await
}

/// What a program is asked to say its version: `--version` for most. 7-Zip shows its banner when run with nothing
/// (`--version` is an "Unknown switch" with no banner).
fn version_args(exe: &str) -> &'static [&'static str] {
    if exe.eq_ignore_ascii_case("7z") {
        &[]
    } else {
        &["--version"]
    }
}

/// The version a program says it is (asked as [`version_args`] says for it); None when it doesn't answer within
/// a few seconds. An answer is kept for as long as the program file stays the same, so opening Settings again
/// runs nothing.
pub fn version_of(path: &Path) -> Option<String> {
    type Seen = HashMap<PathBuf, (u64, Option<std::time::SystemTime>, String)>;
    static SEEN: std::sync::LazyLock<Mutex<Seen>> = std::sync::LazyLock::new(Mutex::default);
    let meta = fs::metadata(path).ok()?;
    let stamp = (meta.len(), meta.modified().ok());
    if let Some((len, modified, version)) = SEEN.lock().unwrap_or_else(PoisonError::into_inner).get(path)
        && (*len, *modified) == stamp
    {
        return Some(version.clone());
    }
    let exe = path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    let version = ask_version(path, version_args(&exe))?;
    SEEN.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(path.to_path_buf(), (stamp.0, stamp.1, version.clone()));
    Some(version)
}

/// Runs `path` with `args` and reads the first version number it prints; None after 8 seconds without an answer
/// (the first run of a program just downloaded can wait on the antivirus).
fn ask_version(path: &Path, args: &[&str]) -> Option<String> {
    let mut command = Command::new(path);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    proc::no_window(&mut command);
    let mut child = command.spawn().ok()?;
    let deadline = Instant::now() + Duration::from_secs(8);
    while child.try_wait().ok()?.is_none() {
        if Instant::now() > deadline {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    let output = child.wait_with_output().ok()?;
    version_in(&String::from_utf8_lossy(if output.stdout.is_empty() {
        &output.stderr
    } else {
        &output.stdout
    }))
}

/// The first version number in a program's `--version` text: "ripgrep 15.2.0 (rev 1a2b)" → "15.2.0",
/// "ffmpeg version 9.0.2-essentials_build-www.gyan.dev" → "9.0.2".
fn version_in(text: &str) -> Option<String> {
    text.lines().find_map(|line| {
        line.split(|c: char| c.is_whitespace() || "(),:".contains(c))
            .find_map(|word| {
                let word = word.trim_start_matches(['v', 'V']);
                let number = word
                    .split(|c: char| !c.is_ascii_digit() && c != '.')
                    .next()
                    .unwrap_or_default()
                    .trim_end_matches('.');
                let parts: Vec<&str> = number.split('.').collect();
                (parts.len() >= 2 && parts.iter().all(|p| !p.is_empty())).then(|| number.to_string())
            })
    })
}

/// How an install is going, for its progress bar: what it's doing, and bytes when it's downloading.
#[derive(Clone, Debug)]
pub struct Progress {
    pub stage: String,
    pub done: u64,
    pub total: u64,
}

/// Installs running now: winget's process per tool, or a download's stop flag.
#[derive(Default)]
pub struct Installs {
    winget: Lanes,
    downloads: Mutex<HashMap<String, Arc<AtomicBool>>>,
}

impl Installs {
    /// A download starting: its stop flag, which `tool_cancel_install` sets for `id`.
    pub(crate) fn begin(&self, id: &str) -> Arc<AtomicBool> {
        let stop = Arc::new(AtomicBool::new(false));
        self.downloads
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(id.to_string(), stop.clone());
        stop
    }

    pub(crate) fn end(&self, id: &str) {
        self.downloads.lock().unwrap_or_else(PoisonError::into_inner).remove(id);
    }

    /// Stops `id`'s install: winget's process, or the download.
    fn cancel(&self, id: &str) {
        self.winget.close(id);
        if let Some(stop) = self.downloads.lock().unwrap_or_else(PoisonError::into_inner).get(id) {
            stop.store(true, Ordering::SeqCst);
        }
    }
}

/// Installs or updates a tool (or puts a bundled one back): from the tool's own release, else, when that can't be
/// had, with winget.
///
/// # Errors
///
/// Any error from `install`.
pub async fn tool_install(
    id: String,
    on_progress: Channel<Progress>,
    installs: State<'_, Installs>,
) -> Result<ToolStatus, Error> {
    install(&id, on_progress, &installs).await
}

/// Installs or updates the tool `id`, from its release or else with winget.
///
/// # Errors
///
/// When the id is unknown, every way of installing fails ([`Error::AllFailed`]), or the install is cancelled.
pub(crate) async fn install(
    id: &str,
    on_progress: Channel<Progress>,
    installs: &Installs,
) -> Result<ToolStatus, Error> {
    let tool = get(id).ok_or_else(|| Error::Unknown(id.into()))?;
    // The ways to get it, in order (None is its release). The release first: the version Glint is tested with,
    // checked against its SHA-256, for this account alone (no administrator prompt, no winget source to refresh),
    // and Glint knows what it put there. winget went first until 0.12 and made most of the trouble people wrote
    // about: slow, now and then a prompt, a newer version than Glint knows, and a copy on PATH that the one Glint
    // downloaded earlier stood in front of, so Update never ended. winget is tried only when the release can't be
    // had (a network that blocks GitHub), and never over a copy Glint downloaded, which would still stand in front.
    let downloaded = spawn_blocking(move || matches!(proc::locate(tool.exe), Some((_, Origin::Downloaded)))).await?;
    let mut ways: Vec<Option<PathBuf>> = vec![None];
    if !tool.bundled && !downloaded && !tool.winget.is_empty() {
        ways.extend(winget().map(Some));
    }
    let mut failed = Vec::new();
    for (i, way) in ways.into_iter().enumerate() {
        if i > 0 {
            let _ = on_progress.send(Progress {
                stage: "The download didn't work, so Glint tries winget".into(),
                done: 0,
                total: 0,
            });
        }
        let tried = match way {
            Some(winget) => with_winget(tool, winget, on_progress.clone(), installs).await,
            None => from_release(tool, &on_progress, installs).await,
        };
        match tried {
            Ok(found) => return Ok(found),
            Err(Error::Cancelled) => return Err(Error::Cancelled),
            Err(e) => failed.push(e),
        }
    }
    Err(Error::AllFailed(failed))
}

/// Installs a tool with winget; its status, once Glint finds it.
///
/// # Errors
///
/// When winget can't install it or Glint can't find the tool afterwards.
async fn with_winget(
    tool: &'static Tool,
    winget: PathBuf,
    progress: Channel<Progress>,
    installs: &Installs,
) -> Result<ToolStatus, Error> {
    let lane = installs.winget.clone();
    spawn_blocking(move || winget_install(&winget, tool.winget, &lane, tool.id, &progress))
        .await
        .map_err(|e| Error::Winget(e.to_string()))??;
    found(tool).await
}

/// Downloads a tool's release; its status, once Glint finds it.
///
/// # Errors
///
/// When the release can't be downloaded or the tool isn't found afterwards.
async fn from_release(
    tool: &'static Tool,
    progress: &Channel<Progress>,
    installs: &Installs,
) -> Result<ToolStatus, Error> {
    let stop = installs.begin(tool.id);
    let done = download(tool, &stop, progress).await;
    installs.end(tool.id);
    done?;
    found(tool).await
}

/// A tool's status once it's installed, or an error when Glint can't find it yet.
///
/// # Errors
///
/// When Glint can't find the tool ([`Error::NotFound`]).
async fn found(tool: &'static Tool) -> Result<ToolStatus, Error> {
    proc::forget_locations();
    let found = spawn_blocking(move || status(tool)).await?;
    if found.origin.is_none() {
        return Err(Error::NotFound(tool.name));
    }
    Ok(found)
}

/// winget, where this PC has it: App Installer's alias, on PATH or in the account's `WindowsApps` folder.
/// Windows Server, LTSC and some managed PCs have none.
fn winget() -> Option<PathBuf> {
    let path: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();
    let apps = std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join(r"Microsoft\WindowsApps"));
    // The alias is a link that can't be opened as a file, so it's looked at rather than followed.
    path.into_iter()
        .chain(apps)
        .map(|dir| dir.join("winget.exe"))
        .find(|exe| exe.is_absolute() && fs::symlink_metadata(exe).is_ok())
}

pub fn tool_cancel_install(id: &str, installs: &State<Installs>) {
    installs.cancel(id);
}

/// winget's "no installer for that scope": the package only installs for every user.
const NO_APPLICABLE_INSTALLER: i32 = 0x8A15_0010_u32.cast_signed();

/// Installs `package` with winget, reporting its progress.
///
/// # Errors
///
/// When winget can't be run or ends with an error.
fn winget_install(
    winget: &Path,
    package: &str,
    lanes: &Lanes,
    lane: &str,
    progress: &Channel<Progress>,
) -> Result<(), Error> {
    // For this account where the package allows it (portable ones always do); else as the package installs.
    match run_winget(
        winget,
        &["install", "--id", package, "--scope", "user"],
        lanes,
        lane,
        progress,
    ) {
        Err(Ended {
            code: Some(NO_APPLICABLE_INSTALLER),
            ..
        }) => run_winget(winget, &["install", "--id", package], lanes, lane, progress),
        other => other,
    }
    .map_err(|ended| ended.error)
}

/// How a winget run that didn't succeed ended: its exit code (None when it didn't run or was stopped),
/// and why. When it ran, that's its last line of text, past its progress bars.
struct Ended {
    code: Option<i32>,
    error: Error,
}

/// Runs winget, reporting what it says as progress.
///
/// # Errors
///
/// When winget can't be started, or ends with an error or without a status.
fn run_winget(
    winget: &Path,
    args: &[&str],
    lanes: &Lanes,
    lane: &str,
    progress: &Channel<Progress>,
) -> Result<(), Ended> {
    let mut winget = Command::new(winget);
    winget
        .args(args)
        .args([
            "--exact",
            "--source",
            "winget",
            "--silent",
            "--disable-interactivity",
            "--accept-package-agreements",
            "--accept-source-agreements",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    proc::no_window(&mut winget);
    let mut child = winget.spawn().map_err(|e| Ended {
        code: None,
        error: Error::Winget(format!("winget isn't available on this PC ({e})")),
    })?;
    let stdout = child.stdout.take();
    let slot = lanes.slot(lane);
    let pid = slot.replace(child);
    let mut said = String::new();
    if let Some(out) = stdout {
        // winget draws its progress bars with carriage returns: each \r or \n ends a line.
        let mut pending = Vec::new();
        for byte in std::io::BufReader::new(out).bytes().map_while(Result::ok) {
            if byte != b'\r' && byte != b'\n' {
                pending.push(byte);
                continue;
            }
            let text = String::from_utf8_lossy(&pending).trim().to_string();
            pending.clear();
            if let Some((done, total)) = bytes_of(&text) {
                let _ = progress.send(Progress {
                    stage: "Downloading".into(),
                    done,
                    total,
                });
            } else if text.chars().filter(|c| c.is_alphabetic()).count() > 2 {
                // winget's own lines name addresses and package ids ("Downloading https://github.com/…"): the
                // window says what is happening in words, and the line is kept for an error.
                let stage = if text.starts_with("Downloading") {
                    "Downloading with winget"
                } else {
                    "Installing with winget"
                };
                let _ = progress.send(Progress {
                    stage: stage.into(),
                    done: 0,
                    total: 0,
                });
                said = text;
            }
        }
    }
    match slot.finish(pid) {
        Some(status) if status.success() => Ok(()),
        Some(status) => Err(Ended {
            code: status.code(),
            error: Error::Winget(if said.is_empty() {
                format!("winget stopped with {status}")
            } else {
                said
            }),
        }),
        None => Err(Ended {
            code: None,
            error: Error::Cancelled,
        }),
    }
}

/// The bytes in a winget progress line such as "██████▒▒▒▒ 2.00 MB / 4.51 MB".
fn bytes_of(line: &str) -> Option<(u64, u64)> {
    let (left, right) = line.split_once(" / ")?;
    let amount = |text: &str| -> Option<u64> {
        let mut words = text.split_whitespace();
        let number: f64 = words.next()?.parse().ok()?;
        let unit = match words.next()? {
            "B" => 1.0,
            "KB" => 1024.0,
            "MB" => 1024.0 * 1024.0,
            "GB" => 1024.0 * 1024.0 * 1024.0,
            _ => return None,
        };
        Some(saturating_u64(number * unit))
    };
    let mut tail = left.split_whitespace().rev();
    let unit = tail.next()?;
    let number = tail.next()?;
    Some((amount(&format!("{number} {unit}"))?, amount(right)?))
}

/// The most a tool's download may be: anything bigger isn't what was pinned.
const MAX_DOWNLOAD: u64 = 512 << 20;

/// Downloads a tool's release into its own folder in Glint's tools folder: the program, under the tool's
/// name, and anything it needs beside it.
///
/// # Errors
///
/// When the release can't be downloaded or checked, Glint's data folder isn't known, or its files can't be unpacked.
async fn download(tool: &'static Tool, stop: &AtomicBool, progress: &Channel<Progress>) -> Result<(), Error> {
    let release = &tool.release;
    let temp = fetch(release.url, release.sha256, tool.id, tool.name, stop, progress).await?;
    let _ = progress.send(Progress {
        stage: "Unpacking".into(),
        done: 0,
        total: 0,
    });
    let into = DIR.get().ok_or(Error::NoDataFolder)?.join(tool.id);
    let folder = into.clone();
    let file = temp.clone();
    let unpacked = spawn_blocking(move || {
        let program = format!("{}.exe", tool.exe);
        let files: Vec<(&str, &str)> = std::iter::once((release.member, program.as_str()))
            .chain(release.with.iter().map(|m| (*m, m.rsplit('/').next().unwrap_or(m))))
            .collect();
        if release.member.is_empty() {
            place(&file, &into, tool.exe)
        } else if release.url.ends_with(".tar.gz") {
            unpack_tarball(&file, &files, &into)
        } else if has_extension(release.url, "exe") {
            unpack_sfx(&file, &files, &into)
        } else {
            unpack(&file, &files, &into)
        }
    })
    .await;
    let _ = fs::remove_file(&temp);
    unpacked??;
    // Which release is there, so its version is known without running it ([`VERSION_FILE`]).
    let _ = fs::write(folder.join(VERSION_FILE), release.version);
    Ok(())
}

/// Downloads `url` (what `name` is) into a file of its own in Glint's data folder, with progress, and
/// checks it against its pinned `sha256`: the file, or why not (one that doesn't match is thrown away).
/// A download that can't connect, or breaks off, is tried again over IPv4 alone.
///
/// # Errors
///
/// When the download can't connect, breaks off, is cancelled or is too big, or its checksum doesn't match `sha256`.
pub(crate) async fn fetch(
    url: &str,
    sha256: &str,
    id: &str,
    name: &'static str,
    stop: &AtomicBool,
    progress: &Channel<Progress>,
) -> Result<PathBuf, Error> {
    let dir = DIR.get().ok_or(Error::NoDataFolder)?.clone();
    fs::create_dir_all(&dir)?;
    let temp = dir.join(format!(".{id}-{}.download", std::process::id()));
    // As the PC finds the address first, then over IPv4 alone when that couldn't connect or broke off.
    let mut fetched = fetch_into(&temp, url, name, false, stop, progress).await;
    if matches!(fetched, Err(Error::Unreachable { .. } | Error::BrokeOff { .. })) {
        fetched = fetch_into(&temp, url, name, true, stop, progress).await;
    }
    let error = match fetched {
        Ok(digest) if hex(&digest).eq_ignore_ascii_case(sha256) => return Ok(temp),
        Ok(_) => Error::WrongChecksum(name),
        Err(e) => e,
    };
    let _ = fs::remove_file(&temp);
    Err(error)
}

/// Downloads `url` into `temp` with progress: its SHA-256.
///
/// # Errors
///
/// When the request can't be made or is refused, the download is too big, breaks off or is cancelled, or the file
/// can't be written.
async fn fetch_into(
    temp: &Path,
    url: &str,
    name: &'static str,
    ipv4: bool,
    stop: &AtomicBool,
    progress: &Channel<Progress>,
) -> Result<sha2::digest::Output<Sha256>, Error> {
    let request = client(ipv4).map_err(Error::Client)?.get(url);
    let response = request
        .send()
        .await
        .map_err(|error| Error::Unreachable { name, error })?;
    let mut response = response
        .error_for_status()
        .map_err(|error| Error::Refused { name, error })?;
    let total = response.content_length().unwrap_or(0);
    if total > MAX_DOWNLOAD {
        return Err(Error::TooBig(name));
    }
    let _ = progress.send(Progress {
        stage: "Downloading".into(),
        done: 0,
        total,
    });
    let mut file = File::create(temp)?;
    let mut hasher = Sha256::new();
    let (mut done, mut told) = (0u64, Instant::now());
    loop {
        let chunk = match response.chunk().await {
            Ok(Some(chunk)) => chunk,
            Ok(None) => break,
            Err(error) => return Err(Error::BrokeOff { name, error }),
        };
        if stop.load(Ordering::SeqCst) {
            return Err(Error::Cancelled);
        }
        done += chunk.len() as u64;
        if done > MAX_DOWNLOAD {
            return Err(Error::GrewTooBig(name));
        }
        hasher.update(&chunk);
        file.write_all(&chunk)?;
        if told.elapsed() > Duration::from_millis(100) {
            let _ = progress.send(Progress {
                stage: "Downloading".into(),
                done,
                total: total.max(done),
            });
            told = Instant::now();
        }
    }
    file.sync_all()?;
    Ok(hasher.finalize())
}

/// The TLS provider Glint's HTTP clients use (ring), installed for the process; installing it twice is harmless.
/// The app's updater calls it before its own client.
pub fn install_tls_provider() {
    let _ = rustls::crypto::ring::default_provider().install_default();
}

/// The HTTP client Glint downloads with: the TLS the updater uses, and the PC's proxy. With `ipv4`, it
/// connects over IPv4 alone, as a network whose IPv6 is broken (connections reset, or never answered)
/// still gets through that way.
///
/// # Errors
///
/// When the HTTP client can't be built.
pub(crate) fn client(ipv4: bool) -> reqwest::Result<reqwest::Client> {
    install_tls_provider();
    let builder = reqwest::Client::builder()
        .user_agent(concat!("Glint/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(15));
    let builder = if ipv4 {
        builder.dns_resolver(Arc::new(Ipv4Only))
    } else {
        builder
    };
    builder.build()
}

/// Finds a name's IPv4 addresses only.
struct Ipv4Only;

impl reqwest::dns::Resolve for Ipv4Only {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        let host = name.as_str().to_string();
        Box::pin(async move {
            let found = spawn_blocking(move || {
                use std::net::ToSocketAddrs;
                (host.as_str(), 0)
                    .to_socket_addrs()
                    .map(|addrs| addrs.filter(std::net::SocketAddr::is_ipv4).collect::<Vec<_>>())
            })
            .await;
            let addrs = found
                .map_err(|e| Box::new(e) as Box<dyn std::error::Error + Send + Sync>)?
                .map_err(|e| Box::new(e) as Box<dyn std::error::Error + Send + Sync>)?;
            Ok(Box::new(addrs.into_iter()) as reqwest::dns::Addrs)
        })
    }
}

/// Glint's data folder (the tools folder's parent), for what Glint downloads besides tools.
pub(crate) fn data_dir() -> Option<PathBuf> {
    DIR.get().and_then(|d| d.parent()).map(Path::to_path_buf)
}

/// Takes only the files named, `(member, name)`, out of a checked release zip, into a fresh folder that
/// then replaces the old one.
///
/// # Errors
///
/// When the zip can't be read, lacks one of `files`, or a file can't be written.
pub(crate) fn unpack(zip: &Path, files: &[(&str, &str)], into: &Path) -> Result<(), Error> {
    let mut archive = zip::ZipArchive::new(File::open(zip)?)?;
    fresh_folder(into, |fresh| {
        for (member, name) in files {
            // A folder (named with a "/" at its end): all of it, as it is below its name.
            if let Some(folder) = member.strip_suffix('/') {
                unpack_folder(&mut archive, folder, fresh)?;
                continue;
            }
            let wanted = member.replace('\\', "/");
            let index = (0..archive.len())
                .find(|&i| {
                    archive
                        .name_for_index(i)
                        .and_then(Result::ok)
                        .is_some_and(|n| n.eq_ignore_ascii_case(&wanted))
                })
                .ok_or_else(|| Error::NotInDownload(member.to_string()))?;
            let mut entry = archive.by_index(index)?;
            let mut out = File::create(fresh.join(name))?;
            io::copy(&mut (&mut entry).take(MAX_DOWNLOAD), &mut out)?;
        }
        Ok(())
    })
}

/// Everything below `folder` in a zip, into `fresh\<folder's name>`, kept inside it (names that would
/// leave it are refused).
///
/// # Errors
///
/// When the zip can't be read, lacks the folder, or a file can't be written.
fn unpack_folder<R: Read + std::io::Seek>(
    archive: &mut zip::ZipArchive<R>,
    folder: &str,
    fresh: &Path,
) -> Result<(), Error> {
    let prefix = format!("{}/", folder.replace('\\', "/").trim_end_matches('/'));
    let leaf = prefix
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or("files")
        .to_string();
    let depth = prefix.matches('/').count();
    let mut found = 0;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        let Ok(name) = entry.name().map(|n| n.replace('\\', "/")) else {
            continue;
        };
        let Some(rest) = name.strip_prefix(&prefix) else {
            continue;
        };
        if rest.is_empty() {
            continue;
        }
        let Some(inside) = entry.enclosed_name() else { continue };
        let relative: PathBuf = inside.components().skip(depth).collect();
        let target = fresh.join(&leaf).join(relative);
        if entry.is_dir() {
            fs::create_dir_all(&target)?;
            continue;
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut out = File::create(&target)?;
        io::copy(&mut (&mut entry).take(MAX_DOWNLOAD), &mut out)?;
        found += 1;
    }
    if found == 0 {
        return Err(Error::NotInDownload(folder.into()));
    }
    Ok(())
}

/// The files named, `(member, name)`, out of a checked 7z self-extractor (7-Zip's own installer): the 7z
/// archive after its program, read with Glint's own 7z reader. Nothing in it runs.
///
/// # Errors
///
/// When the installer can't be read, holds no 7z archive, lacks one of `files`, or a file is too big or can't be
/// written.
fn unpack_sfx(exe: &Path, files: &[(&str, &str)], into: &Path) -> Result<(), Error> {
    let bytes = fs::read(exe)?;
    // The signature's bytes also appear in the self-extractor's own code (it looks for them): the
    // archive is at the first place they start one that opens.
    let mut reader = bytes
        .windows(6)
        .enumerate()
        .filter(|(_, w)| *w == b"7z\xBC\xAF\x27\x1C")
        .find_map(|(start, _)| {
            sevenz_rust2::ArchiveReader::new(
                std::io::Cursor::new(bytes[start..].to_vec()),
                sevenz_rust2::Password::empty(),
            )
            .ok()
        })
        .ok_or(Error::NoArchive)?;
    fresh_folder(into, |fresh| {
        for (member, name) in files {
            let data = reader
                .read_file(member)
                .map_err(|_| Error::NotInDownload(member.to_string()))?;
            if data.len() as u64 > MAX_DOWNLOAD {
                return Err(Error::FileTooBig(member.to_string()));
            }
            fs::write(fresh.join(name), data)?;
        }
        Ok(())
    })
}

/// Takes only the files named, `(member, name)`, out of a checked release tarball (.tar.gz), into a fresh
/// folder that then replaces the old one.
///
/// # Errors
///
/// When the tarball can't be read, lacks one of `files`, or a file can't be written.
fn unpack_tarball(tarball: &Path, files: &[(&str, &str)], into: &Path) -> Result<(), Error> {
    fresh_folder(into, |fresh| {
        for (member, name) in files {
            let bytes = archive::tar_gz_member(tarball, member, MAX_DOWNLOAD)?;
            fs::write(fresh.join(name), bytes)?;
        }
        Ok(())
    })
}

/// Fills a fresh folder beside `into`, which then replaces it; one that couldn't be filled is removed.
///
/// # Errors
///
/// When the fresh folder can't be made, `fill` fails, or it can't replace `into`.
fn fresh_folder(into: &Path, fill: impl FnOnce(&Path) -> Result<(), Error>) -> Result<(), Error> {
    let fresh = into.with_extension("new");
    let _ = fs::remove_dir_all(&fresh);
    fs::create_dir_all(&fresh)?;
    if let Err(e) = fill(&fresh) {
        let _ = fs::remove_dir_all(&fresh);
        return Err(e);
    }
    replace(into, &fresh)
}

/// Puts a checked download that's the program itself in place, in a fresh folder that then replaces the old one.
///
/// # Errors
///
/// When the program can't be copied or the fresh folder can't replace `into`.
fn place(download: &Path, into: &Path, exe: &str) -> Result<(), Error> {
    fresh_folder(into, |fresh| {
        fs::copy(download, fresh.join(format!("{exe}.exe")))?;
        Ok(())
    })
}

/// Puts the filled `fresh` folder where `into` is. The old copy goes aside first and is deleted after, so an update
/// never leaves half a tool: deleting it in place stopped at the first file in use (a copy FFmpeg was still
/// making), with the files before it already gone. When the folder itself can't be moved, because a program in it
/// is running, its files are moved aside one by one (Windows lets a running program's file be renamed, not
/// deleted) and the fresh ones take their place. What can't be deleted yet is swept at the next start ([`sweep`]).
///
/// # Errors
///
/// When the old folder can't be moved aside or deleted, or `fresh` can't be moved.
fn replace(into: &Path, fresh: &Path) -> Result<(), Error> {
    if fs::symlink_metadata(into).is_err() {
        return Ok(fs::rename(fresh, into)?);
    }
    let aside = aside_of(into);
    let _ = fs::remove_dir_all(&aside);
    if fs::rename(into, &aside).is_ok() {
        if let Err(e) = fs::rename(fresh, into) {
            let _ = fs::rename(&aside, into);
            return Err(e.into());
        }
        let _ = fs::remove_dir_all(&aside);
        return Ok(());
    }
    fs::create_dir_all(&aside)?;
    let mut moved: Vec<std::ffi::OsString> = Vec::new();
    let mut step = || -> io::Result<()> {
        for entry in fs::read_dir(into)? {
            let name = entry?.file_name();
            fs::rename(into.join(&name), aside.join(&name))?;
            moved.push(name);
        }
        for entry in fs::read_dir(fresh)? {
            let name = entry?.file_name();
            fs::rename(fresh.join(&name), into.join(&name))?;
        }
        Ok(())
    };
    if let Err(e) = step() {
        // Back as it was: what came in goes, what went aside comes back.
        for name in &moved {
            let _ = fs::remove_dir_all(into.join(name)).or_else(|_| fs::remove_file(into.join(name)));
            let _ = fs::rename(aside.join(name), into.join(name));
        }
        let _ = fs::remove_dir_all(fresh);
        return Err(Error::InUse(e));
    }
    let _ = fs::remove_dir(fresh);
    let _ = fs::remove_dir_all(&aside);
    Ok(())
}

/// Where [`replace`] puts a tool's old copy while the new one goes in: `tools\<id>.old`.
fn aside_of(into: &Path) -> PathBuf {
    into.with_extension("old")
}

/// Deletes what installs left in the tools folder: old copies [`replace`] couldn't delete while they ran
/// (`<id>.old`), fresh folders an install stopped filling (`<id>.new`), and downloads cut off (`.<id>-<pid>.download`).
/// Once per start, on a background thread (with [`crate::retired::sweep`]). A fresh folder or a download is only
/// taken once it's an hour old: another Glint (the setup's `tools install`) may be filling it now.
pub fn sweep() {
    if let Some(dir) = DIR.get() {
        sweep_in(dir, Duration::from_secs(3600));
    }
}

fn sweep_in(dir: &Path, settled: Duration) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let path = entry.path();
        let old_enough = || {
            entry
                .metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.elapsed().ok())
                .is_some_and(|age| age >= settled)
        };
        if has_extension(&name, "old") || (has_extension(&name, "new") && old_enough()) {
            let _ = fs::remove_dir_all(&path);
        } else if name.starts_with('.') && name.ends_with(".download") && old_enough() {
            let _ = fs::remove_file(&path);
        }
    }
}

/// Removes a copy Glint downloaded. One installed with winget may be the person's own, used outside
/// Glint too, so it's theirs to uninstall.
///
/// # Errors
///
/// When no tool has the id, it wasn't downloaded by Glint, or its folder can't be removed.
pub async fn tool_remove(id: String) -> Result<ToolStatus, Error> {
    let tool = get(&id).ok_or(Error::Unknown(id))?;
    spawn_blocking(move || {
        if !matches!(proc::locate(tool.exe), Some((_, Origin::Downloaded))) {
            return Err(Error::NotDownloaded(tool.name));
        }
        let folder = folder_of(tool.id).ok_or(Error::NoDataFolder)?;
        fs::remove_dir_all(&folder).map_err(|error| Error::NotRemoved { name: tool.name, error })?;
        proc::forget_locations();
        Ok(status(tool))
    })
    .await?
}

/// `Glint.exe tools install <id>…`: installs tools as Settings → Tools does, for the installer's Extra
/// tools page (installer/tools.nsh) and scripted setups. One that's on this PC already is left as it is. What it's doing goes to stdout a line at a time (the installer's
/// details) and, with `--installer <window>`, onto the installer's status line as it goes. `--data
/// <folder>` is Glint's local data folder, whose tools folder the downloads go in (the installer names
/// its own; else the one Glint uses). The exit code is 0 once every one is installed, else 1.
pub fn cli() -> Option<i32> {
    let mut args = crate::proc::args();
    if args.next().as_deref() != Some("tools") {
        return None;
    }
    let command = args.next();
    let (mut ids, mut data, mut window) = (Vec::new(), None, 0);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--data" => data = args.next().map(PathBuf::from),
            "--installer" => window = args.next().and_then(|w| w.parse().ok()).unwrap_or(0),
            _ => ids.push(arg),
        }
    }
    if command.as_deref() != Some("install") || ids.is_empty() {
        say("Usage: Glint.exe tools install <tool>... [--data <folder>] [--installer <window>]");
        return Some(2);
    }
    let Some(data) = data.or_else(|| Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join(identifier()))) else {
        say("Glint's data folder isn't known: give it with --data");
        return Some(1);
    };
    set_dir(data.join("tools"));
    let installs = Arc::new(Installs::default());
    let status = StatusLine::find(window);
    let failed = ids
        .iter()
        .filter(
            |id| match crate::host::async_runtime::block_on(install_here(id, &installs, status.clone())) {
                Ok(done) => {
                    say(&done);
                    false
                }
                Err(e) => {
                    say(&format!("Couldn't install {id}: {}", reason(&e)));
                    true
                }
            },
        )
        .count();
    Some(i32::from(failed > 0))
}

/// What `tools install` says after "Couldn't install <id>:".
fn reason(error: &Error) -> String {
    match error {
        Error::Unknown(id) => format!("no tool is called {id}"),
        // Nothing else cancels an install here ([`install_here`]).
        Error::Cancelled => "it stopped making progress, so it was stopped".into(),
        error => error.to_string(),
    }
}

/// Glint's local data folder (LOCALAPPDATA\<identifier>), known before the app is (startup.rs).
pub(crate) fn local_data_dir() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join(identifier()))
}

/// The app's identifier, as its local data folder is named.
fn identifier() -> String {
    // A build with a config overlay (`tauri build --config`, a test copy's own identifier) has it here.
    option_env!("TAURI_CONFIG")
        .and_then(|c| serde_json::from_str::<serde_json::Value>(c).ok())
        .and_then(|c| c["identifier"].as_str().map(str::to_string))
        .unwrap_or_else(|| crate::host::identifier().to_string())
}

/// Installs one for `tools install`, and what to say once it's done. One that stops making progress for
/// a few minutes (a download that stalled, winget waiting on something) is stopped.
///
/// # Errors
///
/// When the id is unknown, or the install fails or stops making progress.
async fn install_here(id: &str, installs: &Arc<Installs>, status: Option<StatusLine>) -> Result<String, Error> {
    const STALLED: Duration = Duration::from_secs(300);
    let heard = Arc::new(Mutex::new(Instant::now()));
    let done = Arc::new(AtomicBool::new(false));
    {
        let (heard, done, installs, id) = (heard.clone(), done.clone(), installs.clone(), id.to_string());
        std::thread::spawn(move || {
            while !done.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_secs(2));
                if heard.lock().unwrap_or_else(PoisonError::into_inner).elapsed() > STALLED {
                    installs.cancel(&id);
                    break;
                }
            }
        });
    }
    let progress = said_as_it_goes(status, heard);
    let result = {
        let tool = get(id).ok_or_else(|| Error::Unknown(id.into()))?;
        match spawn_blocking(move || proc::locate(tool.exe)).await? {
            Some((path, _)) => Ok(format!("{} is on this PC already ({})", tool.name, path.display())),
            None => install(id, progress, installs).await.map(|found| match found.version {
                Some(version) => format!("{} {version} is installed", tool.name),
                None => format!("{} is installed", tool.name),
            }),
        }
    };
    done.store(true, Ordering::SeqCst);
    result
}

/// A progress channel for `tools install`: each new stage is said once (a download's size too), and
/// the installer's status line shows each update, bytes and all. `heard` is when the last one came.
fn said_as_it_goes(status: Option<StatusLine>, heard: Arc<Mutex<Instant>>) -> Channel<Progress> {
    let stage = Mutex::new(String::new());
    Channel::new(move |progress: Progress| {
        *heard.lock().unwrap_or_else(PoisonError::into_inner) = Instant::now();
        let now = progress.stage.as_str();
        let (done, total) = (progress.done, progress.total);
        if let Some(status) = &status {
            status.show(&if total > 0 {
                format!("{now} {} of {}", megabytes(done), megabytes(total))
            } else {
                now.to_string()
            });
        }
        // Each new stage once, and each download as it starts (no bytes yet), with its size.
        let mut said = stage.lock().unwrap_or_else(PoisonError::into_inner);
        if *said != now || (now == "Downloading" && done == 0) {
            *said = now.to_string();
            say(&if total > 0 {
                format!("{now} {}", megabytes(total))
            } else {
                now.to_string()
            });
        }
        Ok(())
    })
}

fn megabytes(bytes: u64) -> String {
    format!("{:.1} MB", nearest_f64(bytes) / f64::from(1 << 20))
}

/// A line for whoever ran `tools install`. The installer reads it in the PC's ANSI code page, so it's
/// kept to ASCII; and one that stopped reading doesn't stop the install.
fn say(line: &str) {
    let line: String = line
        .replace('…', "...")
        .replace('→', "->")
        .chars()
        .map(|c| if c.is_ascii() { c } else { '?' })
        .collect();
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{line}").and_then(|()| out.flush());
}

/// The status line of the installer that ran `tools install` (the text over its progress bar on its
/// install page, NSIS's item 1006), which an install's progress is shown on after what the installer put
/// there (Installing Difftastic (2 of 5)).
#[derive(Clone)]
struct StatusLine {
    text: isize,
    prefix: String,
}

impl StatusLine {
    fn find(installer: isize) -> Option<Self> {
        use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
        use windows::Win32::UI::WindowsAndMessaging::{
            FindWindowExW, GetDlgItem, IsWindow, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_GETTEXT,
        };
        use windows::core::{PCWSTR, w};
        // A silent install has no window: 0, which mustn't find some other program's.
        if installer == 0 {
            return None;
        }
        // SAFETY: window handles go by value, and one whose window is gone fails its call; `buffer` is 512 units long
        // and the message says so; `length` is a local the call writes.
        unsafe {
            let window = HWND(installer as _);
            if !IsWindow(Some(window)).as_bool() {
                return None;
            }
            let page = FindWindowExW(Some(window), None, w!("#32770"), PCWSTR::null()).ok()?;
            let text = GetDlgItem(Some(page), 1006).ok()?;
            let mut buffer = [0u16; 512];
            let mut length = 0usize;
            SendMessageTimeoutW(
                text,
                WM_GETTEXT,
                WPARAM(buffer.len()),
                LPARAM(buffer.as_mut_ptr() as isize),
                SMTO_ABORTIFHUNG,
                1000,
                Some(&raw mut length),
            );
            let prefix = String::from_utf16_lossy(&buffer[..length.min(buffer.len())]);
            Some(StatusLine {
                text: text.0 as isize,
                prefix: prefix.trim_end_matches(['…', '.', ' ']).to_string(),
            })
        }
    }

    fn show(&self, what: &str) {
        use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
        use windows::Win32::UI::WindowsAndMessaging::{SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_SETTEXT};
        let line: Vec<u16> = format!("{}: {what}", self.prefix).encode_utf16().chain([0]).collect();
        // SAFETY: `line` ends in a NUL and outlives the call; the window handle goes by value.
        unsafe {
            SendMessageTimeoutW(
                HWND(self.text as _),
                WM_SETTEXT,
                WPARAM(0),
                LPARAM(line.as_ptr() as isize),
                SMTO_ABORTIFHUNG,
                1000,
                None,
            )
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_update_is_offered_only_for_a_known_older_version() {
        assert!(older("0.16.3", "0.16.4"));
        assert!(older("0.9.10", "0.10.0"), "by number, not by text");
        assert!(!older("0.10.0", "0.9.10"));
        assert!(!older("0.19.1", "0.19.1"));
        assert!(!older("3.14", "3.13"), "a newer copy isn't offered the older pin");
        assert!(older("b5000", "b5454"), "build numbers");
        assert!(!older("b5454", "b5454"));
        assert!(older("13.6", "13.61"), "minor numbers are numbers too");
    }

    #[test]
    fn asks_each_program_for_its_version_the_way_it_answers() {
        // 7-Zip says its version only when run with nothing.
        assert_eq!(version_args("7z"), Vec::<&str>::new());
        assert_eq!(version_args("7Z"), Vec::<&str>::new());
        assert_eq!(version_args("difft"), &["--version"]);
        assert_eq!(
            version_in("restic 0.19.1 compiled with go1.26.4 on windows/amd64").as_deref(),
            Some("0.19.1")
        );
        assert_eq!(
            version_in("version: 0.16.4\n commit: 0f5ac76d").as_deref(),
            Some("0.16.4")
        );
        assert_eq!(version_in("13.61").as_deref(), Some("13.61"));
        assert_eq!(
            version_in("\n7-Zip 26.06 (x64) : Copyright (c) 1999-2026 Igor Pavlov : 2026-11-06").as_deref(),
            Some("26.06")
        );
    }

    #[test]
    fn a_downloaded_copy_says_its_version_from_the_file_glint_wrote() {
        let dir = std::env::temp_dir().join(format!("glint-tools-version-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let program = dir.join("jaq.exe");
        fs::write(&program, b"not a program").unwrap();
        assert_eq!(recorded_version(&program), None);
        fs::write(dir.join(VERSION_FILE), "2.0.0\r\n").unwrap();
        assert_eq!(recorded_version(&program).as_deref(), Some("2.0.0"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_running_tool_is_updated_and_its_old_copy_swept_later() {
        let dir = std::env::temp_dir().join(format!("glint-tools-running-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let into = dir.join("pinger");
        fs::create_dir_all(&into).unwrap();
        let system = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
        fs::copy(Path::new(&system).join(r"System32\PING.EXE"), into.join("pinger.exe")).unwrap();
        fs::write(into.join("old.txt"), "old").unwrap();
        // The old copy runs while the new one goes in, as FFmpeg making a copy would.
        let mut running = Command::new(into.join("pinger.exe"))
            .args(["-n", "6", "127.0.0.1"])
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        std::thread::sleep(Duration::from_millis(300));
        let fresh = dir.join("pinger.new");
        fs::create_dir_all(&fresh).unwrap();
        fs::write(fresh.join("pinger.exe"), b"the new program").unwrap();
        fs::write(fresh.join(VERSION_FILE), "2.0").unwrap();
        replace(&into, &fresh).unwrap();
        assert_eq!(fs::read(into.join("pinger.exe")).unwrap(), b"the new program");
        assert!(
            !into.join("old.txt").exists(),
            "the old copy's other files went aside too"
        );
        assert!(!fresh.exists());
        assert!(running.try_wait().unwrap().is_none(), "the old copy kept running");
        running.kill().unwrap();
        let _ = running.wait();
        // What couldn't be deleted while it ran goes at the next start.
        sweep_in(&dir, Duration::ZERO);
        assert!(!aside_of(&into).exists());
        assert!(into.join("pinger.exe").exists(), "the new copy stays");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn reads_versions_from_what_tools_say() {
        assert_eq!(
            version_in("ripgrep 15.2.0 (rev 4519153e5e)\n\nfeatures:+pcre2").as_deref(),
            Some("15.2.0")
        );
        assert_eq!(version_in("fd 10.5.0").as_deref(), Some("10.5.0"));
        assert_eq!(
            version_in("Difftastic 0.71.0 (built with rustc 1.91.0)").as_deref(),
            Some("0.71.0")
        );
        assert_eq!(version_in("yr v1.22.0").as_deref(), Some("1.22.0"));
        assert_eq!(
            version_in("tokei 12.1.2 compiled with serialization support: json").as_deref(),
            Some("12.1.2")
        );
        assert_eq!(
            version_in(
                "ffmpeg version 9.0.2-essentials_build-www.gyan.dev Copyright (c) 2000-2026 the FFmpeg developers"
            )
            .as_deref(),
            Some("9.0.2")
        );
        assert_eq!(
            version_in("uv 0.13.6 (a1b2c3d4e 2026-10-27)").as_deref(),
            Some("0.13.6")
        );
        assert_eq!(version_in("usage: tool [options]"), None);
    }

    #[test]
    fn reads_bytes_from_winget_progress_bars() {
        assert_eq!(
            bytes_of("██████████████▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒  2.00 MB / 4.00 MB"),
            Some((2 << 20, 4 << 20))
        );
        assert_eq!(bytes_of("████████  512 KB / 1.00 MB"), Some((512 << 10, 1 << 20)));
        assert_eq!(bytes_of("Successfully verified installer hash"), None);
    }

    /// Every tool installs on a PC without winget too: from a release on GitHub, pinned by its SHA-256,
    /// whose program (and what it needs beside it) Glint knows how to take out.
    #[test]
    fn every_tool_installs_without_winget() {
        for tool in TOOLS {
            let release = &tool.release;
            let github = release.url.starts_with("https://github.com/") && release.url.contains("/releases/download/");
            assert!(github, "{}'s release is on GitHub", tool.id);
            assert!(
                release.url.contains(release.version),
                "{}'s address is its version's",
                tool.id
            );
            assert!(
                release.sha256.len() == 64 && release.sha256.bytes().all(|b| b.is_ascii_hexdigit()),
                "{}'s SHA-256",
                tool.id
            );
            let exe = has_extension(release.url, "exe");
            // An .exe that names a member is a 7z self-extractor (7-Zip's installer), unpacked by Glint.
            let self_extractor = exe && !release.member.is_empty();
            let program = exe && !self_extractor;
            assert!(
                exe || has_extension(release.url, "zip") || release.url.ends_with(".tar.gz"),
                "{}'s download is a program, a zip or a tarball",
                tool.id
            );
            assert_eq!(
                release.member.is_empty(),
                program,
                "{}: an archive names its program, a program needs no name",
                tool.id
            );
            assert!(
                release.member.is_empty() || has_extension(release.member, "exe"),
                "{}'s member is a program",
                tool.id
            );
            assert!(
                release
                    .with
                    .iter()
                    .all(|m| !program && (has_extension(m, "exe") || has_extension(m, "dll") || m.ends_with('/'))),
                "{}'s other files (programs, the DLLs it loads, a folder it needs) come from its archive",
                tool.id
            );
        }
    }

    /// The installer's Extra tools page (crates/glint/installer/tools.nsh) lists every tool that doesn't come with
    /// Glint, with its program and package folder as here, plus instant search.
    #[test]
    fn the_installer_offers_every_tool() {
        let rows: Vec<Vec<&str>> = include_str!("../../glint/installer/tools.nsh")
            .lines()
            .filter_map(|line| line.trim().strip_prefix("!insertmacro ${ROW} "))
            .map(|row| {
                // index id "Name" group kind exe package \
                let (start, rest) = row.split_once(" \"").expect("a name in quotes");
                let (_, rest) = rest.split_once("\" ").expect("a name in quotes");
                start
                    .split(' ')
                    .chain(rest.split(' ').filter(|word| *word != "\\"))
                    .collect()
            })
            .collect();
        for (i, row) in rows.iter().enumerate() {
            assert_eq!(row[0], i.to_string(), "{}'s index", row[1]);
        }
        let mut offered: Vec<(&str, &str, &str, &str)> =
            rows.iter().map(|row| (row[1], row[3], row[4], row[5])).collect();
        let mut expected = vec![("instant-search", "service", "\"\"", "\"\"")];
        expected.extend(
            TOOLS
                .iter()
                .filter(|tool| !tool.bundled)
                .map(|tool| (tool.id, "tool", tool.exe, tool.package)),
        );
        offered.sort_unstable();
        expected.sort_unstable();
        assert_eq!(
            offered, expected,
            "installer/tools.nsh's rows (id, kind, program, package) differ from TOOLS"
        );
    }

    #[test]
    fn every_tool_has_its_own_name_and_program() {
        for (i, tool) in TOOLS.iter().enumerate() {
            assert!(
                TOOLS[i + 1..]
                    .iter()
                    .all(|other| other.id != tool.id && other.exe != tool.exe),
                "{} is listed twice",
                tool.id
            );
            assert_eq!(
                tool.package,
                tool.package.to_ascii_lowercase(),
                "{}'s package folder is matched in lowercase",
                tool.id
            );
        }
    }

    #[test]
    fn says_why_an_install_failed() {
        let winget = Error::Winget("No package found matching input criteria.".into());
        let failed = Error::AllFailed(vec![Error::WrongChecksum("FFmpeg"), winget]);
        assert_eq!(
            failed.to_string(),
            "The download didn't match FFmpeg's published checksum, so it was thrown away; \
             then winget: No package found matching input criteria."
        );
        // The installer's own words for two of them.
        assert_eq!(reason(&Error::Unknown("nope".into())), "no tool is called nope");
        assert_eq!(
            reason(&Error::Cancelled),
            "it stopped making progress, so it was stopped"
        );
        assert_eq!(reason(&Error::NoDataFolder), "Glint's data folder isn't available");
    }

    #[test]
    fn unpacks_only_the_program_and_replaces_the_old_copy() {
        let dir = std::env::temp_dir().join(format!("glint-tools-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("difftastic")).unwrap();
        fs::write(dir.join("difftastic").join("old.txt"), "old").unwrap();
        let zip_path = dir.join("release.zip");
        let mut zip = zip::ZipWriter::new(File::create(&zip_path).unwrap());
        let options = zip::write::SimpleFileOptions::default();
        zip.start_file("difft-1.0/difft.exe", options).unwrap();
        zip.write_all(b"the program").unwrap();
        zip.start_file("difft-1.0/../../evil.exe", options).unwrap();
        zip.write_all(b"not wanted").unwrap();
        zip.finish().unwrap();
        unpack(
            &zip_path,
            &[("difft-1.0\\difft.exe", "difft.exe")],
            &dir.join("difftastic"),
        )
        .unwrap();
        assert_eq!(
            fs::read(dir.join("difftastic").join("difft.exe")).unwrap(),
            b"the program"
        );
        assert!(
            !dir.join("difftastic").join("old.txt").exists(),
            "the old copy's folder was replaced"
        );
        assert!(!dir.join("evil.exe").exists() && !std::env::temp_dir().join("evil.exe").exists());
        let missing = unpack(&zip_path, &[("missing.exe", "x.exe")], &dir.join("x"));
        assert!(matches!(missing, Err(Error::NotInDownload(name)) if name == "missing.exe"));
        assert!(
            !dir.join("x.new").exists(),
            "a folder that couldn't be filled is removed"
        );
        // A program and what it needs beside it (FFmpeg's ffprobe), and nothing else.
        let ffmpeg = dir.join("ffmpeg.zip");
        let mut zip = zip::ZipWriter::new(File::create(&ffmpeg).unwrap());
        for name in ["ffmpeg", "ffprobe", "ffplay"] {
            zip.start_file(format!("ffmpeg-9.0/bin/{name}.exe"), options).unwrap();
            zip.write_all(name.as_bytes()).unwrap();
        }
        zip.finish().unwrap();
        unpack(
            &ffmpeg,
            &[
                ("ffmpeg-9.0/bin/ffmpeg.exe", "ffmpeg.exe"),
                ("ffmpeg-9.0/bin/ffprobe.exe", "ffprobe.exe"),
            ],
            &dir.join("ffmpeg"),
        )
        .unwrap();
        assert_eq!(fs::read(dir.join("ffmpeg").join("ffmpeg.exe")).unwrap(), b"ffmpeg");
        assert_eq!(fs::read(dir.join("ffmpeg").join("ffprobe.exe")).unwrap(), b"ffprobe");
        assert!(!dir.join("ffmpeg").join("ffplay.exe").exists());
        // A release that's the program itself (jaq's) goes in the same way.
        fs::write(dir.join("jaq-x86_64-pc-windows-msvc.exe"), b"jaq").unwrap();
        place(
            &dir.join("jaq-x86_64-pc-windows-msvc.exe"),
            &dir.join("difftastic"),
            "jaq",
        )
        .unwrap();
        assert_eq!(fs::read(dir.join("difftastic").join("jaq.exe")).unwrap(), b"jaq");
        assert!(!dir.join("difftastic").join("difft.exe").exists());
        // A tarball: "./prog.exe" in it, gzip-compressed.
        let mut tar = tar::Builder::new(Vec::new());
        let mut header = tar::Header::new_gnu();
        header.set_size(4);
        header.set_mode(0o755);
        header.set_cksum();
        tar.append_data(&mut header, "./prog.exe", &b"prog"[..]).unwrap();
        let mut gz = flate2::write::GzEncoder::new(
            File::create(dir.join("prog-win.tar.gz")).unwrap(),
            flate2::Compression::default(),
        );
        gz.write_all(&tar.into_inner().unwrap()).unwrap();
        gz.finish().unwrap();
        unpack_tarball(
            &dir.join("prog-win.tar.gz"),
            &[("prog.exe", "prog.exe")],
            &dir.join("prog"),
        )
        .unwrap();
        assert_eq!(fs::read(dir.join("prog").join("prog.exe")).unwrap(), b"prog");
        let missing = unpack_tarball(&dir.join("prog-win.tar.gz"), &[("other.exe", "y.exe")], &dir.join("y"));
        assert!(matches!(missing, Err(Error::Tar(archive::MemberError::NotFound(name))) if name == "other.exe"));
        fs::remove_dir_all(&dir).unwrap();
    }

    /// Every pinned release downloads, matches its SHA-256 and unpacks to its program. About 400 MB, so
    /// only when asked, after changing a pin: cargo test --lib -- --ignored `pinned_releases`
    #[test]
    #[ignore = "downloads about 400 MB"]
    fn pinned_releases_download_and_unpack() {
        let dir = std::env::temp_dir().join(format!("glint-releases-{}", std::process::id()));
        set_dir(dir.join("tools"));
        let quiet = Channel::new(|_| Ok(()));
        let only = std::env::var("TOOLS").ok();
        let failed: Vec<String> = TOOLS
            .iter()
            .filter(|tool| only.as_deref().is_none_or(|ids| ids.split(',').any(|id| id == tool.id)))
            .filter_map(|tool| {
                let stop = AtomicBool::new(false);
                let program = folder_of(tool.id).map(|folder| folder.join(format!("{}.exe", tool.exe)));
                match crate::host::async_runtime::block_on(download(tool, &stop, &quiet)) {
                    Ok(()) if program.is_some_and(|p| p.is_file()) => None,
                    Ok(()) => Some(format!("{}: no {}.exe after unpacking", tool.id, tool.exe)),
                    Err(e) => Some(format!("{}: {e}", tool.id)),
                }
            })
            .collect();
        let _ = fs::remove_dir_all(&dir);
        assert!(failed.is_empty(), "{failed:#?}");
    }
}

#[cfg(test)]
mod sfx_probe {
    /// 7-Zip's installer (SFX names it) unpacked as Settings → Tools does: 7z.exe and 7z.dll out of it.
    #[test]
    #[ignore = "needs SFX, the path of 7-Zip's installer"]
    fn unpacks_seven_zips_installer() {
        let path = std::path::PathBuf::from(std::env::var("SFX").unwrap());
        let into = std::env::temp_dir().join(format!("glint-sfx-{}", std::process::id()));
        super::unpack_sfx(&path, &[("7z.exe", "7z.exe"), ("7z.dll", "7z.dll")], &into).unwrap();
        let dll = std::fs::metadata(into.join("7z.dll")).unwrap().len();
        let exe = std::fs::metadata(into.join("7z.exe")).unwrap().len();
        println!("7z.exe {exe} bytes, 7z.dll {dll} bytes");
        assert!(exe > 100_000 && dll > 1_000_000);
        let _ = std::fs::remove_dir_all(&into);
    }
}
