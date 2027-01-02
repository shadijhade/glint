//! A video the player can't play is remuxed (or, when its codec is the problem, converted) into a copy it can, for the
//! preview and Quick Look, by FFmpeg (a tool Glint installs).
//!
//! The H.264 encoder: the PC's hardware one (NVIDIA's NVENC, Intel's Quick Sync, AMD's AMF) when FFmpeg has it and
//! a test frame goes through, else x264. It's found once a session.
//!
//! A video that plays but for its sound needs no copy: FFmpeg decodes the sound while it plays ([`FfmpegSound`]).

mod sound;

pub use sound::FfmpegSound;

use crate::actions::{self, ToolError};
use crate::archive::extract;
use crate::host::async_runtime::{JoinError, spawn_blocking};
use crate::host::ipc::Channel;
use crate::{said, tools};
use glint_model::english;
use glint_model::num::nearest_f32;
use glint_model::paths::into_text;
use glint_win::files::move_no_replace;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

/// The video codecs taken to play as they are (HEVC plays only with Windows' extension, so it's left out), and the
/// sounds.
const PLAYS_VIDEO: &[&str] = &["h264", "vp8", "vp9", "av1"];
const PLAYS_AUDIO: &[&str] = &["aac", "mp3", "opus", "vorbis", "flac", "pcm_s16le", "pcm_f32le"];

