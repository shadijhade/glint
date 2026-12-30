//! One file being played: the media engine on it, the messages it is sent, and the pictures and times polled from it.

use super::decoded::Wav;
use super::error::is_no_device;
use super::gpu::Gpu;
use super::joined::{self, Joined};
use super::notify::Notify;
use super::{Command, EngineError, Event, Facts, Frame, Kind, Listener, Msg, Sound, coalesce};
use crate::direct3d::Canvas;
use crate::error::{CallError, Named};
use crate::media;
use std::fmt::Write as _;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Media::MediaFoundation::{
    CLSID_MFMediaEngineClassFactory, IMFMediaEngine, IMFMediaEngineClassFactory, IMFMediaEngineEx,
    IMFMediaEngineExtension, IMFMediaEngineNotify, MF_ACCESSMODE_READ, MF_FILEFLAGS_NONE, MF_MEDIA_ENGINE_AUDIOONLY,
    MF_MEDIA_ENGINE_CALLBACK, MF_MEDIA_ENGINE_CONTINUE_ON_CODEC_ERROR, MF_MEDIA_ENGINE_DXGI_MANAGER,
    MF_MEDIA_ENGINE_EVENT, MF_MEDIA_ENGINE_EVENT_CANPLAY, MF_MEDIA_ENGINE_EVENT_DURATIONCHANGE,
    MF_MEDIA_ENGINE_EVENT_ENDED, MF_MEDIA_ENGINE_EVENT_ERROR, MF_MEDIA_ENGINE_EVENT_FIRSTFRAMEREADY,
    MF_MEDIA_ENGINE_EVENT_FORMATCHANGE, MF_MEDIA_ENGINE_EVENT_LOADEDDATA, MF_MEDIA_ENGINE_EVENT_LOADEDMETADATA,
    MF_MEDIA_ENGINE_EVENT_PAUSE, MF_MEDIA_ENGINE_EVENT_PLAYING, MF_MEDIA_ENGINE_EVENT_RESOURCELOST,
    MF_MEDIA_ENGINE_EVENT_SEEKED, MF_MEDIA_ENGINE_EVENT_STALLED, MF_MEDIA_ENGINE_EVENT_STREAMRENDERINGERROR,
    MF_MEDIA_ENGINE_EVENT_WAITING, MF_MEDIA_ENGINE_EXTENSION, MF_MEDIA_ENGINE_PRELOAD_AUTOMATIC,
    MF_MEDIA_ENGINE_STREAMTYPE_FAILED, MF_MEDIA_ENGINE_STREAMTYPE_FAILED_AUDIO,
    MF_MEDIA_ENGINE_STREAMTYPE_FAILED_VIDEO, MF_MEDIA_ENGINE_VIDEO_OUTPUT_FORMAT, MF_OPENMODE_FAIL_IF_NOT_EXIST,
};
use windows::core::{BSTR, HRESULT, Interface, create_instance};

/// How often the time is told while playing.
const TIME_EVERY: Duration = Duration::from_millis(50);
/// After a seek, a resize or the first frame, the engine is asked for a fresh picture for this long.
const SETTLE: Duration = Duration::from_millis(1500);

/// How long after its last picture a video is over that has played for its whole length ([`Session::is_over`]).
const STILL: Duration = Duration::from_millis(250);

/// How many sessions of this process play now ([`plays`]).
static PLAYING: AtomicUsize = AtomicUsize::new(0);

/// Whether a session plays now, anywhere in this process.
pub(super) fn plays() -> bool {
    PLAYING.load(Ordering::Relaxed) > 0
}

/// What decodes the file's sound.
#[derive(Clone, Copy, PartialEq, Eq)]
enum SoundBy {
    Windows,
    /// The listener's [`Decoder`](super::Decoder), as Windows can't.
    Decoder,
    /// Neither can.
    Nothing,
    /// Whatever could, there is no device to play it on.
    NoDevice,
}

