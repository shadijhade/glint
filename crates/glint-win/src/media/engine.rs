//! Media Foundation's media engine (`IMFMediaEngine`) in frame-server mode, which plays a file and copies its pictures
//! out through a Direct3D 11 texture.
//!
//! Media Foundation wants the multithreaded apartment, its callbacks arrive on its own threads, and
//! `TransferVideoFrame` waits for the GPU. So the engine and every COM object around it live on the one thread that
//! calls [`Inbox::play`], and the [`Remote`] from [`channel`] sends that thread commands from any other. Dropping the
//! remote stops the engine, which pauses and shuts down first, so a closed preview never goes on playing.
//!
//! Windows has no decoder for the sound of many videos: none for DTS, and none for AC-3 on a new PC. The [`Listener`]
//! can have a [`Decoder`] for it. The video is opened again then, with the sound that comes from there.

mod decoded;
mod error;
mod gpu;
mod joined;
mod notify;
mod session;

pub use decoded::Decoder;
pub use error::{EngineError, MediaError};

use crate::error::CallError;
use crate::media::{self, Startup};
use session::Session;
use std::path::Path;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

/// Whether anything plays now, in any of this process's sessions. A sound goes on behind a window that is hidden or
/// minimized, where nothing is drawn for it.
#[must_use]
pub fn plays() -> bool {
    session::plays()
}

/// Video, or sound alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Pictures and sound.
    Video,
    /// Sound only: the engine makes no frames.
    Audio,
}

/// What the engine is asked to do. Asking never waits.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    /// `play()`.
    Play,
    /// `pause()`.
    Pause,
    /// Go to a time from the start.
    Seek(Duration),
    /// `volume`, 0 to 1.
    Volume(f64),
    /// `muted`.
    Muted(bool),
    /// How fast it plays (1 is normal speed).
    Rate(f64),
    /// The biggest box, in pixels, a picture is wanted in: the engine scales to it on the GPU, so what is copied out
    /// grows with the box, not with the video.
    Frame {
        /// Width in pixels.
        width: u32,
        /// Height in pixels.
        height: u32,
    },
    /// Ask the listener for a [`Decoder`] once more, when it had none for the video's sound. The video goes on where it
    /// is, with its sound if there is one now.
    TrySound,
}

/// What there is to hear of a file.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sound {
    /// It has no sound.
    #[default]
    None,
    /// Its sound plays.
    Plays,
    /// It has a sound that nothing here decodes. A video plays without it.
    Unplayable,
    /// Windows has no device to play a sound on. A video plays without it.
    NoDevice,
}

/// What the engine learned about the file once it could read its start (`loadedmetadata`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Facts {
    /// How long it plays; `None` when it isn't known (a stream).
    pub duration: Option<Duration>,
    /// The video's width in pixels, 0 for sound.
    pub width: u32,
    /// The video's height in pixels.
    pub height: u32,
    /// There is a picture to show.
    pub has_video: bool,
    /// What there is to hear.
    pub sound: Sound,
}

/// A picture of the video, scaled to the box asked for: `width` × `height` pixels of BGRA, row after row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    width: u32,
    height: u32,
    bgra: Vec<u8>,
}

impl Frame {
    /// Its width in pixels.
    #[must_use]
    pub fn width(&self) -> u32 {
        self.width
    }

    /// Its height in pixels.
    #[must_use]
    pub fn height(&self) -> u32 {
        self.height
    }

    /// Its pixels: four bytes each, blue, green, red and alpha.
    #[must_use]
    pub fn into_bgra(self) -> Vec<u8> {
        self.bgra
    }
}

/// What the engine says, in order.
#[derive(Debug)]
pub enum Event {
    /// No Direct3D device could be made for a video's pictures, so it plays as sound alone, and [`Event::Loaded`]
    /// says it has no video.
    NoDevice(CallError),
    /// The sound that the listener's [`Decoder`] gives couldn't be played, so the video plays without, and
    /// [`Event::Loaded`] says so.
    NoSound(EngineError),
    /// The file is open: its length and shape (`loadedmetadata`, `durationchange`).
    Loaded(Facts),
    /// Where it is, from the start (`timeupdate`; sent about twenty times a second while it plays, and at once
    /// after a seek).
    Time(Duration),
    /// It plays, or it stopped (`playing`, `pause`).
    Playing(bool),
    /// It reached the end (`ended`).
    Ended,
    /// It is waiting for data (`waiting`), or has it again.
    Waiting(bool),
    /// A new picture.
    Frame(Frame),
    /// It can't be played (`error`), or the engine couldn't be set up for it.
    Failed(EngineError),
}

