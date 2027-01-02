//! Media Foundation, started and stopped, and the objects that reading or playing a file starts from. Its functions
//! are looked up when first needed instead of linked. Windows' N editions have no Media Foundation until the Media
//! Feature Pack is added, and Windows refuses to start a program that links a DLL it can't find, before any of the
//! program's code runs (as Windows 10 did with the I/O ring's DLL, issue #6). Looked up, each function fails like any
//! other Media Foundation error, so only what reads or plays media says Windows can't.
//!
//! Any other function of these DLLs that gets used has to be looked up here too. The installer and MSIX scripts refuse
//! to pack a Glint.exe that imports them (scripts/lib/windows-imports.mjs).

pub mod engine;
mod sources;

use crate::error::{CallError, Named};
use crate::text::wide;
use std::ffi::c_void;
use std::path::Path;
use std::sync::{Arc, LazyLock, OnceLock};
use windows::Win32::Foundation::{E_POINTER, ERROR_MOD_NOT_FOUND};
use windows::Win32::Media::MediaFoundation::{
    CODECAPI_AVDecVideoThumbnailGenerationMode, IMFAttributes, IMFByteStream, IMFDXGIDeviceManager, IMFMediaType,
    IMFSample, IMFSourceReader, IMFTransform, MF_FILE_ACCESSMODE, MF_FILE_FLAGS, MF_FILE_OPENMODE, MF_MT_MAJOR_TYPE,
    MF_MT_MINIMUM_DISPLAY_APERTURE, MF_MT_SUBTYPE, MF_PD_DURATION, MF_SOURCE_READER_ALL_STREAMS,
    MF_SOURCE_READER_ANY_STREAM, MF_SOURCE_READER_MEDIASOURCE, MF_VERSION, MFMediaType_Audio, MFMediaType_Video,
    MFSTARTUP_FULL, MFSTARTUP_LITE, MFVideoArea, MFVideoFormat_AV1, MFVideoFormat_H264, MFVideoFormat_H264_ES,
    MFVideoFormat_HEVC, MFVideoFormat_HEVC_ES, MFVideoFormat_MP4V, MFVideoFormat_VP90,
};
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
use windows::core::{Error, GUID, HRESULT, Interface, PCWSTR, s, w};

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

/// One start of Media Foundation, which `MFShutdown` ends when the last handle to it is dropped. Once the last start
/// has ended, what Media Foundation made can't be used, so whatever was made under this start is dropped before it.
/// A handle clones, and objects that Media Foundation made hold one, so they can't outlive the platform.
#[derive(Clone, Debug)]
#[must_use = "Media Foundation stops again when the last handle is dropped"]
pub struct Running(#[expect(dead_code, reason = "the handle is held for the start's Drop, not read")] Arc<Start>);

/// The start that [`Running`] handles share: `MFShutdown` when the last one drops.
#[derive(Debug)]
struct Start(());

impl Drop for Start {
    fn drop(&mut self) {
        // A start succeeded, so the functions were found.
        if let Some(api) = API.as_ref() {
            // SAFETY: `MFShutdown`, typed as mfapi.h declares it, takes nothing. It ends the start this value
            // stands for.
            let _ = unsafe { (api.shutdown)() };
        }
    }
}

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
    // SAFETY: `MFStartup`, typed as mfapi.h declares it, takes both arguments by value. The last handle returned
    // ends this start.
    unsafe { (api.startup)(MF_VERSION, flags) }.ok().named("MFStartup")?;
    Ok(Running(Arc::new(Start(()))))
}

/// The start kept for the rest of the run, made the first time something needs it. Every object that Glint wraps
/// holds a handle to it, so none can outlive Media Foundation.
///
/// # Errors
///
/// When Media Foundation can't be loaded, or it fails to start.
fn kept() -> Result<Running, CallError> {
    // Process-wide, as Media Foundation's starts are: the handles outlive every caller's own start.
    static KEPT: OnceLock<Running> = OnceLock::new();
    if let Some(running) = KEPT.get() {
        return Ok(running.clone());
    }
    let running = start(Startup::Full)?;
    Ok(KEPT.get_or_init(|| running).clone())
}

