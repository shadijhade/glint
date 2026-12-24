//! Better names for a file, which the rename box offers under it.
//!
//! A file often knows its own name: a photo when it was taken, a song who plays it, a document its title. And a name can
//! often be put right by itself: `%20`, underscores and " - Copy" are no words. What a file says of itself ([`Told`]) is
//! read by the engine (`glint_core::told`). Here it becomes names that Windows can have, and nothing is guessed: each
//! says what it was made from ([`Origin`]).

use crate::cut::Cut;
use crate::file_types::{NOTES, TYPE_GROUPS, kind_of_name};
use crate::paths::{MAX_NAME_UNITS, percent_decode, split_extension};
use crate::text::{is_direction_control, is_space};
use chrono::{Datelike as _, NaiveDate};

/// The most names that are offered.
pub const MOST: usize = 3;
/// A name is cut at a word when it is longer than this, in characters.
const LONGEST: usize = 100;
/// How many versions are tried for one that is free.
const MOST_VERSIONS: usize = 200;

/// What Windows and macOS add to a copy's name, in the languages Glint speaks and a few more.
const COPY: [&str; 13] = [
    "copy",
    "kopie",
    "kopia",
    "copia",
    "cópia",
    "copie",
    "kopya",
    "копия",
    "副本",
    "复制",
    "コピー",
    "نسخة",
    "עותק",
];
/// The words in the names that cameras, phones and messengers give their pictures and videos.
const CAMERAS: [&str; 31] = [
    "img",
    "imgp",
    "mvimg",
    "cimg",
    "dsc",
    "dscn",
    "dscf",
    "dcim",
    "mvi",
    "mov",
    "vid",
    "pxl",
    "pano",
    "burst",
    "gopr",
    "gp",
    "gx",
    "gh",
    "dji",
    "sam",
    "p",
    "e",
    "fb",
    "wa",
    "at",
    "image",
    "photo",
    "video",
    "screenshot",
    "whatsapp",
    "signal",
];
/// Titles that say nothing, what is stamped across a page among them.
const EMPTY_TITLES: [&str; 16] = [
    "untitled",
    "untitled document",
    "document",
    "document1",
    "title",
    "presentation",
    "powerpoint presentation",
    "slide 1",
    "book1",
    "sheet1",
    "contents",
    "table of contents",
    "draft",
    "confidential",
    "copy",
    "sample",
];
/// The names that Windows keeps for its devices.
const DEVICES: [&str; 4] = ["con", "prn", "aux", "nul"];

/// What a file says of itself, as far as a name can be made of it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Told {
    /// What it calls itself, the best first, and what says so.
    pub names: Vec<(String, Origin)>,
    /// When a photo or video was taken: its day and its time as names have them, "2026-12-23" and "14.03.12".
    pub taken: Option<(String, String)>,
}

/// What a better name was made from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    /// What is written in a document: its title, or its first line.
    Text,
    /// A song's tags.
    Tags,
    /// The name and version that a program has in it.
    Program,
    /// The one folder that an archive holds.
    Inside,
    /// When a photo or video was taken.
    Taken,
    /// The name it has, put right.
    Tidied,
    /// The version after the file that it is a copy of.
    Version,
    /// The name it is a copy of, and today's date.
    Dated,
}

/// A better name for a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Idea {
    /// The whole name, with the file's extension.
    pub name: String,
    /// What it was made from.
    pub origin: Origin,
}

/// Today as names have it: "2026-12-23".
#[must_use]
pub fn today() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