/// What hears the engine, on the thread that plays.
pub trait Listener {
    /// One event, in the order the engine says them.
    fn heard(&self, event: Event);

    /// Whether nothing listens anymore, which stops the engine.
    fn is_closed(&self) -> bool;

    /// What decodes the video's sound, asked for once Windows couldn't. The video waits for the answer. Without one it
    /// plays without sound.
    fn decoder(&self) -> Option<Box<dyn Decoder>> {
        None
    }
}

/// What the engine's thread is sent: a command from the remote, or a callback from Media Foundation.
enum Msg {
    Command(Command),
    /// `IMFMediaEngineNotify::EventNotify`: the event and its two parameters (an error's code and `HRESULT`).
    Notify {
        /// Which of the session's engines says it, from 0.
        engine: u32,
        event: u32,
        param1: usize,
        param2: u32,
    },
    Close,
}

/// A new engine's two ends: the remote that commands it, and the inbox it plays from.
#[must_use]
pub fn channel() -> (Remote, Inbox) {
    let (commands, messages) = mpsc::channel();
    let callbacks = commands.clone();
    (Remote { commands }, Inbox { messages, callbacks })
}

/// Sends the engine commands, from any thread. Dropping it stops the engine, and with it the sound.
#[derive(Debug)]
pub struct Remote {
    commands: Sender<Msg>,
}

impl Remote {
    /// Sends `command`. Never waits, and a command for an engine that has stopped goes nowhere.
    pub fn send(&self, command: Command) {
        let _ = self.commands.send(Msg::Command(command));
    }
}

impl Drop for Remote {
    fn drop(&mut self) {
        let _ = self.commands.send(Msg::Close);
    }
}

/// The engine's end of a [`channel`], which [`Inbox::play`] serves.
#[derive(Debug)]
pub struct Inbox {
    messages: Receiver<Msg>,
    /// What Media Foundation's callbacks are posted with, next to the remote's commands.
    callbacks: Sender<Msg>,
}

impl Inbox {
    /// Plays `path` on the calling thread until the remote is dropped or `listener` closes: the apartment, Media
    /// Foundation, the engine, and all of it taken down again. Whether Windows can play the file comes as an event
    /// ([`Event::Loaded`] or [`Event::Failed`]).
    pub fn play(self, path: &Path, kind: Kind, listener: &dyn Listener) {
        let Inbox { messages, callbacks } = self;
        crate::com::mta();
        match media::start(Startup::Full) {
            Ok(_running) => {
                // SAFETY: Media Foundation is started on this thread alone until `_running` is dropped, and every
                // object made in between is dropped (the session's `Drop` shuts the engine down) before that.
                match unsafe { Session::open(path, kind, callbacks, listener) } {
                    Ok(mut session) => session.run(&messages),
                    Err(error) => listener.heard(Event::Failed(error.into())),
                }
            }
            Err(error) => listener.heard(Event::Failed(error.into())),
        }
    }
}

