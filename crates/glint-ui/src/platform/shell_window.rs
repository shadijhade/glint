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
//! folder ([`Heard`]). The Files app does the same (files-community/Files#18784).
//!
//! [#13]: https://github.com/shadijhade/glint/issues/13

use glint_model::paths::{base_name, join_path, parent_path, same_path};
use std::thread::JoinHandle;
use std::time::Duration;

/// How long a folder handed to Glint can be found among the shell's windows. An app that asked for an item in it
/// finds the stand-in within a moment of its starting; the rest is room for a slow start.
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
/// to `heard` there (so `heard` mustn't block). It goes early once it was told an item. None when the thread
/// couldn't start.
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
    use std::cell::RefCell;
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
        _SVGIO, FOLDERSETTINGS, ILCombine, ILGetSize, IShellBrowser, IShellView, IShellView_Impl, IShellWindows,
        IWebBrowser_Impl, IWebBrowserApp, IWebBrowserApp_Impl, SHGetNameFromIDList, SHParseDisplayName,
        SIGDN_FILESYSPATH, SVSI_EDIT, SVSI_ENSUREVISIBLE, SVSI_FOCUSED, SVSI_SELECT, SWC_BROWSER, ShellWindows,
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
    /// forward) still find it, and this process may still pass the foreground on.
    const SETTLE_MS: u32 = 200;

    /// Where a stand-in says what it heard.
    type Tell = Rc<dyn Fn(Heard)>;

    thread_local! {
        /// Where the stand-in on this thread says it was brought forward, for its window procedure.
        static ACTIVATED: RefCell<Option<Tell>> = const { RefCell::new(None) };
    }

    /// The stand-in's thread: COM as a single-threaded apartment (the shell's calls come through its messages), the
    /// stand-in until its hold ends, then the item it was told.
    pub(super) fn serve(folder: &str, hold: Duration, heard: &Tell) {
        if hold.is_zero() {
            return;
        }
        // SAFETY: COM for this thread, once; balanced below when it succeeded.
        let com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
        if com.is_err() {
            return;
        }
        ACTIVATED.with(|slot| *slot.borrow_mut() = Some(heard.clone()));
        let told = stand(folder, hold);
        ACTIVATED.with(|slot| slot.borrow_mut().take());
        if let Ok(Some(item)) = told {
            heard(Heard::Selected(item));
        }
        // SAFETY: balances the CoInitializeEx above; everything COM made on this thread was let go in `stand`.
        unsafe { CoUninitialize() };
    }

    /// Registers the stand-in for `folder` among the shell's windows, answers until `hold` ends or an item was told,
    /// and takes it out again. The item it was told, if any.
    ///
    /// # Errors
    ///
    /// Any error from parsing `folder`, making the window, or registering the stand-in with the shell.
    fn stand(folder: &str, hold: Duration) -> windows::core::Result<Option<String>> {
        let pidl = Pidl::parse(folder)?;
        let location = Location::of(&pidl)?;
        let window = Window::new()?;
        let stand = ComObject::new(Stand {
            folder: folder.to_string(),
            kept: OnThread::new(Kept {
                window: window.0,
                pidl,
                told: RefCell::new(None),
            }),
        });
        // SAFETY: plain COM creation on this initialised thread; ShellWindows is File Explorer's (out of process).
        let windows: IShellWindows = unsafe { CoCreateInstance(&ShellWindows, None, CLSCTX_ALL) }?;
        // Handles fit in 32 bits (HandleToLong), as Register takes them.
        let handle = i32::try_from(window.0.0 as isize)
            .map_err(|_| windows::core::Error::from(windows::Win32::Foundation::E_INVALIDARG))?;
        // SAFETY: plain call.
        let thread = unsafe { GetCurrentThreadId() }.cast_signed();
        let empty = VARIANT::default();
        // SAFETY: both locations are valid VARIANTs that outlive the call.
        let pending = unsafe { windows.RegisterPending(thread, &raw const location.0, &raw const empty, SWC_BROWSER) }?;
        let dispatch: IDispatch = stand.cast()?;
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
        let hold_ms = u32::try_from(hold.as_millis()).unwrap_or(u32::MAX).max(1);
        // SAFETY: a timer on our own window, set from its thread.
        unsafe { SetTimer(Some(window.0), HOLD_TIMER, hold_ms, None) };
        pump();
        // SAFETY: the cookies the calls above gave; Register may complete the pending one under the same cookie.
        unsafe {
            let _ = windows.Revoke(cookie);
            if pending != cookie {
                let _ = windows.Revoke(pending);
            }
        }
        Ok(stand.kept.get()?.told.borrow_mut().take())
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
                ACTIVATED.with(|slot| {
                    if let Some(heard) = slot.borrow().as_ref() {
                        heard(Heard::Activated);
                    }
                });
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
        /// The item ID list of `path`.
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
        pidl: Pidl,
        /// The item the shell told, the first one.
        told: RefCell<Option<String>>,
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

        /// The item to select, as a child of the folder: kept (the first one told), and the stand-in goes a moment
        /// later.
        fn SelectItem(&self, pidlitem: *const ITEMIDLIST, uflags: u32) -> windows::core::Result<()> {
            let kept = self.kept.get()?;
            let selects = (SVSI_SELECT.0 | SVSI_FOCUSED.0 | SVSI_ENSUREVISIBLE.0 | SVSI_EDIT.0) as u32;
            if pidlitem.is_null() || uflags & selects == 0 || kept.told.borrow().is_some() {
                return Ok(());
            }
            // SAFETY: two valid ID lists (ours, and the child the caller passes for the call); the result is ours.
            let item = Pidl(unsafe { ILCombine(Some(kept.pidl.0), Some(pidlitem)) });
            if item.0.is_null() {
                return Err(E_OUTOFMEMORY.into());
            }
            if let Some(path) = item.path() {
                *kept.told.borrow_mut() = Some(in_folder(&self.folder, &path));
                // SAFETY: a timer on our own window, set from its thread (the shell's calls come through its messages).
                unsafe { SetTimer(Some(kept.window), SETTLE_TIMER, SETTLE_MS, None) };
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

    /// The real thing, against File Explorer's own list of windows: a stand-in for a folder, then
    /// `SHOpenFolderAndSelectItems` as an app calls it, which finds the stand-in and tells it the file. Ignored by
    /// default: it needs File Explorer running as the shell, and should the stand-in not be found, a File Explorer
    /// window opens on the scratch folder. `cargo test -p glint-ui shell_window -- --ignored`.
    #[cfg(windows)]
    #[test]
    #[ignore = "needs File Explorer as the shell; opens a window there if the stand-in isn't found"]
    fn show_in_folder_tells_the_stand_in_which_item() {
        use std::sync::mpsc;
        use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree, IBindCtx};
        use windows::Win32::UI::Shell::{ILFindLastID, SHOpenFolderAndSelectItems, SHParseDisplayName};
        use windows::core::HSTRING;

        let dir = std::env::temp_dir().join(format!("glint-shell-window-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let folder = dir.join("公司相关");
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("文档.txt");
        std::fs::write(&file, "hi").unwrap();
        let folder_text = folder.to_string_lossy().into_owned();

        let (heard_in, heard) = mpsc::channel();
        let standing = stand_in(folder_text.clone(), Duration::from_secs(10), move |h| {
            let _ = heard_in.send(h);
        })
        .unwrap();
        // Long enough for the stand-in to be registered.
        std::thread::sleep(Duration::from_millis(500));

        let started = std::time::Instant::now();
        // As Chromium's ShowItemInFolder calls it.
        // SAFETY: COM for this test thread; the ID lists are the shell's, freed below.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let mut dir_pidl = std::ptr::null_mut();
            SHParseDisplayName(
                &HSTRING::from(folder_text.as_str()),
                None::<&IBindCtx>,
                &raw mut dir_pidl,
                0,
                None,
            )
            .unwrap();
            let mut file_pidl = std::ptr::null_mut();
            let file_text = HSTRING::from(file.to_string_lossy().as_ref());
            SHParseDisplayName(&file_text, None::<&IBindCtx>, &raw mut file_pidl, 0, None).unwrap();
            let child = ILFindLastID(file_pidl);
            SHOpenFolderAndSelectItems(dir_pidl, Some(&[child.cast_const()]), 0).unwrap();
            CoTaskMemFree(Some(dir_pidl as *const _));
            CoTaskMemFree(Some(file_pidl as *const _));
        }
        let answered = started.elapsed();

        let told: Vec<Heard> = heard.iter().collect();
        standing.join().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(
            told.contains(&Heard::Selected(file.to_string_lossy().into_owned())),
            "told {told:?}"
        );
        // Found at once, not after the shell's wait for a window.
        assert!(
            answered < Duration::from_secs(2),
            "SHOpenFolderAndSelectItems took {answered:?}"
        );
    }
}
