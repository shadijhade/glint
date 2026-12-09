//! Photo, video and music details, for the preview, batch rename's {taken}, {camera}, {artist}…, the
//! Date taken sort and property filters (width:, taken:, artist:…): a picture's size, camera, lens,
//! exposure, when and where it was taken (its EXIF, through nom-exif: JPEG, HEIC, AVIF, PNG, TIFF and the
//! RAW formats; its header for the size otherwise), a video's size, date, length and place (its track's
//! metadata), a song's tags, length and cover (lofty: MP3, FLAC, M4A, Ogg, Opus, WAV, AIFF…).

use crate::host::async_runtime::{JoinError, spawn_blocking};
use chrono::{Local, NaiveDateTime, TimeZone};
use glint_model::english;
use glint_model::num::{nearest_f64, saturating_u64};
use glint_query::{Prop, Taken};
use lofty::prelude::*;
use nom_exif::{EntryValue, ExifDateTime, ExifTag, MediaKind, MediaParser, MediaSource, TrackInfoTag};
use std::collections::HashMap;
use std::ffi::OsString;
use std::fs::Metadata;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

const PICTURES: &[&str] = &[
    "jpg", "jpeg", "jpe", "jfif", "heic", "heif", "avif", "png", "tif", "tiff", "webp", "dng", "cr2", "cr3", "nef",
    "nrw", "arw", "srf", "sr2", "raf", "orf", "rw2", "pef", "iiq", "srw",
    // Without EXIF: only their size, from their header.
    "gif", "bmp", "ico", "jxl", "psd", "qoi",
];
const VIDEOS: &[&str] = &["mp4", "m4v", "mov", "3gp", "3g2", "mkv", "webm"];
const SONGS: &[&str] = &[
    "mp3", "flac", "m4a", "m4b", "ogg", "oga", "opus", "wav", "aif", "aiff", "aifc", "ape", "wv", "mpc", "spx", "aac",
];
/// A cover bigger than this isn't sent to the preview.
const MAX_COVER: usize = 1 << 20;

/// The row that says where a photo or video was taken: the preview makes it a link to the map.
// For translators: where a photo or video was taken, under its preview (a link to the map).
pub const PLACE: &str = english!("Place");

/// What's worth knowing about a photo, video or song.
#[derive(Default, Debug, Clone, PartialEq)]
pub struct MediaDetails {
    /// Label and value, in the order the preview shows them. The label is the English, which the window
    /// translates where it shows it, and tells the rows apart in any language ([`PLACE`]).
    pub rows: Vec<(&'static str, String)>,
    /// When it was taken (or recorded), as milliseconds since 1970: the local time it says.
    pub taken: Option<f64>,
    /// The camera's make and model.
    pub camera: Option<String>,
    /// A song's artist.
    pub artist: Option<String>,
    /// A song's album.
    pub album: Option<String>,
    /// A song's title.
    pub title: Option<String>,
    /// A song's track number.
    pub track: Option<u32>,
    /// Latitude and longitude, where it was taken.
    pub place: Option<[f64; 2]>,
    /// A song's cover: the picture as the file holds it (a JPEG, a PNG…).
    pub cover: Option<Vec<u8>>,
    /// A picture's or video's size in pixels, as it shows (a photo turned by its EXIF is turned here).
    pub width: Option<u32>,
    /// The height in pixels, turned the same way as `width`.
    pub height: Option<u32>,
    /// A video's or song's length, in seconds.
    pub duration: Option<f64>,
    /// The photo's EXIF turns it a quarter (orientations 5 to 8): its width and height swap.
    turned: bool,
}

/// Camera RAW files: their header is a TIFF whose first image is often a small preview, so their size
/// is the EXIF's.
const RAW: &[&str] = &[
    "dng", "cr2", "cr3", "nef", "nrw", "arw", "srf", "sr2", "raf", "orf", "rw2", "pef", "iiq", "srw",
];

/// Returns `(taken_ms, gps_lat_lon)` from a photo or video's EXIF/container metadata.
#[cfg(test)]
pub fn taken_and_place(path: &Path) -> (Option<i64>, Option<[f64; 2]>) {
    match picture_or_video(path) {
        Some(d) => (d.taken.map(glint_model::num::saturating_i64), d.place),
        None => (None, None),
    }
}

fn kind_of(path: &Path) -> Option<&'static str> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    if PICTURES.contains(&ext.as_str()) {
        Some("picture")
    } else if VIDEOS.contains(&ext.as_str()) {
        Some("video")
    } else if SONGS.contains(&ext.as_str()) {
        Some("song")
    } else {
        None
    }
}

