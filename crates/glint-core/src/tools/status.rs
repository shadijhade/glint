//! Which tools are installed, where each copy came from, and which version it is.

use super::{ENGINE, TOOLS, Tool};
use crate::host::async_runtime::{JoinError, spawn_blocking};
use crate::proc::{self, Origin};
use std::collections::HashMap;
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

/// Where a bundled tool stands, as whether it is installed, which copy runs and which version.
#[derive(Clone, Debug)]
pub struct ToolStatus {
    /// The tool's identifier.
    pub id: &'static str,
    /// The tool's name as the window shows it.
    pub name: &'static str,
    /// What the tool is used for, in English: the catalog's key, which the window translates where it says it.
    pub used_for: &'static str,
    /// What Install tries first: always "release", the tool's own pinned download (winget only when that
    /// can't be had; see `install`). Kept for the window's hint.
    pub source: &'static str,
    /// Where the copy that runs came from; None when it's missing.
    pub origin: Option<Origin>,
    /// Why it's missing though a copy is on this PC: a program that Glint needs with it isn't, such as "ffprobe.exe".
    pub lacks: Option<&'static str>,
    /// The path of the copy that runs. None when the tool is missing.
    pub path: Option<String>,
    /// The version of that copy. None when it is missing or doesn't say.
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
pub(super) const VERSION_FILE: &str = "glint-version.txt";

pub(super) fn status(tool: &'static Tool) -> ToolStatus {
    let found = tool.located();
    let pinned = tool.release.version;
    let origin = found.as_ref().map(|(_, origin)| *origin);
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
        lacks: if origin.is_none() { tool.lacks() } else { None },
        version,
        path: found.map(|(path, _)| path.display().to_string()),
        pinned: Some(pinned),
        update,
        removable: downloaded,
    }
}

/// The version [`VERSION_FILE`] beside a downloaded program says, if Glint wrote one.
pub(crate) fn recorded_version(program: &Path) -> Option<String> {
    let text = fs::read_to_string(program.with_file_name(VERSION_FILE)).ok()?;
    let version = text.trim();
    (!version.is_empty() && version.len() < 40).then(|| version.to_string())
}

/// Whether version `have` is older than `pinned`, comparing their numbers in order ("0.9.10" < "0.10.0", "b5000"
/// < "b5454"). Versions without numbers are only told apart by being different.
pub(crate) fn older(have: &str, pinned: &str) -> bool {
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

/// Every tool, where it runs from and its version (each asked at once, so a slow one doesn't hold the rest), and
/// [`ENGINE`] once it is here.
///
/// # Errors
///
/// When the task that asks for the versions fails.
pub async fn tools_status() -> Result<Vec<ToolStatus>, JoinError> {
    spawn_blocking(|| {
        std::thread::scope(|scope| {
            TOOLS
                .iter()
                .chain(ENGINE.located().map(|_| &ENGINE))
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
pub(super) fn version_args(exe: &str) -> &'static [&'static str] {
    if exe.eq_ignore_ascii_case("7z") {
        &[]
    } else {
        &["--version"]
    }
}

/// The version a program says it is (asked as `version_args` says for it); None when it doesn't answer within
/// a few seconds. An answer is kept for as long as the program file stays the same, so opening Settings again
/// runs nothing.
pub fn version_of(path: &Path) -> Option<String> {
    type Seen = HashMap<PathBuf, (u64, Option<std::time::SystemTime>, String)>;
    // Process-wide because any tab may open Settings, and an answer holds while the program file stays the same.
    static SEEN: std::sync::LazyLock<Mutex<Seen>> = std::sync::LazyLock::new(Mutex::default);
    let meta = fs::metadata(path).ok()?;
    let stamp = (meta.len(), meta.modified().ok());
    if let Some((len, modified, version)) = SEEN.lock().unwrap_or_else(PoisonError::into_inner).get(path)
        && (*len, *modified) == stamp
    {
        return Some(version.clone());
    }
    let exe = path.file_stem().and_then(OsStr::to_str).unwrap_or_default();
    let version = ask_version(path, version_args(exe))?;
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
    if !waited(&mut child, deadline, Child::try_wait) {
        return None;
    }
    let output = child.wait_with_output().ok()?;
    version_in(&String::from_utf8_lossy(if output.stdout.is_empty() {
        &output.stderr
    } else {
        &output.stdout
    }))
}

/// Waits for `child` to end until `deadline`, then kills and reaps it, and says whether it ended on its own.
/// `wait` is [`Child::try_wait`], or a test's wait that fails.
pub(super) fn waited(
    child: &mut Child,
    deadline: Instant,
    mut wait: impl FnMut(&mut Child) -> io::Result<Option<ExitStatus>>,
) -> bool {
    loop {
        match wait(child) {
            Ok(Some(_)) => return true,
            Ok(None) if Instant::now() <= deadline => std::thread::sleep(Duration::from_millis(15)),
            Ok(None) | Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
        }
    }
}

/// The first version number in a program's `--version` text: "ripgrep 15.2.0 (rev 1a2b)" → "15.2.0",
/// "ffmpeg version 9.0.2-essentials_build-www.gyan.dev" → "9.0.2". Only the first line with words in it counts: an FFmpeg
/// built from its newest source has no such number there, and the lines below name its compiler's.
pub(super) fn version_in(text: &str) -> Option<String> {
    let line = text.lines().find(|line| !line.trim().is_empty())?;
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
}