/// Starts Media Foundation once for the rest of the run, the first time something needs it. Every user still pairs
/// its own start with a stop. With this start held those are counts, not a start and a stop of the platform's work
/// queues each time (a scrubbed video tile, a video's frame, one after another).
pub fn keep_started() {
    let _ = kept();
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
fn create_source_reader_from_url(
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

/// Sets the 32-bit value of `key` in an attribute store, such as a media type.
///
/// # Errors
///
/// When the store refuses the value.
pub fn set_u32(attributes: &IMFAttributes, key: &GUID, value: u32) -> Result<(), CallError> {
    // SAFETY: the store is live, and `key` is a reference.
    unsafe { attributes.SetUINT32(key, value) }.named("IMFAttributes::SetUINT32")
}

/// Sets the GUID value of `key` in an attribute store, such as a media type.
///
/// # Errors
///
/// When the store refuses the value.
pub fn set_guid(attributes: &IMFAttributes, key: &GUID, value: &GUID) -> Result<(), CallError> {
    // SAFETY: the store is live, and `key` and `value` are references.
    unsafe { attributes.SetGUID(key, value) }.named("IMFAttributes::SetGUID")
}

/// The 32-bit value of `key` in an attribute store.
///
/// # Errors
///
/// When the store has no such value.
pub fn u32_of(attributes: &IMFAttributes, key: &GUID) -> Result<u32, CallError> {
    // SAFETY: the store is live, and `key` is a reference.
    unsafe { attributes.GetUINT32(key) }.named("IMFAttributes::GetUINT32")
}

/// The 64-bit value of `key` in an attribute store.
///
/// # Errors
///
/// When the store has no such value.
pub fn u64_of(attributes: &IMFAttributes, key: &GUID) -> Result<u64, CallError> {
    // SAFETY: the store is live, and `key` is a reference.
    unsafe { attributes.GetUINT64(key) }.named("IMFAttributes::GetUINT64")
}

/// The GUID value of `key` in an attribute store, such as a media type.
///
/// # Errors
///
/// When the store has no such value.
fn guid_of(attributes: &IMFAttributes, key: &GUID) -> Result<GUID, CallError> {
    // SAFETY: the store is live, and `key` is a reference.
    unsafe { attributes.GetGUID(key) }.named("IMFAttributes::GetGUID")
}

/// A part of a video's frames, in pixels from their top left corner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Area {
    /// How far it is from the left edge.
    pub left: u32,
    /// How far it is from the top edge.
    pub top: u32,
    /// Its width.
    pub width: u32,
    /// Its height.
    pub height: u32,
}

/// The part of its frames that is to be seen of a video of this type (`MF_MT_MINIMUM_DISPLAY_APERTURE`). What lies around
/// it is there for the codec alone. `None` when the type names no part.
#[must_use]
pub fn shown_of(kind: &IMFMediaType) -> Option<Area> {
    let mut area = MFVideoArea::default();
    // SAFETY: the slice is over `area`, a local that nothing else uses meanwhile. It is made of numbers alone, without gaps
    // between them, so its bytes can be read and any bytes may be written there.
    let bytes = unsafe { std::slice::from_raw_parts_mut((&raw mut area).cast::<u8>(), size_of::<MFVideoArea>()) };
    // SAFETY: the type is live, and the key and the buffer are references.
    unsafe { kind.GetBlob(&MF_MT_MINIMUM_DISPLAY_APERTURE, bytes, None) }.ok()?;
    Some(Area {
        left: area.OffsetX.value.try_into().ok()?,
        top: area.OffsetY.value.try_into().ok()?,
        width: area.Area.cx.try_into().ok()?,
        height: area.Area.cy.try_into().ok()?,
    })
}

/// A source reader, which reads a file's streams and decodes them. It holds a Media Foundation start as long as
/// it lives, so it can't outlive the platform.
#[derive(Debug)]
pub struct SourceReader {
    reader: IMFSourceReader,
    /// The start kept for the rest of the run.
    running: Running,
}

impl SourceReader {
    /// A reader for the file at `path`, set up by `attributes` when given. The path is passed as it is.
    ///
    /// # Errors
    ///
    /// When Media Foundation can't be loaded, or it can't open the file.
    pub fn open(path: &Path, attributes: Option<&IMFAttributes>) -> Result<Self, CallError> {
        let running = kept()?;
        create_source_reader_from_url(path, attributes).map(|reader| Self { reader, running })
    }

    /// Selects `stream`, or deselects it. `MF_SOURCE_READER_ALL_STREAMS` stands for every stream.
    ///
    /// # Errors
    ///
    /// When the file has no such stream.
    pub fn select(&self, stream: u32, selected: bool) -> Result<(), CallError> {
        // SAFETY: the reader is live, and both arguments go by value.
        unsafe { self.reader.SetStreamSelection(stream, selected) }.named("IMFSourceReader::SetStreamSelection")
    }

    /// Asks the reader to decode `stream` to `kind`.
    ///
    /// # Errors
    ///
    /// When the reader has no decoder or converter that gives `kind`.
    pub fn set_media_type(&self, stream: u32, kind: &IMFMediaType) -> Result<(), CallError> {
        // SAFETY: the reader and `kind` are live, and the reserved pointer is null.
        unsafe { self.reader.SetCurrentMediaType(stream, None, kind) }.named("IMFSourceReader::SetCurrentMediaType")
    }

    /// What the reader decodes `stream` to.
    ///
    /// # Errors
    ///
    /// When the file has no such stream.
    pub fn media_type(&self, stream: u32) -> Result<IMFMediaType, CallError> {
        // SAFETY: the reader is live.
        unsafe { self.reader.GetCurrentMediaType(stream) }.named("IMFSourceReader::GetCurrentMediaType")
    }

    /// How long the file plays, in 100-nanosecond units, when it says.
    #[must_use]
    pub fn duration(&self) -> Option<u64> {
        // SAFETY: the reader is live, and the key is a reference.
        let value = unsafe {
            self.reader
                .GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0.cast_unsigned(), &MF_PD_DURATION)
        }
        .ok()?;
        u64::try_from(&value).ok()
    }

    /// Moves the reader to `at`, in 100-nanosecond units. What it reads next starts at the key frame before.
    ///
    /// # Errors
    ///
    /// When the file can't be moved in.
    pub fn set_position(&self, at: i64) -> Result<(), CallError> {
        // SAFETY: the reader is live, and the format and the position are references to values that outlive the call.
        unsafe { self.reader.SetCurrentPosition(&GUID::zeroed(), &PROPVARIANT::from(at)) }
            .named("IMFSourceReader::SetCurrentPosition")
    }

    /// The type `stream` has in the file, which knows more about it than the one it is decoded to.
    ///
    /// # Errors
    ///
    /// When there is no such stream.
    pub fn native_media_type(&self, stream: u32) -> Result<IMFMediaType, CallError> {
        // SAFETY: the reader is live.
        unsafe { self.reader.GetNativeMediaType(stream, 0) }.named("IMFSourceReader::GetNativeMediaType")
    }

    /// Has the decoder of `stream` give the one picture at each place that the reader is moved to, and leave those after it.
    /// It decodes many of them ahead of time otherwise, with a thread for each core and up to a gigabyte for a 4K video. To
    /// be asked once the stream has its type ([`Self::set_media_type`]). It isn't for reading on from there. A stream whose
    /// decoder isn't known to give the same pictures this way is read as before.
    ///
    /// # Errors
    ///
    /// When the stream has no decoder that can be told, and is read as before.
    pub fn decode_single_pictures(&self, stream: u32) -> Result<(), CallError> {
        /// The kinds that gave the same pictures. MPEG-2 gave some black ones.
        const KNOWN: [GUID; 7] = [
            MFVideoFormat_H264,
            MFVideoFormat_H264_ES,
            MFVideoFormat_HEVC,
            MFVideoFormat_HEVC_ES,
            MFVideoFormat_VP90,
            MFVideoFormat_AV1,
            MFVideoFormat_MP4V,
        ];
        let native = self.native_media_type(stream)?;
        let kind = guid_of(&native, &MF_MT_SUBTYPE)?;
        if !KNOWN.contains(&kind) {
            return Ok(());
        }
        let mut raw: Raw = std::ptr::null_mut();
        // SAFETY: the reader is live, both GUIDs are references that outlive the call, and `raw` is a local. On success
        // `raw` holds one reference to an `IMFTransform`, which `take` takes over.
        let decoder: IMFTransform = unsafe {
            self.reader
                .GetServiceForStream(stream, &GUID::zeroed(), &IMFTransform::IID, &raw mut raw)
                .and_then(|()| take(raw))
        }
        .named("IMFSourceReader::GetServiceForStream")?;
        // SAFETY: the decoder is live.
        let attributes = unsafe { decoder.GetAttributes() }.named("IMFTransform::GetAttributes")?;
        set_u32(&attributes, &CODECAPI_AVDecVideoThumbnailGenerationMode, 1)
    }

    /// The flags of the next read of `stream` (`MF_SOURCE_READERF_*`), and its sample when it gave one.
    ///
    /// # Errors
    ///
    /// When reading or decoding fails.
    pub fn read_sample(&self, stream: u32) -> Result<(u32, Option<Sample>), CallError> {
        self.read(stream).map(|(_, flags, sample)| (flags, sample))
    }

    /// The next read of `stream`, which may stand for any stream that is selected: the stream it was of, its flags, and its
    /// sample when it gave one.
    ///
    /// # Errors
    ///
    /// When reading or decoding fails.
    fn read(&self, stream: u32) -> Result<(u32, u32, Option<Sample>), CallError> {
        let (mut actual, mut flags, mut sample) = (0u32, 0u32, None);
        // SAFETY: the reader is live, and the three out pointers are to locals.
        unsafe {
            self.reader.ReadSample(
                stream,
                0,
                Some(&raw mut actual),
                Some(&raw mut flags),
                None,
                Some(&raw mut sample),
            )
        }
        .named("IMFSourceReader::ReadSample")?;
        let sample = sample.map(|sample| Sample {
            sample,
            _running: self.running.clone(),
        });
        Ok((actual, flags, sample))
    }

    /// When the file's sound and its pictures begin. It reads the file's first packets as they are, so it is for a reader
    /// that decodes nothing.
    ///
    /// # Errors
    ///
    /// When they can't be read.
    pub fn begins(&self) -> Result<Begins, CallError> {
        /// How many packets are read of a file where one of its streams doesn't begin with the others.
        const PACKETS: usize = 200;
        // Those that are still to come, by their number.
        let mut coming: Vec<_> = (0..)
            .map_while(|stream| Some((stream, self.native_media_type(stream).ok()?)))
            .filter_map(|(stream, kind)| Some((stream, guid_of(&kind, &MF_MT_MAJOR_TYPE).ok()?)))
            .filter(|(_, kind)| [MFMediaType_Audio, MFMediaType_Video].contains(kind))
            .collect();
        self.select(MF_SOURCE_READER_ALL_STREAMS.0.cast_unsigned(), false)?;
        for (stream, _) in &coming {
            self.select(*stream, true)?;
        }
        let mut begins = Begins::default();
        for _ in 0..PACKETS {
            if coming.is_empty() {
                break;
            }
            let (stream, _, sample) = self.read(MF_SOURCE_READER_ANY_STREAM.0.cast_unsigned())?;
            let found = coming.iter().position(|(number, _)| *number == stream);
            if let (Some(found), Some((at, _))) = (found, sample.and_then(|sample| sample.time())) {
                let (_, kind) = coming.swap_remove(found);
                let first = if kind == MFMediaType_Audio {
                    &mut begins.sound
                } else {
                    &mut begins.picture
                };
                *first = Some(first.map_or(at, |before| before.min(at)));
            }
        }
        Ok(begins)
    }
}

