//! The stand-in: a folder's window as far as `SHOpenFolderAndSelectItems` asks of one. Its `Document` and services are
//! itself; `SelectItem` is the only call that does anything.

#![expect(
    clippy::inline_always,
    reason = "windows-rs' #[implement] adds #[inline(always)] helpers, spanned to the interfaces named here"
)]

use super::{Heard, IdList, SETTLE, SETTLE_TIMER, said, set_timer, tell};
use crate::com::OnThread;
use crate::window::Hwnd;
use std::cell::Cell;
use std::ffi::c_void;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::{
    DISP_E_MEMBERNOTFOUND, DISP_E_UNKNOWNNAME, E_NOINTERFACE, E_NOTIMPL, E_OUTOFMEMORY, E_POINTER, HWND, LPARAM, RECT,
    SHANDLE_PTR, VARIANT_BOOL, VARIANT_FALSE, VARIANT_TRUE, WPARAM,
};
use windows::Win32::System::Com::{
    DISPATCH_FLAGS, DISPPARAMS, EXCEPINFO, IDispatch, IDispatch_Impl, IServiceProvider, IServiceProvider_Impl,
    ITypeInfo,
};
use windows::Win32::System::Ole::IOleWindow_Impl;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Controls::LPFNSVADDPROPSHEETPAGE;
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    _SVGIO, FOLDERSETTINGS, ILCombine, IShellBrowser, IShellView, IShellView_Impl, IWebBrowser_Impl, IWebBrowserApp,
    IWebBrowserApp_Impl,
};
use windows::Win32::UI::WindowsAndMessaging::{MSG, PostMessageW, WM_CLOSE};
use windows::core::{BOOL, BSTR, GUID, HRESULT, IUnknown, IUnknownImpl, Interface, PCWSTR, Ref, implement};

#[implement(IWebBrowserApp, IServiceProvider, IShellView, Agile = false)]
pub(super) struct Stand {
    /// What the folder's window is called (`LocationName`).
    pub(super) name: String,
    /// What only this thread uses: the stand-in isn't agile, so the shell's calls come through its window's
    /// messages, here.
    pub(super) kept: OnThread<Kept>,
}

/// What the stand-in keeps on its thread.
pub(super) struct Kept {
    pub(super) window: Hwnd,
    /// The window that keeps the thread's timers: one moment after an item for all of a folder's stand-ins, so
    /// an item told to any of them starts it again.
    pub(super) timers: Hwnd,
    pub(super) id_list: IdList,
    /// Whether the shell told an item yet (`said`).
    pub(super) told: Cell<bool>,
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
    fn TranslateAccelerator(&self, _: *const MSG) -> HRESULT {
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

    /// The item to select, as a child of the folder: said at once when it is one to say (`said`), and the stand-in
    /// goes a moment later.
    fn SelectItem(&self, pidlitem: *const ITEMIDLIST, uflags: u32) -> windows::core::Result<()> {
        let kept = self.kept.get()?;
        if pidlitem.is_null() || !said(uflags, kept.told.get()) {
            return Ok(());
        }
        // SAFETY: two valid ID lists (ours, and the child the caller passes for the call); the result is null or ours.
        let Some(item) = (unsafe { IdList::from_raw(ILCombine(Some(kept.id_list.as_ptr()), Some(pidlitem))) }) else {
            return Err(E_OUTOFMEMORY.into());
        };
        if let Some(path) = item.path() {
            kept.told.set(true);
            tell(Heard::Selected(path));
            // One already running starts again. Without the timer the stand-in still goes when its hold ends.
            let _ = set_timer(kept.timers, SETTLE_TIMER, SETTLE);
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
        Ok(self.kept.get()?.window.get())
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
        Ok(BSTR::from(self.name.as_str()))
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
        unsafe { PostMessageW(Some(window.get()), WM_CLOSE, WPARAM(0), LPARAM(0)) }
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
        Ok(SHANDLE_PTR(self.kept.get()?.window.raw()))
    }

    fn FullName(&self) -> windows::core::Result<BSTR> {
        Ok(named(&exe()?).1)
    }

    fn Path(&self) -> windows::core::Result<BSTR> {
        Ok(named(&exe()?).0)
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

/// `path` as a `BSTR`, with every unit of its names.
fn whole(path: &Path) -> BSTR {
    BSTR::from_wide(&path.as_os_str().encode_wide().collect::<Vec<_>>())
}

/// A program's folder, as `IWebBrowserApp::Path` gives it, and the program itself, as `FullName` does.
fn named(exe: &Path) -> (BSTR, BSTR) {
    (whole(exe.parent().unwrap_or(exe)), whole(exe))
}

/// The running program's path.
///
/// # Errors
///
/// When Windows can't give it, with Windows' own code.
fn exe() -> windows::core::Result<PathBuf> {
    exe_of(std::env::current_exe())
}

/// `found` as a COM result.
///
/// # Errors
///
/// When `found` is an error, as a COM error with the I/O error's Windows code.
fn exe_of(found: std::io::Result<PathBuf>) -> windows::core::Result<PathBuf> {
    found.map_err(windows::core::Error::from)
}

#[cfg(test)]
mod tests {
    use super::{exe_of, whole};
    use std::ffi::OsString;
    use std::fs;
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use std::path::Path;

    #[test]
    fn a_program_in_a_folder_named_with_an_unpaired_surrogate_is_named_whole() {
        let top = std::env::temp_dir().join(format!("glint-stand-{}", std::process::id()));
        let folder = top.join(OsString::from_wide(&[0x0061, 0xD800, 0x0062]));
        fs::create_dir_all(&folder).unwrap();
        let exe = folder.join("Glint.exe");
        fs::write(&exe, b"").unwrap();
        let units: Vec<u16> = exe.as_os_str().encode_wide().collect();
        assert_eq!(*whole(&exe), *units);
        let _ = fs::remove_dir_all(&top);
    }

    #[test]
    fn a_stand_ins_path_is_its_folder_and_its_full_name_is_its_program() {
        use super::{Kept, Stand};
        use crate::com::OnThread;
        use crate::window::Hwnd;
        use std::cell::Cell;
        use windows::Win32::UI::Shell::IWebBrowserApp;
        use windows::core::ComObject;

        crate::com::mta();
        let stand = ComObject::new(Stand {
            name: "Glint".into(),
            kept: OnThread::new(Kept {
                window: Hwnd::from_raw(0),
                timers: Hwnd::from_raw(0),
                id_list: crate::shell::IdList::from_path(Path::new(r"C:\")).expect("C: is there"),
                told: Cell::new(false),
            }),
        });
        let app: IWebBrowserApp = stand.cast().expect("the stand-in is a browser app");
        let exe = std::env::current_exe().expect("the test has a path");
        let folder = exe.parent().expect("a test program is in a folder");
        // SAFETY: the stand-in is alive, and both calls read only its own state.
        let (path, full) = unsafe { (app.Path().unwrap(), app.FullName().unwrap()) };
        assert_eq!(*path, *whole(folder));
        assert_eq!(*full, *whole(&exe));
    }

    #[test]
    fn a_program_path_error_keeps_windows_code() {
        let error = exe_of(Err(std::io::Error::from_raw_os_error(5))).unwrap_err();
        assert_eq!(error.code(), windows::Win32::Foundation::E_ACCESSDENIED);
    }
}
