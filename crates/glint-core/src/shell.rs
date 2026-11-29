//! Windows shell integration: copy, move, delete and rename through IFileOperation (Explorer's own
//! engine, so progress, conflicts, Recycle Bin and permission prompts behave exactly like Explorer),
//! opening files as a double-click there does, the file clipboard shared with Explorer, Properties,
//! Open with and the terminal.

use crate::archive;
use crate::fsx::blocking;
use crate::host::Window;
use serde::Serialize;

pub enum FileOp {
    Copy {
        sources: Vec<String>,
        dest: String,
    },
    Move {
        sources: Vec<String>,
        dest: String,
    },
    Delete {
        paths: Vec<String>,
        permanent: bool,
        confirm: bool,
    },
    Rename {
        path: String,
        name: String,
    },
    /// Undoing a move: each item back into `folder` as `name`.
    MoveBack {
        items: Vec<Back>,
    },
    /// Undoing a delete, or Restore in the Recycle Bin: its items (as [`Done::to`] names them) back
    /// where they came from, into their folder made again if it's gone.
    Restore {
        items: Vec<Back>,
    },
    /// Delete for good in the Recycle Bin: its items, by their `$R` paths, with their `$I` records
    /// (the app has asked first, naming them as they were).
    Purge {
        paths: Vec<String>,
    },
    /// Sync in compare panes: each item copied into `folder` as `name`, each to a folder of its own.
    CopyInto {
        items: Vec<Back>,
    },
}

pub struct Back {
    pub path: String,
    pub folder: String,
    pub name: String,
}

/// What became of one of the items asked for: where it is now (the copy, the item moved or renamed,
/// or its Recycle Bin entry); None when it's gone for good or was skipped.
#[derive(Serialize, Debug)]
pub struct Done {
    pub from: String,
    pub to: Option<String>,
}

#[derive(Debug)]
pub struct Performed {
    /// False when the person cancelled in one of Windows' dialogs; what was done before stays done.
    pub completed: bool,
    pub items: Vec<Done>,
}

pub struct ClipboardFiles {
    pub paths: Vec<String>,
    pub cut: bool,
}

#[cfg(windows)]
pub(crate) fn owner(window: &Window) -> isize {
    window.hwnd().map_or(0, |h| h.0 as isize)
}

#[cfg(not(windows))]
pub(crate) fn owner(_: &Window) -> isize {
    0
}

#[cfg(windows)]
pub use imp::in_sta;