/// Better names for the item called `name`, a folder when `dir`, the best first and at most [`MOST`]. `today` is
/// what [`today`] gives, and `is_taken` says whether another item in its folder has a name already.
#[must_use]
pub fn ideas(name: &str, dir: bool, told: &Told, today: &str, is_taken: impl Fn(&str) -> bool) -> Vec<Idea> {
    let (stem, extension) = split_extension(name, dir);
    // The extension as it is written, with its dot.
    let ending = name.cut(stem.len()..);
    let whole = |stem: &str| format!("{stem}{ending}");
    let is_there = |stem: &str| is_taken(&whole(stem));

    // A title can be a file's name, with the extension.
    let titled = |text: &str| {
        let (title, its) = split_extension(text, false);
        as_name(if its.eq_ignore_ascii_case(extension) {
            title
        } else {
            text
        })
    };
    let said = told
        .names
        .iter()
        .filter_map(|(text, origin)| Some((titled(text)?, *origin)));
    let taken = told
        .taken
        .iter()
        .filter_map(|taken| Some((dated(stem, taken)?, Origin::Taken)));
    let put_right = tidied(stem, Namer::of(name, dir), is_there).map(|stem| (stem, Origin::Tidied));
    let versions = next_versions(stem, today, is_there);

    let mut ideas: Vec<Idea> = Vec::new();
    for (stem, origin) in taken.chain(said).chain(put_right).chain(versions) {
        let idea = whole(&stem);
        let is_new = |other: &str| !idea.to_lowercase().eq(&other.to_lowercase());
        let fits = !idea.ends_with(['.', ' ']) && idea.encode_utf16().count() <= MAX_NAME_UNITS;
        if fits && is_new(name) && ideas.iter().all(|other| is_new(&other.name)) && !is_taken(&idea) {
            ideas.push(Idea { name: idea, origin });
        }
        if ideas.len() == MOST {
            break;
        }
    }
    ideas
}

/// Who gives items of a kind their names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Namer {
    /// The camera, until a person does: a picture or a video.
    Camera,
    /// A person: a document, a song or a note.
    Person,
    /// A program or its maker, and programs look for the item by that name: code, libraries, archives and folders.
    Program,
}

impl Namer {
    /// Who names items such as the one called `name`, a folder when `dir`.
    fn of(name: &str, dir: bool) -> Self {
        let group = kind_of_name(name).group;
        let (_, extension) = split_extension(name, dir);
        let is_note = NOTES.iter().any(|note| extension.eq_ignore_ascii_case(note));
        if dir {
            Self::Program
        } else if [TYPE_GROUPS.images, TYPE_GROUPS.video].contains(group) {
            Self::Camera
        } else if is_note || [TYPE_GROUPS.documents, TYPE_GROUPS.audio].contains(group) {
            Self::Person
        } else {
            Self::Program
        }
    }
}

/// `text` as a Windows file name without an extension, or `None` when nothing worth a name is left of it.
#[must_use]
pub fn as_name(text: &str) -> Option<String> {
    let name = fitting(text);
    let name = shorter(&name).trim_matches(|c: char| is_space(c) || matches!(c, '.' | '-' | '_' | ','));
    let lower = name.to_lowercase();
    let says_something = name.chars().filter(|c| c.is_alphanumeric()).nth(1).is_some()
        && name.chars().any(char::is_alphabetic)
        && !EMPTY_TITLES.contains(&lower.as_str())
        && !DEVICES.contains(&lower.as_str());
    says_something.then(|| name.to_owned())
}

