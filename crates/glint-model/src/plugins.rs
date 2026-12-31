//! Plugins: folders that add to Glint. The `plugin.json` in one says what it is, what it adds and what its code may do
//! (docs/plugins.md).
//!
//! That file is read here, and what a menu has of the commands is chosen. `glint_core::plugins` finds the folders and
//! runs what is in them, once the person has allowed it.
//!
//! There are two kinds of plugin, and one can be both. The lines of its commands (`run`) start programs, which can do all
//! that the person can. Its code (`main`, whose functions its commands `call`) can do nothing but what its [`Permission`]s
//! say.
//!
//! The code of a plugin that Glint's own makers wrote can be a program in its folder ([`Native`]) in place of a file
//! that an engine runs. It is asked and answers as any code is, and runs only while its makers' signature of it holds.

use crate::custom::{self, LONGEST_LABEL, MOST_COMMANDS, hidden_in};
use crate::english;
use crate::file_dialog::can_name_a_file;
use crate::i18n::{self, Language};
use crate::po;
use crate::store::clean_name;
use crate::text::shortened;
use serde::Deserialize;
use std::collections::HashMap;
use std::iter;

pub use command::{MOST_NAMES, MenuOf, PluginCommand, in_menu};
pub use hooks::{Column, LONGEST_KEYWORD, Mark, Place, Preview, Search, Thumbnails, searches_for};
pub use of::OfPlugin;
pub use permission::{Agreed, Grant, MOST_PERMISSIONS, Permission, Reach, Read, Write};
pub use version::Version;

pub mod agents;
pub mod answer;
pub mod ask;
pub mod check;
mod command;
pub mod form;
mod hooks;
pub mod look;
pub mod make;
pub mod market;
pub mod nearby;
mod of;
pub mod page;
pub mod permission;
pub mod picture;
pub mod region;
pub mod signs;
#[cfg(test)]
mod tests;
pub mod value;
mod version;
pub mod wire;

/// The file that makes a folder a plugin.
pub const MANIFEST: &str = "plugin.json";

/// The most characters that are said of what is wrong in a [`MANIFEST`]. The parser quotes a word of it whole.
const LONGEST_FAULT: usize = 200;

/// The most characters of the line that says what a plugin is for.
const LONGEST_DESCRIPTION: usize = 200;

/// What a file of code is called at its end.
const CODE: [&str; 3] = [".ts", ".js", ".mjs"];

/// What a program is called at its end.
const PROGRAM: &str = ".exe";

/// The most characters of a signature as a manifest has it. One of minisign's has under 400.
const LONGEST_SIGNATURE: usize = 1_024;

/// A plugin, as its [`MANIFEST`] has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plugin {
    /// The name of its folder, which no other plugin has.
    pub id: String,
    /// What it is called: as its folder is, when it doesn't say.
    pub name: String,
    /// What it says of itself.
    pub about: About,
    /// The file its code starts in, from its folder and with `/` between the names. Without one it has no code.
    pub main: Option<String>,
    /// The program in its folder that is its code, where it has one: no engine runs that.
    pub native: Option<Native>,
    /// What its code may do.
    pub may: Vec<Permission>,
    /// Its commands, in its own order.
    pub commands: Vec<PluginCommand>,
    /// What it shows of files.
    pub previews: Vec<Preview>,
    /// The thumbnails it draws.
    pub thumbnails: Vec<Thumbnails>,
    /// Its columns of the file list.
    pub columns: Vec<Column>,
    /// The functions that say which items of a folder have a [`Mark`].
    pub marks: Vec<String>,
    /// Its answers in the palette.
    pub searches: Vec<Search>,
    /// Its own pages, which the sidebar leads to.
    pub places: Vec<Place>,
    /// Its texts in other languages: by the language's code, and then by the text as the manifest has it.
    words: HashMap<String, HashMap<String, String>>,
}

/// A program that is a plugin's code. Glint runs none but one that its own makers signed, whatever a manifest says:
/// `glint_core::plugins` looks at the signature each time before it starts one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Native {
    /// The program, by its name in the plugin's folder.
    pub exe: String,
    /// What it was signed with: a signature of minisign's, as its text or as that in base64.
    pub sig: String,
}

