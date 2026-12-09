//! One file being played: the media engine on it, the messages it is sent, and the pictures and times polled from it.

use super::gpu::{Gpu, Target};
use super::notify::Notify;
use super::{Command, EngineError, Event, Facts, Frame, Kind, Listener, MediaError, Msg, coalesce};
use crate::error::{CallError, Named};
use crate::media;
use std::fmt::Write as _;
use std::path::Path;
use std::sync::Mutex;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D11::{D3D11_MAP_READ, D3D11_MAPPED_SUBRESOURCE};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Media::MediaFoundation::{
    CLSID_MFMediaEngineClassFactory, IMFMediaEngine, IMFMediaEngineClassFactory, IMFMediaEngineEx,
    IMFMediaEngineNotify, MF_ACCESSMODE_READ, MF_FILEFLAGS_NONE, MF_MEDIA_ENGINE_AUDIOONLY, MF_MEDIA_ENGINE_CALLBACK,
    MF_MEDIA_ENGINE_DXGI_MANAGER, MF_MEDIA_ENGINE_EVENT, MF_MEDIA_ENGINE_EVENT_CANPLAY,
    MF_MEDIA_ENGINE_EVENT_DURATIONCHANGE, MF_MEDIA_ENGINE_EVENT_ENDED, MF_MEDIA_ENGINE_EVENT_ERROR,
    MF_MEDIA_ENGINE_EVENT_FIRSTFRAMEREADY, MF_MEDIA_ENGINE_EVENT_FORMATCHANGE, MF_MEDIA_ENGINE_EVENT_LOADEDDATA,
    MF_MEDIA_ENGINE_EVENT_LOADEDMETADATA, MF_MEDIA_ENGINE_EVENT_PAUSE, MF_MEDIA_ENGINE_EVENT_PLAYING,
    MF_MEDIA_ENGINE_EVENT_RESOURCELOST, MF_MEDIA_ENGINE_EVENT_SEEKED, MF_MEDIA_ENGINE_EVENT_STALLED,
    MF_MEDIA_ENGINE_EVENT_WAITING, MF_MEDIA_ENGINE_PRELOAD_AUTOMATIC, MF_MEDIA_ENGINE_VIDEO_OUTPUT_FORMAT,
    MF_OPENMODE_FAIL_IF_NOT_EXIST,
};
use windows::core::{BSTR, Interface, create_instance};

/// How often the time is told while playing.
const TIME_EVERY: Duration = Duration::from_millis(50);
/// After a seek, a resize or the first frame, the engine is asked for a fresh picture for this long.
const SETTLE: Duration = Duration::from_millis(1500);

/// One file being played.
pub(super) struct Session<'a> {
    engine: IMFMediaEngine,
    listener: &'a dyn Listener,
    gpu: Option<Gpu>,
    video: bool,
    /// The video's size in pixels, once known.
    native: (u32, u32),
    /// The box a picture is wanted in, in pixels.
    want: (u32, u32),
    playing: bool,
    last_time: Instant,
    /// Until when fresh pictures are looked for even though nothing plays.
    settle_until: Option<Instant>,
    closing: bool,
}

