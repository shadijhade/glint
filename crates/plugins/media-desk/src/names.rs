//! Plain names for what is in videos and sound files.

use crate::clip::{Kind, Sound};
use crate::tags::Tale;
use glint_plugin::now::app;
use glint_plugin::say;
use glint_win::languages;

/// What a stream of this `kind` is called.
#[must_use]
pub fn kind_name(kind: Kind) -> String {
    match kind {
        Kind::Video => say!("Picture"),
        Kind::Audio => say!("Sound"),
        Kind::Subtitle => say!("Subtitles"),
        Kind::Cover => say!("Cover"),
        Kind::Attachment => say!("Enclosed file"),
        Kind::Data => say!("Data"),
    }
}

/// What a tag tells about, in a word.
#[must_use]
pub fn tale_name(tale: Tale) -> String {
    match tale {
        Tale::Place => say!("Place"),
        Tale::Device => say!("Device"),
        Tale::Person => say!("Person"),
        Tale::Time => say!("Time"),
    }
}

/// The name by which people know a codec, where ffmpeg's own says little.
#[must_use]
pub fn codec_name(codec: &str) -> String {
    let known = match codec {
        "h264" => "H.264",
        "hevc" => "H.265",
        "mpeg4" => "MPEG-4",
        "mpeg2video" => "MPEG-2",
        "mpeg1video" => "MPEG-1",
        "wmv3" | "vc1" | "wmav2" | "wmapro" => "Windows Media",
        "prores" => "ProRes",
        "mjpeg" => "JPEG",
        "theora" => "Theora",
        "opus" => "Opus",
        "vorbis" => "Vorbis",
        "alac" => "Apple Lossless",
        "ac3" => "Dolby Digital",
        "eac3" => "Dolby Digital Plus",
        "truehd" => "Dolby TrueHD",
        "mp2" => "MPEG",
        "subrip" => "SubRip",
        "mov_text" => "MP4",
        "webvtt" => "WebVTT",
        "hdmv_pgs_subtitle" => "Blu-ray",
        "dvd_subtitle" => "DVD",
        "dvb_subtitle" => "DVB",
        "ttf" => "TrueType",
        "otf" => "OpenType",
        "gpmd" => "GoPro",
        "mebx" => "Apple",
        "camm" => "Google",
        "rtmd" => "Sony",
        "djmd" => "DJI",
        "tmcd" => "Time code",
        _ if codec.starts_with("pcm_") => return say!("Uncompressed"),
        _ => return codec.to_uppercase(),
    };
    known.to_owned()
}

/// For how many speakers a sound is.
#[must_use]
pub fn layout_name(sound: &Sound) -> String {
    match sound.channels {
        1.0 => return say!("Mono"),
        2.0 => return say!("Stereo"),
        _ => {}
    }
    // "5.1" of "5.1(side)".
    let layout = sound.layout.get(..3).filter(
        |layout| matches!(layout.as_bytes(), [front, b'.', low] if front.is_ascii_digit() && low.is_ascii_digit()),
    );
    match layout {
        Some(layout) => layout.to_owned(),
        None => say!("{n} channels", n = sound.channels),
    }
}

/// The name of a language by its code, such as "eng". Files without one say "und" or nothing.
#[must_use]
pub fn language_name(code: Option<&str>) -> Option<String> {
    let code = code.filter(|code| !code.eq_ignore_ascii_case("und") && !code.eq_ignore_ascii_case("zxx"))?;
    if !matches!(code.len(), 2 | 3) || !code.bytes().all(|letter| letter.is_ascii_alphabetic()) {
        return Some(code.to_owned());
    }
    let code = code.to_ascii_lowercase();
    // Windows knows these languages by another code.
    let known = match &*code {
        "sh" | "hbs" => "sr",
        "prs" => "fa",
        "swc" => "sw",
        _ => &code,
    };
    languages::name_of(known, &app().language).or(Some(code))
}
