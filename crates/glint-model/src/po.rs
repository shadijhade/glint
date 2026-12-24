//! Reads a gettext catalog (`.po`) into English texts and their translations. build.rs compiles `locales/` with
//! it, and `GLINT_LANGUAGE=D:\zh-CN.po` reads a catalog with it at start so a translator can try the latest work
//! without building Glint. It uses only std, so build.rs can include this file as is (`#[path = "src/po.rs"]`).
//!
//! Only the syntax Glint's catalogs use is supported: `msgid`, `msgstr`, strings continued over several lines, the
//! `fuzzy` flag, comments and obsolete (`#~`) entries. A count has two texts, one for a count of one ("{n} file", noted
//! [`COUNT_ONE_NOTE`]) and one for any other count ("{n} files"). A language with more forms (Arabic: zero, two, few,
//! many; Russian: one, few) gives each as an entry of the "other" text with the form as its `msgctxt`
//! ([`COUNT_FORMS`]). Any other `msgctxt`, and gettext's own plural forms, are read so they can be reported, but are
//! not used.

use std::fmt;

/// The count forms besides a count's two texts, by CLDR's names. A catalog gives them as entries of the "other"
/// text ("{n} files") with the form as the `msgctxt`. Glint requests one when the language's rules call for it
/// (`i18n::count_form`), and a form the catalog lacks shows the "other" text. "one" is for a language where more
/// counts than 1 take it (Russian's 21 and 101): 1 itself has its own text.
pub const COUNT_FORMS: &[&str] = &["zero", "one", "two", "few", "many"];

/// The note (`#.`) that `node scripts/i18n.mjs` writes above a count's text for one, "{n} file" or "{n} day ago".
/// Its translation may leave `{n}` out, since the number is known. scripts/lib/i18n.mjs has the same words.
pub const COUNT_ONE_NOTE: &str = "a count of one: {n} is 1";

/// What separates a count's form from its English in a table's key ("few\u{4}{n} files"), as gettext keys a
/// context.
pub const FORM_SEPARATOR: char = '\u{4}';

/// One entry: an English text (`msgid`) and what it is in the catalog's language (`msgstr`, empty while no one
/// has translated it).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// The English, which is the key.
    pub english: String,
    /// The translation; empty until someone translates it.
    pub translation: String,
    /// Marked `#, fuzzy`, an unchecked guess such as the translation of an older English text. Not used.
    pub fuzzy: bool,
    /// The entry's `msgctxt`, if it has one: a count's form ("few"), or something Glint doesn't use.
    pub context: Option<String>,
    /// The entry has plural forms (`msgid_plural`).
    pub plural: bool,
    /// Noted as a count's text for one ([`COUNT_ONE_NOTE`]).
    pub count_of_one: bool,
    /// The line its `msgid` is on, for messages.
    pub line: usize,
}

/// A whole catalog: its entries, in the file's order, without the header (the entry whose English is empty).
#[derive(Debug, Default)]
pub struct Catalog {
    /// The entries.
    pub entries: Vec<Entry>,
}

/// Why a catalog can't be read, and on which line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    /// The line, counted from 1.
    pub line: usize,
    /// What is wrong with it.
    pub problem: Problem,
}

// Written out rather than derived with thiserror: build.rs compiles this file too, without the crate's dependencies.
impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}: {}", self.line, self.problem)
    }
}

impl std::error::Error for ParseError {}

