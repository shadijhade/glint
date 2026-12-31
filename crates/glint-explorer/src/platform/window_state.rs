//! The main window's place, and the taskbar's Jump List, progress bar and thumbnail buttons.
//!
//! The place is kept in `window.json` in Glint's local data folder, where versions before 0.10 kept it too, and is put
//! back before the window first shows. [`on_screen`] moves a place that no monitor shows onto one.
//!
//! Secondary windows (`platform::secondary`) keep none of this, and [`place_secondary`] puts one where its command line
//! says. Snap layouts need nothing here, as GPUI answers `WM_NCHITTEST` with `HTMAXBUTTON` over the kit's maximize
//! button.

use crate::t;
use glint_core::fsx::{Unreported, unreported};
use glint_model::english;
use glint_win::window::{Hwnd, Show};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

/// The window's place when it isn't maximized or minimized (in workspace coordinates, as Windows' own "normal position",
/// which only Get/SetWindowPlacement read), and whether it was maximized. This is the shape of `window.json`; versions
/// before 0.10 wrote the same fields.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placement {
    /// Left edge.
    pub left: i32,
    /// Top edge.
    pub top: i32,
    /// Right edge.
    pub right: i32,
    /// Bottom edge.
    pub bottom: i32,
    /// It was maximized when put away: it is again as it first shows.
    pub maximized: bool,
}

impl Placement {
    /// A kept place is used only if it has an area: a damaged or hand-edited file is passed over.
    fn is_usable(&self) -> bool {
        self.right > self.left && self.bottom > self.top
    }

    fn rect(&self) -> Rect {
        Rect {
            left: self.left,
            top: self.top,
            right: self.right,
            bottom: self.bottom,
        }
    }
}

pub use glint_win::window::Rect;

/// How much of `rect` lies inside `other`, as (width, height); zero where they don't overlap.
fn overlap(rect: &Rect, other: &Rect) -> (i64, i64) {
    let w = i64::from(rect.right.min(other.right)) - i64::from(rect.left.max(other.left));
    let h = i64::from(rect.bottom.min(other.bottom)) - i64::from(rect.top.max(other.top));
    (w.max(0), h.max(0))
}

/// Squared distance between the centres, for picking the nearest monitor.
fn centre_distance(rect: &Rect, other: &Rect) -> i128 {
    let dx = i128::from(rect.left) + i128::from(rect.right) - i128::from(other.left) - i128::from(other.right);
    let dy = i128::from(rect.top) + i128::from(rect.bottom) - i128::from(other.top) - i128::from(other.bottom);
    dx * dx + dy * dy
}

/// How much of a restored window must be on some monitor to count as reachable: enough of its title bar to
/// grab (a window parked mostly off-screen by a monitor that went away is not).
const MIN_VISIBLE: (i64, i64) = (120, 48);

/// Where a first window of `size` goes in a screen's work area (left, top, right, bottom), when it's over 90%
/// of it either way: 85% of it, centered, as (x, y, width, height). None when it fits as it is.
#[must_use]
pub fn fitted((w, h): (i32, i32), (left, top, right, bottom): (i32, i32, i32, i32)) -> Option<(i32, i32, i32, i32)> {
    // i64 so a nonsense size can't overflow.
    let (w, h) = (i64::from(w), i64::from(h));
    let (room_w, room_h) = (i64::from(right) - i64::from(left), i64::from(bottom) - i64::from(top));
    if w * 10 <= room_w * 9 && h * 10 <= room_h * 9 {
        return None;
    }
    let (w, h) = (w.min(room_w * 85 / 100), h.min(room_h * 85 / 100));
    // Every value is within the work area's i32 range, so the conversions can't fail; the fallback is the edge.
    let to = |v: i64, edge: i32| i32::try_from(v).unwrap_or(edge);
    Some((
        to(i64::from(left) + (room_w - w) / 2, left),
        to(i64::from(top) + (room_h - h) / 2, top),
        to(w, right),
        to(h, bottom),
    ))
}

/// A kept place checked against the monitors there are now (`monitors` are work areas, the primary first).
/// A place that still shows a title bar's worth of window on some monitor is kept as it is; one that doesn't
/// (its monitor was unplugged, or the resolution dropped) is moved onto the nearest monitor, made no bigger
/// than it, and centred there. With no monitors known it is returned as it was.
#[must_use]
pub fn on_screen(saved: Rect, monitors: &[Rect]) -> Rect {
    if monitors.iter().any(|m| {
        let (w, h) = overlap(&saved, m);
        w >= MIN_VISIBLE.0.min(saved.width()) && h >= MIN_VISIBLE.1.min(saved.height())
    }) {
        return saved;
    }
    let Some(target) = monitors.iter().min_by_key(|m| centre_distance(&saved, m)) else {
        return saved;
    };
    let (w, h) = (saved.width().min(target.width()), saved.height().min(target.height()));
    let to = |v: i64, edge: i32| i32::try_from(v).unwrap_or(edge);
    let left = to(i64::from(target.left) + (target.width() - w) / 2, target.left);
    let top = to(i64::from(target.top) + (target.height() - h) / 2, target.top);
    Rect {
        left,
        top,
        right: to(i64::from(left) + w, target.right),
        bottom: to(i64::from(top) + h, target.bottom),
    }
}

/// Where a secondary window of `size` goes: its corner at `at` when given (moved onto a monitor if none shows
/// enough of it to grab), else centred in the first monitor's work area (the primary), made no bigger than it.
/// `monitors` are work areas, the primary first. With no monitors known, `at` as it was, or the origin.
#[must_use]
pub fn secondary_rect(size: (i32, i32), at: Option<(i32, i32)>, monitors: &[Rect]) -> Rect {
    let (w, h) = (i64::from(size.0.max(1)), i64::from(size.1.max(1)));
    let to = |v: i64| i32::try_from(v).unwrap_or(i32::MAX);
    let placed = |left: i32, top: i32, w: i64, h: i64| Rect {
        left,
        top,
        right: to(i64::from(left) + w),
        bottom: to(i64::from(top) + h),
    };
    match (at, monitors.first()) {
        (Some((x, y)), _) => on_screen(placed(x, y, w, h), monitors),
        (None, Some(primary)) => {
            let (w, h) = (w.min(primary.width()), h.min(primary.height()));
            let left = to(i64::from(primary.left) + (primary.width() - w) / 2);
            let top = to(i64::from(primary.top) + (primary.height() - h) / 2);
            placed(left, top, w, h)
        }
        (None, None) => placed(0, 0, w, h),
    }
}

/// What to do to the hidden window as it is set up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RestorePlan {
    /// Put the window's normal place here; show it maximized if the flag says so.
    Place {
        /// The place to set.
        rect: Rect,
        /// Maximize when it first shows.
        maximized: bool,
    },
    /// Nothing kept: fit the window as it is to the screen it opened on, if it is too big (see [`fitted`]).
    Fit,
}

