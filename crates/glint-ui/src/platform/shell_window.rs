//! A folder handed to Glint, findable among the shell's windows for a while ([#13]).
//!
//! "Show in folder" in a browser, Obsidian's "Show in system explorer", VS Code's "Reveal in File Explorer" and most
//! other apps call Windows' `SHOpenFolderAndSelectItems`. It looks among the shell's windows (`IShellWindows`) for one
//! showing the folder and asks it to select the item. When there is none, it opens the folder as a double-click
//! would, which starts Glint once folders open here, and then looks for a window of that folder to appear, to ask it.
//! Glint's window isn't a shell window: the item wasn't selected, and the app kept looking until it gave up.
//!
//! So for a while after Glint is handed a folder, a stand-in for it waits among the shell's windows: a hidden window
//! with just enough of one (`IWebBrowserApp`, `IServiceProvider` and `IShellView`, as `SHOpenFolderAndSelectItems`
//! asks for them) to be found by its folder and told which item to select. What it hears goes to Glint's tab of the
//! folder ([`Heard`]) as it hears it. The Files app does the same (files-community/Files#18784).
//!
//! The shell's windows are found by the ID list of their folder, and a folder in the user's profile has two: one
//! under the known folder it is in, one down from its drive. Which of them an app asks with is up to how it parsed
//! the path, so the stand-in waits under both (`Pidl::names`).
//!
//! A stand-in that isn't found costs more than that one app's wait (about 20 s): Electron apps such as Obsidian make
//! their shell calls one at a time on a single thread, so every "Show in folder" and "Open" after it waits too.
//!
//! [#13]: https://github.com/shadijhade/glint/issues/13

use glint_model::paths::{base_name, join_path, parent_path, same_path};
use std::thread::JoinHandle;
use std::time::Duration;

/// How long a folder handed to Glint can be found among the shell's windows. An app that asked for an item in it
/// finds the stand-in as it joins them: `SHOpenFolderAndSelectItems` looks once it opened the folder and again each
/// time a window joins, for about 20 s. A stand-in that was told its item goes a moment later; the rest is room for
/// an app that opens the folder first and asks for the item after.
pub const HOLD: Duration = Duration::from_secs(5);

/// What the stand-in for a folder heard.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Heard {
    /// The item to select in the folder, by its path.
    Selected(String),
    /// The shell brought the folder's window forward: the stand-in is hidden, so Glint's own window should come.
    Activated,
}

/// Puts a stand-in for `folder` among the shell's windows for `hold`, on a thread of its own, and hands what it hears
/// to `heard` there as it hears it (so `heard` mustn't block). It goes a moment after it was told an item. None when
/// the thread couldn't start.
pub fn stand_in(folder: String, hold: Duration, heard: impl Fn(Heard) + Send + 'static) -> Option<JoinHandle<()>> {
    std::thread::Builder::new()
        .name("glint-shell-window".into())
        .spawn(move || {
            let heard: std::rc::Rc<dyn Fn(Heard)> = std::rc::Rc::new(heard);
            imp::serve(&folder, hold, &heard);
        })
        .ok()
}

/// The item's path as Glint spells it: `folder` as Glint has it, and the item's own name, when the item is in it (the
/// shell spells the folder from the disk, which may differ in case); the shell's path otherwise.
fn in_folder(folder: &str, item: &str) -> String {
    if same_path(&parent_path(item), folder) {
        join_path(folder, base_name(item))
    } else {
        item.to_string()
    }
}

#[cfg(windows)]
mod imp {
    use super::{Heard, in_folder};
    use crate::platform::on_thread::OnThread;
    use std::cell::{Cell, RefCell};
    use std::ffi::c_void;
    use std::rc::Rc;
    use std::time::Duration;
    use windows::Win32::Foundation::{
        DISP_E_MEMBERNOTFOUND, DISP_E_UNKNOWNNAME, E_NOINTERFACE, E_NOTIMPL, E_OUTOFMEMORY, E_POINTER, HWND, LPARAM,
        LRESULT, RECT, SHANDLE_PTR, VARIANT_BOOL, VARIANT_FALSE, VARIANT_TRUE, WPARAM,
    };
    use windows::Win32::Graphics::Dwm::{DWMWA_CLOAK, DwmSetWindowAttribute};
    use windows::Win32::System::Com::{
        CLSCTX_ALL, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
        CoUninitialize, DISPATCH_FLAGS, DISPPARAMS, EXCEPINFO, IBindCtx, IDispatch, IDispatch_Impl, IServiceProvider,
        IServiceProvider_Impl, ITypeInfo,
    };
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::Ole::IOleWindow_Impl;
    use windows::Win32::System::Threading::GetCurrentThreadId;
    use windows::Win32::System::Variant::{InitVariantFromBuffer, VARIANT, VariantClear};
    use windows::Win32::UI::Controls::LPFNSVADDPROPSHEETPAGE;
    use windows::Win32::UI::Shell::Common::ITEMIDLIST;
    use windows::Win32::UI::Shell::{
        _SVGIO, FOLDERSETTINGS, ILCombine, ILGetSize, ILIsEqual, IShellBrowser, IShellView, IShellView_Impl,
        IShellWindows, IWebBrowser_Impl, IWebBrowserApp, IWebBrowserApp_Impl, SHGetDesktopFolder, SHGetNameFromIDList,
        SHParseDisplayName, SIGDN_FILESYSPATH, SVSI_DESELECTOTHERS, SVSI_EDIT, SVSI_ENSUREVISIBLE, SVSI_FOCUSED,
        SVSI_SELECT, SWC_BROWSER, ShellWindows,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, MSG, PostMessageW,
        PostQuitMessage, RegisterClassW, SetTimer, TranslateMessage, WA_INACTIVE, WINDOW_STYLE, WM_ACTIVATE, WM_CLOSE,
        WM_TIMER, WNDCLASSW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    };
    use windows::core::{
        BOOL, BSTR, ComObject, GUID, HRESULT, HSTRING, IUnknown, IUnknownImpl, Interface, PCWSTR, Ref, implement, w,
    };