impl<'a> Session<'a> {
    /// Creates the engine on `path` and starts it opening.
    ///
    /// # Errors
    ///
    /// When the engine, its attributes or its source can't be set up.
    ///
    /// # Safety
    /// Media Foundation is started on this thread.
    pub(super) unsafe fn open(
        path: &Path,
        kind: Kind,
        callbacks: Sender<Msg>,
        listener: &'a dyn Listener,
    ) -> Result<Session<'a>, CallError> {
        // SAFETY: Media Foundation is started on this thread (this function's contract); every interface is made here
        // and used on this thread.
        unsafe {
            let video = kind == Kind::Video;
            let gpu = if video {
                match Gpu::new() {
                    Ok(gpu) => Some(gpu),
                    Err(error) => {
                        listener.heard(Event::NoDevice(error));
                        None
                    }
                }
            } else {
                None
            };
            let notify: IMFMediaEngineNotify = Notify {
                inbox: Mutex::new(callbacks),
            }
            .into();
            let attributes = media::create_attributes(3)?;
            attributes
                .SetUnknown(&MF_MEDIA_ENGINE_CALLBACK, &notify)
                .named("IMFAttributes::SetUnknown")?;
            if let Some(gpu) = &gpu {
                attributes
                    .SetUnknown(&MF_MEDIA_ENGINE_DXGI_MANAGER, &gpu.manager)
                    .named("IMFAttributes::SetUnknown")?;
                attributes
                    .SetUINT32(
                        &MF_MEDIA_ENGINE_VIDEO_OUTPUT_FORMAT,
                        DXGI_FORMAT_B8G8R8A8_UNORM.0 as u32,
                    )
                    .named("IMFAttributes::SetUINT32")?;
            }
            let factory: IMFMediaEngineClassFactory =
                create_instance(&CLSID_MFMediaEngineClassFactory).named("CoCreateInstance")?;
            let flags = if video { 0 } else { MF_MEDIA_ENGINE_AUDIOONLY.0 as u32 };
            let engine = factory
                .CreateInstance(flags, &attributes)
                .named("IMFMediaEngineClassFactory::CreateInstance")?;
            let extended: IMFMediaEngineEx = engine.cast().named("IUnknown::QueryInterface")?;
            engine
                .SetPreload(MF_MEDIA_ENGINE_PRELOAD_AUTOMATIC)
                .named("IMFMediaEngine::SetPreload")?;
            // A byte stream rather than an address: any path opens, whatever it holds (spaces, Arabic, a share).
            let stream = media::create_file(
                MF_ACCESSMODE_READ,
                MF_OPENMODE_FAIL_IF_NOT_EXIST,
                MF_FILEFLAGS_NONE,
                path,
            )?;
            // The stream is what is read, so the address that goes with it can be text.
            extended
                .SetSourceFromByteStream(&stream, &BSTR::from(file_url(&path.to_string_lossy())))
                .named("IMFMediaEngineEx::SetSourceFromByteStream")?;
            Ok(Session {
                engine,
                listener,
                gpu,
                video,
                native: (0, 0),
                want: (0, 0),
                playing: false,
                last_time: Instant::now(),
                settle_until: None,
                closing: false,
            })
        }
    }

    /// Serves messages until the remote lets go, polling for pictures and the time as it goes.
    pub(super) fn run(&mut self, inbox: &Receiver<Msg>) {
        loop {
            let wait = if self.playing && self.video {
                Duration::from_millis(4)
            } else if self.playing {
                Duration::from_millis(25)
            } else if self.settling() {
                Duration::from_millis(30)
            } else {
                Duration::from_millis(500)
            };
            match inbox.recv_timeout(wait) {
                Ok(first) => {
                    let mut batch = vec![first];
                    while let Ok(more) = inbox.try_recv() {
                        batch.push(more);
                    }
                    for msg in coalesce(batch) {
                        self.handle(msg);
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
            if self.closing || self.listener.is_closed() {
                break;
            }
            self.tick();
        }
    }

    fn settling(&self) -> bool {
        self.settle_until.is_some_and(|until| Instant::now() < until)
    }

    fn settle(&mut self) {
        self.settle_until = Some(Instant::now() + SETTLE);
    }

    fn handle(&mut self, msg: Msg) {
        match msg {
            Msg::Close => self.closing = true,
            Msg::Notify(event, param1) => self.notified(event, param1),
            Msg::Command(command) => self.command(&command),
        }
    }

    fn command(&mut self, command: &Command) {
        // SAFETY: the engine is alive (`self` owns it) and used on this thread alone.
        unsafe {
            match *command {
                Command::Play => {
                    let _ = self.engine.Play();
                }
                Command::Pause => {
                    let _ = self.engine.Pause();
                }
                Command::Seek(at) => {
                    let _ = self.engine.SetCurrentTime(at.as_secs_f64());
                    self.settle();
                }
                Command::Volume(volume) => {
                    let _ = self.engine.SetVolume(volume.clamp(0., 1.));
                }
                Command::Muted(muted) => {
                    let _ = self.engine.SetMuted(muted);
                }
                Command::Rate(rate) => {
                    let _ = self.engine.SetDefaultPlaybackRate(rate);
                    let _ = self.engine.SetPlaybackRate(rate);
                }
                Command::Frame { width, height } => {
                    if self.want != (width, height) {
                        self.want = (width, height);
                        self.retarget_and_show();
                    }
                }
            }
        }
    }

    fn notified(&mut self, event: u32, param1: usize) {
        match MF_MEDIA_ENGINE_EVENT(event.cast_signed()) {
            MF_MEDIA_ENGINE_EVENT_LOADEDMETADATA
            | MF_MEDIA_ENGINE_EVENT_DURATIONCHANGE
            | MF_MEDIA_ENGINE_EVENT_FORMATCHANGE => self.loaded(),
            MF_MEDIA_ENGINE_EVENT_LOADEDDATA
            | MF_MEDIA_ENGINE_EVENT_CANPLAY
            | MF_MEDIA_ENGINE_EVENT_FIRSTFRAMEREADY => {
                self.loaded();
                self.settle();
                self.retarget_and_show();
            }
            MF_MEDIA_ENGINE_EVENT_SEEKED => {
                self.tell_time();
                self.settle();
                self.show(true);
            }
            MF_MEDIA_ENGINE_EVENT_PLAYING => {
                self.playing = true;
                self.listener.heard(Event::Waiting(false));
                self.listener.heard(Event::Playing(true));
            }
            MF_MEDIA_ENGINE_EVENT_PAUSE => {
                self.playing = false;
                self.listener.heard(Event::Playing(false));
                self.tell_time();
            }
            MF_MEDIA_ENGINE_EVENT_ENDED => {
                self.playing = false;
                self.listener.heard(Event::Playing(false));
                self.tell_time();
                self.listener.heard(Event::Ended);
            }
            MF_MEDIA_ENGINE_EVENT_WAITING | MF_MEDIA_ENGINE_EVENT_STALLED => self.listener.heard(Event::Waiting(true)),
            MF_MEDIA_ENGINE_EVENT_ERROR => {
                let stopped = EngineError::Stopped(MediaError::from_code(param1));
                self.listener.heard(Event::Failed(stopped));
            }
            MF_MEDIA_ENGINE_EVENT_RESOURCELOST => self.listener.heard(Event::Failed(EngineError::ResourceLost)),
            _ => {}
        }
    }

    /// Tells the listener what the file turned out to be.
    fn loaded(&mut self) {
        // SAFETY: the engine is alive and used on this thread alone; the out parameters are locals.
        let facts = unsafe {
            let duration = self.engine.GetDuration();
            let (mut width, mut height) = (0u32, 0u32);
            // Without a Direct3D device there are no pictures to show, and the file plays as sound alone.
            let has_video = self.engine.HasVideo().as_bool() && self.gpu.is_some();
            if has_video {
                let _ = self
                    .engine
                    .GetNativeVideoSize(Some(&raw mut width), Some(&raw mut height));
            }
            Facts {
                // A stream says infinity, and it says nothing before it has read the start.
                duration: as_duration(duration),
                width,
                height,
                has_video,
                has_audio: self.engine.HasAudio().as_bool(),
            }
        };
        self.native = (facts.width, facts.height);
        self.listener.heard(Event::Loaded(facts));
        if facts.has_video && self.gpu.is_some() {
            self.retarget_and_show();
        }
    }

    fn tell_time(&mut self) {
        // SAFETY: the engine is alive and used on this thread alone.
        let now = unsafe { self.engine.GetCurrentTime() };
        self.last_time = Instant::now();
        self.listener.heard(Event::Time(as_duration(now).unwrap_or_default()));
    }

    /// Once a poll: the time, the next picture.
    fn tick(&mut self) {
        if self.playing && self.last_time.elapsed() >= TIME_EVERY {
            self.tell_time();
        }
        if self.video && (self.playing || self.settling()) {
            self.show(false);
        }
    }

    /// Makes the textures the size a picture is wanted at, and shows the current frame in them.
    fn retarget_and_show(&mut self) {
        if !self.video || self.native.0 == 0 {
            return;
        }
        let size = frame_size(self.native, self.want);
        if size.0 == 0 {
            return;
        }
        let Some(gpu) = self.gpu.as_mut() else {
            return;
        };
        // SAFETY: the device is the one `Gpu::new` made, used on this thread.
        if unsafe { gpu.retarget(size) } {
            self.settle();
            self.show(true);
        }
    }

    /// Reads the engine's current frame and hands it to the listener: when the engine says there is a new one, or
    /// always when `force`.
    fn show(&mut self, force: bool) {
        let Some(gpu) = self.gpu.as_ref() else {
            return;
        };
        let Some(target) = gpu.target.as_ref() else {
            return;
        };
        // SAFETY: the engine and the device are alive and used on this thread alone; `pts` outlives the call.
        let fresh = unsafe {
            let mut pts = 0i64;
            // `OnVideoStreamTick` answers S_OK for a new frame and S_FALSE for none, which the wrapper's
            // `Result` would not tell apart.
            let answer =
                (Interface::vtable(&self.engine).OnVideoStreamTick)(Interface::as_raw(&self.engine), &raw mut pts);
            answer.0 == 0
        };
        if !fresh && !force {
            return;
        }
        // SAFETY: as above; the mapped memory is read only between `Map` and `Unmap`.
        if let Some(frame) = unsafe { self.read_frame(gpu, target) } {
            if fresh {
                self.settle_until = None;
            }
            self.listener.heard(Event::Frame(frame));
        }
    }

    /// The engine's frame, scaled into the target, copied out as BGRA.
    ///
    /// # Safety
    /// `gpu` and `target` are this session's, used on this thread.
    unsafe fn read_frame(&self, gpu: &Gpu, target: &Target) -> Option<Frame> {
        let (width, height) = target.size;
        // SAFETY: `gpu` and `target` are this session's and used on this thread (this function's contract); the mapped
        // surface is read within its own pitch and height and unmapped again.
        let bgra = unsafe {
            let area = RECT {
                left: 0,
                top: 0,
                right: width.cast_signed(),
                bottom: height.cast_signed(),
            };
            self.engine
                .TransferVideoFrame(&target.texture, None, &raw const area, None)
                .ok()?;
            gpu.context.CopyResource(&target.staging, &target.texture);
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            gpu.context
                .Map(&target.staging, 0, D3D11_MAP_READ, 0, Some(&raw mut mapped))
                .ok()?;
            let pitch = mapped.RowPitch as usize;
            let bgra = if mapped.pData.is_null() {
                None
            } else {
                let surface = std::slice::from_raw_parts(mapped.pData as *const u8, pitch * height as usize);
                packed_opaque(surface, pitch, width, height)
            };
            gpu.context.Unmap(&target.staging, 0);
            bgra
        }?;
        Some(Frame { width, height, bgra })
    }
}

impl Drop for Session<'_> {
    fn drop(&mut self) {
        // SAFETY: the engine is alive; pausing and shutting it down stops the sound before it is released.
        unsafe {
            let _ = self.engine.Pause();
            let _ = self.engine.Shutdown();
        }
    }
}

/// The size a video of `native` pixels is copied out at to fill `area` without going past it or past its own size,
/// worked out in `f32` as a window lays out a picture. At least 2 x 2.
#[expect(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "`as` rounds to the nearest f32 and back to the nearest u32 in range, as the window's own layout does"
)]
fn frame_size(native: (u32, u32), area: (u32, u32)) -> (u32, u32) {
    let (w, h) = (native.0 as f32, native.1 as f32);
    if w <= 0. || h <= 0. || area.0 == 0 || area.1 == 0 {
        return (0, 0);
    }
    let scale = (area.0 as f32 / w).min(area.1 as f32 / h).min(1.);
    (((w * scale).round() as u32).max(2), ((h * scale).round() as u32).max(2))
}

