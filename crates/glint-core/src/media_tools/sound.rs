//! The sound of a video that Windows has no decoder for (Dolby's and DTS's, most of the time). FFmpeg decodes it while the
//! video plays, so no copy is made and nothing is waited for.

use super::{Error, ask_ffprobe, ffmpeg};
use glint_model::num::nearest_f64;
use glint_win::media::engine::Decoder;
use glint_win::media::{Begins, SourceReader};
use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io::{self, Cursor, Read, Seek};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Stdio};
use std::sync::OnceLock;
use std::time::Duration;

/// The sound of a video, which FFmpeg decodes from any moment on.
#[derive(Debug)]
pub struct FfmpegSound {
    path: PathBuf,
    /// The file, open in a way that lets it be renamed and deleted meanwhile.
    file: File,
    /// Whether FFmpeg reads `file`. It opens `path` itself where it can't, as an old one, and then the file is held as long
    /// as it decodes. The first decoding tells.
    reads_file: OnceLock<bool>,
    track: Track,
    length: Duration,
}

impl FfmpegSound {
    /// The sound of the video at `path`: the one that the video says is to be played, else its first. It takes less than a
    /// tenth of a second, and nothing is decoded yet.
    ///
    /// # Errors
    ///
    /// When FFmpeg isn't installed, or finds no sound in the file or can't read it.
    pub fn of(path: &Path) -> Result<Self, Error> {
        let said = ask_ffprobe(
            path,
            &[
                "-show_entries",
                "format=format_name,start_time,duration:stream=index,codec_type,channels,start_time:\
                 stream_disposition=default,attached_pic",
            ],
        )?;
        let reader = SourceReader::open(path, None).ok();
        let begins = reader.as_ref().and_then(|reader| reader.begins().ok());
        let file = File::open(path)?;
        let size = file.metadata()?.len();
        let track = Track::read(&said, begins.unwrap_or_default(), size).ok_or(Error::NothingToPlay)?;
        let length = reader
            .and_then(|reader| reader.duration())
            .map(|units| Duration::from_nanos(units.saturating_mul(100)))
            .or(track.length)
            .ok_or(Error::NothingToPlay)?;
        Ok(Self {
            path: path.to_path_buf(),
            file,
            reads_file: OnceLock::new(),
            track,
            length,
        })
    }

    /// FFmpeg, which decodes the sound from `at` on. It is given the file, or its path.
    ///
    /// # Errors
    ///
    /// When FFmpeg isn't installed any more, or Windows can't start it.
    fn start(&self, at: Duration, rate: u32, reads_file: bool) -> io::Result<Decoding> {
        let mut command = ffmpeg().map_err(io::Error::other)?;
        if reads_file {
            // FFmpeg's place in the file is the place of this handle.
            (&self.file).rewind()?;
            command
                .args(self.track.arguments(OsStr::new("fd:"), at, rate))
                .stdin(self.file.try_clone()?);
        } else {
            command
                .args(self.track.arguments(self.path.as_os_str(), at, rate))
                .stdin(Stdio::null());
        }
        command.stdout(Stdio::piped()).stderr(Stdio::null());
        let mut ffmpeg = crate::proc::spawn_tool(&mut command)?;
        let sound = ffmpeg.stdout.take().ok_or(io::ErrorKind::BrokenPipe)?;
        Ok(Decoding { ffmpeg, sound })
    }
}

impl Decoder for FfmpegSound {
    fn length(&self) -> Duration {
        self.length
    }

    fn decode(&self, at: Duration, rate: u32) -> io::Result<Box<dyn Read + Send>> {
        if let Some(reads_file) = self.reads_file.get() {
            return Ok(Box::new(self.start(at, rate, *reads_file)?));
        }
        let mut decoding = self.start(at, rate, true)?;
        let mut first = [0; 1];
        let reads_file = decoding.read(&mut first)? == first.len();
        let reads_file = *self.reads_file.get_or_init(|| reads_file);
        if reads_file {
            return Ok(Box::new(Cursor::new(first).chain(decoding)));
        }
        drop(decoding);
        Ok(Box::new(self.start(at, rate, false)?))
    }
}

/// FFmpeg while it decodes, which ends with this.
#[derive(Debug)]
struct Decoding {
    ffmpeg: Child,
    sound: ChildStdout,
}

impl Read for Decoding {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        self.sound.read(into)
    }
}

impl Drop for Decoding {
    fn drop(&mut self) {
        // It has gone when the next one begins to read the same handle.
        let _ = self.ffmpeg.kill();
        let _ = self.ffmpeg.wait();
    }
}