    /// The stand-in's window class.
    const CLASS: PCWSTR = w!("GlintShellWindow");
    /// Its timers: the end of its hold, and the moment after an item was told.
    const HOLD_TIMER: usize = 1;
    const SETTLE_TIMER: usize = 2;
    /// After an item was told, how long the stand-in stays: the shell's calls after `SelectItem` (bringing the window
    /// forward) still find it, this process may still pass the foreground on, and so does an app's next call, whose
    /// item starts the wait again.
    const SETTLE_MS: u32 = 200;

    /// Where a stand-in says what it heard.
    type Tell = Rc<dyn Fn(Heard)>;

    thread_local! {
        /// Where the stand-in on this thread says what it heard, for its window procedure and its `SelectItem`.
        static HEARD: RefCell<Option<Tell>> = const { RefCell::new(None) };
    }

    /// Whether an item the shell names with `flags` is said, `told` being whether one was said before: the first one,
    /// and after it one that comes alone (`SVSI_DESELECTOTHERS`), which is the first of an app's next call. The other
    /// items of a call join the selection, which a tab's reveal doesn't show.
    pub(super) fn said(flags: u32, told: bool) -> bool {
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

    /// The stand-in's thread: COM as a single-threaded apartment (the shell's calls come through its messages), and
    /// the stand-in until its hold ends or it was told an item.
    pub(super) fn serve(folder: &str, hold: Duration, heard: &Tell) {
        if hold.is_zero() {
            return;
        }
        // SAFETY: COM for this thread, once; balanced below when it succeeded.
        let com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
        if com.is_err() {
            return;
        }
        HEARD.with(|slot| *slot.borrow_mut() = Some(heard.clone()));
        // Without a stand-in, an app looking for the folder waits until it gives up, as it did before Glint had one.
        let _ = stand(folder, hold);
        HEARD.with(|slot| slot.borrow_mut().take());
        // SAFETY: balances the CoInitializeEx above; everything COM made on this thread was let go in `stand`.
        unsafe { CoUninitialize() };
    }

    /// Registers a stand-in for `folder` among the shell's windows under each of its names ([`Pidl::names`]), answers
    /// until `hold` ends or an item was told, and takes them out again.
    ///
    /// # Errors
    ///
    /// Any error from parsing `folder` or reaching the shell's window list, and the last one from making and
    /// registering a stand-in when none could be.
    fn stand(folder: &str, hold: Duration) -> windows::core::Result<()> {
        let names = Pidl::names(folder)?;
        // SAFETY: plain COM creation on this initialised thread; ShellWindows is File Explorer's (out of process).
        let windows: IShellWindows = unsafe { CoCreateInstance(&ShellWindows, None, CLSCTX_ALL) }?;
        // A name that can't be registered leaves the folder findable by its others.
        let mut standing: Vec<Standing> = Vec::with_capacity(names.len());
        let mut failed = None;
        for name in names {
            // The first one's window keeps the thread's timers.
            let timers = standing.first().map(|first| first.window.0);
            match Standing::new(&windows, folder, name, timers) {
                Ok(one) => standing.push(one),
                Err(e) => failed = Some(e),
            }
        }
        let Some(first) = standing.first() else {
            return Err(failed.unwrap_or_else(|| E_POINTER.into()));
        };
        let hold_ms = u32::try_from(hold.as_millis()).unwrap_or(u32::MAX).max(1);
        // SAFETY: a timer on our own window, set from its thread.
        unsafe { SetTimer(Some(first.window.0), HOLD_TIMER, hold_ms, None) };
        pump();
        Ok(())
    }

    /// The stand-in under one of the folder's names: among the shell's windows until dropped.
    struct Standing<'a> {
        windows: &'a IShellWindows,
        /// What `Register` gave, and `RegisterPending` before it: the same when `Register` completed the pending one.
        cookie: i32,
        pending: i32,
        /// Alive while registered. It answers through `window`, so it is declared, and goes, before it.
        _stand: ComObject<Stand>,
        window: Window,
    }

