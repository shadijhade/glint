//! Preview handlers: the programs that draw a file of their type for File Explorer's preview pane, each in a process
//! of its own.

use crate::error::{CallError, Named};
use crate::window::{Hwnd, Rect};
use std::path::Path;
use windows::Win32::Foundation::{COLORREF, RECT};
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
use windows::core::{GUID, HSTRING, Interface, PWSTR};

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

/// A previewer running in a process of its own, which draws one file in a window of ours.
///
/// Each call waits for the previewer's process and runs this thread's messages meanwhile, so it can come back into
/// the caller's window procedures.
#[derive(Clone, Debug)]
pub struct PreviewHandler(IPreviewHandler);

impl PreviewHandler {
    /// Starts `previewer` and has it draw the file at `path` in `area` of `host`'s client area.
    ///
    /// The previewer reads the file through a stream that leaves it free to be renamed, deleted or written, or by its
    /// path or as a shell item when it takes no stream. Its site is `frame`, and it draws with `colors` when given
    /// them and able to.
    ///
    /// # Errors
    ///
    /// When the previewer can't be started, given the file, or shown in `host`.
    pub fn open(
        previewer: Previewer,
        path: &Path,
        host: Hwnd,
        area: Rect,
        frame: &IPreviewHandlerFrame,
        colors: Option<Colors>,
    ) -> Result<Self, CallError> {
        // SAFETY: the class id lives until the call returns. CLSCTX_LOCAL_SERVER keeps the previewer out of this
        // process.
        let handler: IPreviewHandler =
            unsafe { CoCreateInstance(&raw const previewer.0, None, CLSCTX_LOCAL_SERVER) }.named("CoCreateInstance")?;
        load(&handler, &HSTRING::from(path))?;
        if let Ok(site) = handler.cast::<IObjectWithSite>() {
            // SAFETY: a live interface.
            unsafe { site.SetSite(frame) }.named("IObjectWithSite::SetSite")?;
        }
        if let (Some(colors), Ok(visuals)) = (colors, handler.cast::<IPreviewHandlerVisuals>()) {
            // A previewer that refuses the colors still draws the file, in its own.
            // SAFETY: numbers only.
            let _ = unsafe { visuals.SetBackgroundColor(COLORREF(colors.background)) };
            // SAFETY: numbers only.
            let _ = unsafe { visuals.SetTextColor(COLORREF(colors.text)) };
        }
        let area = RECT::from(area);
        // SAFETY: `area` is a local that lives until the calls return. The previewer's process checks the window
        // handle.
        unsafe {
            handler
                .SetWindow(host.get(), &raw const area)
                .named("IPreviewHandler::SetWindow")?;
            handler.DoPreview().named("IPreviewHandler::DoPreview")?;
            handler.SetRect(&raw const area).named("IPreviewHandler::SetRect")?;
        }
        Ok(Self(handler))
    }

    /// Moves the drawing to `area` of the host window's client area.
    ///
    /// # Errors
    ///
    /// When the previewer fails, or its process has ended.
    pub fn set_rect(&self, area: Rect) -> Result<(), CallError> {
        let area = RECT::from(area);
        // SAFETY: `area` is a local that lives until the call returns.
        unsafe { self.0.SetRect(&raw const area) }.named("IPreviewHandler::SetRect")
    }

    /// Has the previewer let go of the file and of its site, and then drops this reference to it.
    ///
    /// # Errors
    ///
    /// When the previewer fails to let go of the file, or its process has ended.
    pub fn unload(self) -> Result<(), CallError> {
        // SAFETY: no arguments.
        let unloaded = unsafe { self.0.Unload() }.named("IPreviewHandler::Unload");
        if let Ok(site) = self.0.cast::<IObjectWithSite>() {
            // Even a previewer that failed to unload can release the frame.
            // SAFETY: a live interface, and no new site.
            let _ = unsafe { site.SetSite(None) };
        }
        unloaded
    }
}

/// Gives `handler` the file at `path`, as a stream when it takes one, or else by its path, or else as a shell item.
///
/// # Errors
///
/// When the file can't be opened, or the previewer refuses it.
fn load(handler: &IPreviewHandler, path: &HSTRING) -> Result<(), CallError> {
    if let Ok(init) = handler.cast::<IInitializeWithStream>() {
        // SAFETY: the path lives until the call returns, and there is no template stream.
        let stream: IStream = unsafe {
            SHCreateStreamOnFileEx(
                path,
                (STGM_READ | STGM_SHARE_DENY_NONE).0,
                FILE_ATTRIBUTE_NORMAL.0,
                false,
                None::<&IStream>,
            )
        }
        .named("SHCreateStreamOnFileEx")?;
        // SAFETY: a live stream.
        unsafe { init.Initialize(&stream, STGM_READ.0) }.named("IInitializeWithStream::Initialize")
    } else if let Ok(init) = handler.cast::<IInitializeWithFile>() {
        // SAFETY: the path lives until the call returns.
        unsafe { init.Initialize(path, STGM_READ.0) }.named("IInitializeWithFile::Initialize")
    } else {
        // SAFETY: the path lives until the call returns, and there is no bind context.
        let item: IShellItem =
            unsafe { SHCreateItemFromParsingName(path, None::<&IBindCtx>) }.named("SHCreateItemFromParsingName")?;
        let init = handler
            .cast::<IInitializeWithItem>()
            .named("IPreviewHandler::QueryInterface")?;
        // SAFETY: a live shell item.
        unsafe { init.Initialize(&item, STGM_READ.0) }.named("IInitializeWithItem::Initialize")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_files_have_a_previewer_and_made_up_types_have_none() {
        assert!(Previewer::for_extension("txt").is_some());
        assert_eq!(Previewer::for_extension("glint-no-such-type"), None);
    }
}