/// What a plugin says of itself, all of it for people. One that somebody wrote for themselves alone says none of it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct About {
    /// Which version of it this is.
    pub version: Option<Version>,
    /// What it is for, in a line.
    pub description: Option<String>,
    /// Who made it.
    pub author: Option<String>,
    /// The license it is under, by its SPDX id.
    pub license: Option<String>,
    /// What it is about.
    pub categories: Vec<Category>,
}

/// What a plugin is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Category {
    /// Photos, drawings and what is done with them.
    Pictures,
    /// Texts, tables and PDFs.
    Documents,
    /// Music and videos.
    Media,
    /// For who writes software.
    Developer,
    /// Folders that aren't on this PC's drives.
    Places,
    /// Keeping files in order.
    Order,
    /// What Glint looks like.
    Looks,
}

impl Category {
    /// All of them, in the order they are listed.
    pub const ALL: [Self; 7] = [
        Self::Pictures,
        Self::Documents,
        Self::Media,
        Self::Developer,
        Self::Places,
        Self::Order,
        Self::Looks,
    ];

    /// As a manifest has it.
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::Pictures => "pictures",
            Self::Documents => "documents",
            Self::Media => "media",
            Self::Developer => "developer",
            Self::Places => "places",
            Self::Order => "order",
            Self::Looks => "looks",
        }
    }

    /// What it is called, in English.
    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::Pictures => english!("Pictures"),
            Self::Documents => english!("Documents and data"),
            Self::Media => english!("Video and audio"),
            Self::Developer => english!("Development"),
            Self::Places => english!("Places and devices"),
            Self::Looks => english!("Appearance"),
            Self::Order => english!("Tidying up"),
        }
    }
}

/// One of the things that a plugin adds to Glint.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Added<'a> {
    /// A command of the right-click menus and the palette.
    Command(&'a PluginCommand),
    /// What it shows of a file.
    Preview(&'a Preview),
    /// Thumbnails of files.
    Thumbnails(&'a Thumbnails),
    /// A column of the file list.
    Column(&'a Column),
    /// Marks on files, however many functions say them.
    Marks,
    /// Answers in the palette.
    Search(&'a Search),
    /// A page of its own.
    Place(&'a Place),
}

impl<'a> Added<'a> {
    /// What it is called in the [`MANIFEST`]. Marks and thumbnails have no name.
    #[must_use]
    pub fn label(self) -> Option<&'a str> {
        Some(match self {
            Self::Command(command) => &command.command.label,
            Self::Preview(preview) => &preview.label,
            Self::Column(column) => &column.label,
            Self::Marks | Self::Thumbnails(_) => return None,
            Self::Search(search) => &search.label,
            Self::Place(place) => &place.label,
        })
    }
}

/// What is wrong in a [`MANIFEST`]. Settings words it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fault {
    /// It isn't JSON, or not the JSON of a plugin: what and where, as the parser says it.
    Json(String),
    /// The plugin is for this version of Glint and later ones.
    NeedsGlint(Version),
    /// This is written for a version, under the key, and is none.
    NotAVersion {
        /// `version` or `glint`.
        key: &'static str,
        /// What is written there.
        written: String,
    },
    /// This is written for the file its code starts in, and is no such file in its folder.
    NotCode(String),
    /// This is written for the program that is its code, and is no program in its folder.
    NotAProgram(String),
    /// It names a program that is its code, and no signature of it that could be one.
    NotSigned,
    /// It has more of these than it can have ([`Part::most`]).
    TooMany(Part),
    /// Something is wrong in one of its parts.
    In {
        /// What the part is.
        part: Part,
        /// Which of them, counted from 1.
        number: usize,
        /// What.
        problem: Problem,
    },
}

impl Fault {
    /// The line of the file that it is in, and the character there, both from 1 on, where the parser says so.
    #[must_use]
    pub fn place(&self) -> Option<(u32, u32)> {
        let Self::Json(said) = self else {
            return None;
        };
        let (_, place) = said.rsplit_once(" at line ")?;
        let (line, column) = place.split_once(" column ")?;
        // The parser counts the characters of a line from 0 on where it hasn't read one yet.
        Some((line.parse().ok()?, column.parse::<u32>().ok()?.max(1)))
    }
}

/// What a manifest has several of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    /// A command.
    Command,
    /// What it shows of a file.
    Preview,
    /// Thumbnails of files.
    Thumbnails,
    /// A column of the file list.
    Column,
    /// Marks on files.
    Marks,
    /// Answers in the palette.
    Search,
    /// A page of its own.
    Place,
    /// What its code may do.
    Permission,
}

impl Part {
    /// The key of the [`MANIFEST`] that they are under.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Command => "commands",
            Self::Preview => "previews",
            Self::Thumbnails => "thumbnails",
            Self::Column => "columns",
            Self::Marks => "marks",
            Self::Search => "search",
            Self::Place => "places",
            Self::Permission => "may",
        }
    }

    /// The most a plugin can have.
    #[must_use]
    pub const fn most(self) -> usize {
        match self {
            Self::Command => MOST_COMMANDS,
            Self::Preview | Self::Column => 20,
            Self::Thumbnails | Self::Marks | Self::Search => 5,
            Self::Place => 10,
            Self::Permission => MOST_PERMISSIONS,
        }
    }

    /// Reads each of `written` with `read`, which is given those read before it.
    ///
    /// # Errors
    ///
    /// When there are too many, or something is wrong in one.
    fn each<W, T>(self, written: Vec<W>, read: impl Fn(W, &[T]) -> Result<T, Problem>) -> Result<Vec<T>, Fault> {
        if written.len() > self.most() {
            return Err(Fault::TooMany(self));
        }
        let mut parts = Vec::with_capacity(written.len());
        for (before, one) in written.into_iter().enumerate() {
            let part = read(one, &parts).map_err(|problem| Fault::In {
                part: self,
                number: before + 1,
                problem,
            })?;
            parts.push(part);
        }
        Ok(parts)
    }
}

