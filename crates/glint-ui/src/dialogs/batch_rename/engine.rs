//! The rules, the items and the pure working out of the new names.

use crate::kit::prelude::*;
use crate::t;
use glint_core::batch_rename::RenamePair;
use glint_model::entries::FileEntry;
use glint_model::paths::{base_name, join_path, parent_path};
use glint_model::store::{MatchOptions, SearchOptions};
use glint_model::text::{escape_regex, is_space, replace_text, trim};
use std::collections::{HashMap, HashSet};

// ---- The rules ------------------------------------------------------------------------------------------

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
    /// Step 1: text (or a pattern) to find in each name's stem, and what replaces it.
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
    pub fn from_entry(entry: &FileEntry) -> Self {
        Self {
            path: entry.path.clone(),
            name: entry.name.clone(),
            dir: entry.dir,
            modified: entry.modified,
        }
    }

    /// An item known only by its path (not in the folder on screen): a file, with no date.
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
    /// When it was taken, Unix milliseconds.
    pub taken: Option<f64>,
    pub camera: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub title: Option<String>,
    pub track: Option<u32>,
}

impl From<glint_core::media::MediaDetails> for Media {
    fn from(details: glint_core::media::MediaDetails) -> Self {
        Self {
            taken: details.taken,
            camera: details.camera,
            artist: details.artist,
            album: details.album,
            title: details.title,
            track: details.track,
        }
    }
}

/// The tokens a pattern can hold, in the order the dialog offers them (`TOKENS`).
pub const TOKENS: [&str; 15] = [
    "{name}", "{ext}", "{n}", "{nn}", "{nnn}", "{date}", "{parent}", "{label}", "{tags}", "{taken}", "{camera}",
    "{artist}", "{album}", "{title}", "{track}",
];

/// The tokens that are read from the items' marks (their label and tags): asking for them reads the marks once.
const MARK_TOKENS: [&str; 2] = ["{label}", "{tags}"];

/// Whether a pattern asks for an item's label or tags.
pub fn wants_marks(pattern: &str) -> bool {
    MARK_TOKENS.iter().any(|token| pattern.contains(token))
}

/// An item's label as it is shown (a 0.16 color tag reads as its label, a renamed label by its new name) and its
/// tags with a space between, less the one shown as the label.
pub fn mark_text(labels: &[glint_model::marks::Label], marks: &glint_model::marks::Marks) -> (String, String) {
    let shown = glint_model::marks::shown(labels, marks);
    (shown.label.unwrap_or_default(), shown.tags.join(" "))
}

/// What `{label}` and `{tags}` stand for, by path: the label as shown, and the tags with a space between.
pub type MarkText = HashMap<String, (String, String)>;

/// The tokens that are read from inside the files (EXIF, songs' tags): asking for them reads the files once.
const DETAIL_TOKENS: [&str; 6] = ["{taken}", "{camera}", "{artist}", "{album}", "{title}", "{track}"];

/// Whether a pattern asks for something read from inside the files (`DETAILS.test(pattern)`).
pub fn wants_details(pattern: &str) -> bool {
    DETAIL_TOKENS.iter().any(|token| pattern.contains(token))
}

