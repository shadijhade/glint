//! Preview handlers: the programs that draw a file of their type for File Explorer's preview pane, each in a process
//! of its own.

use crate::error::{CallError, Named};
use crate::window::{Hwnd, Rect};
use std::cell::Cell;
use std::mem::ManuallyDrop;
use std::path::Path;
use std::rc::Rc;
use windows::Win32::Foundation::{
    CO_E_OBJNOTCONNECTED, COLORREF, RECT, RPC_E_CALL_CANCELED, RPC_E_CALL_REJECTED, RPC_E_DISCONNECTED,
    RPC_E_SERVER_DIED, RPC_E_SERVER_DIED_DNE, RPC_E_SERVERCALL_REJECTED, RPC_E_SERVERCALL_RETRYLATER,
    RPC_E_SERVERFAULT, WIN32_ERROR,
};
use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_NORMAL;
use windows::Win32::System::Com::{
    CLSCTX_LOCAL_SERVER, CoCreateInstance, IBindCtx, IStream, STGM_READ, STGM_SHARE_DENY_NONE,
};
use windows::Win32::System::Ole::IObjectWithSite;
use windows::Win32::UI::Shell::PropertiesSystem::{IInitializeWithFile, IInitializeWithStream};
use windows::Win32::UI::Shell::{
    ASSOCF_NONE, ASSOCSTR_SHELLEXTENSION, AssocQueryStringW, IInitializeWithItem, IPreviewHandler,
    IPreviewHandlerFrame, IPreviewHandlerVisuals, IShellItem, SHCreateItemFromParsingName, SHCreateStreamOnFileEx,
};
use windows::core::{GUID, HRESULT, HSTRING, Interface, PWSTR};

#[cfg(any(test, feature = "test-support"))]
pub mod stage;

/// The `shellex` key that a file type registers its previewer under, which is `IPreviewHandler`'s IID.
const PREVIEW_HANDLER: &str = "{8895b1c6-b41f-4c1c-a562-0d564250836f}";

/// A previewer's class, as a file type registers it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Previewer(GUID);

impl Previewer {
    /// The previewer for files ending in `.extension`, looked up by extension, `ProgID`, `SystemFileAssociations` and
    /// perceived type, as File Explorer looks it up.
    #[must_use]
    pub fn for_extension(extension: &str) -> Option<Self> {
        let mut text = [0u16; 64];
        let mut len = u32::try_from(text.len()).unwrap_or(u32::MAX);
        // SAFETY: the strings live until the call returns, and `len` is the length of `text` in characters.
        unsafe {
            AssocQueryStringW(
                ASSOCF_NONE,
                ASSOCSTR_SHELLEXTENSION,
                &HSTRING::from(format!(".{extension}")),
                &HSTRING::from(PREVIEW_HANDLER),
                Some(PWSTR(text.as_mut_ptr())),
                &raw mut len,
            )
        }
        .ok()
        .ok()?;
        // `len` counts the closing zero, and is never trusted past the buffer.
        let used = (len as usize).saturating_sub(1).min(text.len());
        #[expect(clippy::disallowed_methods, reason = "a CLSID in braces is ASCII")]
        let class = String::from_utf16_lossy(text.get(..used)?);
        GUID::try_from(class.trim_matches(['{', '}'])).ok().map(Self)
    }
}

/// The colors a previewer that takes them draws with, as `0x00BBGGRR`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Colors {
    /// What it fills its area with.
    pub background: u32,
    /// What it writes text in.
    pub text: u32,
}

/// Why a previewer answers no more.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lost {
    /// It hangs, and the call that waited for it was cancelled ([`CallCanceller`](crate::com::CallCanceller)).
    Hung,
    /// Its process ended, or it failed inside the call.
    Ended,
}

impl Lost {
    /// Why the previewer answers no more, from the `error` of a call to it. `None` when it only refused, as it does a
    /// file it can't read.
    #[must_use]
    pub fn from_error(error: &CallError) -> Option<Self> {
        match error.code() {
            RPC_E_CALL_CANCELED => Some(Lost::Hung),
            CO_E_OBJNOTCONNECTED
            | RPC_E_DISCONNECTED
            | RPC_E_SERVER_DIED
            | RPC_E_SERVER_DIED_DNE
            | RPC_E_SERVERFAULT => Some(Lost::Ended),
            code if SERVER_GONE.iter().any(|gone| gone.to_hresult() == code) => Some(Lost::Ended),
            _ => None,
        }
    }
}

