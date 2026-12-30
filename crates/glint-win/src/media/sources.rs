//! Media Foundation's media sources: made of a file, made of a stream, and two played as one. Their functions are looked
//! up as those of [`super`] are, and apart from them, because only a video whose sound Windows can't decode needs them.

use super::{Raw, create_file, take};
use crate::error::{CallError, Named};
use std::path::Path;
use std::sync::LazyLock;
use windows::Win32::Foundation::{E_POINTER, ERROR_MOD_NOT_FOUND, S_OK};
use windows::Win32::Media::MediaFoundation::{
    IMFAsyncCallback, IMFAsyncResult, IMFByteStream, IMFCollection, IMFMediaSource, IMFSourceResolver,
    MF_ACCESSMODE_READ, MF_FILEFLAGS_NONE, MF_OBJECT_INVALID, MF_OPENMODE_FAIL_IF_NOT_EXIST,
    MF_RESOLUTION_CONTENT_DOES_NOT_HAVE_TO_MATCH_EXTENSION_OR_MIME_TYPE, MF_RESOLUTION_MEDIASOURCE,
};
use windows::Win32::System::Com::IStream;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
use windows::core::{Error, HRESULT, HSTRING, IUnknown, Interface, s, w};

// The functions, as mfapi.h and mfidl.h declare them.
type MfCreateSourceResolver = unsafe extern "system" fn(*mut Raw) -> HRESULT;
type MfCreateByteStreamOnStream = unsafe extern "system" fn(Raw, *mut Raw) -> HRESULT;
type MfCreateCollection = unsafe extern "system" fn(*mut Raw) -> HRESULT;
type MfCreateAggregateSource = unsafe extern "system" fn(Raw, *mut Raw) -> HRESULT;
type MfCreateAsyncResult = unsafe extern "system" fn(Raw, Raw, Raw, *mut Raw) -> HRESULT;
type Found = unsafe extern "system" fn() -> isize;

/// The functions that make what they are named for.
struct Api {
    source_resolver: MfCreateSourceResolver,
    byte_stream_on_stream: MfCreateByteStreamOnStream,
    collection: MfCreateCollection,
    aggregate_source: MfCreateAggregateSource,
    async_result: MfCreateAsyncResult,
}