/// What is wrong with a line of a catalog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    /// `msgid_plural` comes before the entry's `msgid`.
    PluralBeforeId,
    /// A second `msgid` comes before the entry's `msgstr`.
    SecondId,
    /// `msgstr[` without its `]`.
    OpenForm,
    /// `msgstr` comes before the entry's `msgid`.
    StrBeforeId,
    /// A quoted line with no string before it to go on from.
    StrayString,
    /// Another entry starts before this one's `msgstr`.
    NoStr,
    /// The file ends before the last entry's `msgstr`.
    NoStrAtEnd,
    /// The whole line isn't something a catalog has.
    Unknown(String),
    /// A value that should be a string in quotes isn't one.
    NotQuoted(String),
    /// A `\` before a character that isn't escaped in a catalog.
    Escape(char),
    /// A string ends in a `\` that escapes nothing.
    LoneBackslash,
    /// A quote inside this string has no `\` before it.
    BareQuote(String),
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::PluralBeforeId => f.write_str("msgid_plural before msgid"),
            Self::SecondId => f.write_str("a second msgid before this entry's msgstr"),
            Self::OpenForm => f.write_str("msgstr[ without its ]"),
            Self::StrBeforeId => f.write_str("msgstr before msgid"),
            Self::StrayString => f.write_str("a string that goes on from nothing"),
            Self::NoStr => f.write_str("msgid without a msgstr"),
            Self::NoStrAtEnd => f.write_str("msgid without a msgstr at the end of the file"),
            Self::Unknown(line) => write!(f, "can't read {line:?}"),
            Self::NotQuoted(text) => write!(f, "expected a string in quotes, found {text:?}"),
            Self::Escape(c) => write!(f, "\\{c} isn't an escape Glint's catalogs use"),
            Self::LoneBackslash => f.write_str("the string ends in a lone \\"),
            Self::BareQuote(text) => write!(f, "a \" inside {text:?} needs a \\ before it"),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Field {
    Context,
    Id,
    Plural,
    Str,
    /// `msgstr[1]` and on: read and dropped.
    OtherForm,
}

#[derive(Default)]
struct Partial {
    english: Option<String>,
    translation: Option<String>,
    fuzzy: bool,
    context: Option<String>,
    plural: bool,
    count_of_one: bool,
    line: usize,
}

/// Reads a catalog. An error says where: "line 12: …".
///
/// # Errors
///
/// When a line isn't one a catalog has, a string is badly quoted, or an entry has no `msgstr`. The error holds the
/// line number.
pub fn parse(text: &str) -> Result<Catalog, ParseError> {
    let mut catalog = Catalog::default();
    let mut entry = Partial::default();
    let mut field: Option<Field> = None;
    let mut plural = String::new();
    let mut other = String::new();
    for (index, raw) in text.lines().enumerate() {
        let number = index + 1;
        let line = raw.trim();
        // Anything but a string that goes on ends an entry whose msgstr has been read.
        let starts_entry = line.is_empty()
            || line.starts_with('#')
            || line.starts_with("msgctxt")
            || (line.starts_with("msgid") && !line.starts_with("msgid_plural"));
        if starts_entry && entry.translation.is_some() {
            finish(&mut catalog, std::mem::take(&mut entry))?;
            field = None;
        }
        if line.is_empty() {
            continue;
        }
        if let Some(rest) = line.strip_prefix("#,") {
            if rest.split(',').any(|flag| flag.trim() == "fuzzy") {
                entry.fuzzy = true;
            }
            continue;
        }
        if line
            .strip_prefix("#.")
            .is_some_and(|note| note.trim() == COUNT_ONE_NOTE)
        {
            entry.count_of_one = true;
            continue;
        }
        if line.starts_with('#') {
            // Comments, references, earlier English (`#|`), and obsolete entries (`#~`), which are left out.
            continue;
        }
        let at = |problem| ParseError { line: number, problem };
        if let Some(rest) = line.strip_prefix("msgctxt") {
            entry.context = Some(unquote(rest.trim()).map_err(at)?);
            field = Some(Field::Context);
        } else if let Some(rest) = line.strip_prefix("msgid_plural") {
            if entry.english.is_none() {
                return Err(at(Problem::PluralBeforeId));
            }
            entry.plural = true;
            plural = unquote(rest.trim()).map_err(at)?;
            field = Some(Field::Plural);
        } else if let Some(rest) = line.strip_prefix("msgid") {
            if entry.english.is_some() {
                return Err(at(Problem::SecondId));
            }
            entry.english = Some(unquote(rest.trim()).map_err(at)?);
            entry.line = number;
            field = Some(Field::Id);
        } else if let Some(rest) = line.strip_prefix("msgstr[") {
            let Some((form, value)) = rest.split_once(']') else {
                return Err(at(Problem::OpenForm));
            };
            if entry.english.is_none() {
                return Err(at(Problem::StrBeforeId));
            }
            let value = unquote(value.trim()).map_err(at)?;
            if form.trim() == "0" {
                entry.translation = Some(value);
                field = Some(Field::Str);
            } else {
                other = value;
                field = Some(Field::OtherForm);
            }
        } else if let Some(rest) = line.strip_prefix("msgstr") {
            if entry.english.is_none() {
                return Err(at(Problem::StrBeforeId));
            }
            entry.translation = Some(unquote(rest.trim()).map_err(at)?);
            field = Some(Field::Str);
        } else if line.starts_with('"') {
            let more = unquote(line).map_err(at)?;
            let target = match field {
                Some(Field::Context) => entry.context.get_or_insert_with(String::new),
                Some(Field::Id) => entry.english.get_or_insert_with(String::new),
                Some(Field::Plural) => &mut plural,
                Some(Field::Str) => entry.translation.get_or_insert_with(String::new),
                Some(Field::OtherForm) => &mut other,
                None => return Err(at(Problem::StrayString)),
            };
            target.push_str(&more);
        } else {
            return Err(at(Problem::Unknown(line.to_string())));
        }
    }
    if entry.english.is_some() {
        if entry.translation.is_none() {
            return Err(ParseError {
                line: entry.line,
                problem: Problem::NoStrAtEnd,
            });
        }
        finish(&mut catalog, entry)?;
    }
    Ok(catalog)
}

