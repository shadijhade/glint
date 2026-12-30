//! Photo, video and music details, for the preview, batch rename's {taken}, {camera}, {artist}…, the
//! Date taken sort and property filters (width:, taken:, artist:…): a picture's size, camera, lens,
//! exposure, when and where it was taken (its EXIF, through nom-exif: JPEG, HEIC, AVIF, PNG, TIFF and the
//! RAW formats; its header for the size otherwise), a video's size, frame rate, date, length and place (its track's
//! metadata; Windows says the size, the frame rate and the length of one that isn't read here), a song's tags, length and
//! cover (lofty: MP3, FLAC, M4A, Ogg, Opus, WAV, AIFF…).

use crate::host::async_runtime::{JoinError, spawn_blocking};
use chrono::{Datelike, Local, NaiveDateTime, TimeDelta, TimeZone};
use glint_model::entries::{MediaFacts, Span};
use glint_model::format::{format_frame_rate, format_number, in_order, plural};
use glint_model::i18n::{self, Separator, join};
use glint_model::num::{nearest_f64, saturating_i64, saturating_u64};
use glint_model::{english, file_types};
use glint_query::Prop;
use glint_win::shell::{Properties, PropertyKey};
use lofty::prelude::*;
use nom_exif::{EntryValue, ExifDateTime, ExifTag, MediaKind, MediaParser, MediaSource, TrackInfoTag};
use std::collections::HashMap;
use std::ffi::OsString;
use std::fs::{File, Metadata};
use std::io::{BufReader, Seek};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

mod boxes;
mod frame_rate;
mod upright;

const PICTURES: &[&str] = &[
    "jpg", "jpeg", "jpe", "jfif", "heic", "heif", "avif", "png", "tif", "tiff", "webp", "dng", "cr2", "cr3", "nef",
    "nrw", "arw", "srf", "sr2", "raf", "orf", "rw2", "pef", "iiq", "srw",
    // Without EXIF: only their size, from their header.
    "gif", "bmp", "ico", "jxl", "psd", "qoi",
];
/// The videos that are read here ([`is_read_by_windows`]).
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
    /// The time that a photo's camera had, where it was taken: this PC can be in another time zone.
    pub clock: Option<NaiveDateTime>,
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
    /// A picture's or video's size in pixels, as it shows: one that its file turns is turned here.
    pub width: Option<u32>,
    /// The height in pixels, turned the same way as `width`.
    pub height: Option<u32>,
    /// A video's or song's length, in seconds.
    pub duration: Option<f64>,
    /// How many pictures a video shows in 1,000 seconds.
    pub frame_rate: Option<u32>,
    /// The photo's EXIF (orientations 5 to 8) or the video's header turns it a quarter: its width and height swap.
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
    match video(path) {
        Some(d) => (d.taken.map(saturating_i64), d.place),
        None => (None, None),
    }
}

/// A kind of file that says something of itself, which [`media_details`] reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Medium {
    /// A picture: its size, camera, lens, exposure, date and place.
    Picture,
    /// A video: its size, frame rate, date, length and place.
    Video,
    /// A song: its tags, length and cover.
    Song,
}

/// What a file ending in `.extension`, in lowercase, is read as, or `None` when there is nothing to read of it.
#[must_use]
pub fn medium_of(extension: &str) -> Option<Medium> {
    [
        (Medium::Picture, PICTURES),
        (Medium::Video, VIDEOS),
        (Medium::Song, SONGS),
    ]
    .into_iter()
    .find_map(|(medium, extensions)| extensions.contains(&extension).then_some(medium))
}

/// Whether Windows is asked how large and how long a file ending in `.extension`, in lowercase, with so many `bytes` is, and
/// for its frame rate: a video of a kind that isn't read here.
#[must_use]
pub fn is_read_by_windows(extension: &str, bytes: u64) -> bool {
    !VIDEOS.contains(&extension) && file_types::is_video(extension, bytes)
}

