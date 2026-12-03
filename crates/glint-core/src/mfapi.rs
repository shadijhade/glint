//! Media Foundation's functions, looked up when first needed instead of linked. Windows' N editions have no
//! Media Foundation until the Media Feature Pack is added, and a Glint.exe that linked mfplat.dll or
//! mfreadwrite.dll would not start there at all: Windows refuses a program whose DLLs it can't find, before
//! any of its code runs (as Windows 10 did with the I/O ring's DLL, issue #6). Looked up, each function
//! fails like any other Media Foundation error, so a video's frames, the player and a recording's waveform
//! say Windows can't play it, and everything else works.
//!
//! Same signatures as the windows crate's own, under Rust-style names: a file that called
//! `MFStartup` calls `mf_startup` from `use glint_core::mfapi::{mf_startup, ...};`. Any other function of these
//! DLLs that gets used has to come here too: the installer and MSIX scripts refuse to pack a Glint.exe that
//! imports them (scripts/lib/windows-imports.mjs).

use std::ffi::c_void;
use std::sync::LazyLock;
use windows::Win32::Foundation::{E_POINTER, ERROR_MOD_NOT_FOUND};
use windows::Win32::Media::MediaFoundation::{
    IMFAttributes, IMFByteStream, IMFDXGIDeviceManager, IMFMediaType, IMFSourceReader, MF_FILE_ACCESSMODE,
    MF_FILE_FLAGS, MF_FILE_OPENMODE,
};
use windows::core::{Error, HRESULT, Interface, PCWSTR, Param, Result};

type Raw = *mut c_void;

// The functions, as mfapi.h and mfreadwrite.h declare them.
type Startup = unsafe extern "system" fn(u32, u32) -> HRESULT;
type Shutdown = unsafe extern "system" fn() -> HRESULT;
type CreateAttributes = unsafe extern "system" fn(*mut Raw, u32) -> HRESULT;
type CreateMediaType = unsafe extern "system" fn(*mut Raw) -> HRESULT;
type CreateFile =
    unsafe extern "system" fn(MF_FILE_ACCESSMODE, MF_FILE_OPENMODE, MF_FILE_FLAGS, PCWSTR, *mut Raw) -> HRESULT;
type CreateDxgiDeviceManager = unsafe extern "system" fn(*mut u32, *mut Raw) -> HRESULT;
type CreateSourceReaderFromUrl = unsafe extern "system" fn(PCWSTR, Raw, *mut Raw) -> HRESULT;
type Found = unsafe extern "system" fn() -> isize;

struct Api {
    startup: Startup,
    shutdown: Shutdown,
    create_attributes: CreateAttributes,
    create_media_type: CreateMediaType,
    create_file: CreateFile,
    create_dxgi_device_manager: CreateDxgiDeviceManager,
    create_source_reader_from_url: CreateSourceReaderFromUrl,
}