    impl<'a> Standing<'a> {
        /// A stand-in for `folder`, registered under `name` in `windows`. `timers` is the window that keeps the
        /// thread's timers, when another stand-in's does; else this one's own.
        ///
        /// # Errors
        ///
        /// Any error from making the window or registering the stand-in with the shell.
        fn new(
            windows: &'a IShellWindows,
            folder: &str,
            name: Pidl,
            timers: Option<HWND>,
        ) -> windows::core::Result<Self> {
            let location = Location::of(&name)?;
            let window = Window::new()?;
            // Handles fit in 32 bits (HandleToLong), as Register takes them.
            let handle = i32::try_from(window.0.0 as isize)
                .map_err(|_| windows::core::Error::from(windows::Win32::Foundation::E_INVALIDARG))?;
            let stand = ComObject::new(Stand {
                folder: folder.to_string(),
                kept: OnThread::new(Kept {
                    window: window.0,
                    timers: timers.unwrap_or(window.0),
                    pidl: name,
                    told: Cell::new(false),
                }),
            });
            let dispatch: IDispatch = stand.cast()?;
            // SAFETY: plain call.
            let thread = unsafe { GetCurrentThreadId() }.cast_signed();
            let empty = VARIANT::default();
            // SAFETY: both locations are valid VARIANTs that outlive the call.
            let pending =
                unsafe { windows.RegisterPending(thread, &raw const location.0, &raw const empty, SWC_BROWSER) }?;
            // SAFETY: `dispatch` is the stand-in, alive while registered; the window is ours.
            let cookie = match unsafe { windows.Register(&dispatch, handle, SWC_BROWSER) } {
                Ok(cookie) => cookie,
                Err(e) => {
                    // SAFETY: the cookie RegisterPending gave above.
                    let _ = unsafe { windows.Revoke(pending) };
                    return Err(e);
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

    /// This thread's messages, until `WM_QUIT`: the shell's calls to the stand-in come through them.
    fn pump() {
        let mut message = MSG::default();
        // SAFETY: the message loop of the thread that owns the window; ends on WM_QUIT (0) or an error (-1).
        unsafe {
            while GetMessageW(&raw mut message, None, 0, 0).0 > 0 {
                let _ = TranslateMessage(&raw const message);
                DispatchMessageW(&raw const message);
            }
        }
    }

    /// The stand-in's window procedure: its hold ending, the moment after an item, or a caller's `Quit` end the
    /// thread's loop; being brought forward is said, so Glint's own window comes instead.
    ///
    /// # Safety
    /// For Windows to call, as the window procedure of the stand-in's window.
    unsafe extern "system" fn stand_proc(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        match message {
            WM_TIMER | WM_CLOSE => {
                // SAFETY: ends this thread's message loop.
                unsafe { PostQuitMessage(0) };
                LRESULT(0)
            }
            WM_ACTIVATE if u32::try_from(wparam.0 & 0xFFFF).is_ok_and(|state| state != WA_INACTIVE) => {
                tell(Heard::Activated);
                // SAFETY: the default handling of the message, with the arguments we were given.
                unsafe { DefWindowProcW(window, message, wparam, lparam) }
            }
            // SAFETY: forwarding an unhandled message to the default procedure with the arguments we were given.
            _ => unsafe { DefWindowProcW(window, message, wparam, lparam) },
        }
    }

    /// The stand-in's hidden window: never shown, and cloaked should a caller show it. Destroyed when dropped.
    struct Window(HWND);

    impl Window {
        /// A hidden window for the stand-in to answer the shell through.
        ///
        /// # Errors
        ///
        /// When the window class can't be registered or the window can't be created.
        fn new() -> windows::core::Result<Window> {
            // SAFETY: class registration and window creation on this thread, with a static class name and a procedure
            // of the required signature.
            let window = unsafe {
                let module = GetModuleHandleW(None)?;
                let class = WNDCLASSW {
                    lpfnWndProc: Some(stand_proc),
                    hInstance: module.into(),
                    lpszClassName: CLASS,
                    ..Default::default()
                };
                // Zero when an earlier stand-in in this process registered it already.
                RegisterClassW(&raw const class);
                CreateWindowExW(
                    WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                    CLASS,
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
                )?
            };
            let cloak = BOOL::from(true);
            // SAFETY: the window was just made; the attribute's value is a BOOL that outlives the call, its size given.
            let _ = unsafe {
                DwmSetWindowAttribute(
                    window,
                    DWMWA_CLOAK,
                    (&raw const cloak).cast(),
                    glint_model::num::size_u32::<BOOL>(),
                )
            };
            Ok(Window(window))
        }
    }

    impl Drop for Window {
        fn drop(&mut self) {
            // SAFETY: our own window, destroyed once, on the thread that made it.
            let _ = unsafe { DestroyWindow(self.0) };
        }
    }

    /// An ID list the shell allocated, freed when dropped.
    struct Pidl(*mut ITEMIDLIST);

    impl Pidl {
        /// Every ID list an app may ask the shell's windows for `path` by. The shell has two for a folder in the user's
        /// profile: one under the known folder it is in (Documents, Downloads, the profile itself), and one down from
        /// its drive. Its window list holds them for different folders (`ILIsEqual`), so a stand-in under one isn't
        /// found by an app that asks with the other, and which one an app asks with is up to how it parsed the path:
        /// `SHParseDisplayName` and shell items give the first, `ILCreateFromPath` and the desktop folder's
        /// `ParseDisplayName` (Chromium and Electron, so Obsidian and VS Code) the second. Elsewhere the two are one.
        ///
        /// # Errors
        ///
        /// When the shell can't parse `path` either way.
        fn names(path: &str) -> windows::core::Result<Vec<Pidl>> {
            match (Pidl::parse(path), Pidl::parse_plain(path)) {
                (Ok(known), Ok(plain)) if known.same(&plain) => Ok(vec![known]),
                (Ok(known), Ok(plain)) => Ok(vec![known, plain]),
                (Ok(one), Err(_)) | (Err(_), Ok(one)) => Ok(vec![one]),
                (Err(e), Err(_)) => Err(e),
            }
        }

        /// The item ID list of `path` as the shell names it: under the known folder it is in, when it is in one.
        ///
        /// # Errors
        ///
        /// When the shell can't parse `path`.
        fn parse(path: &str) -> windows::core::Result<Pidl> {
            let mut pidl = std::ptr::null_mut();
            // SAFETY: the name is a NUL-terminated string that outlives the call; `pidl` is a local the call fills with
            // an ID list that `Pidl` frees.
            unsafe { SHParseDisplayName(&HSTRING::from(path), None::<&IBindCtx>, &raw mut pidl, 0, None) }?;
            if pidl.is_null() {
                return Err(E_POINTER.into());
            }
            Ok(Pidl(pidl))
        }

        /// The item ID list of `path` down from its drive: the desktop folder parses it, which names no known folder
        /// unless asked to (`STR_PARSE_TRANSLATE_ALIASES`).
        ///
        /// # Errors
        ///
        /// When the desktop folder can't parse `path`.
        fn parse_plain(path: &str) -> windows::core::Result<Pidl> {
            let mut pidl = std::ptr::null_mut();
            // SAFETY: the name is a NUL-terminated string that outlives the call; `pidl` is a local the call fills with
            // an ID list that `Pidl` frees; no window, bind context, count of parsed characters or attributes.
            unsafe {
                SHGetDesktopFolder()?.ParseDisplayName(
                    HWND::default(),
                    None::<&IBindCtx>,
                    &HSTRING::from(path),
                    None,
                    &raw mut pidl,
                    std::ptr::null_mut(),
                )
            }?;
            if pidl.is_null() {
                return Err(E_POINTER.into());
            }
            Ok(Pidl(pidl))
        }

        /// Whether the shell holds the two for one item, as its window list compares the folders it is asked for.
        fn same(&self, other: &Pidl) -> bool {
            // SAFETY: two valid ID lists.
            unsafe { ILIsEqual(self.0, other.0) }.as_bool()
        }

        /// Its path on disk.
        fn path(&self) -> Option<String> {
            // SAFETY: a valid ID list; the string it returns is ours to free, once.
            let name = unsafe { SHGetNameFromIDList(self.0, SIGDN_FILESYSPATH) }.ok()?;
            // SAFETY: the NUL-terminated string the call above returned.
            let text = unsafe { name.to_string() }.ok();
            // SAFETY: allocated by SHGetNameFromIDList for us; not used after this.
            unsafe { CoTaskMemFree(Some(name.0 as *const c_void)) };
            text
        }
    }

    impl Drop for Pidl {
        fn drop(&mut self) {
            // SAFETY: allocated by the shell with CoTaskMemAlloc (or null), freed once.
            unsafe { CoTaskMemFree(Some(self.0 as *const c_void)) };
        }
    }

    /// A folder's ID list as `IShellWindows` takes a location: a VARIANT holding its bytes. Cleared when dropped.
    struct Location(VARIANT);

    impl Location {
        /// `pidl` as a variant the shell's window list takes.
        ///
        /// # Errors
        ///
        /// When the ID list can't be put in a variant.
        fn of(pidl: &Pidl) -> windows::core::Result<Location> {
            // SAFETY: a valid ID list, whose size (its terminator included) ILGetSize says.
            let variant = unsafe { InitVariantFromBuffer(pidl.0 as *const c_void, ILGetSize(Some(pidl.0))) }?;
            Ok(Location(variant))
        }
    }

    impl Drop for Location {
        fn drop(&mut self) {
            // SAFETY: the VARIANT InitVariantFromBuffer filled in, cleared once.
            let _ = unsafe { VariantClear(&raw mut self.0) };
        }
    }

    /// The stand-in: a folder's window as far as `SHOpenFolderAndSelectItems` asks of one. Its `Document` and services
    /// are itself; `SelectItem` is the only call that does anything.
    #[expect(
        clippy::inline_always,
        reason = "windows-rs' #[implement] adds #[inline(always)] helpers, spanned to the interfaces named here"
    )]
    mod stand {
        use super::{IServiceProvider, IShellView, IWebBrowserApp, Kept, OnThread, implement};

        #[implement(IWebBrowserApp, IServiceProvider, IShellView, Agile = false)]
        pub(super) struct Stand {
            /// The folder as Glint has it.
            pub(super) folder: String,
            /// What only this thread uses: the stand-in isn't agile, so the shell's calls come through its window's
            /// messages, here.
            pub(super) kept: OnThread<Kept>,
        }
    }
    use stand::{Stand, Stand_Impl};

    /// What the stand-in keeps on its thread.
    struct Kept {
        window: HWND,
        /// The window that keeps the thread's timers: one moment after an item for all of a folder's stand-ins, so
        /// an item told to any of them starts it again.
        timers: HWND,
        pidl: Pidl,
        /// Whether the shell told an item yet ([`said`]).
        told: Cell<bool>,
    }

    impl Stand_Impl {
        /// The stand-in as an `IDispatch`.
        ///
        /// # Errors
        ///
        /// When the stand-in can't be cast to `IDispatch`.
        fn dispatch(&self) -> windows::core::Result<IDispatch> {
            self.to_interface::<IWebBrowserApp>().cast()
        }
    }

    impl IShellView_Impl for Stand_Impl {
        fn TranslateAccelerator(&self, _: *const windows::Win32::UI::WindowsAndMessaging::MSG) -> HRESULT {
            E_NOTIMPL
        }

        fn EnableModeless(&self, _: BOOL) -> windows::core::Result<()> {
            Ok(())
        }

        fn UIActivate(&self, _: u32) -> windows::core::Result<()> {
            Ok(())
        }

        fn Refresh(&self) -> windows::core::Result<()> {
            Ok(())
        }

        fn CreateViewWindow(
            &self,
            _: Ref<IShellView>,
            _: *const FOLDERSETTINGS,
            _: Ref<IShellBrowser>,
            _: *const RECT,
        ) -> windows::core::Result<HWND> {
            Err(E_NOTIMPL.into())
        }

        fn DestroyViewWindow(&self) -> windows::core::Result<()> {
            Ok(())
        }

        fn GetCurrentInfo(&self) -> windows::core::Result<FOLDERSETTINGS> {
            Ok(FOLDERSETTINGS::default())
        }

        fn AddPropertySheetPages(&self, _: u32, _: LPFNSVADDPROPSHEETPAGE, _: LPARAM) -> windows::core::Result<()> {
            Err(E_NOTIMPL.into())
        }

        fn SaveViewState(&self) -> windows::core::Result<()> {
            Ok(())
        }

        /// The item to select, as a child of the folder: said at once when it is one to say ([`said`]), and the
        /// stand-in goes a moment later.
        fn SelectItem(&self, pidlitem: *const ITEMIDLIST, uflags: u32) -> windows::core::Result<()> {
            let kept = self.kept.get()?;
            if pidlitem.is_null() || !said(uflags, kept.told.get()) {
                return Ok(());
            }
            // SAFETY: two valid ID lists (ours, and the child the caller passes for the call); the result is ours.
            let item = Pidl(unsafe { ILCombine(Some(kept.pidl.0), Some(pidlitem)) });
            if item.0.is_null() {
                return Err(E_OUTOFMEMORY.into());
            }
            if let Some(path) = item.path() {
                kept.told.set(true);
                tell(Heard::Selected(in_folder(&self.folder, &path)));
                // SAFETY: a timer on a window of this thread's, set from the thread (the shell's calls come through its
                // messages); one already running starts again.
                unsafe { SetTimer(Some(kept.timers), SETTLE_TIMER, SETTLE_MS, None) };
            }
            Ok(())
        }

        fn GetItemObject(&self, _: &_SVGIO, _: *const GUID, ppv: *mut *mut c_void) -> windows::core::Result<()> {
            if !ppv.is_null() {
                // SAFETY: the caller's out-pointer, checked above.
                unsafe { *ppv = std::ptr::null_mut() };
            }
            Err(E_NOINTERFACE.into())
        }
    }

    impl IOleWindow_Impl for Stand_Impl {
        fn GetWindow(&self) -> windows::core::Result<HWND> {
            Ok(self.kept.get()?.window)
        }

        fn ContextSensitiveHelp(&self, _: BOOL) -> windows::core::Result<()> {
            Err(E_NOTIMPL.into())
        }
    }

    impl IServiceProvider_Impl for Stand_Impl {
        /// Every service is the stand-in itself, as far as it implements the interface asked for (`IShellView`).
        fn QueryService(&self, _: *const GUID, riid: *const GUID, ppv: *mut *mut c_void) -> windows::core::Result<()> {
            if ppv.is_null() || riid.is_null() {
                return Err(E_POINTER.into());
            }
            // SAFETY: the caller's out-pointer, checked above.
            unsafe { *ppv = std::ptr::null_mut() };
            let unknown: IUnknown = self.to_interface();
            // SAFETY: the interface asked for and the caller's out-pointer, as QueryInterface takes them.
            unsafe { unknown.query(riid, ppv) }.ok()
        }
    }

    impl IDispatch_Impl for Stand_Impl {
        fn GetTypeInfoCount(&self) -> windows::core::Result<u32> {
            Ok(0)
        }

        fn GetTypeInfo(&self, _: u32, _: u32) -> windows::core::Result<ITypeInfo> {
            Err(E_NOTIMPL.into())
        }

        fn GetIDsOfNames(
            &self,
            _: *const GUID,
            _: *const PCWSTR,
            _: u32,
            _: u32,
            _: *mut i32,
        ) -> windows::core::Result<()> {
            Err(DISP_E_UNKNOWNNAME.into())
        }

        fn Invoke(
            &self,
            _: i32,
            _: *const GUID,
            _: u32,
            _: DISPATCH_FLAGS,
            _: *const DISPPARAMS,
            _: *mut VARIANT,
            _: *mut EXCEPINFO,
            _: *mut u32,
        ) -> windows::core::Result<()> {
            Err(DISP_E_MEMBERNOTFOUND.into())
        }
    }

    impl IWebBrowser_Impl for Stand_Impl {
        fn GoBack(&self) -> windows::core::Result<()> {
            Err(E_NOTIMPL.into())
        }

        fn GoForward(&self) -> windows::core::Result<()> {
            Err(E_NOTIMPL.into())
        }

        fn GoHome(&self) -> windows::core::Result<()> {
            Err(E_NOTIMPL.into())
        }

        fn GoSearch(&self) -> windows::core::Result<()> {
            Err(E_NOTIMPL.into())
        }

        fn Navigate(
            &self,
            _: &BSTR,
            _: *const VARIANT,
            _: *const VARIANT,
            _: *const VARIANT,
            _: *const VARIANT,
        ) -> windows::core::Result<()> {
            Err(E_NOTIMPL.into())
        }

        fn Refresh(&self) -> windows::core::Result<()> {
            Ok(())
        }

        fn Refresh2(&self, _: *const VARIANT) -> windows::core::Result<()> {
            Ok(())
        }

        fn Stop(&self) -> windows::core::Result<()> {
            Ok(())
        }

        fn Application(&self) -> windows::core::Result<IDispatch> {
            self.dispatch()
        }

        fn Parent(&self) -> windows::core::Result<IDispatch> {
            self.dispatch()
        }

        fn Container(&self) -> windows::core::Result<IDispatch> {
            self.dispatch()
        }

        /// The shell asks the window for its document, then the document for its view.
        fn Document(&self) -> windows::core::Result<IDispatch> {
            self.dispatch()
        }

        fn TopLevelContainer(&self) -> windows::core::Result<VARIANT_BOOL> {
            Ok(VARIANT_TRUE)
        }

        fn Type(&self) -> windows::core::Result<BSTR> {
            Ok(BSTR::from("Glint"))
        }

        fn Left(&self) -> windows::core::Result<i32> {
            Ok(0)
        }

        fn SetLeft(&self, _: i32) -> windows::core::Result<()> {
            Err(E_NOTIMPL.into())
        }

        fn Top(&self) -> windows::core::Result<i32> {
            Ok(0)
        }

        fn SetTop(&self, _: i32) -> windows::core::Result<()> {
            Err(E_NOTIMPL.into())
        }

        fn Width(&self) -> windows::core::Result<i32> {
            Ok(0)
        }

        fn SetWidth(&self, _: i32) -> windows::core::Result<()> {
            Err(E_NOTIMPL.into())
        }

        fn Height(&self) -> windows::core::Result<i32> {
            Ok(0)
        }

        fn SetHeight(&self, _: i32) -> windows::core::Result<()> {
            Err(E_NOTIMPL.into())
        }

        fn LocationName(&self) -> windows::core::Result<BSTR> {
            Ok(BSTR::from(super::base_name(&self.folder)))
        }

        fn LocationURL(&self) -> windows::core::Result<BSTR> {
            Ok(BSTR::new())
        }

        fn Busy(&self) -> windows::core::Result<VARIANT_BOOL> {
            Ok(VARIANT_FALSE)
        }
    }

    impl IWebBrowserApp_Impl for Stand_Impl {
        fn Quit(&self) -> windows::core::Result<()> {
            let window = self.kept.get()?.window;
            // SAFETY: posting to our own window.
            unsafe { PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0)) }
        }

