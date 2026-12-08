//! The shell's windows (`IShellWindows`): opening places in File Explorer, where the known folders its `shell:` names
//! stand for are, and a stand-in for a folder among its windows, which hears the items apps ask it to select.
//!
//! `SHOpenFolderAndSelectItems` asks a shell window showing a folder to select an item in it, and with none opens the
//! folder and waits about 20 s for such a window. The stand-in is a hidden window with just enough of a shell window's
//! interfaces, registered under every ID list an app may ask for the folder by (`IdList::names`).

mod explorer;
mod known;
mod stand;

pub use explorer::{SelectError, open, open_and_select};
pub use known::{KnownFolder, known_folder};

use crate::abi::size_u32;
use crate::com::{OnThread, Sta, this_thread};
use crate::error::{CallError, Named};
use crate::message;
use crate::shell::IdList;
use crate::window::{Hwnd, register_class};
use stand::{Kept, Stand};
use std::cell::{Cell, RefCell};
use std::marker::PhantomData;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;
use windows::Win32::Foundation::{E_INVALIDARG, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAK, DwmSetWindowAttribute};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, IDispatch};
use windows::Win32::System::Variant::{InitVariantFromBuffer, VARIANT, VariantClear};
use windows::Win32::UI::Shell::{
    ILGetSize, IShellWindows, SVSI_DESELECTOTHERS, SVSI_EDIT, SVSI_ENSUREVISIBLE, SVSI_FOCUSED, SVSI_SELECT,
    SWC_BROWSER, ShellWindows,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, SetTimer, WA_INACTIVE, WINDOW_STYLE, WM_ACTIVATE, WM_CLOSE,
    WM_TIMER, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
};
use windows::core::{BOOL, ComObject, HSTRING, w};

/// The stand-in's window class.
const CLASS: &str = "GlintShellWindow";
/// Its timers: the end of its hold, and the moment after an item was told.
const HOLD_TIMER: usize = 1;
const SETTLE_TIMER: usize = 2;
/// After an item was told, how long the stand-in stays: the shell's calls after `SelectItem` (bringing the window
/// forward) still find it, this process may still pass the foreground on, and so does an app's next call, whose
/// item starts the wait again.
const SETTLE: Duration = Duration::from_millis(200);

/// What a stand-in heard.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Heard {
    /// The item to select in the folder, by its path as the shell spells it.
    Selected(PathBuf),
    /// The shell brought the folder's hidden window forward, so another window should come in its place.
    Activated,
}

/// Puts a stand-in for the folder at `path`, which it calls `name`, among the shell's windows, and hands what it hears
/// to `heard` as it hears it.
///
/// The stand-in answers through this thread's messages, which are handled here until `hold` ends or a moment after
/// the stand-in was told an item, so it suits a thread of its own. `heard` runs inside the shell's calls, so it
/// mustn't block.
///
/// # Errors
///
/// When the thread can't enter a single-threaded apartment, the shell can't parse `path` or give its list of windows,
/// or no stand-in could be made and registered.
pub fn stand_in(path: &Path, name: &str, hold: Duration, heard: impl Fn(Heard) + 'static) -> Result<(), CallError> {
    if hold.is_zero() {
        return Ok(());
    }
    // Left once `stand` has released everything COM made on this thread.
    Sta::run(|| {
        HEARD.with(|slot| *slot.borrow_mut() = Some(Rc::new(heard)));
        let stood = stand(path, name, hold);
        HEARD.with(|slot| slot.borrow_mut().take());
        stood
    })
}

/// Where a stand-in says what it heard.
type Tell = Rc<dyn Fn(Heard)>;

thread_local! {
    /// Where the stand-in on this thread says what it heard, for its window procedure and its `SelectItem`.
    static HEARD: RefCell<Option<Tell>> = const { RefCell::new(None) };
}