/// What is wrong in a part of a [`MANIFEST`]. Settings words it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    /// Its label, its types or the line of a command can't be kept, for a reason that a command of the person's own has
    /// too.
    Command(custom::Problem),
    /// It has both a line to run and a function to call, or neither.
    NotOneWay,
    /// It calls a function, and the plugin has no code.
    NoCode,
    /// This is written for a function of the plugin's code, and none is called like it.
    NotAFunction(String),
    /// A preview doesn't say which files it is for, or thumbnails don't.
    NoTypes,
    /// A command is for files that end in something, and for folders alone.
    TypesOfFolders,
    /// This is written for what lies around the items of a command, and nothing can be called like it.
    NotAName(String),
    /// There are over [`MOST_NAMES`] of them.
    TooManyNames,
    /// A command is for more items at least than at most.
    NoCount,
    /// This is written for the keyword of a search, and isn't up to [`LONGEST_KEYWORD`] small letters and digits.
    NotAKeyword(String),
    /// A search has no keyword, and its plugin reaches servers: it would get all that is typed in the palette.
    NoKeyword,
    /// It asks for nothing that a plugin can do, or for several things in one entry.
    NotOnePermission,
    /// It asks for this, which a plugin can't be given or which this version of Glint doesn't know.
    UnknownPermission(String),
    /// It doesn't say what the plugin needs that for.
    NoReason,
    /// It says so in over [`permission::LONGEST_REASON`] characters.
    LongReason,
    /// This character is in what it says, and wouldn't be seen.
    Hidden(char),
}

/// The least version of Glint that a [`MANIFEST`] is for. It is read by itself first: in the rest there can be something
/// that only a later version knows.
#[derive(Deserialize)]
struct Least {
    glint: Option<String>,
}