        fn ClientToWindow(&self, pcx: *mut i32, pcy: *mut i32) -> windows::core::Result<()> {
            if pcx.is_null() || pcy.is_null() {
                Err(E_POINTER.into())
            } else {
                Ok(())
            }
        }

        fn PutProperty(&self, _: &BSTR, _: &VARIANT) -> windows::core::Result<()> {
            Err(E_NOTIMPL.into())
        }

        fn GetProperty(&self, _: &BSTR) -> windows::core::Result<VARIANT> {
            Err(E_NOTIMPL.into())
        }

        fn Name(&self) -> windows::core::Result<BSTR> {
            Ok(BSTR::from("Glint"))
        }

        fn HWND(&self) -> windows::core::Result<SHANDLE_PTR> {
            Ok(SHANDLE_PTR(self.kept.get()?.window.0 as isize))
        }

        fn FullName(&self) -> windows::core::Result<BSTR> {
            let exe = std::env::current_exe().map_err(|_| windows::core::Error::from(E_NOTIMPL))?;
            Ok(BSTR::from(exe.to_string_lossy().as_ref()))
        }

        fn Path(&self) -> windows::core::Result<BSTR> {
            self.FullName()
        }

        fn Visible(&self) -> windows::core::Result<VARIANT_BOOL> {
            Ok(VARIANT_FALSE)
        }

