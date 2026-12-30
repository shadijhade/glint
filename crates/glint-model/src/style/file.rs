//! A theme in a file: what the community shares, and what Settings keeps of the ones a person saved.

use super::make::folded;
use super::{Style, borrowed};
use crate::store::{Backdrop, Settings, TextWeight, Theme};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

/// The most bytes a theme's file has. One without drawings of its own is a few kilobytes.
pub const MOST_BYTES: usize = 1024 * 1024;
/// The most characters of a theme's name and of its author's.
const LONGEST_NAME: usize = 40;
/// The most characters of the line about it.
const LONGEST_ABOUT: usize = 160;
/// The most characters of a font family's name. Windows takes 31.
const LONGEST_FONT: usize = 64;
/// The most themes taken from a list.
const MOST_LISTED: usize = 2000;
/// The most words a theme is found by, and the most characters of one.
const MOST_TAGS: usize = 5;
const LONGEST_TAG: usize = 16;
/// What stands between two of them, beside a space: the commas and semicolons of the scripts that Glint is written in.
const BETWEEN_TAGS: [char; 7] = [',', ';', '،', '؛', '，', '、', '；'];
/// The version of the format this Glint writes, and the newest it reads.
const VERSION: u64 = 1;

/// Why a text isn't a theme Glint can take.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ThemeFileError {
    /// It is larger than any theme.
    #[error("That is too large for a Glint theme")]
    TooBig,
    /// The text isn't JSON.
    #[error("That isn't a Glint theme (it isn't JSON)")]
    NotJson,
    /// It is JSON, but another kind of file.
    #[error("That isn't a Glint theme")]
    NotTheme,
    /// A newer Glint wrote it, or it names no version.
    #[error("It's from a newer Glint: update this one first")]
    Newer,
    /// It has no name to be listed by.
    #[error("The theme has no name")]
    NoName,
}

/// A theme: a [`Style`] with a name, and the few settings beside it that are looks too. How large text is isn't among
/// them: that is for the eyes that read it, not for a theme to say.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ThemeFile {
    /// What it is called.
    pub name: String,
    /// Who made it. Empty when it doesn't say.
    pub author: String,
    /// A line about it. Empty when there is none.
    pub about: String,
    /// Words it is found by among the community's, in small letters.
    pub tags: Vec<String>,
    /// The mode it is made for. `None`: it leaves the mode as it is.
    pub mode: Option<Theme>,
    /// The window's material. `None`: it leaves it as it is.
    pub backdrop: Option<Backdrop>,
    /// The font of everything but code. Empty for Glint's own, which one that isn't installed is drawn in too.
    pub font: String,
    /// The font of the folder's name over its files. Empty for the one everything else has.
    pub head_font: String,
    /// The font of code.
    pub code_font: String,
    /// The font of sizes, dates and counts. Empty for the one everything else has.
    pub number_font: String,
    /// How heavy text is.
    pub text_weight: TextWeight,
    /// Whether every other row of the list has a ground.
    pub stripes: bool,
    /// All the rest.
    pub style: Style,
}

impl ThemeFile {
    /// What `settings` look like now, as a theme called `name`.
    #[must_use]
    pub fn of(settings: &Settings, name: &str) -> Self {
        Self {
            name: one_line(name, LONGEST_NAME),
            mode: Some(settings.theme),
            backdrop: Some(settings.backdrop),
            font: settings.font.clone(),
            head_font: settings.head_font.clone(),
            code_font: settings.code_font.clone(),
            number_font: settings.number_font.clone(),
            text_weight: settings.text_weight,
            stripes: settings.list.stripes,
            style: settings.style.clone(),
            ..Self::default()
        }
    }

    /// This with another label: what it is called, who made it, a line about it and its `tags`, with commas or spaces
    /// between them. What a theme's file can't have of them is left out.
    #[must_use]
    pub fn labeled(self, name: &str, author: &str, about: &str, tags: &str) -> Self {
        let mut found: Vec<String> = Vec::new();
        for tag in tags.split(|c: char| c.is_whitespace() || BETWEEN_TAGS.contains(&c)) {
            let tag = one_line(tag.trim_start_matches('#'), LONGEST_TAG).to_lowercase();
            if found.len() < MOST_TAGS && !tag.is_empty() && !found.contains(&tag) {
                found.push(tag);
            }
        }
        Self {
            name: one_line(name, LONGEST_NAME),
            author: one_line(author, LONGEST_NAME),
            about: one_line(about, LONGEST_ABOUT),
            tags: found,
            ..self
        }
    }