// SAFETY: each function is looked up by its documented name in mfplat.dll or mfreadwrite.dll (loaded from System32,
// never unloaded) and cast to the type above, its declaration in mfapi.h or mfreadwrite.h.
static API: LazyLock<Option<Api>> = LazyLock::new(|| unsafe {
    use std::mem::transmute;
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
    use windows::core::{s, w};
    let plat = LoadLibraryExW(w!("mfplat.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
    let readwrite = LoadLibraryExW(w!("mfreadwrite.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
    Some(Api {
        startup: transmute::<Found, Startup>(GetProcAddress(plat, s!("MFStartup"))?),
        shutdown: transmute::<Found, Shutdown>(GetProcAddress(plat, s!("MFShutdown"))?),
        create_attributes: transmute::<Found, CreateAttributes>(GetProcAddress(plat, s!("MFCreateAttributes"))?),
        create_media_type: transmute::<Found, CreateMediaType>(GetProcAddress(plat, s!("MFCreateMediaType"))?),
        create_file: transmute::<Found, CreateFile>(GetProcAddress(plat, s!("MFCreateFile"))?),
        create_dxgi_device_manager: transmute::<Found, CreateDxgiDeviceManager>(GetProcAddress(
            plat,
            s!("MFCreateDXGIDeviceManager"),
        )?),
        create_source_reader_from_url: transmute::<Found, CreateSourceReaderFromUrl>(GetProcAddress(
            readwrite,
            s!("MFCreateSourceReaderFromURL"),
        )?),
    })
});

/// Whether this Windows has Media Foundation (an N edition without the Media Feature Pack hasn't).
pub fn available() -> bool {
    API.is_some()
}

/// Media Foundation's functions, loaded on first use.
///
/// # Errors
///
/// When Media Foundation can't be loaded: Windows' N editions don't have it.
fn api() -> Result<&'static Api> {
    API.as_ref().ok_or_else(|| {
        // What Windows itself says when a DLL isn't there.
        Error::new(
            ERROR_MOD_NOT_FOUND.to_hresult(),
            "Windows has no Media Foundation here (on an N edition of Windows, the Media Feature Pack adds it)",
        )
    })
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
unsafe fn take<T: Interface>(raw: Raw) -> Result<T> {
    if raw.is_null() {
        return Err(E_POINTER.into());
    }
    // SAFETY: `raw` is not null, and holds one reference to a `T` by this function's contract.
    Ok(unsafe { T::from_raw(raw) })
}

/// Starts Media Foundation once for the rest of the run, the first time something needs it. Every user still
/// pairs its own `MFStartup` with `MFShutdown`; with this reference held those are counts, not a start and a
/// stop of the platform's work queues each time (a scrubbed video tile, a video's frame, one after another).
pub fn keep_started() {
    use windows::Win32::Media::MediaFoundation::{MF_VERSION, MFSTARTUP_FULL};
    static KEPT: std::sync::Once = std::sync::Once::new();
    // SAFETY: a plain start of the platform, never shut down: the process's end tears it down.
    KEPT.call_once(|| unsafe {
        let _ = mf_startup(MF_VERSION, MFSTARTUP_FULL);
    });
}

/// `MFStartup`, looked up.
///
/// # Errors
///
/// When Media Foundation can't be loaded, or it fails to start.
///
/// # Safety
/// No more than `MFStartup` itself asks (it is `unsafe` to stand in for the windows crate's): each success is to
/// be paired with an [`mf_shutdown`].
pub unsafe fn mf_startup(version: u32, flags: u32) -> Result<()> {
    // SAFETY: the pointer is `MFStartup`, typed as mfapi.h declares it; both arguments go by value.
    unsafe { (api()?.startup)(version, flags).ok() }
}

/// `MFShutdown`, looked up.
///
/// # Errors
///
/// When Media Foundation can't be loaded, or it fails to shut down.
///
/// # Safety
/// It ends one [`mf_startup`]: once the last one is ended, nothing Media Foundation made may be used.
pub unsafe fn mf_shutdown() -> Result<()> {
    // SAFETY: the pointer is `MFShutdown`, typed as mfapi.h declares it; it takes nothing.
    unsafe { (api()?.shutdown)().ok() }
}

/// `MFCreateAttributes`, looked up.
///
/// # Errors
///
/// When Media Foundation can't be loaded, or it can't make the attributes.
///
/// # Safety
/// `attributes` must be valid for writing an `Option<IMFAttributes>`.
pub unsafe fn mf_create_attributes(attributes: *mut Option<IMFAttributes>, initial_size: u32) -> Result<()> {
    // SAFETY: `attributes` is valid for a write by this function's contract, and an `Option<IMFAttributes>` is one
    // nullable interface pointer, which is what the function writes (the windows crate's own version relies on it).
    unsafe { (api()?.create_attributes)(attributes.cast(), initial_size).ok() }
}

/// `MFCreateMediaType`, looked up.
///
/// # Errors
///
/// When Media Foundation can't be loaded, or it can't make the type.
///
/// # Safety
/// No more than `MFCreateMediaType` itself asks: it is `unsafe` to stand in for the windows crate's.
pub unsafe fn mf_create_media_type() -> Result<IMFMediaType> {
    let api = api()?;
    // SAFETY: `raw` is a local the call writes; on success it holds one reference to an `IMFMediaType`, which
    // `take` takes over.
    unsafe {
        let mut raw: Raw = std::ptr::null_mut();
        (api.create_media_type)(&raw mut raw).and_then(|| take(raw))
    }
}

/// `MFCreateFile`, looked up.
///
/// # Errors
///
/// When Media Foundation can't be loaded, or it can't open the file.
///
/// # Safety
/// `url` must be a NUL-terminated string.
pub unsafe fn mf_create_file<P3>(
    access: MF_FILE_ACCESSMODE,
    open: MF_FILE_OPENMODE,
    flags: MF_FILE_FLAGS,
    url: P3,
) -> Result<IMFByteStream>
where
    P3: Param<PCWSTR>,
{
    let api = api()?;
    // SAFETY: `url` is a NUL-terminated string by this function's contract, kept alive for the call by `param()`; `raw`
    // is a local the call writes, and on success holds one reference to an `IMFByteStream`, which `take` takes
    // over.
    unsafe {
        let mut raw: Raw = std::ptr::null_mut();
        (api.create_file)(access, open, flags, url.param().abi(), &raw mut raw).and_then(|| take(raw))
    }
}

/// `MFCreateDXGIDeviceManager`, looked up.
///
/// # Errors
///
/// When Media Foundation can't be loaded, or it can't make the manager.
///
/// # Safety
/// `reset_token` must be valid for writing a `u32`, and `manager` for writing an `Option<IMFDXGIDeviceManager>`.
pub unsafe fn mf_create_dxgi_device_manager(
    reset_token: *mut u32,
    manager: *mut Option<IMFDXGIDeviceManager>,
) -> Result<()> {
    // SAFETY: both pointers are valid for writing by this function's contract, and an `Option<IMFDXGIDeviceManager>` is
    // one nullable interface pointer, which is what the function writes.
    unsafe { (api()?.create_dxgi_device_manager)(reset_token, manager.cast()).ok() }
}

/// `MFCreateSourceReaderFromURL`, looked up.
///
/// # Errors
///
/// When Media Foundation can't be loaded, or it can't open the source.
///
/// # Safety
/// `url` must be a NUL-terminated string.
pub unsafe fn mf_create_source_reader_from_url<P0, P1>(url: P0, attributes: P1) -> Result<IMFSourceReader>
where
    P0: Param<PCWSTR>,
    P1: Param<IMFAttributes>,
{
    let api = api()?;
    // SAFETY: `url` is a NUL-terminated string by this function's contract and `attributes` a live interface or null,
    // both kept alive for the call by `param()`; `raw` is a local the call writes, and on success holds one reference
    // to an `IMFSourceReader`, which `take` takes over.
    unsafe {
        let mut raw: Raw = std::ptr::null_mut();
        (api.create_source_reader_from_url)(url.param().abi(), attributes.param().abi(), &raw mut raw)
            .and_then(|| take(raw))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Media::MediaFoundation::{
        IMFAttributes, MF_MT_MAJOR_TYPE, MF_VERSION, MFMediaType_Video, MFSTARTUP_LITE,
    };

    #[test]
    fn finds_media_foundation_and_makes_its_objects() {
        // Every Windows this is built and tested on has Media Foundation (it isn't an N edition).
        assert!(
            available(),
            "mfplat.dll or mfreadwrite.dll, or one of their functions, wasn't found"
        );
        // SAFETY: Media Foundation is there (asserted above); every pointer passed is to a local or to a NUL-terminated
        // string that outlives its call, and the start is paired with the shutdown.
        unsafe {
            mf_startup(MF_VERSION, MFSTARTUP_LITE).unwrap();
            let mut attributes: Option<IMFAttributes> = None;
            mf_create_attributes(&raw mut attributes, 1).unwrap();
            assert!(attributes.is_some());
            let kind = mf_create_media_type().unwrap();
            kind.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).unwrap();
            assert_eq!(kind.GetGUID(&MF_MT_MAJOR_TYPE).unwrap(), MFMediaType_Video);
            let missing: Vec<u16> = r"C:\nowhere\at\all.mp4".encode_utf16().chain([0]).collect();
            assert!(mf_create_source_reader_from_url(PCWSTR(missing.as_ptr()), None).is_err());
            mf_shutdown().unwrap();
        }
    }
}