/// Whether an item the shell names with `flags` is said, `told` being whether one was said before: the first one,
/// and after it one that comes alone (`SVSI_DESELECTOTHERS`), which is the first of an app's next call. The other
/// items of a call join the selection, which a tab's reveal doesn't show.
fn said(flags: u32, told: bool) -> bool {
    let selects = (SVSI_SELECT.0 | SVSI_FOCUSED.0 | SVSI_ENSUREVISIBLE.0 | SVSI_EDIT.0) as u32;
    let alone = SVSI_DESELECTOTHERS.0 as u32;
    flags & selects != 0 && (!told || flags & alone != 0)
}

/// Says what the stand-in on this thread heard, at once: Glint's tab needn't wait for the stand-in to leave, which
/// takes another call to File Explorer, busy or not.
fn tell(what: Heard) {
    HEARD.with(|slot| {
        if let Some(heard) = slot.borrow().as_ref() {
            heard(what);
        }
    });
}

/// Registers a stand-in called `name` among the shell's windows under each ID list of `path` ([`IdList::names`]),
/// answers until `hold` ends or an item was told, and takes them out again.
///
/// # Errors
///
/// Any error from parsing `path`, reaching the shell's window list or timing the hold, and the last one from making
/// and registering a stand-in when none could be.
fn stand(path: &Path, name: &str, hold: Duration) -> Result<(), CallError> {
    let id_lists = IdList::names(path)?;
    // SAFETY: the class id lives until the call returns, and this thread is in an apartment.
    let windows: IShellWindows =
        unsafe { CoCreateInstance(&ShellWindows, None, CLSCTX_ALL) }.named("CoCreateInstance")?;
    // An ID list that can't be registered leaves the folder findable by its others.
    let mut standing: Vec<Standing> = Vec::with_capacity(id_lists.len());
    let mut failed = Ok(());
    for id_list in id_lists {
        // The first one's window keeps the thread's timers.
        let timers = standing.first().map(|first| first.window.handle);
        match Standing::new(&windows, name, id_list, timers) {
            Ok(one) => standing.push(one),
            Err(error) => failed = Err(error),
        }
    }
    // With none standing, every ID list failed and `failed` has the last error.
    let Some(first) = standing.first() else {
        return failed;
    };
    set_timer(first.window.handle, HOLD_TIMER, hold)?;
    message::run();
    Ok(())
}

/// Sets timer `id` of `window`, a window of this thread's, to go off after `after`, starting it again when it is
/// running.
///
/// # Errors
///
/// When Windows has no timer to spare, or the window isn't one of this thread's.
fn set_timer(window: Hwnd, id: usize, after: Duration) -> Result<(), CallError> {
    let ms = u32::try_from(after.as_millis()).unwrap_or(u32::MAX).max(1);
    // SAFETY: numbers, and no callback, so the timer posts WM_TIMER to the window. Windows checks the handle.
    if unsafe { SetTimer(Some(window.get()), id, ms, None) } == 0 {
        return Err(CallError::last("SetTimer"));
    }
    Ok(())
}

/// The stand-in under one of the folder's ID lists: among the shell's windows until dropped.
struct Standing<'a> {
    windows: &'a IShellWindows,
    /// What `Register` gave, and `RegisterPending` before it: the same when `Register` completed the pending one.
    cookie: i32,
    pending: i32,
    /// Alive while registered. It answers through `window`, so it is declared, and goes, before it.
    _stand: ComObject<Stand>,
    window: StandWindow,
}