    /// Dresses `settings` in it. Nothing but looks is touched.
    pub fn put_on(&self, settings: &mut Settings) {
        settings.theme = self.mode.unwrap_or(settings.theme);
        settings.backdrop = self.backdrop.unwrap_or(settings.backdrop);
        settings.font.clone_from(&self.font);
        settings.head_font.clone_from(&self.head_font);
        settings.code_font.clone_from(&self.code_font);
        settings.number_font.clone_from(&self.number_font);
        settings.text_weight = self.text_weight;
        settings.list.stripes = self.stripes;
        settings.style.clone_from(&self.style);
    }

    /// The one mode it is made for. `None` for one that is made for the light and for the dark: it is worn in the mode
    /// that the person has.
    #[must_use]
    pub fn only_mode(&self) -> Option<Theme> {
        self.mode.filter(|mode| *mode != Theme::System)
    }

    /// Whether `settings` look as it says.
    #[must_use]
    pub fn is_on(&self, settings: &Settings) -> bool {
        self.is_on_but_for_style(settings) && self.style == settings.style
    }

    /// Whether `settings` look as it says in all that is no matter of style.
    fn is_on_but_for_style(&self, settings: &Settings) -> bool {
        self.only_mode().is_none_or(|mode| mode == settings.theme)
            && self.backdrop.is_none_or(|backdrop| backdrop == settings.backdrop)
            && self.font == settings.font
            && self.head_font == settings.head_font
            && self.code_font == settings.code_font
            && self.number_font == settings.number_font
            && self.text_weight == settings.text_weight
            && self.stripes == settings.list.stripes
    }

    /// Whether `other` looks the same, whatever each of them says of itself.
    #[must_use]
    pub fn looks_like(&self, other: &Self) -> bool {
        let unlabeled = |theme: &Self| theme.clone().labeled("", "", "", "");
        unlabeled(self) == unlabeled(other)
    }

    /// Whether `other` is this one, of the same name and by the same person, whatever it looks like by now.
    #[must_use]
    pub fn is_same_as(&self, other: &Self) -> bool {
        self.is_named(&other.name) && self.author == other.author
    }