/// A photo's, video's or song's details; None for other files, or when it says nothing.
///
/// # Errors
///
/// When the task that reads the details fails.
pub async fn media_details(path: PathBuf) -> Result<Option<MediaDetails>, JoinError> {
    spawn_blocking(move || details_kept(&path)).await
}

/// The last songs' details as read with their covers, by path, size and date: a song's preview asks twice (its
/// details, then the player its cover), and each read went through the whole file's tags again. Two at most (a
/// cover is 1 MB at most).
static RECENT_SONGS: Mutex<Vec<(SongKey, Option<MediaDetails>)>> = Mutex::new(Vec::new());

/// A song file as it is now: its path (lowercase), size and date.
type SongKey = (OsString, u64, Option<std::time::SystemTime>);

/// `path`'s key in [`RECENT_SONGS`].
fn song_key(path: &Path) -> SongKey {
    let meta = std::fs::metadata(path).ok();
    (
        crate::fsx::lowercase(path.as_os_str()),
        meta.as_ref().map_or(0, Metadata::len),
        meta.and_then(|m| m.modified().ok()),
    )
}

fn details_kept(path: &Path) -> Option<MediaDetails> {
    if kind_of(path) != Some("song") {
        return details(path, true);
    }
    let key = song_key(path);
    if let Some((_, found)) = RECENT_SONGS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .find(|(k, _)| *k == key)
    {
        return found.clone();
    }
    let found = details(path, true);
    let mut recent = RECENT_SONGS.lock().unwrap_or_else(PoisonError::into_inner);
    recent.retain(|(k, _)| k.0 != key.0);
    recent.push((key, found.clone()));
    if recent.len() > 2 {
        recent.remove(0);
    }
    found
}

/// Many files' details at once, without covers (batch rename, the Date taken sort), four at a time.
///
/// # Errors
///
/// When a task that reads the details fails.
pub async fn media_details_many(paths: Vec<PathBuf>) -> Result<Vec<Option<MediaDetails>>, JoinError> {
    spawn_blocking(move || {
        // JPEGs keep what's asked of them in their first bytes: with many, those are read all at once
        // through an I/O ring (glint_win::files::ring) and parsed from memory; a header longer than that, and every
        // other kind, is read from its file.
        let jpeg = |p: &Path| {
            p.extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("jpg") || e.eq_ignore_ascii_case("jpeg"))
        };
        let mut known: HashMap<usize, Option<MediaDetails>> = HashMap::new();
        let jpegs: Vec<usize> = (0..paths.len()).filter(|&i| jpeg(&paths[i])).collect();
        if jpegs.len() >= 16 {
            for chunk in jpegs.chunks(64) {
                let asks: Vec<glint_win::files::ring::Ask<'_>> = chunk
                    .iter()
                    .map(|&i| glint_win::files::ring::Ask {
                        path: &paths[i],
                        slices: vec![(0, HEADER_BYTES)],
                    })
                    .collect();
                let Some(got) = glint_win::files::ring::read_many(&asks) else {
                    break;
                };
                for (&i, got) in chunk.iter().zip(got) {
                    let Some(bytes) = got.and_then(|g| g.slices.into_iter().next()) else {
                        continue;
                    };
                    let whole = bytes.len() < HEADER_BYTES as usize;
                    match jpeg_details(bytes) {
                        Some(found) => {
                            known.insert(i, Some(found));
                        }
                        None if whole => {
                            known.insert(i, None);
                        }
                        None => {}
                    }
                }
            }
        }
        let rest: Vec<usize> = (0..paths.len()).filter(|i| !known.contains_key(i)).collect();
        let chunk = rest.len().div_ceil(4).max(1);
        let read: Vec<(usize, Option<MediaDetails>)> = std::thread::scope(|scope| {
            let paths = &paths;
            let parts: Vec<_> = rest
                .chunks(chunk)
                .map(|part| {
                    scope.spawn(move || part.iter().map(|&i| (i, details(&paths[i], false))).collect::<Vec<_>>())
                })
                .collect();
            parts.into_iter().flat_map(|h| h.join().unwrap_or_default()).collect()
        });
        known.extend(read);
        (0..paths.len()).map(|i| known.remove(&i).flatten()).collect()
    })
    .await
}

