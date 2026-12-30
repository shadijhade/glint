//! Single instance and launch requests: folders handed to the app on its command line (File Explorer's "Open in
//! Glint", a double-click on a folder once folders open here, a terminal) and by later launches, which give theirs to
//! the copy already running instead of opening a second window. What the app can't open (This PC's shell siblings, a
//! share that keeps the user out, a drive with no disc) goes to File Explorer, so it opens as it always did.
//!
//! The first copy holds a mutex in the session's `Local\` namespace and a hidden message-only window on a thread of its
//! own. A later launch finds the window by its title, sends its [`Request`] as `WM_COPYDATA` and exits. The window's
//! thread only decodes and queues each request, so a sender never waits for GPUI.

use crate::platform::shell_window;
use crate::unheard::{Unheard, unheard};
use glint_core::{archive, fsx};
use glint_model::cut::after_prefix;
use glint_model::paths::{THIS_PC, into_text, is_device_path, parent_path, percent_decode};
use glint_win::com::Sta;
use glint_win::message::{self, AppMessage, Poster, Procedure, Window as MessageWindow};
use glint_win::shell::{self, KnownFolder, device};
use glint_win::sync::NamedMutex;
use glint_win::window::{Hwnd, Show, allow_to_front};
use gpui_kit::{App, AppContext as _, Context, Entity, EventEmitter, Global, Window};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::ffi::{OsStr, OsString};
use std::path::Path;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

/// A folder to open in a tab, and the file to select in it when a file was given.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Target {
    /// The folder to open, as text.
    pub path: String,
    /// The item to select in it, or `None` when a folder was given.
    pub select: Option<String>,
}

/// What a command line asks for: folders to open here, what File Explorer should open instead, and the
/// flags Glint understands (`--tray`, `--quick-search`).
#[derive(Serialize, Deserialize, Debug, Default, PartialEq, Eq, Clone)]
#[serde(default)]
pub struct Request {
    /// Folders to open here, each in a tab.
    pub open: Vec<Target>,
    /// Places Glint can't open, as given, which go to File Explorer.
    pub explorer: Vec<String>,
    /// `--tray`: start hidden in the tray (a first launch only; a later launch just brings the window forward).
    pub tray: bool,
    /// `--quick-search`: the taskbar's Quick search task.
    pub quick_search: bool,
    /// From a secondary window: open Settings in this (the main) window, at a section when one is named
    /// (`open_main_settings`).
    pub settings: Option<SettingsAsk>,
    /// Items to select in folders a launch handed over just before: what an app's "Show in folder" asked for
    /// (`shell_window`). Each in the tab showing its folder.
    pub reveal: Vec<Target>,
}

/// A secondary window's request for the main window's Settings.
#[derive(Serialize, Deserialize, Debug, Default, PartialEq, Eq, Clone)]
#[serde(default)]
pub struct SettingsAsk {
    /// The section to scroll to ("about"), or none for the top.
    pub section: Option<String>,
}

impl Request {
    /// This process's command line.
    #[must_use]
    pub fn from_env() -> Request {
        let cwd = std::env::current_dir().unwrap_or_default();
        Request::parse(glint_core::proc::args(), &cwd)
    }

    /// Sorts the arguments (without the program's own path) out. Relative paths are relative to
    /// `cwd`; other options (anything starting with "-") are left out, as the app has none.
    pub fn parse(args: impl IntoIterator<Item = String>, cwd: &Path) -> Request {
        let mut request = Request::default();
        let mut iter = args.into_iter().peekable();
        while let Some(raw) = iter.next() {
            let arg = raw.trim();
            if arg.eq_ignore_ascii_case("--tray") {
                request.tray = true;
            } else if arg.eq_ignore_ascii_case("--quick-search") {
                request.quick_search = true;
            }
            if arg.is_empty() || arg.starts_with('-') {
                continue;
            }
            // A link of 0.15 to 0.18, which only starts Glint now.
            if glint_core::retired::is_link(arg.trim_matches('"')) {
                continue;
            }
            // Explorer-style flags: `/select,"C:\path"`, `/select, C:\path`, `/e,/select,C:\path`, `/root,C:\path`
            if let Some((path_arg, force_select)) = parse_explorer_switch(arg, &mut iter) {
                if path_arg.is_empty() {
                    continue;
                }
                match target_with_mode(&path_arg, cwd, force_select) {
                    Goes::Here(t) => request.open.push(t),
                    Goes::ToExplorer(other) => request.explorer.push(other),
                }
                continue;
            }
            match target(&raw, cwd) {
                Goes::Here(target) => request.open.push(target),
                Goes::ToExplorer(other) => request.explorer.push(other),
            }
        }
        request
    }
}

/// Parses Explorer command-line switches (`/select`, `/root`, `/e`, `/n`).
fn parse_explorer_switch(
    arg: &str,
    iter: &mut std::iter::Peekable<impl Iterator<Item = String>>,
) -> Option<(String, bool)> {
    if !arg.starts_with('/') {
        return None;
    }
    let mut force_select = false;
    let mut rest = arg;
    loop {
        let trimmed = rest.trim_start_matches([' ', ',']);
        // A switch ends at a comma, a space or the end: `/e` isn't `/explore`.
        let Some((after, selects)) = [("/select", true), ("/root", false), ("/e", false), ("/n", false)]
            .into_iter()
            .find_map(|(switch, selects)| {
                let after = after_prefix(trimmed, switch)?;
                (after.is_empty() || after.starts_with([',', ' '])).then_some((after, selects))
            })
        else {
            break;
        };
        force_select |= selects;
        rest = after;
    }
    if rest.len() == arg.len() {
        return None;
    }
    let inline = rest.trim_matches([' ', ',', '"']);
    if !inline.is_empty() {
        return Some((inline.to_string(), force_select));
    }
    if let Some(next) = iter.peek() {
        let next_trim = next.trim();
        if !next_trim.is_empty() && !next_trim.starts_with('-') && !next_trim.starts_with('/') {
            // `peek` just showed there is a next item.
            let next_owned = iter.next()?;
            return Some((next_owned.trim().trim_matches('"').to_string(), force_select));
        }
    }
    Some((String::new(), force_select))
}

/// Where one argument of a launch goes.
enum Goes {
    /// To this app, which opens it.
    Here(Target),
    /// To File Explorer, as this text (the argument, or the path it resolves to): a shell location, a path that
    /// doesn't exist, or a folder left to File Explorer.
    ToExplorer(String),
}

/// Whether `text` says by itself where it leads. Anything else (`Acme`, `..`, `\Windows`) is read from a folder.
pub(crate) fn says_where(text: &str) -> bool {
    let from_home = |below: &str| below.is_empty() || below.starts_with(['/', '\\']);
    Path::new(text).is_absolute()
        // A drive on its own (`C:`), which people mean the top of.
        || (text.len() == 2 && text.ends_with(':'))
        // A server on its own, which the standard library doesn't count as absolute.
        || text.starts_with(r"\\")
        || text.starts_with("//")
        || text.starts_with('%')
        || text.strip_prefix('~').is_some_and(from_home)
        || is_shell_location(text)
        || device::is_from_explorer(text)
}

/// The path that `text`, typed as a place, stands for when it is a `file:` address or one of Windows' own places
/// (`shell:startup`). This PC is the empty path. It asks Windows, so the UI thread doesn't call it.
pub(crate) fn typed_path(text: &str) -> Option<String> {
    let text = text.trim().trim_matches('"');
    if is_device_path(text) {
        return Some(text.to_owned());
    }
    if let Some(place) = resolve_virtual_location(text) {
        return Some(place.path);
    }
    if after_prefix(text, "shell:").is_some() {
        let _apartment = Sta::enter().ok();
        return shell::named_place(text).map(into_text);
    }
    file_url_to_path(text)
}

/// Where one argument goes: what the app opens, or else what File Explorer gets.
fn target(arg: &str, cwd: &Path) -> Goes {
    target_with_mode(arg, cwd, false)
}