/// Why a video or recording couldn't be read, or a copy that plays couldn't be made.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// ffprobe found no video or audio stream.
    #[error("{}", said(english!("FFmpeg finds no video or sound in it"), &[]))]
    NothingToPlay,
    /// `ffprobe.exe` was found but Windows couldn't start it.
    #[error("{}", said(english!("Couldn't start {name}: {error}"), &[("name", "ffprobe"), ("error", &.0.to_string())]))]
    StartFfprobe(io::Error),
    /// `ffmpeg.exe` was found but Windows couldn't start it.
    #[error("{}", said(english!("Couldn't start {name}: {error}"), &[("name", "FFmpeg"), ("error", &.0.to_string())]))]
    StartFfmpeg(io::Error),
    /// FFmpeg isn't installed or can't be found.
    #[error(transparent)]
    Tool(#[from] tools::Error),
    /// FFmpeg or ffprobe ran and failed, or FFmpeg was stopped.
    #[error(transparent)]
    Run(#[from] ToolError),
    /// A file couldn't be read or written.
    #[error(transparent)]
    Io(#[from] io::Error),
    /// The blocking task panicked or ended without an answer.
    #[error(transparent)]
    Task(#[from] JoinError),
}

/// FFmpeg, ready to run without a console window.
///
/// # Errors
///
/// When FFmpeg isn't installed.
fn ffmpeg() -> Result<Command, tools::Error> {
    tools::command("ffmpeg")
}

/// ffprobe, from beside the FFmpeg that runs (every FFmpeg build has it), else any on the PC.
///
/// # Errors
///
/// When no ffprobe is on this PC.
pub(crate) fn ffprobe() -> Result<Command, tools::Error> {
    let beside = crate::proc::locate("ffmpeg")
        .map(|(exe, _)| exe.with_file_name("ffprobe.exe"))
        .filter(|p| p.is_file());
    let exe = beside
        .or_else(|| crate::proc::locate("ffprobe").map(|(p, _)| p))
        .ok_or(tools::Error::NotInstalled("FFmpeg"))?;
    let mut command = Command::new(exe);
    crate::proc::no_window(&mut command);
    Ok(command)
}

/// What a video or recording holds.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Probe {
    /// Seconds.
    pub duration: f64,
    /// The first video stream's width in pixels. 0 for a sound.
    pub width: u32,
    /// The first video stream's height in pixels. 0 for a sound.
    pub height: u32,
    /// The first video stream's frame rate, in frames per second. 0 for a sound.
    pub fps: f64,
    /// The first video stream's codec (h264, hevc…), "" for a sound.
    pub video: String,
    /// The first sound stream's codec, "" for none.
    pub audio: String,
    /// How many channels the first sound stream has. 0 for none.
    pub channels: u32,
    /// The container, as ffprobe names it (mov,mp4,m4a…).
    pub container: String,
    /// Bits a second, all streams.
    pub bitrate: u64,
    /// Whether it's taken to play as it is.
    pub playable: bool,
}

/// What ffprobe says of the file at `path`.
///
/// # Errors
///
/// When ffprobe isn't installed or can't be started, or it fails (its message says why).
pub fn probe(path: &Path) -> Result<Probe, Error> {
    let said = ask_ffprobe(path, &["-show_format", "-show_streams"])?;
    let ext = path
        .extension()
        .and_then(OsStr::to_str)
        .map(str::to_lowercase)
        .unwrap_or_default();
    Ok(read_probe(&said, &ext))
}

/// What ffprobe says of the file at `path`, as JSON, when it is asked for `what`.
///
/// # Errors
///
/// When ffprobe isn't installed or can't be started, or it fails (its message says why).
fn ask_ffprobe(path: &Path, what: &[&str]) -> Result<String, Error> {
    let mut command = ffprobe()?;
    command
        .args(["-v", "error", "-print_format", "json"])
        .args(what)
        .arg("--")
        .arg(path);
    let done = command.output().map_err(Error::StartFfprobe)?;
    if !done.status.success() {
        let printed = String::from_utf8_lossy(&done.stderr);
        let name = "ffprobe".to_string();
        return Err(Error::Run(
            match printed.lines().map(str::trim).rfind(|line| !line.is_empty()) {
                Some(last) => ToolError::Said {
                    name,
                    words: last.to_string(),
                },
                None => ToolError::Exit {
                    name,
                    code: done.status.code().unwrap_or(-1),
                },
            },
        ));
    }
    Ok(String::from_utf8_lossy(&done.stdout).into_owned())
}

/// ffprobe's JSON, read; `ext` is the file's extension (what plays goes by the container too).
fn read_probe(json: &str, ext: &str) -> Probe {
    let value: serde_json::Value = serde_json::from_str(json).unwrap_or_default();
    let streams = value["streams"].as_array().cloned().unwrap_or_default();
    let of = |kind: &str| {
        streams
            .iter()
            .find(|s| s["codec_type"] == kind && s["disposition"]["attached_pic"] != 1)
    };
    let mut probe = Probe {
        duration: value["format"]["duration"]
            .as_str()
            .and_then(|d| d.parse().ok())
            .unwrap_or(0.0),
        container: value["format"]["format_name"].as_str().unwrap_or_default().to_string(),
        bitrate: value["format"]["bit_rate"]
            .as_str()
            .and_then(|b| b.parse().ok())
            .unwrap_or(0),
        ..Probe::default()
    };
    if let Some(v) = of("video") {
        probe.video = v["codec_name"].as_str().unwrap_or_default().to_string();
        probe.width = u32::try_from(v["width"].as_u64().unwrap_or(0)).unwrap_or(u32::MAX);
        probe.height = u32::try_from(v["height"].as_u64().unwrap_or(0)).unwrap_or(u32::MAX);
        probe.fps = v["avg_frame_rate"]
            .as_str()
            .and_then(rate)
            .or_else(|| v["r_frame_rate"].as_str().and_then(rate))
            .unwrap_or(0.0);
    }
    if let Some(a) = of("audio") {
        probe.audio = a["codec_name"].as_str().unwrap_or_default().to_string();
        probe.channels = u32::try_from(a["channels"].as_u64().unwrap_or(0)).unwrap_or(u32::MAX);
    }
    let container_ok = matches!(
        ext,
        "mp4" | "m4v" | "mov" | "webm" | "m4a" | "mp3" | "ogg" | "opus" | "wav" | "flac" | "aac" | "oga"
    );
    let video_ok = probe.video.is_empty() || PLAYS_VIDEO.contains(&probe.video.as_str());
    let audio_ok = probe.audio.is_empty() || PLAYS_AUDIO.contains(&probe.audio.as_str());
    probe.playable = container_ok && video_ok && audio_ok && !(probe.video.is_empty() && probe.audio.is_empty());
    probe
}

/// "30000/1001" as frames a second.
fn rate(text: &str) -> Option<f64> {
    let (n, d) = text.split_once('/')?;
    let (n, d): (f64, f64) = (n.parse().ok()?, d.parse().ok()?);
    (d > 0.0 && n > 0.0).then_some(n / d)
}

/// What [`h264_encoder`] found, kept because the PC's encoders don't change while the app runs.
static H264: Mutex<Option<String>> = Mutex::new(None);

/// The H.264 encoder to convert with on this PC: the first hardware one that works, else x264.
///
/// # Errors
///
/// When FFmpeg isn't installed or can't be started to list its encoders.
fn h264_encoder() -> Result<String, Error> {
    let known = H264.lock().unwrap_or_else(PoisonError::into_inner).clone();
    if let Some(known) = known {
        return Ok(known);
    }
    let mut list = ffmpeg()?;
    list.args(["-hide_banner", "-encoders"]);
    let done = list.output().map_err(Error::StartFfmpeg)?;
    let names: Vec<String> = String::from_utf8_lossy(&done.stdout)
        .lines()
        .filter_map(|l| l.split_whitespace().nth(1).map(str::to_string))
        .collect();
    let found = ["h264_nvenc", "h264_qsv", "h264_amf"]
        .into_iter()
        .find(|c| names.iter().any(|n| n == c) && test_encoder(c))
        .unwrap_or("libx264")
        .to_string();
    *H264.lock().unwrap_or_else(PoisonError::into_inner) = Some(found.clone());
    Ok(found)
}

/// Whether a hardware encoder takes a few frames here (FFmpeg lists them whether the PC has the hardware or not).
fn test_encoder(name: &str) -> bool {
    let Ok(mut test) = ffmpeg() else { return false };
    test.args([
        "-hide_banner",
        "-loglevel",
        "error",
        "-f",
        "lavfi",
        "-i",
        "color=c=black:s=320x240:r=30:d=0.3",
        "-pix_fmt",
        pixels_for(name),
        "-c:v",
        name,
        "-frames:v",
        "5",
        "-f",
        "null",
        "-",
    ]);
    let stop = AtomicBool::new(false);
    actions::run_tool(test, name, &stop, |_| {}).is_ok()
}

/// FFmpeg with what every run gets: no prompts, quiet, progress as key=value lines on stdout.
///
/// # Errors
///
/// When FFmpeg isn't installed.
fn base() -> Result<Command, tools::Error> {
    let mut command = ffmpeg()?;
    command.args([
        "-nostdin",
        "-hide_banner",
        "-loglevel",
        "error",
        "-y",
        "-progress",
        "pipe:1",
        "-nostats",
    ]);
    Ok(command)
}

/// Runs FFmpeg until it ends or `stop` is set, turning its `out_time_us` into how far along `seconds` of output it is.
///
/// # Errors
///
/// When the tool can't be started, is stopped, or ends with an error (see [`ToolError`]).
fn run(command: Command, seconds: f64, stop: &AtomicBool, part: &(dyn Fn(f32) + Sync)) -> Result<(), ToolError> {
    actions::run_tool(command, "FFmpeg", stop, |line| {
        if let Some(us) = line
            .strip_prefix("out_time_us=")
            .and_then(|v| v.trim().parse::<f64>().ok())
            && seconds > 0.0
        {
            part(nearest_f32(us / 1e6 / seconds));
        }
    })
}

/// The pixels that the H.264 encoder `encoder` is given, whatever the video has: 8 bits for each color. Left to itself FFmpeg
/// hands on the 10 bits of an iPhone's HDR video, which the encoders of NVIDIA and AMD refuse. Windows has no decoder for such
/// H.264 either.
fn pixels_for(encoder: &str) -> &'static str {
    if encoder.ends_with("_qsv") { "nv12" } else { "yuv420p" }
}

/// The arguments of the H.264 encoder `encoder`, for a copy that is quick to make and looks as it should.
fn h264_args(encoder: &str) -> Vec<OsString> {
    let mut args: Vec<OsString> = vec!["-c:v".into(), encoder.into()];
    let rest: &[&str] = match encoder.rsplit('_').next().unwrap_or(encoder) {
        "libx264" => &["-crf", "23", "-preset", "veryfast"],
        "nvenc" => &["-rc", "vbr", "-cq", "27", "-b:v", "0", "-preset", "p5"],
        "qsv" => &["-global_quality", "27"],
        "amf" => &["-rc", "cqp", "-qp_i", "26", "-qp_p", "26"],
        _ => &[],
    };
    args.extend(rest.iter().map(OsString::from));
    args.extend(["-pix_fmt", pixels_for(encoder)].map(OsString::from));
    args
}

/// The arguments for the sound of a copy: as it is in the file when that plays, else as AAC. Windows decodes no AAC of more
/// than 6 channels (5.1).
fn sound_args(info: &Probe) -> &'static [&'static str] {
    let plays = info.audio.is_empty() || ["aac", "mp3", "opus", "flac"].contains(&info.audio.as_str());
    match (plays, info.channels) {
        (true, ..=6) => &["-c:a", "copy"],
        (false, ..=6) => &["-c:a", "aac", "-b:a", "192k"],
        _ => &["-c:a", "aac", "-b:a", "192k", "-ac", "6"],
    }
}