/// How much of a JPEG is read through the I/O ring: its EXIF (64 KB at most) and its frame header.
const HEADER_BYTES: u32 = 128 << 10;

/// A JPEG's details from its first bytes; None when they don't hold them.
fn jpeg_details(bytes: Vec<u8>) -> Option<MediaDetails> {
    let size = imagesize::blob_size(&bytes).ok();
    let mut found = picture_or_video_from(MediaSource::seekable(std::io::Cursor::new(bytes)).ok()?).unwrap_or_default();
    let size = size?;
    let (w, h) = (u32::try_from(size.width).ok(), u32::try_from(size.height).ok());
    (found.width, found.height) = if found.turned { (h, w) } else { (w, h) };
    Some(found)
}

/// [`media_details`] on the calling thread, without a song's cover: for the aware probes, which run on threads
/// of their own.
#[must_use]
pub fn details_now(path: &Path) -> Option<MediaDetails> {
    details(path, false)
}

fn details(path: &Path, cover: bool) -> Option<MediaDetails> {
    let kind = kind_of(path)?;
    let mut found = match kind {
        "song" => song(path, cover),
        "video" => picture_or_video(path),
        _ => None,
    };
    if kind == "picture" {
        // The file is opened once: its header's size read, then its EXIF from the start again (it was opened once
        // for each).
        use std::io::Seek;
        let mut reader = std::io::BufReader::new(std::fs::File::open(path).ok()?);
        let size = imagesize::reader_size(&mut reader).ok();
        found = reader
            .rewind()
            .ok()
            .and_then(|()| MediaSource::seekable(reader).ok())
            .and_then(picture_or_video_from);
        // A picture's size from its header (EXIF sizes go stale when a photo is resized), but a RAW file's
        // from its EXIF; turned as the photo shows.
        let raw = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| RAW.contains(&e.to_ascii_lowercase().as_str()));
        if let Some(size) = size.filter(|_| !raw || found.as_ref().is_none_or(|f| f.width.is_none())) {
            let found = found.get_or_insert_with(MediaDetails::default);
            let (w, h) = (u32::try_from(size.width).ok(), u32::try_from(size.height).ok());
            (found.width, found.height) = if found.turned { (h, w) } else { (w, h) };
        }
    }
    let found = found?;
    (found != MediaDetails::default()).then_some(found)
}

/// A naive date's milliseconds, read as this PC's local time (a camera writes its own clock's time).
pub(crate) fn local_ms(naive: &NaiveDateTime) -> Option<i64> {
    Local
        .from_local_datetime(naive)
        .earliest()
        .map(|t| t.timestamp_millis())
}

fn when(value: &ExifDateTime) -> (String, Option<f64>) {
    match value {
        ExifDateTime::Aware(t) => (
            format!("{} {}", t.format("%Y-%m-%d %H:%M:%S"), t.offset()),
            Some(nearest_f64(t.timestamp_millis())),
        ),
        ExifDateTime::Naive(t) => (t.format("%Y-%m-%d %H:%M:%S").to_string(), local_ms(t).map(nearest_f64)),
    }
}

fn date_of(value: &EntryValue) -> Option<(String, Option<f64>)> {
    match value {
        EntryValue::DateTime(t) => Some(when(&ExifDateTime::Aware(*t))),
        EntryValue::NaiveDateTime(t) => Some(when(&ExifDateTime::Naive(*t))),
        other => other.as_datetime().map(|d| when(&d)),
    }
}

fn text(value: Option<&EntryValue>) -> Option<String> {
    let text = value?.as_str()?.trim().trim_end_matches('\0').trim();
    (!text.is_empty()).then(|| text.to_string())
}

/// "Canon EOS R5", not "Canon Canon EOS R5": a model that names its maker goes on its own.
fn camera_name(make: Option<String>, model: Option<String>) -> Option<String> {
    match (make, model) {
        (Some(make), Some(model))
            if model
                .to_lowercase()
                .starts_with(&make.split_whitespace().next().unwrap_or("").to_lowercase()) =>
        {
            Some(model)
        }
        (Some(make), Some(model)) => Some(format!("{make} {model}")),
        (make, model) => model.or(make),
    }
}