/// Adds the finished `entry` to `catalog`: a header and an entry with no msgid are left out.
///
/// # Errors
///
/// When the entry has a msgid but no `msgstr`.
fn finish(catalog: &mut Catalog, entry: Partial) -> Result<(), ParseError> {
    let Some(english) = entry.english else {
        return Ok(());
    };
    let Some(translation) = entry.translation else {
        return Err(ParseError {
            line: entry.line,
            problem: Problem::NoStr,
        });
    };
    // The header: the catalog's language and the tools that wrote it, which Glint doesn't need.
    if english.is_empty() && entry.context.is_none() {
        return Ok(());
    }
    catalog.entries.push(Entry {
        english,
        translation,
        fuzzy: entry.fuzzy,
        context: entry.context,
        plural: entry.plural,
        count_of_one: entry.count_of_one,
        line: entry.line,
    });
    Ok(())
}

/// A quoted PO string's text: `"a \"b\"\n"` is `a "b"` and a line break.
///
/// # Errors
///
/// When `quoted` holds an unknown or unfinished escape, or a bare quote.
fn unquote(quoted: &str) -> Result<String, Problem> {
    let inner = quoted
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
        .ok_or_else(|| Problem::NotQuoted(quoted.to_string()))?;
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some('r') => out.push('\r'),
                Some('"') => out.push('"'),
                Some('\\') => out.push('\\'),
                Some(other) => return Err(Problem::Escape(other)),
                None => return Err(Problem::LoneBackslash),
            },
            '"' => return Err(Problem::BareQuote(quoted.to_string())),
            c => out.push(c),
        }
    }
    Ok(out)
}

/// An entry a catalog can't use, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rejected {
    /// The line its `msgid` is on.
    pub line: usize,
    /// Its English.
    pub english: String,
    /// Why it's left out.
    pub why: String,
}