/// A copy of the video at `path` that plays, made once (and kept while its source is unchanged):
/// its streams remuxed into MP4 as they are when their codecs are among those taken to play, else
/// converted (H.264 and AAC, 1080p at most, quickly). What it says on the way is how far along it
/// is. Setting `stop` stops this copy, and no other.
///
/// # Errors
///
/// Any error from `playable`, or from the task that runs it.
pub async fn media_playable(path: PathBuf, on_progress: Channel<f32>, stop: Arc<AtomicBool>) -> Result<String, Error> {
    spawn_blocking(move || playable(&path, &stop, &|p| drop(on_progress.send(p)))).await?
}

/// The path of a copy of `path` the preview can play: remuxed or converted into MP4.
///
/// # Errors
///
/// When `path` can't be read or probed, has nothing to play, or FFmpeg fails or is stopped by `stop`.
fn playable(path: &Path, stop: &AtomicBool, part: &(dyn Fn(f32) + Sync)) -> Result<String, Error> {
    let meta = fs::metadata(path)?;
    let info = probe(path)?;
    if info.video.is_empty() && info.audio.is_empty() {
        return Err(Error::NothingToPlay);
    }
    let key = copy_name(path, &meta);
    let dir = copies_of(path);
    fs::create_dir_all(&dir)?;
    let audio_only = info.video.is_empty();
    let out = dir.join(format!("{key}.{}", if audio_only { "m4a" } else { "mp4" }));
    // The player takes the copy's path as text.
    if out.is_file() {
        return Ok(into_text(out));
    }
    // The folder is a cache: what is past its keep, or past the budget, goes before more is added.
    prune(&dir);
    let partial = partial_path(&dir, &key, if audio_only { "m4a" } else { "mp4" });
    let video_copies = info.video.is_empty() || PLAYS_VIDEO.contains(&info.video.as_str());
    let mut command = base()?;
    command.arg("-i").arg(path);
    if !audio_only {
        command.args(["-map", "0:v:0"]);
    }
    command.args(["-map", "0:a:0?"]);
    if video_copies {
        command.args(["-c:v", "copy"]);
    } else {
        command.args(h264_args(&h264_encoder()?));
        if info.height > 1080 {
            command.args(["-vf", "scale=-2:1080"]);
        }
    }
    command.args(sound_args(&info));
    command.args(["-movflags", "+faststart"]).arg(&partial);
    if let Err(e) = run(command, info.duration, stop, part) {
        crate::fsx::tidy(fs::remove_file(&partial));
        return Err(e.into());
    }
    finish(&partial, &out)?;
    Ok(into_text(out))
}