/// When the first sound of a file and the first of its pictures begin, in 100-nanosecond units of the clock that Windows
/// plays it by. `None` for what doesn't come at the file's beginning.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Begins {
    /// The first of its sounds.
    pub sound: Option<i64>,
    /// The first of its videos.
    pub picture: Option<i64>,
}

/// A sample that a [`SourceReader`] read. It holds a Media Foundation start as long as it lives.
#[derive(Debug)]
pub struct Sample {
    sample: IMFSample,
    /// The start kept for the rest of the run.
    _running: Running,
}

impl Sample {
    /// When it begins and how long it is shown, in units of 100 ns. `None` when it doesn't say.
    #[must_use]
    pub fn time(&self) -> Option<(i64, i64)> {
        // SAFETY: the sample is live.
        let begin = unsafe { self.sample.GetSampleTime() }.ok()?;
        // SAFETY: as above.
        let length = unsafe { self.sample.GetSampleDuration() }.unwrap_or(0);
        Some((begin, length))
    }

    /// Calls `read` with the sample's bytes, joined into one buffer and locked for the call.
    ///
    /// # Errors
    ///
    /// When the buffers can't be joined or locked.
    pub fn read_bytes<R>(&self, read: impl FnOnce(&[u8]) -> R) -> Result<R, CallError> {
        // SAFETY: the sample is live.
        let buffer =
            unsafe { self.sample.ConvertToContiguousBuffer() }.named("IMFSample::ConvertToContiguousBuffer")?;
        let (mut data, mut len) = (std::ptr::null_mut(), 0u32);
        // SAFETY: the buffer is live, and the two out pointers are to locals.
        unsafe { buffer.Lock(&raw mut data, None, Some(&raw mut len)) }.named("IMFMediaBuffer::Lock")?;
        let bytes: &[u8] = if data.is_null() {
            &[]
        } else {
            // SAFETY: a successful `Lock` gives `len` bytes at `data`, which stay valid until the `Unlock` below, after
            // which `bytes` isn't used.
            unsafe { std::slice::from_raw_parts(data, len as usize) }
        };
        let result = read(bytes);
        // SAFETY: the buffer is the one locked above.
        unsafe { buffer.Unlock() }.named("IMFMediaBuffer::Unlock")?;
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Media::MediaFoundation::MF_MT_AUDIO_NUM_CHANNELS;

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
        assert!(SourceReader::open(missing, None).is_err());
        assert!(SourceReader::open(missing, Some(&attributes)).is_err());
        drop((kind, attributes));
        drop(running);
    }

