//! Media Foundation, started and stopped, and the objects that reading or playing a file starts from. Its functions
//! are looked up when first needed instead of linked. Windows' N editions have no Media Foundation until the Media
//! Feature Pack is added, and Windows refuses to start a program that links a DLL it can't find, before any of the
//! program's code runs (as Windows 10 did with the I/O ring's DLL, issue #6). Looked up, each function fails like any
//! other Media Foundation error, so only what reads or plays media says Windows can't.
//!
//! Any other function of these DLLs that gets used has to be looked up here too. The installer and MSIX scripts refuse
//! to pack a Glint.exe that imports them (scripts/lib/windows-imports.mjs).

use crate::error::{CallError, Named};
use crate::text::wide;
use std::ffi::c_void;
use std::path::Path;
use std::sync::{LazyLock, Once};
use windows::Win32::Foundation::{E_POINTER, ERROR_MOD_NOT_FOUND};
use windows::Win32::Media::MediaFoundation::{
    IMFAttributes, IMFByteStream, IMFDXGIDeviceManager, IMFMediaType, IMFSourceReader, MF_FILE_ACCESSMODE,
    MF_FILE_FLAGS, MF_FILE_OPENMODE, MF_VERSION, MFSTARTUP_FULL, MFSTARTUP_LITE,
};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
use windows::core::{Error, HRESULT, Interface, PCWSTR, s, w};

type Raw = *mut c_void;

// The functions, as mfapi.h and mfreadwrite.h declare them.
type MfStartup = unsafe extern "system" fn(u32, u32) -> HRESULT;
type MfShutdown = unsafe extern "system" fn() -> HRESULT;
type MfCreateAttributes = unsafe extern "system" fn(*mut Raw, u32) -> HRESULT;
type MfCreateMediaType = unsafe extern "system" fn(*mut Raw) -> HRESULT;
type MfCreateFile =
    unsafe extern "system" fn(MF_FILE_ACCESSMODE, MF_FILE_OPENMODE, MF_FILE_FLAGS, PCWSTR, *mut Raw) -> HRESULT;
type MfCreateDxgiDeviceManager = unsafe extern "system" fn(*mut u32, *mut Raw) -> HRESULT;
type MfCreateSourceReaderFromUrl = unsafe extern "system" fn(PCWSTR, Raw, *mut Raw) -> HRESULT;
type Found = unsafe extern "system" fn() -> isize;

struct Api {
    startup: MfStartup,
    shutdown: MfShutdown,
    create_attributes: MfCreateAttributes,
    create_media_type: MfCreateMediaType,
    create_file: MfCreateFile,
    create_dxgi_device_manager: MfCreateDxgiDeviceManager,
    create_source_reader_from_url: MfCreateSourceReaderFromUrl,
}