/// The folder that copies of `path` are made in: one for all of them, where they are kept for a while. Those of a file that
/// only a password opens go with it, so they are beside it.
fn copies_of(path: &Path) -> PathBuf {
    match path.parent() {
        Some(beside) if extract::is_protected(path) => beside.join("playable"),
        _ => crate::host::PathResolver.temp_dir().join("playable"),
    }
}

/// Counts the copies this process has started, so that each writes a partial of its own. Process-wide, because every
/// window's previews make their copies in one folder.
static COPIES: AtomicU64 = AtomicU64::new(0);

/// Where a copy is written until it's whole, under a name no other copy has, as two previews of one file (or one
/// stopped and started again) may make theirs at the same time.
fn partial_path(dir: &Path, key: &str, extension: &str) -> PathBuf {
    let copy = COPIES.fetch_add(1, Ordering::Relaxed);
    dir.join(format!("{key}.{}-{copy}.part.{extension}", std::process::id()))
}

/// Puts the whole copy `partial` at `out`. When another copy got there first, that one stays and `partial` goes.
///
/// # Errors
///
/// When Windows can't move `partial` to `out` for another reason. `partial` is deleted then too.
fn finish(partial: &Path, out: &Path) -> io::Result<()> {
    let moved = move_no_replace(partial, out);
    if moved.is_err() {
        crate::fsx::tidy(fs::remove_file(partial));
    }
    match moved {
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Ok(()),
        moved => moved,
    }
}