/// Which of a file's streams is the sound that plays, and by which clock. The times are seconds of FFmpeg's clock.
#[derive(Clone, Debug, PartialEq)]
struct Track {
    /// The stream's number in the file.
    stream: u64,
    /// Whether it has one channel, for both sides.
    is_mono: bool,
    /// The file's beginning.
    start: f64,
    /// When Windows' clock is at 0.
    zero: f64,
    /// How long the file plays, when it says.
    length: Option<Duration>,
    /// Whether the file is so small that it is always decoded from its beginning, up to the moment that is wanted: that
    /// takes no longer than a seek, which a short file may have no place for.
    is_small: bool,
}

impl Track {
    /// What `json` of ffprobe tells, of a file of `size` bytes whose streams begin at `begins` of Windows' clock. `None`
    /// without a sound.
    fn read(json: &str, begins: Begins, size: u64) -> Option<Self> {
        let value: serde_json::Value = serde_json::from_str(json).ok()?;
        let seconds = |of: &serde_json::Value, key: &str| of[key].as_str()?.parse::<f64>().ok();
        let streams = value["streams"].as_array()?;
        let of = |kind: &'static str| {
            streams
                .iter()
                .filter(move |stream| stream["codec_type"] == kind && stream["disposition"]["attached_pic"] != 1)
        };
        let plays = of("audio")
            .find(|sound| sound["disposition"]["default"] == 1)
            .or_else(|| of("audio").next())?;
        let format = &value["format"];
        let start = seconds(format, "start_time").unwrap_or(0.0);
        // What begins at one moment of Windows' clock and at another of FFmpeg's says how far they are apart.
        let apart = |kind, begins: Option<i64>| {
            let first = of(kind)
                .filter_map(|stream| seconds(stream, "start_time"))
                .min_by(f64::total_cmp)?;
            Some(first - nearest_f64(begins?) / UNITS)
        };
        let by_sound = || apart("audio", begins.sound);
        let by_picture = || apart("video", begins.picture);
        // MP4 files say in a list of edits when each stream begins. Windows takes no notice of it, so the sounds that it
        // finds may be far from the picture, which is what this one has to go with.
        let is_mp4 = format["format_name"]
            .as_str()
            .is_some_and(|names| names.split(',').any(|name| name == "mp4"));
        let zero = if is_mp4 {
            by_picture().or_else(by_sound)
        } else {
            by_sound().or_else(by_picture)
        };
        Some(Self {
            stream: plays["index"].as_u64()?,
            is_mono: plays["channels"] == 1,
            start,
            zero: zero.unwrap_or(start),
            length: seconds(format, "duration").and_then(|length| Duration::try_from_secs_f64(length).ok()),
            is_small: size <= SMALL,
        })
    }

    /// What FFmpeg is told, to decode the sound of `input` from `at` of Windows' clock on, at `rate` samples a second.
    fn arguments(&self, input: &OsStr, at: Duration, rate: u32) -> Vec<OsString> {
        let clock = self.zero + at.as_secs_f64();
        let mut args: Vec<OsString> = ["-nostdin", "-loglevel", "error", "-copyts"].map(OsString::from).into();
        let after = clock - self.start;
        if !self.is_small && !at.is_zero() && after > 0.0 {
            args.extend(["-ss".into(), format!("{after:.6}").into()]);
        }
        args.extend(["-i".into(), input.into()]);
        args.extend(["-map".into(), format!("0:{}", self.stream).into()]);
        // Its first sample is that of `clock`: silence stands where nothing sounds, also in the middle. The channels are
        // mixed for two sides as Windows does it, as loud as they are in the file: only what is too loud then is lowered.
        let both_sides = if self.is_mono { "pan=stereo|c0=c0|c1=c0," } else { "" };
        let filter = format!(
            "asetpts=PTS-({clock:.6})/TB,aresample=async=1000:first_pts=0,{both_sides}\
             aformat=sample_fmts=dbl:sample_rates={rate}:channel_layouts=stereo,alimiter=level=0"
        );
        args.extend(["-af".into(), filter.into()]);
        args.extend(["-c:a", "pcm_s16le", "-f", "s16le", "pipe:1"].map(OsString::from));
        args
    }
}

/// The units of Windows' clock in a second.
const UNITS: f64 = 1e7;