/// A [`MANIFEST`] as it is written. Keys that aren't here are for a later version of Glint, or a mistake.
#[derive(Deserialize)]
struct Written {
    name: Option<String>,
    version: Option<String>,
    description: Option<String>,
    author: Option<String>,
    license: Option<String>,
    #[serde(default)]
    categories: Vec<String>,
    main: Option<String>,
    native: Option<WrittenNative>,
    #[serde(default)]
    may: Vec<permission::Written>,
    #[serde(default)]
    commands: Vec<command::Written>,
    #[serde(default)]
    previews: Vec<hooks::WrittenPreview>,
    #[serde(default)]
    thumbnails: Vec<hooks::WrittenThumbnails>,
    #[serde(default)]
    columns: Vec<hooks::WrittenColumn>,
    #[serde(default)]
    marks: Vec<hooks::WrittenMarks>,
    #[serde(default)]
    search: Vec<hooks::WrittenSearch>,
    #[serde(default)]
    places: Vec<hooks::WrittenPlace>,
    #[serde(default)]
    words: HashMap<String, HashMap<String, String>>,
}

/// The program that is a plugin's code, as its [`MANIFEST`] has it.
#[derive(Deserialize)]
struct WrittenNative {
    exe: String,
    #[serde(default)]
    sig: String,
}

impl WrittenNative {
    /// The program that it names, with a signature that can be one.
    ///
    /// # Errors
    ///
    /// When it names no program in the plugin's own folder, or says no signature.
    fn read(self) -> Result<Native, Fault> {
        let Self { exe, sig } = self;
        let stem = exe.to_lowercase();
        let stem = stem.strip_suffix(PROGRAM).unwrap_or_default();
        let is_name = !stem.is_empty()
            && !exe.starts_with('.')
            && exe.chars().count() <= LONGEST_LABEL
            && can_name_a_file(&exe)
            && hidden_in(&exe).is_none();
        if !is_name {
            return Err(Fault::NotAProgram(shortened(&exe, LONGEST_LABEL).into_owned()));
        }
        let sig = sig.trim();
        if sig.is_empty() || sig.len() > LONGEST_SIGNATURE {
            return Err(Fault::NotSigned);
        }
        Ok(Native {
            exe,
            sig: sig.to_owned(),
        })
    }
}

impl Plugin {
    /// The plugin in the folder called `id`, whose [`MANIFEST`] has `text`.
    ///
    /// # Errors
    ///
    /// The first thing that is wrong in it, and before that if it is for a later version of Glint.
    pub fn read(id: &str, text: &str) -> Result<Self, Fault> {
        Self::read_by(Version::of_glint(), id, text)
    }

    /// [`Self::read`] by the version `glint` of Glint.
    ///
    /// # Errors
    ///
    /// As [`Self::read`].
    fn read_by(glint: Version, id: &str, text: &str) -> Result<Self, Fault> {
        // Some editors start a file with a mark of its encoding.
        let text = text.strip_prefix('\u{FEFF}').unwrap_or(text);
        if let Ok(Least { glint: Some(least) }) = serde_json::from_str(text) {
            let least = Version::read_least(&least).ok_or_else(|| not_a_version("glint", &least))?;
            if least > glint {
                return Err(Fault::NeedsGlint(least));
            }
        }
        let written: Written = serde_json::from_str(text)
            .map_err(|error| Fault::Json(shortened(&error.to_string(), LONGEST_FAULT).into_owned()))?;
        let main = written.main.map(code).transpose()?;
        let native = written.native.map(WrittenNative::read).transpose()?;
        let may = Part::Permission.each(written.may, |permission, _| permission.read())?;
        let has_code = main.is_some() || native.is_some();
        let commands = Part::Command.each(written.commands, |command, before| command.read(before, has_code))?;
        let previews = Part::Preview.each(written.previews, |preview, before| preview.read(before, has_code))?;
        let thumbnails = Part::Thumbnails.each(written.thumbnails, |thumbnails, _| thumbnails.read(has_code))?;
        let columns = Part::Column.each(written.columns, |column, before| column.read(before, has_code))?;
        let marks = Part::Marks.each(written.marks, |marks, _| marks.read(has_code))?;
        let mut grants = may.iter().flat_map(|permission: &Permission| &permission.grants);
        let reaches = grants.any(|grant| matches!(grant, Grant::Reach(_)));
        let searches = Part::Search.each(written.search, |search, before| search.read(before, has_code, reaches))?;
        let places = Part::Place.each(written.places, |place, before| place.read(before, has_code))?;
        let version = written
            .version
            .map(|version| Version::read(&version).ok_or_else(|| not_a_version("version", &version)))
            .transpose()?;
        let line = |text: Option<String>, longest| {
            let line = text.map(|text| clean_name(&text, longest));
            line.filter(|line| !line.is_empty())
        };
        // One that a later version of Glint knows is none here.
        let category = |id: &String| Category::ALL.into_iter().find(|category| category.id() == id);
        Ok(Self {
            id: id.to_owned(),
            name: line(written.name, LONGEST_LABEL).unwrap_or_else(|| id.to_owned()),
            about: About {
                version,
                description: line(written.description, LONGEST_DESCRIPTION),
                author: line(written.author, LONGEST_LABEL),
                license: line(written.license, LONGEST_LABEL),
                categories: written.categories.iter().filter_map(category).collect(),
            },
            main,
            native,
            may,
            commands,
            previews,
            thumbnails,
            columns,
            marks,
            searches,
            places,
            words: written.words.into_iter().map(said_in).collect(),
        })
    }