/// A batch of messages with what a later message makes pointless dropped: of several seeks only the last matters
/// (a drag on the seek bar sends many), likewise the box, the volume and the speed. The order of the rest is kept.
fn coalesce(batch: Vec<Msg>) -> Vec<Msg> {
    let same = |a: &Msg, b: &Msg| match (a, b) {
        (Msg::Command(a), Msg::Command(b)) => {
            std::mem::discriminant(a) == std::mem::discriminant(b)
                && matches!(
                    a,
                    Command::Seek(_) | Command::Frame { .. } | Command::Volume(_) | Command::Rate(_)
                )
        }
        _ => false,
    };
    let keep: Vec<bool> = (0..batch.len())
        .map(|i| !batch[i + 1..].iter().any(|later| same(&batch[i], later)))
        .collect();
    batch
        .into_iter()
        .zip(keep)
        .filter_map(|(msg, keep)| keep.then_some(msg))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    use std::io::{self, Read};
    use std::path::PathBuf;
    use std::sync::{Arc, Mutex};
    use std::thread::JoinHandle;
    use std::time::Instant;
    use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;

    fn commands(batch: Vec<Msg>) -> Vec<Command> {
        coalesce(batch)
            .into_iter()
            .filter_map(|msg| match msg {
                Msg::Command(command) => Some(command),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_drag_of_seeks_is_one_seek_and_the_order_of_the_rest_is_kept() {
        let second = Duration::from_secs;
        let batch = vec![
            Msg::Command(Command::Seek(second(1))),
            Msg::Command(Command::Play),
            Msg::Command(Command::Seek(second(2))),
            Msg::Command(Command::Volume(0.5)),
            Msg::Command(Command::Seek(second(3))),
            Msg::Command(Command::Volume(0.2)),
            Msg::Command(Command::Pause),
        ];
        assert_eq!(
            commands(batch),
            [
                Command::Play,
                Command::Seek(second(3)),
                Command::Volume(0.2),
                Command::Pause
            ]
        );
    }

    #[test]
    fn notifications_and_closing_are_never_dropped() {
        let notify = || Msg::Notify {
            engine: 0,
            event: 1,
            param1: 0,
            param2: 0,
        };
        let batch = vec![notify(), notify(), Msg::Close];
        assert_eq!(coalesce(batch).len(), 3);
    }

    /// Hands what the engine says to the test's thread.
    struct Heard {
        events: Sender<Event>,
        decoder: Arc<Mutex<Option<Humming>>>,
    }

    impl Listener for Heard {
        fn heard(&self, event: Event) {
            let _ = self.events.send(event);
        }

        fn is_closed(&self) -> bool {
            false
        }

        fn decoder(&self) -> Option<Box<dyn Decoder>> {
            let decoder = self.decoder.lock().expect("no test panics with it").clone()?;
            Some(Box::new(decoder))
        }
    }

    /// What a decoder in the tests gives.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Gives {
        /// One and the same sound.
        AHum,
        Nothing,
        /// A beginning, and an error after that.
        AnError,
    }

    /// A decoder for a video of four seconds, which tells where it is asked to begin.
    #[derive(Clone)]
    struct Humming {
        gives: Gives,
        asked: Sender<Duration>,
    }

    impl Decoder for Humming {
        fn length(&self) -> Duration {
            Duration::from_secs(4)
        }

        fn decode(&self, at: Duration, _: u32) -> io::Result<Box<dyn Read + Send>> {
            let _ = self.asked.send(at);
            Ok(match self.gives {
                Gives::AHum => Box::new(io::repeat(1)),
                Gives::Nothing => Box::new(io::empty()),
                Gives::AnError => Box::new(io::repeat(1).take(400).chain(Broken)),
            })
        }
    }

    struct Broken;

    impl Read for Broken {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            Err(io::Error::other("it broke"))
        }
    }

    /// Plays `path` on a thread of its own, as a caller does: the remote, what the engine says, and the thread.
    fn play(path: &Path, kind: Kind) -> (Remote, Receiver<Event>, JoinHandle<()>) {
        play_with(path, kind, &Arc::default())
    }

    fn play_with(
        path: &Path,
        kind: Kind,
        decoder: &Arc<Mutex<Option<Humming>>>,
    ) -> (Remote, Receiver<Event>, JoinHandle<()>) {
        let (remote, inbox) = channel();
        let (events, heard) = mpsc::channel();
        let (path, decoder) = (path.to_path_buf(), decoder.clone());
        let thread = std::thread::spawn(move || inbox.play(&path, kind, &Heard { events, decoder }));
        (remote, heard, thread)
    }

    /// A video of four seconds, made in a new folder `name`, whose two sounds Windows has no decoder for (DTS). `None`
    /// without FFmpeg.
    fn filmed_with_dts(name: &str) -> Option<(PathBuf, PathBuf)> {
        let (picture, sound) = ("testsrc=duration=4:size=320x240:rate=30", "sine=duration=4");
        let inputs = ["-f", "lavfi", "-i", picture, "-f", "lavfi", "-i", sound];
        let codecs = ["-pix_fmt", "yuv420p", "-c:v", "libx264", "-c:a", "dca", "-strict", "-2"];
        let args = [&inputs[..], &["-map", "0", "-map", "1", "-map", "1"], &codecs].concat();
        filmed(name, "two DTS sounds.mkv", &args)
    }

    /// A video made by the user's FFmpeg from `args` in a new folder `name`. `None` without FFmpeg.
    fn filmed(name: &str, file: &str, args: &[&str]) -> Option<(PathBuf, PathBuf)> {
        let dir = std::env::temp_dir().join(format!("{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a temp folder");
        let video = dir.join(file);
        let made = std::process::Command::new("ffmpeg")
            .args(["-y", "-v", "error"])
            .args(args)
            .arg(&video)
            .status();
        if made.is_ok_and(|status| status.success()) {
            return Some((dir, video));
        }
        eprintln!("no FFmpeg to make a test video: skipped");
        let _ = std::fs::remove_dir_all(&dir);
        None
    }

    /// Waits for an event that `pick` takes, up to `seconds`.
    fn wait_for<T>(events: &Receiver<Event>, seconds: u64, mut pick: impl FnMut(&Event) -> Option<T>) -> Option<T> {
        let until = Instant::now() + Duration::from_secs(seconds);
        while let Some(left) = until.checked_duration_since(Instant::now()) {
            let event = events.recv_timeout(left).ok()?;
            if let Some(found) = pick(&event) {
                return Some(found);
            }
        }
        None
    }

    /// How many seconds a wait takes before it is taken for a hang: a loaded PC (GitHub's, with every core at a test) took
    /// more than ten to start Media Foundation.
    const HANGS: u64 = 60;

    /// Waits for `thread` to end.
    fn ended(thread: &JoinHandle<()>) -> bool {
        let until = Instant::now() + Duration::from_secs(HANGS);
        while !thread.is_finished() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(20));
        }
        thread.is_finished()
    }

    /// A file that isn't there fails as Media Foundation opens it, with Windows' error, and the thread ends.
    #[test]
    fn a_missing_file_fails_naming_the_call_that_failed() {
        let missing = std::env::temp_dir().join("glint-engine-test-no-such-file.mp3");
        let (_remote, events, thread) = play(&missing, Kind::Audio);
        let heard = events
            .recv_timeout(Duration::from_secs(HANGS))
            .expect("the engine says why");
        let Event::Failed(EngineError::Call(error)) = heard else {
            panic!("expected a failed call, heard {heard:?}");
        };
        assert_eq!(error.call(), "MFCreateFile");
        assert_eq!(error.code(), ERROR_FILE_NOT_FOUND.to_hresult());
        assert!(ended(&thread), "the engine's thread ends");
    }

    /// A file the engine can open but not read says why, rather than leaving the player waiting.
    #[test]
    fn a_file_the_engine_cannot_read_says_why_and_its_thread_ends() {
        let dir = std::env::temp_dir().join(format!("glint-engine-test-bad-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a temp folder");
        let bad = dir.join("not really.mp3");
        std::fs::write(&bad, [0u8; 1024]).expect("a file");
        let (remote, events, thread) = play(&bad, Kind::Audio);
        let heard = wait_for(&events, HANGS, |event| match event {
            // The engine's own error event, not a call that failed before the engine existed.
            Event::Failed(EngineError::Stopped { .. }) => Some(true),
            // A Windows without the media engine fails before it exists: nothing to prove there.
            Event::Failed(EngineError::Call(_)) => Some(false),
            _ => None,
        });
        drop(remote);
        let ended = ended(&thread);
        let _ = std::fs::remove_dir_all(&dir);
        assert!(heard.is_some(), "the engine answers");
        if heard == Some(false) {
            return;
        }
        assert!(ended, "the engine's thread ends");
    }

    /// Windows' own sample sound plays for a second through the real engine, and its time moves.
    #[test]
    #[ignore = "plays a sound through the real media engine (muted); needs Windows' Media folder"]
    fn a_real_wav_plays_and_its_time_moves() {
        let media = crate::shell::KnownFolder::Windows
            .path()
            .expect("the Windows folder")
            .join("Media");
        let Some(path) = std::fs::read_dir(media).ok().and_then(|dir| {
            dir.flatten()
                .map(|e| e.path())
                .find(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("wav")))
        }) else {
            return;
        };
        let (remote, events, thread) = play(&path, Kind::Audio);
        // Asked before the file is open, as Quick Look asks: it plays once it can. Muted: the test must not be heard.
        remote.send(Command::Muted(true));
        remote.send(Command::Play);
        let facts = wait_for(&events, 10, |e| match e {
            Event::Loaded(facts) if facts.duration.is_some() => Some(*facts),
            Event::Failed(why) => panic!("the engine failed: {why:?}"),
            _ => None,
        })
        .expect("the sound loads");
        assert!(facts.sound == Sound::Plays && !facts.has_video, "{facts:?}");
        assert!(wait_for(&events, 5, |e| matches!(e, Event::Playing(true)).then_some(())).is_some());
        assert!(plays(), "what plays is known of while it does");
        std::thread::sleep(Duration::from_millis(1000));
        let mut last = Duration::ZERO;
        while let Ok(event) = events.try_recv() {
            if let Event::Time(at) = event {
                last = at;
            }
        }
        assert!(last > Duration::from_millis(300), "the time moved to {last:?}");
        // A seek is told as the time it went to.
        remote.send(Command::Pause);
        remote.send(Command::Seek(Duration::ZERO));
        let back = wait_for(&events, 5, |e| match e {
            Event::Time(at) if *at < Duration::from_millis(200) => Some(*at),
            _ => None,
        });
        assert!(back.is_some(), "the seek came back");
        drop(remote);
        assert!(ended(&thread), "the engine's thread ended with the remote");
    }

    /// A two-second video made by the user's FFmpeg (if it is there) plays through the real engine and gives
    /// pictures at the size asked for.
    #[test]
    #[ignore = "needs FFmpeg on the PATH to make a test video, and a GPU or WARP"]
    fn a_real_video_gives_pictures_of_the_size_asked_for() {
        let (picture, sound) = ("testsrc=duration=2:size=320x240:rate=30", "sine=duration=2");
        let inputs = ["-f", "lavfi", "-i", picture, "-f", "lavfi", "-i", sound];
        let codecs = ["-pix_fmt", "yuv420p", "-c:v", "libx264", "-c:a", "aac"];
        let args = [&inputs[..], &codecs].concat();
        let Some((dir, video)) = filmed("glint-player-test", "test clip.mp4", &args) else {
            return;
        };
        let (remote, events, thread) = play(&video, Kind::Video);
        let facts = wait_for(&events, 10, |e| match e {
            Event::Loaded(facts) if facts.has_video => Some(*facts),
            Event::Failed(why) => panic!("the engine failed: {why:?}"),
            _ => None,
        })
        .expect("the video loads");
        assert_eq!((facts.width, facts.height), (320, 240), "{facts:?}");
        assert!(facts.duration > Some(Duration::from_millis(1500)), "{facts:?}");
        remote.send(Command::Muted(true));
        remote.send(Command::Frame {
            width: 160,
            height: 160,
        });
        remote.send(Command::Play);
        // Pictures come as it plays; one of them (not a blank one before the first is decoded) has the test
        // pattern's colours, at the size of the box asked for.
        let colourful = wait_for(&events, 10, |e| {
            let Event::Frame(frame) = e else {
                return None;
            };
            assert_eq!(
                (frame.width(), frame.height()),
                (160, 120),
                "scaled to the box asked for"
            );
            assert_eq!(frame.bgra.len(), 160 * 120 * 4);
            let pixels = frame.bgra.as_chunks::<4>().0;
            assert!(pixels.iter().all(|p| p[3] == 255), "opaque");
            let distinct: HashSet<[u8; 4]> = pixels.iter().copied().collect();
            (distinct.len() > 8).then_some(distinct.len())
        });
        assert!(colourful.is_some(), "no picture had the test pattern's colours");
        remote.send(Command::Pause);
        drop(remote);
        assert!(ended(&thread), "the engine's thread ended with the remote");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A video whose two sounds Windows has no decoder for (DTS) plays with what the listener's decoder gives, and
    /// without sound when that fails or there is none. It begins where it was told to before it was open.
    #[test]
    #[ignore = "needs FFmpeg on the PATH to make a test video, and a GPU or WARP"]
    fn a_sound_that_windows_cannot_decode_comes_from_the_listeners_decoder() {
        let Some((dir, video)) = filmed_with_dts("glint-player-dts-test") else {
            return;
        };
        for gives in [Some(Gives::AHum), Some(Gives::Nothing), Some(Gives::AnError), None] {
            let (asked, asks) = mpsc::channel();
            let decoder = Arc::new(Mutex::new(gives.map(|gives| Humming { gives, asked })));
            let (remote, events, thread) = play_with(&video, Kind::Video, &decoder);
            drop(decoder);
            remote.send(Command::Muted(true));
            remote.send(Command::Rate(0.5));
            remote.send(Command::Seek(Duration::from_secs(1)));
            remote.send(Command::Play);
            let mut is_told = false;
            let facts = wait_for(&events, 10, |event| match event {
                Event::Loaded(facts) if facts.duration.is_some() => Some(*facts),
                Event::NoSound(_) => {
                    is_told = true;
                    None
                }
                Event::Failed(why) => panic!("the engine failed: {why:?}"),
                _ => None,
            })
            .expect("the video loads");
            let expected = if gives == Some(Gives::AHum) {
                Sound::Plays
            } else {
                Sound::Unplayable
            };
            assert_eq!((facts.sound, facts.has_video), (expected, true), "{gives:?}");
            let fails = matches!(gives, Some(Gives::Nothing | Gives::AnError));
            assert_eq!(is_told, fails, "{gives:?}");
            let from = wait_for(&events, 10, |event| match event {
                Event::Time(at) if *at > Duration::from_millis(1200) => Some(*at),
                _ => None,
            });
            assert!(
                from.is_some_and(|at| at < Duration::from_millis(1400)),
                "{gives:?} from {from:?}"
            );
            // The file is as free as any other that plays.
            let moved = video.with_extension("moved.mkv");
            std::fs::rename(&video, &moved).expect("it is renamed while it plays");
            std::fs::rename(&moved, &video).expect("and back");
            // It ends where any other does.
            remote.send(Command::Rate(2.));
            remote.send(Command::Seek(Duration::from_millis(3500)));
            let mut last = Duration::ZERO;
            let ends = wait_for(&events, 10, |event| {
                if let Event::Time(at) = event {
                    last = *at;
                }
                matches!(event, Event::Ended).then_some(())
            });
            assert!(ends.is_some(), "{gives:?} is at {last:?}");
            assert!(
                facts.duration.is_some_and(|length| last <= length),
                "{gives:?}: {last:?}"
            );
            drop(remote);
            assert!(ended(&thread), "the engine's thread ended with the remote");
            // The engine lets go of the decoder, so nothing more can come.
            let mut begins = Vec::new();
            let end = loop {
                match asks.recv_timeout(Duration::from_secs(HANGS)) {
                    Ok(at) => begins.push(at),
                    Err(end) => break end,
                }
            };
            assert_eq!(end, mpsc::RecvTimeoutError::Disconnected, "the decoder is let go of");
            // Windows reads a sound from its beginning before it goes anywhere in it.
            assert_eq!(begins.first(), gives.map(|_| &Duration::ZERO), "{gives:?}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A video that plays in silence gets its sound once the listener has a decoder for it, and goes on where it is. One
    /// that is paused, or has ended, doesn't play for that.
    #[test]
    #[ignore = "needs FFmpeg on the PATH to make a test video, and a GPU or WARP"]
    fn a_silent_video_goes_on_with_its_sound_once_there_is_a_decoder() {
        let Some((dir, video)) = filmed_with_dts("glint-player-later-test") else {
            return;
        };
        let end = Duration::from_secs(4);
        for (at, then, plays) in [
            (Duration::from_secs(1), Command::Play, true),
            (Duration::from_secs(2), Command::Pause, false),
            (end, Command::Play, false),
        ] {
            let decoder = Arc::default();
            let (remote, events, thread) = play_with(&video, Kind::Video, &decoder);
            remote.send(Command::Muted(true));
            remote.send(Command::Seek(at.min(Duration::from_millis(3700))));
            remote.send(then);
            let is_there = |event: &Event| match event {
                Event::Loaded(facts) => assert_ne!(facts.sound, Sound::Plays, "it is silent"),
                Event::Failed(why) => panic!("the engine failed: {why:?}"),
                _ => {}
            };
            let was = wait_for(&events, 10, |event| {
                is_there(event);
                match event {
                    Event::Time(now) if at < end && *now >= at => Some(*now),
                    Event::Ended => Some(end),
                    _ => None,
                }
            })
            .expect("it is where it was told to go");
            let (asked, _asks) = mpsc::channel();
            *decoder.lock().expect("no test panics with it") = Some(Humming {
                gives: Gives::AHum,
                asked,
            });
            remote.send(Command::TrySound);
            let sound = wait_for(&events, 10, |event| match event {
                Event::Loaded(facts) => (facts.sound == Sound::Plays).then_some(()),
                Event::Failed(why) => panic!("the engine failed: {why:?}"),
                _ => None,
            });
            assert!(sound.is_some(), "it has its sound now");
            let mut has_played = false;
            let now = wait_for(&events, 2, |event| match event {
                Event::Playing(true) => {
                    has_played = true;
                    None
                }
                Event::Time(now) if plays && has_played => Some(*now),
                _ => None,
            });
            assert_eq!(has_played, plays, "at {at:?}");
            assert!(!plays || now.is_some_and(|now| now >= was), "{now:?} after {was:?}");
            drop(remote);
            assert!(ended(&thread), "the engine's thread ended with the remote");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