/// An exposure as a camera says it: "1/250 s", "2.5 s".
fn exposure(seconds: f64) -> String {
    if seconds >= 0.3 {
        format!("{} s", (seconds * 10.0).round() / 10.0)
    } else {
        format!("1/{} s", (1.0 / seconds).round())
    }
}

fn picture_or_video(path: &Path) -> Option<MediaDetails> {
    picture_or_video_from(MediaSource::open(path).ok()?)
}

fn picture_or_video_from<R: std::io::Read + std::io::Seek>(source: MediaSource<R>) -> Option<MediaDetails> {
    let mut parser = MediaParser::new();
    let mut out = MediaDetails::default();
    match source.kind() {
        MediaKind::Image => picture_details(&mut parser, source, &mut out)?,
        MediaKind::Track => video_details(&mut parser, source, &mut out)?,
    }
    if let Some([lat, lon]) = out.place {
        out.rows.push((PLACE, format!("{lat:.5}, {lon:.5}")));
    }
    Some(out)
}

/// A photo's EXIF: when and with what it was taken, where, and its size.
fn picture_details<R: std::io::Read + std::io::Seek>(
    parser: &mut MediaParser,
    source: MediaSource<R>,
    out: &mut MediaDetails,
) -> Option<()> {
    let exif: nom_exif::Exif = parser.parse_exif(source).ok()?.into();
    let get = |tag| exif.get(tag);
    if let Some((shown, ms)) = [ExifTag::DateTimeOriginal, ExifTag::CreateDate]
        .into_iter()
        .find_map(|t| get(t).and_then(date_of))
    {
        out.rows.push((english!("Taken"), shown));
        out.taken = ms;
    }
    out.camera = camera_name(text(get(ExifTag::Make)), text(get(ExifTag::Model)));
    if let Some(camera) = &out.camera {
        out.rows.push((english!("Camera"), camera.clone()));
    }
    if let Some(lens) = text(get(ExifTag::LensModel)) {
        out.rows.push((english!("Lens"), lens));
    }
    let rational = |tag| {
        get(tag)
            .and_then(EntryValue::as_urational)
            .and_then(|r| r.to_f64())
            .filter(|f| *f > 0.0)
    };
    let mut settings = Vec::new();
    if let Some(t) = rational(ExifTag::ExposureTime) {
        settings.push(exposure(t));
    }
    if let Some(f) = rational(ExifTag::FNumber) {
        settings.push(format!("f/{}", (f * 10.0).round() / 10.0));
    }
    if let Some(iso) = get(ExifTag::ISOSpeedRatings)
        .and_then(EntryValue::try_as_integer)
        .filter(|i| *i > 0)
    {
        settings.push(format!("ISO {iso}"));
    }
    if let Some(mm) = rational(ExifTag::FocalLength) {
        let full = get(ExifTag::FocalLengthIn35mmFilm)
            .and_then(EntryValue::try_as_integer)
            .filter(|i| *i > 0 && (nearest_f64(*i) - mm).abs() > 1.0);
        settings.push(match full {
            Some(full) => format!("{} mm ({full} mm full-frame)", mm.round()),
            None => format!("{} mm", mm.round()),
        });
    }
    if !settings.is_empty() {
        // For translators: a photo's camera settings, under its preview: "1/250 s · f/2.8 · ISO 100".
        out.rows.push((english!("Exposure"), settings.join(" · ")));
    }
    if let Some(g) = exif.gps_info()
        && let (Some(lat), Some(lon)) = (g.latitude_decimal(), g.longitude_decimal())
        && (lat != 0.0 || lon != 0.0)
    {
        out.place = Some([lat, lon]);
    }
    // Its size as its EXIF says it (the header's is preferred, in `details`), turned as it shows.
    out.turned = get(ExifTag::Orientation)
        .and_then(EntryValue::try_as_integer)
        .is_some_and(|o| (5..=8).contains(&o));
    let pixels = |tags: [ExifTag; 2]| {
        tags.into_iter().find_map(|t| {
            get(t)
                .and_then(EntryValue::try_as_integer)
                .and_then(|n| u32::try_from(n).ok())
                .filter(|n| *n > 0)
        })
    };
    if let (Some(w), Some(h)) = (
        pixels([ExifTag::ExifImageWidth, ExifTag::ImageWidth]),
        pixels([ExifTag::ExifImageHeight, ExifTag::ImageHeight]),
    ) {
        (out.width, out.height) = if out.turned {
            (Some(h), Some(w))
        } else {
            (Some(w), Some(h))
        };
    }

    Some(())
}