/// The translations a catalog can use, sorted by key with each key once, and the entries it can't use with the
/// reason. Unusable entries have placeholders that differ from the English, a context that isn't a count form,
/// gettext plural forms, or a duplicate English text. An untranslated entry, or one marked `fuzzy`, is neither
/// usable nor rejected. Its English shows, which is correct. In a language written `right_to_left` each number in a
/// translation stays before its unit, and a sign stays at the edge of its Latin word.
///
/// The key is the English, and a count's form is keyed "few\u{4}{n} files" ([`FORM_SEPARATOR`]). A count's text
/// for one (noted [`COUNT_ONE_NOTE`]) and the forms "zero" and "two" may leave `{n}` out ("ملفان" is "two
/// files"): the number is known.
#[must_use]
pub fn usable(catalog: Catalog, right_to_left: bool) -> (Vec<(String, String)>, Vec<Rejected>) {
    let mut rejected = Vec::new();
    let mut pairs: Vec<(String, String, usize)> = Vec::new();
    for entry in catalog.entries {
        let form = entry.context.as_deref();
        let why = if form.is_some_and(|form| !COUNT_FORMS.contains(&form)) {
            Some(format!(
                "its msgctxt isn't a count's form ({}), and Glint's texts have no other context",
                COUNT_FORMS.join(", ")
            ))
        } else if form.is_some() && !entry.english.contains("{n}") {
            Some("a count's form, but the English has no {n} to count".to_string())
        } else if entry.plural {
            Some(
                "it has gettext's plural forms: Glint's counts are two texts, \"{n} file\" and \"{n} files\", and \
                 a language's other forms are entries with a msgctxt"
                    .to_string(),
            )
        } else if entry.fuzzy || entry.translation.is_empty() {
            continue;
        } else {
            let number_known = (form.is_none() && entry.count_of_one) || matches!(form, Some("zero" | "two"));
            if number_known && !entry.translation.contains("{n}") {
                placeholders_differ(&entry.english.replace("{n}", ""), &entry.translation)
            } else {
                placeholders_differ(&entry.english, &entry.translation)
            }
        };
        if let Some(why) = why {
            rejected.push(Rejected {
                line: entry.line,
                english: entry.english,
                why,
            });
        } else {
            let key = match form {
                Some(form) => format!("{form}{FORM_SEPARATOR}{}", entry.english),
                None => entry.english,
            };
            let translation = if right_to_left {
                in_order(&entry.translation)
            } else {
                entry.translation
            };
            pairs.push((key, translation, entry.line));
        }
    }
    pairs.sort_by(|a, b| a.0.cmp(&b.0));
    let mut kept: Vec<(String, String)> = Vec::with_capacity(pairs.len());
    for (english, translation, line) in pairs {
        if kept.last().is_some_and(|(last, _)| *last == english) {
            rejected.push(Rejected {
                line,
                english,
                why: "the same English is in the file twice".to_string(),
            });
        } else {
            kept.push((english, translation));
        }
    }
    rejected.sort_by_key(|r| r.line);
    (kept, rejected)
}

/// `translation`, in a language read from the right, with the numbers and the Latin words in it as they are read.
#[must_use]
pub fn in_order(translation: &str) -> String {
    signs_in_order(&units_in_order(translation))
}

/// The units that a translation writes as the English does.
const UNITS: &[&str] = &["KB", "MB", "GB", "ms", "mm", "px", "kbps", "kHz"];

/// `translation` with each number and the unit after it ("{size} MB", "16 KB") as a left-to-right part of its own
/// (LRE … PDF), as `format::format_size` gives the sizes it makes: among words read from the right the bidirectional
/// algorithm sets a number apart from Latin letters, and "16 KB" was shown as "KB 16".
fn units_in_order(translation: &str) -> String {
    let mut words = translation.split(' ');
    let mut text = words.next().unwrap_or_default().to_string();
    for word in words {
        if let (Some(number), Some((unit, rest))) = (number_at_end(&text), unit_and_rest(word)) {
            text.insert(number, '\u{202A}');
            text.extend([" ", unit, "\u{202C}", rest]);
        } else {
            text.extend([" ", word]);
        }
    }
    text
}

/// Where the number that `text` ends in begins: its digits, or the placeholder that stands for it.
fn number_at_end(text: &str) -> Option<usize> {
    if text.ends_with('}') {
        return text.rfind('{');
    }
    let digits = |c: char| c.is_ascii_digit() || matches!(c, '.' | ',');
    text.ends_with(|c: char| c.is_ascii_digit())
        .then(|| text.trim_end_matches(digits).len())
}

/// The unit that `word` begins with, and what comes right after it.
fn unit_and_rest(word: &str) -> Option<(&str, &str)> {
    UNITS.iter().find_map(|unit| {
        let rest = word.strip_prefix(unit)?;
        (!rest.starts_with(char::is_alphanumeric)).then_some((*unit, rest))
    })
}

/// `translation` with a left-to-right mark (U+200E, a letter that is never seen) outside each sign that begins or ends
/// a Latin word (".gitignore", "*.tmp", "Ctrl+="): among words read from the right the bidirectional algorithm shows
/// such a sign at the word's other side, as "gitignore.". A colon after a word may be the word's ("label:") or the
/// sentence's, so a translator puts the mark after the first kind (docs/translating.md).
fn signs_in_order(translation: &str) -> String {
    if !translation.contains(is_other_letter) {
        return translation.to_string();
    }
    let mut text = String::with_capacity(translation.len());
    for word in translation.split_inclusive(char::is_whitespace) {
        let mut word = word.to_string();
        // The end first, as a mark at the start moves it along.
        for at in [sign_after(&word), sign_before(&word)].into_iter().flatten() {
            word.insert(at, '\u{200E}');
        }
        text.push_str(&word);
    }
    text
}