/// The most the playable copies may take together, and how long one is kept without being made again.
const COPIES_BUDGET: u64 = 2 << 30;
const COPIES_KEEP: std::time::Duration = std::time::Duration::from_hours(7 * 24);

/// Removes the copies in `dir` that are past their keep, then the oldest until what is left fits the budget. Only
/// whole files directly in it that end as a copy or a partial does are copies: a folder, a link or anything else is
/// left. A copy open in the player stays, as Windows refuses to delete it.
fn prune(dir: &Path) {
    prune_with(dir, COPIES_BUDGET, COPIES_KEEP);
}

/// [`prune`] with the limits given, which the test sets small so it writes no gigabytes.
fn prune_with(dir: &Path, budget: u64, keep: std::time::Duration) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut copies = Vec::new();
    let mut total = 0u64;
    for entry in entries.flatten() {
        // A link is not a file here: its type is the link's own.
        if !entry.file_type().is_ok_and(|kind| kind.is_file()) {
            continue;
        }
        let path = entry.path();
        let is_copy = path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("mp4") || ext.eq_ignore_ascii_case("m4a"));
        if !is_copy {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        // One whose date can't be read is kept: it may be a copy being written.
        let Ok(modified) = meta.modified() else {
            continue;
        };
        total = total.saturating_add(meta.len());
        copies.push((modified, meta.len(), path));
    }
    // The oldest first: those past a week, then as many as the budget needs.
    copies.sort_by_key(|(modified, size, _)| (*modified, *size));
    let now = std::time::SystemTime::now();
    for (modified, size, path) in copies {
        let past = now.duration_since(modified).is_ok_and(|age| age > keep);
        if !past && total <= budget {
            break;
        }
        // A copy open in the player can't be deleted; it stays.
        if fs::remove_file(&path).is_ok() {
            total = total.saturating_sub(size);
        }
    }
}