        fn SetVisible(&self, _: VARIANT_BOOL) -> windows::core::Result<()> {
            Err(E_NOTIMPL.into())
        }

        fn StatusBar(&self) -> windows::core::Result<VARIANT_BOOL> {
            Ok(VARIANT_FALSE)
        }

        fn SetStatusBar(&self, _: VARIANT_BOOL) -> windows::core::Result<()> {
            Err(E_NOTIMPL.into())
        }

        fn StatusText(&self) -> windows::core::Result<BSTR> {
            Ok(BSTR::new())
        }

        fn SetStatusText(&self, _: &BSTR) -> windows::core::Result<()> {
            Err(E_NOTIMPL.into())
        }

        fn ToolBar(&self) -> windows::core::Result<i32> {
            Ok(0)
        }

        fn SetToolBar(&self, _: i32) -> windows::core::Result<()> {
            Err(E_NOTIMPL.into())
        }

        fn MenuBar(&self) -> windows::core::Result<VARIANT_BOOL> {
            Ok(VARIANT_FALSE)
        }

        fn SetMenuBar(&self, _: VARIANT_BOOL) -> windows::core::Result<()> {
            Err(E_NOTIMPL.into())
        }

        fn FullScreen(&self) -> windows::core::Result<VARIANT_BOOL> {
            Ok(VARIANT_FALSE)
        }