/// A video's or sound's tags: when it was recorded, its length and size, and the device.
fn video_details<R: std::io::Read + std::io::Seek>(
    parser: &mut MediaParser,
    source: MediaSource<R>,
    out: &mut MediaDetails,
) -> Option<()> {
    let track = parser.parse_track(source).ok()?;
    if let Some((shown, ms)) = track.get(TrackInfoTag::CreateDate).and_then(date_of) {
        // An unset date reads as 1904 (QuickTime's zero).
        if !shown.starts_with("1904") && !shown.starts_with("1970") {
            // For translators: when a video was recorded, under its preview.
            out.rows.push((english!("Recorded"), shown));
            out.taken = ms;
        }
    }
    if let Some(ms) = track
        .get(TrackInfoTag::DurationMs)
        .and_then(EntryValue::try_as_integer)
        .filter(|ms| *ms > 0)
    {
        out.duration = Some(nearest_f64(ms) / 1000.0);
        // For translators: how long a video or song plays, under its preview: "3:07".
        out.rows.push((english!("Length"), duration(nearest_f64(ms) / 1000.0)));
    }
    let pixels = |tag| {
        track
            .get(tag)
            .and_then(EntryValue::try_as_integer)
            .and_then(|n| u32::try_from(n).ok())
            .filter(|n| *n > 0)
    };
    if let (Some(w), Some(h)) = (pixels(TrackInfoTag::Width), pixels(TrackInfoTag::Height)) {
        (out.width, out.height) = (Some(w), Some(h));
        out.rows.push((english!("Dimensions"), format!("{w} × {h}")));
    }
    out.camera = camera_name(
        text(track.get(TrackInfoTag::Make)),
        text(track.get(TrackInfoTag::Model)),
    );
    if let Some(camera) = &out.camera {
        out.rows.push((english!("Camera"), camera.clone()));
    }
    if let Some(g) = track.gps_info()
        && let (Some(lat), Some(lon)) = (g.latitude_decimal(), g.longitude_decimal())
    {
        out.place = Some([lat, lon]);
    }

    Some(())
}

/// 3:07, or 1:02:03 past an hour.
fn duration(seconds: f64) -> String {
    let s = saturating_u64(seconds.round());
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s % 3600 / 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

fn song(path: &Path, cover: bool) -> Option<MediaDetails> {
    let file = lofty::read_from_path(path).ok()?;
    let mut out = MediaDetails::default();
    let tag = file.primary_tag().or_else(|| file.first_tag());
    let clean = |s: Option<std::borrow::Cow<'_, str>>| s.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    if let Some(tag) = tag {
        out.title = clean(tag.title());
        out.artist = clean(tag.artist());
        out.album = clean(tag.album());
        out.track = tag.track();
        for (label, value) in [(english!("Title"), &out.title), (english!("Artist"), &out.artist)] {
            if let Some(value) = value {
                out.rows.push((label, value.clone()));
            }
        }
        if let Some(album) = &out.album {
            let year = tag.date().map(|d| format!(" ({})", d.year)).unwrap_or_default();
            out.rows.push((english!("Album"), format!("{album}{year}")));
        }
        if let Some(n) = out.track {
            out.rows.push((
                english!("Track"),
                match tag.track_total() {
                    Some(total) => format!("{n} of {total}"),
                    None => n.to_string(),
                },
            ));
        }
        if let Some(genre) = clean(tag.genre()) {
            out.rows.push((english!("Genre"), genre));
        }
        if cover
            && let Some(picture) = tag.pictures().iter().find(|p| p.data().len() <= MAX_COVER)
            && picture
                .mime_type()
                .is_none_or(|mime| mime.as_str().starts_with("image/"))
        {
            out.cover = Some(picture.data().to_vec());
        }
    }
    let props = file.properties();
    if props.duration().as_secs_f64() > 0.0 {
        out.duration = Some(props.duration().as_secs_f64());
        out.rows
            .push((english!("Length"), duration(props.duration().as_secs_f64())));
    }
    let quality: Vec<String> = [
        props.audio_bitrate().filter(|b| *b > 0).map(|b| format!("{b} kbps")),
        props
            .sample_rate()
            .filter(|r| *r > 0)
            .map(|r| format!("{} kHz", f64::from(r) / 1000.0)),
        props.bit_depth().filter(|b| *b > 0).map(|b| format!("{b}-bit")),
        props.channels().map(|c| match c {
            1 => "mono".to_string(),
            2 => "stereo".to_string(),
            n => format!("{n} channels"),
        }),
    ]
    .into_iter()
    .flatten()
    .collect();
    if !quality.is_empty() {
        out.rows.push((english!("Quality"), quality.join(" · ")));
    }
    Some(out)
}