/// `path`'s extension, in lowercase.
fn extension(path: &Path) -> Option<String> {
    Some(path.extension()?.to_str()?.to_ascii_lowercase())
}

fn kind_of(path: &Path) -> Option<Medium> {
    medium_of(&extension(path)?)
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
    if kind_of(path) != Some(Medium::Song) {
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
    let mut found = picture_or_video_from(MediaSource::seekable(std::io::Cursor::new(bytes)).ok()?, false, None)
        .unwrap_or_default();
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

/// [`details_now`] of a file of a kind that is read here. Of no other is it known when or where it was taken, and Windows
/// takes longer.
#[must_use]
pub fn own_details(path: &Path) -> Option<MediaDetails> {
    kind_of(path).and_then(|_| details(path, false))
}

fn details(path: &Path, cover: bool) -> Option<MediaDetails> {
    let found = match kind_of(path) {
        Some(Medium::Picture) => picture(path),
        // nom-exif passes over some MP4s, such as the ones that sites stream.
        Some(Medium::Video) => video(path).or_else(|| said_by_windows(path)),
        Some(Medium::Song) => song(path, cover),
        None => video_of_windows(path),
    };
    found.filter(|found| *found != MediaDetails::default())
}

impl MediaDetails {
    /// Keeps how long it plays, in seconds.
    fn set_length(&mut self, seconds: f64) {
        self.duration = Some(seconds);
        // For translators: how long a video or song plays, under its preview: "3:07".
        self.rows.push((english!("Length"), duration(seconds)));
    }

    /// Keeps how large a video is.
    fn set_size(&mut self, width: u32, height: u32) {
        (self.width, self.height) = (Some(width), Some(height));
        self.rows.push((english!("Dimensions"), format!("{width} × {height}")));
    }

    /// Keeps how many pictures a video shows in 1,000 seconds.
    fn set_rate(&mut self, rate: u32) {
        self.frame_rate = Some(rate);
        self.rows.push((english!("Frame rate"), format_frame_rate(rate)));
    }
}

/// What Windows says of a video of a kind that isn't read here.
fn video_of_windows(path: &Path) -> Option<MediaDetails> {
    let extension = extension(path)?;
    // Only of these names does the size tell whether it is one.
    let bytes = if file_types::is_source_or_video(&extension) {
        std::fs::metadata(path).ok()?.len()
    } else {
        0
    };
    if is_read_by_windows(&extension, bytes) {
        said_by_windows(path)
    } else {
        None
    }
}

/// How large and how long a video is, and its frame rate, as Windows says it in File Explorer too.
fn said_by_windows(path: &Path) -> Option<MediaDetails> {
    let path = path.to_owned();
    let keys = [
        PropertyKey::MEDIA_DURATION,
        PropertyKey::VIDEO_WIDTH,
        PropertyKey::VIDEO_HEIGHT,
        PropertyKey::VIDEO_RATE,
    ];
    let read = move || {
        let properties = Properties::of(&path).ok()?;
        Some(keys.map(|key| properties.u64(key).filter(|number| *number > 0)))
    };
    let [length, width, height, rate] = crate::shell::in_sta(read).ok()??;
    let mut found = MediaDetails::default();
    if let Some(length) = length {
        found.set_length(nearest_f64(length) / 1e7);
    }
    let small = |number: Option<u64>| u32::try_from(number?).ok();
    if let (Some(width), Some(height)) = (small(width), small(height)) {
        found.set_size(width, height);
    }
    if let Some(rate) = small(rate) {
        found.set_rate(rate);
    }
    Some(found)
}

/// A picture's size, and what its EXIF says of it.
fn picture(path: &Path) -> Option<MediaDetails> {
    // The file is opened once: its header's size read, then its EXIF from the start again (it was opened once
    // for each).
    let mut reader = BufReader::new(File::open(path).ok()?);
    let size = imagesize::reader_size(&mut reader).ok();
    let mut found = reader
        .rewind()
        .ok()
        .and_then(|()| MediaSource::seekable(reader).ok())
        .and_then(|source| picture_or_video_from(source, false, None));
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
    found
}

/// A naive date's milliseconds, read as this PC's local time (a camera writes its own clock's time). A time that the clocks
/// here skip, as summer time begins, is read as an hour later: a photo from abroad can have been taken then.
pub(crate) fn local_ms(naive: &NaiveDateTime) -> Option<i64> {
    let here = |naive: NaiveDateTime| Local.from_local_datetime(&naive).earliest();
    here(*naive)
        .or_else(|| here(naive.checked_add_signed(TimeDelta::hours(1))?))
        .map(|t| t.timestamp_millis())
}

/// What the clock said where it was, whether the date names the time zone or not.
fn clock(date: &ExifDateTime) -> NaiveDateTime {
    match date {
        ExifDateTime::Aware(t) => t.naive_local(),
        ExifDateTime::Naive(t) => *t,
    }
}

/// A date's milliseconds: that clock's time read as this PC's, so that the photos of one trip are in order whether the
/// camera wrote its time zone or not.
pub(crate) fn taken_ms(value: &ExifDateTime) -> Option<i64> {
    local_ms(&clock(value))
}

/// A date as the preview shows it.
fn shown(date: &ExifDateTime) -> String {
    match date {
        ExifDateTime::Aware(t) => format!("{} {}", t.format("%Y-%m-%d %H:%M:%S"), t.offset()),
        ExifDateTime::Naive(t) => t.format("%Y-%m-%d %H:%M:%S").to_string(),
    }
}

fn date_of(value: &EntryValue) -> Option<ExifDateTime> {
    match value {
        EntryValue::DateTime(t) => Some(ExifDateTime::Aware(*t)),
        EntryValue::NaiveDateTime(t) => Some(ExifDateTime::Naive(*t)),
        other => other.as_datetime(),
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
        let n = format_number((seconds * 10.0).round() / 10.0);
        crate::said(english!("{n} s"), &[("n", &n)])
    } else {
        let n = (1.0 / seconds).round().to_string();
        crate::said(english!("1/{n} s"), &[("n", &n)])
    }
}

fn video(path: &Path) -> Option<MediaDetails> {
    let (turned, rate) = unread(path).unwrap_or_default();
    picture_or_video_from(MediaSource::open(path).ok()?, turned, rate)
}

/// What nom-exif doesn't read of the video at `path`: whether it is turned a quarter as it is played, and how many pictures it
/// shows in 1,000 seconds. None when it says neither.
fn unread(path: &Path) -> Option<(bool, Option<u32>)> {
    let mut file = BufReader::new(File::open(path).ok()?);
    let rate = frame_rate::of_matroska(&mut file);
    if rate.is_some() {
        return Some((false, rate));
    }
    file.rewind().ok()?;
    let movie = boxes::next(&mut file, *b"moov")?;
    let turned = upright::is_turned(&movie).unwrap_or(false);
    Some((turned, frame_rate::of_movie(&movie, &mut file)))
}

/// What a picture or a video says of itself. A video's reader tells neither whether it is `turned` nor its frame `rate`.
fn picture_or_video_from<R: std::io::Read + Seek>(
    source: MediaSource<R>,
    turned: bool,
    rate: Option<u32>,
) -> Option<MediaDetails> {
    let mut parser = MediaParser::new();
    let mut out = MediaDetails {
        turned,
        ..MediaDetails::default()
    };
    match source.kind() {
        MediaKind::Image => picture_details(&mut parser, source, &mut out)?,
        MediaKind::Track => video_details(&mut parser, source, rate, &mut out)?,
    }
    if let Some([lat, lon]) = out.place {
        out.rows.push((PLACE, format!("{lat:.5}, {lon:.5}")));
    }
    Some(out)
}

/// A photo's EXIF: when and with what it was taken, where, and its size.
fn picture_details<R: std::io::Read + Seek>(
    parser: &mut MediaParser,
    source: MediaSource<R>,
    out: &mut MediaDetails,
) -> Option<()> {
    let exif: nom_exif::Exif = parser.parse_exif(source).ok()?.into();
    let get = |tag| exif.get(tag);
    if let Some(date) = [ExifTag::DateTimeOriginal, ExifTag::CreateDate]
        .into_iter()
        .find_map(|t| get(t).and_then(date_of))
    {
        out.rows.push((english!("Taken"), shown(&date)));
        out.taken = taken_ms(&date).map(nearest_f64);
        out.clock = Some(clock(&date));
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
        let n = format_number((f * 10.0).round() / 10.0);
        settings.push(crate::said(english!("f/{n}"), &[("n", &n)]));
    }
    if let Some(iso) = get(ExifTag::ISOSpeedRatings)
        .and_then(EntryValue::try_as_integer)
        .filter(|i| *i > 0)
    {
        settings.push(crate::said(english!("ISO {iso}"), &[("iso", &iso.to_string())]));
    }
    if let Some(mm) = rational(ExifTag::FocalLength) {
        let full = get(ExifTag::FocalLengthIn35mmFilm)
            .and_then(EntryValue::try_as_integer)
            .filter(|i| *i > 0 && (nearest_f64(*i) - mm).abs() > 1.0);
        settings.push(focal_length(mm, full));
    }
    if !settings.is_empty() {
        // For translators: a photo's camera settings, under its preview: "1/250 s · f/2.8 · ISO 100".
        out.rows.push((english!("Exposure"), join(&settings, Separator::Dot)));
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

/// A video's or sound's tags: when it was recorded, its length and size, and the device. Its frame `rate` is said beside them.
fn video_details<R: std::io::Read + Seek>(
    parser: &mut MediaParser,
    source: MediaSource<R>,
    rate: Option<u32>,
    out: &mut MediaDetails,
) -> Option<()> {
    let track = parser.parse_track(source).ok()?;
    if let Some(date) = track.get(TrackInfoTag::CreateDate).and_then(date_of) {
        // An unset date reads as 1904 (QuickTime's zero).
        if ![1904, 1970].contains(&clock(&date).year()) {
            // Most videos say it in UTC, and not where that was: it is said in this PC's time.
            let date = match date {
                ExifDateTime::Aware(t) if t.offset().local_minus_utc() == 0 => {
                    ExifDateTime::Naive(t.with_timezone(&Local).naive_local())
                }
                date => date,
            };
            // For translators: when a video was recorded, under its preview.
            out.rows.push((english!("Recorded"), shown(&date)));
            out.taken = taken_ms(&date).map(nearest_f64);
        }
    }
    if let Some(ms) = track
        .get(TrackInfoTag::DurationMs)
        .and_then(EntryValue::try_as_integer)
        .filter(|ms| *ms > 0)
    {
        out.set_length(nearest_f64(ms) / 1000.0);
    }
    let pixels = |tag| {
        track
            .get(tag)
            .and_then(EntryValue::try_as_integer)
            .and_then(|n| u32::try_from(n).ok())
            .filter(|n| *n > 0)
    };
    if let (Some(w), Some(h)) = (pixels(TrackInfoTag::Width), pixels(TrackInfoTag::Height)) {
        let (w, h) = if out.turned { (h, w) } else { (w, h) };
        out.set_size(w, h);
    }
    if let Some(rate) = rate {
        out.set_rate(rate);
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

/// A lens's focal length, "50 mm", with what it is on a full-frame camera when the photo gives that and it differs:
/// "4 mm (26 mm full-frame)".
fn focal_length(mm: f64, full: Option<i64>) -> String {
    let mm = mm.round().to_string();
    match full {
        // For translators: a lens's focal length and the one a full-frame camera needs for the same view, in a photo's
        // Exposure row: "4 mm (26 mm full-frame)".
        Some(full) => crate::said(
            english!("{mm} mm ({full} mm full-frame)"),
            &[("mm", &mm), ("full", &full.to_string())],
        ),
        None => in_order(format!("{mm} mm"), i18n::current()),
    }
}

/// A song's place on its album, "3", or "3 of 12" when the album says how many it has.
fn track(n: u32, total: Option<u32>) -> String {
    match total {
        // For translators: a song's place on its album, in the Track row of its preview: "3 of 12".
        Some(total) => crate::said(
            english!("{n} of {total}"),
            &[("n", &n.to_string()), ("total", &total.to_string())],
        ),
        None => n.to_string(),
    }
}

/// How a song is recorded, its facts set apart by the catalog's dot: "320 kbps · 44.1 kHz · 16-bit · stereo".
/// `None` when it says none of them.
fn quality(bitrate: Option<u32>, rate: Option<u32>, depth: Option<u8>, channel_count: Option<u8>) -> Option<String> {
    let facts: Vec<String> = [
        bitrate.filter(|b| *b > 0).map(|b| {
            // For translators: a song's bit rate, in the Quality row of its preview.
            crate::said(english!("{bitrate} kbps"), &[("bitrate", &b.to_string())])
        }),
        rate.filter(|r| *r > 0).map(|r| {
            // For translators: a song's sample rate, in the Quality row of its preview: "44.1 kHz".
            crate::said(
                english!("{rate} kHz"),
                &[("rate", &format_number(f64::from(r) / 1000.0))],
            )
        }),
        depth.filter(|b| *b > 0).map(|b| {
            // For translators: a song's bit depth, in the Quality row of its preview: "16-bit".
            crate::said(english!("{depth}-bit"), &[("depth", &b.to_string())])
        }),
        channel_count.map(channels),
    ]
    .into_iter()
    .flatten()
    .collect();
    (!facts.is_empty()).then(|| join(&facts, Separator::Dot))
}

/// How many channels a recording has, as a listener says it: "mono", "stereo", "6 channels".
fn channels(count: u8) -> String {
    match count {
        // For translators: a recording with one sound channel, in the Quality row of a song's preview.
        1 => crate::said(english!("mono"), &[]),
        // For translators: a recording with two sound channels, in the Quality row of a song's preview.
        2 => crate::said(english!("stereo"), &[]),
        n => plural(usize::from(n), "channel"),
    }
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
            let album = match tag.date() {
                Some(date) => {
                    let year = date.year.to_string();
                    crate::said(english!("{album} ({year})"), &[("album", album), ("year", &year)])
                }
                None => album.clone(),
            };
            out.rows.push((english!("Album"), album));
        }
        if let Some(n) = out.track {
            out.rows.push((english!("Track"), track(n, tag.track_total())));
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
    if let Some(recorded) = quality(
        props.audio_bitrate(),
        props.sample_rate(),
        props.bit_depth(),
        props.channels(),
    ) {
        out.rows.push((english!("Quality"), recorded));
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

impl From<&MediaDetails> for MediaFacts {
    /// What property filters and the Date taken sort read of a file's details.
    fn from(details: &MediaDetails) -> MediaFacts {
        MediaFacts {
            // Milliseconds; a date that is not a number says nothing.
            taken: details.taken.filter(|ms| ms.is_finite()).map(saturating_i64),
            width: details.width,
            height: details.height,
            duration: details.duration,
            frame_rate: details.frame_rate,
            camera: details.camera.clone(),
            artist: details.artist.clone(),
            album: details.album.clone(),
        }
    }
}

type Read = HashMap<(OsString, u64, i64), Option<Arc<MediaFacts>>>;
/// Files read for property filters this session, by path, size and date, kept for the whole process so that a
/// search narrowed again reads none twice. Emptied past `MAX_FACTS` entries.
static FACTS: Mutex<Option<Read>> = Mutex::new(None);
const MAX_FACTS: usize = 200_000;

fn facts(path: &Path, size: u64, modified: i64) -> Option<Arc<MediaFacts>> {
    let key = (crate::fsx::lowercase(path.as_os_str()), size, modified);
    if let Some(known) = FACTS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()
        .and_then(|cache| cache.get(&key))
    {
        return known.clone();
    }
    let found = details(path, false).map(|d| Arc::new(MediaFacts::from(&d)));
    let mut cache = FACTS.lock().unwrap_or_else(PoisonError::into_inner);
    let cache = cache.get_or_insert_with(HashMap::new);
    if cache.len() >= MAX_FACTS {
        cache.clear();
    }
    cache.insert(key, found.clone());
    found
}

/// The property filters of one search, with each filter's day span found once for all the files it tests.
pub(crate) struct PropFilters {
    props: Vec<Prop>,
    spans: Vec<Option<Span>>,
}

impl PropFilters {
    /// `props`, a day starting at midnight in the PC's time zone.
    pub(crate) fn new(props: Vec<Prop>) -> Self {
        Self::in_zone(props, &Local)
    }

    /// `new`, a day starting at midnight in `zone`: it is asked once per filter, not once per file.
    fn in_zone<Tz: TimeZone>(props: Vec<Prop>, zone: &Tz) -> Self {
        let spans = props.iter().map(|prop| Span::of(prop, zone)).collect();
        Self { props, spans }
    }

    /// Whether there are no property filters.
    pub(crate) fn is_empty(&self) -> bool {
        self.props.is_empty()
    }

    /// Whether a file (this version of it) says all the filters hold, tested as the window's filter tests them:
    /// read once, then from memory.
    pub(crate) fn matches(&self, path: &Path, size: u64, modified: i64) -> bool {
        let now = Local::now().timestamp_millis();
        facts(path, size, modified).is_some_and(|facts| self.holds(&facts, now))
    }

    /// Whether `facts`, read at `now`, say all the filters hold.
    fn holds(&self, facts: &MediaFacts, now: i64) -> bool {
        self.props
            .iter()
            .zip(&self.spans)
            .all(|(prop, span)| facts.holds_with(prop, now, *span))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{DateTime, FixedOffset, MappedLocalTime, NaiveDate};
    use std::cell::Cell;

    /// An AVI, which only Windows reads: four pictures of 16 x 8 pixels, two in a second.
    fn avi() -> Vec<u8> {
        const FRAME: u32 = 16 * 8 * 3;
        let chunk = |name: &[u8; 4], content: Vec<u8>| {
            let length = u32::try_from(content.len()).unwrap().to_le_bytes();
            [name.to_vec(), length.to_vec(), content].concat()
        };
        let numbers = |numbers: &[u32]| {
            numbers
                .iter()
                .flat_map(|number| number.to_le_bytes())
                .collect::<Vec<_>>()
        };
        let header = chunk(
            b"avih",
            numbers(&[500_000, FRAME * 2, 0, 0x10, 4, 0, 1, FRAME, 16, 8, 0, 0, 0, 0]),
        );
        let mut stream = b"vidsDIB ".to_vec();
        stream.extend(numbers(&[0, 0, 0, 1, 2, 0, 4, FRAME, 0, 0, 0, 0x0008_0010]));
        let format = numbers(&[40, 16, 8, 0x0018_0001, 0, FRAME, 0, 0, 0, 0]);
        let list = |name: &[u8; 4], parts: &[Vec<u8>]| chunk(b"LIST", [name.to_vec(), parts.concat()].concat());
        let stream = list(b"strl", &[chunk(b"strh", stream), chunk(b"strf", format)]);
        let pictures = vec![chunk(b"00db", vec![90; 384]); 4];
        let places = (0..4).flat_map(|n| numbers(&[u32::from_le_bytes(*b"00db"), 0x10, 4 + n * (FRAME + 8), FRAME]));
        let parts = [
            b"AVI ".to_vec(),
            list(b"hdrl", &[header, stream]),
            list(b"movi", &pictures),
            chunk(b"idx1", places.collect()),
        ];
        chunk(b"RIFF", parts.concat())
    }

    #[test]
    fn windows_says_how_large_and_how_long_a_video_is_that_is_not_read_here() {
        let folder = crate::testing::Scratch::new("media-windows");
        let save = |name: &str, bytes: &[u8]| {
            let path = folder.path().join(name);
            std::fs::write(&path, bytes).unwrap();
            path
        };
        let old = save("old.AVI", &avi());
        let found = details_now(&old).unwrap();
        assert_eq!(
            (found.width, found.height, found.duration, found.frame_rate),
            (Some(16), Some(8), Some(2.0), Some(2000))
        );
        let rows = [("Length", "0:02"), ("Dimensions", "16 × 8"), ("Frame rate", "2 fps")];
        assert_eq!(found.rows, rows.map(|(label, value)| (label, value.to_owned())));
        // It isn't asked about what it can't date, about source files, or about what isn't a video.
        assert_eq!(own_details(&old), None);
        for (name, bytes) in [
            ("main.ts", &avi()[..]),
            ("notes.txt", b"words"),
            ("broken.wmv", b"no video"),
        ] {
            assert_eq!(details_now(&save(name, bytes)), None, "{name}");
        }
        assert!(is_read_by_windows("wmv", 0) && is_read_by_windows("ts", 300 << 20));
        assert!(!is_read_by_windows("mp4", 0) && !is_read_by_windows("ts", 9) && !is_read_by_windows("png", 0));
    }

    /// A time zone that counts how often it is asked, to show a query asks it once, not once per file.
    #[derive(Clone, Default)]
    struct Counting(Cell<usize>);

    impl Counting {
        fn asked(&self) -> usize {
            self.0.get()
        }

        fn count(&self) -> FixedOffset {
            self.0.set(self.0.get() + 1);
            FixedOffset::east_opt(3600).expect("an offset of one hour")
        }
    }

    impl TimeZone for Counting {
        type Offset = FixedOffset;

        fn from_offset(_: &FixedOffset) -> Self {
            Self::default()
        }

        fn offset_from_local_date(&self, _: &NaiveDate) -> MappedLocalTime<FixedOffset> {
            MappedLocalTime::Single(self.count())
        }

        fn offset_from_local_datetime(&self, _: &NaiveDateTime) -> MappedLocalTime<FixedOffset> {
            MappedLocalTime::Single(self.count())
        }

        fn offset_from_utc_date(&self, _: &NaiveDate) -> FixedOffset {
            self.count()
        }

        fn offset_from_utc_datetime(&self, _: &NaiveDateTime) -> FixedOffset {
            self.count()
        }
    }

    #[test]
    fn a_query_asks_the_time_zone_for_a_days_start_once() {
        let props = glint_query::parse("taken:2024-03-10").unwrap().filters.props().to_vec();
        let zone = Counting::default();
        let filters = PropFilters::in_zone(props, &zone);
        let asked = zone.asked();
        assert!(asked > 0, "the day's start is asked for when the filters are made");
        let facts = MediaFacts {
            taken: Some(
                NaiveDate::from_ymd_opt(2024, 3, 10)
                    .unwrap()
                    .and_hms_opt(12, 0, 0)
                    .unwrap()
                    .and_utc()
                    .timestamp_millis(),
            ),
            ..MediaFacts::default()
        };
        for _ in 0..64 {
            assert!(filters.holds(&facts, 0));
        }
        assert_eq!(zone.asked(), asked, "and not again for each file");
        assert!(!filters.holds(&MediaFacts::default(), 0), "no date taken holds nothing");
    }

    #[test]
    fn a_searches_day_filter_holds_what_the_windows_does() {
        let props = glint_query::parse("taken:2024-03").unwrap().filters.props().to_vec();
        let filters = PropFilters::new(props.clone());
        let noon = |month, day| {
            NaiveDate::from_ymd_opt(2024, month, day)
                .unwrap()
                .and_hms_opt(12, 0, 0)
                .unwrap()
                .and_utc()
                .timestamp_millis()
        };
        for (month, day) in [(2, 29), (3, 1), (3, 31), (4, 1)] {
            let facts = MediaFacts {
                taken: Some(noon(month, day)),
                ..MediaFacts::default()
            };
            assert_eq!(
                filters.holds(&facts, 0),
                props.iter().all(|prop| facts.holds(prop, 0)),
                "{month}-{day}"
            );
        }
    }

    /// A date with its offset, as the preview and the lists say it.
    fn aware(t: DateTime<FixedOffset>) -> (String, Option<f64>) {
        let date = ExifDateTime::Aware(t);
        (shown(&date), taken_ms(&date).map(nearest_f64))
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
        assert!(PropFilters::new(vec![width(16)]).matches(&picture, 14, 0));
        assert!(!PropFilters::new(vec![width(32)]).matches(&picture, 14, 0));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A song's quality, its place on its album and a lens's focal length are worded by the catalog, and the facts of
    /// a quality are set apart by its dot, so the pseudo-language marks each of them.
    #[test]
    fn recording_and_lens_facts_are_worded_by_the_catalog() {
        use glint_model::i18n::{Language, speaking};
        let worded = || {
            (
                quality(Some(320), Some(44_100), Some(16), Some(2)),
                track(3, Some(12)),
                focal_length(4.2, Some(26)),
            )
        };
        let (said, of, lens) = speaking(Language::En, worded);
        assert_eq!(said.as_deref(), Some("320 kbps · 44.1 kHz · 16-bit · stereo"));
        assert_eq!((of.as_str(), lens.as_str()), ("3 of 12", "4 mm (26 mm full-frame)"));
        assert_eq!((track(3, None), focal_length(50.0, None)), ("3".into(), "50 mm".into()));
        assert_eq!(quality(Some(0), None, Some(0), None), None);
        let (said, of, lens) = speaking(Language::Pseudo, worded);
        // Three separators, three units and "stereo", each in brackets of its own.
        assert_eq!(
            said.as_deref().map(|said| said.matches('[').count()),
            Some(7),
            "{said:?}"
        );
        assert!(of.starts_with('[') && lens.starts_with('['), "{of} {lens}");
    }

    /// A recording's channels are said in the interface's language, and a count of them takes its forms.
    #[test]
    fn a_recordings_channels_are_said_in_the_interfaces_language() {
        use glint_model::i18n::{Language, speaking};
        let english: Vec<String> = speaking(Language::En, || [1, 2, 6].map(channels).to_vec());
        assert_eq!(english, ["mono", "stereo", "6 channels"]);
        let (said, six) = speaking(Language::Pseudo, || ([1, 2, 6].map(channels), plural(6, "channel")));
        assert!(said.iter().all(|words| words.starts_with('[')), "{said:?}");
        assert_eq!(said[2], six);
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
                local_ms(&t.naive_local()).map(nearest_f64)
            )
        );
        assert_eq!(kind_of(Path::new("C:\\a\\IMG_1.HEIC")), Some(Medium::Picture));
        assert_eq!(kind_of(Path::new("C:\\a\\clip.MOV")), Some(Medium::Video));
        assert_eq!(kind_of(Path::new("C:\\a\\song.flac")), Some(Medium::Song));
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
    fn property_filters_read_the_details_as_the_window_reads_them() {
        let props = |query: &str| glint_query::parse(query).unwrap().filters.props().to_vec();
        let photo = MediaFacts::from(&MediaDetails {
            width: Some(4032),
            taken: Some(f64::NAN),
            camera: Some("Canon EOS R5".into()),
            ..MediaDetails::default()
        });
        assert_eq!(
            (photo.width, photo.taken, photo.camera.as_deref()),
            (Some(4032), None, Some("Canon EOS R5"))
        );
        let all = |query: &str| props(query).iter().all(|p| photo.holds(p, 0));
        assert!(all("width:>4000 camera:eos") && !all("width:>4032"));
        assert!(!all("taken:2024"), "a date that is not a number says nothing");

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
        let props = glint_query::parse("width:3 height:<3")
            .unwrap()
            .filters
            .props()
            .to_vec();
        assert!(PropFilters::new(props).matches(&png, 33, 1));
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