impl<'a> Standing<'a> {
    /// A stand-in called `name`, registered under `id_list` in `windows`. `timers` is the window that keeps the
    /// thread's timers, when another stand-in's does; else this one's own.
    ///
    /// # Errors
    ///
    /// Any error from making the window or registering the stand-in with the shell.
    fn new(windows: &'a IShellWindows, name: &str, id_list: IdList, timers: Option<Hwnd>) -> Result<Self, CallError> {
        let location = Location::of(&id_list)?;
        let window = StandWindow::new()?;
        // Handles fit in 32 bits (HandleToLong), as Register takes them.
        let handle = i32::try_from(window.handle.raw())
            .map_err(|_| windows::core::Error::from(E_INVALIDARG))
            .named("IShellWindows::Register")?;
        let stand = ComObject::new(Stand {
            name: name.to_owned(),
            kept: OnThread::new(Kept {
                window: window.handle,
                timers: timers.unwrap_or(window.handle),
                id_list,
                told: Cell::new(false),
            }),
        });
        let dispatch: IDispatch = stand.cast().named("IUnknown::QueryInterface")?;
        let thread = this_thread().cast_signed();
        let empty = VARIANT::default();
        // SAFETY: both locations are valid VARIANTs that outlive the call.
        let pending = unsafe { windows.RegisterPending(thread, &raw const location.0, &raw const empty, SWC_BROWSER) }
            .named("IShellWindows::RegisterPending")?;
        // SAFETY: `dispatch` is the stand-in, alive while registered; the window is ours.
        let registered = unsafe { windows.Register(&dispatch, handle, SWC_BROWSER) }.named("IShellWindows::Register");
        let cookie = match registered {
            Ok(cookie) => cookie,
            Err(error) => {
                // SAFETY: the cookie RegisterPending gave above.
                let _ = unsafe { windows.Revoke(pending) };
                return Err(error);
            }
        };
        // SAFETY: the cookie Register gave, and a valid location.
        let _ = unsafe { windows.OnNavigate(cookie, &raw const location.0) };
        Ok(Standing {
            windows,
            cookie,
            pending,
            _stand: stand,
            window,
        })
    }
}

impl Drop for Standing<'_> {
    fn drop(&mut self) {
        // SAFETY: the cookies the calls in `new` gave, each revoked once.
        unsafe {
            let _ = self.windows.Revoke(self.cookie);
            if self.pending != self.cookie {
                let _ = self.windows.Revoke(self.pending);
            }
        }
    }
}

/// The stand-in's hidden window: never shown, and cloaked should a caller show it. It is destroyed when dropped, and
/// stays on the thread that made it, as only that thread can destroy it.
struct StandWindow {
    handle: Hwnd,
    _thread: PhantomData<*const ()>,
}

impl StandWindow {
    /// A hidden window for the stand-in to answer the shell through.
    ///
    /// # Errors
    ///
    /// When Windows won't register the class or make the window.
    fn new() -> Result<Self, CallError> {
        let class = HSTRING::from(CLASS);
        // SAFETY: `procedure` answers any message for a window of the class.
        let module = unsafe { register_class(&class, Some(procedure)) }?;
        // SAFETY: a registered class, names that live until the call returns, and no creation data.
        let handle = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                &class,
                w!("Glint"),
                WINDOW_STYLE(0),
                0,
                0,
                0,
                0,
                None,
                None,
                Some(module.into()),
                None,
            )
        }
        .named("CreateWindowExW")?;
        let cloak = BOOL::from(true);
        // SAFETY: the window was just made; the attribute's value is a BOOL that outlives the call, its size given.
        let _ = unsafe { DwmSetWindowAttribute(handle, DWMWA_CLOAK, (&raw const cloak).cast(), size_u32::<BOOL>()) };
        Ok(Self {
            handle: handle.into(),
            _thread: PhantomData,
        })
    }
}

impl Drop for StandWindow {
    fn drop(&mut self) {
        // SAFETY: a window this made, destroyed once, on the thread that made it (the value isn't `Send`).
        let _ = unsafe { DestroyWindow(self.handle.get()) };
    }
}