/// The functions, found the first time one is needed. Process-wide, as the DLLs they are in stay loaded.
static API: LazyLock<Option<Api>> = LazyLock::new(|| {
    // SAFETY: each function is looked up by its documented name in mfplat.dll or mf.dll (loaded from System32, never
    // unloaded) and cast to the type above, its declaration in mfapi.h or mfidl.h.
    unsafe {
        use std::mem::transmute;
        let plat = LoadLibraryExW(w!("mfplat.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
        let mf = LoadLibraryExW(w!("mf.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
        Some(Api {
            source_resolver: transmute::<Found, MfCreateSourceResolver>(GetProcAddress(
                plat,
                s!("MFCreateSourceResolver"),
            )?),
            byte_stream_on_stream: transmute::<Found, MfCreateByteStreamOnStream>(GetProcAddress(
                plat,
                s!("MFCreateMFByteStreamOnStream"),
            )?),
            collection: transmute::<Found, MfCreateCollection>(GetProcAddress(plat, s!("MFCreateCollection"))?),
            aggregate_source: transmute::<Found, MfCreateAggregateSource>(GetProcAddress(
                mf,
                s!("MFCreateAggregateSource"),
            )?),
            async_result: transmute::<Found, MfCreateAsyncResult>(GetProcAddress(plat, s!("MFCreateAsyncResult"))?),
        })
    }
});

/// These functions, for a call of `call`.
///
/// # Errors
///
/// When Windows doesn't have them all.
fn api(call: &'static str) -> Result<&'static Api, CallError> {
    API.as_ref()
        .ok_or_else(|| Error::from_hresult(ERROR_MOD_NOT_FOUND.to_hresult()))
        .named(call)
}

/// The source of the file at `path`. Its kind is read from it, with a hint from the name in `address`.
///
/// # Errors
///
/// When the file can't be opened, or Media Foundation has no reader for it.
pub(super) fn of_file(path: &Path, address: &str) -> Result<IMFMediaSource, CallError> {
    let bytes = create_file(
        MF_ACCESSMODE_READ,
        MF_OPENMODE_FAIL_IF_NOT_EXIST,
        MF_FILEFLAGS_NONE,
        path,
    )?;
    of_bytes(&bytes, address)
}

/// The source of the file that `stream` reads, whose name is `address`.
///
/// # Errors
///
/// When it can't be read, or Media Foundation has no reader for it.
pub(super) fn of_stream(stream: &IStream, address: &str) -> Result<IMFMediaSource, CallError> {
    let api = api("MFCreateMFByteStreamOnStream")?;
    let mut raw: Raw = std::ptr::null_mut();
    // SAFETY: `MFCreateMFByteStreamOnStream`, typed as mfidl.h declares it, is given a live `IStream`, which it takes a
    // reference of its own to, and writes `raw`, a local. On success `raw` holds one reference to an `IMFByteStream`,
    // which `take` takes over.
    let bytes = unsafe { (api.byte_stream_on_stream)(stream.as_raw(), &raw mut raw).and_then(|| take(raw)) }
        .named("MFCreateMFByteStreamOnStream")?;
    of_bytes(&bytes, address)
}

/// The source of the file that `bytes` reads, whose name is `address`.
///
/// # Errors
///
/// When it can't be read, or Media Foundation has no reader for it.
fn of_bytes(bytes: &IMFByteStream, address: &str) -> Result<IMFMediaSource, CallError> {
    let api = api("MFCreateSourceResolver")?;
    let mut raw: Raw = std::ptr::null_mut();
    // SAFETY: `MFCreateSourceResolver`, typed as mfidl.h declares it, writes `raw`, a local. On success `raw` holds one
    // reference to an `IMFSourceResolver`, which `take` takes over.
    let resolver: IMFSourceResolver =
        unsafe { (api.source_resolver)(&raw mut raw).and_then(|| take(raw)) }.named("MFCreateSourceResolver")?;
    let how = MF_RESOLUTION_MEDIASOURCE.0 | MF_RESOLUTION_CONTENT_DOES_NOT_HAVE_TO_MATCH_EXTENSION_OR_MIME_TYPE.0;
    let (mut kind, mut found) = (MF_OBJECT_INVALID, None);
    // SAFETY: the resolver and the byte stream are live, the address ends in a NUL and outlives the call, and the two
    // out pointers are to locals.
    unsafe {
        resolver.CreateObjectFromByteStream(
            bytes,
            &HSTRING::from(address),
            how.cast_unsigned(),
            None,
            &raw mut kind,
            &raw mut found,
        )
    }
    .and_then(|()| found.ok_or_else(|| Error::from_hresult(E_POINTER)))
    .and_then(|found| found.cast())
    .named("IMFSourceResolver::CreateObjectFromByteStream")
}

/// `sources` as one, which has the streams of both, in this order, and plays them by one clock.
///
/// # Errors
///
/// When Media Foundation can't join them.
pub(super) fn joined(sources: [&IMFMediaSource; 2]) -> Result<IMFMediaSource, CallError> {
    let functions = api("MFCreateCollection")?;
    let mut raw: Raw = std::ptr::null_mut();
    // SAFETY: `MFCreateCollection`, typed as mfapi.h declares it, writes `raw`, a local. On success `raw` holds one
    // reference to an `IMFCollection`, which `take` takes over.
    let both: IMFCollection =
        unsafe { (functions.collection)(&raw mut raw).and_then(|| take(raw)) }.named("MFCreateCollection")?;
    for source in sources {
        // SAFETY: the collection and the source are live.
        unsafe { both.AddElement(source) }.named("IMFCollection::AddElement")?;
    }
    let mut raw: Raw = std::ptr::null_mut();
    // SAFETY: `MFCreateAggregateSource`, typed as mfidl.h declares it, is given a live collection, whose sources it takes
    // references of its own to, and writes `raw`, a local. On success `raw` holds one reference to an `IMFMediaSource`,
    // which `take` takes over.
    unsafe { (functions.aggregate_source)(both.as_raw(), &raw mut raw).and_then(|| take(raw)) }
        .named("MFCreateAggregateSource")
}

/// Tells `callback` that `source` is there, which was asked for with `state`.
///
/// # Errors
///
/// When Media Foundation can't make the message, or `callback` fails.
pub(super) fn hand_over(
    source: &IMFMediaSource,
    callback: &IMFAsyncCallback,
    state: Option<&IUnknown>,
) -> Result<(), CallError> {
    let api = api("MFCreateAsyncResult")?;
    let state = state.map_or(std::ptr::null_mut(), Interface::as_raw);
    let mut raw: Raw = std::ptr::null_mut();
    // SAFETY: `MFCreateAsyncResult`, typed as mfapi.h declares it, is given a live object and a live callback, and the
    // state, null or live, all of which it takes references of its own to. It writes `raw`, a local. On success `raw`
    // holds one reference to an `IMFAsyncResult`, which `take` takes over.
    let result: IMFAsyncResult =
        unsafe { (api.async_result)(source.as_raw(), callback.as_raw(), state, &raw mut raw).and_then(|| take(raw)) }
            .named("MFCreateAsyncResult")?;
    // SAFETY: the result and the callback are live.
    unsafe {
        result.SetStatus(S_OK).named("IMFAsyncResult::SetStatus")?;
        callback.Invoke(&result).named("IMFAsyncCallback::Invoke")
    }
}
