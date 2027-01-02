//! Puts pieces of videos or of sounds one after another as they are, without encoding them anew.

use super::parts::Part;
use crate::clip::{Chapter, Clip, Kind};
use crate::containers::{Container, Making, stream_args};
use crate::encoders::Quality;
use crate::ffmpeg::{Command, Options, owned};
use crate::sounds::{SoundCodec, sound_options, taken_along};
use glint_plugin::js;
use std::fmt::Write as _;
use std::rc::Rc;

/// A part of a clip, in seconds.
#[derive(Debug, Clone)]
pub struct Piece {
    /// What it is a part of.
    pub clip: Rc<Clip>,
    /// Where ffmpeg begins to read.
    pub from: f64,
    /// Where it ends.
    pub to: f64,
    /// When its first picture is to be seen, which can be after ffmpeg begins to read.
    pub at: f64,
}

impl Piece {
    /// The part of a `clip`, from its beginning on.
    #[must_use]
    pub const fn of(clip: Rc<Clip>, part: Part) -> Self {
        Self {
            clip,
            from: part.from,
            to: part.to,
            at: part.from,
        }
    }

    /// What is between its two ends.
    #[must_use]
    pub const fn part(&self) -> Part {
        Part {
            from: self.from,
            to: self.to,
        }
    }
}

/// A cover and fonts come from a second input, which is the whole file. Those of a part would move all else.
#[must_use]
pub fn extras_from_second(kind: Kind) -> u32 {
    u32::from(matches!(kind, Kind::Cover | Kind::Attachment))
}

/// Leaves out subtitles that began before a piece does. In some files they would move all else.
#[must_use]
pub fn none_from_before() -> Options {
    Options::default().with("copypriorss", 0)
}

/// Leaves out what is older than what came before it, and what the first piece has from before it begins. Many files say
/// only every few seconds where a place in them is, and ffmpeg takes all from there on.
fn in_order(first: &Piece) -> Options {
    // What a file has before its own beginning belongs to it: a sound begins softly without that.
    let is_early = if first.from > 0.0 {
        format!("lt((dts+d)*tb,{})+", js::fixed(first.at - first.from, 6))
    } else {
        String::new()
    };
    let drop = format!("noise=drop='if({is_early}ld(1)*lt(dts,ld(0)),1,0*st(0,dts)*st(1,1))'");
    Options::default().with("bsf", drop)
}

/// Copies pieces into one file. All of their clips have to be made in the same way, as the first one is.
#[must_use]
pub fn copied(pieces: &[Piece], to: &Container) -> Command {
    let Some(first) = pieces.first() else {
        return Command::default();
    };
    let clip = &*first.clip;
    let kind = clip.file.kind();
    // The list has neither tags nor a cover nor chapters. The first two come from the file itself.
    let list = [
        "-f",
        "concat",
        "-safe",
        "0",
        "-protocol_whitelist",
        "file,pipe,fd",
        "-i",
        "pipe:0",
    ];
    let mut args = owned(&list);
    args.extend(owned(&["-i", &clip.file.path]));
    args.extend(chapter_args(&chapters_of(pieces), 2));
    let making = Making {
        sound: &|sound| {
            // A FLAC says at its beginning how long it is, and what the sum of all is. Both would be wrong for a piece.
            if sound.of.codec == "flac" {
                sound_options(SoundCodec::Flac, sound, Quality::High)
            } else {
                taken_along(sound, &kind).and(in_order(first))
            }
        },
        subtitles: none_from_before().and(in_order(first)),
        from: extras_from_second,
        ..Making::default()
    };
    args.extend(stream_args(clip, to, &making));
    args.extend(tag_args(pieces, 1));
    // The list counts from 0 already. ffmpeg would count from the cover, which stands before a piece.
    args.extend(owned(&["-copyts", "-avoid_negative_ts", "make_zero"]));
    Command {
        args,
        input: Some(list_of(pieces)),
    }
}

