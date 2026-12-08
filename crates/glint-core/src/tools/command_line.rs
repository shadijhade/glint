//! `Glint.exe tools install <id>…`, which installs tools for the installer's Extra tools page and for scripted
//! setups. Progress goes to stdout and to the installer's status line.

use super::installs::{Installs, Progress, install};
use super::{Error, get, set_dir};
use crate::host::async_runtime::spawn_blocking;
use crate::host::identifier;
use crate::host::ipc::Channel;
use crate::proc;
use glint_model::num::nearest_f64;
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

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

/// What `tools install` says after `Couldn't install <id>:`.
pub(super) fn reason(error: &Error) -> String {
    match error {
        Error::Unknown(id) => format!("no tool is called {id}"),
        // Nothing else cancels an install here ([`install_here`]).
        Error::Cancelled => "it stopped making progress, so it was stopped".into(),
        error => error.to_string(),
    }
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
        crate::named_thread("install-watch", move || {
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
        let line: Vec<u16> = glint_model::paths::nul_terminated(format!("{}: {what}", self.prefix));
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
