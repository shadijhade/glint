//! The rules, the items and the pure working out of the new names.

use crate::kit::prelude::*;
use crate::platform::local_time::local_system_time;
use crate::t;
use glint_core::batch_rename::RenamePair;
use glint_model::calendar::civil_from_days;
use glint_model::entries::FileEntry;
use glint_model::paths::{MAX_NAME_UNITS, base_name, extension_start, into_text, join_path, parent_path};
use glint_model::store::{MatchOptions, SearchOptions};
use glint_model::text::{escape_regex, is_space, replace_text, trim};
use std::collections::{HashMap, HashSet};

/// What the case option does to the new name (`CaseMode`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum CaseMode {
    /// "Same case".
    #[default]
    None,
    Lower,
    Upper,
    Title,
    Snake,
    Kebab,
}

impl CaseMode {
    /// Every mode, in the order the list has them.
    pub const ALL: [CaseMode; 6] = [
        CaseMode::None,
        CaseMode::Lower,
        CaseMode::Upper,
        CaseMode::Title,
        CaseMode::Snake,
        CaseMode::Kebab,
    ];

    /// The option's label.
    pub(super) fn label(self) -> SharedString {
        match self {
            CaseMode::None => t!("Same case"),
            CaseMode::Lower => t!("lowercase"),
            CaseMode::Upper => t!("UPPERCASE"),
            CaseMode::Title => t!("Title Case"),
            CaseMode::Snake => t!("snake_case"),
            CaseMode::Kebab => t!("kebab-case"),
        }
    }
}

/// Everything the person has set in the dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rules {
    /// Step 1: text (or a pattern) to find in each name's stem, and what replaces it. A pattern is the regex crate's
    /// (through `glint_model::text`), with `$1`, `$&` and `$<name>` in the replacement; lookaround and back-references
    /// are refused (the error is shown and nothing is renamed), and `\d`, `\w` and `\b` are Unicode-aware.
    pub find: String,
    pub replace: String,
    pub use_regex: bool,
    pub case_sensitive: bool,
    /// Step 2: the new name, with `{name}`, `{n}`... in it.
    pub pattern: String,
    pub case_mode: CaseMode,
    /// What `{n}` starts at, and how much it grows by each item.
    pub start: i64,
    pub step: i64,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            find: String::new(),
            replace: String::new(),
            use_regex: false,
            case_sensitive: false,
            pattern: "{name}".to_string(),
            case_mode: CaseMode::None,
            start: 1,
            step: 1,
        }
    }
}

/// An item to rename: what the preview needs of a file entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub path: String,
    pub name: String,
    pub dir: bool,
    /// Unix milliseconds; 0 when unknown.
    pub modified: i64,
}

impl Item {
    /// An item from a listing's entry.
    #[must_use]
    pub fn from_entry(entry: &FileEntry) -> Self {
        Self {
            // The batch rename names its items by text.
            path: into_text(entry.path.clone()),
            name: entry.name.clone(),
            dir: entry.dir,
            modified: entry.modified,
        }
    }

    /// An item known only by its path (not in the folder on screen): a file, with no date.
    #[must_use]
    pub fn from_path(path: &str) -> Self {
        Self {
            path: path.to_string(),
            name: base_name(path).to_string(),
            dir: false,
            modified: 0,
        }
    }
}

/// A photo's or song's details, as the pattern's `{taken}`, `{camera}`... read them (glint-core's
/// `MediaDetails`, less what a name doesn't use).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Media {
    /// When it was taken, by the clock that the camera had there.
    pub taken: Option<Moment>,
    pub camera: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub title: Option<String>,
    pub track: Option<u32>,
}

impl From<glint_core::media::MediaDetails> for Media {
    fn from(details: glint_core::media::MediaDetails) -> Self {
        // The zone the camera was in can be another than this PC's. A video tells only the moment.
        let clock = details
            .clock
            .map(|clock| Moment::utc(clock.and_utc().timestamp_millis()));
        let here = details.taken.filter(|&ms| ms != 0.0).and_then(whole_ms);
        Self {
            taken: clock.or_else(|| here.map(Moment::local)),
            camera: details.camera,
            artist: details.artist,
            album: details.album,
            title: details.title,
            track: details.track,
        }
    }
}