    /// Reads the text of a theme's file. An option it has that this Glint doesn't know, or can't read, is left out and
    /// the others are taken.
    ///
    /// # Errors
    ///
    /// When `text` is too large, isn't JSON, isn't a theme, has no name, or is from a newer Glint.
    pub fn parse(text: &str) -> Result<Self, ThemeFileError> {
        if text.len() > MOST_BYTES {
            return Err(ThemeFileError::TooBig);
        }
        let value = serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|_| ThemeFileError::NotJson)?;
        Self::read(&value)
    }

    /// Reads the text of a file that somebody has from elsewhere, called `file`: a theme of Glint's, or a color theme of
    /// another program (VS Code, Windows Terminal, base16), which becomes one.
    ///
    /// # Errors
    ///
    /// As [`Self::parse`], where it is none of them.
    pub fn import(text: &str, file: &str) -> Result<Self, ThemeFileError> {
        Self::parse(text).or_else(|error| {
            let theme = match error {
                ThemeFileError::NotJson | ThemeFileError::NotTheme => borrowed::read(text).ok_or(error)?,
                ThemeFileError::TooBig | ThemeFileError::Newer | ThemeFileError::NoName => return Err(error),
            };
            let names = [theme.name, borrowed::name_of(file)];
            let name = names.into_iter().find(|name| !name.is_empty());
            Ok(Self {
                name: name.ok_or(ThemeFileError::NoName)?,
                ..theme
            })
        })
    }

    /// The theme `value` is.
    ///
    /// # Errors
    ///
    /// When it isn't one, has no name, or is from a newer Glint.
    fn read(value: &Value) -> Result<Self, ThemeFileError> {
        let theme = Self::from_fields(file_of("theme", value)?);
        if theme.name.is_empty() {
            return Err(ThemeFileError::NoName);
        }
        Ok(theme)
    }

    /// Splits a list of themes into its raw JSON items, as `glint-themes` publishes one:
    /// `{"glint":"themes","version":1,"themes":[…]}`.
    ///
    /// # Errors
    ///
    /// When `text` isn't JSON, isn't a list of themes, or is one for a newer Glint.
    pub fn split_list(text: &str) -> Result<Vec<Value>, ThemeFileError> {
        let mut value: Value =
            serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|_| ThemeFileError::NotJson)?;
        file_of("themes", &value)?;
        let Some(Value::Array(items)) = value.as_object_mut().and_then(|root| root.get_mut("themes")) else {
            return Err(ThemeFileError::NotTheme);
        };
        Ok(std::mem::take(items))
    }

    /// Takes the first `MOST_LISTED` (2000) unique themes from `items`: those that didn't read are skipped, and so is a
    /// second one of the same name.
    #[must_use]
    pub fn collect_listed(items: impl IntoIterator<Item = Option<Listed>>) -> Vec<Listed> {
        let mut themes: Vec<Listed> = Vec::new();
        for theme in items.into_iter().flatten() {
            if themes.len() == MOST_LISTED {
                break;
            }
            if themes.iter().all(|other| !other.theme.is_named(&theme.theme.name)) {
                themes.push(theme);
            }
        }
        themes
    }

    /// Reads a list of themes, as `glint-themes` publishes one: `{"glint":"themes","version":1,"themes":[…]}`. A theme in
    /// it that doesn't read is left out, and so is a second one of the same name.
    ///
    /// # Errors
    ///
    /// When `text` isn't JSON, isn't a list of themes, or is one for a newer Glint.
    pub fn parse_list(text: &str) -> Result<Vec<Listed>, ThemeFileError> {
        let items = Self::split_list(text)?;
        Ok(Self::collect_listed(items.iter().map(Listed::from_value)))
    }

    /// Whether it is called `name`, whatever the case.
    #[must_use]
    pub fn is_named(&self, name: &str) -> bool {
        self.name.to_lowercase() == name.to_lowercase()
    }

    /// Whether each of `words` is in its name, its author's, the line about it or its tags. They are what was typed, as
    /// [`telling`](super::make::telling) has it.
    #[must_use]
    pub fn has(&self, words: &[String]) -> bool {
        let said = [&self.name, &self.author, &self.about, &self.tags.join(" ")];
        let said = folded(&said.map(String::as_str).join(" "));
        words.iter().all(|word| said.contains(word))
    }

    /// The name of a file for a theme called `name`: its letters and digits in lower case, with `-` between the words. One
    /// with none that a file's name and a link can both have is called `theme.json`.
    #[must_use]
    pub fn file_name(name: &str) -> String {
        let words = name.split(|c: char| !c.is_ascii_alphanumeric());
        let words: Vec<String> = words
            .filter(|word| !word.is_empty())
            .map(str::to_ascii_lowercase)
            .collect();
        if words.is_empty() {
            "theme.json".to_string()
        } else {
            format!("{}.json", words.join("-"))
        }
    }

    /// The text of its file.
    ///
    /// # Errors
    ///
    /// When it can't be written as JSON.
    pub fn text(&self) -> serde_json::Result<String> {
        serde_json::to_string_pretty(self).map(|text| format!("{text}\n"))
    }

    /// What `root` says of a theme, each option on its own.
    fn from_fields(root: &Map<String, Value>) -> Self {
        /// The option called `key`, where it is there and reads.
        fn read<T: serde::de::DeserializeOwned>(root: &Map<String, Value>, key: &str) -> Option<T> {
            root.get(key).and_then(|value| T::deserialize(value).ok())
        }
        let line = |key, longest| one_line(root.get(key).and_then(Value::as_str).unwrap_or_default(), longest);
        Self {
            name: line("name", LONGEST_NAME),
            author: line("author", LONGEST_NAME),
            about: line("about", LONGEST_ABOUT),
            tags: tags_of(root),
            mode: read(root, "mode"),
            backdrop: read(root, "backdrop"),
            font: line("font", LONGEST_FONT),
            head_font: line("headFont", LONGEST_FONT),
            code_font: line("codeFont", LONGEST_FONT),
            number_font: line("numberFont", LONGEST_FONT),
            text_weight: read(root, "textWeight").unwrap_or_default(),
            stripes: read(root, "stripes").unwrap_or_default(),
            style: read(root, "style").unwrap_or_default(),
        }
    }
}

/// One of the community's themes, and what their list knows of it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Listed {
    /// The theme.
    pub theme: ThemeFile,
    /// The name of its file, such as `harbor.json`. Empty when the list has none that a file there can have.
    pub file: String,
    /// How many times it was downloaded.
    pub downloads: u64,
    /// How many of those times were in the seven days before the list was made.
    pub week: u64,
    /// The day it was added, as `2026-12-22`. Days in that form are in order as text is.
    pub added: String,
    /// Whether the list leaves its drawings out, so that the theme isn't whole before its file is there.
    pub partial: bool,
}

impl Listed {
    /// Whether `settings` look as the theme says, whose drawings aren't known where the list leaves them out.
    #[must_use]
    pub fn is_on(&self, settings: &Settings) -> bool {
        if !self.partial {
            return self.theme.is_on(settings);
        }
        self.theme.is_on_but_for_style(settings)
            && settings.style
                == Style {
                    drawings: settings.style.drawings.clone(),
                    ..self.theme.style.clone()
                }
    }