/// Decides how to restore: the kept place when it is usable (moved onto a monitor that exists), else the
/// first-time fit.
pub fn plan_restore(saved: Option<Placement>, monitors: &[Rect]) -> RestorePlan {
    match saved.filter(Placement::is_usable) {
        Some(p) => RestorePlan::Place {
            rect: on_screen(p.rect(), monitors),
            maximized: p.maximized,
        },
        None => RestorePlan::Fit,
    }
}

/// Reads a kept place. A missing, damaged or empty file is None: the window opens as configured.
pub fn load(file: &Path) -> Option<Placement> {
    let bytes = std::fs::read(file).ok()?;
    serde_json::from_slice::<Placement>(&bytes)
        .ok()
        .filter(Placement::is_usable)
}

/// Keeps a place (best effort: a window that can't be remembered still works). Written beside the file first
/// and swapped in, so a crash mid-write never leaves a half file.
pub fn store(file: &Path, placement: &Placement) {
    let (Some(folder), Ok(json)) = (file.parent(), serde_json::to_vec(placement)) else {
        return;
    };
    unreported(std::fs::create_dir_all(folder), Unreported::NextStepReports);
    unreported(glint_core::write_whole(file, &json), Unreported::Cosmetic);
}

/// Where the place is kept: `window.json` in the local data folder.
#[must_use]
pub fn placement_file(data: &Path) -> PathBuf {
    data.join("window.json")
}

/// Glint's local data folder (`%LOCALAPPDATA%\com.shado.shadui-ripgrep`), from the app handle core uses.
#[must_use]
pub fn data_dir(app: &glint_core::host::AppHandle) -> Option<PathBuf> {
    app.path().app_local_data_dir().ok()
}

/// Where the place is kept, once `restore_window` has been told.
static FILE: OnceLock<PathBuf> = OnceLock::new();
/// The window was maximized when it was put away: it is again as it first shows.
static MAXIMIZE: AtomicBool = AtomicBool::new(false);

/// `restore_window` for a bare handle.
pub fn restore_hwnd(hwnd: Hwnd, data: &Path) {
    // A secondary window isn't put where the main window was.
    if crate::platform::secondary::is_secondary() {
        return;
    }
    let file = FILE.get_or_init(|| placement_file(data));
    restore(hwnd, load(file));
}

/// Puts a secondary window (hidden, as it opens) where its command line says, or centred, in the size it says
/// (the size it opened with when none) (see [`secondary_rect`]). Only the window's own place is set: nothing is
/// kept for next time.
pub fn place_secondary(window: Hwnd, size: Option<(i32, i32)>, at: Option<(i32, i32)>) {
    let size = size.or_else(|| {
        let rect = window.rect().ok()?;
        Some((
            rect.right.saturating_sub(rect.left),
            rect.bottom.saturating_sub(rect.top),
        ))
    });
    let Some(size) = size else { return };
    let rect = secondary_rect(size, at, &glint_win::window::monitors());
    restore(
        window,
        Some(Placement {
            left: rect.left,
            top: rect.top,
            right: rect.right,
            bottom: rect.bottom,
            maximized: false,
        }),
    );
}

/// `show_window` for a bare handle.
pub fn show_hwnd(hwnd: Hwnd) {
    let show = if MAXIMIZE.swap(false, Ordering::SeqCst) {
        Show::Maximized
    } else {
        Show::AsItWas
    };
    hwnd.show(show);
}

/// `save_window` for a bare handle (the quit path may only have the handle).
pub fn save_hwnd(hwnd: Hwnd) {
    // The place is the main window's to keep, in the Glint that has the data folder.
    if crate::platform::secondary::is_secondary() || glint_core::data_folder::held_elsewhere() {
        return;
    }
    let Some(file) = FILE.get() else { return };
    if let Some(placement) = placement(hwnd) {
        store(file, &placement);
    }
}

/// Puts `window`, which is hidden and not the main one, in a kept place of its own (moved onto a monitor that is there),
/// and says how it is to be shown. None where nothing is kept.
#[must_use]
pub fn put(window: Hwnd, saved: Option<Placement>) -> Option<Show> {
    let RestorePlan::Place { rect, maximized } = plan_restore(saved, &glint_win::window::monitors()) else {
        return None;
    };
    window.set_normal_place(rect, Show::Hidden).ok()?;
    Some(if maximized { Show::Maximized } else { Show::AsItWas })
}

/// The place of `window`, which isn't the main one, to be kept with [`store`]. None while it is hidden, and in a Glint that
/// keeps no places.
#[must_use]
pub fn place_to_keep(window: Hwnd) -> Option<Placement> {
    let keeps = !crate::platform::secondary::is_secondary() && !glint_core::data_folder::held_elsewhere();
    keeps.then(|| placement(window)).flatten()
}

/// Puts a kept place on the window (moved onto a monitor that is there), or fits it to its screen the first time.
fn restore(window: Hwnd, saved: Option<Placement>) {
    match plan_restore(saved, &glint_win::window::monitors()) {
        RestorePlan::Fit => fit(window),
        RestorePlan::Place { rect, maximized } => {
            let visible = window.is_visible();
            // Hidden stays hidden until `show`; a visible window takes the place at once.
            let show = match (visible, maximized) {
                (false, _) => Show::Hidden,
                (true, true) => Show::Maximized,
                (true, false) => Show::Normal,
            };
            if window.set_normal_place(rect, show).is_ok() && !visible {
                MAXIMIZE.store(maximized, Ordering::SeqCst);
            }
        }
    }
}

/// The first time: as configured (1280 x 800 at 100%), unless that's over 90% of the screen's work area
/// either way (a 1080p laptop at 150% is 1280 x 720), then 85% of it, centered.
fn fit(window: Hwnd) {
    let (Ok(rect), Ok(work)) = (window.rect(), window.monitor_work_area()) else {
        return;
    };
    let size = (
        rect.right.saturating_sub(rect.left),
        rect.bottom.saturating_sub(rect.top),
    );
    if let Some((x, y, w, h)) = fitted(size, (work.left, work.top, work.right, work.bottom)) {
        // A window that Windows won't move keeps its size.
        let _ = window.move_to(Rect {
            left: x,
            top: y,
            right: x.saturating_add(w),
            bottom: y.saturating_add(h),
        });
    }
}

/// `rect` on the screen in the workspace coordinates of its monitor, which begin after a taskbar at the left or the top.
fn in_workspace(rect: Rect, monitor: Rect, work: Rect) -> Rect {
    let (x, y) = (
        work.left.saturating_sub(monitor.left),
        work.top.saturating_sub(monitor.top),
    );
    Rect {
        left: rect.left.saturating_sub(x),
        top: rect.top.saturating_sub(y),
        right: rect.right.saturating_sub(x),
        bottom: rect.bottom.saturating_sub(y),
    }
}