/// What the names of several items have in common at their beginning, as a name for a folder of them: "Rome" for
/// "Rome 001.jpg" and "Rome 002.jpg", and the day of a camera's pictures. Each name comes with whether it is a folder's.
/// `None` when that isn't worth a name.
#[must_use]
pub fn in_common<'a>(names: impl IntoIterator<Item = (&'a str, bool)>) -> Option<String> {
    let stems: Vec<&str> = names
        .into_iter()
        .map(|(name, dir)| split_extension(name, dir).0)
        .collect();
    let (first, others) = stems.split_first()?;
    let alike = |(a, b): &(char, char)| a == b || a.to_lowercase().eq(b.to_lowercase());
    let same = |other: &&str| first.chars().zip(other.chars()).take_while(alike).count();
    let same = others.iter().map(same).min()?;
    let shared: String = first.chars().take(same).collect();
    // A word or a number that goes on in one of them isn't shared. Chinese and Japanese have no ends of words.
    let goes_on = |of: fn(char) -> bool| stems.iter().any(|stem| stem.chars().nth(same).is_some_and(of));
    let is_letter = |c: char| c.is_alphabetic() && c < '\u{2E80}';
    let mut shared = shared.as_str();
    if goes_on(is_letter) {
        shared = shared.trim_end_matches(is_letter);
    } else if goes_on(|c| c.is_ascii_digit()) {
        shared = shared.trim_end_matches(|c: char| c.is_ascii_digit());
        // The "Q" of "Q1" and the "S01E" of "S01E01" are nothing without their number.
        let before = shared.trim_end_matches(|c: char| c.is_ascii_digit() || is_letter(c));
        let word = shared.cut(before.len()..);
        if word.chars().count() == 1 || word.contains(|c: char| c.is_ascii_digit()) {
            shared = before;
        }
    }
    // The bracket of "Rome (1)" isn't closed in what is left.
    while let Some(open) = shared.rfind(['(', '[']) {
        if shared.cut(open..).contains([')', ']']) {
            break;
        }
        shared = shared.cut(..open);
    }
    let is_mark = |c: char| matches!(c, '\u{300}'..='\u{36F}');
    let shared = shared.trim_matches(|c: char| !(c.is_alphanumeric() || is_mark(c) || "()[]".contains(c)));
    let says_something = shared.chars().filter(|c| c.is_alphanumeric()).nth(1).is_some();
    // "IMG" is what a camera's names share, or "IMG_20240612", where the day is worth a name.
    if shared.contains(char::is_alphabetic) && is_from_a_camera(&format!("{shared} 000")) {
        return day_within(shared);
    }
    let is_a_device = DEVICES.contains(&shared.to_lowercase().as_str());
    (says_something && !is_a_device).then(|| shared.to_owned())
}

/// `text` with what no Windows name can have changed or left out, and one blank for each line break and run of blanks.
#[must_use]
pub fn fitting(text: &str) -> String {
    let mut name = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            // Between a clock's numbers, else after a word that goes on: "14:30" and "Glint: a file explorer".
            ':' if name.ends_with(|c: char| c.is_ascii_digit()) && chars.peek().is_some_and(char::is_ascii_digit) => {
                name.push('.');
            }
            // French has a blank before it too.
            ':' if chars.peek().is_some_and(|next| is_space(*next)) => {
                name.push_str(if name.ends_with(' ') { "-" } else { " -" });
            }
            ':' | '/' | '\\' | '|' => name.push('-'),
            '"' => name.push('\''),
            '?' | '*' | '<' | '>' => {}
            c if is_direction_control(c) => {}
            // What nobody sees in a name, and what no font has a sign for.
            '\u{AD}' | '\u{61C}' | '\u{200B}' | '\u{2060}' | '\u{FEFF}' | '\u{FFFD}' | '\u{E000}'..='\u{F8FF}' => {}
            c if is_space(c) || c.is_control() => {
                if !name.is_empty() && !name.ends_with(' ') {
                    name.push(' ');
                }
            }
            c => name.push(c),
        }
    }
    name
}

/// `name`, cut after a word when it is too long for a name.
fn shorter(name: &str) -> &str {
    let Some((end, _)) = name.char_indices().nth(LONGEST) else {
        return name;
    };
    let cut = name.cut(..end);
    // Chinese and Japanese have no blanks to cut at.
    match cut.rfind(' ') {
        Some(blank) if blank * 2 > end => cut.cut(..blank),
        _ => cut,
    }
}