/// The functions, found the first time one is needed. Process-wide, as the DLLs they are in stay loaded.
static API: LazyLock<Option<Api>> = LazyLock::new(|| {
    // SAFETY: each function is looked up by its documented name in mfplat.dll or mfreadwrite.dll (loaded from System32,
    // never unloaded) and cast to the type above, its declaration in mfapi.h or mfreadwrite.h.
    unsafe {
        use std::mem::transmute;
        let plat = LoadLibraryExW(w!("mfplat.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
        let readwrite = LoadLibraryExW(w!("mfreadwrite.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
        Some(Api {
            startup: transmute::<Found, MfStartup>(GetProcAddress(plat, s!("MFStartup"))?),
            shutdown: transmute::<Found, MfShutdown>(GetProcAddress(plat, s!("MFShutdown"))?),
            create_attributes: transmute::<Found, MfCreateAttributes>(GetProcAddress(plat, s!("MFCreateAttributes"))?),
            create_media_type: transmute::<Found, MfCreateMediaType>(GetProcAddress(plat, s!("MFCreateMediaType"))?),
            create_file: transmute::<Found, MfCreateFile>(GetProcAddress(plat, s!("MFCreateFile"))?),
            create_dxgi_device_manager: transmute::<Found, MfCreateDxgiDeviceManager>(GetProcAddress(
                plat,
                s!("MFCreateDXGIDeviceManager"),
            )?),
            create_source_reader_from_url: transmute::<Found, MfCreateSourceReaderFromUrl>(GetProcAddress(
                readwrite,
                s!("MFCreateSourceReaderFromURL"),
            )?),
        })
    }
});

/// Media Foundation's functions, for a call of `call`.
///
/// # Errors
///
/// When Media Foundation can't be loaded. Windows' N editions don't have it.
fn api(call: &'static str) -> Result<&'static Api, CallError> {
    API.as_ref()
        .ok_or_else(|| {
            // What Windows itself says when a DLL isn't there.
            Error::new(
                ERROR_MOD_NOT_FOUND.to_hresult(),
                "Windows has no Media Foundation here (on an N edition of Windows, the Media Feature Pack adds it)",
            )
        })
        .named(call)
}

/// The interface a call's out parameter was given, as the windows crate's own wrappers take it.
///
/// # Errors
///
/// `E_POINTER` when `raw` is null.
///
/// # Safety
///
/// `raw` is null or holds one reference to a `T`, which the result takes over.
unsafe fn take<T: Interface>(raw: Raw) -> windows::core::Result<T> {
    if raw.is_null() {
        return Err(E_POINTER.into());
    }
    // SAFETY: `raw` is not null, and holds one reference to a `T` by this function's contract.
    Ok(unsafe { T::from_raw(raw) })
}

/// How much of Media Foundation [`start`] starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Startup {
    /// All of it, as playing needs (`MFSTARTUP_FULL`).
    Full,
    /// All but its sockets, which reading a local file doesn't need (`MFSTARTUP_LITE`).
    Lite,
}

/// One start of Media Foundation, which `MFShutdown` ends when this is dropped. Once the last start has ended, what
/// Media Foundation made can't be used, so whatever was made under this start is dropped before it.
#[derive(Debug)]
#[must_use = "Media Foundation stops again when this is dropped"]
pub struct Running(());

/// Starts Media Foundation, as `MFStartup` does with `MF_VERSION`.
///
/// # Errors
///
/// When Media Foundation can't be loaded, or it fails to start.
pub fn start(how: Startup) -> Result<Running, CallError> {
    let flags = match how {
        Startup::Full => MFSTARTUP_FULL,
        Startup::Lite => MFSTARTUP_LITE,
    };
    let api = api("MFStartup")?;
    // SAFETY: `MFStartup`, typed as mfapi.h declares it, takes both arguments by value. The `Running` returned ends
    // this start once.
    unsafe { (api.startup)(MF_VERSION, flags) }.ok().named("MFStartup")?;
    Ok(Running(()))
}

impl Drop for Running {
    fn drop(&mut self) {
        // A start succeeded, so the functions were found.
        if let Some(api) = API.as_ref() {
            // SAFETY: `MFShutdown`, typed as mfapi.h declares it, takes nothing. It ends the start this value stands for.
            let _ = unsafe { (api.shutdown)() };
        }
    }
}

/// Starts Media Foundation once for the rest of the run, the first time something needs it. Every user still pairs
/// its own start with a stop. With this start held those are counts, not a start and a stop of the platform's work
/// queues each time (a scrubbed video tile, a video's frame, one after another).
pub fn keep_started() {
    // Process-wide, as Media Foundation's starts are.
    static KEPT: Once = Once::new();
    KEPT.call_once(|| {
        if let Ok(running) = start(Startup::Full) {
            // Never ended. The process's end tears the platform down.
            std::mem::forget(running);
        }
    });
}

/// A new attribute store, with room for `initial_size` attributes to begin with.
///
/// # Errors
///
/// When Media Foundation can't be loaded, or it can't make the store.
pub fn create_attributes(initial_size: u32) -> Result<IMFAttributes, CallError> {
    let api = api("MFCreateAttributes")?;
    let mut raw: Raw = std::ptr::null_mut();
    // SAFETY: `MFCreateAttributes`, typed as mfapi.h declares it, writes `raw`, a local. On success `raw` holds one
    // reference to an `IMFAttributes`, which `take` takes over.
    unsafe { (api.create_attributes)(&raw mut raw, initial_size).and_then(|| take(raw)) }.named("MFCreateAttributes")
}

/// A new, empty media type.
///
/// # Errors
///
/// When Media Foundation can't be loaded, or it can't make the type.
pub fn create_media_type() -> Result<IMFMediaType, CallError> {
    let api = api("MFCreateMediaType")?;
    let mut raw: Raw = std::ptr::null_mut();
    // SAFETY: `MFCreateMediaType`, typed as mfapi.h declares it, writes `raw`, a local. On success `raw` holds one
    // reference to an `IMFMediaType`, which `take` takes over.
    unsafe { (api.create_media_type)(&raw mut raw).and_then(|| take(raw)) }.named("MFCreateMediaType")
}

/// A byte stream on the file at `path`, opened as `access`, `open` and `flags` say. The path is passed as it is.
///
/// # Errors
///
/// When Media Foundation can't be loaded, or it can't open the file.
pub fn create_file(
    access: MF_FILE_ACCESSMODE,
    open: MF_FILE_OPENMODE,
    flags: MF_FILE_FLAGS,
    path: &Path,
) -> Result<IMFByteStream, CallError> {
    let api = api("MFCreateFile")?;
    let url = wide(path);
    let mut raw: Raw = std::ptr::null_mut();
    // SAFETY: `MFCreateFile`, typed as mfapi.h declares it, reads `url`, which ends in a NUL and outlives the call, and
    // writes `raw`, a local. On success `raw` holds one reference to an `IMFByteStream`, which `take` takes over.
    unsafe { (api.create_file)(access, open, flags, PCWSTR(url.as_ptr()), &raw mut raw).and_then(|| take(raw)) }
        .named("MFCreateFile")
}

/// A new DXGI device manager, and the token that hands it a device.
///
/// # Errors
///
/// When Media Foundation can't be loaded, or it can't make the manager.
pub fn create_dxgi_device_manager() -> Result<(u32, IMFDXGIDeviceManager), CallError> {
    let api = api("MFCreateDXGIDeviceManager")?;
    let (mut token, mut raw): (u32, Raw) = (0, std::ptr::null_mut());
    // SAFETY: `MFCreateDXGIDeviceManager`, typed as mfapi.h declares it, writes `token` and `raw`, both locals. On
    // success `raw` holds one reference to an `IMFDXGIDeviceManager`, which `take` takes over.
    let manager = unsafe { (api.create_dxgi_device_manager)(&raw mut token, &raw mut raw).and_then(|| take(raw)) }
        .named("MFCreateDXGIDeviceManager")?;
    Ok((token, manager))
}

/// A source reader for the file at `path`, set up by `attributes` when given. The path is passed as it is.
///
/// # Errors
///
/// When Media Foundation can't be loaded, or it can't open the source.
pub fn create_source_reader_from_url(
    path: &Path,
    attributes: Option<&IMFAttributes>,
) -> Result<IMFSourceReader, CallError> {
    let api = api("MFCreateSourceReaderFromURL")?;
    let url = wide(path);
    let attributes = attributes.map_or(std::ptr::null_mut(), Interface::as_raw);
    let mut raw: Raw = std::ptr::null_mut();
    // SAFETY: `MFCreateSourceReaderFromURL`, typed as mfreadwrite.h declares it, reads `url`, which ends in a NUL and
    // outlives the call, and `attributes`, null or an interface the caller holds through the call. It writes `raw`, a
    // local. On success `raw` holds one reference to an `IMFSourceReader`, which `take` takes over.
    unsafe {
        (api.create_source_reader_from_url)(PCWSTR(url.as_ptr()), attributes, &raw mut raw).and_then(|| take(raw))
    }
    .named("MFCreateSourceReaderFromURL")
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Media::MediaFoundation::{MF_MT_MAJOR_TYPE, MFMediaType_Video};

    #[test]
    fn finds_media_foundation_and_makes_its_objects() {
        // Every Windows this is built and tested on has Media Foundation (it isn't an N edition).
        assert!(
            API.is_some(),
            "mfplat.dll or mfreadwrite.dll, or one of their functions, wasn't found"
        );
        let running = start(Startup::Lite).unwrap();
        let attributes = create_attributes(1).unwrap();
        let kind = create_media_type().unwrap();
        // SAFETY: the type is live, and the GUIDs passed are constants.
        unsafe {
            kind.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).unwrap();
            assert_eq!(kind.GetGUID(&MF_MT_MAJOR_TYPE).unwrap(), MFMediaType_Video);
        }
        let missing = Path::new(r"C:\nowhere\at\all.mp4");
        assert!(create_source_reader_from_url(missing, None).is_err());
        assert!(create_source_reader_from_url(missing, Some(&attributes)).is_err());
        drop((kind, attributes));
        drop(running);
    }
}