/// The extensions of the files that can satisfy all of `props`: photos and videos have a size, a date
/// taken and a camera; songs an artist and an album; videos and songs a length. Empty when none can.
pub(crate) fn exts_for(props: &[Prop]) -> Vec<&'static str> {
    const PICTURE: u8 = 1;
    const VIDEO: u8 = 2;
    const SONG: u8 = 4;
    let kinds = props.iter().fold(PICTURE | VIDEO | SONG, |kinds, prop| {
        kinds
            & match prop {
                Prop::Width(_) | Prop::Height(_) | Prop::Taken(_) | Prop::Camera(_) => PICTURE | VIDEO,
                Prop::Artist(_) | Prop::Album(_) => SONG,
                Prop::Duration(_) => VIDEO | SONG,
            }
    });
    [(PICTURE, PICTURES), (VIDEO, VIDEOS), (SONG, SONGS)]
        .into_iter()
        .filter(|(kind, _)| kinds & kind != 0)
        .flat_map(|(_, exts)| exts.iter().copied())
        .collect()
}

/// What property filters look at, of one version of a file.
#[derive(Default)]
struct Facts {
    width: Option<u32>,
    height: Option<u32>,
    duration: Option<f64>,
    taken: Option<f64>,
    /// Lowercase.
    camera: Option<String>,
    artist: Option<String>,
    album: Option<String>,
}

type Read = HashMap<(OsString, u64, i64), Option<Arc<Facts>>>;
/// Files read for property filters this session, by path, size and date, kept for the whole process so that a
/// search narrowed again reads none twice. Emptied past `MAX_FACTS` entries.
static FACTS: Mutex<Option<Read>> = Mutex::new(None);
const MAX_FACTS: usize = 200_000;

fn facts(path: &Path, size: u64, modified: i64) -> Option<Arc<Facts>> {
    let key = (crate::fsx::lowercase(path.as_os_str()), size, modified);
    if let Some(known) = FACTS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()
        .and_then(|cache| cache.get(&key))
    {
        return known.clone();
    }
    let lower = |s: Option<String>| s.map(|s| s.to_lowercase());
    let found = details(path, false).map(|d| {
        Arc::new(Facts {
            width: d.width,
            height: d.height,
            duration: d.duration,
            taken: d.taken,
            camera: lower(d.camera),
            artist: lower(d.artist),
            album: lower(d.album),
        })
    });
    let mut cache = FACTS.lock().unwrap_or_else(PoisonError::into_inner);
    let cache = cache.get_or_insert_with(HashMap::new);
    if cache.len() >= MAX_FACTS {
        cache.clear();
    }
    cache.insert(key, found.clone());
    found
}

/// Midnight of a day, here, in ms.
fn midnight(day: glint_query::Day) -> Option<f64> {
    Local
        .with_ymd_and_hms(day.year(), day.month(), day.day(), 0, 0, 0)
        .earliest()
        .map(|t| nearest_f64(t.timestamp_millis()))
}