/// The window's place and whether it is maximized, to keep. None while it is hidden.
fn placement(window: Hwnd) -> Option<Placement> {
    if !window.is_visible() {
        return None;
    }
    let placement = window.placement().ok()?;
    // For a window snapped to a part of the screen, Windows' normal position is the place from before that.
    let normal = if !placement.maximized
        && !window.is_minimized()
        && let (Ok(now), Ok(monitor), Ok(work)) = (window.rect(), window.monitor_area(), window.monitor_work_area())
    {
        in_workspace(now, monitor, work)
    } else {
        placement.normal
    };
    Some(Placement {
        left: normal.left,
        top: normal.top,
        right: normal.right,
        bottom: normal.bottom,
        maximized: placement.maximized,
    })
}

/// The most folders the list shows (Windows may allow fewer: its own setting).
const FOLDERS: usize = 10;

/// One link in the list: what it starts (the arguments after Glint's exe), and how it looks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkSpec {
    /// The command-line arguments.
    pub args: String,
    /// The title in the list.
    pub title: String,
    /// The tooltip.
    pub description: String,
    /// The file whose icon it shows.
    pub icon_path: PathBuf,
    /// The icon's index in that file.
    pub icon_index: i32,
}

/// A path as one command-line argument: in quotes, with a trailing backslash doubled, as `"C:\"` would read
/// as `C:"`.
#[must_use]
pub fn quoted(path: &str) -> String {
    let backslashes = path.len() - path.trim_end_matches('\\').len();
    format!("\"{path}{}\"", "\\".repeat(backslashes))
}

/// A file in System32, wherever Windows is.
fn system32(file: &str) -> String {
    let windows = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    format!(r"{windows}\System32\{file}")
}

/// The Jump List's Tasks: This PC, Quick search and the Recycle Bin. `own_icon` is Glint's own exe, whose icon
/// the first two show; `system32` is Windows' System32 folder (for imageres.dll's Recycle Bin icon).
#[must_use]
pub fn task_links(own_icon: &Path, system32: &Path) -> Vec<LinkSpec> {
    vec![
        LinkSpec {
            args: r#""this-pc:""#.into(),
            title: t!("This PC").into(),
            // For translators: what a row of the menu of Glint's taskbar button does, at the pointer.
            description: t!("Open This PC in Glint").into(),
            icon_path: own_icon.to_path_buf(),
            icon_index: 0,
        },
        LinkSpec {
            args: "--quick-search".into(),
            title: t!("Quick search").into(),
            description: t!("Search every drive").into(),
            icon_path: own_icon.to_path_buf(),
            icon_index: 0,
        },
        LinkSpec {
            args: r#""shell:RecycleBinFolder""#.into(),
            title: t!("Recycle Bin").into(),
            // For translators: what a row of the menu of Glint's taskbar button does, at the pointer.
            description: t!("Open the Recycle Bin in Glint").into(),
            icon_path: system32.join("imageres.dll"),
            icon_index: -55,
        },
    ]
}

/// Whether `folder` is there, for the Jump List. One on another computer counts as there: asking would wake that
/// computer, or wait for one that is off, and opening the folder says if it is gone.
fn is_there_unasked(folder: &str) -> bool {
    glint_core::fsx::on_other_computer(folder) || Path::new(folder).is_dir()
}

/// The Folders category: the pinned folders, then the most used ones (those only when Windows shows recently
/// opened items), without repeats, without the ones the user removed from the list (`removed` holds their
/// arguments: one added again makes Windows refuse the whole category) and without folders that are known to be gone
/// (`is_there`), up to what the list has room for (`slots`, which Windows reports; between 4 and 10 are used).
pub fn folder_links(
    pinned: &[String],
    frequent: &[String],
    shows_recent: bool,
    slots: u32,
    removed: &[String],
    is_there: impl Fn(&str) -> bool,
    shell32: &Path,
) -> Vec<LinkSpec> {
    let frequent: &[String] = if shows_recent { frequent } else { &[] };
    let most = usize::try_from(slots).unwrap_or(FOLDERS).clamp(4, FOLDERS);
    let mut added: Vec<LinkSpec> = Vec::new();
    for folder in pinned.iter().chain(frequent) {
        let args = quoted(folder);
        if added.len() == most || added.iter().any(|l| l.args == args) || removed.contains(&args) || !is_there(folder) {
            continue;
        }
        let title = Path::new(folder)
            .file_name()
            .and_then(std::ffi::OsStr::to_str)
            .map_or_else(|| folder.clone(), str::to_owned);
        added.push(LinkSpec {
            args,
            title,
            description: folder.clone(),
            icon_path: shell32.to_path_buf(),
            icon_index: 3,
        });
    }
    added
}

pub use glint_win::taskbar::ProgressState;

/// The progress value to set: `(completed, total)` with completed capped at total, or None when the state
/// shows no value or total is zero.
#[must_use]
pub fn progress_value(state: ProgressState, completed: Option<u64>, total: Option<u64>) -> Option<(u64, u64)> {
    let shows_value = !matches!(state, ProgressState::None | ProgressState::Indeterminate);
    match (completed, total) {
        (Some(c), Some(t)) if t > 0 && shows_value => Some((c.min(t), t)),
        _ => None,
    }
}

/// A button under the taskbar preview.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThumbButton {
    /// Back in the folder history.
    Back,
    /// Forward in the folder history.
    Forward,
    /// To the parent folder.
    Up,
}

/// The preview's buttons in order: the button, its glyph in Segoe Fluent Icons (and Segoe MDL2 Assets, Windows
/// 10's), and its tooltip in English.
const BUTTONS: [(ThumbButton, u16, &str); 3] = [
    (ThumbButton::Back, 0xE72B, english!("Back")),
    (ThumbButton::Forward, 0xE72A, english!("Forward")),
    (ThumbButton::Up, 0xE74A, english!("Up")),
];
/// Their ids in the window's `WM_COMMAND`.
const FIRST_ID: u32 = 0x4C47;
/// The notification a thumbnail button's click comes with (`THBN_CLICKED`).
const CLICKED: usize = 0x1800;

/// Which button a `WM_COMMAND`'s WPARAM is a click of, if any.
#[must_use]
pub fn clicked_button(wparam: usize) -> Option<ThumbButton> {
    if (wparam >> 16) & 0xFFFF != CLICKED {
        return None;
    }
    let id = u32::try_from(wparam & 0xFFFF).ok()?;
    let index = usize::try_from(id.checked_sub(FIRST_ID)?).ok()?;
    BUTTONS.get(index).map(|b| b.0)
}