/// Runs `f` on the UI thread, which owns the window and has COM set up.
pub(crate) async fn on_main<T, F>(window: &Window, f: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, String> + Send + 'static,
{
    // Awaited, not waited for on a pool thread: a dialog on the UI thread (a drag, Windows' menu) can stay up long.
    let (tx, rx) = tokio::sync::oneshot::channel();
    window
        .run_on_main_thread(move || {
            let _ = tx.send(f());
        })
        .map_err(|e| e.to_string())?;
    rx.await.map_err(|e| e.to_string())?
}

/// What a clipboard call says when another app had the clipboard open for all of its tries.
pub(crate) const CLIPBOARD_BUSY: &str = "Another app is using the clipboard. Try again.";

/// How long a clipboard call keeps trying while another app holds the clipboard. Clipboard managers, Windows' own
/// clipboard history and editors all open it the moment something is copied, one after another, so Paste right
/// after Copy can find it held for longer than one try waits.
const CLIPBOARD_PATIENCE: std::time::Duration = std::time::Duration::from_millis(1200);

/// The wait before the next try of a clipboard call, after `waited` so far and a last wait of `last` (none at the
/// first): 5 ms (a clipboard manager is usually done by then), doubling to at most 200 ms; None once
/// [`CLIPBOARD_PATIENCE`] is spent.
fn clipboard_pause(waited: std::time::Duration, last: Option<std::time::Duration>) -> Option<std::time::Duration> {
    use std::time::Duration;
    if waited >= CLIPBOARD_PATIENCE {
        return None;
    }
    let pause = last.map_or(Duration::from_millis(5), |last| {
        (last * 2).min(Duration::from_millis(200))
    });
    Some(pause.min(CLIPBOARD_PATIENCE - waited))
}

/// Tries `attempt` until it is done with something other than a busy clipboard or [`CLIPBOARD_PATIENCE`] is spent,
/// waiting with `pause` between tries.
async fn patiently<T, A, AF, P, PF>(mut attempt: A, mut pause: P) -> Result<T, String>
where
    A: FnMut() -> AF,
    AF: std::future::Future<Output = Result<T, String>>,
    P: FnMut(std::time::Duration) -> PF,
    PF: std::future::Future<Output = ()>,
{
    let (mut waited, mut last) = (std::time::Duration::ZERO, None);
    loop {
        match attempt().await {
            Err(e) if e == CLIPBOARD_BUSY => match clipboard_pause(waited, last) {
                Some(wait) => {
                    pause(wait).await;
                    waited += wait;
                    last = Some(wait);
                }
                None => return Err(e),
            },
            done => return done,
        }
    }
}

/// A clipboard call on the UI thread (see [`on_main`]), tried again while another app holds the clipboard. A try
/// never waits on the UI thread; the waits between tries are spent off it.
async fn on_main_clipboard<T, F>(window: &Window, f: F) -> Result<T, String>
where
    T: Send + 'static,
    F: Fn() -> Result<T, String> + Clone + Send + 'static,
{
    patiently(
        || on_main(window, f.clone()),
        |wait| async move {
            let _ = blocking(move || {
                std::thread::sleep(wait);
                Ok(())
            })
            .await;
        },
    )
    .await
}

/// Says what became of each item, for undoing it. Nothing is written into a zip or 7z archive, or
/// taken out of one this way (Windows' own zip folders would): archives open read-only, and what's
/// copied out of them is extracted first (`archive::archive_stage`).
pub async fn file_op(window: Window, op: FileOp) -> Result<Performed, String> {
    let owner = owner(&window);
    blocking(move || {
        // A Windows share Glint has a connection for is signed in to first (remote/smb.rs).
        let touched: Vec<&str> = match &op {
            FileOp::Copy { sources, dest } | FileOp::Move { sources, dest } => {
                sources.iter().map(String::as_str).chain([dest.as_str()]).collect()
            }
            FileOp::Delete { paths, .. } | FileOp::Purge { paths } => paths.iter().map(String::as_str).collect(),
            FileOp::Rename { path, .. } => vec![path.as_str()],
            FileOp::MoveBack { items } | FileOp::Restore { items } | FileOp::CopyInto { items } => items
                .iter()
                .flat_map(|b| [b.path.as_str(), b.folder.as_str()])
                .collect(),
        };
        crate::remote::smb::ensure_all(touched)?;
        let touches_archive = match &op {
            FileOp::Copy { sources, dest } | FileOp::Move { sources, dest } => {
                archive::is_read_only(dest) || sources.iter().any(|s| archive::is_inside(s))
            }
            FileOp::Delete { paths, .. } | FileOp::Purge { paths } => paths.iter().any(|p| archive::is_inside(p)),
            FileOp::Rename { path, .. } => archive::is_inside(path),
            FileOp::MoveBack { items } | FileOp::Restore { items } | FileOp::CopyInto { items } => items
                .iter()
                .any(|b| archive::is_inside(&b.path) || archive::is_read_only(&b.folder)),
        };
        if touches_archive {
            return Err(crate::fsx::READ_ONLY.into());
        }
        // A shadow copy (previous versions: versions.rs) can't change, and Windows' file engine can't
        // read from one: what's copied out of it is copied here.
        let shadow = crate::versions::is_shadow;
        let changes_shadow = match &op {
            FileOp::Copy { dest, .. } => shadow(dest),
            FileOp::Move { sources, dest } => shadow(dest) || sources.iter().any(|s| shadow(s)),
            FileOp::Delete { paths, .. } | FileOp::Purge { paths } => paths.iter().any(|p| shadow(p)),
            FileOp::Rename { path, .. } => shadow(path),
            FileOp::MoveBack { items } | FileOp::Restore { items } | FileOp::CopyInto { items } => items
                .iter()
                .any(|b| shadow(&b.folder) || (!matches!(op, FileOp::CopyInto { .. }) && shadow(&b.path))),
        };
        if changes_shadow {
            return Err("Previous versions are read-only: copy what you need out of them".into());
        }
        if let FileOp::Copy { sources, dest } = &op
            && sources.iter().any(|s| shadow(s))
        {
            return crate::versions::copy_out(sources, dest);
        }
        if let FileOp::CopyInto { items } = &op
            && items.iter().any(|b| shadow(&b.path))
        {
            return crate::versions::copy_into(items);
        }
        // A preview handler may hold the file open: what's moved, renamed or deleted goes from the preview first.
        let leaving: Vec<String> = match &op {
            FileOp::Move { sources, .. } => sources.clone(),
            FileOp::Delete { paths, .. } | FileOp::Purge { paths } => paths.clone(),
            FileOp::Rename { path, .. } => vec![path.clone()],
            FileOp::MoveBack { items } => items.iter().map(|b| b.path.clone()).collect(),
            FileOp::Copy { .. } | FileOp::Restore { .. } | FileOp::CopyInto { .. } => Vec::new(),
        };
        if !leaving.is_empty() {
            crate::host::previews::release(&leaving);
        }
        imp::file_op(owner, op)
    })
    .await
}

/// Moves `paths` to the Recycle Bin without asking first (pictures Convert replaced): where each went.
pub(crate) fn recycle(owner: isize, paths: Vec<String>) -> Result<Performed, String> {
    imp::file_op(
        owner,
        FileOp::Delete {
            paths,
            permanent: false,
            confirm: false,
        },
    )
}

/// A move, rename or Undo an AI agent asked for (and you allowed: agents.rs), through Windows' file engine.
pub(crate) fn agent_op(owner: isize, op: FileOp) -> Result<Performed, String> {
    imp::file_op(owner, op)
}

/// Puts items back from the Recycle Bin, with no window to ask from (a folder rule's Undo).
pub(crate) fn restore(items: Vec<Back>) -> Result<Performed, String> {
    imp::file_op(0, FileOp::Restore { items })
}

/// The files on the clipboard (copied or cut), if any; what extracted copies may not be deleted for. Asked off the
/// UI thread, so while another app holds the clipboard it is tried again a few times with a moment between: a
/// clipboard that is busy isn't one with nothing on it.
pub fn clipboard_paths() -> Vec<String> {
    let mut tries = 0;
    loop {
        match imp::clipboard_files(0) {
            Err(busy) if busy == CLIPBOARD_BUSY && tries < 3 => {
                tries += 1;
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            read => return read.ok().flatten().map(|files| files.paths).unwrap_or_default(),
        }
    }
}

/// Puts files on the clipboard the way Explorer does, so they can be pasted there too.
pub async fn clipboard_set_files(window: Window, paths: Vec<String>, cut: bool) -> Result<(), String> {
    let owner = owner(&window);
    on_main_clipboard(&window, move || imp::set_clipboard_files(owner, &paths, cut)).await
}

/// Files copied or cut here or in Explorer, if the clipboard holds any.
pub async fn clipboard_get_files(window: Window) -> Result<Option<ClipboardFiles>, String> {
    let owner = owner(&window);
    on_main_clipboard(&window, move || imp::clipboard_files(owner)).await
}

/// What can be pasted as a file when the clipboard holds no files.
pub enum Clip {
    /// A PNG as browsers and the Snipping Tool put one there.
    Png(Vec<u8>),
    /// A device-independent bitmap (CF_DIBV5 or CF_DIB): a screenshot, Paint's.
    Bitmap(Vec<u8>),
    Text(String),
}

/// Paste when the clipboard holds no files: its picture or its text as a new file in `folder`,
/// "Pasted image <date and time>.png" (a bitmap Glint can't make a PNG of, .bmp) or "Pasted text
/// <date and time>.txt" (UTF-8), with " (2)" and so on when that's taken. The file made, or None when
/// there's nothing to paste.
pub async fn clipboard_paste_file(window: Window, folder: String) -> Result<Option<String>, String> {
    let owner = owner(&window);
    let Some(clip) = on_main_clipboard(&window, move || imp::clipboard_content(owner)).await? else {
        return Ok(None);
    };
    blocking(move || {
        let stamp = chrono::Local::now().format("%Y-%m-%d %H%M%S");
        let (name, bytes) = match clip {
            Clip::Png(png) => (format!("Pasted image {stamp}.png"), png),
            Clip::Bitmap(dib) => match dib_to_png(&dib) {
                Some(png) => (format!("Pasted image {stamp}.png"), png),
                None => (format!("Pasted image {stamp}.bmp"), dib_to_bmp(&dib)),
            },
            Clip::Text(text) => (format!("Pasted text {stamp}.txt"), text.into_bytes()),
        };
        let path = crate::fsx::create_numbered(&folder, &name, false)?;
        if let Err(e) = std::fs::write(&path, &bytes) {
            let _ = std::fs::remove_file(&path);
            return Err(crate::fsx::file_error(e));
        }
        Ok(Some(path))
    })
    .await
}

/// A DIB (a BITMAPINFOHEADER, or its V4 or V5 form, then the pixels) as a .bmp file: the file header
/// before it, which says where the pixels start.
fn dib_to_bmp(dib: &[u8]) -> Vec<u8> {
    let pixels = 14 + dib_pixels_at(dib).unwrap_or(dib.len().min(40));
    let mut bmp = Vec::with_capacity(14 + dib.len());
    bmp.extend(b"BM");
    bmp.extend(((14 + dib.len()) as u32).to_le_bytes());
    bmp.extend([0; 4]);
    bmp.extend((pixels as u32).to_le_bytes());
    bmp.extend(dib);
    bmp
}

/// Where a DIB's pixels start: after its header, the three colour masks a 40-byte header with
/// BI_BITFIELDS has after it, and its palette. A V4 or V5 header has the masks in it, but the CF_DIBV5
/// Windows makes of a bitmap repeats them after it too, when there's room for them.
fn dib_pixels_at(dib: &[u8]) -> Option<usize> {
    let u16_at = |at: usize| Some(u16::from_le_bytes(dib.get(at..at + 2)?.try_into().ok()?));
    let u32_at = |at: usize| Some(u32::from_le_bytes(dib.get(at..at + 4)?.try_into().ok()?));
    let header = u32_at(0)? as usize;
    let (width, height) = (u32_at(4)? as i32, u32_at(8)? as i32);
    let (bits, compression, used) = (u16_at(14)?, u32_at(16)?, u32_at(32)? as usize);
    let image = (width.unsigned_abs() as usize * bits as usize).div_ceil(32) * 4 * height.unsigned_abs() as usize;
    let repeated = header >= 108 && dib.get(header..header + 12) == dib.get(40..52) && dib.len() >= header + 12 + image;
    let masks = if compression == 3 && (header == 40 || repeated) {
        12
    } else {
        0
    };
    let palette = if used > 0 {
        used
    } else if bits <= 8 {
        1 << bits
    } else {
        0
    };
    Some(header + masks + 4 * palette)
}

/// A 24- or 32-bit DIB as a PNG; None for any other kind (paletted, 16-bit, compressed) or one that
/// doesn't hold what its header says. 32-bit pixels keep their alpha when a V4 or V5 header says
/// they have one and some pixel isn't fully transparent (plain 32-bit DIBs leave it 0).
fn dib_to_png(dib: &[u8]) -> Option<Vec<u8>> {
    let u16_at = |at: usize| Some(u16::from_le_bytes(dib.get(at..at + 2)?.try_into().ok()?));
    let u32_at = |at: usize| Some(u32::from_le_bytes(dib.get(at..at + 4)?.try_into().ok()?));
    let header = u32_at(0)? as usize;
    let (width, height) = (u32_at(4)? as i32, u32_at(8)? as i32);
    let (bits, compression) = (u16_at(14)?, u32_at(16)?);
    let bitfields = compression == 3;
    if header < 40 || !(compression == 0 || (bitfields && bits == 32)) || !(bits == 24 || bits == 32) {
        return None;
    }
    // A standard 32-bit layout only: blue, green, red (and alpha) bytes.
    if bitfields && (u32_at(40)?, u32_at(44)?, u32_at(48)?) != (0x00ff_0000, 0x0000_ff00, 0x0000_00ff) {
        return None;
    }
    let (w, h) = (width.unsigned_abs() as usize, height.unsigned_abs() as usize);
    if w == 0 || h == 0 || w > 32_768 || h > 32_768 {
        return None;
    }
    let step = bits as usize / 8;
    let stride = (w * bits as usize).div_ceil(32) * 4;
    let start = dib_pixels_at(dib)?;
    let pixels = dib.get(start..start.checked_add(stride.checked_mul(h)?)?)?;
    let alpha_mask = if header >= 108 { u32_at(52)? } else { 0 };
    let mut rgba = Vec::with_capacity(w * h * 4);
    // Bottom-up unless the height is negative.
    for row in 0..h {
        let line = if height > 0 { h - 1 - row } else { row };
        for px in pixels[line * stride..][..w * step].chunks_exact(step) {
            rgba.extend([px[2], px[1], px[0], if step == 4 { px[3] } else { 255 }]);
        }
    }
    if step == 4 && (alpha_mask != 0xff00_0000 || rgba.iter().skip(3).step_by(4).all(|&a| a == 0)) {
        rgba.iter_mut().skip(3).step_by(4).for_each(|a| *a = 255);
    }
    let mut png = Vec::new();
    let mut encoder = png::Encoder::new(&mut png, w as u32, h as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header().ok()?.write_image_data(&rgba).ok()?;
    Some(png)
}

pub async fn clipboard_clear(window: Window) -> Result<(), String> {
    let owner = owner(&window);
    on_main_clipboard(&window, move || imp::clear_clipboard(owner)).await
}

/// Explorer's Properties dialog.
pub async fn show_properties(window: Window, path: String) -> Result<(), String> {
    let owner = owner(&window);
    on_main(&window, move || imp::show_properties(owner, &path)).await
}

/// Opens a file as a double-click in File Explorer does: the shell's own default action, from a
/// thread with COM set up and the window as owner, so app-store apps, programs that ask for
/// administrator approval and shortcuts all open as they do there, and a type no app opens yet gets
/// Windows' app picker. A shortcut to a folder comes back as that folder, for the tab to open.
pub async fn open_item(window: Window, path: String) -> Result<Option<String>, String> {
    let owner = owner(&window);
    blocking(move || imp::open_item(owner, path)).await
}

/// Windows' "Open with" app picker.
pub async fn open_with(window: Window, path: String) -> Result<(), String> {
    let owner = owner(&window);
    blocking(move || imp::open_with(owner, path)).await
}

/// Runs a program or script as administrator, as File Explorer's "Run as administrator" does: Windows
/// asks for approval, and declining it is no error. It starts in the folder it's in.
pub async fn run_as_admin(window: Window, path: String) -> Result<(), String> {
    let owner = owner(&window);
    blocking(move || imp::run_as_admin(owner, path)).await
}

/// Drags files out of the window (into Explorer, a mail, a chat…) with the shell's own drag data,
/// as Explorer does. Must start while the mouse button is down; resolves once the drop or cancel
/// happens with "copy", "move", "link" or "none", or with "released" when the button was already up.
/// `copy_only` offers only a copy (files extracted from an archive, which are copies anyway).
pub async fn start_drag(window: Window, paths: Vec<String>, copy_only: Option<bool>) -> Result<String, String> {
    let owner = owner(&window);
    let copy_only = copy_only.unwrap_or(false);
    on_main(&window, move || imp::start_drag(owner, &paths, copy_only)).await
}

/// The shell's data object for `paths`, with the drag card (windows only; UI thread).
#[cfg(windows)]
pub(crate) fn drag_data(paths: &[String]) -> Result<windows::Win32::System::Com::IDataObject, String> {
    imp::drag_data(paths)
}

/// Opens Windows Terminal in `path`, or a Command Prompt where Terminal isn't installed.
pub async fn open_terminal(path: String) -> Result<(), String> {
    blocking(move || imp::open_terminal(&path)).await
}

/// Opens the native Windows 11 Share flyout (Nearby Sharing, Phone Link, Outlook, Teams…) for `paths`.
pub async fn windows_share(window: Window, paths: Vec<String>) -> Result<(), String> {
    let owner = owner(&window);
    on_main(&window, move || imp::windows_share(owner, &paths)).await
}

/// Ejects a drive: a USB drive made safe to remove, a mounted disc image, a disc.
pub async fn eject_drive(window: Window, path: String) -> Result<(), String> {
    let owner = owner(&window);
    blocking(move || imp::eject_drive(owner, &path)).await
}

/// Mounts a `.iso`, `.img`, `.vhd` or `.vhdx` image as a drive: the drive (`"F:\\"`), if one shows up.
pub async fn mount_disk_image(window: Window, path: String) -> Result<Option<String>, String> {
    let owner = owner(&window);
    blocking(move || imp::mount_disk_image(owner, &path)).await
}

/// Whether opening a disc or disk image mounts it (Windows' own Mount is its default app).
pub async fn mounts_by_default(path: String) -> Result<bool, String> {
    blocking(move || Ok(imp::mounts_by_default(&path))).await
}

/// Cloud files (OneDrive's, iCloud's, Dropbox's): `state` "keep" keeps them on this device (Always keep
/// on this device), "free" frees up their space (online only), and "auto" leaves them on this device
/// until Windows frees up space. Their app does it, told by their attributes.
pub async fn set_cloud_pin(paths: Vec<String>, state: String) -> Result<(), String> {
    blocking(move || imp::set_cloud_pin(&paths, &state)).await
}

/// Sets `path` as the Windows desktop wallpaper (`SPI_SETDESKWALLPAPER`).
pub async fn set_desktop_wallpaper(path: String) -> Result<(), String> {
    blocking(move || imp::set_desktop_wallpaper(&path)).await
}

/// Turns a picture a quarter clockwise, or back, in place (a JPEG by its EXIF orientation, losslessly).
pub async fn rotate_image(path: String, clockwise: bool) -> Result<(), String> {
    blocking(move || imp::rotate_image(&path, clockwise)).await
}

/// The folders inside a folder that Windows copied or moved to another drive: its engine takes a
/// file's streams along and never a folder's, so the marks of the folders inside are read and given here.
mod inner {
    use glint_model::marks::Marks;
    use std::path::{Path, PathBuf};

    /// A source's folders that hold marks of their own, by path under the source.
    pub type Inside = Vec<(String, Vec<(PathBuf, Marks)>)>;

    /// The walk stops at this many folders a source.
    // Known limit: past 50,000 folders a source, the rest keep nothing. A background pass would reach them, if that
    // ever falls short.
    const WALK_MAX: usize = 50_000;

    /// Another computer's path (`\\\\server\\share`, `\\\\?\\UNC\\...`): a walk there is a slow round trip a folder,
    /// so it is not started.
    fn is_remote(path: &Path) -> bool {
        let s = path.to_string_lossy();
        let local_prefix = s.starts_with("\\\\?\\") && !s.to_ascii_uppercase().starts_with("\\\\?\\UNC\\");
        s.starts_with("\\\\") && !local_prefix && !s.starts_with("\\\\.\\")
    }

    /// Whether the entry is a real folder: never a symlink, a junction or any other reparse point.
    fn plain_dir(entry: &std::fs::DirEntry) -> bool {
        let Ok(kind) = entry.file_type() else { return false };
        if !kind.is_dir() || kind.is_symlink() {
            return false;
        }
        !reparse_point(entry)
    }

    #[cfg(windows)]
    fn reparse_point(entry: &std::fs::DirEntry) -> bool {
        use std::os::windows::fs::MetadataExt;
        const REPARSE_POINT: u32 = 0x400;
        entry
            .metadata()
            .map_or(true, |m| m.file_attributes() & REPARSE_POINT != 0)
    }

    #[cfg(not(windows))]
    fn reparse_point(_: &std::fs::DirEntry) -> bool {
        false
    }

    /// The folders under `root` (not `root` itself) with marks of their own, as `read` says.
    fn walk(root: &Path, read: &dyn Fn(&str) -> Marks) -> Vec<(PathBuf, Marks)> {
        let mut found = Vec::new();
        if is_remote(root) {
            return found;
        }
        let (mut stack, mut seen) = (vec![PathBuf::new()], 0usize);
        while let Some(under) = stack.pop() {
            let Ok(entries) = std::fs::read_dir(root.join(&under)) else {
                continue;
            };
            for entry in entries.flatten().filter(plain_dir) {
                seen += 1;
                if seen > WALK_MAX {
                    return found;
                }
                let rel = under.join(entry.file_name());
                let marks = read(&root.join(&rel).to_string_lossy());
                if !marks.is_empty() {
                    found.push((rel.clone(), marks));
                }
                stack.push(rel);
            }
        }
        found
    }

    /// The marks of the folders inside each of `roots` that is a folder (the roots' own are carried elsewhere).
    pub fn read_inside(roots: &[&str], read: &dyn Fn(&str) -> Marks) -> Inside {
        roots
            .iter()
            .filter(|r| Path::new(r).is_dir())
            .map(|r| (r.to_string(), walk(Path::new(r), read)))
            .filter(|(_, folders)| !folders.is_empty())
            .collect()
    }

    /// A move's reading, before the engine runs: only the `(source, destination folder)` pairs on different
    /// volumes (on one a move is a rename and nothing is lost: it costs nothing there).
    pub fn read_before_move(
        moves: &[(&str, &str)],
        same_volume: &dyn Fn(&str, &str) -> bool,
        read: &dyn Fn(&str) -> Marks,
    ) -> Inside {
        let far: Vec<&str> = moves
            .iter()
            .filter(|(from, to)| !same_volume(from, to))
            .map(|(from, _)| *from)
            .collect();
        read_inside(&far, read)
    }

    /// Gives each folder under a pair's destination, at the place it had under the source, the marks it had, where
    /// that folder is there and `read` finds it none (a folder merged into, or one that kept its streams).
    pub fn give_inside(
        pairs: &[(String, String)],
        inside: &Inside,
        read: &dyn Fn(&str) -> Marks,
        give: &dyn Fn(&str, &Marks),
    ) {
        let same = |a: &str, b: &str| a.trim_end_matches('\\').eq_ignore_ascii_case(b.trim_end_matches('\\'));
        for (from, to) in pairs {
            let Some((_, folders)) = inside.iter().find(|(root, _)| same(root, from)) else {
                continue;
            };
            for (rel, marks) in folders {
                let target = Path::new(to).join(rel);
                if target.is_dir() {
                    let target = target.to_string_lossy();
                    if read(&target).is_empty() {
                        give(&target, marks);
                    }
                }
            }
        }
    }

    /// Whether two paths are on one volume, by the volume serial number of a handle on each (or on its folder when
    /// it isn't there yet). A handle is on the volume the path really leads to, so a mounted folder is on the
    /// volume mounted there; two shares are told apart by their serials (one share is one volume). When either
    /// can't be asked the answer is no: the folders are read, which costs a walk and loses nothing.
    #[cfg(windows)]
    pub fn same_volume(a: &str, b: &str) -> bool {
        use std::os::windows::fs::OpenOptionsExt;
        use std::os::windows::io::AsRawHandle;
        use windows::Win32::Foundation::HANDLE;
        use windows::Win32::Storage::FileSystem::{BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle};
        const FILE_READ_ATTRIBUTES: u32 = 0x80;
        const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
        let serial = |path: &str| -> Option<u32> {
            let path = Path::new(path);
            let open = |p: &Path| {
                std::fs::OpenOptions::new()
                    .access_mode(FILE_READ_ATTRIBUTES)
                    .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
                    .open(p)
                    .ok()
            };
            let file = path.ancestors().take(2).find_map(open)?;
            let mut info = BY_HANDLE_FILE_INFORMATION::default();
            // SAFETY: the handle is open for the call and `info` is a live local.
            unsafe { GetFileInformationByHandle(HANDLE(file.as_raw_handle()), &mut info) }.ok()?;
            Some(info.dwVolumeSerialNumber)
        };
        matches!((serial(a), serial(b)), (Some(x), Some(y)) if x == y)
    }

    #[cfg(not(windows))]
    pub fn same_volume(_: &str, _: &str) -> bool {
        false
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::cell::RefCell;
        use std::collections::HashMap;
        use std::sync::atomic::{AtomicUsize, Ordering};

        fn folder() -> PathBuf {
            static N: AtomicUsize = AtomicUsize::new(0);
            let d = std::env::temp_dir().join(format!(
                "glint-inner-{}-{}",
                std::process::id(),
                N.fetch_add(1, Ordering::Relaxed)
            ));
            let _ = std::fs::remove_dir_all(&d);
            let _ = std::fs::create_dir_all(&d);
            d
        }

        fn marked(label: &str) -> Marks {
            Marks {
                label: Some(label.into()),
                ..Marks::default()
            }
        }

        /// Marks by lowercase path, standing for the real homes.
        #[derive(Default)]
        struct Fake(RefCell<HashMap<String, Marks>>);

        impl Fake {
            fn put(&self, path: &Path, marks: Marks) {
                self.0.borrow_mut().insert(path.to_string_lossy().to_lowercase(), marks);
            }
            fn read(&self, path: &str) -> Marks {
                self.0.borrow().get(&path.to_lowercase()).cloned().unwrap_or_default()
            }
            fn give(&self, path: &str, marks: &Marks) {
                self.0.borrow_mut().insert(path.to_lowercase(), marks.clone());
            }
        }

        fn pair(a: &Path, b: &Path) -> (String, String) {
            (a.to_string_lossy().into_owned(), b.to_string_lossy().into_owned())
        }

        /// `src\a\b\c` with a label on `b` and a comment on `c`.
        fn tree(fake: &Fake) -> PathBuf {
            let src = folder();
            std::fs::create_dir_all(src.join("a").join("b").join("c")).unwrap();
            fake.put(&src.join("a").join("b"), marked("Red"));
            fake.put(
                &src.join("a").join("b").join("c"),
                Marks {
                    comment: Some("note".into()),
                    ..Marks::default()
                },
            );
            src
        }

        #[test]
        fn the_folders_inside_a_copy_get_their_marks_and_one_that_has_its_own_keeps_them() {
            let fake = Fake::default();
            let (src, dst) = (tree(&fake), folder());
            let (from, to) = (src.join("a"), dst.join("a"));
            std::fs::create_dir_all(to.join("b").join("c")).unwrap();
            fake.put(&to.join("b").join("c"), marked("Theirs"));
            let inside = read_inside(&[&from.to_string_lossy()], &|p| fake.read(p));
            give_inside(&[pair(&from, &to)], &inside, &|p| fake.read(p), &|p, m| fake.give(p, m));
            assert_eq!(fake.read(&to.join("b").to_string_lossy()), marked("Red"));
            assert_eq!(fake.read(&to.join("b").join("c").to_string_lossy()), marked("Theirs"));
            assert_eq!(
                fake.read(&from.join("b").to_string_lossy()),
                marked("Red"),
                "a copy leaves the original"
            );
            let _ = std::fs::remove_dir_all(&src);
            let _ = std::fs::remove_dir_all(&dst);
        }

        #[test]
        fn a_move_reads_before_the_source_goes_and_gives_under_where_it_went() {
            let fake = Fake::default();
            let (src, dst) = (tree(&fake), folder());
            let (from, to) = (src.join("a"), dst.join("a"));
            let far = |_: &str, _: &str| false;
            let inside = read_before_move(&[(&from.to_string_lossy(), &dst.to_string_lossy())], &far, &|p| {
                fake.read(p)
            });
            std::fs::rename(&from, &to).unwrap();
            fake.0.borrow_mut().clear();
            give_inside(&[pair(&from, &to)], &inside, &|p| fake.read(p), &|p, m| fake.give(p, m));
            assert_eq!(fake.read(&to.join("b").to_string_lossy()), marked("Red"));
            assert_eq!(
                fake.read(&to.join("b").join("c").to_string_lossy()).comment.as_deref(),
                Some("note")
            );
            let _ = std::fs::remove_dir_all(&src);
            let _ = std::fs::remove_dir_all(&dst);
        }

        #[test]
        fn two_paths_on_one_volume_are_told_so_and_for_them_a_move_reads_nothing() {
            let fake = Fake::default();
            let (src, dst) = (tree(&fake), folder());
            let (from, there) = (
                src.join("a").to_string_lossy().into_owned(),
                dst.join("not-yet").to_string_lossy().into_owned(),
            );
            if !same_volume(&from, &there) {
                // Not an answer this run can give (the volume can't be asked): nothing to assert.
                return;
            }
            let reads = RefCell::new(0);
            let counted = |p: &str| {
                *reads.borrow_mut() += 1;
                fake.read(p)
            };
            let inside = read_before_move(&[(&from, &dst.to_string_lossy())], &same_volume, &counted);
            assert!(inside.is_empty());
            assert_eq!(*reads.borrow(), 0);
            let _ = std::fs::remove_dir_all(&src);
            let _ = std::fs::remove_dir_all(&dst);
        }

        #[test]
        fn another_computers_paths_are_not_walked() {
            assert!(is_remote(Path::new("\\\\server\\share\\a")));
            assert!(is_remote(Path::new("\\\\?\\UNC\\server\\share\\a")));
            assert!(!is_remote(Path::new("\\\\?\\C:\\a")));
            assert!(!is_remote(Path::new("C:\\a")));
        }

        #[test]
        fn a_junction_inside_the_source_is_not_walked_into() {
            let fake = Fake::default();
            let src = tree(&fake);
            let outside = folder();
            std::fs::create_dir(outside.join("deep")).unwrap();
            fake.put(&outside.join("deep"), marked("Elsewhere"));
            let link = src.join("a").join("link");
            let made = std::process::Command::new("cmd")
                .args([
                    "/C",
                    "mklink",
                    "/J",
                    &link.to_string_lossy(),
                    &outside.to_string_lossy(),
                ])
                .output()
                .is_ok_and(|o| o.status.success());
            if made {
                let found = walk(&src.join("a"), &|p| fake.read(p));
                let names: Vec<String> = found.iter().map(|(r, _)| r.to_string_lossy().into_owned()).collect();
                assert_eq!(names.len(), 2, "{names:?}");
                assert!(names.iter().all(|n| !n.contains("link")), "{names:?}");
                let _ = std::fs::remove_dir(&link);
            } // else a junction can't be made here (not Windows, or no right): nothing to assert
            let _ = std::fs::remove_dir_all(&src);
            let _ = std::fs::remove_dir_all(&outside);
        }
    }
}

#[cfg(windows)]
mod imp {
    use super::{Clip, ClipboardFiles, Done, FileOp, Performed};
    use std::cell::RefCell;
    use std::collections::HashSet;
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::process::CommandExt;
    use std::path::Path;
    use std::process::Command;
    use std::sync::{Arc, Condvar, Mutex};
    use std::time::Duration;
    use windows::Win32::Foundation::{
        COLORREF, ERROR_ACCESS_DENIED, ERROR_CANCELLED, ERROR_FILE_NOT_FOUND, ERROR_NO_ASSOCIATION,
        ERROR_PATH_NOT_FOUND, GlobalFree, HANDLE, HGLOBAL, HWND, LPARAM, POINT, SIZE,
    };
    use windows::Win32::Graphics::Gdi::{
        BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC,
        DeleteObject, GetDIBits, GetObjectW, HBITMAP, HGDIOBJ,
    };
    use windows::Win32::System::Com::{
        CLSCTX_ALL, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoCreateInstance,
        CoInitializeEx, CoTaskMemFree, CoUninitialize, IBindCtx, IDataObject, IPersistFile, STGM_READ,
    };
    use windows::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
        RegisterClipboardFormatW, SetClipboardData,
    };
    use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock};
    use windows::Win32::System::Ole::{CF_HDROP, DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_MOVE, IDropSource};
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON};
    use windows::Win32::UI::Shell::Common::ITEMIDLIST;
    use windows::Win32::UI::Shell::{
        BHID_DataObject, DROPFILES, DSH_ALLOWDROPDESCRIPTIONTEXT, DragQueryFileW, FILEOPERATION_FLAGS, FOF_ALLOWUNDO,
        FOF_NOCONFIRMATION, FOF_NOCONFIRMMKDIR, FOF_RENAMEONCOLLISION, FOF_WANTNUKEWARNING, FOFX_RECYCLEONDELETE,
        FileOperation, HDROP, IDragSourceHelper2, IFileOperation, IFileOperationProgressSink,
        IFileOperationProgressSink_Impl, ILCreateFromPathW, ILFree, IShellItem, IShellItemImageFactory, IShellLinkW,
        OAIF_ALLOW_REGISTRATION, OAIF_EXEC, OAIF_REGISTER_EXT, OPENASINFO, SEE_MASK_FLAG_NO_UI, SEE_MASK_INVOKEIDLIST,
        SEE_MASK_NOASYNC, SHARD_PATHW, SHAddToRecentDocs, SHCreateItemFromParsingName,
        SHCreateShellItemArrayFromIDLists, SHDRAGIMAGE, SHDoDragDrop, SHELLEXECUTEINFOW, SHOP_FILEPATH,
        SHObjectProperties, SHOpenWithDialog, SIGDN, SIGDN_DESKTOPABSOLUTEPARSING, SIGDN_FILESYSPATH, SIIGBF_ICONONLY,
        SIIGBF_INCACHEONLY, ShellExecuteExW, ShellLink,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetSystemMetrics, GetWindowThreadProcessId, IsWindowVisible, SM_SWAPBUTTON, SW_SHOWNORMAL,
        SetForegroundWindow,
    };
    use windows::core::{BOOL, ComObject, GUID, HRESULT, HSTRING, Interface, PCWSTR, Ref, implement, w};

    /// HRESULT for "cancelled" from the copy engine's progress dialog.
    const COPYENGINE_E_USER_CANCELLED: i32 = 0x8027_0000_u32 as i32;

    /// Visible top-level windows of this process.
    fn visible_windows() -> HashSet<isize> {
        /// What `EnumWindows` calls for each top-level window: the visible ones of this process are kept.
        ///
        /// # Safety
        /// `state` must be the address of a `(u32, HashSet<isize>)` that is alive and that nothing else uses while this
        /// runs.
        unsafe extern "system" fn collect(window: HWND, state: LPARAM) -> BOOL {
            // SAFETY: this function's contract: `state` is the pair `visible_windows` lends for the enumeration.
            let (pid, found) = unsafe { &mut *(state.0 as *mut (u32, HashSet<isize>)) };
            let mut owner = 0;
            // SAFETY: the window handle goes by value, and `owner` is a local the call writes.
            unsafe { GetWindowThreadProcessId(window, Some(&mut owner)) };
            // SAFETY: the call takes a window handle by value; one whose window is gone answers false.
            if owner == *pid && unsafe { IsWindowVisible(window) }.as_bool() {
                found.insert(window.0 as isize);
            }
            true.into()
        }
        let mut state = (std::process::id(), HashSet::new());
        // SAFETY: `state` outlives the call, and `collect` runs only during it, on this thread: the pointer it gets is
        // the only use of `state` meanwhile.
        unsafe {
            let _ = EnumWindows(Some(collect), LPARAM(&mut state as *mut _ as isize));
        }
        state.1
    }

    /// The copy engine shows its progress, "Replace or Skip Files" and confirmation dialogs from a
    /// thread of its own, unowned, so they can open behind our window. While `done` is false, bring each new
    /// one to the front like Explorer's (if we're not the foreground app, Windows flashes it instead).
    /// Waits on a Condvar first so quick operations (<100 ms) finish with zero sleep and no EnumWindows call.
    fn raise_new_dialogs(done: Arc<(Mutex<bool>, Condvar)>) -> std::thread::JoinHandle<()> {
        let ours = visible_windows();
        std::thread::spawn(move || {
            let (lock, wake) = &*done;
            let mut shown = ours.clone();
            let mut finished = lock.lock().unwrap_or_else(|e| e.into_inner());
            while !*finished {
                let (guard, _) = wake
                    .wait_timeout(finished, Duration::from_millis(100))
                    .unwrap_or_else(|e| e.into_inner());
                finished = guard;
                if *finished {
                    break;
                }
                drop(finished);
                let now = visible_windows();
                for &window in now.difference(&shown) {
                    // SAFETY: the handle goes by value; one whose window is gone makes the call fail.
                    unsafe {
                        let _ = SetForegroundWindow(HWND(window as *mut _));
                    }
                }
                // A dialog that closes and opens again (the next conflict) is raised again.
                shown = now.union(&ours).copied().collect();
                finished = lock.lock().unwrap_or_else(|e| e.into_inner());
            }
        })
    }

    fn message(e: windows::core::Error) -> String {
        e.message()
    }

    fn hwnd(owner: isize) -> HWND {
        HWND(owner as *mut _)
    }

    /// Runs `f` on a fresh single-threaded COM apartment, which the shell's dialogs need.
    pub fn in_sta<T: Send + 'static>(f: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
        // SAFETY: COM is initialized on this new thread and, once that has succeeded, uninitialized on it after `f`,
        // which is all else the thread does.
        std::thread::spawn(move || unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE)
                .ok()
                .map_err(message)?;
            let result = f();
            CoUninitialize();
            result
        })
        .join()
        .map_err(|_| "The operation failed unexpectedly".to_string())?
    }

    /// The shell item for `path`.
    ///
    /// # Safety
    /// Must be called on a thread where COM is initialized.
    unsafe fn item(path: &str) -> Result<IShellItem, String> {
        // SAFETY: the path is a NUL-terminated HSTRING that lives through the call.
        unsafe {
            SHCreateItemFromParsingName(&HSTRING::from(path), None::<&IBindCtx>)
                .map_err(|e| format!("{path}: {}", e.message()))
        }
    }

    fn parent_is(path: &str, dir: &str) -> bool {
        Path::new(path).parent().is_some_and(|p| {
            p.to_string_lossy()
                .trim_end_matches('\\')
                .eq_ignore_ascii_case(dir.trim_end_matches('\\'))
        })
    }

    pub fn file_op(owner: isize, op: FileOp) -> Result<Performed, String> {
        // Marks kept beside the files or on this PC, and not in them, go where the items went (marks::carry). An
        // item in the Recycle Bin keeps its line where it was, for when it comes back.
        let moved = match &op {
            FileOp::Copy { .. } | FileOp::CopyInto { .. } => Some(false),
            FileOp::Move { .. } | FileOp::Rename { .. } | FileOp::MoveBack { .. } => Some(true),
            FileOp::Delete { .. } | FileOp::Restore { .. } | FileOp::Purge { .. } => None,
        };
        // A folder's own marks are in its own streams, and a move to another drive leaves those behind (Windows
        // makes the folder anew there): read before it goes, given to it where it went.
        let leaving: Vec<&str> = match &op {
            FileOp::Move { sources, .. } => sources.iter().map(String::as_str).collect(),
            FileOp::MoveBack { items } => items.iter().map(|back| back.path.as_str()).collect(),
            _ => Vec::new(),
        };
        let own: Vec<(String, glint_model::marks::Marks)> = leaving
            .into_iter()
            .filter(|path| Path::new(path).is_dir())
            .map(|path| (path.to_string(), crate::marks::carry::taken(path)))
            .filter(|(_, marks)| !marks.is_empty())
            .collect();
        // The folders inside a moved folder lose theirs the same way, but only when the move leaves the volume (on one
        // it is a rename and costs nothing here): read now, for afterwards the source is gone.
        let going: Vec<(&str, &str)> = match &op {
            FileOp::Move { sources, dest } => sources.iter().map(|s| (s.as_str(), dest.as_str())).collect(),
            FileOp::MoveBack { items } => items
                .iter()
                .map(|back| (back.path.as_str(), back.folder.as_str()))
                .collect(),
            _ => Vec::new(),
        };
        let inside = super::inner::read_before_move(&going, &super::inner::same_volume, &crate::marks::carry::taken);
        // SAFETY: `perform`'s contract: this is `in_sta`'s thread, a single-threaded apartment, and `owner` is the
        // caller's window or zero.
        let performed = in_sta(move || unsafe { perform(owner, op) })?;
        if let Some(moved) = moved {
            let pairs: Vec<(String, String)> = performed
                .items
                .iter()
                .filter_map(|done| Some((done.from.clone(), done.to.clone()?)))
                .collect();
            crate::marks::carry::carry(&pairs, moved);
            for (from, marks) in &own {
                let to = pairs
                    .iter()
                    .find(|(source, _)| source.eq_ignore_ascii_case(from))
                    .map(|(_, to)| to);
                // Only where it has none now: a folder that kept its streams, or one it was merged into, keeps its own.
                if let Some(to) = to.filter(|to| crate::marks::carry::taken(to).is_empty()) {
                    crate::marks::carry::given(to, marks);
                }
            }
            // A copy: the folders inside the originals, still there, give theirs to the copies' folders.
            let inside = if moved {
                inside
            } else {
                let roots: Vec<&str> = pairs.iter().map(|(from, _)| from.as_str()).collect();
                super::inner::read_inside(&roots, &crate::marks::carry::taken)
            };
            super::inner::give_inside(
                &pairs,
                &inside,
                &crate::marks::carry::taken,
                &crate::marks::carry::given,
            );
        }
        Ok(performed)
    }

    /// Hears from the copy engine what became of each item: where the copy, the moved or renamed
    /// item or the Recycle Bin entry ended up (after "Keep both" or a "- Copy" name, too).
    #[implement(IFileOperationProgressSink)]
    #[derive(Default)]
    struct Track {
        done: RefCell<Vec<Done>>,
    }

    impl Track {
        fn note(&self, item: Ref<IShellItem>, hr: HRESULT, created: Ref<IShellItem>, name: SIGDN) {
            if hr.is_err() {
                return;
            }
            if let Some(from) = item.as_ref().and_then(|i| display(i, SIGDN_FILESYSPATH)) {
                self.done.borrow_mut().push(Done {
                    from,
                    to: created.as_ref().and_then(|i| display(i, name)),
                });
            }
        }
    }

    #[allow(non_snake_case)]
    impl IFileOperationProgressSink_Impl for Track_Impl {
        fn StartOperations(&self) -> windows::core::Result<()> {
            Ok(())
        }
        fn FinishOperations(&self, _: HRESULT) -> windows::core::Result<()> {
            Ok(())
        }
        fn PreRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> windows::core::Result<()> {
            Ok(())
        }
        fn PostRenameItem(
            &self,
            _: u32,
            item: Ref<IShellItem>,
            _: &PCWSTR,
            hr: HRESULT,
            created: Ref<IShellItem>,
        ) -> windows::core::Result<()> {
            self.note(item, hr, created, SIGDN_FILESYSPATH);
            Ok(())
        }
        fn PreMoveItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR) -> windows::core::Result<()> {
            Ok(())
        }
        fn PostMoveItem(
            &self,
            _: u32,
            item: Ref<IShellItem>,
            _: Ref<IShellItem>,
            _: &PCWSTR,
            hr: HRESULT,
            created: Ref<IShellItem>,
        ) -> windows::core::Result<()> {
            self.note(item, hr, created, SIGDN_FILESYSPATH);
            Ok(())
        }
        fn PreCopyItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR) -> windows::core::Result<()> {
            Ok(())
        }
        fn PostCopyItem(
            &self,
            _: u32,
            item: Ref<IShellItem>,
            _: Ref<IShellItem>,
            _: &PCWSTR,
            hr: HRESULT,
            created: Ref<IShellItem>,
        ) -> windows::core::Result<()> {
            self.note(item, hr, created, SIGDN_FILESYSPATH);
            Ok(())
        }
        fn PreDeleteItem(&self, _: u32, _: Ref<IShellItem>) -> windows::core::Result<()> {
            Ok(())
        }
        fn PostDeleteItem(
            &self,
            _: u32,
            item: Ref<IShellItem>,
            hr: HRESULT,
            created: Ref<IShellItem>,
        ) -> windows::core::Result<()> {
            // A recycled item lives on in the Recycle Bin, which only its shell name reaches.
            self.note(item, hr, created, SIGDN_DESKTOPABSOLUTEPARSING);
            Ok(())
        }
        fn PreNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> windows::core::Result<()> {
            Ok(())
        }
        fn PostNewItem(
            &self,
            _: u32,
            _: Ref<IShellItem>,
            _: &PCWSTR,
            _: &PCWSTR,
            _: u32,
            _: HRESULT,
            _: Ref<IShellItem>,
        ) -> windows::core::Result<()> {
            Ok(())
        }
        fn UpdateProgress(&self, _: u32, _: u32) -> windows::core::Result<()> {
            Ok(())
        }
        fn ResetTimer(&self) -> windows::core::Result<()> {
            Ok(())
        }
        fn PauseTimer(&self) -> windows::core::Result<()> {
            Ok(())
        }
        fn ResumeTimer(&self) -> windows::core::Result<()> {
            Ok(())
        }
    }

    fn display(item: &IShellItem, name: SIGDN) -> Option<String> {
        // SAFETY: `item` is a live interface; the name it returns is a NUL-terminated string Windows allocated, copied
        // and then freed once with `CoTaskMemFree`.
        unsafe {
            let text = item.GetDisplayName(name).ok()?;
            let owned = text.to_string().ok();
            CoTaskMemFree(Some(text.0 as *const _));
            owned
        }
    }

    /// A recycled item is `$R…` in the Recycle Bin's folder, with its original path and deletion time
    /// in `$I…` next to it: once the `$R` file is back, that record goes too, as Restore does.
    fn forget_recycled(recycled: &str) {
        let path = Path::new(recycled);
        let in_bin = recycled.to_ascii_lowercase().contains("\\$recycle.bin\\");
        if let (true, Some(name)) = (
            in_bin,
            path.file_name()
                .and_then(|n| n.to_str())
                .and_then(|n| n.strip_prefix("$R")),
        ) {
            let _ = std::fs::remove_file(path.with_file_name(format!("$I{name}")));
        }
    }

    /// Does one file operation with the shell's own copy engine, its progress and its questions.
    ///
    /// # Safety
    /// Must be called on a thread in a single-threaded COM apartment (`in_sta`); `owner` must be zero or a window
    /// handle.
    unsafe fn perform(owner: isize, op: FileOp) -> Result<Performed, String> {
        // SAFETY: COM calls on this thread's apartment, on interfaces made here; `owner` is zero or a window of the
        // caller's.
        unsafe {
            // Either way, what's left of an item in the Recycle Bin is its `$I` record, which goes too.
            let restoring = matches!(op, FileOp::Restore { .. });
            let purging = matches!(op, FileOp::Purge { .. });
            let fo: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL).map_err(message)?;
            if owner != 0 {
                fo.SetOwnerWindow(hwnd(owner)).map_err(message)?;
            }
            let track = ComObject::new(Track::default());
            let cookie = fo
                .Advise(&track.to_interface::<IFileOperationProgressSink>())
                .map_err(message)?;
            let sink = None::<&IFileOperationProgressSink>;
            let none = FILEOPERATION_FLAGS(0);
            // The items asked for: the engine reports what's inside folders too.
            let asked: Vec<String> = match &op {
                FileOp::Copy { sources, .. } | FileOp::Move { sources, .. } => sources.clone(),
                FileOp::Delete { paths, .. } | FileOp::Purge { paths } => paths.clone(),
                FileOp::Rename { path, .. } => vec![path.clone()],
                FileOp::MoveBack { items } | FileOp::Restore { items } | FileOp::CopyInto { items } => {
                    items.iter().map(|b| b.path.clone()).collect()
                }
            };
            match op {
                FileOp::MoveBack { items } | FileOp::Restore { items } => {
                    fo.SetOperationFlags(FOF_ALLOWUNDO | FOF_NOCONFIRMMKDIR)
                        .map_err(message)?;
                    for back in &items {
                        // As File Explorer restores: into the folder it was deleted from, made again if it's gone.
                        if restoring && !Path::new(&back.folder).exists() {
                            std::fs::create_dir_all(&back.folder).map_err(|e| format!("{}: {e}", back.folder))?;
                        }
                        fo.MoveItem(
                            &item(&back.path)?,
                            &item(&back.folder)?,
                            &HSTRING::from(back.name.as_str()),
                            sink,
                        )
                        .map_err(message)?;
                    }
                }
                FileOp::Purge { paths } => {
                    fo.SetOperationFlags(FOF_NOCONFIRMATION).map_err(message)?;
                    for path in &paths {
                        fo.DeleteItem(&item(path)?, sink).map_err(message)?;
                    }
                }
                FileOp::CopyInto { items } => {
                    fo.SetOperationFlags(FOF_ALLOWUNDO | FOF_NOCONFIRMMKDIR)
                        .map_err(message)?;
                    for each in &items {
                        fo.CopyItem(
                            &item(&each.path)?,
                            &item(&each.folder)?,
                            &HSTRING::from(each.name.as_str()),
                            sink,
                        )
                        .map_err(message)?;
                    }
                }
                FileOp::Copy { sources, dest } => {
                    // Pasting into the folder the files came from makes "name - Copy" duplicates, like Explorer.
                    let duplicate = sources.iter().all(|s| parent_is(s, &dest));
                    let rename = if duplicate { FOF_RENAMEONCOLLISION } else { none };
                    fo.SetOperationFlags(FOF_ALLOWUNDO | FOF_NOCONFIRMMKDIR | rename)
                        .map_err(message)?;
                    let folder = item(&dest)?;
                    for source in &sources {
                        fo.CopyItem(&item(source)?, &folder, PCWSTR::null(), sink)
                            .map_err(message)?;
                    }
                }
                FileOp::Move { sources, dest } => {
                    let sources: Vec<String> = sources.into_iter().filter(|s| !parent_is(s, &dest)).collect();
                    if sources.is_empty() {
                        let _ = fo.Unadvise(cookie);
                        return Ok(Performed {
                            completed: true,
                            items: Vec::new(),
                        });
                    }
                    fo.SetOperationFlags(FOF_ALLOWUNDO | FOF_NOCONFIRMMKDIR)
                        .map_err(message)?;
                    let folder = item(&dest)?;
                    for source in &sources {
                        fo.MoveItem(&item(source)?, &folder, PCWSTR::null(), sink)
                            .map_err(message)?;
                    }
                }
                FileOp::Delete {
                    paths,
                    permanent,
                    confirm,
                } => {
                    // Like Explorer: recycle without asking, but warn if something can't be recycled.
                    let flags = match (permanent, confirm) {
                        (true, _) => none,
                        (false, true) => FOF_ALLOWUNDO | FOFX_RECYCLEONDELETE,
                        (false, false) => {
                            FOF_ALLOWUNDO | FOFX_RECYCLEONDELETE | FOF_NOCONFIRMATION | FOF_WANTNUKEWARNING
                        }
                    };
                    fo.SetOperationFlags(flags).map_err(message)?;
                    for path in &paths {
                        fo.DeleteItem(&item(path)?, sink).map_err(message)?;
                    }
                }
                FileOp::Rename { path, name } => {
                    fo.SetOperationFlags(FOF_ALLOWUNDO).map_err(message)?;
                    fo.RenameItem(&item(&path)?, &HSTRING::from(name), sink)
                        .map_err(message)?;
                }
            }
            let done = Arc::new((Mutex::new(false), Condvar::new()));
            let raiser = raise_new_dialogs(done.clone());
            let performed = fo.PerformOperations();
            *done.0.lock().unwrap_or_else(|e| e.into_inner()) = true;
            done.1.notify_one();
            let _ = raiser.join();
            let _ = fo.Unadvise(cookie);
            let completed = match performed {
                Ok(()) => !fo.GetAnyOperationsAborted().is_ok_and(|aborted| aborted.as_bool()),
                Err(e) if e.code() == ERROR_CANCELLED.to_hresult() || e.code().0 == COPYENGINE_E_USER_CANCELLED => {
                    false
                }
                Err(e) => return Err(message(e)),
            };
            // The items asked for as a set (same path in any ASCII case, with or without a trailing backslash): the
            // engine reports every item inside the folders too, and a big delete compared each with every one asked.
            let key = |p: &str| p.trim_end_matches('\\').to_ascii_lowercase();
            let wanted: std::collections::HashSet<String> = asked.iter().map(|a| key(a)).collect();
            let items: Vec<Done> = track
                .done
                .take()
                .into_iter()
                .filter(|d| wanted.contains(&key(&d.from)))
                .collect();
            if restoring {
                items
                    .iter()
                    .filter(|d| d.to.is_some())
                    .for_each(|d| forget_recycled(&d.from));
            } else if purging {
                items.iter().for_each(|d| forget_recycled(&d.from));
            }
            Ok(Performed { completed, items })
        }
    }

    /// Opens the clipboard, once: this runs on the UI thread, which never sleeps. While another app holds it the
    /// caller tries again a moment later, off the UI thread (`on_main_clipboard`).
    ///
    /// # Safety
    /// `owner` must be zero or a window handle. When this succeeds the clipboard is open, and the caller has to close
    /// it (`CloseClipboard`).
    unsafe fn open_clipboard(owner: isize) -> Result<(), String> {
        // SAFETY: `owner` is zero or a live window, as OpenClipboard asks.
        unsafe { OpenClipboard(Some(hwnd(owner))).map_err(|_| super::CLIPBOARD_BUSY.into()) }
    }

    /// Hands a copy of `bytes` to the clipboard, which owns the memory once SetClipboardData succeeds.
    ///
    /// # Safety
    /// The clipboard must be open, by this thread (`open_clipboard`).
    unsafe fn put(format: u32, bytes: &[u8]) -> Result<(), String> {
        // SAFETY: the clipboard is open, which is the caller's part; the block is allocated here with room for
        // `bytes`, locked while it is filled, and freed here unless the clipboard takes it.
        unsafe {
            let handle = GlobalAlloc(GMEM_MOVEABLE, bytes.len()).map_err(message)?;
            let ptr = GlobalLock(handle) as *mut u8;
            if ptr.is_null() {
                let _ = GlobalFree(Some(handle));
                return Err("Out of memory".into());
            }
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr, bytes.len());
            let _ = GlobalUnlock(handle);
            if let Err(e) = SetClipboardData(format, Some(HANDLE(handle.0))) {
                let _ = GlobalFree(Some(handle));
                return Err(message(e));
            }
            Ok(())
        }
    }

    pub fn set_clipboard_files(owner: isize, paths: &[String], cut: bool) -> Result<(), String> {
        // CF_HDROP is a DROPFILES header followed by double-NUL-terminated UTF-16 paths.
        let header = DROPFILES {
            pFiles: size_of::<DROPFILES>() as u32,
            pt: POINT::default(),
            fNC: false.into(),
            fWide: true.into(),
        };
        let mut data =
            // SAFETY: `header` is a live `DROPFILES`: five 32-bit fields with no padding between them, read as its own
            // bytes.
            unsafe { std::slice::from_raw_parts(&header as *const DROPFILES as *const u8, size_of::<DROPFILES>()) }
                .to_vec();
        for path in paths {
            for unit in OsStr::new(path).encode_wide().chain(Some(0)) {
                data.extend(unit.to_le_bytes());
            }
        }
        data.extend([0, 0]);
        // Explorer reads "Preferred DropEffect" to tell cut (move) from copy.
        let effect = if cut {
            DROPEFFECT_MOVE.0
        } else {
            DROPEFFECT_COPY.0 | DROPEFFECT_LINK.0
        };
        // SAFETY: the format's name is a NUL-terminated literal; the clipboard is opened before `put` is called (a
        // failure to open returns first) and closed after, whatever `put` answers.
        unsafe {
            let drop_effect = RegisterClipboardFormatW(w!("Preferred DropEffect"));
            open_clipboard(owner)?;
            let result = EmptyClipboard()
                .map_err(message)
                .and_then(|_| put(CF_HDROP.0 as u32, &data))
                .and_then(|_| put(drop_effect, &effect.to_le_bytes()));
            let _ = CloseClipboard();
            result
        }
    }

    pub fn clipboard_files(owner: isize) -> Result<Option<ClipboardFiles>, String> {
        // SAFETY: the clipboard is opened before `read_clipboard_files` is called (a failure to open returns first) and
        // closed after it.
        unsafe {
            if IsClipboardFormatAvailable(CF_HDROP.0 as u32).is_err() {
                return Ok(None);
            }
            open_clipboard(owner)?;
            let result = read_clipboard_files();
            let _ = CloseClipboard();
            result.map(Some)
        }
    }

    const CF_UNICODETEXT: u32 = 13;
    const CF_DIB: u32 = 8;
    const CF_DIBV5: u32 = 17;

    /// The clipboard's text (it's open), up to its NUL and never past its memory block, whatever it holds.
    ///
    /// # Safety
    /// The clipboard must be open, by this thread, until this returns.
    unsafe fn unicode_text() -> Option<String> {
        // SAFETY: the clipboard is open, which is the caller's part, so the handle stays valid; the block is read up
        // to its own size and unlocked again.
        unsafe {
            let handle = GetClipboardData(CF_UNICODETEXT).ok().filter(|h| !h.is_invalid())?;
            let global = HGLOBAL(handle.0);
            let ptr = GlobalLock(global) as *const u16;
            let units = if ptr.is_null() {
                &[][..]
            } else {
                std::slice::from_raw_parts(ptr, GlobalSize(global) / 2)
            };
            let text = String::from_utf16_lossy(&units[..units.iter().position(|&u| u == 0).unwrap_or(units.len())]);
            let _ = GlobalUnlock(global);
            Some(text)
        }
    }

    /// All of a clipboard format's memory block (the clipboard is open).
    ///
    /// # Safety
    /// The clipboard must be open, by this thread, until this returns.
    unsafe fn global_bytes(format: u32) -> Option<Vec<u8>> {
        // SAFETY: the clipboard is open, which is the caller's part, so the handle stays valid; the block is read up
        // to its own size and unlocked again.
        unsafe {
            let handle = GetClipboardData(format).ok().filter(|h| !h.is_invalid())?;
            let global = HGLOBAL(handle.0);
            let ptr = GlobalLock(global) as *const u8;
            if ptr.is_null() {
                return None;
            }
            let bytes = std::slice::from_raw_parts(ptr, GlobalSize(global)).to_vec();
            let _ = GlobalUnlock(global);
            Some(bytes)
        }
    }

    /// What's on the clipboard to paste as a file when it holds no files: a "PNG" first (what browsers
    /// and the Snipping Tool add to a picture), then text (Excel's cells come with a picture of
    /// themselves), then a bitmap (a screenshot).
    pub fn clipboard_content(owner: isize) -> Result<Option<Clip>, String> {
        // SAFETY: the format's name is a NUL-terminated literal; the clipboard is opened before `read_clip` is called
        // (a failure to open returns first) and closed after it.
        unsafe {
            let png = RegisterClipboardFormatW(w!("PNG"));
            let has = |format: u32| IsClipboardFormatAvailable(format).is_ok();
            if has(CF_HDROP.0 as u32) || ![png, CF_UNICODETEXT, CF_DIBV5, CF_DIB].into_iter().any(has) {
                return Ok(None);
            }
            open_clipboard(owner)?;
            let clip = read_clip(png);
            let _ = CloseClipboard();
            Ok(clip)
        }
    }

    /// What the clipboard holds that can be pasted as a file: a PNG, text, or a bitmap.
    ///
    /// # Safety
    /// The clipboard must be open, by this thread, until this returns.
    unsafe fn read_clip(png: u32) -> Option<Clip> {
        // SAFETY: the clipboard is open, which is the caller's part; that is all the format checks and `global_bytes`
        // need.
        unsafe {
            let has = |format: u32| IsClipboardFormatAvailable(format).is_ok();
            if has(png) {
                // Its memory block can be bigger than the PNG: up to the end of its last chunk.
                if let Some(mut bytes) = global_bytes(png).filter(|b| b.starts_with(b"\x89PNG\r\n\x1a\n")) {
                    if let Some(end) = bytes.windows(4).rposition(|w| w == b"IEND") {
                        bytes.truncate((end + 8).min(bytes.len()));
                    }
                    return Some(Clip::Png(bytes));
                }
            }
            if has(CF_UNICODETEXT)
                && let Some(text) = unicode_text().filter(|t| !t.trim().is_empty())
            {
                return Some(Clip::Text(text));
            }
            [CF_DIBV5, CF_DIB]
                .into_iter()
                .filter(|&f| has(f))
                .find_map(|f| global_bytes(f))
                .map(Clip::Bitmap)
        }
    }

    /// The files on the clipboard, and whether they were cut.
    ///
    /// # Safety
    /// The clipboard must be open, by this thread, until this returns.
    unsafe fn read_clipboard_files() -> Result<ClipboardFiles, String> {
        // SAFETY: the clipboard is open, which is the caller's part; each buffer is as long as DragQueryFileW said the
        // path is, plus its NUL.
        unsafe {
            let drop = HDROP(GetClipboardData(CF_HDROP.0 as u32).map_err(message)?.0);
            let count = DragQueryFileW(drop, u32::MAX, None);
            let mut paths = Vec::with_capacity(count as usize);
            for i in 0..count {
                let mut buf = vec![0u16; DragQueryFileW(drop, i, None) as usize + 1];
                let len = DragQueryFileW(drop, i, Some(&mut buf)) as usize;
                paths.push(String::from_utf16_lossy(&buf[..len]));
            }
            let effect = match GetClipboardData(RegisterClipboardFormatW(w!("Preferred DropEffect"))) {
                Ok(handle) if !handle.is_invalid() => {
                    let global = HGLOBAL(handle.0);
                    let ptr = GlobalLock(global) as *const u32;
                    // A block too short for the number it should hold says nothing.
                    let effect = if ptr.is_null() || GlobalSize(global) < size_of::<u32>() {
                        0
                    } else {
                        ptr.read_unaligned()
                    };
                    let _ = GlobalUnlock(global);
                    effect
                }
                _ => DROPEFFECT_COPY.0,
            };
            Ok(ClipboardFiles {
                paths,
                cut: effect & DROPEFFECT_MOVE.0 != 0 && effect & DROPEFFECT_COPY.0 == 0,
            })
        }
    }

    pub fn clear_clipboard(owner: isize) -> Result<(), String> {
        // SAFETY: the clipboard is opened before it is emptied (a failure to open returns first) and closed after.
        unsafe {
            open_clipboard(owner)?;
            let result = EmptyClipboard().map_err(message);
            let _ = CloseClipboard();
            result
        }
    }

    pub fn show_properties(owner: isize, path: &str) -> Result<(), String> {
        let shown =
            // SAFETY: the path is a NUL-terminated `HSTRING` that lives until the call returns; the owner window goes
            // by value.
            unsafe { SHObjectProperties(Some(hwnd(owner)), SHOP_FILEPATH, &HSTRING::from(path), PCWSTR::null()) };
        if shown.as_bool() {
            Ok(())
        } else {
            Err("Windows couldn't show the properties".into())
        }
    }

    pub fn open_with(owner: isize, path: String) -> Result<(), String> {
        // SAFETY: `pick_app`'s contract: this is `in_sta`'s thread, a single-threaded apartment, and `owner` is the
        // caller's window or zero.
        in_sta(move || unsafe { pick_app(owner, &path) })
    }

    /// The app picker, which opens the file with what's picked (and can make it the default).
    ///
    /// # Safety
    /// Must be called on a thread in a single-threaded COM apartment (`in_sta`); `owner` must be zero or a window
    /// handle.
    unsafe fn pick_app(owner: isize, path: &str) -> Result<(), String> {
        // SAFETY: `file` outlives the dialog that reads it, and `owner` is zero or a window of the caller's.
        unsafe {
            let file = HSTRING::from(path);
            let info = OPENASINFO {
                pcszFile: PCWSTR(file.as_ptr()),
                pcszClass: PCWSTR::null(),
                oaifInFlags: OAIF_ALLOW_REGISTRATION | OAIF_REGISTER_EXT | OAIF_EXEC,
            };
            match SHOpenWithDialog(Some(hwnd(owner)), &info) {
                Err(e) if e.code() != ERROR_CANCELLED.to_hresult() => Err(message(e)),
                _ => Ok(()),
            }
        }
    }

    pub fn open_item(owner: isize, path: String) -> Result<Option<String>, String> {
        // SAFETY: this is `in_sta`'s thread, a single-threaded apartment, as `shortcut_folder`, the shell's verbs and
        // `pick_app` need. `info` has its size set and points to `file`, a NUL-terminated `HSTRING` that outlives both
        // calls it is given to.
        in_sta(move || unsafe {
            if path.to_ascii_lowercase().ends_with(".lnk")
                && let Some(folder) = shortcut_folder(&path)
            {
                return Ok(Some(folder));
            }
            let file = HSTRING::from(path.as_str());
            let mut info = SHELLEXECUTEINFOW {
                cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
                // The item's default action, as File Explorer runs it; what goes wrong comes back here.
                fMask: SEE_MASK_INVOKEIDLIST | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
                hwnd: hwnd(owner),
                lpFile: PCWSTR(file.as_ptr()),
                nShow: SW_SHOWNORMAL.0,
                ..Default::default()
            };
            match ShellExecuteExW(&mut info) {
                Ok(()) => {
                    // In Windows' recent items, as File Explorer puts what it opens (Windows leaves it out
                    // when it's set not to keep them); not a copy Glint extracted or downloaded to open.
                    if !crate::archive::extract::is_ours(Path::new(&path)) {
                        SHAddToRecentDocs(SHARD_PATHW.0 as u32, Some(file.as_ptr() as *const _));
                    }
                    Ok(None)
                }
                // Declined, such as an administrator approval.
                Err(e) if e.code() == ERROR_CANCELLED.to_hresult() => Ok(None),
                Err(e) if e.code() == ERROR_NO_ASSOCIATION.to_hresult() => pick_app(owner, &path).map(|()| None),
                Err(e) if e.code() == ERROR_ACCESS_DENIED.to_hresult() => {
                    Err("Windows doesn't let your account open it.".into())
                }
                Err(e)
                    if e.code() == ERROR_FILE_NOT_FOUND.to_hresult()
                        || e.code() == ERROR_PATH_NOT_FOUND.to_hresult() =>
                {
                    Err("It isn't there anymore.".into())
                }
                Err(e) => Err(message(e)),
            }
        })
    }

    pub fn run_as_admin(owner: isize, path: String) -> Result<(), String> {
        // SAFETY: this is `in_sta`'s thread. `info` has its size set and points to a NUL-terminated literal and to
        // `file` and `folder`, NUL-terminated `HSTRING`s that outlive the call.
        in_sta(move || unsafe {
            let file = HSTRING::from(path.as_str());
            let folder = HSTRING::from(Path::new(&path).parent().map(|p| p.as_os_str()).unwrap_or_default());
            let mut info = SHELLEXECUTEINFOW {
                cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
                fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
                hwnd: hwnd(owner),
                lpVerb: windows::core::w!("runas"),
                lpFile: PCWSTR(file.as_ptr()),
                lpDirectory: PCWSTR(folder.as_ptr()),
                nShow: SW_SHOWNORMAL.0,
                ..Default::default()
            };
            match ShellExecuteExW(&mut info) {
                // Declined at Windows' approval prompt.
                Err(e) if e.code() != ERROR_CANCELLED.to_hresult() => Err(message(e)),
                _ => Ok(()),
            }
        })
    }

    /// Where a shortcut points, when that's a folder (not a file, nor a place such as This PC).
    ///
    /// # Safety
    /// Must be called on a thread where COM is initialized.
    unsafe fn shortcut_folder(path: &str) -> Option<String> {
        // SAFETY: COM calls on this thread's apartment, on a link made here; `target` is a local buffer and GetPath is
        // given its length.
        unsafe {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
            link.cast::<IPersistFile>()
                .ok()?
                .Load(&HSTRING::from(path), STGM_READ)
                .ok()?;
            let mut target = vec![0u16; 32_768];
            link.GetPath(&mut target, std::ptr::null_mut(), 0).ok()?;
            let target = String::from_utf16_lossy(&target[..target.iter().position(|&c| c == 0)?]);
            (!target.is_empty() && crate::fsx::stat(&target).is_some_and(|e| e.dir)).then_some(target)
        }
    }

    /// Runs on the UI thread (OLE is initialized there and the drag loop needs it).
    pub fn start_drag(owner: isize, paths: &[String], copy_only: bool) -> Result<String, String> {
        // SAFETY: this is the UI thread, where OLE is initialized, as `attach_drag_image` and the drag loop need. Each
        // ID list comes from `ILCreateFromPathW` and is freed once below, after the data object made from them (which
        // keeps its own copies) is done with; none that is null is used.
        unsafe {
            // The drag drops wherever the pointer is once the button is up, so if it was released while
            // this request was on its way, don't start: that would drop at once, under the pointer.
            let primary = if GetSystemMetrics(SM_SWAPBUTTON) != 0 {
                VK_RBUTTON
            } else {
                VK_LBUTTON
            };
            if GetAsyncKeyState(primary.0 as i32) >= 0 {
                return Ok("released".into());
            }
            let pidls: Vec<*mut ITEMIDLIST> = paths
                .iter()
                .map(|p| ILCreateFromPathW(&HSTRING::from(p.as_str())))
                .collect();
            let dragged = (|| {
                if pidls.iter().any(|p| p.is_null()) {
                    return Err("Some of these items no longer exist".to_string());
                }
                let list: Vec<*const ITEMIDLIST> = pidls.iter().map(|&p| p as *const _).collect();
                // The shell's data object carries every format Explorer offers (file list, shell IDs…).
                let data: IDataObject = SHCreateShellItemArrayFromIDLists(&list)
                    .and_then(|items| items.BindToHandler(None::<&IBindCtx>, &BHID_DataObject))
                    .map_err(message)?;
                attach_drag_image(&data, paths);
                let allowed = if copy_only {
                    DROPEFFECT_COPY
                } else {
                    DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK
                };
                let effect = SHDoDragDrop(Some(hwnd(owner)), &data, None::<&IDropSource>, allowed).map_err(message)?;
                Ok(if effect.0 & DROPEFFECT_MOVE.0 != 0 {
                    "move"
                } else if effect.0 & DROPEFFECT_COPY.0 != 0 {
                    "copy"
                } else if effect.0 & DROPEFFECT_LINK.0 != 0 {
                    "link"
                } else {
                    "none"
                }
                .to_string())
            })();
            for pidl in pidls.into_iter().filter(|p| !p.is_null()) {
                ILFree(Some(pidl as *const _));
            }
            dragged
        }
    }

    /// The shell's own data object for `paths` with the drag card on it, for a drag that brings its own drop
    /// source (`virtual_drag`'s transform strip). UI thread, like `start_drag`.
    pub fn drag_data(paths: &[String]) -> Result<IDataObject, String> {
        // SAFETY: this is the UI thread, where OLE is initialized, as `attach_drag_image` needs. Each ID list comes
        // from `ILCreateFromPathW` and is freed once below, after the data object is made from them (it keeps its own
        // copies); none that is null is used.
        unsafe {
            let pidls: Vec<*mut ITEMIDLIST> = paths
                .iter()
                .map(|p| ILCreateFromPathW(&HSTRING::from(p.as_str())))
                .collect();
            let made = (|| {
                if pidls.iter().any(|p| p.is_null()) {
                    return Err("Some of these items no longer exist".to_string());
                }
                let list: Vec<*const ITEMIDLIST> = pidls.iter().map(|&p| p as *const _).collect();
                let data: IDataObject = SHCreateShellItemArrayFromIDLists(&list)
                    .and_then(|items| items.BindToHandler(None::<&IBindCtx>, &BHID_DataObject))
                    .map_err(message)?;
                attach_drag_image(&data, paths);
                Ok(data)
            })();
            for pidl in pidls.into_iter().filter(|p| !p.is_null()) {
                ILFree(Some(pidl as *const _));
            }
            made
        }
    }

    /// Attaches a Windows 11-style translucent drag preview card (the first item's cached thumbnail
    /// or icon, a stacked card behind it when dragging several items, and a count badge) plus
    /// `DSH_ALLOWDROPDESCRIPTIONTEXT` so targets show "Move to Desktop", "Copy to Documents", etc.
    ///
    /// # Safety
    /// Must be called on the thread `data` was made on, with COM initialized there.
    unsafe fn attach_drag_image(data: &IDataObject, paths: &[String]) {
        // SAFETY: COM calls on a live data object and a helper made here; the bitmap is the helper's once it takes it,
        // and deleted here when it doesn't.
        unsafe {
            const CLSID_DRAG_DROP_HELPER: GUID = GUID::from_u128(0x4657278a_411b_11d2_839a_00c04fd918d0);
            let Some(first) = paths.first() else { return };
            let Ok(helper) =
                CoCreateInstance::<_, IDragSourceHelper2>(&CLSID_DRAG_DROP_HELPER, None, CLSCTX_INPROC_SERVER)
            else {
                return;
            };
            let _ = helper.SetFlags(DSH_ALLOWDROPDESCRIPTIONTEXT.0 as u32);
            if let Some(drag_img) = make_drag_bitmap(first, paths.len())
                && helper.InitializeFromBitmap(&drag_img, data).is_err()
            {
                let _ = DeleteObject(HGDIOBJ(drag_img.hbmpDragImage.0));
            }
        }
    }

    /// Reads an HBITMAP's top-down 32-bit BGRA pixels (up to 64×64) for the drag card.
    ///
    /// # Safety
    /// `bitmap` must be a bitmap that stays valid for the call.
    unsafe fn bitmap_bgra(bitmap: HBITMAP) -> Option<(usize, usize, Vec<u8>)> {
        // SAFETY: `bitmap` is a live bitmap of the caller's; `bgra` has room for the `w` by `h` 32-bit pixels `info`
        // asks GetDIBits for.
        unsafe {
            let mut bm = BITMAP::default();
            if GetObjectW(
                HGDIOBJ(bitmap.0),
                size_of::<BITMAP>() as i32,
                Some(&mut bm as *mut _ as *mut _),
            ) == 0
            {
                return None;
            }
            let (w, h) = (bm.bmWidth.unsigned_abs() as usize, bm.bmHeight.unsigned_abs() as usize);
            if w == 0 || h == 0 || w > 256 || h > 256 {
                return None;
            }
            let mut info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w as i32,
                    biHeight: -(h as i32),
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bgra = vec![0u8; w * h * 4];
            let dc = CreateCompatibleDC(None);
            let got = GetDIBits(
                dc,
                bitmap,
                0,
                h as u32,
                Some(bgra.as_mut_ptr() as *mut _),
                &mut info,
                DIB_RGB_COLORS,
            );
            let _ = DeleteDC(dc);
            if got == 0 {
                return None;
            }
            // Opaque thumbnails (like JPEGs) come with alpha 0 everywhere: premultiply / make opaque.
            if bgra.as_chunks::<4>().0.iter().all(|p| p[3] == 0) {
                for p in bgra.as_chunks_mut::<4>().0 {
                    p[3] = 255;
                }
            } else if bgra
                .as_chunks::<4>()
                .0
                .iter()
                .any(|p| p[0] > p[3] || p[1] > p[3] || p[2] > p[3])
            {
                for p in bgra.as_chunks_mut::<4>().0 {
                    let a = p[3] as u32;
                    p[0] = ((p[0] as u32 * a + 127) / 255) as u8;
                    p[1] = ((p[1] as u32 * a + 127) / 255) as u8;
                    p[2] = ((p[2] as u32 * a + 127) / 255) as u8;
                }
            }
            Some((w, h, bgra))
        }
    }

    /// Builds a 96×96 premultiplied ARGB DIB section for `SHDRAGIMAGE`. Uses `SIIGBF_INCACHEONLY`
    /// first and falls back to `SIIGBF_ICONONLY` so it never blocks the UI thread.
    ///
    /// # Safety
    /// Must be called on a thread where COM is initialized. The bitmap in what it returns is the caller's, to hand to a
    /// drag helper or to delete.
    unsafe fn make_drag_bitmap(first: &str, count: usize) -> Option<SHDRAGIMAGE> {
        // SAFETY: shell and GDI calls on objects made here, each handed its own live locals.
        unsafe {
            let factory: IShellItemImageFactory =
                SHCreateItemFromParsingName(&HSTRING::from(first), None::<&IBindCtx>).ok()?;
            let ask = SIZE { cx: 56, cy: 56 };
            let hbmp = factory
                .GetImage(ask, SIIGBF_INCACHEONLY)
                .or_else(|_| factory.GetImage(ask, SIIGBF_ICONONLY))
                .ok()?;
            let extracted = bitmap_bgra(hbmp);
            let _ = DeleteObject(HGDIOBJ(hbmp.0));
            let (iw, ih, icon) = extracted?;

            const SIDE: usize = 96;
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: SIDE as i32,
                    biHeight: -(SIDE as i32),
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
            let dc = CreateCompatibleDC(None);
            let dib = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0).ok();
            let _ = DeleteDC(dc);
            let dib = dib?;
            if bits.is_null() {
                let _ = DeleteObject(HGDIOBJ(dib.0));
                return None;
            }
            let canvas = std::slice::from_raw_parts_mut(bits as *mut u8, SIDE * SIDE * 4);
            draw_drag_card(canvas, SIDE, &icon, iw, ih, count);

            Some(SHDRAGIMAGE {
                sizeDragImage: SIZE {
                    cx: SIDE as i32,
                    cy: SIDE as i32,
                },
                ptOffset: POINT { x: 44, y: 52 },
                hbmpDragImage: dib,
                crColorKey: COLORREF(0xFF00_FF00),
            })
        }
    }

    /// Draws the translucent rounded drag card, optional stacked back-card, centered icon/thumbnail,
    /// and multi-item count pill into a `side × side` premultiplied BGRA buffer.
    pub(super) fn draw_drag_card(canvas: &mut [u8], side: usize, icon: &[u8], iw: usize, ih: usize, count: usize) {
        let blend = |canvas: &mut [u8], x: usize, y: usize, b: u8, g: u8, r: u8, a: u8| {
            if x >= side || y >= side || a == 0 {
                return;
            }
            let idx = (y * side + x) * 4;
            let inv = 255 - a as u32;
            // Source is straight (r, g, b, a); convert to premultiplied and over-blend.
            let sb = (b as u32 * a as u32 + 127) / 255;
            let sg = (g as u32 * a as u32 + 127) / 255;
            let sr = (r as u32 * a as u32 + 127) / 255;
            canvas[idx] = (sb + (canvas[idx] as u32 * inv + 127) / 255).min(255) as u8;
            canvas[idx + 1] = (sg + (canvas[idx + 1] as u32 * inv + 127) / 255).min(255) as u8;
            canvas[idx + 2] = (sr + (canvas[idx + 2] as u32 * inv + 127) / 255).min(255) as u8;
            canvas[idx + 3] = (a as u32 + (canvas[idx + 3] as u32 * inv + 127) / 255).min(255) as u8;
        };

        let rounded_rect = |canvas: &mut [u8],
                            x0: usize,
                            y0: usize,
                            w: usize,
                            h: usize,
                            rad: f32,
                            fill: (u8, u8, u8, u8),
                            border: (u8, u8, u8, u8)| {
            for y in y0..y0 + h {
                for x in x0..x0 + w {
                    let lx = (x - x0) as f32 + 0.5;
                    let ly = (y - y0) as f32 + 0.5;
                    let dx = (lx - rad).max(0.0).max(lx - (w as f32 - rad));
                    let dy = (ly - rad).max(0.0).max(ly - (h as f32 - rad));
                    let dist = (dx * dx + dy * dy).sqrt() - rad;
                    if dist <= 0.5 {
                        let edge_cov = (0.5 - dist).clamp(0.0, 1.0);
                        let inner = (dist + 1.0).clamp(0.0, 1.0);
                        let b = (fill.0 as f32 * (1.0 - inner) + border.0 as f32 * inner) as u8;
                        let g = (fill.1 as f32 * (1.0 - inner) + border.1 as f32 * inner) as u8;
                        let r = (fill.2 as f32 * (1.0 - inner) + border.2 as f32 * inner) as u8;
                        let a = ((fill.3 as f32 * (1.0 - inner) + border.3 as f32 * inner) * edge_cov) as u8;
                        blend(canvas, x, y, b, g, r, a);
                    }
                }
            }
        };

        // Back stacked card when dragging multiple items.
        if count > 1 {
            rounded_rect(canvas, 18, 8, 68, 68, 10.0, (42, 42, 46, 175), (120, 120, 130, 195));
        }
        // Main translucent card.
        rounded_rect(canvas, 10, 14, 68, 68, 10.0, (32, 32, 36, 215), (110, 110, 120, 225));

        // Center the item's thumbnail/icon inside the main card (10..78, 14..82).
        let ox = 10 + (68usize.saturating_sub(iw)) / 2;
        let oy = 14 + (68usize.saturating_sub(ih)) / 2;
        for y in 0..ih.min(68) {
            for x in 0..iw.min(68) {
                let s = (y * iw + x) * 4;
                let sa = icon[s + 3] as u32;
                if sa == 0 {
                    continue;
                }
                let dx = ox + x;
                let dy = oy + y;
                if dx >= side || dy >= side {
                    continue;
                }
                let d = (dy * side + dx) * 4;
                // Slightly translucent (92% opacity) so the drag ghost feels weightless.
                let sa = (sa * 235 + 127) / 255;
                let sb = (icon[s] as u32 * 235 + 127) / 255;
                let sg = (icon[s + 1] as u32 * 235 + 127) / 255;
                let sr = (icon[s + 2] as u32 * 235 + 127) / 255;
                let inv = 255 - sa;
                canvas[d] = (sb + (canvas[d] as u32 * inv + 127) / 255).min(255) as u8;
                canvas[d + 1] = (sg + (canvas[d + 1] as u32 * inv + 127) / 255).min(255) as u8;
                canvas[d + 2] = (sr + (canvas[d + 2] as u32 * inv + 127) / 255).min(255) as u8;
                canvas[d + 3] = (sa + (canvas[d + 3] as u32 * inv + 127) / 255).min(255) as u8;
            }
        }

        // Count pill badge in the bottom-right corner when dragging multiple items.
        if count > 1 {
            let label = if count > 99 {
                "99+".to_string()
            } else {
                count.to_string()
            };
            let chars: Vec<char> = label.chars().collect();
            let text_w = chars.len() * 6 - 1;
            let pill_w = (text_w + 10).max(20);
            let pill_h = 17;
            let px = (78 + 8usize).saturating_sub(pill_w);
            let py = 82 - pill_h + 6;
            // Glint pink accent (#db2777 -> BGR: 119, 39, 219).
            rounded_rect(
                canvas,
                px,
                py,
                pill_w,
                pill_h,
                8.5,
                (119, 39, 219, 248),
                (255, 255, 255, 220),
            );
            let tx = px + (pill_w - text_w) / 2;
            let ty = py + (pill_h - 7) / 2;
            for (i, ch) in chars.into_iter().enumerate() {
                let glyph = digit_glyph(ch);
                for (row, &bits) in glyph.iter().enumerate() {
                    for col in 0..5 {
                        if (bits >> (4 - col)) & 1 != 0 {
                            blend(canvas, tx + i * 6 + col, ty + row, 255, 255, 255, 255);
                        }
                    }
                }
            }
        }
    }

    fn digit_glyph(ch: char) -> [u8; 7] {
        match ch {
            '0' => [0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110],
            '1' => [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
            '2' => [0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111],
            '3' => [0b01110, 0b10001, 0b00001, 0b00110, 0b00001, 0b10001, 0b01110],
            '4' => [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010],
            '5' => [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110],
            '6' => [0b00110, 0b01000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110],
            '7' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000],
            '8' => [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110],
            '9' => [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100],
            '+' => [0b00000, 0b00100, 0b00100, 0b11111, 0b00100, 0b00100, 0b00000],
            _ => [0; 7],
        }
    }

    pub fn open_terminal(path: &str) -> Result<(), String> {
        const CREATE_NEW_CONSOLE: u32 = 0x10;
        // WSL2 path (`\\wsl.localhost\Ubuntu\...`): launch the Linux distribution directly at that folder.
        let lower = path.to_ascii_lowercase();
        if let Some(rest) = lower
            .strip_prefix(r"\\wsl.localhost\")
            .or_else(|| lower.strip_prefix(r"\\wsl$\"))
        {
            let distro_len = rest.find('\\').unwrap_or(rest.len());
            let prefix_len = path.len() - rest.len();
            let distro = &path[prefix_len..prefix_len + distro_len];
            if !distro.is_empty() {
                if Command::new("wt.exe")
                    .args(["-d", path, "wsl.exe", "-d", distro])
                    .spawn()
                    .is_ok()
                {
                    return Ok(());
                }
                if Command::new("wsl.exe")
                    .args(["-d", distro, "--cd", path])
                    .creation_flags(CREATE_NEW_CONSOLE)
                    .spawn()
                    .is_ok()
                {
                    return Ok(());
                }
            }
        }
        if Command::new("wt.exe").arg("-d").arg(path).spawn().is_ok() {
            return Ok(());
        }
        Command::new("cmd.exe")
            .current_dir(path)
            .creation_flags(CREATE_NEW_CONSOLE)
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("Couldn't open a terminal: {e}"))
    }

    /// Runs one of the shell's own verbs on `paths` (in one folder) as their right-click menu does:
    /// Share and Eject aren't in the registry, so ShellExecute can't find them. With `wait`, it returns
    /// once the verb has done its work.
    ///
    /// # Safety
    /// Must be called on a thread where COM is initialized, in a single-threaded apartment when the verb shows a
    /// window; `owner` must be zero or a window handle.
    unsafe fn context_verb(owner: isize, paths: &[String], verb: &std::ffi::CStr, wait: bool) -> Result<(), String> {
        // SAFETY: COM calls on this thread's apartment; the ID lists made here are freed before this returns, and
        // `verb` is NUL-terminated.
        unsafe {
            use windows::Win32::UI::Shell::{BHID_SFUIObject, CMF_NORMAL, CMINVOKECOMMANDINFO, IContextMenu};
            use windows::Win32::UI::WindowsAndMessaging::{CreatePopupMenu, DestroyMenu, SW_SHOWNORMAL};
            use windows::core::PCSTR;

            let pidls: Vec<*mut ITEMIDLIST> = paths
                .iter()
                .map(|p| ILCreateFromPathW(&HSTRING::from(p.as_str())))
                .collect();
            let result = (|| -> Result<(), String> {
                if pidls.is_empty() || pidls.iter().any(|p| p.is_null()) {
                    return Err("Some of these items no longer exist".into());
                }
                let list: Vec<*const ITEMIDLIST> = pidls.iter().map(|&p| p as *const _).collect();
                let menu: IContextMenu = SHCreateShellItemArrayFromIDLists(&list)
                    .and_then(|items| items.BindToHandler(None::<&IBindCtx>, &BHID_SFUIObject))
                    .map_err(message)?;
                let popup = CreatePopupMenu().map_err(message)?;
                let _ = menu.QueryContextMenu(popup, 0, 1, 0x7FFF, CMF_NORMAL);
                let info = CMINVOKECOMMANDINFO {
                    cbSize: size_of::<CMINVOKECOMMANDINFO>() as u32,
                    // CMIC_MASK_NOASYNC, the same bit as SEE_MASK_NOASYNC.
                    fMask: if wait { SEE_MASK_NOASYNC } else { 0 },
                    hwnd: HWND(owner as _),
                    lpVerb: PCSTR(verb.as_ptr().cast()),
                    nShow: SW_SHOWNORMAL.0,
                    ..Default::default()
                };
                let invoked = menu.InvokeCommand(&info).map_err(message);
                let _ = DestroyMenu(popup);
                invoked
            })();
            for pidl in pidls {
                if !pidl.is_null() {
                    ILFree(Some(pidl as *const _));
                }
            }
            result
        }
    }

    pub fn windows_share(owner: isize, paths: &[String]) -> Result<(), String> {
        // SAFETY: `context_verb`'s contract is the caller's here: Share is asked for from the UI thread, where COM is
        // initialized; `owner` is its window or zero.
        unsafe { context_verb(owner, paths, c"Windows.ModernShare", false) }
    }

    /// Ejects a drive as its right-click menu's Eject does: a USB drive is made safe to remove, a
    /// disc image unmounted, a disc drive opened. Windows tells why it can't (a file on it is still
    /// open) in a message of its own; this waits for the drive, or its disc, to go.
    pub fn eject_drive(owner: isize, path: &str) -> Result<(), String> {
        use windows::Win32::Storage::FileSystem::{GetLogicalDrives, GetVolumeInformationW};

        let letter = path
            .as_bytes()
            .first()
            .copied()
            .filter(|l| l.is_ascii_alphabetic() && path.as_bytes().get(1) == Some(&b':'));
        let letter = letter
            .ok_or("Only a drive with a letter can be ejected")?
            .to_ascii_uppercase();
        let root = format!("{}:\\", letter as char);
        let item = root.clone();
        // SAFETY: `context_verb`'s contract: this is `in_sta`'s thread, a single-threaded apartment, and `owner` is the
        // caller's window or zero.
        in_sta(move || unsafe { context_verb(owner, &[item], c"eject", true) })?;
        let bit = 1u32 << (letter - b'A');
        let wide = HSTRING::from(root.as_str());
        for _ in 0..50 {
            // SAFETY: the call takes nothing and returns a bit mask.
            let there = unsafe { GetLogicalDrives() } & bit != 0
                // SAFETY: `wide` is a NUL-terminated `HSTRING` that outlives the call, and nothing is asked back.
                && unsafe { GetVolumeInformationW(&wide, None, None, None, None, None) }.is_ok();
            if !there {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        Err("Windows didn't eject it: something on it may still be open".into())
    }

    /// Whether Windows' own Mount is what opening `path` (a disc or disk image) does, rather than
    /// another app the user chose for it (7-Zip, a disc burner…).
    pub fn mounts_by_default(path: &str) -> bool {
        use windows::Win32::UI::Shell::{ASSOCF_NONE, ASSOCSTR_PROGID, AssocQueryStringW};
        use windows::core::PWSTR;

        let Some(ext) = Path::new(path).extension() else {
            return false;
        };
        let ext = HSTRING::from(format!(".{}", ext.to_string_lossy()));
        let mut buf = [0u16; 128];
        let mut len = buf.len() as u32;
        // SAFETY: `ext` is a NUL-terminated `HSTRING` that outlives the call; `buf` is 128 units long and `len` says
        // so.
        if unsafe {
            AssocQueryStringW(
                ASSOCF_NONE,
                ASSOCSTR_PROGID,
                &ext,
                PCWSTR::null(),
                Some(PWSTR(buf.as_mut_ptr())),
                &mut len,
            )
        }
        .is_err()
        {
            return false;
        }
        let progid = String::from_utf16_lossy(&buf[..(len as usize).saturating_sub(1).min(buf.len())]);
        ["Windows.IsoFile", "Windows.VhdFile"]
            .iter()
            .any(|own| progid.eq_ignore_ascii_case(own))
    }

    /// Mounts a disc or disk image and returns its drive (`"F:\"`), if one shows up. A disc image is
    /// attached read-only the way File Explorer's Mount does it (no administrator needed), without the
    /// File Explorer window Mount opens; a VHD goes through Windows' own Mount, which asks for one.
    pub fn mount_disk_image(owner: isize, path: &str) -> Result<Option<String>, String> {
        use windows::Win32::Storage::FileSystem::GetLogicalDrives;

        // SAFETY: the call takes nothing and returns a bit mask.
        let before = unsafe { GetLogicalDrives() };
        let ext = Path::new(path)
            .extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        if ext == "iso" || ext == "img" {
            attach_disc_image(path)?;
        } else {
            let item = path.to_string();
            // SAFETY: `context_verb`'s contract: this is `in_sta`'s thread, a single-threaded apartment, and `owner` is
            // the caller's window or zero.
            in_sta(move || unsafe { context_verb(owner, &[item], c"mount", true) })?;
        }
        for _ in 0..40 {
            // SAFETY: the call takes nothing and returns a bit mask.
            let added = unsafe { GetLogicalDrives() } & !before;
            if added != 0 && added.trailing_zeros() < 26 {
                return Ok(Some(format!("{}:\\", (b'A' + added.trailing_zeros() as u8) as char)));
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        Ok(None)
    }

    /// Attaches an ISO (or a CD .img) read-only, for good: it stays mounted until it's ejected.
    fn attach_disc_image(path: &str) -> Result<(), String> {
        use windows::Win32::Foundation::CloseHandle;
        use windows::Win32::Storage::Vhd::{
            ATTACH_VIRTUAL_DISK_FLAG_PERMANENT_LIFETIME, ATTACH_VIRTUAL_DISK_FLAG_READ_ONLY,
            ATTACH_VIRTUAL_DISK_PARAMETERS, ATTACH_VIRTUAL_DISK_VERSION_1, AttachVirtualDisk,
            OPEN_VIRTUAL_DISK_FLAG_NONE, OpenVirtualDisk, VIRTUAL_DISK_ACCESS_READ, VIRTUAL_STORAGE_TYPE,
            VIRTUAL_STORAGE_TYPE_DEVICE_ISO, VIRTUAL_STORAGE_TYPE_VENDOR_MICROSOFT,
        };

        let storage = VIRTUAL_STORAGE_TYPE {
            DeviceId: VIRTUAL_STORAGE_TYPE_DEVICE_ISO,
            VendorId: VIRTUAL_STORAGE_TYPE_VENDOR_MICROSOFT,
        };
        let mut disk = HANDLE::default();
        // SAFETY: `storage` is a local, the path a NUL-terminated `HSTRING` that lives until the call returns, and
        // `disk` a local the call writes.
        unsafe {
            OpenVirtualDisk(
                &storage,
                &HSTRING::from(path),
                VIRTUAL_DISK_ACCESS_READ,
                OPEN_VIRTUAL_DISK_FLAG_NONE,
                None,
                &mut disk,
            )
        }
        .ok()
        .map_err(message)?;
        let parameters = ATTACH_VIRTUAL_DISK_PARAMETERS {
            Version: ATTACH_VIRTUAL_DISK_VERSION_1,
            ..Default::default()
        };
        let flags = ATTACH_VIRTUAL_DISK_FLAG_READ_ONLY | ATTACH_VIRTUAL_DISK_FLAG_PERMANENT_LIFETIME;
        // SAFETY: `disk` was just opened by `OpenVirtualDisk`; `parameters` is a local with its version set, and no
        // security descriptor or `OVERLAPPED` is passed.
        let attached = unsafe { AttachVirtualDisk(disk, None, flags, 0, Some(&parameters), None) }
            .ok()
            .map_err(message);
        // SAFETY: `disk` was opened above and is closed once, here (the disk stays attached: it was asked to outlive
        // the handle).
        let _ = unsafe { CloseHandle(disk) };
        attached
    }

    pub fn set_cloud_pin(paths: &[String], state: &str) -> Result<(), String> {
        use windows::Win32::Storage::FileSystem::{
            FILE_FLAGS_AND_ATTRIBUTES, GetFileAttributesW, INVALID_FILE_ATTRIBUTES, SetFileAttributesW,
        };

        const FILE_ATTRIBUTE_PINNED: u32 = 0x0008_0000;
        const FILE_ATTRIBUTE_UNPINNED: u32 = 0x0010_0000;
        let (set, clear) = match state {
            "keep" => (FILE_ATTRIBUTE_PINNED, FILE_ATTRIBUTE_UNPINNED),
            "free" => (FILE_ATTRIBUTE_UNPINNED, FILE_ATTRIBUTE_PINNED),
            _ => (0, FILE_ATTRIBUTE_PINNED | FILE_ATTRIBUTE_UNPINNED),
        };
        for path in paths {
            let wide = crate::fsx::wide(Path::new(path));
            // SAFETY: `wide` is NUL-terminated (`fsx::wide`) and outlives both calls.
            unsafe {
                let cur = GetFileAttributesW(PCWSTR(wide.as_ptr()));
                if cur == INVALID_FILE_ATTRIBUTES {
                    return Err(format!("Can't find “{path}”"));
                }
                SetFileAttributesW(PCWSTR(wide.as_ptr()), FILE_FLAGS_AND_ATTRIBUTES((cur | set) & !clear))
                    .map_err(|e| format!("“{path}”: {}", e.message()))?;
            }
        }
        Ok(())
    }

    pub fn set_desktop_wallpaper(path: &str) -> Result<(), String> {
        use windows::Win32::UI::WindowsAndMessaging::{
            SPI_SETDESKWALLPAPER, SPIF_SENDCHANGE, SPIF_UPDATEINIFILE, SystemParametersInfoW,
        };
        let wide: Vec<u16> = OsStr::new(path).encode_wide().chain(Some(0)).collect();
        // SAFETY: `wide` ends in a NUL and outlives the call, which only reads it for this action (the `*mut` is the
        // parameter's type).
        unsafe {
            SystemParametersInfoW(
                SPI_SETDESKWALLPAPER,
                0,
                Some(wide.as_ptr() as *mut _),
                SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
            )
            .map_err(|e| e.message())
        }
    }

    /// Turns a picture a quarter in place. A JPEG turns by its EXIF orientation, which Windows,
    /// browsers and photo apps follow, so its pixels aren't encoded again (each time loses quality);
    /// the others (PNG, BMP, TIFF) are lossless, and their pixels turn.
    pub fn rotate_image(path: &str, clockwise: bool) -> Result<(), String> {
        use windows::Foundation::{PropertyType, PropertyValue};
        use windows::Graphics::Imaging::{
            BitmapDecoder, BitmapEncoder, BitmapPropertySet, BitmapRotation, BitmapTypedValue,
        };
        use windows::Storage::Streams::{DataReader, InMemoryRandomAccessStream};
        use windows::Storage::{FileAccessMode, StorageFile};
        use windows::Win32::System::Com::COINIT_MULTITHREADED;

        let path_str = path.to_string();
        let bytes = std::thread::scope(|scope| {
            scope
                .spawn(|| -> windows::core::Result<Vec<u8>> {
                    // SAFETY: the call takes no pointer of ours: it puts this thread, made for this work, in the
                    // multithreaded apartment the calls below need.
                    unsafe {
                        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                    }
                    let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(path_str.as_str()))?.join()?;
                    let in_stream = file.OpenAsync(FileAccessMode::Read)?.join()?;
                    let decoder = BitmapDecoder::CreateAsync(&in_stream)?.join()?;
                    let out_stream = InMemoryRandomAccessStream::new()?;
                    let encoder = BitmapEncoder::CreateForTranscodingAsync(&out_stream, &decoder)?.join()?;
                    if decoder.DecoderInformation()?.CodecId()? == BitmapDecoder::JpegDecoderId()? {
                        let next = turn(orientation(&path_str), clockwise);
                        let turned = BitmapPropertySet::new()?;
                        turned.Insert(
                            &HSTRING::from("System.Photo.Orientation"),
                            &BitmapTypedValue::Create(&PropertyValue::CreateUInt16(next)?, PropertyType::UInt16)?,
                        )?;
                        encoder.BitmapProperties()?.SetPropertiesAsync(&turned)?.join()?;
                    } else {
                        encoder.BitmapTransform()?.SetRotation(if clockwise {
                            BitmapRotation::Clockwise90Degrees
                        } else {
                            BitmapRotation::Clockwise270Degrees
                        })?;
                    }
                    encoder.FlushAsync()?.join()?;
                    drop(in_stream);
                    drop(file);
                    let size = out_stream.Size()? as u32;
                    let reader = DataReader::CreateDataReader(&out_stream.GetInputStreamAt(0)?)?;
                    reader.LoadAsync(size)?.join()?;
                    let mut buf = vec![0u8; size as usize];
                    reader.ReadBytes(&mut buf)?;
                    Ok(buf)
                })
                .join()
                .map_err(|_| "Image rotation failed".to_string())?
                .map_err(|e| e.message())
        })?;
        crate::replace_contents(Path::new(path), &bytes).map_err(|e| e.to_string())
    }

    /// A photo's EXIF orientation, as Windows' property system reads it: 1 (as taken) when it has none.
    fn orientation(path: &str) -> u16 {
        use windows::Win32::Foundation::PROPERTYKEY;
        use windows::Win32::UI::Shell::PropertiesSystem::{
            GPS_DEFAULT, IPropertyStore, SHGetPropertyStoreFromParsingName,
        };
        const PKEY_PHOTO_ORIENTATION: PROPERTYKEY = PROPERTYKEY {
            fmtid: GUID::from_u128(0x14b81da1_0135_4d31_96d9_6cbfc9671a99),
            pid: 274,
        };
        // SAFETY: the path is a NUL-terminated `HSTRING` that lives until the call returns; this runs on
        // `rotate_image`'s thread, where COM is initialized (elsewhere the call fails).
        unsafe {
            SHGetPropertyStoreFromParsingName::<_, _, IPropertyStore>(
                &HSTRING::from(path),
                None::<&IBindCtx>,
                GPS_DEFAULT,
            )
        }
        // SAFETY: `store` is the live interface just made, on this thread, and the key is a constant.
        .and_then(|store| unsafe { store.GetValue(&PKEY_PHOTO_ORIENTATION) })
        .and_then(|value| u16::try_from(&value))
        .unwrap_or(1)
    }

    /// An EXIF orientation (1–4 turned, 5–8 mirrored and turned) after another quarter turn.
    pub(super) fn turn(orientation: u16, clockwise: bool) -> u16 {
        const CLOCKWISE: [u16; 8] = [6, 7, 8, 5, 2, 3, 4, 1];
        const BACK: [u16; 8] = [8, 5, 6, 7, 4, 1, 2, 3];
        let from = if (1..=8).contains(&orientation) { orientation } else { 1 };
        (if clockwise { CLOCKWISE } else { BACK })[from as usize - 1]
    }
}

#[cfg(not(windows))]
mod imp {
    use super::{Clip, ClipboardFiles, FileOp, Performed};

    const WINDOWS_ONLY: &str = "This is only available on Windows";

    pub fn file_op(_: isize, op: FileOp) -> Result<Performed, String> {
        let result = match op {
            FileOp::Rename { path, name } => {
                let to = std::path::Path::new(&path).with_file_name(name);
                if to.exists() {
                    return Err("Something with that name already exists".into());
                }
                std::fs::rename(&path, to)
            }
            FileOp::Delete {
                paths, permanent: true, ..
            } => paths.iter().try_for_each(|p| {
                let path = std::path::Path::new(p);
                if path.is_dir() {
                    std::fs::remove_dir_all(path)
                } else {
                    std::fs::remove_file(path)
                }
            }),
            _ => return Err(WINDOWS_ONLY.into()),
        };
        result
            .map(|_| Performed {
                completed: true,
                items: Vec::new(),
            })
            .map_err(|e| e.to_string())
    }

    pub fn set_clipboard_files(_: isize, _: &[String], _: bool) -> Result<(), String> {
        Err(WINDOWS_ONLY.into())
    }

    pub fn clipboard_files(_: isize) -> Result<Option<ClipboardFiles>, String> {
        Ok(None)
    }

    pub fn clipboard_content(_: isize) -> Result<Option<Clip>, String> {
        Ok(None)
    }

    pub fn clear_clipboard(_: isize) -> Result<(), String> {
        Ok(())
    }

    pub fn show_properties(_: isize, _: &str) -> Result<(), String> {
        Err(WINDOWS_ONLY.into())
    }

    pub fn open_with(_: isize, _: String) -> Result<(), String> {
        Err(WINDOWS_ONLY.into())
    }

    pub fn run_as_admin(_: isize, _: String) -> Result<(), String> {
        Err(WINDOWS_ONLY.into())
    }

    pub fn open_item(_: isize, _: String) -> Result<Option<String>, String> {
        Err(WINDOWS_ONLY.into())
    }

    pub fn start_drag(_: isize, _: &[String], _: bool) -> Result<String, String> {
        Err(WINDOWS_ONLY.into())
    }

    pub fn open_terminal(_: &str) -> Result<(), String> {
        Err(WINDOWS_ONLY.into())
    }

    pub fn windows_share(_: isize, _: &[String]) -> Result<(), String> {
        Err(WINDOWS_ONLY.into())
    }

    pub fn eject_drive(_: isize, _: &str) -> Result<(), String> {
        Err(WINDOWS_ONLY.into())
    }

    pub fn mount_disk_image(_: isize, _: &str) -> Result<Option<String>, String> {
        Err(WINDOWS_ONLY.into())
    }

    pub fn mounts_by_default(_: &str) -> bool {
        false
    }

    pub fn set_cloud_pin(_: &[String], _: bool) -> Result<(), String> {
        Err(WINDOWS_ONLY.into())
    }

    pub fn set_desktop_wallpaper(_: &str) -> Result<(), String> {
        Err(WINDOWS_ONLY.into())
    }

    pub fn rotate_image(_: &str, _: bool) -> Result<(), String> {
        Err(WINDOWS_ONLY.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 2 by 2 DIB: red and green on top, blue and white below, as a 40-byte header (or a V5 one with
    /// colour masks, repeated after it with `repeat` as Windows does) and its rows, bottom-up unless
    /// `top_down`; 32-bit pixels carry `alpha`.
    fn dib_with(bits: u16, v5: bool, top_down: bool, alpha: u8, repeat: bool) -> Vec<u8> {
        let masks = [0x00ff_0000u32, 0x0000_ff00, 0x0000_00ff];
        let mut d = Vec::new();
        d.extend((if v5 { 124u32 } else { 40 }).to_le_bytes());
        d.extend(2i32.to_le_bytes());
        d.extend((if top_down { -2i32 } else { 2 }).to_le_bytes());
        d.extend(1u16.to_le_bytes());
        d.extend(bits.to_le_bytes());
        d.extend((if v5 { 3u32 } else { 0 }).to_le_bytes());
        d.extend([0u8; 20]);
        if v5 {
            for mask in masks.into_iter().chain([0xff00_0000]) {
                d.extend(mask.to_le_bytes());
            }
            d.resize(124, 0);
            if repeat {
                d.extend(masks.iter().flat_map(|m| m.to_le_bytes()));
            }
        }
        // Blue, green, red bytes.
        let (top, bottom) = ([[0, 0, 255], [0, 255, 0]], [[255, 0, 0], [255, 255, 255]]);
        for row in if top_down { [top, bottom] } else { [bottom, top] } {
            let mut line: Vec<u8> = Vec::new();
            for px in row {
                line.extend(px);
                if bits == 32 {
                    line.push(alpha);
                }
            }
            line.resize(line.len().div_ceil(4) * 4, 0);
            d.extend(line);
        }
        d
    }

    fn dib(bits: u16, v5: bool, top_down: bool, alpha: u8) -> Vec<u8> {
        dib_with(bits, v5, top_down, alpha, false)
    }

    fn pixels(png: &[u8]) -> Vec<u8> {
        let mut reader = png::Decoder::new(std::io::Cursor::new(png)).read_info().unwrap();
        let mut rgba = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut rgba).unwrap();
        assert_eq!((info.width, info.height, info.color_type), (2, 2, png::ColorType::Rgba));
        rgba
    }

    #[test]
    fn makes_pngs_of_bitmaps() {
        let opaque = |a: u8| vec![255, 0, 0, a, 0, 255, 0, a, 0, 0, 255, a, 255, 255, 255, a];
        // 24-bit, bottom-up, as a screenshot is.
        assert_eq!(pixels(&dib_to_png(&dib(24, false, false, 0)).unwrap()), opaque(255));
        // 32-bit with an alpha a V5 header vouches for, top-down.
        assert_eq!(pixels(&dib_to_png(&dib(32, true, true, 128)).unwrap()), opaque(128));
        // A plain 32-bit DIB leaves alpha 0: it's opaque, not invisible.
        assert_eq!(pixels(&dib_to_png(&dib(32, false, false, 0)).unwrap()), opaque(255));
        // Windows' own CF_DIBV5 of a bitmap: its masks again after the header, then the pixels.
        assert_eq!(
            pixels(&dib_to_png(&dib_with(32, true, false, 0, true)).unwrap()),
            opaque(255)
        );
        // Paletted, or cut short: no PNG, so a .bmp of it as it is.
        let paletted = dib(8, false, false, 0);
        assert!(dib_to_png(&paletted).is_none());
        let full = dib(24, false, false, 0);
        assert!(dib_to_png(&full[..full.len() - 3]).is_none());
        let bmp = dib_to_bmp(&full);
        assert_eq!(&bmp[..2], b"BM");
        assert_eq!(
            u32::from_le_bytes(bmp[2..6].try_into().unwrap()) as usize,
            14 + full.len()
        );
        assert_eq!(u32::from_le_bytes(bmp[10..14].try_into().unwrap()), 14 + 40);
        assert_eq!(dib_pixels_at(&paletted), Some(40 + 4 * 256));
    }

    #[cfg(windows)]
    #[test]
    fn quarter_turns_go_round() {
        for start in 1..=8 {
            let mut at = start;
            for _ in 0..4 {
                at = imp::turn(at, true);
            }
            assert_eq!(at, start, "four turns of {start}");
            assert_eq!(
                imp::turn(imp::turn(start, true), false),
                start,
                "a turn and back from {start}"
            );
        }
        // As taken, then turned right: the viewer turns it a quarter clockwise (EXIF 6).
        assert_eq!(imp::turn(1, true), 6);
        assert_eq!(imp::turn(0, false), 8);
    }

    #[cfg(windows)]
    #[test]
    fn draws_drag_preview_card_with_badge() {
        let side = 96;
        let icon = vec![255u8; 16 * 16 * 4];
        let mut single = vec![0u8; side * side * 4];
        let mut multi = vec![0u8; side * side * 4];
        imp::draw_drag_card(&mut single, side, &icon, 16, 16, 1);
        imp::draw_drag_card(&mut multi, side, &icon, 16, 16, 12);
        // Center of the card is opaque/translucent; multi-item card also draws the stacked card and badge.
        assert!(single[(44 * side + 44) * 4 + 3] > 200);
        assert_ne!(single, multi);
    }

    #[test]
    fn a_busy_clipboard_is_waited_for_with_growing_pauses_for_about_a_second() {
        use std::time::Duration;
        let ms = Duration::from_millis;
        let mut pauses = Vec::new();
        let (mut waited, mut last) = (Duration::ZERO, None);
        while let Some(pause) = clipboard_pause(waited, last) {
            pauses.push(pause);
            waited += pause;
            last = Some(pause);
        }
        assert_eq!(pauses[..7], [ms(5), ms(10), ms(20), ms(40), ms(80), ms(160), ms(200)]);
        assert!(pauses.iter().all(|&p| p <= ms(200)));
        assert_eq!(waited, CLIPBOARD_PATIENCE, "the waits add up to the patience exactly");
    }

    #[test]
    fn a_clipboard_call_is_tried_again_while_busy_and_not_after_another_error() {
        use std::cell::Cell;
        use std::time::Duration;
        let run = |busy_for: usize, then: Result<u8, String>| {
            let (tries, waited) = (Cell::new(0usize), Cell::new(Duration::ZERO));
            let answer = crate::host::async_runtime::block_on(patiently(
                || {
                    tries.set(tries.get() + 1);
                    let answer = if tries.get() <= busy_for {
                        Err(CLIPBOARD_BUSY.to_string())
                    } else {
                        then.clone()
                    };
                    async move { answer }
                },
                |wait| {
                    waited.set(waited.get() + wait);
                    async {}
                },
            ));
            (answer, tries.get(), waited.get())
        };
        // Held by another app for three tries, then free: the fourth try reads it.
        assert_eq!(run(3, Ok(7)), (Ok(7), 4, Duration::from_millis(5 + 10 + 20)));
        // Another error is said at once.
        assert_eq!(
            run(0, Err("Out of memory".into())),
            (Err("Out of memory".into()), 1, Duration::ZERO)
        );
        // Held for good: tried for the whole patience, then said.
        let (answer, tries, waited) = run(usize::MAX, Ok(0));
        assert_eq!(answer, Err(CLIPBOARD_BUSY.to_string()));
        assert!(tries > 5);
        assert_eq!(waited, CLIPBOARD_PATIENCE);
    }
}