    /// What it is called in the interface's language.
    #[must_use]
    pub fn title(&self) -> &str {
        self.say(&self.name)
    }

    /// Whether it has code: a file that an engine runs, or a program of its own.
    #[must_use]
    pub const fn has_code(&self) -> bool {
        self.main.is_some() || self.native.is_some()
    }

    /// Whether its code is run by the engine that Glint downloads for that. A program of its own runs by itself.
    #[must_use]
    pub const fn needs_engine(&self) -> bool {
        self.main.is_some() && self.native.is_none()
    }

    /// What it is for, in the interface's language.
    #[must_use]
    pub fn purpose(&self) -> Option<&str> {
        self.about.description.as_deref().map(|text| self.say(text))
    }

    /// The command called `label`.
    #[must_use]
    pub fn command(&self, label: &str) -> Option<&PluginCommand> {
        self.commands.iter().find(|command| command.command.label == label)
    }

    /// All that it adds to Glint, in the order that people look for it.
    pub fn adds(&self) -> impl Iterator<Item = Added<'_>> {
        let marks = (!self.marks.is_empty()).then_some(Added::Marks);
        iter::empty()
            .chain(self.commands.iter().map(Added::Command))
            .chain(self.previews.iter().map(Added::Preview))
            .chain(self.thumbnails.iter().map(Added::Thumbnails))
            .chain(self.places.iter().map(Added::Place))
            .chain(self.columns.iter().map(Added::Column))
            .chain(marks)
            .chain(self.searches.iter().map(Added::Search))
    }

    /// Whether it has nothing that this version of Glint can use.
    #[must_use]
    pub fn adds_nothing(&self) -> bool {
        self.adds().next().is_none()
    }

    /// Whether it starts programs, by a line of its commands or from its code. Nothing holds those back.
    #[must_use]
    pub fn starts_programs(&self) -> bool {
        let mut grants = self.may.iter().flat_map(|permission| &permission.grants);
        self.commands.iter().any(|command| command.call.is_none()) || grants.any(|grant| matches!(grant, Grant::Run(_)))
    }

    /// `text`, one of its own, as it says it in the interface's language. It is as the manifest has it when that says
    /// nothing else.
    #[must_use]
    pub fn say<'a>(&'a self, text: &'a str) -> &'a str {
        let said = self.words_here().find_map(|words| words.get(text));
        said.map_or(text, String::as_str)
    }

    /// Whether it speaks the interface's language. What a manifest has itself is in English.
    #[must_use]
    pub fn is_translated(&self) -> bool {
        i18n::current() == Language::En || self.words_here().next().is_some()
    }

    /// Its words in the interface's language.
    fn words_here(&self) -> impl Iterator<Item = &HashMap<String, String>> {
        let language = i18n::current().code();
        // "pt" is for "pt-BR" too.
        let general = language.split('-').next().unwrap_or(language);
        [language, general].into_iter().filter_map(|code| self.words.get(code))
    }
}