/// Where the sign that a Latin word begins with is in `word`: after a bracket, a quotation mark, an Arabic word of one
/// letter ("و.git") or a Hebrew one with the hyphen that joins it to what follows ("ב-.git").
fn sign_before(word: &str) -> Option<usize> {
    let word_and_more = word.trim_start_matches(['(', '[', '«', '“', '"']);
    let after_letters = word_and_more.trim_start_matches(is_other_letter);
    let own = after_letters
        .strip_prefix('-')
        .filter(|_| after_letters.len() < word_and_more.len())
        .or_else(|| {
            let rest = word_and_more.strip_prefix(is_other_letter)?;
            (!rest.starts_with(char::is_alphabetic)).then_some(rest)
        })
        .unwrap_or(word_and_more);
    let is_sign = |c: char| c.is_ascii_punctuation() && !"()[]{}\"',;?%".contains(c);
    let latin = own.trim_start_matches(is_sign);
    let begins = latin.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '{');
    (begins && latin.len() < own.len()).then(|| word.len() - own.len())
}

/// Where the sign that a Latin word ends with ends in `word`: before what closes a bracket or a sentence.
fn sign_after(word: &str) -> Option<usize> {
    let own = word.trim_end_matches(|c: char| c.is_whitespace() || ")]»”\".,:;?!،؛؟…".contains(c));
    let latin = own.trim_end_matches(['+', '=', '-', '/', '*', '\\', '#']);
    let ends = latin.ends_with(|c: char| c.is_ascii_alphabetic());
    (ends && latin.len() < own.len()).then_some(own.len())
}

/// Whether `c` is a letter of the language and not of a Latin word in its text.
fn is_other_letter(c: char) -> bool {
    c.is_alphabetic() && !c.is_ascii()
}

/// Why a translation can't replace its English text, if it can't. It must keep every `{name}` and `%1` the
/// English has and add none, or the code that fills them would leave a gap or show the braces.
pub fn placeholders_differ(english: &str, translation: &str) -> Option<String> {
    let (want, have) = (placeholders(english), placeholders(translation));
    let missing: Vec<&str> = want.iter().filter(|p| !have.contains(p)).map(String::as_str).collect();
    let extra: Vec<&str> = have.iter().filter(|p| !want.contains(p)).map(String::as_str).collect();
    match (missing.is_empty(), extra.is_empty()) {
        (true, true) => None,
        (false, true) => Some(format!("the translation lacks {}", missing.join(" "))),
        (true, false) => Some(format!(
            "the translation has {}, which the English doesn't",
            extra.join(" ")
        )),
        (false, false) => Some(format!(
            "the translation lacks {} and has {}, which the English doesn't",
            missing.join(" "),
            extra.join(" ")
        )),
    }
}

