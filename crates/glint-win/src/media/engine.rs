//! Media Foundation's media engine (`IMFMediaEngine`) in frame-server mode, which plays a file and copies its pictures
//! out through a Direct3D 11 texture.
//!
//! Media Foundation wants the multithreaded apartment, its callbacks arrive on its own threads, and
//! `TransferVideoFrame` waits for the GPU. So the engine and every COM object around it live on the one thread that
//! calls [`Inbox::play`], and the [`Remote`] from [`channel`] sends that thread commands from any other. Dropping the
//! remote stops the engine, which pauses and shuts down first, so a closed preview never goes on playing.

mod error;
mod gpu;
mod notify;
mod session;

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
    /// There is sound.
    pub has_audio: bool,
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
}

/// What the engine's thread is sent: a command from the remote, or a callback from Media Foundation.
enum Msg {
    Command(Command),
    /// `IMFMediaEngineNotify::EventNotify`: the event and its two parameters (an error's code and `HRESULT`).
    Notify {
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
            event: 1,
            param1: 0,
            param2: 0,
        };
        let batch = vec![notify(), notify(), Msg::Close];
        assert_eq!(coalesce(batch).len(), 3);
    }

    /// Hands what the engine says to the test's thread.
    struct Heard(Sender<Event>);

    impl Listener for Heard {
        fn heard(&self, event: Event) {
            let _ = self.0.send(event);
        }

        fn is_closed(&self) -> bool {
            false
        }
    }

    /// Plays `path` on a thread of its own, as a caller does: the remote, what the engine says, and the thread.
    fn play(path: &Path, kind: Kind) -> (Remote, Receiver<Event>, JoinHandle<()>) {
        let (remote, inbox) = channel();
        let (events, heard) = mpsc::channel();
        let path = path.to_path_buf();
        let thread = std::thread::spawn(move || inbox.play(&path, kind, &Heard(events)));
        (remote, heard, thread)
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
        assert!(facts.has_audio && !facts.has_video, "{facts:?}");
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
        let dir = std::env::temp_dir().join(format!("glint-player-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a temp folder");
        let video = dir.join("test clip.mp4");
        let made = std::process::Command::new("ffmpeg")
            .args([
                "-y",
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc=duration=2:size=320x240:rate=30",
            ])
            .args([
                "-f",
                "lavfi",
                "-i",
                "sine=duration=2",
                "-pix_fmt",
                "yuv420p",
                "-c:v",
                "libx264",
                "-c:a",
                "aac",
            ])
            .arg(&video)
            .status();
        if !made.is_ok_and(|status| status.success()) {
            eprintln!("no FFmpeg to make a test video: skipped");
            let _ = std::fs::remove_dir_all(&dir);
            return;
        }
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
}