/// [`target`], where `force_select` (`/select`) highlights a folder or an archive file instead of opening it.
fn target_with_mode(arg: &str, cwd: &Path, force_select: bool) -> Goes {
    // File Explorer passes a drive as "C:\" in quotes, which the command line reads as C:" since a
    // backslash before a quote escapes it.
    let arg = arg.trim_matches('"');
    if let Some(virtual_target) = resolve_virtual_location(arg) {
        return Goes::Here(virtual_target);
    }
    let resolved_file_url = file_url_to_path(arg);
    let arg = resolved_file_url.as_deref().unwrap_or(arg);
    let on_device = is_device_path(arg) || device::is_from_explorer(arg);
    if is_shell_location(arg) && !on_device {
        return Goes::ToExplorer(arg.to_string());
    }
    #[expect(
        clippy::disallowed_methods,
        reason = "a launch request is still text, so a working folder whose name isn't valid Unicode is lost here"
    )]
    let text = if says_where(arg) {
        arg.to_string()
    } else {
        cwd.join(arg).to_string_lossy().into_owned()
    };
    let Ok(path) = fsx::as_there(&text) else {
        return Goes::ToExplorer(arg.to_string());
    };
    if is_device_path(&path) {
        return device_target(path, force_select).map_or_else(|| Goes::ToExplorer(arg.to_string()), Goes::Here);
    }
    let Some(info) = fsx::stat(Path::new(&path)) else {
        return Goes::ToExplorer(path);
    };
    if info.dir && !force_select {
        return if opens_here(&path) {
            Goes::Here(Target { path, select: None })
        } else {
            Goes::ToExplorer(path)
        };
    }
    // A zip or 7z archive opens like a folder (when it's opened with Glint), unless `/select` asked to highlight the
    // archive file itself.
    if !info.dir && !force_select && archive::is_archive_name(&path) {
        return Goes::Here(Target { path, select: None });
    }
    // A file (or `/select,folder`): its parent folder, with the item selected.
    let folder = Path::new(&path)
        .parent()
        .and_then(Path::to_str)
        .map(str::to_owned)
        .unwrap_or_default();
    if !folder.is_empty() && opens_here(&folder) {
        Goes::Here(Target {
            path: fsx::normalize_exact(&folder).unwrap_or(folder),
            select: Some(path),
        })
    } else {
        Goes::ToExplorer(path)
    }
}

/// What opens for `path`, which is on a phone: a folder there, or for a file, and with `force_select` for all, the folder
/// it is in with it selected. A phone itself opens in either case, as nothing is selected on This PC. None when it isn't
/// there.
fn device_target(path: String, force_select: bool) -> Option<Target> {
    let is_folder = {
        let _apartment = Sta::enter().ok();
        device::item(Path::new(&path)).ok()?.is_folder
    };
    let folder = parent_path(&path);
    Some(if folder == THIS_PC || (is_folder && !force_select) {
        Target { path, select: None }
    } else {
        Target {
            path: folder,
            select: Some(path),
        }
    })
}

/// A `file:` URL's path (`file:///C:/My%20Files` is `C:\My Files`, `file://server/share/x` is `\\server\share\x`). Read
/// by hand: the UI crate has no use for the rest of the `url` crate. `None` for anything else.
fn file_url_to_path(url: &str) -> Option<String> {
    let rest = after_prefix(url, "file://")?;
    let rest = rest.split(['?', '#']).next().unwrap_or(rest);
    let (host, path) = match rest.find('/') {
        Some(slash) => (rest.get(..slash)?, rest.get(slash..)?),
        None => (rest, ""),
    };
    // Bytes that aren't UTF-8 become U+FFFD.
    let decoded = String::from_utf8_lossy(&percent_decode(path)).into_owned();
    let local = host.is_empty() || host.eq_ignore_ascii_case("localhost");
    let slashes = decoded.replace('/', "\\");
    if local {
        // "\C:\Windows" -> "C:\Windows"
        let drive = slashes.strip_prefix('\\')?;
        let mut chars = drive.chars();
        let (letter, colon) = (chars.next()?, chars.next()?);
        (letter.is_ascii_alphabetic() && colon == ':').then(|| drive.to_string())
    } else {
        Some(format!("\\\\{host}{slashes}"))
    }
}

/// Resolves Windows virtual shell locations (`This PC`, `Recycle Bin`, and `shell:<KnownFolder>`) directly into Glint
/// targets.
fn resolve_virtual_location(arg: &str) -> Option<Target> {
    let lower = arg.trim().to_ascii_lowercase();
    match lower.as_str() {
        "::{20d04fe0-3aea-1069-a2d8-08002b30309d}"
        | "shell:::{20d04fe0-3aea-1069-a2d8-08002b30309d}"
        | "shell:mycomputerfolder"
        | "this-pc:" => {
            return Some(Target {
                path: String::new(),
                select: None,
            });
        }
        "::{645ff040-5081-101b-9f08-00aa002f954e}"
        | "shell:::{645ff040-5081-101b-9f08-00aa002f954e}"
        | "shell:recyclebinfolder" => {
            return Some(Target {
                path: "shell:RecycleBinFolder".into(),
                select: None,
            });
        }
        _ => {}
    }
    let shell_name = lower.strip_prefix("shell:")?;
    // Windows' own names have spaces ("My Pictures", "Local AppData").
    let known = match shell_name.replace(' ', "").as_str() {
        "downloads" => KnownFolder::Downloads,
        "desktop" => KnownFolder::Desktop,
        "personal" | "documents" => KnownFolder::Documents,
        "mypictures" | "pictures" => KnownFolder::Pictures,
        "mymusic" | "music" => KnownFolder::Music,
        "myvideo" | "videos" => KnownFolder::Videos,
        "profile" | "usersfilesfolder" => KnownFolder::Profile,
        "recent" => KnownFolder::Recent,
        "appdata" => KnownFolder::RoamingAppData,
        "localappdata" => KnownFolder::LocalAppData,
        "startup" => KnownFolder::Startup,
        "programfiles" => KnownFolder::ProgramFiles,
        "windows" => KnownFolder::Windows,
        _ => return None,
    };
    // A path that isn't valid Unicode is left to File Explorer.
    let text = known.path().ok()?.into_os_string().into_string().ok()?;
    let folder = fsx::normalize(&text).ok()?;
    Some(Target {
        path: folder,
        select: None,
    })
}

/// Whether the app opens a folder: one it can list, or one on this PC that Windows keeps this user
/// out of, which its tab says, offering to get access. A share that keeps them out is File Explorer's,
/// which can ask for another user name and password.
fn opens_here(dir: &str) -> bool {
    match fsx::probe(Path::new(dir)) {
        Ok(()) => true,
        Err(e) => e.kind() == std::io::ErrorKind::PermissionDenied && !fsx::on_other_computer(dir),
    }
}

/// shell:Downloads, `::{CLSID`} (This PC, Control Panel...), search-ms:, file: and other URLs: File Explorer's.
fn is_shell_location(arg: &str) -> bool {
    if arg.starts_with("::") {
        return true;
    }
    // A scheme is two or more letters, digits, "+", "-" or "." before a colon; "C:" is a drive.
    arg.split_once(':').is_some_and(|(scheme, _)| {
        scheme.len() > 1 && scheme.chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
    })
}

/// Opens what the app can't in File Explorer, with its own "open" (which stays File Explorer's even
/// when folders open here by default, so this can't come back here).
pub fn hand_to_explorer<S: AsRef<OsStr>>(items: &[S]) {
    // File Explorer's "open" is a COM verb. A thread already in the multithreaded apartment stays in it.
    let _apartment = Sta::enter().ok();
    for item in items {
        // Windows tells the user itself what it can't open.
        let _ = shell::open::with_open_verb(item.as_ref());
    }
}

/// The taskbar's Quick search task starts Glint with `--quick-search`.
#[cfg(test)]
pub fn asks_for_quick_search<S: AsRef<str>>(mut args: impl Iterator<Item = S>) -> bool {
    args.any(|arg| arg.as_ref().trim().eq_ignore_ascii_case("--quick-search"))
}

/// The main window's HWND (0 until [`set_main_window`]).
static MAIN_WINDOW: AtomicIsize = AtomicIsize::new(0);

