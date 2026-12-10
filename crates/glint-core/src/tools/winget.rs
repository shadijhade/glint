//! Installing a tool with winget, and reading the progress winget prints.

use super::Error;
use super::installs::Progress;
use crate::host::ipc::Channel;
use crate::proc::{self, Lanes};
use crate::said;
use glint_model::english;
use glint_model::num::saturating_u64;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};

/// winget, where this PC has it: App Installer's alias, on PATH or in the account's `WindowsApps` folder.
/// Windows Server, LTSC and some managed PCs have none.
pub(super) fn winget() -> Option<PathBuf> {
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

/// winget's "no installer for that scope": the package only installs for every user.
const NO_APPLICABLE_INSTALLER: i32 = 0x8A15_0010_u32.cast_signed();

/// Installs `package` with winget, reporting its progress.
///
/// # Errors
///
/// When winget can't be run or ends with an error.
pub(super) fn winget_install(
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
        error: Error::Winget(said(
            english!("winget isn't available on this PC ({error})"),
            &[("error", &e.to_string())],
        )),
    })?;
    let stdout = child.stdout.take();
    let slot = lanes.slot(lane);
    let pid = slot.replace(child);
    // What winget printed last, past its progress bars.
    let mut last = String::new();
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
                last = text;
            }
        }
    }
    match slot.finish(pid) {
        Some(status) if status.success() => Ok(()),
        Some(status) => Err(Ended {
            code: status.code(),
            error: failed(&last, status),
        }),
        None => Err(Ended {
            code: None,
            error: Error::Cancelled,
        }),
    }
}

/// Why winget didn't install a tool, said whole: with what it printed last (`last`), or how it ended (`status`) when
/// it printed nothing.
pub(super) fn failed(last: &str, status: ExitStatus) -> Error {
    Error::Winget(if last.is_empty() {
        said(
            english!("{name} stopped with exit code {code}"),
            &[("name", "winget"), ("code", &code_text(status))],
        )
    } else {
        said(english!("winget couldn't install it: {said}"), &[("said", last)])
    })
}

/// A process's exit code as people look it up: winget's own codes, which have the high bit set, in hex
/// ("0x8a150014"), as Rust writes them.
fn code_text(status: ExitStatus) -> String {
    match status.code() {
        Some(code) if code < 0 => format!("{:#x}", code.cast_unsigned()),
        Some(code) => code.to_string(),
        None => status.to_string(),
    }
}

/// The bytes in a winget progress line such as "██████▒▒▒▒ 2.00 MB / 4.51 MB".
pub(super) fn bytes_of(line: &str) -> Option<(u64, u64)> {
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