/// The `{name}`, `%1` and `%` placeholders in a text, each once, in order.
#[must_use]
pub fn placeholders(text: &str) -> Vec<String> {
    let name_char = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let mut found: Vec<String> = Vec::new();
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'{' {
            let end = bytes[i + 1..].iter().position(|&b| !name_char(b)).map(|n| i + 1 + n);
            if let Some(end) = end
                && end > i + 1
                && bytes[end] == b'}'
            {
                let placeholder = text.get(i..=end).unwrap_or_default();
                if !found.iter().any(|f| f == placeholder) {
                    found.push(placeholder.to_string());
                }
                i = end + 1;
                continue;
            }
        } else if bytes[i] == b'%' {
            // "%1" (filled in by Windows), or a lone "%" (a file's extension, "% image": the Type column).
            let digit = i + 1 < bytes.len() && bytes[i + 1].is_ascii_digit();
            let placeholder = if digit {
                text.get(i..i + 2).unwrap_or_default()
            } else {
                "%"
            };
            if !found.iter().any(|f| f == placeholder) {
                found.push(placeholder.to_string());
            }
            i += if digit { 2 } else { 1 };
            continue;
        }
        i += 1;
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"# Glint's interface in Chinese (Simplified).
msgid ""
msgstr ""
"Language: zh_CN\n"
"Content-Type: text/plain; charset=UTF-8\n"

#: crates/glint-ui/src/components/sidebar/mod.rs:10
msgid "This PC"
msgstr "此电脑"

#. {name} is a file's name.
msgid "Delete {name}?"
msgstr ""
"删除 "
"{name}？"

#, fuzzy
#| msgid "Open in new tab"
msgid "Open in a new tab"
msgstr "在新标签页中打开"

msgid "Line one\nand \"two\""
msgstr "第一行\n和“二”"

msgid "Not yet"
msgstr ""

msgctxt "verb"
msgid "Open"
msgstr "打开"

msgid "{n} file"
msgid_plural "{n} files"
msgstr[0] "{n} 个文件"

#~ msgid "Gone"
#~ msgstr "没了"
"#;

    #[test]
    fn reads_entries_strings_that_go_on_flags_and_escapes() {
        let catalog = parse(SAMPLE).unwrap();
        let english: Vec<&str> = catalog.entries.iter().map(|e| e.english.as_str()).collect();
        assert_eq!(
            english,
            [
                "This PC",
                "Delete {name}?",
                "Open in a new tab",
                "Line one\nand \"two\"",
                "Not yet",
                "Open",
                "{n} file"
            ]
        );
        let entry = |text: &str| catalog.entries.iter().find(|e| e.english == text).unwrap();
        assert_eq!(entry("This PC").translation, "此电脑");
        assert_eq!(entry("This PC").line, 8);
        assert_eq!(entry("Delete {name}?").translation, "删除 {name}？");
        assert!(entry("Open in a new tab").fuzzy);
        assert!(!entry("This PC").fuzzy);
        assert_eq!(entry("Line one\nand \"two\"").translation, "第一行\n和“二”");
        assert_eq!(entry("Not yet").translation, "");
        assert_eq!(entry("Open").context.as_deref(), Some("verb"));
        assert_eq!(entry("This PC").context, None);
        assert!(entry("{n} file").plural);
        assert_eq!(entry("{n} file").translation, "{n} 个文件");
        assert!(!english.contains(&"Gone"), "obsolete entries are left out");
    }

    #[test]
    fn says_where_a_catalog_is_broken() {
        let broken = |text: &str| parse(text).unwrap_err().to_string();
        assert_eq!(
            broken("msgid \"a\"\nmsgstr \"b"),
            "line 2: expected a string in quotes, found \"\\\"b\""
        );
        assert_eq!(
            broken("msgid \"a\"\n"),
            "line 1: msgid without a msgstr at the end of the file"
        );
        assert_eq!(broken("msgstr \"b\"\n"), "line 1: msgstr before msgid");
        assert_eq!(
            broken("msgid \"a\\q\"\nmsgstr \"\"\n"),
            "line 1: \\q isn't an escape Glint's catalogs use"
        );
        assert_eq!(
            broken("msgid \"a\"\nmsgstr \"\"\nnonsense\n"),
            "line 3: can't read \"nonsense\""
        );
        assert_eq!(broken("\"stray\"\n"), "line 1: a string that goes on from nothing");
        assert_eq!(
            broken("msgid \"a\"\nmsgid_plural \"b\"\nmsgid \"c\"\n"),
            "line 3: a second msgid before this entry's msgstr"
        );
        assert_eq!(broken("msgid_plural \"b\"\n"), "line 1: msgid_plural before msgid");
        assert_eq!(broken("msgid \"a\"\nmsgstr[0 \"b\"\n"), "line 2: msgstr[ without its ]");
        assert_eq!(broken("msgid \"a\\\"\n"), "line 1: the string ends in a lone \\");
        assert_eq!(
            broken("msgid \"a\"b\"\n"),
            "line 1: a \" inside \"\\\"a\\\"b\\\"\" needs a \\ before it"
        );
        assert_eq!(parse("").unwrap().entries, []);
        // Windows line ends are fine.
        assert_eq!(
            parse("msgid \"a\"\r\nmsgstr \"b\"\r\n").unwrap().entries[0].translation,
            "b"
        );
    }

    #[test]
    fn usable_keeps_translations_sorted_and_says_what_it_leaves_out() {
        let text = format!(
            "{SAMPLE}\nmsgid \"Zip\"\nmsgstr \"压缩\"\n\nmsgid \"Copy to %1\"\nmsgstr \"复制到\"\n\nmsgid \"This PC\"\nmsgstr \"这台电脑\"\n"
        );
        let (kept, rejected) = usable(parse(&text).unwrap(), false);
        assert_eq!(
            kept,
            [
                ("Delete {name}?".to_string(), "删除 {name}？".to_string()),
                ("Line one\nand \"two\"".to_string(), "第一行\n和“二”".to_string()),
                ("This PC".to_string(), "此电脑".to_string()),
                ("Zip".to_string(), "压缩".to_string()),
            ],
            "sorted, the first of a twice-given English kept, fuzzy and untranslated ones left to English"
        );
        let why: Vec<(usize, &str)> = rejected.iter().map(|r| (r.line, r.why.as_str())).collect();
        assert_eq!(
            why,
            [
                (
                    29,
                    "its msgctxt isn't a count's form (zero, one, two, few, many), and Glint's texts have no other context"
                ),
                (
                    32,
                    "it has gettext's plural forms: Glint's counts are two texts, \"{n} file\" and \"{n} files\", \
                     and a language's other forms are entries with a msgctxt"
                ),
                (42, "the translation lacks %1"),
                (45, "the same English is in the file twice"),
            ]
        );
    }

    #[test]
    fn a_counts_other_forms_are_entries_of_its_other_text() {
        let text = r#"#. a count of one: {n} is 1
msgid "{n} file"
msgstr "ملف واحد"

#. a count other than one: {n} is the number
msgid "{n} files"
msgstr "{n} ملف"

msgctxt "two"
msgid "{n} files"
msgstr "ملفان"

msgctxt "few"
msgid "{n} files"
msgstr "{n} ملفات"

msgctxt "many"
msgid "{n} files"
msgstr "ملفات كثيرة"

msgctxt "few"
msgid "Open"
msgstr "فتح"

#. a count of one: {n} is 1
msgid "{n} day ago"
msgstr "منذ يوم"

msgid "{n} item left"
msgstr "بقي عنصر"

msgctxt "one"
msgid "{n} files"
msgstr "один файл"
"#;
        let catalog = parse(text).unwrap();
        let noted: Vec<&str> = catalog
            .entries
            .iter()
            .filter(|e| e.count_of_one)
            .map(|e| e.english.as_str())
            .collect();
        assert_eq!(noted, ["{n} file", "{n} day ago"]);
        let (kept, rejected) = usable(catalog, true);
        let keys: Vec<&str> = kept.iter().map(|(key, _)| key.as_str()).collect();
        assert_eq!(
            keys,
            [
                "few\u{4}{n} files",
                "two\u{4}{n} files",
                "{n} day ago",
                "{n} file",
                "{n} files"
            ],
            "a form is keyed by its name and the English; one, and the forms zero and two, may leave {{n}} out"
        );
        let why: Vec<(usize, &str)> = rejected.iter().map(|r| (r.line, r.why.as_str())).collect();
        assert_eq!(
            why,
            [
                (18, "the translation lacks {n}"),
                (22, "a count's form, but the English has no {n} to count"),
                (29, "the translation lacks {n}"),
                (33, "the translation lacks {n}"),
            ],
            "many and one need their number, a form needs a count, and only a text noted as a count of one is known"
        );
    }

    #[test]
    fn a_sign_stays_at_the_edge_of_its_latin_word_among_words_read_from_the_right() {
        for (text, held) in [
            ("تخطي ما يدرجه .gitignore", "تخطي ما يدرجه \u{200E}.gitignore"),
            ("مثل node_modules أو *.tmp.", "مثل node_modules أو \u{200E}*.tmp."),
            ("لنسخه (#RRGGBB)", "لنسخه (\u{200E}#RRGGBB)"),
            ("الدفق «:{name}»: {error}", "الدفق «\u{200E}:{name}»: {error}"),
            (
                "بالشكل \\\\server أو \\\\server\\share",
                "بالشكل \u{200E}\\\\server أو \u{200E}\\\\server\\share",
            ),
            ("Thumbs.db و.DS_Store", "Thumbs.db و\u{200E}.DS_Store"),
            (
                "(Ctrl+= وCtrl+-، أو Ctrl+/)",
                "(Ctrl+=\u{200E} وCtrl+-\u{200E}، أو Ctrl+/\u{200E})",
            ),
            ("برنامج notepad++\nأو غيره", "برنامج notepad++\u{200E}\nأو غيره"),
            // Hebrew's hyphen after a prefix is the prefix's, and what follows it may begin with a sign.
            ("קובץ ה-.portable שב-*.tmp", "קובץ ה-\u{200E}.portable שב-\u{200E}*.tmp"),
        ] {
            assert_eq!(signs_in_order(text), held);
        }
        for text in [
            // The sentence's own signs.
            "تعذر تشغيل fd: {error}",
            "هل هو ملف zip؟",
            "من النقر.{sized}",
            "التكبير {n}%",
            // A key and an Arabic one, a filter with a sign in it, a dash between words.
            "أما Ctrl+عجلة الماوس",
            "الحجم هكذا: size:>10mb",
            "Glint - ملفاتك",
            // A Hebrew prefix, joined to its word by a hyphen.
            "{a} ו-{b} ב-Glint",
            "שב-Windows",
            // Marked by its translator.
            "تصنيف label:\u{200E} هنا، و\u{200E}~$\u{200E} هناك",
            // Nothing here is read from the right.
            ".gitignore",
            "Ctrl+=",
        ] {
            assert_eq!(signs_in_order(text), text);
        }
    }

    #[test]
    fn a_number_stays_before_its_unit_among_words_read_from_the_right() {
        assert_eq!(units_in_order("أقل من 16 KB"), "أقل من \u{202A}16 KB\u{202C}");
        assert_eq!(
            units_in_order("{mm} mm (يكافئ {full} mm بإطار كامل)"),
            "\u{202A}{mm} mm\u{202C} (يكافئ \u{202A}{full} mm\u{202C} بإطار كامل)"
        );
        assert_eq!(
            units_in_order("من 1 إلى 1.5 MB، ثم"),
            "من 1 إلى \u{202A}1.5 MB\u{202C}، ثم"
        );
        for text in ["", "MB", "ملفات MB", "{n} ملف", "16 MBit", "{n}  MB"] {
            assert_eq!(units_in_order(text), text, "no number with a unit after it");
        }
        // Only a language written right to left needs it.
        let of = |right_to_left| {
            let catalog = parse("msgid \".zip over {size} MB\"\nmsgstr \"ملف .zip أكبر من {size} MB\"\n").unwrap();
            usable(catalog, right_to_left).0.remove(0).1
        };
        assert_eq!(of(false), "ملف .zip أكبر من {size} MB");
        assert_eq!(of(true), "ملف \u{200E}.zip أكبر من \u{202A}{size} MB\u{202C}");
    }

    #[test]
    fn placeholders_must_match() {
        assert_eq!(
            placeholders("{n} of {total}, {n} again, %1, {not a name}, {}"),
            ["{n}", "{total}", "%1"]
        );
        assert_eq!(placeholders("% image"), ["%"]);
        assert_eq!(
            placeholders_differ("% image", "图像").as_deref(),
            Some("the translation lacks %")
        );
        assert_eq!(placeholders_differ("% image", "% 图像"), None);
        assert_eq!(placeholders_differ("Delete {name}?", "删除 {name}？"), None);
        assert_eq!(
            placeholders_differ("{a} and {b}", "{b} 和 {a}"),
            None,
            "the order may change"
        );
        assert_eq!(
            placeholders_differ("Delete {name}?", "删除？").as_deref(),
            Some("the translation lacks {name}")
        );
        assert_eq!(
            placeholders_differ("Delete it?", "删除 {name}？").as_deref(),
            Some("the translation has {name}, which the English doesn't")
        );
        assert_eq!(
            placeholders_differ("Copy to %1", "复制到 {name}").as_deref(),
            Some("the translation lacks %1 and has {name}, which the English doesn't")
        );
    }
}