/// Stores the main window, so a later launch can bring it forward. Call once it exists.
pub fn set_main_window(window: &Window) {
    if let Some(hwnd) = crate::core_bridge::hwnd_of(window) {
        MAIN_WINDOW.store(hwnd.raw(), Ordering::Release);
    }
}

/// Shows the main window (out of the tray or minimised) and brings it forward. Does nothing before
/// [`set_main_window`].
pub fn bring_to_front() {
    if let Some(window) = main_window() {
        bring_forward(window);
    }
}

/// The main window, once it was stored.
fn main_window() -> Option<Hwnd> {
    let raw = MAIN_WINDOW.load(Ordering::Acquire);
    (raw != 0).then(|| Hwnd::from_raw(raw))
}

/// `SetForegroundWindow` rather than a synthetic focus request, which presses Alt when Windows says no.
/// What asked for it (a launch handing over its folders, the shortcut, the tray) allowed this process to come forward.
pub fn bring_forward(window: Hwnd) {
    window.show(if window.is_minimized() {
        Show::Restored
    } else {
        Show::AsItWas
    });
    window.bring_to_front();
}

/// What [`begin`] decided.
#[derive(Debug, PartialEq, Eq)]
pub enum Startup {
    /// This copy runs. Open `request.open` as the first tabs; `request.tray` asks to start in the tray.
    Run(Request),
    /// Nothing more to do here: the request went to the running copy or to File Explorer. Return from `main`.
    Exit,
}

/// How long a later launch waits for the running copy's window before it gives up and runs anyway.
const FORWARD_PATIENCE: Duration = Duration::from_secs(3);

/// Call first in `main`, before GPUI. Reads the command line, gives File Explorer what the app can't open, and decides
/// who is first: the first copy returns [`Startup::Run`] (and starts listening for later launches), a later one hands
/// its folders over and returns [`Startup::Exit`]. A start that another run asked for waits for that one first
/// ([`crate::platform::restart`]).
///
/// A secondary window's command line (`--window`, [`crate::platform::secondary`]) takes no name and hands nothing to
/// File Explorer, so File Explorer's opens still go to the main instance. Debug builds use a name of their own, so a
/// build run from a target folder neither takes over from nor hands its folders to an installed Glint.
#[must_use]
pub fn begin() -> Startup {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    // A window that answers another program's file dialog. It is read before a second window's command line, which
    // names the main Glint with the same option.
    if let Some(startup) = super::file_dialog::begin(&args) {
        return startup;
    }
    // A second window of Glint (`--window <folder>`): its own process, no single instance, nothing handed on. Its
    // folder is read with every unit kept.
    match secondary_startup(args) {
        Ok(Some((window, startup))) => {
            crate::platform::secondary::enter(window);
            return startup;
        }
        Ok(None) => {}
        Err(error) => {
            glint_core::crash::note(format_args!("{error}"));
            return Startup::Exit;
        }
    }
    // Before anything reads the data: what the last run left to be done with it is done once that run is over.
    super::restart::wait_for_the_last(glint_core::proc::args());
    glint_core::data_folder::finish_move();
    let request = Request::from_env();
    if !request.explorer.is_empty() {
        hand_to_explorer(&request.explorer);
        if request.open.is_empty() && !request.tray && !request.quick_search {
            return Startup::Exit;
        }
    }
    begin_with(instance_name(), request, FORWARD_PATIENCE, shell_window::HOLD)
}

/// The secondary window a command line asks for, and how it starts: with an empty request, since nothing of a launch
/// applies and the start-up opens the window's folder, its one tab, from the window itself. `Ok(None)` for a plain
/// start; an error for a `--window` command line that isn't one.
///
/// # Errors
///
/// The [`ArgError`](crate::platform::secondary::ArgError) saying what is wrong with a `--window` command line.
fn secondary_startup(
    args: Vec<OsString>,
) -> Result<Option<(crate::platform::secondary::SecondaryWindow, Startup)>, crate::platform::secondary::ArgError> {
    let Some(window) = crate::platform::secondary::parse(args)? else {
        return Ok(None);
    };
    Ok(Some((window, Startup::Run(Request::default()))))
}

/// The name this build's instances are known by. A portable copy goes by its folder, so that it runs beside every other
/// Glint, and a launch reaches the one of its own folder. Debug builds have a name of their own; `GLINT_INSTANCE` gives
/// one another, so that it runs beside a debug build that is open already, with its own Settings and tray icon.
fn instance_name() -> &'static str {
    static NAME: OnceLock<String> = OnceLock::new();
    if let Some(folder) = glint_core::portable::name() {
        folder
    } else if cfg!(debug_assertions) {
        NAME.get_or_init(|| std::env::var("GLINT_INSTANCE").unwrap_or_else(|_| "debug".into()))
    } else {
        "v1"
    }
}

/// From a secondary window: asks the main instance to open Settings (at `section` when given) and come to the
/// front. Blocks up to `FORWARD_PATIENCE`: call it off the UI thread. True once the main instance took it.
#[must_use]
pub fn ask_main_for_settings(section: Option<&str>) -> bool {
    ask_main_for_settings_with(instance_name(), section, FORWARD_PATIENCE)
}

/// [`ask_main_for_settings`] to the instance named `name`, for tests.
fn ask_main_for_settings_with(name: &str, section: Option<&str>, patience: Duration) -> bool {
    let request = Request {
        settings: Some(SettingsAsk {
            section: section.map(str::to_string),
        }),
        ..Request::default()
    };
    forward(name, &request, patience)
}

/// The part of [`begin`] that is about instances, with the name, the patience and how long the folders handed over
/// wait among the shell's windows (`hold`, zero for none) as parameters for tests.
fn begin_with(name: &str, request: Request, patience: Duration, hold: Duration) -> Startup {
    match claim(name) {
        Some(Claim::First(endpoint)) => {
            // What an app asks of the folders arrives as a later launch would, once the first folders are open.
            let own = endpoint.sender.clone();
            *lock(&INSTANCE) = Some(endpoint);
            // Unbounded, and closed only once this copy is on its way out.
            drop(stand_in_for(&request, hold, move |asked| {
                unheard(own.try_send(asked), Unheard::Left);
            }));
            Startup::Run(request)
        }
        Some(Claim::Later) => {
            // The stand-ins first, so an app looking for the folder finds it from the start. Unbounded, and closed once
            // every stand-in has gone.
            let (heard_in, heard) = async_channel::unbounded();
            let standing = stand_in_for(&request, hold, move |asked| {
                unheard(heard_in.try_send(asked), Unheard::Left);
            });
            hand_over(name, request, patience, standing, heard)
        }
        // Windows refused the mutex or the window: run without the guarantee.
        None => Startup::Run(request),
    }
}

/// A later launch hands `request` to the copy that owns `name`, then each item an app asks of its folders (`heard`,
/// from the `standing` stand-ins) until every stand-in has gone. When that copy doesn't answer, at first or for an
/// item, this copy runs with a window of its own, which [`init`] gives what the stand-ins hear from then on.
fn hand_over(
    name: &str,
    request: Request,
    patience: Duration,
    standing: Vec<std::thread::JoinHandle<()>>,
    heard: async_channel::Receiver<Request>,
) -> Startup {
    // File Explorer already has what the app can't open (that was this launch's first step).
    let forwarded = Request {
        explorer: Vec::new(),
        ..request.clone()
    };
    if !forward(name, &forwarded, patience) {
        // The running copy didn't answer (hung, or on its way out): better a second window than nothing.
        *lock(&HEARD) = Some(heard);
        return Startup::Run(request);
    }
    // The folders are open there, and an item an app asked for follows them.
    while let Ok(asked) = heard.recv_blocking() {
        if !forward(name, &asked, patience) {
            // The running copy took the folders and then went or stopped answering, so this copy opens them itself
            // with the item the app asked for, as when that copy didn't answer at first.
            *lock(&HEARD) = Some(heard);
            return Startup::Run(with_asked(request, asked));
        }
    }
    for stand_in in standing {
        let _ = stand_in.join();
    }
    Startup::Exit
}