/// The pixels of a mapped surface of `height` rows that start `pitch` bytes apart, packed at `width` pixels a row and
/// made opaque. `None` for an empty size, or a surface smaller than the size says.
fn packed_opaque(surface: &[u8], pitch: usize, width: u32, height: u32) -> Option<Vec<u8>> {
    let (row, rows) = (width as usize * 4, height as usize);
    if row == 0 || rows == 0 || pitch < row || pitch.checked_mul(rows).is_none_or(|size| surface.len() < size) {
        return None;
    }
    let mut bgra = Vec::with_capacity(row * rows);
    for line in surface.chunks_exact(pitch).take(rows) {
        bgra.extend_from_slice(&line[..row]);
    }
    // The video processor leaves alpha at 0, which premultiplied drawing shows as nothing.
    for pixel in bgra.as_chunks_mut::<4>().0 {
        pixel[3] = 255;
    }
    Some(bgra)
}

/// A time the engine gives in seconds, as a duration. `None` unless it is a positive number, and the longest duration
/// for a time past it.
fn as_duration(seconds: f64) -> Option<Duration> {
    (seconds.is_finite() && seconds > 0.).then(|| Duration::try_from_secs_f64(seconds).unwrap_or(Duration::MAX))
}

/// A file's path as a `file:` address for the engine to tell its type by (spaces and non-ASCII are escaped).
fn file_url(path: &str) -> String {
    let mut url = String::from("file:///");
    let slashed = path.replace('\\', "/");
    // A network share, \\server\share, is file://server/share.
    let rest = slashed.strip_prefix("//").map(|share| {
        url = String::from("file://");
        share.to_string()
    });
    for byte in rest.unwrap_or(slashed).bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~/:".contains(&byte) {
            url.push(char::from(byte));
        } else {
            let _ = write!(url, "%{byte:02X}");
        }
    }
    url
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frame_is_copied_out_at_the_size_it_is_drawn_never_bigger_than_the_video() {
        assert_eq!(frame_size((1920, 1080), (960, 960)), (960, 540));
        assert_eq!(frame_size((320, 240), (1600, 1600)), (320, 240));
        assert_eq!(frame_size((1080, 1920), (500, 500)), (281, 500));
        assert_eq!(frame_size((0, 0), (500, 500)), (0, 0));
        assert_eq!(frame_size((100, 100), (0, 500)), (0, 0));
        assert_eq!(frame_size((4000, 10), (100, 100)), (100, 2));
    }

    #[test]
    fn a_surface_is_packed_row_by_row_without_its_padding_and_made_opaque() {
        // Two rows of one pixel each, each padded to eight bytes.
        let surface = [1, 2, 3, 0, 9, 9, 9, 9, 4, 5, 6, 0, 9, 9, 9, 9];
        assert_eq!(packed_opaque(&surface, 8, 1, 2), Some(vec![1, 2, 3, 255, 4, 5, 6, 255]));
        let tight = packed_opaque(&surface, 4, 1, 4).expect("four rows of one pixel");
        assert_eq!(tight, [1, 2, 3, 255, 9, 9, 9, 255, 4, 5, 6, 255, 9, 9, 9, 255]);
        assert_eq!(packed_opaque(&surface, 2, 1, 2), None, "rows shorter than a pixel");
        assert_eq!(packed_opaque(&surface, 8, 1, 3), None, "fewer rows than the height");
        assert_eq!(packed_opaque(&surface, 8, 0, 2), None, "no width");
        assert_eq!(packed_opaque(&surface, 8, 1, 0), None, "no height");
    }

    #[test]
    fn a_time_is_a_duration_when_it_is_a_positive_number() {
        assert_eq!(as_duration(2.5), Some(Duration::from_millis(2500)));
        assert_eq!(as_duration(0.), None);
        assert_eq!(as_duration(-1.), None);
        assert_eq!(as_duration(f64::INFINITY), None);
        assert_eq!(as_duration(f64::NAN), None);
        assert_eq!(as_duration(1e30), Some(Duration::MAX));
    }

    #[test]
    fn a_path_becomes_an_address_with_what_needs_escaping_escaped() {
        assert_eq!(
            file_url(r"C:\Windows\Media\a b.wav"),
            "file:///C:/Windows/Media/a%20b.wav"
        );
        assert_eq!(file_url(r"\\nas\share\x.mp4"), "file://nas/share/x.mp4");
        assert_eq!(
            file_url("C:\\موسيقى\\a.mp3"),
            "file:///C:/%D9%85%D9%88%D8%B3%D9%8A%D9%82%D9%89/a.mp3"
        );
    }
}