    /// The theme `value` lists. `None` where it isn't one.
    #[must_use]
    pub fn from_value(value: &Value) -> Option<Self> {
        Self::read(value)
    }

    /// The theme `value` lists. None where it isn't one.
    fn read(value: &Value) -> Option<Self> {
        let theme = ThemeFile::read(value).ok()?;
        let text = |key: &str| value.get(key).and_then(Value::as_str).unwrap_or_default();
        // The name goes into an address: what `file_name` makes, and nothing else.
        let file = text("file");
        let plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
        let is_name = file
            .strip_suffix(".json")
            .is_some_and(|stem| !stem.is_empty() && stem.chars().all(plain));
        let is_day = |text: &str| text.len() == 10 && text.chars().all(|c| c.is_ascii_digit() || c == '-');
        let count = |key: &str| value.get(key).and_then(Value::as_u64).unwrap_or(0);
        Some(Self {
            theme,
            file: if is_name { file.to_owned() } else { String::new() },
            downloads: count("downloads"),
            week: count("week"),
            added: Some(text("added"))
                .filter(|day| is_day(day))
                .unwrap_or_default()
                .to_owned(),
            partial: value.get("partial").and_then(Value::as_bool).unwrap_or(false),
        })
    }
}

/// The tags `root` has: small letters and digits, each once.
fn tags_of(root: &Map<String, Value>) -> Vec<String> {
    let mut tags: Vec<String> = Vec::new();
    let named = root
        .get("tags")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str);
    for tag in named.map(|tag| one_line(tag, LONGEST_TAG).to_lowercase()) {
        if tags.len() < MOST_TAGS && !tag.is_empty() && !tags.contains(&tag) {
            tags.push(tag);
        }
    }
    tags
}

/// The fields of `value` where it is a file of the kind `kind`, in a version this Glint reads.
///
/// # Errors
///
/// When it is something else, or in a later version.
fn file_of<'a>(kind: &str, value: &'a Value) -> Result<&'a Map<String, Value>, ThemeFileError> {
    let root = value.as_object().ok_or(ThemeFileError::NotTheme)?;
    if root.get("glint").and_then(Value::as_str) != Some(kind) {
        return Err(ThemeFileError::NotTheme);
    }
    if root.get("version").and_then(Value::as_u64).is_none_or(|v| v > VERSION) {
        return Err(ThemeFileError::Newer);
    }
    Ok(root)
}

/// `text` on one line, without what draws nothing or turns the text around it, and no longer than `longest`: a name comes
/// from a stranger and is shown among Glint's own words.
pub(super) fn one_line(text: &str, longest: usize) -> String {
    let hidden =
        |c: char| matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}');
    let shown = text.chars().filter(|&c| !hidden(c));
    let shown: String = shown.map(|c| if c.is_control() { ' ' } else { c }).collect();
    let words = shown.split_whitespace().collect::<Vec<_>>().join(" ");
    words.chars().take(longest).collect::<String>().trim_end().to_string()
}

impl Serialize for ThemeFile {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap as _;
        let mut out = serializer.serialize_map(None)?;
        out.serialize_entry("glint", "theme")?;
        out.serialize_entry("version", &VERSION)?;
        out.serialize_entry("name", &self.name)?;
        for (key, text) in [("author", &self.author), ("about", &self.about)] {
            if !text.is_empty() {
                out.serialize_entry(key, text)?;
            }
        }
        if !self.tags.is_empty() {
            out.serialize_entry("tags", &self.tags)?;
        }
        if let Some(mode) = self.mode {
            out.serialize_entry("mode", &mode)?;
        }
        if let Some(backdrop) = self.backdrop {
            out.serialize_entry("backdrop", &backdrop)?;
        }
        let fonts = [
            ("font", &self.font),
            ("headFont", &self.head_font),
            ("codeFont", &self.code_font),
            ("numberFont", &self.number_font),
        ];
        for (key, family) in fonts {
            if !family.is_empty() {
                out.serialize_entry(key, family)?;
            }
        }
        if self.text_weight != TextWeight::default() {
            out.serialize_entry("textWeight", &self.text_weight)?;
        }
        if self.stripes {
            out.serialize_entry("stripes", &true)?;
        }
        out.serialize_entry("style", &self.style)?;
        out.end()
    }
}

impl<'de> Deserialize<'de> for ThemeFile {
    /// As [`Self::parse`] reads one, for those Settings keeps: what can't be read of one is left out.
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(match Value::deserialize(deserializer)? {
            Value::Object(root) => Self::from_fields(&root),
            _ => Self::default(),
        })
    }
}