/// `request` with each item an app asked a stand-in to select (`asked`) put in the target of its folder, so that the
/// folder opens with it selected.
fn with_asked(mut request: Request, asked: Request) -> Request {
    for item in asked.reveal {
        match request.open.iter_mut().find(|target| target.path == item.path) {
            Some(target) => target.select = item.select,
            None => request.open.push(item),
        }
    }
    request
}

/// While `hold` lasts, each folder `request` opens waits among the shell's windows ([`shell_window`]) for an app's
/// "Show in folder" to say which item in it to select. Only when folders open in Glint, the only way such a request
/// reaches it, and only for folders on disk. What each heard asks for goes to `send` as a request: the item to select,
/// or the window to come forward (an empty request brings it).
fn stand_in_for(
    request: &Request,
    hold: Duration,
    send: impl Fn(Request) + Clone + Send + 'static,
) -> Vec<std::thread::JoinHandle<()>> {
    use glint_model::paths::{in_archive_path, is_folder_path};
    use shell_window::Heard;
    if hold.is_zero() || !glint_core::verbs::folders_open_here() {
        return Vec::new();
    }
    let on_disk = |path: &str| is_folder_path(path) && !in_archive_path(path) && !is_device_path(path);
    request
        .open
        .iter()
        .filter(|t| t.select.is_none() && on_disk(&t.path))
        .filter_map(|target| {
            let folder = target.path.clone();
            let send = send.clone();
            shell_window::stand_in(folder.clone(), hold, move |heard| {
                send(match heard {
                    Heard::Selected(item) => Request {
                        reveal: vec![Target {
                            path: folder.clone(),
                            select: Some(item),
                        }],
                        ..Request::default()
                    },
                    Heard::Activated => Request::default(),
                });
            })
        })
        .collect()
}

/// This copy's endpoint, kept for the life of the process once [`begin`] made it.
static INSTANCE: Mutex<Option<Endpoint>> = Mutex::new(None);

/// What the stand-ins of a launch that couldn't hand its folders over hear, kept from [`begin`] until [`init`] gives
/// it to this copy's window. Process-wide, as [`INSTANCE`] is, since `begin` runs before the app exists.
static HEARD: Mutex<Option<async_channel::Receiver<Request>>> = Mutex::new(None);

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

enum Claim {
    First(Endpoint),
    Later,
}

/// The session-wide mutex's name (`Local\` is per logon session, as a user's single copy should be).
fn mutex_name(name: &str) -> String {
    format!("Local\\Glint.SingleInstance.{name}")
}

/// The listener window's title, which a later launch finds it by.
fn window_title(name: &str) -> String {
    format!("Glint.Launch.{name}")
}

/// The window class of the listener (the title tells the endpoints apart).
const LISTENER_CLASS: &str = "GlintLaunchListener";
/// Identifies our `WM_COPYDATA` among anything else sent to the window ("GLNT" + 1).
const COPYDATA_ID: usize = 0x474C_4E54_0001;
/// The largest request accepted: far more folders than anyone passes on a command line.
const MAX_MESSAGE: usize = 1 << 20;
/// How long a later launch waits for the listener to take a request, unless its thread is hung.
const SEND_PATIENCE: Duration = Duration::from_secs(3);
/// Message: the listener stops, which its endpoint asks as it is dropped.
const STOP: AppMessage = AppMessage::app(0);

enum ListenerState {
    Starting,
    Ready(Poster),
    Failed,
}

struct ListenerSync {
    state: ListenerState,
    stop: bool,
}

/// The first copy's claim on its name: the mutex and the thread that owns the listener window.
struct Endpoint {
    /// Closed when the endpoint is dropped, after the listener thread has ended.
    _mutex: NamedMutex,
    sync: std::sync::Arc<(Mutex<ListenerSync>, std::sync::Condvar)>,
    thread: Option<std::thread::JoinHandle<()>>,
    incoming: async_channel::Receiver<Request>,
    /// Into `incoming` from this copy itself: what an app asks of the folders it was started with (`stand_in_for`).
    sender: async_channel::Sender<Request>,
}

#[cfg(test)]
impl Endpoint {
    fn wait_ready(&self) {
        let (lock, cv) = &*self.sync;
        let mut guard = lock.lock().unwrap_or_else(PoisonError::into_inner);
        while matches!(guard.state, ListenerState::Starting) {
            guard = cv.wait(guard).unwrap_or_else(PoisonError::into_inner);
        }
    }
}

