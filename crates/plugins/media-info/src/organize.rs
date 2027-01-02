//! New names for files, and folders to sort them into, by what they say of themselves. The subtitles beside a film go with it.

use crate::media::notes::short_resolution_of;
use crate::media::types::{Report, VideoTrack};
use crate::media::unless_zero;
use glint_plugin::fault::Done;
use glint_plugin::files::Item;
use glint_plugin::js;
use glint_plugin::letters::{is_space, trimmed};
use glint_plugin::plan::Step;
use std::collections::HashSet;

/// What files are sorted by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortBy {
    /// How large the pictures are.
    Resolution,
    /// How they are written.
    Codec,
    /// How bright they get.
    Hdr,
    /// The container.
    Container,
    /// How good the sound is.
    Audio,
}

/// What is to be done with a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    /// What it is called.
    pub from: String,
    /// What it will be called, with the folder that it goes into.
    pub to: String,
    /// What is done with it, unless it stays as it is.
    pub step: Option<Step>,
    /// What is done with its subtitles.
    pub sidecars: Vec<Step>,
}

/// A name that Windows takes, without what it doesn't.
#[must_use]
pub fn clean(name: &str) -> String {
    let is_wrong = |sign: char| sign < ' ' || "<>:\"/\\|?*".contains(sign);
    let plain: String = name
        .chars()
        .map(|sign| if is_wrong(sign) { ' ' } else { sign })
        .collect();
    let words = plain.split(is_space).filter(|word| !word.is_empty());
    let name = words.collect::<Vec<&str>>().join(" ");
    let name = name.trim_end_matches(['.', ' ']);
    if name.is_empty() {
        "media_file".into()
    } else if is_reserved(name) {
        format!("{name}_file")
    } else {
        name.to_owned()
    }
}

/// Whether a name stands for a device of old.
fn is_reserved(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    let port = name.strip_prefix("com").or_else(|| name.strip_prefix("lpt"));
    let is_port = port.is_some_and(|rest| matches!(rest.as_bytes(), [b'1'..=b'9']));
    is_port || matches!(name.as_str(), "con" | "prn" | "aux" | "nul")
}

/// The first word.
fn first_word(text: &str) -> &str {
    text.split(' ').next().unwrap_or_default()
}

/// How a file is written, as a name has it: "HEVC", "H264", "FLAC".
#[must_use]
pub fn codec_of(report: &Report) -> String {
    if let Some(video) = report.video.first() {
        let known = [
            ("HEVC", "HEVC"),
            ("H.264", "H264"),
            ("ProRes", "ProRes"),
            ("DNxHD", "DNxHD"),
        ];
        let known = known.into_iter().find(|(own, _)| video.codec.contains(own));
        return known.map_or_else(|| clean(first_word(&video.codec)), |(_, name)| name.to_owned());
    }
    clean(match report.audio.first() {
        Some(audio) => first_word(&audio.codec),
        None => report.container.format.name(),
    })
}

/// The sound, as a name has it: "Atmos", "AAC 5.1", "FLAC 2.0 24bit".
fn sound_of(report: &Report) -> String {
    let Some(audio) = report.audio.first() else {
        return String::new();
    };
    if let Some(spatial) = &audio.spatial {
        return if spatial.contains("Atmos") { "Atmos" } else { "DTS-X" }.into();
    }
    let layout = audio.layout.as_deref().unwrap_or_default();
    let layout = ["7.1", "5.1"].into_iter().find(|own| layout.contains(own)).or_else(|| {
        let usual = [(1.0..2.0, "1.0"), (2.0..3.0, "2.0")];
        let found = usual
            .into_iter()
            .find(|(own, _)| audio.channels.is_some_and(|count| own.contains(&count)));
        found.map(|(_, name)| name)
    });
    let bits = audio.bit_depth.filter(|bits| *bits >= 24.0);
    let bits = bits.map(|bits| format!("{}bit", js::text(bits)));
    let parts = [Some(first_word(&audio.codec)), layout, bits.as_deref()];
    let parts: Vec<&str> = parts.into_iter().flatten().filter(|part| !part.is_empty()).collect();
    parts.join(" ")
}