    #[test]
    fn a_type_says_which_part_of_its_frames_is_to_be_seen() {
        let _running = start(Startup::Lite).unwrap();
        let kind = create_media_type().unwrap();
        assert_eq!(shown_of(&kind), None, "a type that says nothing of it");
        let says = |left: i16, top: i16, width: i32, height: i32| {
            // Each offset has a fraction before its whole pixels.
            let [left, top] = [left, top].map(|at| [[0, 0x80], at.to_le_bytes()].concat());
            let size = [width, height].map(i32::to_le_bytes).concat();
            // SAFETY: the type is live, and the key and the bytes are references.
            unsafe { kind.SetBlob(&MF_MT_MINIMUM_DISPLAY_APERTURE, &[left, top, size].concat()) }.unwrap();
            shown_of(&kind)
        };
        let shown = Area {
            left: 32,
            top: 18,
            width: 362,
            height: 222,
        };
        assert_eq!(says(32, 18, 362, 222), Some(shown));
        assert_eq!(says(-1, 0, 362, 222), None);
        assert_eq!(says(0, 0, -362, 222), None);
    }

    /// A WAV file Windows ships, if this Windows has one.
    fn windows_wav() -> Option<std::path::PathBuf> {
        let windows = std::env::var_os("SystemRoot").expect("SystemRoot is set");
        std::fs::read_dir(Path::new(&windows).join("Media"))
            .ok()
            .and_then(|dir| {
                dir.flatten().map(|entry| entry.path()).find(|path| {
                    path.extension()
                        .is_some_and(|extension| extension.eq_ignore_ascii_case("wav"))
                })
            })
    }