/// The tokens a pattern can hold, in the order the dialog offers them (`TOKENS`). `{date}`, `{now}` and `{taken}`
/// also take a format after a colon: `{now:yyyyMMdd_HHmm}` ([`format_moment`]).
pub(super) const TOKENS: [&str; 16] = [
    "{name}", "{ext}", "{n}", "{nn}", "{nnn}", "{date}", "{now}", "{parent}", "{label}", "{tags}", "{taken}",
    "{camera}", "{artist}", "{album}", "{title}", "{track}",
];

/// The tokens that are read from the items' marks (their label and tags): asking for them reads the marks once.
const MARK_TOKENS: [&str; 2] = ["{label}", "{tags}"];

/// Whether a pattern asks for an item's label or tags.
pub(super) fn wants_marks(pattern: &str) -> bool {
    MARK_TOKENS.iter().any(|token| pattern.contains(token))
}

/// An item's label as it is shown (a 0.16 color tag reads as its label, a renamed label by its new name) and its
/// tags with a space between, less the one shown as the label.
pub(super) fn mark_text(labels: &[glint_model::marks::Label], marks: &glint_model::marks::Marks) -> (String, String) {
    let shown = glint_model::marks::shown(labels, marks);
    (shown.label.unwrap_or_default(), shown.tags.join(" "))
}

/// What `{label}` and `{tags}` stand for, by path: the label as shown, and the tags with a space between.
pub(super) type MarkText = HashMap<String, (String, String)>;

/// The tokens that are read from inside the files (EXIF, songs' tags): asking for them reads the files once.
const DETAIL_TOKENS: [&str; 6] = ["{taken}", "{camera}", "{artist}", "{album}", "{title}", "{track}"];

/// Whether a pattern asks for something read from inside the files (`DETAILS.test(pattern)`).
pub(super) fn wants_details(pattern: &str) -> bool {
    // `{taken}` also comes with a format: `{taken:yyyyMMdd}`.
    pattern.contains("{taken:") || DETAIL_TOKENS.iter().any(|token| pattern.contains(token))
}

/// What a token stands for, as its tooltip says.
pub(super) fn token_help(token: &str) -> SharedString {
    match token {
        "{name}" => t!("Original stem"),
        "{ext}" => t!("Extension"),
        "{n}" => t!("1, 2, 3…"),
        "{nn}" => t!("01, 02, 03…"),
        "{nnn}" => t!("001, 002…"),
        // The example as a value: `t!` would read its braces as a blank to fill.
        "{date}" => t!(
            "Date modified, YYYY-MM-DD; with a format of your own: {example}",
            example = "{date:yyyyMMdd_HHmm}"
        ),
        "{now}" => t!(
            "Today, YYYY-MM-DD; the time now with a format of your own: {example}",
            example = "{now:yyyyMMdd_HHmm}"
        ),
        "{parent}" => t!("Folder name"),
        "{label}" => t!("The item's label"),
        "{tags}" => t!("The item's tags, with a space between"),
        "{taken}" => t!("Date a photo or video was taken (YYYY-MM-DD), else its date"),
        "{camera}" => t!("The camera a photo was taken with"),
        "{artist}" => t!("A song's artist"),
        "{album}" => t!("A song's album"),
        "{title}" => t!("A song's title"),
        "{track}" => t!("A song's track number: 01, 02…"),
        _ => SharedString::default(),
    }
}

/// Why a new name can't be used: the name itself, or one of the two collisions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Conflict {
    /// `Name cannot be empty`
    Empty,
    /// Longer than Windows lets a name be.
    TooLong,
    /// `Cannot end with space or period`
    EndsWithSpaceOrPeriod,
    /// `Contains invalid Windows characters`
    InvalidCharacters,
    /// `Reserved Windows device name`
    ReservedName,
    /// `Duplicate target name in batch`
    Duplicate,
    /// `Already exists in folder`
    Exists,
}

impl Conflict {
    /// What the badge says.
    pub fn message(self) -> SharedString {
        match self {
            Conflict::Empty => t!("Name cannot be empty"),
            Conflict::TooLong => t!("Longer than 255 characters"),
            Conflict::EndsWithSpaceOrPeriod => t!("Cannot end with space or period"),
            Conflict::InvalidCharacters => t!("Contains invalid Windows characters"),
            Conflict::ReservedName => t!("Reserved Windows device name"),
            Conflict::Duplicate => t!("Duplicate target name in batch"),
            Conflict::Exists => t!("Already exists in folder"),
        }
    }
}