/// The name of `path`'s playable copy, from its path, size and date.
fn copy_name(path: &Path, meta: &fs::Metadata) -> String {
    let modified = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs());
    // Every unit of the path counts. A path that is valid Unicode hashes the same bytes as its text did, so the
    // copies made before are still found.
    let mut key = crate::fsx::lowercase(path.as_os_str());
    key.push(format!("|{}|{modified}", meta.len()));
    format!("{:x}", seahash(key.as_encoded_bytes()))
}

/// A small, stable hash for cache names.
pub(crate) fn seahash(bytes: &[u8]) -> u64 {
    // FNV-1a: enough to name cache files.
    bytes.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}

#[cfg(test)]
#[expect(clippy::disallowed_methods, reason = "tests check their own paths as text")]
mod tests {
    use super::*;
    use crate::archive::extract::Extraction;

    #[test]
    fn files_whose_names_differ_only_in_an_unpaired_surrogate_get_copies_of_their_own() {
        let dir = std::env::temp_dir().join(format!("glint-media-tools-copies-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let (first, second) = crate::testing::surrogate_twins(&dir, ".mkv");
        let name = |path: &Path| copy_name(path, &fs::metadata(path).unwrap());
        assert_ne!(name(&first), name(&second));
        // A path that is valid Unicode is named as its text was.
        let plain = dir.join("Clip.mkv");
        fs::write(&plain, "same").unwrap();
        let secs = fs::metadata(&plain)
            .unwrap()
            .modified()
            .unwrap()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let text = format!("{}|4|{secs}", plain.to_str().unwrap().to_lowercase());
        assert_eq!(name(&plain), format!("{:x}", seahash(text.as_bytes())));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_copy_of_a_password_protected_file_goes_with_it() {
        let folder = extract::new_folder(Extraction::Protected).unwrap();
        assert!(copies_of(&folder.join("film.mkv")).starts_with(&folder));
        let open = extract::new_folder(Extraction::Open).unwrap();
        assert_eq!(
            copies_of(&open.join("film.mkv")),
            copies_of(Path::new(r"C:\a\film.mkv"))
        );
        extract::remove_tree(&folder);
        extract::remove_tree(&open);
    }

    #[test]
    fn each_copy_writes_a_partial_of_its_own_and_the_first_whole_one_stays() {
        let dir = std::env::temp_dir().join(format!("glint-media-tools-partials-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let (first, second) = (partial_path(&dir, "abc", "mp4"), partial_path(&dir, "abc", "mp4"));
        assert_ne!(first, second, "two copies of one file at once");
        fs::write(&first, "first").unwrap();
        fs::write(&second, "second").unwrap();
        let out = dir.join("abc.mp4");
        finish(&first, &out).unwrap();
        // The second finds the first's copy there, keeps it and deletes its own.
        finish(&second, &out).unwrap();
        assert_eq!(fs::read_to_string(&out).unwrap(), "first");
        let left: Vec<_> = fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(left, [OsString::from("abc.mp4")]);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_copies_are_pruned_by_age_and_budget_and_nothing_else_is() {
        let dir = std::env::temp_dir().join(format!("glint-media-tools-prune-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("folder.mp4")).unwrap();
        let ago = |secs: u64| std::time::SystemTime::now() - std::time::Duration::from_secs(secs);
        let write = |name: &str, bytes: u64, secs: u64| {
            let path = dir.join(name);
            let file = fs::File::create(&path).unwrap();
            file.set_len(bytes).unwrap();
            file.set_modified(ago(secs)).unwrap();
            path
        };
        let week: u64 = 7 * 24 * 60 * 60;
        let fresh = write("fresh.mp4", 10, 0);
        let old = write("old.mp4", 10, week + 60);
        let partial = write("gone.mp4.1-2.part.mp4", 10, week + 60);
        let text = write("notes.txt", 10, week + 60);
        prune(&dir);
        assert!(fresh.exists() && text.exists() && dir.join("folder.mp4").is_dir());
        assert!(!old.exists() && !partial.exists(), "an old copy and an old partial go");
        // Over the budget: the oldest go until what is left fits. Ten bytes each, and a budget of 25: the real one is
        // 2 GiB, which no test may write.
        let older = write("big-old.mp4", 10, 60);
        let newer = write("big-new.mp4", 10, 30);
        prune_with(&dir, 25, COPIES_KEEP);
        assert!(!older.exists(), "the oldest goes");
        assert!(newer.exists() && fresh.exists(), "the budget holds the newest");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    #[ignore = "needs FFmpeg on the PATH to make a test video"]
    fn two_copies_of_one_video_at_once_both_end_with_the_copy() {
        let dir = std::env::temp_dir().join(format!("glint-media-tools-twice-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        // MPEG-4 Part 2 isn't taken to play, so the copy is a conversion, which runs long enough for both to overlap.
        let video = dir.join(format!("twice {}.mkv", std::process::id()));
        let made = Command::new("ffmpeg")
            .args([
                "-y",
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc=duration=8:size=1280x720:rate=30",
            ])
            .args(["-c:v", "mpeg4", "-q:v", "5"])
            .arg(&video)
            .status();
        assert!(made.is_ok_and(|status| status.success()), "FFmpeg made the test video");
        let stop = AtomicBool::new(false);
        let both = std::thread::scope(|scope| {
            let runs = [0; 2].map(|_| scope.spawn(|| playable(&video, &stop, &|_| {})));
            runs.map(|run| run.join().expect("the copy's thread"))
        });
        let _ = fs::remove_dir_all(&dir);
        // The copy lives in the folder every Glint shares, so it goes before anything is asserted.
        let copy = both.iter().flatten().next().map(PathBuf::from);
        let whole = copy
            .as_ref()
            .is_some_and(|copy| fs::metadata(copy).is_ok_and(|meta| meta.len() > 0));
        let partials = copy.as_ref().map_or(0, |copy| {
            let key = copy.file_stem().unwrap().to_string_lossy().into_owned();
            fs::read_dir(copy.parent().unwrap())
                .unwrap()
                .filter_map(Result::ok)
                .map(|entry| entry.file_name().to_string_lossy().into_owned())
                .filter(|name| name.starts_with(&key) && name.contains(".part."))
                .count()
        });
        if let Some(copy) = &copy {
            let _ = fs::remove_file(copy);
        }
        let [first, second] = both.map(|copy| copy.expect("a copy that plays"));
        assert_eq!(first, second);
        assert!(whole, "the copy is there");
        assert_eq!(partials, 0, "no partial is left behind");
    }

    #[test]
    #[ignore = "needs FFmpeg on the PATH to make a test video"]
    fn a_video_of_10_bits_gets_a_copy_that_windows_decodes() {
        let scratch = crate::testing::Scratch::new("media-tools-10-bits");
        // As an iPhone films in HDR.
        let video = scratch.path().join(format!("phone {}.mov", std::process::id()));
        let made = Command::new("ffmpeg")
            .args([
                "-y",
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=duration=1:size=320x180:rate=30",
            ])
            .args(["-pix_fmt", "yuv420p10le", "-c:v", "libx265", "-tag:v", "hvc1"])
            .arg(&video)
            .status();
        assert!(made.is_ok_and(|status| status.success()), "FFmpeg made the test video");
        let copy = playable(&video, &AtomicBool::new(false), &|_| {}).map(PathBuf::from);
        let seen = copy
            .as_ref()
            .ok()
            .map(|copy| crate::scrub::moment(copy, Some(0.5), || true));
        // The copy lives in the folder every Glint shares, so it goes before anything is asserted.
        if let Ok(copy) = &copy {
            let _ = fs::remove_file(copy);
        }
        copy.expect("a copy");
        let seen = seen.expect("a copy").expect("Windows decodes it").pixels;
        assert_eq!((seen.width, seen.height), (320, 180));
    }

    #[test]
    fn reads_what_ffprobe_says() {
        let json = r#"{"streams":[{"codec_type":"video","codec_name":"hevc","width":3840,"height":2160,"avg_frame_rate":"30000/1001"},{"codec_type":"audio","codec_name":"aac","channels":2},{"codec_type":"video","codec_name":"mjpeg","disposition":{"attached_pic":1}}],"format":{"duration":"62.5","format_name":"mov,mp4,m4a,3gp,3g2,mj2","bit_rate":"8000000"}}"#;
        let p = read_probe(json, "mp4");
        assert_eq!(
            (p.width, p.height, p.video.as_str(), p.audio.as_str(), p.channels),
            (3840, 2160, "hevc", "aac", 2)
        );
        assert!((p.fps - 29.97).abs() < 0.01 && (p.duration - 62.5).abs() < 1e-9);
        // HEVC needs Windows' extension: not counted as playable.
        assert!(!p.playable);
        let h264 = json.replace("hevc", "h264");
        assert!(read_probe(&h264, "mp4").playable);
        // An MKV isn't played whatever it holds.
        assert!(!read_probe(&h264, "mkv").playable);
        let song = r#"{"streams":[{"codec_type":"audio","codec_name":"mp3"}],"format":{"duration":"200"}}"#;
        assert!(read_probe(song, "mp3").playable);
    }

    #[test]
    fn picks_encoder_settings() {
        let line = |e: &str| {
            h264_args(e)
                .iter()
                .map(|a| a.to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join(" ")
        };
        assert_eq!(
            line("libx264"),
            "-c:v libx264 -crf 23 -preset veryfast -pix_fmt yuv420p"
        );
        assert_eq!(
            line("h264_nvenc"),
            "-c:v h264_nvenc -rc vbr -cq 27 -b:v 0 -preset p5 -pix_fmt yuv420p"
        );
        assert_eq!(line("h264_qsv"), "-c:v h264_qsv -global_quality 27 -pix_fmt nv12");
        assert_eq!(
            line("h264_amf"),
            "-c:v h264_amf -rc cqp -qp_i 26 -qp_p 26 -pix_fmt yuv420p"
        );
    }

    #[test]
    fn a_copy_has_a_sound_that_windows_decodes() {
        let args = |audio: &str, channels| {
            let info = Probe {
                audio: audio.into(),
                channels,
                ..Probe::default()
            };
            sound_args(&info).join(" ")
        };
        assert_eq!(args("aac", 6), "-c:a copy");
        assert_eq!(args("", 0), "-c:a copy");
        assert_eq!(args("ac3", 2), "-c:a aac -b:a 192k");
        for audio in ["aac", "truehd"] {
            assert_eq!(args(audio, 8), "-c:a aac -b:a 192k -ac 6", "{audio}");
        }
    }

    /// Why a video couldn't be read or made playable is said in the interface's language; what ffprobe printed goes
    /// in as it printed it, inside a sentence of the catalog's that names ffprobe.
    #[test]
    fn why_a_video_was_not_made_playable_is_said_in_the_interfaces_language() {
        use glint_model::i18n::{Language, speaking};
        let printed = "Invalid data found when processing input";
        let said = speaking(Language::Pseudo, || {
            [
                Error::NothingToPlay,
                Error::StartFfprobe(io::Error::from_raw_os_error(2)),
                Error::StartFfmpeg(io::Error::from_raw_os_error(2)),
                Error::Tool(tools::Error::NotInstalled("FFmpeg")),
                Error::Run(ToolError::Said {
                    name: "ffprobe".into(),
                    words: printed.into(),
                }),
            ]
            .map(|error| error.to_string())
        });
        for text in &said {
            assert!(text.starts_with('[') && text.ends_with(']'), "{text}");
        }
        assert!(said[4].contains(printed), "{}", said[4]);
    }
}