/// What a token stands for, as its tooltip says.
pub(super) fn token_help(token: &str) -> SharedString {
    match token {
        "{name}" => t!("Original stem"),
        "{ext}" => t!("Extension"),
        "{n}" => t!("1, 2, 3…"),
        "{nn}" => t!("01, 02, 03…"),
        "{nnn}" => t!("001, 002…"),
        "{date}" => t!("YYYY-MM-DD"),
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

// ---- Working out the new names --------------------------------------------------------------------------

/// Why a new name can't be used: the name itself, or one of the two collisions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Conflict {
    /// `Name cannot be empty`
    Empty,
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
    pub regex_error: Option<String>,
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
pub fn split_stem_ext(name: &str, dir: bool) -> (&str, &str) {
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
pub fn transform_case(text: &str, mode: CaseMode) -> String {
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

/// Days since 1970-01-01 as a calendar date (Howard Hinnant's algorithm): year, month 1-12, day 1-31.
pub(super) fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let mp = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    // `day` is 1..=31 and `month` 1..=12 by construction.
    (year, u32::try_from(month).unwrap_or(1), u32::try_from(day).unwrap_or(1))
}

/// The local calendar date of a moment, from Windows' own time zone rules (what JS's `getFullYear()`,
/// `getMonth()` and `getDate()` read). `None` when Windows can't convert it.
fn local_date(ms: i64) -> Option<(i64, u32, u32)> {
    use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
    // FILETIME counts 100 ns from 1601.
    let ticks = u64::try_from(ms.checked_add(11_644_473_600_000)?)
        .ok()?
        .checked_mul(10_000)?;
    let file_time = FILETIME {
        dwLowDateTime: u32::try_from(ticks & 0xFFFF_FFFF).ok()?,
        dwHighDateTime: u32::try_from(ticks >> 32).ok()?,
    };
    let (mut utc, mut local) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    // SAFETY: every pointer is to a live local; the calls only read the first and write the second.
    unsafe {
        FileTimeToSystemTime(&raw const file_time, &raw mut utc).ok()?;
        SystemTimeToTzSpecificLocalTime(None, &raw const utc, &raw mut local).ok()?;
    }
    Some((i64::from(local.wYear), u32::from(local.wMonth), u32::from(local.wDay)))
}

/// `YYYY-MM-DD` of a moment in local time; 0 ("unknown") is 1970-01-01.
pub fn iso_date(ms: i64) -> String {
    if ms == 0 {
        return "1970-01-01".to_string();
    }
    let (year, month, day) = local_date(ms).unwrap_or_else(|| civil_from_days(ms.div_euclid(86_400_000)));
    format!("{year}-{month:02}-{day:02}")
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
pub fn validate_target_name(name: &str) -> Option<Conflict> {
    if name.is_empty() || name == "." || name == ".." {
        return Some(Conflict::Empty);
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

/// The text of a regex failure without the crate's drawing of the pattern: its last "error: ..." line.
fn regex_message(error: &str) -> String {
    error
        .lines()
        .rev()
        .find_map(|line| line.strip_prefix("error: "))
        .unwrap_or_else(|| error.trim())
        .to_string()
}

/// Step 1 on every stem: the find text (or pattern) replaced by the replacement.
///
/// Ignoring case is `(?i)` in front of the pattern, because the search code's own smart case (a capital means exact) is
/// not the same thing. Plain text is escaped and its replacement's `$` doubled, so a `$` in a name (price$&tax.txt)
/// stays a `$`. The stems go through one compile of the pattern, one per line, which is how `replace_text` reads a text
/// without a newline in its query.
///
/// # Errors
/// The message for a pattern that isn't a valid regular expression.
fn find_and_replace(stems: &[&str], rules: &Rules) -> Result<Vec<String>, String> {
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
    let one =
        |text: &str| replace_text(text, &query, &options, &replacement).map_err(|e| regex_message(&e.to_string()));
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

/// Works out every item's new name, and what is wrong with it (`simulation`).
///
/// `existing` holds the lower-cased names already in the folder that aren't among the items. `media` holds
/// the items' details by path, once read (`None` while they are being read or not wanted).
pub fn simulate(
    items: &[Item],
    existing: &HashSet<String>,
    rules: &Rules,
    media: Option<&HashMap<String, Option<Media>>>,
    marks: Option<&MarkText>,
) -> Simulation {
    let parts: Vec<(&str, &str)> = items.iter().map(|i| split_stem_ext(&i.name, i.dir)).collect();
    let stems: Vec<&str> = parts.iter().map(|(stem, _)| *stem).collect();
    let (replaced, regex_error) = match find_and_replace(&stems, rules) {
        Ok(replaced) => (replaced, None),
        Err(message) => (stems.iter().map(ToString::to_string).collect(), Some(message)),
    };

    let pattern_has_ext = rules.pattern.contains("{ext}");
    let mut drafts = Vec::with_capacity(items.len());
    for (idx, item) in items.iter().enumerate() {
        let ext = parts.get(idx).map_or("", |(_, ext)| *ext);
        let stem = replaced.get(idx).map_or("", String::as_str);
        let seq = i128::from(rules.start) + i128::try_from(idx).unwrap_or(0) * i128::from(rules.step);
        let folder = parent_path(&item.path);
        let parent = base_name(&folder).to_string();
        let date = iso_date(item.modified);
        let details = media.and_then(|m| m.get(&item.path)).and_then(Option::as_ref);
        let (label, tags) = marks
            .and_then(|m| m.get(&item.path))
            .map_or(("", ""), |(label, tags)| (label.as_str(), tags.as_str()));

        // The tokens one after the other: a token that a stem or an earlier token brought in is replaced too, so a stem
        // with "{n}" in it gets numbered.
        let taken = details
            .and_then(|d| d.taken)
            .filter(|&ms| ms != 0.0)
            .and_then(whole_ms)
            .map_or_else(|| date.clone(), iso_date);
        let track = details
            .and_then(|d| d.track)
            .filter(|&n| n != 0)
            .map_or_else(String::new, |n| pad_start(i128::from(n), 2));
        let mut built = rules
            .pattern
            .replace("{name}", stem)
            .replace("{ext}", ext)
            .replace("{nnn}", &pad_start(seq, 3))
            .replace("{nn}", &pad_start(seq, 2))
            .replace("{n}", &seq.to_string())
            .replace("{date}", &date)
            .replace("{parent}", &parent)
            .replace("{taken}", &taken)
            .replace("{camera}", &safe(details.and_then(|d| d.camera.as_deref())))
            .replace("{artist}", &safe(details.and_then(|d| d.artist.as_deref())))
            .replace("{album}", &safe(details.and_then(|d| d.album.as_deref())))
            .replace("{title}", &safe(details.and_then(|d| d.title.as_deref())))
            .replace("{track}", &track);
        // A label or a tag is a part of the name as any is, not `safe`d: one with `/` or `:` makes a name the row
        // refuses (`InvalidCharacters`) rather than a path into another folder. Many items have neither, so an
        // empty one takes a space beside it along: `{label} {name}` is `report.pdf`, not ` report.pdf`.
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
        built = transform_case(&built, rules.case_mode);
        let new_name = if pattern_has_ext || ext.is_empty() {
            built
        } else {
            format!("{built}.{ext}")
        };
        let to = join_path(&folder, &new_name);
        drafts.push((item, new_name, to));
    }

    // How many items land on each path (case-insensitively), to spot two becoming one.
    let mut counts: HashMap<String, usize> = HashMap::new();
    for (_, _, to) in &drafts {
        *counts.entry(to.to_lowercase()).or_insert(0) += 1;
    }

    let mut rows = Vec::with_capacity(drafts.len());
    for (item, new_name, to) in drafts {
        let changed = new_name != item.name;
        let conflict = validate_target_name(&new_name).or_else(|| {
            if counts.get(&to.to_lowercase()).copied().unwrap_or(0) > 1 {
                Some(Conflict::Duplicate)
            } else if changed && existing.contains(&new_name.to_lowercase()) {
                Some(Conflict::Exists)
            } else {
                None
            }
        });
        rows.push(Row {
            from: item.path.clone(),
            to,
            name: item.name.clone(),
            new_name,
            changed,
            conflict,
        });
    }
    let changed_count = rows.iter().filter(|r| r.changed).count();
    let conflict_count = rows.iter().filter(|r| r.conflict.is_some()).count();
    Simulation {
        rows,
        regex_error,
        changed_count,
        conflict_count,
    }
}