/// One item's line in the preview.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// Where it is now, and where the rules would put it.
    pub from: String,
    pub to: String,
    pub name: String,
    pub new_name: String,
    pub changed: bool,
    pub conflict: Option<Conflict>,
}

/// The preview of every new name (`simulation`).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Simulation {
    pub rows: Vec<Row>,
    /// Why the find pattern isn't a pattern, when it isn't. Nothing is replaced then.
    pub regex_error: Option<PatternError>,
    pub changed_count: usize,
    pub conflict_count: usize,
}

impl Simulation {
    /// The renames to ask core for: the items whose name changes.
    pub fn pairs(&self) -> Vec<RenamePair> {
        self.rows
            .iter()
            .filter(|row| row.changed)
            .map(|row| RenamePair {
                from: row.from.clone(),
                to: row.to.clone(),
            })
            .collect()
    }
}

/// A file's name split into the part the rules work on and its extension: folders have no extension, and a dot at the
/// very start (".gitignore") starts the name rather than an extension.
pub(super) fn split_stem_ext(name: &str, dir: bool) -> (&str, &str) {
    glint_model::paths::split_extension(name, dir)
}

/// The words of `text` for the case options: a lower-case letter or digit followed by a capital splits
/// there ("myFile" is "my File"), then spaces, `_`, `-` and `.` separate.
pub(super) fn words(text: &str) -> Vec<String> {
    let mut spaced = String::with_capacity(text.len() + 4);
    let mut previous: Option<char> = None;
    for c in text.chars() {
        if previous.is_some_and(|p| (p.is_ascii_lowercase() || p.is_ascii_digit()) && c.is_ascii_uppercase()) {
            spaced.push(' ');
        }
        spaced.push(c);
        previous = Some(c);
    }
    spaced
        .split(|c: char| is_space(c) || matches!(c, '_' | '-' | '.'))
        .filter(|word| !word.is_empty())
        .map(str::to_string)
        .collect()
}

/// `text` in the chosen case.
pub(super) fn transform_case(text: &str, mode: CaseMode) -> String {
    if mode == CaseMode::None || text.is_empty() {
        return text.to_string();
    }
    match mode {
        CaseMode::Lower => return text.to_lowercase(),
        CaseMode::Upper => return text.to_uppercase(),
        _ => {}
    }
    let words = words(text);
    if words.is_empty() {
        return text.to_string();
    }
    match mode {
        CaseMode::Title => words
            .iter()
            .map(|word| {
                let mut chars = word.chars();
                let first: String = chars.next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
                format!("{first}{}", chars.as_str().to_lowercase())
            })
            .collect::<Vec<_>>()
            .join(" "),
        CaseMode::Snake => words.iter().map(|w| w.to_lowercase()).collect::<Vec<_>>().join("_"),
        CaseMode::Kebab => words.iter().map(|w| w.to_lowercase()).collect::<Vec<_>>().join("-"),
        _ => text.to_string(),
    }
}

/// A whole new name, extension included, in the chosen case. The word styles leave the extension and its dot as they
/// are, because their separators would take the dot.
fn case_with_extension(name: &str, mode: CaseMode, dir: bool) -> String {
    let by_words = matches!(mode, CaseMode::Title | CaseMode::Snake | CaseMode::Kebab);
    match extension_start(name, dir)
        .filter(|_| by_words)
        .and_then(|dot| name.split_at_checked(dot))
    {
        Some((stem, extension)) => format!("{}{extension}", transform_case(stem, mode)),
        None => transform_case(name, mode),
    }
}

/// A moment as a calendar and a clock show it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Moment {
    pub year: i64,
    /// 1-12.
    pub month: u32,
    /// 1-31.
    pub day: u32,
    /// 0-23.
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
}

impl Moment {
    /// `ms` (Unix milliseconds) in local time, by Windows' own time zone rules. 0 ("unknown") is the epoch itself,
    /// and a moment Windows can't convert is in UTC.
    pub(super) fn local(ms: i64) -> Moment {
        if ms == 0 {
            return Moment::utc(0);
        }
        local_system_time(ms).map_or_else(
            || Moment::utc(ms),
            |local| Moment {
                year: i64::from(local.wYear),
                month: u32::from(local.wMonth),
                day: u32::from(local.wDay),
                hour: u32::from(local.wHour),
                minute: u32::from(local.wMinute),
                second: u32::from(local.wSecond),
            },
        )
    }