/// One file being played.
pub(super) struct Session<'a> {
    engine: IMFMediaEngine,
    path: &'a Path,
    /// What the engine's callbacks are posted with.
    callbacks: Sender<Msg>,
    listener: &'a dyn Listener,
    gpu: Option<Gpu>,
    video: bool,
    /// How many engines had the file before this one, which are not listened to any more.
    before: u32,
    sound_by: SoundBy,
    /// Where it was last, or was last told to go.
    at: Duration,
    /// How long it plays, once known.
    length: Option<Duration>,
    /// The video's size in pixels, once known.
    native: (u32, u32),
    /// The box a picture is wanted in, in pixels.
    want: (u32, u32),
    playing: bool,
    last_time: Instant,
    /// When the last new picture came.
    last_picture: Instant,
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
        path: &'a Path,
        kind: Kind,
        callbacks: Sender<Msg>,
        listener: &'a dyn Listener,
    ) -> Result<Session<'a>, CallError> {
        let video = kind == Kind::Video;
        let gpu = if video {
            // SAFETY: Media Foundation is started on this thread (this function's contract).
            match unsafe { Gpu::new() } {
                Ok(gpu) => Some(gpu),
                Err(error) => {
                    listener.heard(Event::NoDevice(error));
                    None
                }
            }
        } else {
            None
        };
        let notify = Notify {
            inbox: callbacks.clone(),
            engine: 0,
        };
        // SAFETY: Media Foundation is started on this thread (this function's contract).
        let engine = unsafe { engine_on(path, kind, gpu.as_ref(), notify, None) }?;
        Ok(Session {
            engine,
            path,
            callbacks,
            listener,
            gpu,
            video,
            before: 0,
            sound_by: SoundBy::Windows,
            at: Duration::ZERO,
            length: None,
            native: (0, 0),
            want: (0, 0),
            playing: false,
            last_time: Instant::now(),
            last_picture: Instant::now(),
            settle_until: None,
            closing: false,
        })
    }

    /// Opens the video again in another engine, with `sound` or without any. It goes on where it was, as loud and as fast
    /// as before.
    fn open_again(&mut self, sound: Option<Wav>) {
        if self.playing {
            self.set_playing(false);
            self.listener.heard(Event::Waiting(true));
        }
        self.before += 1;
        let notify = Notify {
            inbox: self.callbacks.clone(),
            engine: self.before,
        };
        // SAFETY: Media Foundation is started on this thread for as long as there is a session (`open`'s contract).
        let opened = unsafe { engine_on(self.path, Kind::Video, self.gpu.as_ref(), notify, sound) };
        let engine = match opened {
            Ok(engine) => engine,
            Err(error) => {
                self.listener.heard(Event::Failed(error.into()));
                return;
            }
        };
        // SAFETY: both engines are alive and used on this thread alone.
        unsafe {
            let rate = self.engine.GetDefaultPlaybackRate();
            let _ = engine.SetDefaultPlaybackRate(rate);
            let _ = engine.SetPlaybackRate(rate);
            let _ = engine.SetVolume(self.engine.GetVolume());
            let _ = engine.SetMuted(self.engine.GetMuted().as_bool());
            if !self.at.is_zero() {
                let _ = engine.SetCurrentTime(self.at.as_secs_f64());
            }
            // One that ended isn't paused, and would begin anew.
            if !self.engine.IsPaused().as_bool() && !self.engine.IsEnded().as_bool() {
                let _ = engine.Play();
            }
        }
        shut(&std::mem::replace(&mut self.engine, engine));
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

    /// Notes that it plays or stands still, for [`plays`] too.
    fn set_playing(&mut self, playing: bool) {
        if playing == self.playing {
            return;
        }
        self.playing = playing;
        if playing {
            PLAYING.fetch_add(1, Ordering::Relaxed);
        } else {
            PLAYING.fetch_sub(1, Ordering::Relaxed);
        }
    }

    fn handle(&mut self, msg: Msg) {
        match msg {
            Msg::Close => self.closing = true,
            Msg::Notify {
                engine,
                event,
                param1,
                param2,
            } => {
                if engine == self.before {
                    self.notified(event, param1, param2);
                }
            }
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
                    self.at = at;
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
                Command::TrySound => {
                    if self.sound_by == SoundBy::Nothing {
                        self.decode_sound();
                    }
                }
            }
        }
    }

    fn notified(&mut self, event: u32, param1: usize, param2: u32) {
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
                self.set_playing(true);
                self.listener.heard(Event::Waiting(false));
                self.listener.heard(Event::Playing(true));
            }
            MF_MEDIA_ENGINE_EVENT_PAUSE => {
                self.set_playing(false);
                self.listener.heard(Event::Playing(false));
                self.tell_time();
            }
            MF_MEDIA_ENGINE_EVENT_ENDED => {
                self.set_playing(false);
                self.listener.heard(Event::Playing(false));
                self.tell_time();
                self.listener.heard(Event::Ended);
            }
            MF_MEDIA_ENGINE_EVENT_WAITING | MF_MEDIA_ENGINE_EVENT_STALLED => self.listener.heard(Event::Waiting(true)),
            MF_MEDIA_ENGINE_EVENT_STREAMRENDERINGERROR => {
                // An `HRESULT` as the parameter's lower half.
                let hresult = u32::try_from(param1 & 0xffff_ffff).unwrap_or(0);
                self.stream_failed(MF_MEDIA_ENGINE_STREAMTYPE_FAILED(param2.cast_signed()), hresult);
            }
            MF_MEDIA_ENGINE_EVENT_ERROR => {
                let error = EngineError::stopped(param1, param2);
                if self.sound_by == SoundBy::Decoder {
                    // It may be that sound that failed. If it is the file, the next engine says so.
                    self.sound_by = SoundBy::Nothing;
                    self.listener.heard(Event::NoSound(error));
                    self.open_again(None);
                } else {
                    self.listener.heard(Event::Failed(error));
                }
            }
            MF_MEDIA_ENGINE_EVENT_RESOURCELOST => self.listener.heard(Event::Failed(EngineError::ResourceLost)),
            _ => {}
        }
    }

    /// The engine can't decode the video's pictures or its sound, and goes on without them.
    fn stream_failed(&mut self, stream: MF_MEDIA_ENGINE_STREAMTYPE_FAILED, hresult: u32) {
        match stream {
            MF_MEDIA_ENGINE_STREAMTYPE_FAILED_VIDEO => {
                self.listener.heard(Event::Failed(EngineError::no_picture(hresult)));
            }
            MF_MEDIA_ENGINE_STREAMTYPE_FAILED_AUDIO if is_no_device(HRESULT(hresult.cast_signed())) => {
                self.go_silent(SoundBy::NoDevice);
            }
            MF_MEDIA_ENGINE_STREAMTYPE_FAILED_AUDIO if self.sound_by == SoundBy::Windows => self.decode_sound(),
            MF_MEDIA_ENGINE_STREAMTYPE_FAILED_AUDIO => self.go_silent(SoundBy::Nothing),
            _ => {}
        }
    }

    /// Opens the video again with the sound that the listener's decoder gives. Without one it goes on in silence.
    fn decode_sound(&mut self) {
        if let Some(decoder) = self.listener.decoder() {
            match Wav::new(decoder) {
                Ok(sound) => {
                    self.sound_by = SoundBy::Decoder;
                    self.open_again(Some(sound));
                    return;
                }
                Err(error) => self.listener.heard(Event::NoSound(EngineError::Decoder(error))),
            }
        }
        self.go_silent(SoundBy::Nothing);
    }

    /// The video goes on without its sound, which the listener hears once the file is open.
    fn go_silent(&mut self, sound_by: SoundBy) {
        self.sound_by = sound_by;
        // SAFETY: the engine is alive and used on this thread alone.
        if unsafe { self.engine.GetReadyState() } != 0 {
            self.loaded();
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
                sound: match self.sound_by {
                    SoundBy::Nothing => Sound::Unplayable,
                    SoundBy::NoDevice => Sound::NoDevice,
                    SoundBy::Windows | SoundBy::Decoder if self.engine.HasAudio().as_bool() => Sound::Plays,
                    SoundBy::Windows | SoundBy::Decoder => Sound::None,
                },
            }
        };
        self.native = (facts.width, facts.height);
        self.length = facts.duration;
        self.listener.heard(Event::Loaded(facts));
        if facts.has_video && self.gpu.is_some() {
            self.retarget_and_show();
        }
    }

    fn tell_time(&mut self) {
        // SAFETY: the engine is alive and used on this thread alone.
        let now = unsafe { self.engine.GetCurrentTime() };
        self.last_time = Instant::now();
        self.at = as_duration(now).unwrap_or_default();
        if let Some(length) = self.length
            && self.sound_by != SoundBy::Windows
        {
            // This clock may run on after the end.
            self.at = self.at.min(length);
        }
        self.listener.heard(Event::Time(self.at));
    }

    /// Once a poll: the time, the next picture.
    fn tick(&mut self) {
        if self.playing && self.last_time.elapsed() >= TIME_EVERY {
            self.tell_time();
        }
        if self.video && (self.playing || self.settling()) {
            self.show(false);
        }
        if self.playing && self.is_over() {
            // SAFETY: the engine is alive and used on this thread alone.
            let _ = unsafe { self.engine.Pause() };
            self.set_playing(false);
            self.listener.heard(Event::Playing(false));
            self.listener.heard(Event::Ended);
        }
    }

    /// Whether the video came to its end and the engine won't say so: it waits for the end of a sound that it can't play,
    /// too. The length that a file gives can be too short, so its pictures have to have stopped as well.
    fn is_over(&self) -> bool {
        self.sound_by != SoundBy::Windows && self.length == Some(self.at) && self.last_picture.elapsed() >= STILL
    }

    /// Makes the texture the size a picture is wanted at, and shows the current frame in it.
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
        if gpu.resize(size) {
            self.settle();
            self.show(true);
        }
    }

    /// Reads the engine's current frame and hands it to the listener: when the engine says there is a new one, or
    /// always when `force`.
    fn show(&mut self, force: bool) {
        let Some(canvas) = self.gpu.as_ref().and_then(|gpu| gpu.canvas.as_ref()) else {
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
        if fresh {
            self.last_picture = Instant::now();
        }
        if let Some(frame) = self.read_frame(canvas) {
            if fresh {
                self.settle_until = None;
            }
            self.listener.heard(Event::Frame(frame));
        }
    }

    /// The engine's frame, scaled into `canvas`, which is of this session's device, and copied out as BGRA.
    fn read_frame(&self, canvas: &Canvas) -> Option<Frame> {
        let (width, height) = canvas.size();
        let area = RECT {
            left: 0,
            top: 0,
            right: width.cast_signed(),
            bottom: height.cast_signed(),
        };
        // SAFETY: the engine and the texture are alive, and `area` outlives the call.
        unsafe {
            self.engine
                .TransferVideoFrame(canvas.texture(), None, &raw const area, None)
        }
        .ok()?;
        let bgra = canvas.read().ok()?;
        Some(Frame { width, height, bgra })
    }
}