/// Takes the tags of the first clip along, which is the input with this `number`. Its title isn't that of several files.
#[must_use]
pub fn tag_args(pieces: &[Piece], number: usize) -> Vec<String> {
    let Some((first, others)) = pieces.split_first() else {
        return Vec::new();
    };
    let mut args = owned(&["-map_metadata", &format!("{number}:{}", first.clip.tags_at)]);
    if others.iter().any(|piece| piece.clip.file.path != first.clip.file.path) {
        args.extend(owned(&["-metadata", "title="]));
    }
    args
}

/// Whether pieces of these clips can follow one another as they are.
#[must_use]
pub fn are_alike(clips: &[Rc<Clip>]) -> bool {
    let setting_of = |clip: &Clip| {
        let video = clip.video().map(|video| video.of.setting.clone());
        let sounds: Vec<String> = clip.sounds().map(|sound| sound.of.setting.clone()).collect();
        (video, sounds)
    };
    let mut settings = clips.iter().map(|clip| setting_of(clip));
    let first = settings.next();
    settings.all(|setting| Some(setting) == first)
}

/// The pieces as ffmpeg reads them, in the words of its `concat`.
fn list_of(pieces: &[Piece]) -> String {
    let mut lines = vec!["ffconcat version 1.0".to_owned()];
    for Piece { clip, from, to, .. } in pieces {
        lines.push(format!("file '{}'", clip.file.path.replace('\'', "'\\''")));
        // Where a file begins and ends, ffmpeg knows better: to look for its beginning can lead behind that.
        if *from > 0.0 {
            lines.push(format!("inpoint {}", js::fixed(from + clip.start, 6)));
        }
        if *to < clip.seconds {
            lines.push(format!("outpoint {}", js::fixed(to + clip.start, 6)));
        }
    }
    lines.join("\n")
}

/// The chapters that are in the pieces, as they come when these stand one after another.
#[must_use]
pub fn chapters_of(pieces: &[Piece]) -> Vec<Chapter> {
    let mut begin = 0.0;
    let mut chapters = Vec::new();
    for Piece { clip, from, to, .. } in pieces {
        let by = begin - from;
        begin += to - from;
        let within = clip
            .chapters
            .iter()
            .filter(|chapter| chapter.start < *to && chapter.end > *from);
        chapters.extend(within.map(|chapter| Chapter {
            start: chapter.start.max(*from) + by,
            end: chapter.end.min(*to) + by,
            title: chapter.title.clone(),
        }));
    }
    chapters
}

/// The arguments that give a file these chapters. They are the input with this `number`.
#[must_use]
pub fn chapter_args(chapters: &[Chapter], number: usize) -> Vec<String> {
    if chapters.is_empty() || are_too_many(chapters) {
        return owned(&["-map_chapters", "-1"]);
    }
    let text = format!("data:text/plain,{}", text_of(chapters));
    owned(&["-f", "ffmetadata", "-i", &text, "-map_chapters", &number.to_string()])
}

/// Whether ffmpeg can't be told of so many chapters. Windows gives a program 32,767 characters of arguments at most.
#[must_use]
pub fn are_too_many(chapters: &[Chapter]) -> bool {
    js::length(&text_of(chapters)) > 25_000
}

/// Chapters as ffmpeg reads them.
fn text_of(chapters: &[Chapter]) -> String {
    let mut text = ";FFMETADATA1".to_owned();
    for Chapter { start, end, title } in chapters {
        let [start, end] = [start, end].map(|second| js::text(js::round(second * 1_000.0)));
        let _ = write!(text, "\n[CHAPTER]\nTIMEBASE=1/1000\nSTART={start}\nEND={end}\ntitle=");
        // The format has its own meaning for some signs.
        for sign in title.as_deref().unwrap_or_default().chars() {
            if matches!(sign, '=' | ';' | '#' | '\\' | '\n') {
                text.push('\\');
            }
            text.push(sign);
        }
    }
    text
}