        fn SetFullScreen(&self, _: VARIANT_BOOL) -> windows::core::Result<()> {
            Err(E_NOTIMPL.into())
        }
    }

    #[cfg(test)]
    mod tests {
        use super::{COINIT_APARTMENTTHREADED, CoInitializeEx, HSTRING, Pidl};
        use windows::Win32::UI::Shell::ILCreateFromPathW;

        /// The names a folder is registered under are the folder's own, each once, and every way an app parses the
        /// folder's path gives one of them, which is how the shell's windows are found. Windows' own folder has one;
        /// a folder in the user's profile has two wherever the shell names it under a known folder.
        #[test]
        fn a_folder_is_named_once_by_each_of_its_id_lists() {
            // SAFETY: COM for this test thread, which the shell's parsing needs.
            let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
            let windows = std::env::var("SystemRoot").unwrap();
            assert_eq!(Pidl::names(&windows).unwrap().len(), 1);

            let profile = std::env::var("USERPROFILE").unwrap();
            for folder in [windows, profile] {
                let names = Pidl::names(&folder).unwrap();
                assert!((1..=2).contains(&names.len()), "{folder}");
                let paths: Vec<_> = names.iter().map(|name| name.path().unwrap()).collect();
                assert!(
                    paths.iter().all(|path| path.eq_ignore_ascii_case(&folder)),
                    "{folder}: {paths:?}"
                );
                if let [known, plain] = names.as_slice() {
                    assert!(!known.same(plain), "{folder}");
                }
                // As apps come by the ID list they ask with: `SHParseDisplayName`, the desktop folder's
                // `ParseDisplayName` (Chromium, Electron), `ILCreateFromPath` (most others).
                // SAFETY: a NUL-terminated path; the ID list it returns is freed by `Pidl`.
                let created = Pidl(unsafe { ILCreateFromPathW(&HSTRING::from(folder.as_str())) });
                assert!(!created.0.is_null(), "{folder}");
                let asked = [
                    ("SHParseDisplayName", Pidl::parse(&folder).unwrap()),
                    ("ParseDisplayName", Pidl::parse_plain(&folder).unwrap()),
                    ("ILCreateFromPath", created),
                ];
                for (how, with) in &asked {
                    assert!(names.iter().any(|name| name.same(with)), "{folder} by {how}");
                }
            }

            assert!(Pidl::names(r"C:\no-such-folder-here\at-all").is_err());
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::Heard;
    use std::rc::Rc;
    use std::time::Duration;

    pub(super) fn serve(_: &str, _: Duration, _: &Rc<dyn Fn(Heard)>) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_item_is_spelled_from_the_folder_as_glint_has_it() {
        assert_eq!(
            in_folder(r"C:\work\Docs", r"C:\Work\docs\Report.md"),
            r"C:\work\Docs\Report.md"
        );
        assert_eq!(
            in_folder(r"\\nas\share\公司相关", r"\\NAS\share\公司相关\文档.txt"),
            r"\\nas\share\公司相关\文档.txt"
        );
        // Not in the folder: as the shell said.
        assert_eq!(in_folder(r"C:\work", r"D:\elsewhere\a.txt"), r"D:\elsewhere\a.txt");
    }

    #[cfg(windows)]
    #[test]
    fn the_first_item_of_each_call_is_said() {
        use windows::Win32::UI::Shell::{SVSI_DESELECTOTHERS, SVSI_ENSUREVISIBLE, SVSI_FOCUSED, SVSI_SELECT};
        // As `SHOpenFolderAndSelectItems` names a call's first item, and the ones after it.
        let first = (SVSI_SELECT.0 | SVSI_DESELECTOTHERS.0 | SVSI_ENSUREVISIBLE.0 | SVSI_FOCUSED.0) as u32;
        let joins = SVSI_SELECT.0 as u32;
        assert!(imp::said(first, false));
        assert!(!imp::said(joins, true), "a call's other items join the first");
        assert!(imp::said(first, true), "an app's next call");
        assert!(imp::said(joins, false), "a caller that only selects");
        assert!(!imp::said(SVSI_DESELECTOTHERS.0 as u32, false), "nothing to select");
    }

    /// The real thing, against File Explorer's own list of windows: a stand-in for a folder, then
    /// `SHOpenFolderAndSelectItems` for a file in it, once for each way apps come by the ID lists they pass, one call
    /// after the other as an app's next call comes. Chromium and Electron ("Show in folder", Obsidian, VS Code) have
    /// the desktop folder parse the paths, the folder with a closing separator; most other apps call
    /// `ILCreateFromPath`; some call `SHParseDisplayName`. The scratch folder is in the user's profile wherever the
    /// temporary folder is: there the first two name it down from its drive and the last under its known folder,
    /// which the shell's window list holds for different folders ([#13]). Each call finds the stand-in and tells it
    /// its file, said before the call returns. Ignored by default: it needs File Explorer running as the shell, and
    /// should the stand-in not be found, a File Explorer window opens on the scratch folder.
    /// `cargo test -p glint-ui shell_window -- --ignored`.
    ///
    /// [#13]: https://github.com/shadijhade/glint/issues/13
    #[cfg(windows)]
    #[test]
    #[ignore = "needs File Explorer as the shell; opens a window there if the stand-in isn't found"]
    fn show_in_folder_tells_the_stand_in_which_item() {
        use std::path::Path;
        use std::sync::mpsc;
        use windows::Win32::Foundation::HWND;
        use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree, IBindCtx};
        use windows::Win32::UI::Shell::Common::ITEMIDLIST;
        use windows::Win32::UI::Shell::{
            ILCreateFromPathW, SHGetDesktopFolder, SHOpenFolderAndSelectItems, SHParseDisplayName,
        };
        use windows::core::HSTRING;

        /// How an app comes by the ID list of a path.
        type Parse = fn(&HSTRING) -> *mut ITEMIDLIST;
        let desktop_folder: Parse = |text| {
            let mut pidl = std::ptr::null_mut();
            // SAFETY: a NUL-terminated name and a local the call fills with an ID list, freed by the caller.
            unsafe {
                SHGetDesktopFolder()
                    .unwrap()
                    .ParseDisplayName(
                        HWND::default(),
                        None::<&IBindCtx>,
                        text,
                        None,
                        &raw mut pidl,
                        std::ptr::null_mut(),
                    )
                    .unwrap();
            }
            pidl
        };
        // SAFETY: a NUL-terminated path; the ID list is freed by the caller.
        let il_create: Parse = |text| unsafe { ILCreateFromPathW(text) };
        let sh_parse: Parse = |text| {
            let mut pidl = std::ptr::null_mut();
            // SAFETY: a NUL-terminated name and a local the call fills with an ID list, freed by the caller.
            unsafe { SHParseDisplayName(text, None::<&IBindCtx>, &raw mut pidl, 0, None) }.unwrap();
            pidl
        };

        let dir = std::env::temp_dir().join(format!("glint-shell-window-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let folder = dir.join("公司相关");
        std::fs::create_dir_all(&folder).unwrap();
        let files = ["文档.txt", "next.txt", "last.txt"].map(|name| folder.join(name));
        for file in &files {
            std::fs::write(file, "hi").unwrap();
        }
        let folder_text = folder.to_string_lossy().into_owned();
        let closed = format!("{folder_text}{}", std::path::MAIN_SEPARATOR);

        let (heard_in, heard) = mpsc::channel();
        let standing = stand_in(folder_text.clone(), Duration::from_secs(10), move |h| {
            let _ = heard_in.send(h);
        })
        .unwrap();
        // Long enough for the stand-in to be registered.
        std::thread::sleep(Duration::from_millis(500));

        // How long the call for `file` took, its ID lists parsed by `parse`.
        let show = |parse: Parse, folder: &str, file: &Path| {
            let started = std::time::Instant::now();
            let dir_pidl = parse(&HSTRING::from(folder));
            let file_pidl = parse(&HSTRING::from(file.to_string_lossy().as_ref()));
            assert!(!dir_pidl.is_null() && !file_pidl.is_null());
            // SAFETY: two valid ID lists, the shell's, freed here.
            unsafe {
                SHOpenFolderAndSelectItems(dir_pidl, Some(&[file_pidl.cast_const()]), 0).unwrap();
                CoTaskMemFree(Some(dir_pidl as *const _));
                CoTaskMemFree(Some(file_pidl as *const _));
            }
            started.elapsed()
        };
        // SAFETY: COM for this test thread.
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let answered = [
            show(desktop_folder, &closed, &files[0]),
            show(il_create, &folder_text, &files[1]),
            show(sh_parse, &closed, &files[2]),
        ];
        // What the stand-in heard while the shell asked, before it left.
        let said_at_once: Vec<Heard> = heard.try_iter().filter(|h| *h != Heard::Activated).collect();

        standing.join().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(
            said_at_once,
            files.map(|f| Heard::Selected(f.to_string_lossy().into_owned())),
        );
        // Found at once, not after the shell's wait for a window.
        for took in answered {
            assert!(
                took < Duration::from_secs(2),
                "SHOpenFolderAndSelectItems took {took:?}"
            );
        }
    }
}
