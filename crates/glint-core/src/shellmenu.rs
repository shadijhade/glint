//! Windows' own context menu, File Explorer's "Show more options": the shell's verbs and every app's (7-Zip,
//! Git, an editor, an antivirus…) for what's chosen, drawn by Windows and run by the shell, as there.

use crate::host::Window;
use crate::shell::{self, Error};
use glint_model::num::saturating_i32;
use std::path::PathBuf;

/// Windows' context menu for `paths` (in one folder) at a point in the window, in CSS pixels. The shell runs
/// what's chosen, except Rename and Delete, which come back ("rename", "delete") for Glint's own, with
/// Undo; "none" when nothing was chosen, otherwise the item's verb ("open", "7-zip.extract"…) or "other".
///
/// # Errors
///
/// When the shell can't make the menu or run what was chosen, or the window's thread fails.
pub async fn shell_menu(window: Window, paths: Vec<PathBuf>, x: f64, y: f64) -> Result<String, Error> {
    let owner = shell::owner(&window);
    let scale = window.scale_factor().unwrap_or(1.0);
    let (x, y) = (saturating_i32((x * scale).round()), saturating_i32((y * scale).round()));
    shell::on_main(&window, move || imp::show(owner, &paths, x, y)).await?
}

mod imp {
    use super::Error;
    use glint_model::num::size_u32;
    use std::cell::RefCell;
    use std::path::PathBuf;
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
    use windows::Win32::Graphics::Gdi::ClientToScreen;
    use windows::Win32::System::Com::IBindCtx;
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL, VK_SHIFT};
    use windows::Win32::UI::Shell::Common::ITEMIDLIST;
    use windows::Win32::UI::Shell::{
        BHID_SFUIObject, CMF_CANRENAME, CMF_EXTENDEDVERBS, CMF_NORMAL, CMIC_MASK_CONTROL_DOWN, CMIC_MASK_PTINVOKE,
        CMIC_MASK_SHIFT_DOWN, CMINVOKECOMMANDINFO, CMINVOKECOMMANDINFOEX, DefSubclassProc, GCS_VERBW, IContextMenu,
        IContextMenu2, IContextMenu3, ILCreateFromPathW, ILFree, RemoveWindowSubclass,
        SHCreateShellItemArrayFromIDLists, SetWindowSubclass,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CreatePopupMenu, DestroyMenu, SW_SHOWNORMAL, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenuEx, WM_DRAWITEM,
        WM_INITMENUPOPUP, WM_MEASUREITEM, WM_MENUCHAR,
    };
    use windows::core::{HSTRING, Interface, PCSTR, PCWSTR, PSTR};

    /// The command ids the shell may give its items.
    const FIRST: u32 = 1;
    const LAST: u32 = 0x7FFF;
    /// Strings in the command info are UTF-16 too (`SEE_MASK_UNICODE`; the crate doesn't name it for menus).
    const CMIC_MASK_UNICODE: u32 = 0x0000_4000;
    /// This module's subclass of the window, while a menu is open.
    const SUBCLASS: usize = 0x676C_6E74;

    thread_local! {
        /// The menu open on this (the UI) thread, for its submenus that fill themselves in as they open.
        static OPEN: RefCell<Option<(Option<IContextMenu3>, Option<IContextMenu2>)>> = const { RefCell::new(None) };
    }

    /// The window's messages while the menu is open: a submenu that fills itself in (Send to, Open with, an
    /// app's own, with icons) does so from these.
    ///
    /// # Safety
    /// For Windows to call, as the subclass procedure `show` puts on its window, on the UI thread.
    unsafe extern "system" fn forward(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        _: usize,
        _: usize,
    ) -> LRESULT {
        if matches!(msg, WM_INITMENUPOPUP | WM_DRAWITEM | WM_MEASUREITEM | WM_MENUCHAR) {
            let handled = OPEN.with_borrow(|open| {
                let (third, second) = open.as_ref()?;
                if let Some(menu) = third {
                    let mut result = LRESULT(0);
                    // SAFETY: the menu is the live one `show` keeps in `OPEN`, on this thread, while its popup is up;
                    // `result` is a local the call writes.
                    return unsafe { menu.HandleMenuMsg2(msg, wparam, lparam, Some(&raw mut result)) }
                        .ok()
                        .map(|()| result);
                }
                second.as_ref().and_then(|menu| {
                    // SAFETY: the menu is the live one `show` keeps in `OPEN`, on this thread, while its popup is up.
                    unsafe { menu.HandleMenuMsg(msg, wparam, lparam) }
                        .ok()
                        .map(|()| LRESULT(0))
                })
            });
            if let Some(result) = handled {
                return result;
            }
        }
        // SAFETY: the message goes on as it came, to the window it came for.
        unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
    }

    /// Runs on the UI thread: the window that owns the menu gets its messages there, and COM is set up.
    ///
    /// # Errors
    ///
    /// When the items can't be found, or Windows can't make or show the menu or run its command.
    pub fn show(owner: isize, paths: &[PathBuf], x: i32, y: i32) -> Result<String, Error> {
        let hwnd = HWND(owner as *mut _);
        // SAFETY: this is the UI thread, where COM is initialized and `hwnd`'s messages are handled. Each ID list comes
        // from `ILCreateFromPathW` and is freed once at the end; none that is null is used. The popup is destroyed
        // after its use, and `forward` is taken off the window, and `OPEN` emptied, as soon as the menu closes. `info`
        // is a local whose two verb fields hold the item's offset, as `InvokeCommand` reads a small number there; it is
        // the `EX` form of the structure the call is declared with, which its size and mask say.
        unsafe {
            let pidls: Vec<*mut ITEMIDLIST> = paths
                .iter()
                .map(|p| ILCreateFromPathW(&HSTRING::from(p.as_os_str())))
                .collect();
            let shown = (|| -> Result<String, Error> {
                if pidls.is_empty() || pidls.iter().any(|p| p.is_null()) {
                    return Err(Error::ItemsNotFound);
                }
                let list: Vec<*const ITEMIDLIST> = pidls.iter().map(|&p| p.cast_const()).collect();
                let menu: IContextMenu = SHCreateShellItemArrayFromIDLists(&list)
                    .and_then(|items| items.BindToHandler(None::<&IBindCtx>, &BHID_SFUIObject))?;
                let popup = CreatePopupMenu()?;
                let (shift, ctrl) = (
                    GetKeyState(i32::from(VK_SHIFT.0)) < 0,
                    GetKeyState(i32::from(VK_CONTROL.0)) < 0,
                );
                // Rename as File Explorer has it (it comes back for Glint's own), and with Shift held, Windows'
                // extended verbs too (Copy as path, Open in Terminal…).
                let flags = CMF_NORMAL | CMF_CANRENAME | if shift { CMF_EXTENDEDVERBS } else { 0 };
                let chosen = menu
                    .QueryContextMenu(popup, 0, FIRST, LAST, flags)
                    .ok()
                    .map_err(Error::from)
                    .map(|()| {
                        let mut at = POINT { x, y };
                        let _ = ClientToScreen(hwnd, &raw mut at);
                        OPEN.set(Some((menu.cast().ok(), menu.cast().ok())));
                        let _ = SetWindowSubclass(hwnd, Some(forward), SUBCLASS, 0);
                        let chosen =
                            TrackPopupMenuEx(popup, (TPM_RETURNCMD | TPM_RIGHTBUTTON).0, at.x, at.y, hwnd, None)
                                .0
                                .cast_unsigned();
                        let _ = RemoveWindowSubclass(hwnd, Some(forward), SUBCLASS);
                        OPEN.set(None);
                        (chosen, at)
                    });
                let ran = chosen.and_then(|(chosen, at)| {
                    if chosen < FIRST {
                        return Ok("none".to_string());
                    }
                    let offset = (chosen - FIRST) as usize;
                    let verb = verb_of(&menu, offset);
                    if let Some(own @ ("rename" | "delete")) = verb.as_deref() {
                        return Ok(own.to_string());
                    }
                    let mut mask = CMIC_MASK_UNICODE | CMIC_MASK_PTINVOKE;
                    if shift {
                        mask |= CMIC_MASK_SHIFT_DOWN;
                    }
                    if ctrl {
                        mask |= CMIC_MASK_CONTROL_DOWN;
                    }
                    // The item by its offset, which the shell reads from the verb's place.
                    let info = CMINVOKECOMMANDINFOEX {
                        cbSize: size_u32::<CMINVOKECOMMANDINFOEX>(),
                        fMask: mask,
                        hwnd,
                        lpVerb: PCSTR(offset as *const u8),
                        lpVerbW: PCWSTR(offset as *const u16),
                        nShow: SW_SHOWNORMAL.0,
                        ptInvoke: at,
                        ..Default::default()
                    };
                    menu.InvokeCommand((&raw const info).cast::<CMINVOKECOMMANDINFO>())?;
                    Ok(verb.unwrap_or_else(|| "other".into()))
                });
                let _ = DestroyMenu(popup);
                ran
            })();
            for pidl in pidls.into_iter().filter(|p| !p.is_null()) {
                ILFree(Some(pidl.cast_const()));
            }
            shown
        }
    }

    /// An item's verb, the same in every language ("rename", "delete", "properties"…), when it has one.
    ///
    /// # Safety
    /// Must be called on the thread `menu` was made on.
    unsafe fn verb_of(menu: &IContextMenu, offset: usize) -> Option<String> {
        let mut name = [0u16; 128];
        // SAFETY: `name` is 128 UTF-16 units long and the call is told so (`GCS_VERBW` counts in those); the `PSTR`
        // cast is the parameter's type.
        unsafe {
            menu.GetCommandString(
                offset,
                GCS_VERBW,
                None,
                PSTR(name.as_mut_ptr().cast::<u8>()),
                u32::try_from(name.len()).unwrap_or(u32::MAX),
            )
        }
        .ok()?;
        let len = name.iter().position(|&c| c == 0)?;
        (len > 0).then(|| String::from_utf16_lossy(&name[..len]).to_ascii_lowercase())
    }
}