    /// `ms` (Unix milliseconds) in UTC.
    pub(super) fn utc(ms: i64) -> Moment {
        let (year, month, day) = civil_from_days(ms.div_euclid(86_400_000));
        // Below a day's 86,400 seconds, so every part fits.
        let seconds = u32::try_from(ms.rem_euclid(86_400_000) / 1000).unwrap_or(0);
        Moment {
            year,
            month,
            day,
            hour: seconds / 3600,
            minute: seconds / 60 % 60,
            second: seconds % 60,
        }
    }
}

/// `YYYY-MM-DD` of a moment.
pub(super) fn iso_date(at: Moment) -> String {
    format!("{}-{:02}-{:02}", at.year, at.month, at.day)
}

/// `format` with its date and time letters filled in from `at`, as Windows' own date formats write them: `yyyy` the
/// year (`yy` its last two digits), `MM` the month, `dd` the day, `HH` the hour of 24, `mm` the minute and `ss` the
/// second, each in two digits; a single `M`, `d`, `H`, `m` or `s` leaves out the leading zero. Anything else stays as
/// it is: `yyyy年MM月dd日` is `2026年12月05日`.
pub(super) fn format_moment(at: Moment, format: &str) -> String {
    let mut out = String::with_capacity(format.len() + 4);
    let mut chars = format.chars().peekable();
    while let Some(c) = chars.next() {
        let mut run = 1usize;
        while chars.next_if_eq(&c).is_some() {
            run += 1;
        }
        let number = |value: u32| {
            if run == 1 {
                value.to_string()
            } else {
                format!("{value:02}")
            }
        };
        let part = match c {
            'y' if run == 2 => format!("{:02}", at.year.rem_euclid(100)),
            'y' => format!("{:04}", at.year),
            'M' => number(at.month),
            'd' => number(at.day),
            'H' => number(at.hour),
            'm' => number(at.minute),
            's' => number(at.second),
            _ => std::iter::repeat_n(c, run).collect(),
        };
        out.push_str(&part);
    }
    out
}

/// What an item's dates stand for: `{date}` its last change, `{taken}` when a photo or video was taken (else its last
/// change) and `{now}` the moment the names are worked out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Moments {
    pub date: Moment,
    pub taken: Moment,
    pub now: Moment,
}