/// The errors COM passes on from the remote call itself when the other process is gone: `RPC_S_SERVER_UNAVAILABLE`,
/// `RPC_S_CALL_FAILED` and `RPC_S_CALL_FAILED_DNE`.
const SERVER_GONE: [WIN32_ERROR; 3] = [WIN32_ERROR(1722), WIN32_ERROR(1726), WIN32_ERROR(1727)];

/// Whether a call to a previewer failed with `error` only because its program was busy, as Word is for as long as it asks
/// the user something. The same call may do later on.
#[must_use]
pub fn is_busy(error: &CallError) -> bool {
    matches!(
        error.code(),
        RPC_E_SERVERCALL_RETRYLATER | RPC_E_SERVERCALL_REJECTED | RPC_E_CALL_REJECTED
    )
}

/// A previewer running in a process of its own, which draws one file in a window of ours: [`start`](Self::start) it,
/// [`load`](Self::load) the file and [`show`](Self::show) it, and [`unload`](Self::unload) it at the end.
///
/// Each call waits for the previewer's process and runs this thread's messages meanwhile, so it can come back into
/// the caller's window procedures. Dropping the last reference waits too.
///
/// A previewer that hung or ended once ([`Lost`]) isn't asked again: every later call fails at once, and so a caller
/// waits for one that hangs only once.
#[derive(Clone, Debug)]
pub struct PreviewHandler(Rc<Proxy>);

impl PreviewHandler {
    /// Starts `previewer`, with no file yet.
    ///
    /// # Errors
    ///
    /// When the previewer can't be started.
    pub fn start(previewer: Previewer) -> Result<Self, CallError> {
        // SAFETY: the class id lives until the call returns. CLSCTX_LOCAL_SERVER keeps the previewer out of this
        // process.
        let handler =
            unsafe { CoCreateInstance(&raw const previewer.0, None, CLSCTX_LOCAL_SERVER) }.named("CoCreateInstance")?;
        Ok(Self(Rc::new(Proxy {
            handler: ManuallyDrop::new(handler),
            lost: Cell::new(None),
        })))
    }

    /// Gives the previewer the file at `path`: as a stream when it takes one, which leaves the file free to be renamed,
    /// deleted or written, or else by its path, or else as a shell item.
    ///
    /// # Errors
    ///
    /// When the file can't be opened, or the previewer refuses it.
    pub fn load(&self, path: &Path) -> Result<(), CallError> {
        let path = HSTRING::from(path);
        if let Ok(init) = self.0.interface::<IInitializeWithStream>() {
            // SAFETY: the path lives until the call returns, and there is no template stream.
            let stream: IStream = unsafe {
                SHCreateStreamOnFileEx(
                    &path,
                    (STGM_READ | STGM_SHARE_DENY_NONE).0,
                    FILE_ATTRIBUTE_NORMAL.0,
                    false,
                    None::<&IStream>,
                )
            }
            .named("SHCreateStreamOnFileEx")?;
            self.0.call("IInitializeWithStream::Initialize", |_| {
                // SAFETY: a live stream.
                unsafe { init.Initialize(&stream, STGM_READ.0) }
            })
        } else if let Ok(init) = self.0.interface::<IInitializeWithFile>() {
            self.0.call("IInitializeWithFile::Initialize", |_| {
                // SAFETY: the path lives until the call returns.
                unsafe { init.Initialize(&path, STGM_READ.0) }
            })
        } else {
            let init = self.0.interface::<IInitializeWithItem>()?;
            // SAFETY: the path lives until the call returns, and there is no bind context.
            let item: IShellItem = unsafe { SHCreateItemFromParsingName(&path, None::<&IBindCtx>) }
                .named("SHCreateItemFromParsingName")?;
            self.0.call("IInitializeWithItem::Initialize", |_| {
                // SAFETY: a live shell item.
                unsafe { init.Initialize(&item, STGM_READ.0) }
            })
        }
    }