/// The most bytes of a file that [`Track::is_small`].
const SMALL: u64 = 16 << 20;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Scratch;
    use glint_win::media::{self, Startup};
    use std::process::Command;
    use windows::Win32::Media::MediaFoundation::{
        MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE, MF_SOURCE_READER_FIRST_VIDEO_STREAM, MF_SOURCE_READERF_ENDOFSTREAM,
        MFMediaType_Video, MFVideoFormat_NV12,
    };

    /// ffprobe's JSON of a file of the kind `format` that begins at `start`, with `streams`: each one's kind, its beginning
    /// and what is said of it.
    fn said(format: &str, start: &str, streams: &[(&str, &str, &str)]) -> String {
        let streams: Vec<_> = streams
            .iter()
            .enumerate()
            .map(|(index, (kind, start, disposition))| {
                format!(
                    r#"{{"index":{index},"codec_type":"{kind}","start_time":"{start}","disposition":{{{disposition}}}}}"#
                )
            })
            .collect();
        format!(
            r#"{{"streams":[{}],"format":{{"format_name":"{format}","start_time":"{start}","duration":"90.5"}}}}"#,
            streams.join(",")
        )
    }

    /// The beginnings of the first sound and the first picture, in milliseconds of Windows' clock.
    fn begin(sound: i64, picture: i64) -> Begins {
        Begins {
            sound: Some(sound * 10_000),
            picture: Some(picture * 10_000),
        }
    }

    #[test]
    fn the_sound_that_the_video_says_is_to_be_played_is_decoded() {
        let stream = |json: &str| Track::read(json, begin(0, 0), 1).map(|track| track.stream);
        let other = ("audio", "0", r#""default":0"#);
        let own = ("audio", "0", r#""default":1"#);
        let video = ("video", "0", r#""default":1"#);
        assert_eq!(stream(&said("matroska,webm", "0", &[video, other, own])), Some(2));
        assert_eq!(
            stream(&said("mpegts", "0", &[video, other, other])),
            Some(1),
            "none: the first"
        );
        assert_eq!(stream(&said("matroska,webm", "0", &[video])), None);
        assert_eq!(stream("{}"), None);
        let track = Track::read(&said("matroska,webm", "0", &[other]), Begins::default(), 1).unwrap();
        assert_eq!((track.start, track.zero), (0.0, 0.0));
        assert_eq!(track.length, Some(Duration::from_millis(90_500)));
    }

    #[test]
    fn both_clocks_are_read_from_what_begins_at_one_moment_of_each() {
        let zero = |json: &str, begins| Track::read(json, begins, 1).unwrap().zero;
        // A recording whose clock says 5000 s when it begins.
        let recording = said("mpegts", "5000", &[("video", "5000.2", ""), ("audio", "5000", "")]);
        assert!((zero(&recording, begin(0, 200)) - 5000.0).abs() < 1e-6);
        // Windows leaves out the pictures before the first whole one, so only the sound tells.
        assert!((zero(&recording, begin(0, 900)) - 5000.0).abs() < 1e-6);
        let silent = Begins {
            sound: None,
            ..begin(0, 200)
        };
        assert!(
            (zero(&recording, silent) - 5000.0).abs() < 1e-6,
            "no sound that Windows finds"
        );
        assert!(
            (zero(&recording, Begins::default()) - 5000.0).abs() < 1e-6,
            "nothing: the file's beginning"
        );
        // A film as MP4, whose list of edits has the sound begin after the picture. For Windows both begin at once.
        let film = said(
            "mov,mp4,m4a,3gp,3g2,mj2",
            "0",
            &[
                ("video", "0", ""),
                ("audio", "0.7", ""),
                ("video", "0", r#""attached_pic":1"#),
            ],
        );
        assert!((zero(&film, begin(0, 80)) + 0.08).abs() < 1e-6);
    }

    #[test]
    fn ffmpeg_is_told_the_moment_by_its_own_clock() {
        let film = Track {
            stream: 1,
            is_mono: false,
            start: 5000.0,
            zero: 5000.2,
            length: None,
            is_small: false,
        };
        let told = |track: &Track, at| {
            let args = track.arguments(OsStr::new("fd:"), Duration::from_millis(at), 48_000);
            args.into_iter()
                .map(|arg| arg.into_string().unwrap())
                .collect::<Vec<_>>()
                .join(" ")
        };
        let all = told(&film, 0);
        assert!(
            all.contains("-copyts -i fd: -map 0:1 -af asetpts=PTS-(5000.200000)/TB,"),
            "{all}"
        );
        let later = told(&film, 61_500);
        assert!(later.contains("-copyts -ss 61.700000 -i fd: "), "{later}");
        assert!(later.contains("PTS-(5061.700000)/TB,"), "{later}");
        let small = Track {
            is_small: true,
            ..film.clone()
        };
        assert_eq!(
            told(&small, 61_500),
            later.replace("-ss 61.700000 ", ""),
            "all that comes before is dropped"
        );
        // Before the file begins, there is nothing to pass over.
        let early = Track {
            start: 0.0,
            zero: -0.08,
            ..film.clone()
        };
        let before = told(&early, 40);
        assert!(before.contains("-copyts -i fd: "), "{before}");
        assert!(before.contains("PTS-(-0.040000)/TB,"), "{before}");
        // One channel sounds on both sides, as loud as it is.
        assert!(!all.contains("pan="), "{all}");
        let mono = Track { is_mono: true, ..film };
        assert!(told(&mono, 0).contains(",pan=stereo|c0=c0|c1=c0,"));
    }

    /// Runs FFmpeg with `args`. `false` without one.
    fn makes(args: &[&str], path: &Path) -> bool {
        let mut ffmpeg = Command::new("ffmpeg");
        ffmpeg.args(["-nostdin", "-y", "-v", "error"]).args(args).arg(path);
        ffmpeg.status().is_ok_and(|status| status.success())
    }

    /// When the first white picture of the video at `path` comes, by Windows' clock.
    fn flash(path: &Path) -> f64 {
        let reader = SourceReader::open(path, None).unwrap();
        let stream = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0.cast_unsigned();
        let kind = media::create_media_type().unwrap();
        media::set_guid(&kind, &MF_MT_MAJOR_TYPE, &MFMediaType_Video).unwrap();
        media::set_guid(&kind, &MF_MT_SUBTYPE, &MFVideoFormat_NV12).unwrap();
        reader.set_media_type(stream, &kind).unwrap();
        loop {
            let (flags, sample) = reader.read_sample(stream).unwrap();
            assert_eq!(
                flags & MF_SOURCE_READERF_ENDOFSTREAM.0.cast_unsigned(),
                0,
                "no white picture"
            );
            let Some(sample) = sample else { continue };
            // The brightness in the middle of the upper half: the first two thirds of the bytes are the pixels'.
            if sample.read_bytes(|bytes| bytes[bytes.len() / 3]).unwrap() > 150 {
                return nearest_f64(sample.time().unwrap().0) / UNITS;
            }
        }
    }

    /// When the first tone comes in what `sound` decodes from `from` on.
    fn beep(sound: &FfmpegSound, from: Duration) -> f64 {
        const RATE: u32 = 48_000;
        let mut samples = Vec::new();
        sound.decode(from, RATE).unwrap().read_to_end(&mut samples).unwrap();
        let (pairs, _) = samples.as_chunks::<4>();
        let loud = pairs
            .iter()
            .position(|[low, high, ..]| i16::from_le_bytes([*low, *high]).unsigned_abs() > 3_000);
        from.as_secs_f64() + nearest_f64(loud.expect("a tone")) / f64::from(RATE)
    }

    /// Videos with a white picture and a tone at one moment, whose sound or picture begins late, in files that keep the time
    /// in different ways: the tone comes with the picture, from the beginning and after a seek.
    #[test]
    #[ignore = "needs FFmpeg on the PATH"]
    fn the_sound_is_decoded_in_step_with_the_picture_that_windows_shows() {
        glint_win::com::mta();
        let _running = media::start(Startup::Full).unwrap();
        let scratch = Scratch::new("glint-sound-in-step");
        // How late the sound and the picture begin. Both show the moment 2 s after the film's beginning.
        for (sound, picture) in [(0.0, 0.0), (0.7, 0.0), (0.0, 0.7)] {
            let (white, tone) = (2.0 - picture, 2.0 - sound);
            let white =
                format!("color=s=320x240:r=25:d=4,drawbox=c=white:t=fill:enable='between(t,{white},{white}+0.2)'");
            let tone = format!("aevalsrc='if(between(t,{tone},{tone}+0.2),0.8*sin(2*PI*1000*t),0)':s=48000:d=4");
            for (file, codec) in [
                ("film.mkv", "libx264"),
                ("film.mp4", "libx264"),
                ("film.ts", "libx264"),
                ("film.mpg", "mpeg2video"),
            ] {
                let video = scratch.path().join(file);
                let made = makes(
                    &[
                        &["-itsoffset", &picture.to_string(), "-f", "lavfi", "-i", &white][..],
                        &["-itsoffset", &sound.to_string(), "-f", "lavfi", "-i", &tone],
                        &["-c:v", codec, "-pix_fmt", "yuv420p", "-c:a", "ac3"],
                    ]
                    .concat(),
                    &video,
                );
                if !made {
                    eprintln!("no FFmpeg to make a test video: skipped");
                    return;
                }
                let decoded = FfmpegSound::of(&video).unwrap();
                let flash = flash(&video);
                for from in [0, 500, 1_000].map(Duration::from_millis) {
                    let beep = beep(&decoded, from);
                    assert!((beep - flash).abs() < 0.045, "{file} from {from:?}: {flash} and {beep}");
                }
                assert_eq!(decoded.reads_file.get(), Some(&true));
                let moved = video.with_file_name("moved");
                std::fs::rename(&video, &moved).expect("it is free");
            }
        }
    }
}