/// `text` with each `{date}`, `{taken}` and `{now}` in it as a date (`YYYY-MM-DD`), or in a format of its own
/// after a colon (`{date:yyyyMMdd_HHmm}`, see [`format_moment`]). Any other brace is left as it is.
pub(super) fn put_moments(text: &str, moments: Moments) -> String {
    let words = [("date", moments.date), ("taken", moments.taken), ("now", moments.now)];
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('{') {
        out.push_str(before);
        if let Some((value, tail)) = words.iter().find_map(|&(word, at)| moment_token(after, word, at)) {
            out.push_str(&value);
            rest = tail;
        } else {
            out.push('{');
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

/// The token `word` at the start of `after` (what follows a `{`) as the moment `ms`, and what comes after the token;
/// `None` when it doesn't start there.
fn moment_token<'a>(after: &'a str, word: &str, at: Moment) -> Option<(String, &'a str)> {
    let tail = after.strip_prefix(word)?;
    if let Some(tail) = tail.strip_prefix('}') {
        return Some((iso_date(at), tail));
    }
    let (format, tail) = tail.strip_prefix(':')?.split_once('}')?;
    Some((format_moment(at, format), tail))
}

/// A float of milliseconds as whole ones, or `None` for what no date can be made of.
fn whole_ms(ms: f64) -> Option<i64> {
    // 9e15 ms is beyond any date a file has; inside it the cast cannot saturate.
    (ms.is_finite() && ms.abs() < 9.0e15).then_some(glint_model::num::saturating_i64(ms))
}

/// The device names Windows keeps (`RESERVED_DOS`).
const RESERVED_DOS: [&str; 22] = [
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8", "COM9", "LPT1", "LPT2",
    "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// Whether `c` can't be in a Windows file name.
fn is_invalid_name_char(c: char) -> bool {
    matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') || u32::from(c) < 0x20
}

/// Why `name` can't be a Windows file name, if it can't.
pub(super) fn validate_target_name(name: &str) -> Option<Conflict> {
    if name.is_empty() || name == "." || name == ".." {
        return Some(Conflict::Empty);
    }
    if name.encode_utf16().count() > MAX_NAME_UNITS {
        return Some(Conflict::TooLong);
    }
    if name.ends_with(' ') || name.ends_with('.') {
        return Some(Conflict::EndsWithSpaceOrPeriod);
    }
    if name.chars().any(is_invalid_name_char) {
        return Some(Conflict::InvalidCharacters);
    }
    let stem = name.split('.').next().unwrap_or("").to_uppercase();
    RESERVED_DOS.contains(&stem.as_str()).then_some(Conflict::ReservedName)
}

/// A detail as part of a name: the characters Windows refuses in one become `_` (`safe`).
fn safe(text: Option<&str>) -> String {
    let replaced: String = text
        .unwrap_or("")
        .chars()
        .map(|c| if is_invalid_name_char(c) { '_' } else { c })
        .collect();
    trim(&replaced).to_string()
}

/// `String(n).padStart(width, "0")`: a sign is padded like any other character ("-5" is "0-5").
pub(super) fn pad_start(number: i128, width: usize) -> String {
    let text = number.to_string();
    let len = text.chars().count();
    if len >= width {
        text
    } else {
        format!("{}{text}", "0".repeat(width - len))
    }
}

/// A find pattern that isn't a valid regular expression. It keeps the regex crate's message (its last "error: ..."
/// line, without the drawing of the pattern) as text, because glint-views doesn't depend on that crate to name its
/// error.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{message}")]
pub struct PatternError {
    message: String,
}

impl PatternError {
    fn of(error: &impl std::fmt::Display) -> Self {
        let error = error.to_string();
        let message = error
            .lines()
            .rev()
            .find_map(|line| line.strip_prefix("error: "))
            .unwrap_or_else(|| error.trim())
            .to_string();
        PatternError { message }
    }
}

/// Step 1 on every stem: the find text (or pattern) replaced by the replacement.
///
/// Ignoring case is `(?i)` in front of the pattern, because the search code's own smart case (a capital means exact) is
/// not the same thing. Plain text is escaped and its replacement's `$` doubled, so a `$` in a name (price$&tax.txt)
/// stays a `$`. The stems go through one compile of the pattern, one per line, which is how `replace_text` reads a text
/// without a newline in its query.
///
/// # Errors
/// When the pattern isn't a valid regular expression.
fn find_and_replace(stems: &[&str], rules: &Rules) -> Result<Vec<String>, PatternError> {
    if rules.find.is_empty() {
        return Ok(stems.iter().map(ToString::to_string).collect());
    }
    let case = if rules.case_sensitive { "" } else { "(?i)" };
    let (query, replacement) = if rules.use_regex {
        (format!("{case}{}", rules.find), rules.replace.clone())
    } else {
        (
            format!("{case}{}", escape_regex(&rules.find)),
            rules.replace.replace('$', "$$"),
        )
    };
    let options = SearchOptions {
        matching: MatchOptions {
            case_sensitive: rules.case_sensitive,
            regex: true,
            ..MatchOptions::default()
        },
        ..SearchOptions::default()
    };
    let one = |text: &str| replace_text(text, &query, &options, &replacement).map_err(|e| PatternError::of(&e));
    // A stem has no newline, so none of the lines run into each other. A pattern with a newline in it
    // would read the lines as one text: those go stem by stem.
    if !query.contains('\n') {
        let joined = stems.join("\n");
        let replaced = one(&joined)?;
        let lines: Vec<String> = replaced.split('\n').map(str::to_string).collect();
        if lines.len() == stems.len() {
            return Ok(lines);
        }
    }
    stems.iter().map(|stem| one(stem)).collect()
}

/// `built` with `{label}` and `{tags}` filled in.
///
/// They are part of the name as any is, not `safe`d: one with `/` or `:` makes a name the row refuses
/// (`InvalidCharacters`) rather than a path into another folder. Many items have neither, so an empty one takes a
/// space beside it along: `{label} {name}` is `report.pdf`, not ` report.pdf`.
fn put_marks(mut built: String, label: &str, tags: &str) -> String {
    for (token, value) in [("{label}", label), ("{tags}", tags)] {
        built = if value.is_empty() {
            built
                .replace(&format!("{token} "), "")
                .replace(&format!(" {token}"), "")
                .replace(token, "")
        } else {
            built.replace(token, value)
        };
    }
    built
}

/// The preview of `items` with `names` as their new ones, in the same order, each with what is wrong with it (a name
/// Windows refuses, two items landing on one path, or a name already in the folder).
pub(super) fn simulation_of(items: &[Item], names: Vec<String>, existing: &HashSet<String>) -> Simulation {
    let place = |(item, name): (&Item, &String)| join_path(&parent_path(&item.path), name);
    let places: Vec<String> = items.iter().zip(&names).map(place).collect();
    // How many items land on each path (case-insensitively), to spot two becoming one.
    let mut counts: HashMap<String, usize> = HashMap::new();
    for to in &places {
        *counts.entry(to.to_lowercase()).or_insert(0) += 1;
    }
    let rows: Vec<Row> = items
        .iter()
        .zip(names)
        .zip(places)
        .map(|((item, new_name), to)| {
            let changed = new_name != item.name;
            // A name that stays is nobody's mistake here, however odd: "aux.c", or a folder's that ends in a dot.
            let wrong = if changed { validate_target_name(&new_name) } else { None };
            let conflict = wrong.or_else(|| {
                if counts.get(&to.to_lowercase()).copied().unwrap_or(0) > 1 {
                    Some(Conflict::Duplicate)
                } else if changed && existing.contains(&new_name.to_lowercase()) {
                    Some(Conflict::Exists)
                } else {
                    None
                }
            });
            Row {
                from: item.path.clone(),
                to,
                name: item.name.clone(),
                new_name,
                changed,
                conflict,
            }
        })
        .collect();
    Simulation {
        changed_count: rows.iter().filter(|r| r.changed).count(),
        conflict_count: rows.iter().filter(|r| r.conflict.is_some()).count(),
        rows,
        regex_error: None,
    }
}

/// What the box of As text starts with: the names as they are, one on each line, without the files' extensions.
pub(super) fn names_as_text(items: &[Item]) -> String {
    let stems = items.iter().map(|item| split_stem_ext(&item.name, item.dir).0);
    stems.collect::<Vec<&str>>().join("\n")
}

/// How the lines of a text go with the items.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Lines {
    /// Each has the name of one item, in the items' order: how many there are.
    InOrder(usize),
    /// Two columns of a table, the old name and the new one, in any order: how many of the items are in it.
    Table(usize),
}

impl Lines {
    /// Whether it is clear which name is for which of `total` items.
    pub(super) fn fit(self, total: usize) -> bool {
        match self {
            Lines::InOrder(names) => names == total,
            Lines::Table(found) => found > 0,
        }
    }
}

/// The names that `text` gives `items`, and how its lines go with them. A tab in every line makes it a table, as no name can
/// have one. The empty lines at the end don't count, as a copied column ends with one. An item that has no line, or nothing
/// in the second column, keeps its name.
pub(super) fn names_from(text: &str, items: &[Item]) -> (Vec<String>, Lines) {
    let mut lines: Vec<&str> = text.lines().collect();
    while lines.last().is_some_and(|line| trim(line).is_empty()) {
        lines.pop();
    }
    let columns = lines.iter().map(|line| {
        let mut cells = line.split('\t');
        Some((trim(cells.next()?).to_lowercase(), cells.next()?))
    });
    let table: Option<HashMap<String, &str>> = columns.collect();
    let Some(table) = table.filter(|table| !table.is_empty()) else {
        let named = |(at, item): (usize, &Item)| {
            lines
                .get(at)
                .map_or_else(|| item.name.clone(), |line| name_on(line, item))
        };
        return (
            items.iter().enumerate().map(named).collect(),
            Lines::InOrder(lines.len()),
        );
    };
    let mut found = 0;
    let mut names = Vec::with_capacity(items.len());
    for item in items {
        let (stem, _) = split_stem_ext(&item.name, item.dir);
        let new = table
            .get(&item.name.to_lowercase())
            .or_else(|| table.get(&stem.to_lowercase()));
        found += usize::from(new.is_some());
        let new = new.map(|new| name_on(new, item)).filter(|name| !name.is_empty());
        names.push(new.unwrap_or_else(|| item.name.clone()));
    }
    (names, Lines::Table(found))
}

/// The name that `line` gives `item`. A file keeps its extension, whether the line has it or not.
fn name_on(line: &str, item: &Item) -> String {
    let (stem, ext) = split_stem_ext(&item.name, item.dir);
    if line == stem {
        return item.name.clone();
    }
    let line = trim(line);
    let has_it = ext.is_empty() || split_stem_ext(line, item.dir).1.eq_ignore_ascii_case(ext);
    if line.is_empty() || has_it {
        line.to_string()
    } else {
        format!("{line}.{ext}")
    }
}

/// Works out every item's new name, and what is wrong with it (`simulation`).
///
/// `existing` holds the lower-cased names already in the folder that aren't among the items. `media` holds
/// the items' details by path, once read (`None` while they are being read or not wanted). `now` (Unix milliseconds)
/// is what `{now}` stands for.
pub(super) fn simulate(
    items: &[Item],
    existing: &HashSet<String>,
    rules: &Rules,
    media: Option<&HashMap<String, Option<Media>>>,
    marks: Option<&MarkText>,
    now: i64,
) -> Simulation {
    let parts: Vec<(&str, &str)> = items.iter().map(|i| split_stem_ext(&i.name, i.dir)).collect();
    let stems: Vec<&str> = parts.iter().map(|(stem, _)| *stem).collect();
    let (replaced, regex_error) = match find_and_replace(&stems, rules) {
        Ok(replaced) => (replaced, None),
        Err(error) => (stems.iter().map(ToString::to_string).collect(), Some(error)),
    };

    let pattern_has_ext = rules.pattern.contains("{ext}");
    let now = Moment::local(now);
    let mut names = Vec::with_capacity(items.len());
    for (idx, item) in items.iter().enumerate() {
        let ext = parts.get(idx).map_or("", |(_, ext)| *ext);
        let stem = replaced.get(idx).map_or("", String::as_str);
        let seq = i128::from(rules.start) + i128::try_from(idx).unwrap_or(0) * i128::from(rules.step);
        let parent = base_name(&parent_path(&item.path)).to_string();
        let details = media.and_then(|m| m.get(&item.path)).and_then(Option::as_ref);
        let (label, tags) = marks
            .and_then(|m| m.get(&item.path))
            .map_or(("", ""), |(label, tags)| (label.as_str(), tags.as_str()));

        // The tokens one after the other: a token that a stem or an earlier token brought in is replaced too, so a stem
        // with "{n}" in it gets numbered.
        let date = Moment::local(item.modified);
        let moments = Moments {
            date,
            taken: details.and_then(|d| d.taken).unwrap_or(date),
            now,
        };
        let track = details
            .and_then(|d| d.track)
            .filter(|&n| n != 0)
            .map_or_else(String::new, |n| pad_start(i128::from(n), 2));
        let numbered = rules
            .pattern
            .replace("{name}", stem)
            .replace("{ext}", ext)
            .replace("{nnn}", &pad_start(seq, 3))
            .replace("{nn}", &pad_start(seq, 2))
            .replace("{n}", &seq.to_string());
        let mut built = put_moments(&numbered, moments)
            .replace("{parent}", &parent)
            .replace("{camera}", &safe(details.and_then(|d| d.camera.as_deref())))
            .replace("{artist}", &safe(details.and_then(|d| d.artist.as_deref())))
            .replace("{album}", &safe(details.and_then(|d| d.album.as_deref())))
            .replace("{title}", &safe(details.and_then(|d| d.title.as_deref())))
            .replace("{track}", &track);
        built = put_marks(built, label, tags);
        names.push(if pattern_has_ext {
            case_with_extension(&built, rules.case_mode, item.dir)
        } else if ext.is_empty() {
            transform_case(&built, rules.case_mode)
        } else {
            format!("{}.{ext}", transform_case(&built, rules.case_mode))
        });
    }
    Simulation {
        regex_error,
        ..simulation_of(items, names, existing)
    }
}