/// The name of a photo or video by when it was taken: that alone in place of a camera's number, and its day before a name
/// that somebody gave it. `None` when the day is in the name already.
fn dated(stem: &str, (day, time): &(String, String)) -> Option<String> {
    if is_from_a_camera(stem) {
        return Some(format!("{day} {time}"));
    }
    // "3.8.26" is "03.08.26".
    let numbers = stem
        .split(|c: char| !c.is_ascii_digit())
        .filter(|number| !number.is_empty());
    let digits = numbers
        .map(|number| format!("{number:0>2}"))
        .collect::<Vec<_>>()
        .concat();
    let mut parts = day.split('-');
    let (year, month, date) = (parts.next()?, parts.next()?, parts.next()?);
    // As people write it in one country or another.
    let orders = |year| [[year, month, date], [date, month, year], [month, date, year]];
    let mut orders = [year, year.cut(2..)].into_iter().flat_map(orders);
    let is_said = orders.any(|order| digits.contains(&order.concat()));
    (!is_said).then(|| format!("{day} {stem}"))
}

/// Whether a camera, a phone or a messenger gave a picture or a video this name: it is a number, with nothing but their
/// own words around it.
fn is_from_a_camera(stem: &str) -> bool {
    let mut words = stem.split(|c: char| !c.is_alphabetic()).filter(|word| !word.is_empty());
    let digits = stem.chars().filter(char::is_ascii_digit).count();
    digits >= 3 && words.all(|word| CAMERAS.iter().any(|camera| word.eq_ignore_ascii_case(camera)))
}

/// `stem`, which `namer` gave, put right when something about it is wrong: escapes decoded, what a copy adds taken out,
/// and one blank between two words. A camera's number becomes the day and time that are in it. Only people mean a blank by
/// an underscore: what a program looks for by its name keeps its own. `is_there` says whether a name is taken.
fn tidied(stem: &str, namer: Namer, is_there: impl Fn(&str) -> bool) -> Option<String> {
    let decoded = String::from_utf8(percent_decode(stem)).unwrap_or_else(|_| stem.to_owned());
    let name = original(&decoded, is_there).unwrap_or(&decoded);
    if namer == Namer::Camera && is_from_a_camera(name) {
        return day_within(name).filter(|day| day != stem);
    }
    // A form's file name has "+" for its blanks, each between two words.
    let is_a_forms = || name.matches('+').count() > 1 && name.split('+').all(|word| !word.is_empty());
    let blank = if name.contains('_') {
        Some('_')
    } else {
        is_a_forms().then_some('+')
    };
    let name = match blank {
        Some(blank) if namer != Namer::Program && !decoded.contains(is_space) => fitting(&name.replace(blank, " ")),
        _ => fitting(name),
    };
    let name = name.trim_end();
    (!name.is_empty() && name != stem).then(|| name.to_owned())
}

/// The day in a camera's name, and the time or the number after it: "2026-12-23 14.03.12" of `IMG_20261223_140312`.
/// `None` when it has none.
fn day_within(stem: &str) -> Option<String> {
    let mut numbers = stem
        .split(|c: char| !c.is_ascii_digit())
        .filter(|number| !number.is_empty());
    let joined;
    let mut day = numbers.next()?;
    // Screenshots have it in parts already: "2026-12-23".
    if day.len() == 4 {
        joined = [Some(day), numbers.next(), numbers.next()]
            .into_iter()
            .flatten()
            .collect::<String>();
        day = &joined;
    }
    let day = NaiveDate::parse_from_str(day, "%Y%m%d").ok()?;
    if !(1990..2100).contains(&day.year()) {
        return None;
    }
    let rest: Vec<&str> = numbers.collect();
    let clock = rest.concat();
    let part = |text: &str, range: std::ops::Range<usize>| text.get(range)?.parse::<u32>().ok();
    let time = match (part(&clock, 0..2), part(&clock, 2..4), part(&clock, 4..6)) {
        (Some(hour @ 0..24), Some(minute @ 0..60), Some(second @ 0..60)) => {
            format!("{hour:02}.{minute:02}.{second:02}")
        }
        _ => rest.join(" "),
    };
    Some(format!("{day} {time}").trim_end().to_owned())
}