impl Drop for Endpoint {
    fn drop(&mut self) {
        let listener = {
            let (lock, cv) = &*self.sync;
            let mut guard = lock.lock().unwrap_or_else(PoisonError::into_inner);
            guard.stop = true;
            while matches!(guard.state, ListenerState::Starting) {
                guard = cv.wait(guard).unwrap_or_else(PoisonError::into_inner);
            }
            match guard.state {
                ListenerState::Ready(listener) => Some(listener),
                ListenerState::Starting | ListenerState::Failed => None,
            }
        };
        if let Some(listener) = listener {
            // A listener whose window is gone has stopped already.
            let _ = listener.post(STOP, 0, 0);
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Takes the name: the first caller gets the endpoint, later ones (in this or another process) `Later`.
/// `None` when Windows refuses.
fn claim(name: &str) -> Option<Claim> {
    let mutex = NamedMutex::create(&mutex_name(name)).ok()?;
    if mutex.existed() {
        return Some(Claim::Later);
    }
    let (incoming_in, incoming) = async_channel::unbounded();
    let sync = std::sync::Arc::new((
        Mutex::new(ListenerSync {
            state: ListenerState::Starting,
            stop: false,
        }),
        std::sync::Condvar::new(),
    ));
    let sync_for_thread = sync.clone();
    let title = window_title(name);
    let sender = incoming_in.clone();
    // Ownership is already claimed by `CreateMutexW`; don't block the main thread waiting for the listener window to
    // be made (later launches look for it for `FORWARD_PATIENCE`).
    if let Ok(thread) = std::thread::Builder::new()
        .name("glint-launch".into())
        .spawn(move || listen(&title, incoming_in, &sync_for_thread))
    {
        Some(Claim::First(Endpoint {
            _mutex: mutex,
            sync,
            thread: Some(thread),
            incoming,
            sender,
        }))
    } else {
        None
    }
}

thread_local! {
    /// Where the listener window on this thread puts the requests it takes. Each listener has a thread of its own.
    static SINK: RefCell<Option<async_channel::Sender<Request>>> = const { RefCell::new(None) };
}

/// The listener thread: makes the window, publishes it via `sync`, then runs its message loop until the endpoint stops
/// it or the window is destroyed.
fn listen(
    title: &str,
    sink: async_channel::Sender<Request>,
    sync: &std::sync::Arc<(Mutex<ListenerSync>, std::sync::Condvar)>,
) {
    let Ok(window) = MessageWindow::message_only::<Listener>(LISTENER_CLASS, title) else {
        let (lock, cv) = &**sync;
        let mut guard = lock.lock().unwrap_or_else(PoisonError::into_inner);
        guard.state = ListenerState::Failed;
        cv.notify_all();
        return;
    };
    SINK.with(|slot| *slot.borrow_mut() = Some(sink));
    let stopped_early = {
        let (lock, cv) = &**sync;
        let mut guard = lock.lock().unwrap_or_else(PoisonError::into_inner);
        guard.state = ListenerState::Ready(window.poster());
        cv.notify_all();
        guard.stop
    };
    if !stopped_early {
        message::run();
    }
    drop(window);
    SINK.with(|slot| slot.borrow_mut().take());
}

/// The listener window's procedure: a later launch hands over what it was started with in a `WM_COPYDATA`, and
/// [`STOP`] or the window's end ends its thread's message loop.
struct Listener;

impl Procedure for Listener {
    fn handle(_: Hwnd, message: AppMessage, _: usize, _: isize) -> Option<isize> {
        (message == STOP).then(|| {
            message::quit();
            0
        })
    }

    fn copied(_: Hwnd, kind: usize, data: &[u8]) -> bool {
        accept(kind, data)
    }

    fn destroyed(_: Hwnd) {
        message::quit();
    }
}

/// Decodes what a later launch copied to the listener window into this thread's channel. False when it isn't ours or
/// doesn't parse, which is the answer the sender gets.
fn accept(kind: usize, data: &[u8]) -> bool {
    if kind != COPYDATA_ID || data.len() > MAX_MESSAGE {
        return false;
    }
    let Ok(request) = serde_json::from_slice::<Request>(data) else {
        return false;
    };
    SINK.with(|sink| {
        sink.borrow()
            .as_ref()
            .is_some_and(|sink| sink.try_send(request).is_ok())
    })
}

/// Sends `payload` to the listener `window` as `id`: true once it took it.
fn send_copydata(window: Hwnd, id: usize, payload: &[u8]) -> bool {
    message::send_copied(window, id, payload, SEND_PATIENCE).is_ok_and(|answer| answer == 1)
}

/// Finds the listener window of the copy that owns `name`.
fn find_listener(name: &str) -> Option<Hwnd> {
    message::find_message_only(LISTENER_CLASS, &window_title(name))
}

/// Hands `request` to the copy that owns `name`, waiting up to `patience` for its window to appear (it
/// may still be starting). True once that copy has taken it.
fn forward(name: &str, request: &Request, patience: Duration) -> bool {
    let Ok(payload) = serde_json::to_vec(request) else {
        return false;
    };
    if payload.len() > MAX_MESSAGE {
        return false;
    }
    let deadline = Instant::now() + patience;
    loop {
        if let Some(window) = find_listener(name) {
            // The running copy may bring its window forward for this launch.
            allow_to_front(window.process_id());
            if send_copydata(window, COPYDATA_ID, &payload) {
                return true;
            }
        }
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(40));
    }
}

/// What a later launch asked of the running copy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LaunchEvent {
    /// Open these folders, each in a tab, selecting the file when one is given. The window has already been brought
    /// forward.
    Open {
        /// The folders, in order.
        folders: Vec<Target>,
        /// The window was in the tray until then.
        from_tray: bool,
    },
    /// The taskbar's Quick search task: summon quick search (the window is not brought forward).
    QuickSearch,
    /// A secondary window asked for Settings (`open-settings`): open them here, at the section when one is named.
    /// The window has already been brought forward.
    Settings {
        /// The section to scroll to, or `None` for the top.
        section: Option<String>,
    },
    /// Select each target's item in the tab showing its folder, which a launch opened just before: what an app's "Show
    /// in folder" asked for (`shell_window`). The window has already been brought forward.
    Reveal(Vec<Target>),
}

/// The entity [`LaunchEvent`]s are emitted from. It holds nothing: it exists to be subscribed to.
pub struct LaunchEvents;

impl EventEmitter<LaunchEvent> for LaunchEvents {}

/// Keeps the [`LaunchEvents`] entity alive for as long as the app runs.
struct LaunchHub {
    _events: Entity<LaunchEvents>,
}

impl Global for LaunchHub {}

/// Starts delivering later launches' requests as [`LaunchEvent`]s. Requests that arrived since [`begin`]
/// are delivered first. Call after the main window exists (and [`set_main_window`]), then subscribe:
///
/// ```ignore
/// let hub = launch::init(cx);
/// cx.subscribe(&hub, |workspace, _, event: &launch::LaunchEvent, cx| match event { ... }).detach();
/// ```
///
/// Returns the entity, which lives as long as the app. Without a running listener (this copy didn't win the
/// name, or [`begin`] wasn't called) the entity emits only what an app asks of the folders this copy opened when the
/// running one didn't take them.
pub fn init(cx: &mut App) -> Entity<LaunchEvents> {
    let events = cx.new(|_| LaunchEvents);
    cx.set_global(LaunchHub {
        _events: events.clone(),
    });
    let own = lock(&INSTANCE).as_ref().map(|endpoint| endpoint.incoming.clone());
    let incoming = own.or_else(|| lock(&HEARD).take());
    if let Some(incoming) = incoming {
        let sink = events.clone();
        cx.spawn(async move |cx| {
            while let Ok(request) = incoming.recv().await {
                // Outside any update: ShowWindow and SetForegroundWindow send GPUI's window procedure messages
                // at once, and its handlers need the app, which an update holds.
                let from_tray = main_window().is_some_and(|window| !window.is_visible());
                if !request.quick_search {
                    bring_to_front();
                }
                sink.update(cx, |_, cx| deliver(request, from_tray, cx));
            }
        })
        .detach();
    }
    events
}

/// Whether a later launch has asked something of this copy that [`init`] hasn't given anybody yet.
#[must_use]
pub fn is_called() -> bool {
    lock(&INSTANCE)
        .as_ref()
        .is_some_and(|endpoint| !endpoint.incoming.is_empty())
}

/// Win+E opens This PC here where Windows itself no longer lets it ([`glint_core::win_e`]), as a later launch asking
/// for it would. Call after [`init`], in the main instance.
pub fn hear_win_e() {
    let Some(sender) = lock(&INSTANCE).as_ref().map(|endpoint| endpoint.sender.clone()) else {
        return;
    };
    // The channel is unbounded, so a send fails only as Glint quits.
    glint_core::win_e::listen(move || unheard(sender.try_send(this_pc()), Unheard::Left));
}

/// What a launch with `this-pc:` asks for.
fn this_pc() -> Request {
    Request {
        open: resolve_virtual_location("this-pc:").into_iter().collect(),
        ..Request::default()
    }
}

/// What a second launch does on the UI thread: quick search, or the window forward and the folders. `from_tray` tells
/// where the window was.
fn deliver(request: Request, from_tray: bool, cx: &mut Context<LaunchEvents>) {
    if request.quick_search {
        cx.emit(LaunchEvent::QuickSearch);
        return;
    }
    // The window came forward before this update (see `init`).
    if !request.open.is_empty() {
        cx.emit(LaunchEvent::Open {
            folders: request.open,
            from_tray,
        });
    }
    if !request.reveal.is_empty() {
        cx.emit(LaunchEvent::Reveal(request.reveal));
    }
    if let Some(ask) = request.settings {
        cx.emit(LaunchEvent::Settings { section: ask.section });
    }
}

#[cfg(test)]
#[expect(clippy::disallowed_methods, reason = "tests check their own paths as text")]
mod tests {
    use super::*;
    use crate::explorer::fake::path_with_unit;
    use glint_model::location::Location;
    use glint_win::shell::device::stage::StagedDevice;
    use std::fs;
    use std::io::{self, BufRead, BufReader, Read, Write};
    use std::process::{Child, Command, Stdio};
    use std::sync::mpsc;

    /// Two copies of one name are one Glint: the later one hands its folders to the first.
    #[test]
    fn a_portable_copy_is_an_instance_of_its_own() {
        let other = instance_name();
        let _pretended = glint_core::portable::testing::as_portable(r"E:\Glint");
        assert_eq!(Some(instance_name()), glint_core::portable::name());
        assert_ne!(instance_name(), other);
    }