    /// Has the previewer draw the file it was given in `area` of `host`'s client area. Its site is `frame`, and it
    /// draws with `colors` when given them and able to.
    ///
    /// # Errors
    ///
    /// When the previewer can't show the file in `host`.
    pub fn show(
        &self,
        host: Hwnd,
        area: Rect,
        frame: &IPreviewHandlerFrame,
        colors: Option<Colors>,
    ) -> Result<(), CallError> {
        if let Ok(site) = self.0.interface::<IObjectWithSite>() {
            self.0.call("IObjectWithSite::SetSite", |_| {
                // SAFETY: a live interface.
                unsafe { site.SetSite(frame) }
            })?;
        }
        if let Some(colors) = colors
            && let Ok(visuals) = self.0.interface::<IPreviewHandlerVisuals>()
        {
            // A previewer that refuses the colors still draws the file, in its own.
            let _ = self.0.call("IPreviewHandlerVisuals::SetBackgroundColor", |_| {
                // SAFETY: numbers only.
                unsafe { visuals.SetBackgroundColor(COLORREF(colors.background)) }
            });
            let _ = self.0.call("IPreviewHandlerVisuals::SetTextColor", |_| {
                // SAFETY: numbers only.
                unsafe { visuals.SetTextColor(COLORREF(colors.text)) }
            });
        }
        let place = RECT::from(area);
        self.0.call("IPreviewHandler::SetWindow", |handler| {
            // SAFETY: `place` is a local that lives until the call returns. The previewer's process checks the window
            // handle.
            unsafe { handler.SetWindow(host.get(), &raw const place) }
        })?;
        // Some previewers take the area only from here. Told before they draw, they lay the file out once, not twice.
        self.set_rect(area)?;
        self.0.call("IPreviewHandler::DoPreview", |handler| {
            // SAFETY: no arguments.
            unsafe { handler.DoPreview() }
        })
    }

    /// Moves the drawing to `area` of the host window's client area.
    ///
    /// # Errors
    ///
    /// When the previewer fails.
    pub fn set_rect(&self, area: Rect) -> Result<(), CallError> {
        let area = RECT::from(area);
        self.0.call("IPreviewHandler::SetRect", |handler| {
            // SAFETY: `area` is a local that lives until the call returns.
            unsafe { handler.SetRect(&raw const area) }
        })
    }

    /// Has the previewer let go of the file it was given and of its site, and drops this reference to it.
    ///
    /// # Errors
    ///
    /// When the previewer fails to let go of the file.
    pub fn unload(self) -> Result<(), CallError> {
        let unloaded = self.0.call("IPreviewHandler::Unload", |handler| {
            // SAFETY: no arguments.
            unsafe { handler.Unload() }
        });
        if let Ok(site) = self.0.interface::<IObjectWithSite>() {
            // Even a previewer that failed to unload can release the frame.
            let _ = self.0.call("IObjectWithSite::SetSite", |_| {
                // SAFETY: a live interface, and no new site.
                unsafe { site.SetSite(None) }
            });
        }
        unloaded
    }
}

/// The reference to a previewer in its own process, and whether it still answers.
#[derive(Debug)]
struct Proxy {
    /// Released when this is dropped, unless the previewer hangs.
    handler: ManuallyDrop<IPreviewHandler>,
    /// The error that said the previewer answers no more.
    lost: Cell<Option<HRESULT>>,
}

impl Proxy {
    /// Makes the call named `name` to the previewer, or gives the error that lost it.
    ///
    /// # Errors
    ///
    /// When the call fails, or the previewer was lost before.
    fn call<T>(
        &self,
        name: &'static str,
        call: impl FnOnce(&IPreviewHandler) -> windows::core::Result<T>,
    ) -> Result<T, CallError> {
        if let Some(lost) = self.lost.get() {
            return Err(lost.into()).named(name);
        }
        let result = call(&self.handler).named(name);
        if let Err(error) = &result
            && Lost::from_error(error).is_some()
        {
            self.lost.set(Some(error.code()));
        }
        result
    }

    /// Asks the previewer for its interface `I`.
    ///
    /// # Errors
    ///
    /// When it has none, or the previewer is lost.
    fn interface<I: Interface>(&self) -> Result<I, CallError> {
        self.call("IPreviewHandler::QueryInterface", Interface::cast)
    }
}

impl Drop for Proxy {
    fn drop(&mut self) {
        // Releasing the last reference to a previewer that hangs would wait for it, with no limit. Windows clears it
        // away when this program ends.
        if self.lost.get() != Some(RPC_E_CALL_CANCELED) {
            // SAFETY: the only place that drops it, and nothing uses it after.
            unsafe { ManuallyDrop::drop(&mut self.handler) };
        }
    }
}

#[cfg(test)]
mod tests;