    #[test]
    fn a_wav_of_windows_reads_as_pcm_samples() {
        use windows::Win32::Media::MediaFoundation::{
            MF_MT_SUBTYPE, MF_SOURCE_READER_FIRST_AUDIO_STREAM, MF_SOURCE_READERF_ENDOFSTREAM, MFAudioFormat_PCM,
        };
        let Some(wav) = windows_wav() else {
            eprintln!("no WAV in Windows' Media folder: skipped");
            return;
        };
        let running = start(Startup::Lite).unwrap();
        let reader = SourceReader::open(&wav, None).unwrap();
        let stream = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0.cast_unsigned();
        let kind = create_media_type().unwrap();
        set_guid(&kind, &MF_MT_MAJOR_TYPE, &MFMediaType_Audio).unwrap();
        set_guid(&kind, &MF_MT_SUBTYPE, &MFAudioFormat_PCM).unwrap();
        reader.set_media_type(stream, &kind).unwrap();
        let current = reader.media_type(stream).unwrap();
        assert!(u32_of(&current, &MF_MT_AUDIO_NUM_CHANNELS).unwrap() >= 1);
        assert!(reader.duration().is_some_and(|length| length > 0));
        let begins = SourceReader::open(&wav, None).unwrap().begins().unwrap();
        assert_eq!((begins.sound, begins.picture), (Some(0), None));
        let mut bytes = 0;
        loop {
            let (flags, sample) = reader.read_sample(stream).unwrap();
            if let Some(sample) = sample {
                bytes += sample.read_bytes(<[u8]>::len).unwrap();
            }
            if flags & MF_SOURCE_READERF_ENDOFSTREAM.0.cast_unsigned() != 0 {
                break;
            }
        }
        assert!(bytes > 0, "{} gave no sound", wav.display());
        reader.set_position(0).unwrap();
        assert!(
            reader.read_sample(stream).unwrap().1.is_some(),
            "it reads again from the start"
        );
        drop((current, kind, reader));
        drop(running);
    }

    #[test]
    fn a_reader_and_its_sample_outlive_the_start_that_made_them() {
        use windows::Win32::Media::MediaFoundation::MF_SOURCE_READER_FIRST_AUDIO_STREAM;
        let Some(wav) = windows_wav() else {
            eprintln!("no WAV in Windows' Media folder: skipped");
            return;
        };
        let running = start(Startup::Lite).unwrap();
        let reader = SourceReader::open(&wav, None).unwrap();
        let stream = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0.cast_unsigned();
        let sample = reader
            .read_sample(stream)
            .unwrap()
            .1
            .expect("the first read of a WAV gives a sample");
        drop(running);
        // The reader and the sample hold the start kept for the run, so Media Foundation is still up for them.
        assert!(reader.media_type(stream).is_ok(), "the reader still reads");
        assert!(
            sample.read_bytes(<[u8]>::len).is_ok(),
            "the sample's bytes are still there"
        );
    }
}