impl Drop for Session<'_> {
    fn drop(&mut self) {
        self.set_playing(false);
        shut(&self.engine);
    }
}

/// An engine that opens the file at `path` and shows its pictures through `gpu`. Its sound is the file's own, or `sound`
/// in its place.
///
/// # Errors
///
/// When the engine, its attributes or its source can't be set up.
///
/// # Safety
/// Media Foundation is started on this thread.
unsafe fn engine_on(
    path: &Path,
    kind: Kind,
    gpu: Option<&Gpu>,
    notify: Notify,
    sound: Option<Wav>,
) -> Result<IMFMediaEngine, CallError> {
    // SAFETY: Media Foundation is started on this thread (this function's contract); every interface is made here
    // and used on this thread.
    unsafe {
        let notify: IMFMediaEngineNotify = notify.into();
        let attributes = media::create_attributes(5)?;
        attributes
            .SetUnknown(&MF_MEDIA_ENGINE_CALLBACK, &notify)
            .named("IMFAttributes::SetUnknown")?;
        if let Some(gpu) = gpu {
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
        let flags = match kind {
            Kind::Audio => MF_MEDIA_ENGINE_AUDIOONLY.0 as u32,
            Kind::Video => {
                // The engine says then which stream it can't decode. By itself it refuses a video with one sound that it
                // can't decode, and plays one with several in silence.
                attributes
                    .SetUINT32(&MF_MEDIA_ENGINE_CONTINUE_ON_CODEC_ERROR, 1)
                    .named("IMFAttributes::SetUINT32")?;
                0
            }
        };
        let is_joined = sound.is_some();
        if let Some(sound) = sound {
            let joined: IMFMediaEngineExtension = Joined::new(path.to_path_buf(), sound).into();
            attributes
                .SetUnknown(&MF_MEDIA_ENGINE_EXTENSION, &joined)
                .named("IMFAttributes::SetUnknown")?;
        }
        let factory: IMFMediaEngineClassFactory =
            create_instance(&CLSID_MFMediaEngineClassFactory).named("CoCreateInstance")?;
        let engine = factory
            .CreateInstance(flags, &attributes)
            .named("IMFMediaEngineClassFactory::CreateInstance")?;
        engine
            .SetPreload(MF_MEDIA_ENGINE_PRELOAD_AUTOMATIC)
            .named("IMFMediaEngine::SetPreload")?;
        if is_joined {
            engine
                .SetSource(&BSTR::from(joined::ADDRESS))
                .named("IMFMediaEngine::SetSource")?;
        } else {
            let extended: IMFMediaEngineEx = engine.cast().named("IUnknown::QueryInterface")?;
            // A byte stream rather than an address: any path opens, whatever it holds (spaces, Arabic, a share).
            let stream = media::create_file(
                MF_ACCESSMODE_READ,
                MF_OPENMODE_FAIL_IF_NOT_EXIST,
                MF_FILEFLAGS_NONE,
                path,
            )?;
            extended
                .SetSourceFromByteStream(&stream, &BSTR::from(address(path)))
                .named("IMFMediaEngineEx::SetSourceFromByteStream")?;
        }
        Ok(engine)
    }
}

/// Stops `engine` and has it let go of what it plays.
fn shut(engine: &IMFMediaEngine) {
    // SAFETY: the engine is alive; pausing and shutting it down stops the sound before it is released.
    unsafe {
        let _ = engine.Pause();
        let _ = engine.Shutdown();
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

/// A time the engine gives in seconds, as a duration. `None` unless it is a positive number, and the longest duration
/// for a time past it.
fn as_duration(seconds: f64) -> Option<Duration> {
    (seconds.is_finite() && seconds > 0.).then(|| Duration::try_from_secs_f64(seconds).unwrap_or(Duration::MAX))
}

/// The address that goes with the stream of the file at `path`, for the engine to tell its type by. Windows reads a
/// broadcast's recording, and doesn't know every name that one has.
#[expect(
    clippy::disallowed_methods,
    reason = "the stream is what is read, so the address that goes with it only names it"
)]
pub(super) fn address(path: &Path) -> String {
    let mut address = file_url(&path.to_string_lossy());
    let is_recording = address
        .rsplit_once('.')
        .is_some_and(|(_, extension)| ["tp", "trp"].iter().any(|name| extension.eq_ignore_ascii_case(name)));
    if is_recording {
        address.push_str(".ts");
    }
    address
}

/// A file's path as a `file:` address (spaces and non-ASCII are escaped).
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
    fn a_time_is_a_duration_when_it_is_a_positive_number() {
        assert_eq!(as_duration(2.5), Some(Duration::from_millis(2500)));
        assert_eq!(as_duration(0.), None);
        assert_eq!(as_duration(-1.), None);
        assert_eq!(as_duration(f64::INFINITY), None);
        assert_eq!(as_duration(f64::NAN), None);
        assert_eq!(as_duration(1e30), Some(Duration::MAX));
    }

    #[test]
    fn a_recording_of_a_broadcast_has_a_name_that_windows_knows() {
        let address = |path| address(Path::new(path));
        assert_eq!(address(r"D:\TV\news.tp"), "file:///D:/TV/news.tp.ts");
        assert_eq!(address(r"D:\TV\NEWS.TRP"), "file:///D:/TV/NEWS.TRP.ts");
        assert_eq!(address(r"D:\TV.tp\news.mp4"), "file:///D:/TV.tp/news.mp4");
        assert_eq!(address(r"D:\TV\tp"), "file:///D:/TV/tp");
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