/// The name that `stem` is a copy of, as Windows, browsers and macOS name copies: "report" of "report - Copy (2)",
/// "report (1)" and "report copy". `None` when it is none. `is_there` says whether a name is taken.
fn original(stem: &str, is_there: impl Fn(&str) -> bool) -> Option<&str> {
    let mut rest = stem;
    while let Some(shorter) = without_number(rest).or_else(|| without_copy(rest, &is_there)) {
        rest = shorter;
    }
    (rest.len() < stem.len()).then_some(rest)
}

/// `stem` without the number in brackets that a browser or Windows put at its end ("report" of "report (1)"). `None` when
/// it has none: one of four digits is a year.
#[must_use]
pub fn without_number(stem: &str) -> Option<&str> {
    let (rest, number) = stem.strip_suffix(')')?.rsplit_once('(')?;
    let is_number = (1..=3).contains(&number.len()) && number.bytes().all(|b| b.is_ascii_digit());
    let rest = rest.trim_end();
    (is_number && !rest.is_empty()).then_some(rest)
}

/// `stem` without "copy" at its end, in any of the languages, and the dash before it. Without a dash, as macOS writes it,
/// the word may be a part of the name ("hard copy"): it is not when the name without it is taken, as `is_there` says.
fn without_copy(stem: &str, is_there: impl Fn(&str) -> bool) -> Option<&str> {
    // macOS counts without brackets: "report copy 2".
    let counted = stem.trim_end_matches(|c: char| c.is_ascii_digit());
    let stem = if counted.len() < stem.len() && counted.ends_with(' ') {
        counted.trim_end()
    } else {
        stem
    };
    let (before, word) = stem.rsplit_once(' ')?;
    let is_copy = COPY.iter().any(|copy| word.to_lowercase() == *copy);
    let rest = before.trim_end_matches([' ', '-', '–', '—']);
    let is_marked = before.len() > rest.len() || is_there(rest);
    (is_copy && !rest.is_empty() && is_marked).then_some(rest)
}

/// What a copy beside its original is mostly made for: the next version of it, or the state it has `today`. `is_there`
/// says whether a name is taken.
fn next_versions(stem: &str, today: &str, is_there: impl Fn(&str) -> bool) -> Vec<(String, Origin)> {
    let Some(base) = original(stem, &is_there).filter(|original| is_there(original)) else {
        return Vec::new();
    };
    // A number alone doesn't say that it is a copy: Windows gives one to a second new folder too, and a browser to what is
    // downloaded again.
    let added = stem.cut(base.len()..).to_lowercase();
    if !COPY.iter().any(|copy| added.contains(copy)) {
        return Vec::new();
    }
    let blank = if base.contains('_') && !base.contains(' ') {
        "_"
    } else {
        " "
    };
    let unversioned = format!("{base}{blank}v");
    let (before, number, width) = version(base).unwrap_or((&unversioned, 1, 1));
    let next = (number + 1..)
        .take(MOST_VERSIONS)
        .map(|number| format!("{before}{number:0width$}"))
        .find(|name| !is_there(name));
    let dated = (!base.contains(today)).then(|| format!("{base}{blank}{today}"));
    let next = next.map(|name| (name, Origin::Version));
    next.into_iter()
        .chain(dated.map(|name| (name, Origin::Dated)))
        .collect()
}

/// The version that `stem` ends in, "v3" or "V03" after a blank or a sign: what is before its number, the number and
/// how many digits it is written in.
fn version(stem: &str) -> Option<(&str, usize, usize)> {
    let before = stem.trim_end_matches(|c: char| c.is_ascii_digit());
    let digits = stem.cut(before.len()..);
    let sign = before.strip_suffix(['v', 'V'])?;
    let stands_alone = sign.is_empty() || sign.ends_with([' ', '_', '-', '.', '(']);
    // A longer number is a day or a build.
    if !stands_alone || digits.len() > 3 {
        return None;
    }
    Some((before, digits.parse().ok()?, digits.len()))
}

#[cfg(test)]
mod tests;