/// The stand-in's window procedure: its hold ending, the moment after an item, or a caller's `Quit` end the thread's
/// loop; being brought forward is said, so that another window comes instead.
///
/// # Safety
///
/// For Windows to call, with a message for a window of the stand-in's class.
unsafe extern "system" fn procedure(window: HWND, id: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match id {
        WM_TIMER | WM_CLOSE => {
            message::quit();
            LRESULT(0)
        }
        WM_ACTIVATE if u32::try_from(wparam.0 & 0xFFFF).is_ok_and(|state| state != WA_INACTIVE) => {
            tell(Heard::Activated);
            // SAFETY: the message as Windows passed it in.
            unsafe { DefWindowProcW(window, id, wparam, lparam) }
        }
        // SAFETY: the message as Windows passed it in.
        _ => unsafe { DefWindowProcW(window, id, wparam, lparam) },
    }
}

/// A folder's ID list as `IShellWindows` takes a location: a VARIANT holding its bytes. Cleared when dropped.
struct Location(VARIANT);

impl Location {
    /// `id_list` as a variant the shell's window list takes.
    ///
    /// # Errors
    ///
    /// When the ID list can't be put in a variant.
    fn of(id_list: &IdList) -> Result<Location, CallError> {
        // SAFETY: a valid ID list, whose size (its terminator included) ILGetSize says.
        let variant = unsafe { InitVariantFromBuffer(id_list.as_ptr().cast(), ILGetSize(Some(id_list.as_ptr()))) }
            .named("InitVariantFromBuffer")?;
        Ok(Location(variant))
    }
}