fn holds(prop: &Prop, facts: &Facts, now: f64) -> bool {
    let text = |value: &Option<String>, wanted: &String| value.as_ref().is_some_and(|v| v.contains(wanted.as_str()));
    match prop {
        Prop::Width(range) => facts.width.is_some_and(|w| range.holds(w.into())),
        Prop::Height(range) => facts.height.is_some_and(|h| range.holds(h.into())),
        Prop::Duration(range) => facts.duration.is_some_and(|s| range.holds(saturating_u64(s))),
        Prop::Camera(wanted) => text(&facts.camera, wanted),
        Prop::Artist(wanted) => text(&facts.artist, wanted),
        Prop::Album(wanted) => text(&facts.album, wanted),
        Prop::Taken(taken) => facts.taken.is_some_and(|ms| match *taken {
            Taken::Within(secs) => ms >= now - nearest_f64(secs) * 1000.0,
            Taken::Before(secs) => ms < now - nearest_f64(secs) * 1000.0,
            Taken::Days { from, to } => {
                from.is_none_or(|day| midnight(day).is_some_and(|m| ms >= m))
                    && to.is_none_or(|day| midnight(day).is_some_and(|m| ms < m))
            }
        }),
    }
}

/// Whether a file (this version of it) says all `props` hold: read once, then from memory.
pub(crate) fn matches(path: &Path, size: u64, modified: i64, props: &[Prop]) -> bool {
    let now = nearest_f64(Local::now().timestamp_millis());
    facts(path, size, modified).is_some_and(|facts| props.iter().all(|p| holds(p, &facts, now)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{DateTime, FixedOffset};

    /// A date with its offset, as the preview says it (a fixed offset converts without the PC's zone).
    fn aware(t: DateTime<FixedOffset>) -> (String, Option<f64>) {
        when(&ExifDateTime::Aware(t))
    }

    #[test]
    fn songs_whose_names_differ_only_in_an_unpaired_surrogate_are_kept_apart() {
        let dir = std::env::temp_dir().join(format!("glint-media-songs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (first, second) = crate::testing::surrogate_twins(&dir, ".mp3");
        assert_ne!(song_key(&first), song_key(&second));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_property_filter_reads_a_picture_named_with_an_unpaired_surrogate() {
        let dir = std::env::temp_dir().join(format!("glint-media-props-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let picture = dir.join(crate::testing::name_with("a", 0xD800, "b.gif"));
        // A GIF's header, 16 by 32 pixels.
        std::fs::write(&picture, b"GIF89a\x10\x00\x20\x00\x00\x00\x00;").unwrap();
        let width = |n| {
            Prop::Width(glint_query::Range {
                min: Some(n),
                max: Some(n),
            })
        };
        assert!(matches(&picture, 14, 0, &[width(16)]));
        assert!(!matches(&picture, 14, 0, &[width(32)]));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn says_cameras_exposures_and_lengths_as_photographers_do() {
        assert_eq!(
            camera_name(Some("Canon".into()), Some("Canon EOS R5".into())).as_deref(),
            Some("Canon EOS R5")
        );
        assert_eq!(
            camera_name(Some("NIKON CORPORATION".into()), Some("NIKON Z 6".into())).as_deref(),
            Some("NIKON Z 6")
        );
        assert_eq!(
            camera_name(Some("Google".into()), Some("Pixel 8".into())).as_deref(),
            Some("Google Pixel 8")
        );
        assert_eq!(
            camera_name(None, Some("iPhone 15".into())).as_deref(),
            Some("iPhone 15")
        );
        assert_eq!(exposure(0.004), "1/250 s");
        assert_eq!(exposure(2.5), "2.5 s");
        assert_eq!(duration(187.4), "3:07");
        assert_eq!(duration(3723.0), "1:02:03");
        let t = FixedOffset::east_opt(7200)
            .unwrap()
            .with_ymd_and_hms(2026, 1, 2, 8, 30, 15)
            .unwrap();
        assert_eq!(
            aware(t),
            (
                "2026-01-02 08:30:15 +02:00".to_string(),
                Some(nearest_f64(t.timestamp_millis()))
            )
        );
        assert_eq!(kind_of(Path::new("C:\\a\\IMG_1.HEIC")), Some("picture"));
        assert_eq!(kind_of(Path::new("C:\\a\\song.flac")), Some("song"));
        assert_eq!(kind_of(Path::new("C:\\a\\notes.txt")), None);
    }

    /// A PNG of `w` × `h` with nothing in it but its header: what a picture's size is read from.
    fn png(w: u32, h: u32) -> Vec<u8> {
        let mut ihdr = Vec::new();
        ihdr.extend_from_slice(&w.to_be_bytes());
        ihdr.extend_from_slice(&h.to_be_bytes());
        ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
        let mut out = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
        out.extend_from_slice(&13u32.to_be_bytes());
        out.extend_from_slice(b"IHDR");
        out.extend_from_slice(&ihdr);
        out.extend_from_slice(&[0, 0, 0, 0]);
        out.extend_from_slice(&0u32.to_be_bytes());
        out.extend_from_slice(b"IEND");
        out.extend_from_slice(&[0, 0, 0, 0]);
        out
    }

    #[test]
    fn a_pictures_size_comes_from_one_opening_of_its_file() {
        let dir = std::env::temp_dir().join(format!("glint-media-one-open-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("wide.png");
        std::fs::write(&path, png(640, 480)).unwrap();
        let found = details(&path, false).expect("a size to say");
        assert_eq!((found.width, found.height), (Some(640), Some(480)));
        // Not a picture after all, or gone: nothing to say.
        std::fs::write(&path, b"not a picture").unwrap();
        assert_eq!(details(&path, false), None);
        assert_eq!(details(&dir.join("gone.png"), false), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn property_filters_hold_as_they_read() {
        let props = |query: &str| glint_query::parse(query).unwrap().filters.props;
        let photo = Facts {
            width: Some(4032),
            height: Some(3024),
            taken: midnight(glint_query::Day::new(2024, 6, 15).unwrap()).map(|m| m + 3_600_000.0),
            camera: Some("canon eos r5".into()),
            ..Default::default()
        };
        let song = Facts {
            duration: Some(187.4),
            artist: Some("the beatles".into()),
            album: Some("abbey road".into()),
            ..Default::default()
        };
        let now = midnight(glint_query::Day::new(2026, 10, 23).unwrap()).unwrap();
        let all = |facts: &Facts, query: &str| props(query).iter().all(|p| holds(p, facts, now));
        assert!(all(&photo, "width:>4000 height:>=3024 camera:eos"));
        assert!(!all(&photo, "width:>4032"));
        assert!(all(
            &photo,
            "taken:2024 taken:2024-06 taken:2024-06-15 taken:>2023 taken:<2025-01 taken:>1y"
        ));
        assert!(!all(&photo, "taken:2024-06-16") && !all(&photo, "taken:>2024") && !all(&photo, "taken:30d"));
        assert!(all(
            &song,
            "duration:>3m duration:<=3:07 artist:beatles album:\"abbey road\""
        ));
        assert!(!all(&song, "duration:>3:07") && !all(&song, "width:>1") && !all(&photo, "artist:"));
        assert!(all(&song, "album:"), "a word left out: any album");

        let exts = |query: &str| exts_for(&props(query));
        assert!(
            exts("width:>1920").contains(&"png")
                && exts("width:>1920").contains(&"mp4")
                && !exts("width:>1920").contains(&"mp3")
        );
        assert!(
            exts("duration:>5m").contains(&"mp3")
                && exts("duration:>5m").contains(&"mkv")
                && !exts("duration:>5m").contains(&"jpg")
        );
        assert!(exts("width:>1 artist:x").is_empty(), "nothing has both");
    }

    #[test]
    fn reads_sizes_from_headers() {
        let dir = std::env::temp_dir().join(format!("glint-media-size-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // A 3 × 2 PNG, no EXIF.
        let png = dir.join("small.png");
        let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
        bytes.extend([0, 0, 0, 3, 0, 0, 0, 2, 8, 2, 0, 0, 0]);
        bytes.extend([0; 4]);
        std::fs::write(&png, &bytes).unwrap();
        let found = details(&png, false).unwrap();
        assert_eq!((found.width, found.height), (Some(3), Some(2)));
        assert!(matches(
            &png,
            33,
            1,
            &glint_query::parse("width:3 height:<3").unwrap().filters.props
        ));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reads_nothing_from_what_isnt_media() {
        let dir = std::env::temp_dir().join(format!("glint-media-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for (name, bytes) in [
            ("broken.jpg", &b"\xFF\xD8\xFF\xE1\x00\x10Exif\x00\x00garbage"[..]),
            ("empty.mp3", &b""[..]),
            ("text.mp4", &b"not a video"[..]),
        ] {
            let path = dir.join(name);
            std::fs::write(&path, bytes).unwrap();
            assert_eq!(details(&path, true), None, "{name}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