/// The `words` of a manifest in the language with this `code`, without those that wouldn't be seen. Where they are read
/// from the right, they are put in order as Glint's own are.
fn said_in((code, words): (String, HashMap<String, String>)) -> (String, HashMap<String, String>) {
    let is_seen = |said: &str| {
        !said.trim().is_empty() && said.chars().count() <= LONGEST_DESCRIPTION && hidden_in(said).is_none()
    };
    let from_the_right = Language::from_code(&code).filter(|&language| i18n::is_rtl(language));
    let shown = words.into_iter().filter(|(_, said)| is_seen(said));
    let ordered = shown.map(|(text, said)| match from_the_right {
        Some(language) => {
            let said = i18n::from_its_side(language, po::in_order(&said).into()).into_owned();
            (text, said)
        }
        None => (text, said),
    });
    (code, ordered.collect())
}

/// What `written` is under `key`, where a version has to be.
fn not_a_version(key: &'static str, written: &str) -> Fault {
    Fault::NotAVersion {
        key,
        written: shortened(written, LONGEST_LABEL).into_owned(),
    }
}

/// `main` as it is written, when it is the way to a file of code in the plugin's folder.
///
/// # Errors
///
/// When it leads elsewhere, or to another kind of file.
fn code(main: String) -> Result<String, Fault> {
    let is_name = |name: &str| {
        !name.starts_with('.') && !name.ends_with(['.', ' ']) && can_name_a_file(name) && hidden_in(name).is_none()
    };
    let is_code = CODE.iter().any(|end| main.ends_with(end));
    if is_code && main.chars().count() <= LONGEST_FAULT && main.split('/').all(is_name) {
        Ok(main)
    } else {
        Err(Fault::NotCode(shortened(&main, LONGEST_LABEL).into_owned()))
    }
}

/// Looks whether `call` can be a function of a plugin's code. `has_code` is whether the plugin has any.
///
/// # Errors
///
/// When it can't.
fn check_call(call: &str, has_code: bool) -> Result<(), Problem> {
    let is_word = call.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
    if !is_word || call.is_empty() || call.starts_with(|c: char| c.is_ascii_digit()) || call.len() > LONGEST_LABEL {
        return Err(Problem::NotAFunction(shortened(call, LONGEST_LABEL).into_owned()));
    }
    if has_code { Ok(()) } else { Err(Problem::NoCode) }
}

/// The extensions that `written` stands for.
///
/// # Errors
///
/// When no file's name can end like one of them.
pub fn extensions(written: &[String]) -> Result<Vec<String>, Problem> {
    let read = |written: &String| extension(written).map_err(Problem::Command);
    written.iter().map(read).collect()
}

/// The extension that `written` stands for: "png", ".PNG" and "*.png" are one.
///
/// # Errors
///
/// When no file's name can end like it.
pub(crate) fn extension(written: &str) -> Result<String, custom::Problem> {
    let of = written.trim().trim_start_matches(['*', '.']).to_lowercase();
    // What comes after the last dot of a name has none, and a name has none of the others.
    if of.is_empty() || of.contains(['.', '*', '?', '/', '\\', ':', '|', '<', '>', '"', ',', ';', ' ']) {
        return Err(custom::Problem::NotAnExtension(
            shortened(written, LONGEST_LABEL).into_owned(),
        ));
    }
    Ok(of)
}

/// `text` as one line of at most `longest` characters. `None` when there is nothing in it, or something that can't be seen:
/// who reads it wouldn't know what it says.
#[must_use]
pub fn line_of(text: &str, longest: usize) -> Option<String> {
    let line = clean_name(text, longest);
    (!line.is_empty() && hidden_in(&line).is_none()).then_some(line)
}