/// Clicks of the preview's buttons arrive here, from the window's own message handling. Await
/// `thumb_button_events().recv()` in a GPUI task and act on the workspace there (never inside the handler).
#[must_use]
pub fn thumb_button_events() -> async_channel::Receiver<ThumbButton> {
    thumb_channel().1.clone()
}

fn thumb_channel() -> &'static (async_channel::Sender<ThumbButton>, async_channel::Receiver<ThumbButton>) {
    // Process-wide: the one channel is written where the window's messages arrive and read by one GPUI task.
    static CHANNEL: OnceLock<(async_channel::Sender<ThumbButton>, async_channel::Receiver<ThumbButton>)> =
        OnceLock::new();
    CHANNEL.get_or_init(async_channel::unbounded)
}

/// Why the Jump List couldn't be rebuilt.
#[derive(Debug, thiserror::Error)]
pub enum JumpListError {
    /// No program was found for its entries to start.
    #[error("Couldn't tell where Glint is")]
    NoLauncher,
    /// This program's own path, whose icon the entries show, is unknown.
    #[error(transparent)]
    NoIcon(std::io::Error),
    /// The thread the list is built on couldn't enter its COM apartment, or panicked.
    #[error(transparent)]
    Apartment(#[from] glint_core::shell::Error),
    /// Windows couldn't begin or save the list. It reads as Windows' description of the error.
    #[error("{}", .0.message())]
    List(#[from] glint_win::CallError),
}

/// The most recent Jump List sync is remembered so two syncs don't run at once (the second waits).
static SYNC: Mutex<()> = Mutex::new(());

/// Rebuilds the taskbar button's Jump List: Tasks, then Folders (`pinned`, then `frequent`). Blocks (it runs
/// on a fresh COM apartment), so call it from a background thread, or use [`sync_jump_list_in_background`].
/// The most-used folders stay out when Windows is set not to show recently opened items.
///
/// # Errors
///
/// When Glint's own path can't be found, or the Jump List can't be built or saved.
pub fn sync_jump_list(pinned: &[String], frequent: &[String]) -> Result<(), JumpListError> {
    // The Jump List is the main window's.
    if crate::platform::secondary::is_secondary() {
        return Ok(());
    }
    let _turn = SYNC.lock().unwrap_or_else(PoisonError::into_inner);
    imp::sync_jump_list(pinned, frequent)
}

/// [`sync_jump_list`] on its own thread, for the UI thread to call when recent or pinned folders change. Best
/// effort: the taskbar never fails what the user is doing, so an error is only printed.
pub fn sync_jump_list_in_background(pinned: Vec<String>, frequent: Vec<String>) {
    if crate::platform::secondary::is_secondary() {
        return;
    }
    glint_core::named_thread("glint-jump-list", move || {
        if let Err(error) = sync_jump_list(&pinned, &frequent) {
            glint_core::crash::note(format_args!("couldn't update the Jump List: {error}"));
        }
    });
}

/// How long work goes on before its end is worth a flash of the taskbar button: by then people have gone to another
/// window.
const WORTH_A_FLASH: Duration = Duration::from_secs(10);

/// Since when a window's taskbar button shows that something is under way.
#[derive(Clone, Copy)]
struct UnderWay(Option<(Hwnd, Instant)>);

impl UnderWay {
    /// The bar of `window` goes to `state` at the moment `now`. `true` when it goes away after long work.
    fn ends_long_work(&mut self, window: Hwnd, state: ProgressState, now: Instant) -> bool {
        let began = self.0.filter(|(shown, _)| *shown == window).map(|(_, began)| began);
        let ends = state == ProgressState::None;
        if began.is_some() == ends {
            self.0 = (!ends).then_some((window, now));
        }
        ends && began.is_some_and(|began| now.duration_since(began) >= WORTH_A_FLASH)
    }
}

/// Sets the taskbar button's progress bar for `window`. When the bar goes away after long work and another program is in
/// front, the button flashes. Best effort. Call on the UI thread.
pub fn taskbar_progress(window: &gpui_kit::Window, state: ProgressState, completed: Option<u64>, total: Option<u64>) {
    if let Some(hwnd) = crate::core_bridge::hwnd_of(window) {
        imp::taskbar_progress(hwnd, state, completed, total);
    }
}

/// Sets the taskbar button's progress bar for a `window` that goes with its work, so that nothing of it is there to flash at the
/// end. Best effort. Call on the UI thread.
pub fn taskbar_share(window: &gpui_kit::Window, state: ProgressState, completed: Option<u64>, total: Option<u64>) {
    if let Some(hwnd) = crate::core_bridge::hwnd_of(window) {
        imp::taskbar_share(hwnd, state, completed, total);
    }
}

/// Flashes the taskbar button of `window` when another program is in front, for a question that waits there. Best effort. Call
/// on the UI thread.
pub fn ask_for_attention(window: &gpui_kit::Window) {
    if let Some(hwnd) = crate::core_bridge::hwnd_of(window) {
        imp::flash_unless_in_front(hwnd);
    }
}

/// `set_thumb_buttons` for a bare handle (the start-up glue posts it, outside GPUI's callbacks).
pub fn set_thumb_buttons_hwnd(hwnd: Hwnd, back: bool, forward: bool, up: bool) {
    if crate::platform::secondary::is_secondary() {
        return;
    }
    imp::thumb_buttons(hwnd, [back, forward, up]);
}

mod imp {
    use super::{
        BUTTONS, FIRST_ID, JumpListError, LinkSpec, ProgressState, UnderWay, clicked_button, folder_links,
        is_there_unasked, progress_value, system32, task_links, thumb_channel,
    };
    use crate::platform::reg_dword;
    use crate::unheard::{Unheard, unheard};
    use crate::{i18n, t};
    use glint_win::CallError;
    use glint_win::icon::Icon;
    use glint_win::jump_list::{JumpList, Link, Links};
    use glint_win::message::AppMessage;
    use glint_win::subclass::{self, Message, Next, Subclass};
    use glint_win::taskbar::{Taskbar, ThumbBarButton, flash};
    use glint_win::window::{Hwnd, foreground};
    use std::cell::Cell;
    use std::path::Path;
    use std::rc::Rc;
    use std::time::Instant;
    use windows::Win32::UI::WindowsAndMessaging::{WM_COMMAND, WM_SETTINGCHANGE};

    /// Windows' "Show recently opened items in Start, Jump Lists and File Explorer": on unless the DWORD is 0.
    fn shows_recent() -> bool {
        reg_dword(
            r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced",
            "Start_TrackDocs",
        ) != Some(0)
    }

    thread_local! {
        /// Cached Windows taskbar theme (invalidated on `WM_SETTINGCHANGE` `ImmersiveColorSet`).
        static TASKBAR_LIGHT: Cell<Option<bool>> = const { Cell::new(None) };
        /// The taskbar, connected once for the UI thread, whose apartment GPUI set up.
        static TASKBAR: std::cell::OnceCell<Option<Taskbar>> = const { std::cell::OnceCell::new() };
    }

    fn taskbar() -> Option<Taskbar> {
        TASKBAR.with(|cell| cell.get_or_init(|| Taskbar::new().ok()).clone())
    }

    /// Windows' own parts (the taskbar, its previews) are light: Settings, Personalization, Colors.
    fn taskbar_is_light() -> bool {
        TASKBAR_LIGHT.with(|cell| {
            if let Some(cached) = cell.get() {
                return cached;
            }
            let light = reg_dword(
                r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
                "SystemUsesLightTheme",
            )
            .is_some_and(|v| v != 0);
            cell.set(Some(light));
            light
        })
    }

    use glint_core::verbs::launch_exe;

    /// `spec` as a link to `exe`.
    fn link<'a>(exe: &'a Path, spec: &'a LinkSpec) -> Link<'a> {
        Link {
            program: exe,
            arguments: &spec.args,
            title: &spec.title,
            description: &spec.description,
            icon: &spec.icon_path,
            icon_index: spec.icon_index,
        }
    }

    // The Jump List's COM objects need a single-threaded apartment of their own.
    use glint_core::shell::in_sta;

    /// Builds the Jump List on a fresh COM apartment and saves it.
    ///
    /// # Errors
    ///
    /// When Glint's own path can't be found, or the Jump List can't be built or saved.
    pub(super) fn sync_jump_list(pinned: &[String], frequent: &[String]) -> Result<(), JumpListError> {
        // What its entries start (a Microsoft Store copy's alias), and the exe whose icon they show.
        let exe = launch_exe().ok_or(JumpListError::NoLauncher)?;
        let icon = std::env::current_exe().map_err(JumpListError::NoIcon)?;
        let (pinned, frequent, recent) = (pinned.to_vec(), frequent.to_vec(), shows_recent());
        in_sta(move || -> Result<(), CallError> {
            let sys = system32("");
            let sys = sys
                .trim_end_matches('\\')
                .trim_end_matches("System32")
                .trim_end_matches('\\')
                .to_string();
            let system_dir = format!(r"{sys}\System32");
            let mut list = JumpList::begin()?;

            // A link that can't be made is left out, as a list without it is still worth saving.
            if let Ok(mut tasks) = Links::new() {
                for spec in task_links(&icon, Path::new(&system_dir)) {
                    let _ = tasks.add(&link(&exe, &spec));
                }
                let _ = list.set_tasks(&tasks);
            }

            if let Ok(mut places) = Links::new() {
                let shell32 = Path::new(&system_dir).join("shell32.dll");
                let folders = folder_links(
                    &pinned,
                    &frequent,
                    recent,
                    list.slots(),
                    list.removed(),
                    is_there_unasked,
                    &shell32,
                );
                for spec in &folders {
                    let _ = places.add(&link(&exe, spec));
                }
                if !places.is_empty() {
                    let _ = list.add_category(&t!("Folders"), &places);
                }
            }
            list.commit()
        })??;
        Ok(())
    }

    thread_local! {
        /// What the taskbar button of the window of this (UI) thread shows.
        static UNDER_WAY: Cell<UnderWay> = const { Cell::new(UnderWay(None)) };
    }

    pub(super) fn taskbar_progress(window: Hwnd, state: ProgressState, completed: Option<u64>, total: Option<u64>) {
        let mut under_way = UNDER_WAY.get();
        let ended = under_way.ends_long_work(window, state, Instant::now());
        UNDER_WAY.set(under_way);
        if ended {
            flash_unless_in_front(window);
        }
        taskbar_share(window, state, completed, total);
    }

    /// Sets the bar on the taskbar button of `window`.
    pub(super) fn taskbar_share(window: Hwnd, state: ProgressState, completed: Option<u64>, total: Option<u64>) {
        let Some(bar) = taskbar() else {
            return;
        };
        // A window without a taskbar button has no bar to show, which is no failure of what the user is doing.
        let _ = bar.set_progress_state(window, state);
        if let Some((done, all)) = progress_value(state, completed, total) {
            let _ = bar.set_progress_value(window, done, all);
        }
    }

    /// Flashes the taskbar button of `window` unless a window of Glint is in front.
    pub(super) fn flash_unless_in_front(window: Hwnd) {
        if foreground().is_none_or(|front| front.process_id() != std::process::id()) {
            flash(window);
        }
    }

    /// The buttons' state, on the window's own (UI) thread.
    #[derive(Default)]
    struct Thumbs {
        enabled: [bool; 3],
        /// They're on the taskbar button there is now (Explorer restarting, or the window coming back from the
        /// tray, makes a new one).
        added: bool,
        /// Icons drawn for a taskbar this light or dark, at this size. One that failed to draw is missing.
        icons: Vec<Option<Rc<Icon>>>,
        drawn: Option<(bool, u16)>,
        /// The window the subclass is on.
        subclassed: bool,
    }

    thread_local! {
        /// The buttons' state. Per thread, because only the window's own (UI) thread touches it.
        static THUMBS: std::cell::RefCell<Thumbs> = std::cell::RefCell::new(Thumbs::default());
    }

    /// The message the taskbar sends when it has made a window's button, registered once.
    static BUTTON_CREATED: std::sync::OnceLock<u32> = std::sync::OnceLock::new();

    /// The fonts the glyphs come from, Windows 11's icon font and then Windows 10's.
    pub(super) const ICON_FONTS: [&str; 2] = ["Segoe Fluent Icons", "Segoe MDL2 Assets"];

    pub(super) fn thumb_buttons(window: Hwnd, enabled: [bool; 3]) {
        let first = THUMBS.with_borrow_mut(|t| {
            t.enabled = enabled;
            !std::mem::replace(&mut t.subclassed, true)
        });
        if first {
            if let Ok(message) = AppMessage::registered("TaskbarButtonCreated") {
                let _ = BUTTON_CREATED.set(message.id());
            }
            // Without the subclass the buttons still show, and only their clicks are lost.
            let _ = subclass::add::<ThumbMessages>(window);
        }
        show_thumbs(window);
    }

    fn forget_thumbs() {
        THUMBS.with_borrow_mut(|t| {
            *t = Thumbs::default();
        });
    }

    /// The buttons' icon size in pixels for a window at `dpi`, which is 16 at 100 %.
    fn icon_size(dpi: u32) -> u16 {
        if dpi == 0 {
            16
        } else {
            u16::try_from((16 * u64::from(dpi) + 48) / 96).unwrap_or(16)
        }
    }

    /// A glyph of Windows' icon font, `size` pixels square in `color` (0xRRGGBB), as an icon.
    pub(super) fn glyph_icon(glyph: u16, size: u16, color: u32) -> Option<Icon> {
        let coverage = glint_win::gdi::glyph(glyph, size, &ICON_FONTS).ok()??;
        Icon::tinted(&coverage, color).ok()
    }

    /// Puts the buttons on the taskbar button, or brings them up to date there.
    fn show_thumbs(window: Hwnd) {
        let Some(bar) = taskbar() else {
            return;
        };
        // Read under the borrow and handed to the taskbar after it ends, as Windows can send this window messages
        // during the calls, and `ThumbMessages` borrows THUMBS again for them.
        let (icons, enabled, added) = THUMBS.with_borrow_mut(|t| {
            let light = taskbar_is_light();
            let size = icon_size(window.dpi());
            if t.drawn != Some((light, size)) {
                let color = if light { 0x001F_1F1F } else { 0x00FF_FFFF };
                t.icons = BUTTONS
                    .iter()
                    .map(|&(_, glyph, _)| glyph_icon(glyph, size, color).map(Rc::new))
                    .collect();
                t.drawn = Some((light, size));
            }
            (t.icons.clone(), t.enabled, t.added)
        });
        let buttons: Vec<ThumbBarButton<'_>> = BUTTONS
            .iter()
            .zip(FIRST_ID..)
            .zip(enabled)
            .enumerate()
            .map(|(i, ((&(_, _, tip), id), enabled))| ThumbBarButton {
                id,
                icon: icons.get(i).and_then(Option::as_deref),
                tip: glint_model::i18n::translate(i18n::language(), tip),
                enabled,
            })
            .collect();
        if added {
            let _ = bar.update_buttons(window, &buttons);
        } else {
            // Before the taskbar button is made this fails: TaskbarButtonCreated brings them then.
            let ok = bar.add_buttons(window, &buttons).is_ok();
            THUMBS.with_borrow_mut(|t| t.added = ok);
        }
    }

    /// The window's messages: a button's click, a new taskbar button, and a change of colors. It runs inside the
    /// window procedure, so a click is only queued ([`super::thumb_button_events`]), never acted on here.
    struct ThumbMessages;

    impl Subclass for ThumbMessages {
        fn message(window: Hwnd, message: &Message, next: Next<'_>) -> isize {
            let id = message.id();
            if id == WM_COMMAND {
                if let Some(button) = clicked_button(message.wparam()) {
                    // The channel keeps its receiver for as long as the process runs, and has no bound.
                    unheard(thumb_channel().0.try_send(button), Unheard::Left);
                    return 0;
                }
            } else if BUTTON_CREATED.get() == Some(&id) {
                THUMBS.with_borrow_mut(|t| t.added = false);
                show_thumbs(window);
            } else if id == WM_SETTINGCHANGE && message.setting_area().as_deref() == Some("ImmersiveColorSet") {
                TASKBAR_LIGHT.with(|cell| cell.set(None));
                if THUMBS.with_borrow(|t| t.added) {
                    // Light or dark: drawn again in the taskbar's colors.
                    show_thumbs(window);
                }
            }
            next.pass()
        }

        fn destroyed(_: Hwnd) {
            forget_thumbs();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(left: i32, top: i32, right: i32, bottom: i32) -> Rect {
        Rect {
            left,
            top,
            right,
            bottom,
        }
    }

    #[test]
    fn a_secondary_window_is_centred_or_put_at_its_corner_and_kept_on_a_monitor() {
        let primary = rect(0, 0, 1920, 1080);
        let second = rect(1920, 0, 3840, 1080);
        // Centred in the primary monitor's work area.
        assert_eq!(
            secondary_rect((1000, 600), None, &[primary, second]),
            rect(460, 240, 1460, 840)
        );
        // At the corner it was dropped at, wherever a monitor shows it.
        assert_eq!(
            secondary_rect((1000, 600), Some((2000, 100)), &[primary, second]),
            rect(2000, 100, 3000, 700)
        );
        // A corner no monitor shows (it was unplugged since) goes onto one, whole.
        let moved = secondary_rect((1000, 600), Some((9000, 9000)), &[primary]);
        assert_eq!((moved.right - moved.left, moved.bottom - moved.top), (1000, 600));
        assert!(moved.left >= 0 && moved.top >= 0 && moved.right <= 1920 && moved.bottom <= 1080);
        // Bigger than the screen: no bigger than it.
        assert_eq!(secondary_rect((5000, 3000), None, &[primary]), primary);
        // With no monitor known, as asked.
        assert_eq!(secondary_rect((800, 600), Some((5, 6)), &[]), rect(5, 6, 805, 606));
        assert_eq!(secondary_rect((800, 600), None, &[]), rect(0, 0, 800, 600));
        // A nonsense size is still a window.
        let tiny = secondary_rect((0, -4), None, &[primary]);
        assert_eq!((tiny.right - tiny.left, tiny.bottom - tiny.top), (1, 1));
    }

    #[test]
    fn a_folder_on_a_server_is_in_the_jump_list_without_asking_the_server() {
        assert!(is_there_unasked(r"\\glint-no-such-server\films"));
        assert!(!is_there_unasked(r"C:\glint-no-such-folder"));
    }

    #[test]
    fn a_place_on_the_screen_is_kept_from_the_end_of_a_taskbar_at_the_left_or_the_top() {
        // The left half of a second screen, whose taskbar is at the top.
        let (monitor, work) = (rect(1920, 0, 3840, 1080), rect(1920, 48, 3840, 1080));
        assert_eq!(
            in_workspace(rect(1913, 48, 2887, 1087), monitor, work),
            rect(1913, 0, 2887, 1039)
        );
        // At the bottom it moves nothing.
        let work = rect(1920, 0, 3840, 1032);
        let half = rect(1913, 0, 2887, 1039);
        assert_eq!(in_workspace(half, monitor, work), half);
    }

    #[test]
    fn a_secondary_window_keeps_no_place_and_builds_no_jump_list() {
        let _secondary = crate::platform::secondary::as_secondary(crate::platform::secondary::window_on("C:\\"));
        let nowhere = Hwnd::from_raw(0);
        restore_hwnd(nowhere, Path::new(r"C:\glint-no-such-data-folder"));
        assert!(FILE.get().is_none(), "the place file was never even named");
        save_hwnd(nowhere);
        // The real Jump List would be rebuilt here; a secondary window leaves it to the main one.
        sync_jump_list(&[r"C:\Pinned".into()], &[]).expect("a secondary window builds no Jump List");
        sync_jump_list_in_background(vec![r"C:\Pinned".into()], vec![]);
        set_thumb_buttons_hwnd(nowhere, true, true, true);
    }

    #[test]
    fn reads_what_it_keeps() {
        let placement = Placement {
            left: -1900,
            top: 40,
            right: -300,
            bottom: 1040,
            maximized: true,
        };
        let json = serde_json::to_vec(&placement).unwrap_or_default();
        assert_eq!(serde_json::from_slice::<Placement>(&json).ok(), Some(placement));
        // The file of versions before 0.10 has exactly these fields.
        assert_eq!(
            serde_json::from_str::<Placement>(r#"{"left":1,"top":2,"right":3,"bottom":4,"maximized":false}"#).ok(),
            Some(Placement {
                left: 1,
                top: 2,
                right: 3,
                bottom: 4,
                maximized: false
            })
        );
        // A damaged file is passed over: the window opens as configured.
        assert!(serde_json::from_slice::<Placement>(b"{\"left\":1}").is_err());
    }

    #[test]
    fn keeps_and_loads_a_place_through_a_file() {
        let folder = std::env::temp_dir().join(format!("glint-window-state-{}", std::process::id()));
        let file = placement_file(&folder);
        assert_eq!(load(&file), None);
        let placement = Placement {
            left: 10,
            top: 20,
            right: 1290,
            bottom: 820,
            maximized: false,
        };
        store(&file, &placement);
        assert_eq!(load(&file), Some(placement));
        // An empty area is passed over, as is garbage.
        store(
            &file,
            &Placement {
                left: 5,
                top: 5,
                right: 5,
                bottom: 9,
                maximized: true,
            },
        );
        assert_eq!(load(&file), None);
        let _ = std::fs::write(&file, b"not json");
        assert_eq!(load(&file), None);
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn fits_a_first_window_to_small_screens() {
        // 1280 x 800 at 150% is 1920 x 1200 pixels; a 1080p laptop's work area is 1920 x 1032.
        assert_eq!(fitted((1920, 1200), (0, 0, 1920, 1032)), Some((144, 77, 1632, 877)));
        // At 100% on the same screen it fits as it is, and on a second screen to the left too.
        assert_eq!(fitted((1280, 800), (0, 0, 1920, 1032)), None);
        assert_eq!(fitted((1600, 1000), (-2560, 0, 0, 1400)), None);
        // Only the side that's too big shrinks.
        assert_eq!(fitted((1000, 1000), (0, 0, 1600, 900)), Some((300, 67, 1000, 765)));
    }

    #[test]
    fn keeps_a_place_that_is_still_on_a_monitor() {
        let monitors = [rect(0, 0, 1920, 1032), rect(-2560, 0, 0, 1400)];
        let on_second = rect(-1900, 40, -300, 1040);
        assert_eq!(on_screen(on_second, &monitors), on_second);
        // Partly off the edge but with its title bar reachable.
        let hanging = rect(1700, 100, 2900, 900);
        assert_eq!(on_screen(hanging, &monitors), hanging);
    }

    #[test]
    fn moves_a_place_whose_monitor_is_gone_onto_the_nearest_one() {
        // The second monitor (to the left) was unplugged.
        let monitors = [rect(0, 0, 1920, 1032)];
        let moved = on_screen(rect(-1900, 40, -300, 1040), &monitors);
        assert_eq!(moved, rect(160, 16, 1760, 1016));
        // Too big for what's left: no bigger than the monitor.
        let big = on_screen(rect(-4000, -100, -400, 1900), &monitors);
        assert_eq!(big, rect(0, 0, 1920, 1032));
        // With no monitors known it is returned as it was.
        assert_eq!(on_screen(rect(5, 5, 100, 100), &[]), rect(5, 5, 100, 100));
        // Nonsense numbers don't overflow.
        let wild = rect(i32::MIN, i32::MIN, i32::MAX, i32::MAX);
        assert_eq!(on_screen(wild, &monitors), wild);
        let far = on_screen(rect(i32::MAX - 600, i32::MAX - 500, i32::MAX, i32::MAX), &monitors);
        assert_eq!(far, rect(660, 266, 1260, 766));
    }

    #[test]
    fn nearest_monitor_wins_when_there_are_several() {
        let monitors = [
            rect(0, 0, 1920, 1032),
            rect(1920, 0, 3840, 1032),
            rect(-1920, 0, 0, 1032),
        ];
        // Far to the right and below: nearest is the one at 1920..3840.
        let moved = on_screen(rect(6000, 3000, 6800, 3600), &monitors);
        assert_eq!(moved, rect(2480, 216, 3280, 816));
    }

    #[test]
    fn plans_the_restore() {
        let monitors = [rect(0, 0, 1920, 1032)];
        assert_eq!(plan_restore(None, &monitors), RestorePlan::Fit);
        let empty = Placement {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
            maximized: true,
        };
        assert_eq!(plan_restore(Some(empty), &monitors), RestorePlan::Fit);
        let kept = Placement {
            left: 100,
            top: 100,
            right: 1380,
            bottom: 900,
            maximized: true,
        };
        assert_eq!(
            plan_restore(Some(kept), &monitors),
            RestorePlan::Place {
                rect: rect(100, 100, 1380, 900),
                maximized: true
            }
        );
    }

    #[test]
    fn quotes_paths_for_the_command_line() {
        assert_eq!(quoted(r"C:\"), r#""C:\\""#);
        assert_eq!(quoted(r"D:\Projects\Glint"), r#""D:\Projects\Glint""#);
        assert_eq!(quoted(r"\\server\share\"), r#""\\server\share\\""#);
    }

    #[test]
    fn builds_the_three_tasks() {
        let _guard = crate::testing::lock();
        let tasks = task_links(Path::new(r"C:\Glint\Glint.exe"), Path::new(r"C:\Windows\System32"));
        let titles: Vec<&str> = tasks.iter().map(|t| t.title.as_str()).collect();
        assert_eq!(titles, ["This PC", "Quick search", "Recycle Bin"]);
        assert_eq!(tasks[0].args, r#""this-pc:""#);
        assert_eq!(tasks[1].args, "--quick-search");
        assert_eq!(tasks[0].icon_path, Path::new(r"C:\Glint\Glint.exe"));
        assert_eq!(tasks[2].args, r#""shell:RecycleBinFolder""#);
        assert_eq!(tasks[2].icon_path, Path::new(r"C:\Windows\System32\imageres.dll"));
        assert_eq!(tasks[2].icon_index, -55);
    }

    /// Bug: the menu of the taskbar button and the buttons under its preview were in English in every language.
    #[test]
    fn the_tasks_are_in_the_interfaces_language() {
        use glint_model::i18n::{Language, speaking, translate};
        let _guard = crate::testing::lock();
        let tasks = speaking(Language::De, || {
            task_links(Path::new("Glint.exe"), Path::new("System32"))
        });
        let titles: Vec<&str> = tasks.iter().map(|task| task.title.as_str()).collect();
        assert_eq!(titles, ["Dieser PC", "Schnellsuche", "Papierkorb"]);
        for task in task_links(Path::new("Glint.exe"), Path::new("System32")) {
            assert!(
                tasks.iter().all(|german| german.description != task.description),
                "{task:?}"
            );
        }
        for (_, _, tip) in BUTTONS {
            assert_ne!(translate(Language::De, tip), tip);
        }
    }

    #[test]
    fn a_task_shows_the_icon_of_an_exe_whose_path_is_not_valid_unicode() {
        let exe = crate::explorer::fake::path_with_unit(r"C:\Glint", 0xD800, r"\Glint.exe");
        let tasks = task_links(&exe, Path::new(r"C:\Windows\System32"));
        assert_eq!(tasks[0].icon_path, exe);
        assert_eq!(tasks[1].icon_path, exe);
    }

    fn list(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn folders_are_pinned_first_without_repeats() {
        let pinned = list(&[r"C:\Work", r"D:\"]);
        let frequent = list(&[r"C:\Work", r"C:\Users\me\Downloads"]);
        let links = folder_links(
            &pinned,
            &frequent,
            true,
            10,
            &[],
            |_| true,
            Path::new(r"C:\Windows\System32\shell32.dll"),
        );
        let titles: Vec<&str> = links.iter().map(|l| l.title.as_str()).collect();
        // A drive's root has no file name: the path itself is the title.
        assert_eq!(titles, ["Work", r"D:\", "Downloads"]);
        assert_eq!(links[1].args, r#""D:\\""#);
        assert_eq!(links[0].description, r"C:\Work");
        assert_eq!(links[0].icon_index, 3);
    }

    #[test]
    fn most_used_folders_stay_out_when_windows_does_not_track_recent_items() {
        let pinned = list(&[r"C:\Work"]);
        let frequent = list(&[r"C:\Other"]);
        let links = folder_links(&pinned, &frequent, false, 10, &[], |_| true, Path::new("s.dll"));
        assert_eq!(links.len(), 1);
        assert_eq!(links[0].title, "Work");
    }

    #[test]
    fn folders_skip_removed_and_missing_ones_and_stop_at_the_room_there_is() {
        let pinned: Vec<String> = (0..20).map(|i| format!(r"C:\F{i}")).collect();
        // Room for 2 is raised to the least used, 4; room for 50 is cut to 10.
        let shell32 = Path::new("s");
        assert_eq!(folder_links(&pinned, &[], true, 2, &[], |_| true, shell32).len(), 4);
        assert_eq!(folder_links(&pinned, &[], true, 50, &[], |_| true, shell32).len(), 10);
        let removed = vec![quoted(r"C:\F0")];
        let links = folder_links(&pinned, &[], true, 10, &removed, |f| f != r"C:\F1", shell32);
        assert_eq!(links[0].title, "F2");
        assert!(links.iter().all(|l| l.title != "F0" && l.title != "F1"));
        assert_eq!(links.len(), 10);
    }

    #[test]
    fn the_end_of_long_work_is_told_once_and_the_end_of_short_work_isnt() {
        let (window, other) = (Hwnd::from_raw(1), Hwnd::from_raw(2));
        let start = Instant::now();
        let after = |seconds| start + Duration::from_secs(seconds);
        let mut under_way = UnderWay(None);
        let mut told = |window, state, seconds| under_way.ends_long_work(window, state, after(seconds));
        assert!(!told(window, ProgressState::None, 0), "nothing was under way");
        assert!(!told(window, ProgressState::Normal, 1));
        assert!(!told(window, ProgressState::None, 10), "nine seconds");
        // A bar that changes is still the same work.
        assert!(!told(window, ProgressState::Indeterminate, 20));
        assert!(!told(window, ProgressState::Normal, 25));
        assert!(!told(window, ProgressState::Paused, 29));
        assert!(told(window, ProgressState::None, 30), "ten seconds");
        assert!(!told(window, ProgressState::None, 60), "once");
        // Another window's work is its own.
        assert!(!told(window, ProgressState::Normal, 100));
        assert!(!told(other, ProgressState::None, 200));
    }

    #[test]
    fn progress_values() {
        assert_eq!(progress_value(ProgressState::Normal, Some(5), Some(10)), Some((5, 10)));
        // More done than total is capped; a zero total or a missing number shows nothing.
        assert_eq!(
            progress_value(ProgressState::Paused, Some(15), Some(10)),
            Some((10, 10))
        );
        assert_eq!(progress_value(ProgressState::Normal, Some(1), Some(0)), None);
        assert_eq!(progress_value(ProgressState::Normal, None, Some(10)), None);
        assert_eq!(progress_value(ProgressState::Indeterminate, Some(1), Some(10)), None);
        assert_eq!(progress_value(ProgressState::None, Some(1), Some(10)), None);
    }

    #[test]
    fn reads_thumbnail_button_clicks() {
        let click = |id: u32| (CLICKED << 16) | id as usize;
        assert_eq!(clicked_button(click(FIRST_ID)), Some(ThumbButton::Back));
        assert_eq!(clicked_button(click(FIRST_ID + 1)), Some(ThumbButton::Forward));
        assert_eq!(clicked_button(click(FIRST_ID + 2)), Some(ThumbButton::Up));
        assert_eq!(clicked_button(click(FIRST_ID + 3)), None);
        assert_eq!(clicked_button(click(FIRST_ID - 1)), None);
        // Another notification code, or a menu command, is not a click.
        assert_eq!(clicked_button(FIRST_ID as usize), None);
        assert_eq!(clicked_button((0x1801 << 16) | FIRST_ID as usize), None);
    }

    #[test]
    fn button_clicks_reach_the_channel() {
        let events = thumb_button_events();
        assert!(thumb_channel().0.try_send(ThumbButton::Forward).is_ok());
        assert_eq!(events.try_recv().ok(), Some(ThumbButton::Forward));
    }

    #[test]
    #[ignore = "draws on this PC's fonts"]
    fn draws_the_preview_buttons() {
        for &(_, glyph, _) in &BUTTONS {
            let coverage = glint_win::gdi::glyph(glyph, 40, &imp::ICON_FONTS).ok().flatten();
            assert!(
                coverage.is_some_and(|c| c.alpha().iter().any(|&alpha| alpha > 200)),
                "each glyph shows"
            );
            for color in [0x00FF_FFFFu32, 0x001F_1F1F] {
                assert!(imp::glyph_icon(glyph, 20, color).is_some());
            }
        }
    }
}