impl Drop for Location {
    fn drop(&mut self) {
        // SAFETY: the VARIANT InitVariantFromBuffer filled in, cleared once.
        let _ = unsafe { VariantClear(&raw mut self.0) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsStr;
    use std::sync::mpsc;
    use windows::Win32::System::Com::{CoTaskMemFree, IBindCtx};
    use windows::Win32::UI::Shell::Common::ITEMIDLIST;
    use windows::Win32::UI::Shell::{
        ILCreateFromPathW, SHGetDesktopFolder, SHOpenFolderAndSelectItems, SHParseDisplayName,
    };

    #[test]
    fn the_first_item_of_each_call_is_said() {
        // As `SHOpenFolderAndSelectItems` names a call's first item, and the ones after it.
        let first = (SVSI_SELECT.0 | SVSI_DESELECTOTHERS.0 | SVSI_ENSUREVISIBLE.0 | SVSI_FOCUSED.0) as u32;
        let joins = SVSI_SELECT.0 as u32;
        assert!(said(first, false));
        assert!(!said(joins, true), "a call's other items join the first");
        assert!(said(first, true), "an app's next call");
        assert!(said(joins, false), "a caller that only selects");
        assert!(!said(SVSI_DESELECTOTHERS.0 as u32, false), "nothing to select");
    }

    /// The real thing, against File Explorer's own list of windows: a stand-in for a folder, then
    /// `SHOpenFolderAndSelectItems` for a file in it, once for each way apps come by the ID lists they pass, one call
    /// after the other as an app's next call comes. Chromium and Electron ("Show in folder", Obsidian, VS Code) have
    /// the desktop folder parse the paths, the folder with a closing separator; most other apps call
    /// `ILCreateFromPath`; some call `SHParseDisplayName`. The scratch folder is in the user's profile wherever the
    /// temporary folder is: there the first two name it down from its drive and the last under its known folder,
    /// which the shell's window list holds for different folders. Each call finds the stand-in and tells it its file,
    /// said before the call returns. Ignored by default: it needs File Explorer running as the shell, and should the
    /// stand-in not be found, a File Explorer window opens on the scratch folder.
    /// `cargo test -p glint-win shell_windows -- --ignored`.
    #[test]
    #[ignore = "needs File Explorer as the shell; opens a window there if the stand-in isn't found"]
    fn show_in_folder_tells_the_stand_in_which_item() {
        /// How an app comes by the ID list of a path.
        type Parse = fn(&HSTRING) -> *mut ITEMIDLIST;
        let desktop_folder: Parse = |text| {
            let mut pidl = std::ptr::null_mut();
            // SAFETY: a NUL-terminated name and a local the call fills with an ID list, freed by the caller.
            unsafe {
                SHGetDesktopFolder()
                    .expect("the desktop folder")
                    .ParseDisplayName(
                        HWND::default(),
                        None::<&IBindCtx>,
                        text,
                        None,
                        &raw mut pidl,
                        std::ptr::null_mut(),
                    )
                    .expect("the desktop folder parses the path");
            }
            pidl
        };
        // SAFETY: a NUL-terminated path; the ID list is freed by the caller.
        let il_create: Parse = |text| unsafe { ILCreateFromPathW(text) };
        let sh_parse: Parse = |text| {
            let mut pidl = std::ptr::null_mut();
            // SAFETY: a NUL-terminated name and a local the call fills with an ID list, freed by the caller.
            unsafe { SHParseDisplayName(text, None::<&IBindCtx>, &raw mut pidl, 0, None) }
                .expect("the shell parses the path");
            pidl
        };

        let dir = std::env::temp_dir().join(format!("glint-shell-window-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let folder = dir.join("公司相关");
        std::fs::create_dir_all(&folder).expect("a scratch folder");
        let files = ["文档.txt", "next.txt", "last.txt"].map(|name| folder.join(name));
        for file in &files {
            std::fs::write(file, "hi").expect("a scratch file");
        }
        let mut closed = folder.clone().into_os_string();
        closed.push(std::path::MAIN_SEPARATOR_STR);

        let (heard_in, heard) = mpsc::channel();
        let standing = std::thread::spawn({
            let folder = folder.clone();
            move || {
                stand_in(&folder, "公司相关", Duration::from_secs(10), move |h| {
                    let _ = heard_in.send(h);
                })
                .is_ok()
            }
        });
        // Long enough for the stand-in to be registered.
        std::thread::sleep(Duration::from_millis(500));

        // How long the call for `file` took, its ID lists parsed by `parse`.
        let show = |parse: Parse, folder: &OsStr, file: &Path| {
            let started = std::time::Instant::now();
            let dir_pidl = parse(&HSTRING::from(folder));
            let file_pidl = parse(&HSTRING::from(file.as_os_str()));
            assert!(!dir_pidl.is_null() && !file_pidl.is_null());
            // SAFETY: two valid ID lists, the shell's, freed here.
            unsafe {
                SHOpenFolderAndSelectItems(dir_pidl, Some(&[file_pidl.cast_const()]), 0)
                    .expect("the shell shows the file");
                CoTaskMemFree(Some(dir_pidl.cast_const().cast()));
                CoTaskMemFree(Some(file_pidl.cast_const().cast()));
            }
            started.elapsed()
        };
        let _apartment = Sta::enter().expect("the test thread enters an apartment");
        let answered = [
            show(desktop_folder, closed.as_os_str(), &files[0]),
            show(il_create, folder.as_os_str(), &files[1]),
            show(sh_parse, closed.as_os_str(), &files[2]),
        ];
        // What the stand-in heard while the shell asked, before it left.
        let said_at_once: Vec<Heard> = heard.try_iter().filter(|h| *h != Heard::Activated).collect();

        assert!(
            standing.join().expect("the stand-in's thread finishes"),
            "the stand-in stood"
        );
        let _ = std::fs::remove_dir_all(&dir);
        // The shell spells the folder from the disk, which may differ in case.
        assert_eq!(said_at_once.len(), files.len(), "{said_at_once:?}");
        for (said, file) in said_at_once.iter().zip(&files) {
            assert!(
                matches!(said, Heard::Selected(path) if path.as_os_str().eq_ignore_ascii_case(file)),
                "{said:?} for {}",
                file.display()
            );
        }
        // Found at once, not after the shell's wait for a window.
        for took in answered {
            assert!(
                took < Duration::from_secs(2),
                "SHOpenFolderAndSelectItems took {took:?}"
            );
        }
    }
}