/// The year that a film or a song is from, or that the file was made in.
fn year_of(report: &Report) -> String {
    let is_date = |key: &str| matches!(key, "Year" | "Date");
    let tag = report.tags.iter().find(|tag| is_date(&tag.key));
    let made = || {
        let made = report.container.created.and_then(js::iso)?;
        Some(made.split_once('-')?.0.to_owned())
    };
    tag.and_then(|tag| year_in(&tag.value))
        .or_else(made)
        .unwrap_or_default()
}

/// The first number in a text that can be a year of the last or this century, and stands by itself.
fn year_in(text: &str) -> Option<String> {
    let is_part = |letter: char| letter.is_ascii_alphanumeric() || letter == '_';
    let words = text.split(|letter: char| !is_part(letter));
    let is_year = |word: &&str| {
        let begins = word.starts_with("19") || word.starts_with("20");
        word.len() == 4 && begins && word.bytes().all(|byte| byte.is_ascii_digit())
    };
    words.into_iter().find(is_year).map(str::to_owned)
}

/// A part of a pattern in braces, and what stands for it.
type Token = (&'static str, String);

fn tokens_of(item: &Item, report: &Report) -> [Token; 11] {
    let (video, audio) = (report.video.first(), report.audio.first());
    let size = video.filter(|video| video.width > 0.0).map(VideoTrack::shown);
    let bits = |bits: Option<f64>| Some(format!("{}bit", js::text(bits.and_then(unless_zero)?)));
    let hdr = video.and_then(|video| match video.dolby_vision {
        Some(_) => Some("DV".to_owned()),
        None => video.hdr.clone(),
    });
    let fps = video.and_then(|video| video.fps).and_then(unless_zero);
    let speed = report.container.bitrate.and_then(unless_zero).map(|speed| {
        if speed >= 1_000_000.0 {
            format!("{}Mbps", js::fixed(speed / 1_000_000.0, 1))
        } else {
            format!("{}kbps", js::text(js::round(speed / 1_000.0)))
        }
    });
    let [wide_and_high, resolution] = match size {
        Some((width, height)) => [
            format!("{}x{}", js::text(width), js::text(height)),
            short_resolution_of(width, height),
        ],
        None => [String::new(), String::new()],
    };
    let depth = bits(video.and_then(|video| video.bit_depth));
    let depth = depth.or_else(|| bits(audio.and_then(|audio| audio.bit_depth)));
    [
        ("{name}", item.stem().to_owned()),
        ("{res}", resolution),
        ("{dims}", wide_and_high),
        ("{codec}", codec_of(report)),
        ("{bits}", depth.unwrap_or_default()),
        ("{hdr}", hdr.unwrap_or_default()),
        (
            "{fps}",
            fps.map(|fps| format!("{}fps", js::text(js::round(fps))))
                .unwrap_or_default(),
        ),
        ("{audio}", sound_of(report)),
        ("{bitrate}", speed.unwrap_or_default()),
        ("{container}", report.container.format.name().to_owned()),
        ("{year}", year_of(report)),
    ]
}

/// What a pattern like `{name} [{res} {codec} {hdr}]` makes of a file's name. Its type stays.
#[must_use]
pub fn name_by(pattern: &str, item: &Item, report: &Report) -> String {
    let tokens = tokens_of(item, report);
    let (mut name, mut left) = (String::new(), pattern);
    while let Some(at) = left.find('{') {
        name.extend(left.get(..at));
        left = left.get(at..).unwrap_or_default();
        let token = tokens.iter().find(|(token, _)| left.starts_with(token));
        let (length, text) = token.map_or((1, "{"), |(token, text)| (token.len(), text.as_str()));
        name.push_str(text);
        left = left.get(length..).unwrap_or_default();
    }
    name.push_str(left);
    // Brackets in which nothing is left go away with it.
    for (open, close) in [('[', ']'), ('(', ')')] {
        name = without_empty(&name, open, close);
    }
    for (open, close) in [('[', ']'), ('(', ')')] {
        name = tight(&name, open, close);
    }
    let name = trimmed(&name);
    let stem = clean(if name.is_empty() { item.stem() } else { name });
    match item.kind() {
        kind if kind.is_empty() => stem,
        kind => format!("{stem}.{kind}"),
    }
}

/// `text` without the brackets that have nothing in them.
fn without_empty(text: &str, open: char, close: char) -> String {
    let (mut plain, mut left) = (String::with_capacity(text.len()), text);
    while let Some((before, rest)) = left.split_once(open) {
        plain.push_str(before);
        if let Some(rest) = rest.trim_start_matches(is_space).strip_prefix(close) {
            left = rest;
        } else {
            plain.push(open);
            left = rest;
        }
    }
    plain.push_str(left);
    plain
}

/// `text` without the blanks at the edges in its brackets.
fn tight(text: &str, open: char, close: char) -> String {
    let mut tight = String::with_capacity(text.len());
    for sign in text.chars() {
        if is_space(sign) && tight.ends_with(open) {
            continue;
        }
        if sign == close {
            tight.truncate(tight.trim_end_matches(is_space).len());
        }
        tight.push(sign);
    }
    tight
}

/// The folder that a file is sorted into.
#[must_use]
pub fn folder_for(report: &Report, by: SortBy) -> String {
    let video = report.video.first();
    match by {
        SortBy::Resolution => match video.filter(|video| video.width > 0.0).map(VideoTrack::shown) {
            Some((width, height)) => short_resolution_of(width, height),
            None => "Audio".into(),
        },
        SortBy::Codec => codec_of(report),
        SortBy::Hdr => match video {
            None => "Audio".into(),
            Some(video) if video.dolby_vision.is_some() => "Dolby Vision".into(),
            Some(video) => video.hdr.clone().unwrap_or_else(|| "SDR".into()),
        },
        SortBy::Container => clean(report.container.format.name()),
        SortBy::Audio => clean(report.audio_tier.as_deref().unwrap_or("No Audio")),
    }
}

/// What all these files are called by a pattern. No two in a folder get the same name.
#[must_use]
pub fn rename<'a>(
    files: impl IntoIterator<Item = (&'a Item, &'a Report)>,
    pattern: &str,
    has_sidecars: bool,
) -> Vec<Change> {
    let mut used: HashSet<String> = HashSet::new();
    let files = files.into_iter();
    let changes = files.map(|(item, report)| {
        let wanted = name_by(pattern, item, report);
        let folder = item.parent().to_lowercase();
        let mut name = wanted.clone();
        for number in 2_usize.. {
            if used.insert(format!("{folder}\\{}", name.to_lowercase())) {
                break;
            }
            let (stem, kind) = match wanted.rfind('.').filter(|at| *at > 0) {
                Some(at) => wanted.split_at(at),
                None => (wanted.as_str(), ""),
            };
            name = format!("{stem} ({number}){kind}");
        }
        let (kind, is_other) = (item.kind(), name != item.name);
        let stem = name.strip_suffix(&kind).and_then(|stem| stem.strip_suffix('.'));
        let stem = stem.filter(|_| !kind.is_empty()).unwrap_or(&name);
        // Those in a folder of their own stay as they are.
        let own = report.sidecars.iter().filter(|sidecar| sidecar.folder.is_none());
        let own = own.filter(|_| is_other && has_sidecars).filter_map(|sidecar| {
            let begins = js::first(&sidecar.name, js::length(item.stem()));
            let to = format!("{stem}{}", sidecar.name.get(begins.len()..).unwrap_or_default());
            (to != sidecar.name).then(|| Step::Rename {
                from: sidecar.path.clone(),
                to,
            })
        });
        Change {
            from: item.name.clone(),
            sidecars: own.collect(),
            step: is_other.then(|| Step::Rename {
                from: item.path.clone(),
                to: name.clone(),
            }),
            to: name,
        }
    });
    changes.collect()
}

/// Into which folders all these files go. Glint makes those that aren't there.
pub fn sort<'a>(
    files: impl IntoIterator<Item = (&'a Item, &'a Report)>,
    by: SortBy,
    has_sidecars: bool,
) -> Done<Vec<Change>> {
    let files = files.into_iter();
    let changes = files.map(|(item, report)| {
        let folder = folder_for(report, by);
        let place = item.beside(&folder)?.path;
        let goes = |from: &str| Step::Move {
            from: from.to_owned(),
            to: place.clone(),
        };
        let own = report
            .sidecars
            .iter()
            .filter(|sidecar| has_sidecars && sidecar.folder.is_none());
        Ok(Change {
            from: item.name.clone(),
            to: format!("{folder}\\{}", item.name),
            step: Some(goes(&item.path)),
            sidecars: own.map(|sidecar| goes(&sidecar.path)).collect(),
        })
    });
    changes.collect()
}