    /// A folder of the test's own: tests run in parallel, and each deletes its folder when done.
    fn scratch(test: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("glint-launch-{}-{test}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("sub folder")).unwrap();
        fs::write(dir.join("sub folder").join("notes.txt"), "hi").unwrap();
        dir
    }

    fn open(path: &Path) -> Target {
        Target {
            path: path.to_string_lossy().into_owned(),
            select: None,
        }
    }

    #[test]
    fn folders_files_and_drives() {
        let dir = scratch("folders");
        let sub = dir.join("sub folder");
        let file = sub.join("notes.txt");
        let parse = |args: &[&str]| Request::parse(args.iter().map(ToString::to_string), &dir);

        assert_eq!(parse(&[&sub.to_string_lossy()]).open, [open(&sub)]);
        // Relative to the folder the launch ran in, with any trailing separator dropped.
        assert_eq!(parse(&["sub folder\\"]).open, [open(&sub)]);
        assert_eq!(parse(&["."]).open, [open(&dir)]);
        // A file opens its folder with it selected.
        let request = parse(&[&file.to_string_lossy()]);
        assert_eq!(
            request.open,
            [Target {
                path: sub.to_string_lossy().into_owned(),
                select: Some(file.to_string_lossy().into_owned())
            }]
        );
        // "C:\" in quotes arrives as C:" (and "C:" alone means the drive).
        let drive = std::env::var("SystemDrive").unwrap();
        assert_eq!(
            parse(&[&format!("{drive}\"")]).open,
            [Target {
                path: format!("{drive}\\"),
                select: None
            }]
        );
        assert_eq!(
            parse(&[&drive]).open,
            [Target {
                path: format!("{drive}\\"),
                select: None
            }]
        );
        // Options are left out.
        assert_eq!(parse(&["--flag", "-x", ""]), Request::default());
        // So are the links of 0.15 to 0.18, which would otherwise go to File Explorer.
        assert_eq!(
            parse(&["glint://open?vol=1&id=2", "\"GLINT://open\""]),
            Request::default()
        );
        let _ = fs::remove_dir_all(&dir);
    }

    /// A folder whose name's 8th byte falls inside a character (相 is bytes 6..9 of 公司相关). Opening one used to
    /// panic (issue #12).
    #[test]
    fn folders_named_in_wide_characters() {
        let dir = scratch("wide");
        let folder = dir.join("公司相关");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("文档.txt"), "hi").unwrap();
        let parse = |args: &[&str]| Request::parse(args.iter().map(ToString::to_string), &dir);
        assert_eq!(parse(&["公司相关"]).open, [open(&folder)]);
        assert_eq!(
            parse(&[r"公司相关\文档.txt"]).open,
            [Target {
                path: folder.to_string_lossy().into_owned(),
                select: Some(folder.join("文档.txt").to_string_lossy().into_owned())
            }]
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn what_is_on_a_phone_opens_as_file_explorer_writes_it_and_as_glint_does() {
        let dir = scratch("phone");
        let camera = dir.join(r"Internal\DCIM");
        fs::create_dir_all(&camera).unwrap();
        fs::write(camera.join("a.jpg"), "").unwrap();
        let phone = StagedDevice::plug_in("Launched", &dir);
        let parse = |arg: &str| Request::parse([arg.to_string()], Path::new("C:\\"));
        let on = |inside: &str| phone.path().join(inside).into_os_string().into_string().unwrap();
        let folder = Target {
            path: on(r"Internal\DCIM"),
            select: None,
        };
        let photo = Target {
            path: on(r"Internal\DCIM"),
            select: Some(on(r"Internal\DCIM\a.jpg")),
        };
        let itself = Target {
            path: phone.path().into_os_string().into_string().unwrap(),
            select: None,
        };
        for (arg, target) in [
            (r"This PC\Launched\Internal\DCIM", &folder),
            (r"shell:Devices\Launched\Internal\DCIM\", &folder),
            (r"This PC\Launched\Internal\DCIM\a.jpg", &photo),
            (r#"/select,"This PC\Launched\Internal\DCIM\a.jpg""#, &photo),
            (r#"/select,"This PC\Launched""#, &itself),
        ] {
            assert_eq!(parse(arg).open, std::slice::from_ref(target), "{arg}");
        }
        for gone in [r"This PC\Nobody's\DCIM", r"This PC\Launched\Internal\Music"] {
            assert_eq!(parse(gone).explorer, [gone], "{gone}");
        }
        drop(phone);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn what_the_app_cannot_open_goes_to_file_explorer() {
        let dir = scratch("explorer");
        let sub = dir.join("sub folder");
        let file = sub.join("notes.txt");
        let parse = |arg: &str| Request::parse([arg.to_string()], &dir);
        for place in [
            "shell:::{26EE0668-A00A-44D7-9371-BEB064C98683}",
            "SHELL:Libraries",
            "search-ms:query=report",
        ] {
            assert_eq!(
                parse(place),
                Request {
                    explorer: vec![place.to_string()],
                    ..Request::default()
                },
                "{place}"
            );
        }
        // Virtual shell places that Glint owns directly (This PC, Recycle Bin, Known Folders, file:// URLs, /select).
        assert_eq!(
            parse("::{20D04FE0-3AEA-1069-A2D8-08002B30309D}").open,
            [Target {
                path: String::new(),
                select: None
            }]
        );
        assert_eq!(
            parse("this-pc:").open,
            [Target {
                path: String::new(),
                select: None
            }]
        );
        assert_eq!(
            parse("::{645FF040-5081-101B-9F08-00AA002F954E}").open,
            [Target {
                path: "shell:RecycleBinFolder".into(),
                select: None
            }]
        );
        assert_eq!(
            parse("shell:RecycleBinFolder").open,
            [Target {
                path: "shell:RecycleBinFolder".into(),
                select: None
            }]
        );
        assert_ne!(parse("shell:Downloads").open, []);
        assert_eq!(
            parse("file:///C:/Windows").open,
            [Target {
                path: r"C:\Windows".into(),
                select: None
            }]
        );
        assert_eq!(
            parse(&format!(r#"/select,"{}""#, file.display())).open,
            [Target {
                path: sub.to_string_lossy().into_owned(),
                select: Some(file.to_string_lossy().into_owned())
            }]
        );
        // Missing: File Explorer says so, as it would have.
        let missing = dir.join("missing");
        assert_eq!(parse("missing").explorer, [missing.to_string_lossy().into_owned()]);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn folders_windows_keeps_the_user_out_of_open_here() {
        // Where Windows has one: its tab says why it can't be listed, and offers to get access.
        let denied = r"C:\System Volume Information";
        if Path::new(denied).exists() && fs::read_dir(denied).is_err() {
            assert_eq!(
                Request::parse([denied.to_string()], Path::new("C:\\")).open,
                [Target {
                    path: denied.into(),
                    select: None
                }]
            );
        }
    }

    #[test]
    fn win_e_asks_for_what_its_entry_in_the_registry_does() {
        assert_eq!(this_pc(), Request::parse(["this-pc:".to_owned()], Path::new(r"C:\")));
        assert_eq!(this_pc().open.len(), 1);
    }

    #[test]
    fn shell_locations() {
        assert!(is_shell_location("::{20D04FE0-3AEA-1069-A2D8-08002B30309D}"));
        assert!(is_shell_location("shell:Downloads"));
        assert!(is_shell_location("ms-settings:storagesense"));
        assert!(!is_shell_location(r"C:\Windows"));
        assert!(!is_shell_location("C:"));
        assert!(!is_shell_location(r"\\server\share"));
        assert!(!is_shell_location(r"\\?\C:\Windows"));
        assert!(!is_shell_location(r"relative\path"));
    }

    #[test]
    fn file_urls_become_paths() {
        assert_eq!(
            file_url_to_path("file:///C:/My%20Files/a.txt").as_deref(),
            Some(r"C:\My Files\a.txt")
        );
        assert_eq!(file_url_to_path("file://localhost/D:/x").as_deref(), Some(r"D:\x"));
        assert_eq!(
            file_url_to_path("file://server/share/x%2Fy").as_deref(),
            Some(r"\\server\share\x\y")
        );
        assert_eq!(file_url_to_path("file:///C:/a?x=1#top").as_deref(), Some(r"C:\a"));
        // Not a drive path, and a bad escape stays as written.
        assert_eq!(file_url_to_path("file:///etc/passwd"), None);
    }

    #[test]
    fn a_typed_place_is_the_folder_windows_has_for_it() {
        let same = |typed: &str, folder: &str| {
            let path = typed_path(typed).unwrap_or_else(|| panic!("{typed} is a place"));
            assert!(path.eq_ignore_ascii_case(folder), "{typed}: {path}");
        };
        let windows = std::env::var("SystemRoot").unwrap();
        same("shell:windows", &windows);
        // One that only Windows knows by this name.
        same("Shell:System", &format!(r"{windows}\System32"));
        same("\"file:///C:/a%20b\"", r"C:\a b");
        same("shell:MyComputerFolder", "");
        for typed in [r"C:\x", "Acme", "shell:no such place", "https://example.com"] {
            assert_eq!(typed_path(typed), None, "{typed}");
        }
    }

    #[test]
    fn only_what_does_not_say_where_it_leads_is_read_from_a_folder() {
        for whole in [
            r"C:\x",
            "C:",
            r"\\nas",
            r"\\nas\photos",
            "~",
            r"~\x",
            "%TEMP%",
            "file:///C:/x",
            "shell:x",
            r"This PC\Pixel 8",
        ] {
            assert!(says_where(whole), "{whole}");
        }
        for part in ["Acme", "..", r"\Windows", "~$notes.docx", r"2025\Acme"] {
            assert!(!says_where(part), "{part}");
        }
    }

    #[test]
    fn flags_are_read_and_never_opened() {
        let cwd = Path::new("C:\\");
        let request = Request::parse(["--tray".to_string(), "--Quick-Search".to_string()], cwd);
        assert!(request.tray && request.quick_search && request.open.is_empty() && request.explorer.is_empty());
        assert!(asks_for_quick_search(["a", " --QUICK-SEARCH "].into_iter()));
        assert!(!asks_for_quick_search(["a", "--tray"].into_iter()));
        assert!(!Request::parse(Vec::new(), cwd).tray);
    }

    fn unique(test: &str) -> String {
        format!("test-{}-{test}", std::process::id())
    }

    /// The name `running_copy` starts under, set by the test that starts it.
    const NAME: &str = "GLINT_TEST_RUNNING_COPY";
    /// What it prints once its window is there. The test runner prints its own text first, on the same line.
    const LISTENS: &str = "the copy listens";

    /// A child process that is the first copy under its name until its stdin closes, and prints each request it takes
    /// as a line of JSON. Does nothing when run as a test.
    #[test]
    #[ignore = "the process another test starts"]
    fn running_copy() {
        let Ok(name) = std::env::var(NAME) else { return };
        let request = Request::default();
        assert_eq!(
            begin_with(&name, request.clone(), Duration::ZERO, Duration::ZERO),
            Startup::Run(request)
        );
        let endpoint = lock(&INSTANCE).take().expect("the first copy keeps its endpoint");
        endpoint.wait_ready();
        // Written directly, because the test runner captures `println!`.
        writeln!(io::stdout(), "{LISTENS}").unwrap();
        let incoming = endpoint.incoming.clone();
        let taking = std::thread::spawn(move || {
            while let Ok(request) = incoming.recv_blocking() {
                writeln!(io::stdout(), "{}", serde_json::to_string(&request).unwrap()).unwrap();
            }
        });
        let _ = io::stdin().read_to_end(&mut Vec::new());
        drop(endpoint);
        taking.join().unwrap();
    }

    /// A running copy in a process of its own, as the app's copies are: a launch can't be handed to a window of the
    /// process it comes from ([`message::send_copied`]).
    struct RunningCopy {
        process: Child,
        taken: mpsc::Receiver<Request>,
    }

    impl RunningCopy {
        /// Starts the first copy under `name`, and returns once it listens.
        fn start(name: &str) -> Self {
            let mut process = Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "--ignored", "platform::launch::tests::running_copy"])
                .env(NAME, name)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .unwrap();
            let mut lines = BufReader::new(process.stdout.take().unwrap())
                .lines()
                .map_while(Result::ok);
            // Ends when the copy says it listens, or when its process exits. There is no time limit, because a slow
            // machine can take many seconds to start a process.
            let listens = lines.any(|line| line.contains(LISTENS));
            assert!(listens, "the process is no running copy named {name}");
            let (take, taken) = mpsc::channel();
            // What else the test runner prints is no JSON.
            std::thread::spawn(move || {
                for request in lines.filter_map(|line| serde_json::from_str(&line).ok()) {
                    let _ = take.send(request);
                }
            });
            Self { process, taken }
        }

        /// Waits for the next request it takes, for up to five seconds.
        fn next(&self) -> Option<Request> {
            self.taken.recv_timeout(Duration::from_secs(5)).ok()
        }
    }

    impl Drop for RunningCopy {
        fn drop(&mut self) {
            // `wait` closes the process's stdin, which ends it.
            let _ = self.process.wait();
        }
    }

    #[test]
    fn a_later_launch_reaches_the_first_one_and_the_name_frees_up() {
        let name = unique("roundtrip");
        let first = RunningCopy::start(&name);
        assert!(matches!(claim(&name), Some(Claim::Later)), "a second claim must lose");

        let request = Request {
            open: vec![
                Target {
                    path: r"C:\Users\Test\Documents".into(),
                    select: None,
                },
                Target {
                    path: r"C:\Windows".into(),
                    select: Some(r"C:\Windows\notepad.exe".into()),
                },
                Target {
                    path: "C:\\Users\\\u{645}\u{631}\u{62d}\u{628}\u{627}".into(),
                    select: None,
                },
            ],
            quick_search: true,
            reveal: vec![Target {
                path: r"C:\Users\Test\Documents".into(),
                select: Some(r"C:\Users\Test\Documents\公司相关.txt".into()),
            }],
            ..Request::default()
        };
        assert!(forward(&name, &request, Duration::from_secs(2)));
        assert_eq!(first.next().as_ref(), Some(&request));
        // Requests keep their order.
        for n in 0..3 {
            let numbered = Request {
                open: vec![Target {
                    path: format!("C:\\n{n}"),
                    select: None,
                }],
                ..Request::default()
            };
            assert!(forward(&name, &numbered, Duration::from_secs(2)));
        }
        let got: Vec<_> = (0..3)
            .filter_map(|_| first.next())
            .map(|r| r.open[0].path.clone())
            .collect();
        assert_eq!(got, ["C:\\n0", "C:\\n1", "C:\\n2"]);

        // Nobody listens under another name: forwarding gives up when its patience runs out.
        let started = Instant::now();
        assert!(!forward(&unique("nobody"), &request, Duration::from_millis(150)));
        assert!(started.elapsed() < Duration::from_secs(2));

        // When the first copy ends, the name is free again, and so it is when an endpoint of this process is dropped.
        drop(first);
        let Some(Claim::First(here)) = claim(&name) else {
            panic!("the name is still taken")
        };
        drop(here);
        assert!(matches!(claim(&name), Some(Claim::First(_))));
    }

    /// Held by the tests that set [`INSTANCE`] or [`HEARD`], which `init` reads. Process-wide, as tests run at once on
    /// threads of this process.
    static ENDPOINTS: Mutex<()> = Mutex::new(());

    #[test]
    fn begin_forwards_a_later_launch_and_exits() {
        let _endpoints = lock(&ENDPOINTS);
        let name = unique("begin");
        let request = Request {
            open: vec![Target {
                path: r"C:\Windows".into(),
                select: None,
            }],
            ..Request::default()
        };
        // The first copy runs and keeps the endpoint (`running_copy` checks it).
        let first = RunningCopy::start(&name);
        // A later one is forwarded (without what it already gave File Explorer) and ends.
        let with_explorer = Request {
            explorer: vec!["shell:Libraries".into()],
            ..request.clone()
        };
        assert_eq!(
            begin_with(&name, with_explorer, Duration::from_secs(2), Duration::ZERO),
            Startup::Exit
        );
        assert_eq!(first.next(), Some(request));
    }

    /// When the running copy doesn't take a launch's folders, this copy opens them itself, and an item an app asks of
    /// them afterwards reaches its window. The stand-ins went on listening, and what they heard was lost.
    #[gpui_kit::test]
    fn an_item_asked_for_after_a_hand_over_that_failed_reaches_this_copys_window(cx: &mut gpui_kit::TestAppContext) {
        let _endpoints = lock(&ENDPOINTS);
        let folder = Target {
            path: r"C:\Work".into(),
            select: None,
        };
        let request = Request {
            open: vec![folder.clone()],
            ..Request::default()
        };
        let (heard_in, heard) = async_channel::unbounded();
        let startup = hand_over(
            &unique("gone"),
            request.clone(),
            Duration::from_millis(150),
            Vec::new(),
            heard,
        );
        assert_eq!(startup, Startup::Run(request));
        // What a stand-in hears once this copy runs: an app's "Show in folder".
        let item = Target {
            path: folder.path,
            select: Some(r"C:\Work\a.txt".into()),
        };
        let asked = Request {
            reveal: vec![item.clone()],
            ..Request::default()
        };
        assert!(
            heard_in.try_send(asked).is_ok(),
            "what the stand-ins hear is still listened to"
        );
        let events = std::rc::Rc::new(RefCell::new(Vec::new()));
        cx.update(|cx| {
            let hub = init(cx);
            let seen = events.clone();
            cx.subscribe(&hub, move |_, event: &LaunchEvent, _| {
                seen.borrow_mut().push(event.clone());
            })
            .detach();
        });
        cx.run_until_parked();
        assert_eq!(events.borrow().as_slice(), [LaunchEvent::Reveal(vec![item])]);
        drop(heard_in);
        *lock(&HEARD) = None;
    }

    /// When the running copy takes a launch's folders and then goes, an item an app asks of them afterwards opens
    /// here, in its folder, and what the stand-ins hear next reaches this copy's window. The item was dropped.
    #[test]
    fn an_item_asked_for_after_the_running_copy_went_opens_here() {
        let _endpoints = lock(&ENDPOINTS);
        let name = unique("went");
        let running = RunningCopy::start(&name);
        let folder = Target {
            path: r"C:\Work".into(),
            select: None,
        };
        let request = Request {
            open: vec![folder.clone()],
            ..Request::default()
        };
        let (heard_in, heard) = async_channel::unbounded();
        let (started, startup) = mpsc::channel();
        {
            let (name, request) = (name.clone(), request.clone());
            std::thread::spawn(move || {
                let _ = started.send(hand_over(&name, request, Duration::from_millis(150), Vec::new(), heard));
            });
        }
        assert_eq!(running.next(), Some(request), "the running copy takes the folders");
        drop(running);
        let item = Target {
            path: folder.path,
            select: Some(r"C:\Work\a.txt".into()),
        };
        let asked = Request {
            reveal: vec![item.clone()],
            ..Request::default()
        };
        assert!(heard_in.try_send(asked).is_ok());
        assert_eq!(
            startup.recv_timeout(Duration::from_secs(10)),
            Ok(Startup::Run(Request {
                open: vec![item],
                ..Request::default()
            })),
            "this copy runs, with the item in its folder"
        );
        assert!(
            heard_in.try_send(Request::default()).is_ok(),
            "what the stand-ins hear is still listened to"
        );
        assert_eq!(
            lock(&HEARD).take().map(|heard| heard.try_recv()),
            Some(Ok(Request::default()))
        );
    }

    #[test]
    fn garbage_sent_to_the_listener_is_refused() {
        let name = unique("garbage");
        let first = RunningCopy::start(&name);
        let window = find_listener(&name).expect("the window of a copy that listens");
        assert!(!send_copydata(window, COPYDATA_ID, b"not json"));
        assert!(!send_copydata(window, COPYDATA_ID + 1, b"{}"));
        assert!(
            send_copydata(window, COPYDATA_ID, b"{}"),
            "an empty request is a valid plain relaunch"
        );
        assert_eq!(first.next(), Some(Request::default()));
    }

    #[test]
    fn a_window_command_line_starts_a_secondary_window_that_takes_no_name_and_gives_nothing_to_file_explorer() {
        let args = |list: &[&str]| list.iter().map(OsString::from).collect::<Vec<_>>();
        let (window, startup) = secondary_startup(args(&["--window", r"C:\Work", "--at", "5,6", "--main", "77"]))
            .expect("a good line")
            .expect("a window");
        assert_eq!(window.folder, Location::from_path(r"C:\Work"));
        assert_eq!(window.main, Some(77));
        // No part of a launch is in the request: the start-up opens the window's folder from the window.
        assert_eq!(startup, Startup::Run(Request::default()));
        // A folder whose name isn't valid Unicode is read whole.
        let odd = path_with_unit(r"C:\Work\a", 0xDC00, "");
        let (window, _) = secondary_startup(vec!["--window".into(), odd.clone().into_os_string()])
            .expect("a good line")
            .expect("a window");
        assert_eq!(window.folder, Location::from_path(odd));
        // A plain start is not one, and a bad line is refused rather than run as a plain start.
        assert!(secondary_startup(args(&[r"C:\Work"])).expect("fine").is_none());
        assert!(secondary_startup(args(&["--at", "1,2"])).is_err());
        assert!(secondary_startup(args(&["--window", r"C:\Work", "--tray"])).is_err());
    }

    #[test]
    fn a_secondary_windows_settings_request_reaches_the_main_instance_with_its_section() {
        let name = unique("settings");
        let main = RunningCopy::start(&name);
        assert!(ask_main_for_settings_with(&name, Some("about"), Duration::from_secs(2)));
        assert_eq!(
            main.next(),
            Some(Request {
                settings: Some(SettingsAsk {
                    section: Some("about".into())
                }),
                ..Request::default()
            })
        );
        assert!(ask_main_for_settings_with(&name, None, Duration::from_secs(2)));
        let plain = main.next().expect("the second request");
        assert_eq!(plain.settings, Some(SettingsAsk { section: None }));
        // It is Settings and nothing else: no folder, no quick search.
        assert!(plain.open.is_empty() && !plain.quick_search && plain.explorer.is_empty());
        // With no main instance listening it gives up and says so.
        assert!(!ask_main_for_settings_with(
            &unique("nobody-home"),
            None,
            Duration::from_millis(150)
        ));
    }

    #[gpui_kit::test]
    fn the_main_instance_answers_a_settings_request_with_an_event_after_its_folders(cx: &mut gpui_kit::TestAppContext) {
        let events = std::rc::Rc::new(RefCell::new(Vec::new()));
        let hub = cx.update(|cx| cx.new(|_| LaunchEvents));
        cx.update(|cx| {
            let seen = events.clone();
            cx.subscribe(&hub, move |_, event: &LaunchEvent, _| {
                seen.borrow_mut().push(event.clone());
            })
            .detach();
            hub.update(cx, |_, cx| {
                deliver(
                    Request {
                        open: vec![Target {
                            path: r"C:\Work".into(),
                            select: None,
                        }],
                        settings: Some(SettingsAsk {
                            section: Some("about".into()),
                        }),
                        ..Request::default()
                    },
                    true,
                    cx,
                );
            });
        });
        assert_eq!(
            events.borrow().as_slice(),
            [
                LaunchEvent::Open {
                    folders: vec![Target {
                        path: r"C:\Work".into(),
                        select: None
                    }],
                    from_tray: true
                },
                LaunchEvent::Settings {
                    section: Some("about".into())
                },
            ]
        );
    }

    /// What an app's "Show in folder" asked for (#13) arrives as its own event, after the folders of the same request;
    /// an empty request (the stand-in brought forward) brings the window and emits nothing.
    #[gpui_kit::test]
    fn an_item_asked_for_arrives_as_a_reveal_after_its_folder(cx: &mut gpui_kit::TestAppContext) {
        let events = std::rc::Rc::new(RefCell::new(Vec::new()));
        let hub = cx.update(|cx| cx.new(|_| LaunchEvents));
        let folder = Target {
            path: r"\\nas\share\公司相关".into(),
            select: None,
        };
        let item = Target {
            path: r"\\nas\share\公司相关".into(),
            select: Some(r"\\nas\share\公司相关\文档.txt".into()),
        };
        cx.update(|cx| {
            let seen = events.clone();
            cx.subscribe(&hub, move |_, event: &LaunchEvent, _| {
                seen.borrow_mut().push(event.clone());
            })
            .detach();
            hub.update(cx, |_, cx| {
                deliver(
                    Request {
                        open: vec![folder.clone()],
                        reveal: vec![item.clone()],
                        ..Request::default()
                    },
                    false,
                    cx,
                );
                deliver(Request::default(), false, cx);
            });
        });
        assert_eq!(
            events.borrow().as_slice(),
            [
                LaunchEvent::Open {
                    folders: vec![folder],
                    from_tray: false
                },
                LaunchEvent::Reveal(vec![item])
            ]
        );
    }
}
