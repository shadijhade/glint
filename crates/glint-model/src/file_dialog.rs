//! Another program's Open, Save As or folder dialog, as Glint answers it in a window of its own: what the dialog asks
//! for, which files the kinds in its box take, and what a name typed into it means.
//!
//! The program's dialog stays the real one, behind Glint's window, and is given the answer in its own name box. So
//! nothing here decides what becomes of a file: the dialog adds an extension and asks before a file is replaced, as it
//! does for a name typed into it by hand.

use crate::paths::{join_path, parent_path, trim_separators, volume_of};
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

mod kept;
mod own_name;
mod rows;

pub use kept::{DialogMemory, FileDialogSettings, Offered, ProgramFolders, program_name};
pub use own_name::{OwnName, typed_on};
pub use rows::{Chosen, completed, taken};

/// What a dialog asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wants {
    /// Files that exist.
    Open {
        /// The program takes more than one.
        several: bool,
    },
    /// A folder that exists.
    Folder,
    /// The folder and the name to save a file under.
    Save,
}

/// One of the kinds of file in a dialog's box, such as "JPEG image (*.jpg;*.jpeg)".
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FileKind {
    /// What the box says, without the patterns after it.
    pub name: String,
    /// What a file's name must match, in lower case. Empty when every file is taken, or the box doesn't say which are:
    /// Windows leaves the patterns out while it hides extensions.
    patterns: Vec<String>,
}

impl FileKind {
    /// Reads a line of the box. The patterns are in its last brackets, with semicolons between them.
    #[must_use]
    pub fn read(text: &str) -> Self {
        let text = text.trim();
        let in_brackets = text
            .rsplit_once('(')
            .and_then(|(name, rest)| Some((name.trim(), patterns(rest.trim_end().strip_suffix(')')?)?)));
        let (name, patterns) = match in_brackets {
            Some((name, patterns)) if !name.is_empty() => (name, patterns),
            Some((_, patterns)) => (text, patterns),
            // A line that is nothing but patterns is their name too.
            None => (text, patterns(text).unwrap_or_default()),
        };
        Self::of(name, patterns)
    }

    /// The kind `name` of the files that match one of `patterns`.
    fn of(name: &str, mut patterns: Vec<String>) -> Self {
        // With "every file" among them, they leave nothing out.
        if patterns.iter().any(|pattern| matches!(pattern.as_str(), "*" | "*.*")) {
            patterns.clear();
        }
        Self {
            name: name.to_owned(),
            patterns,
        }
    }

    /// The kind that a pattern typed into the name box makes, such as `*.txt`. `None` for text that is no pattern.
    #[must_use]
    pub fn typed(text: &str) -> Option<Self> {
        Some(Self::of(text.trim(), patterns(text)?))
    }

    /// Whether a file of this name is of this kind, in any case.
    #[must_use]
    pub fn takes(&self, name: &str) -> bool {
        self.takes_all() || self.takes_lower(&name.to_lowercase())
    }

    /// [`FileKind::takes`] for a name that is in lower case already, as a listing has it.
    #[must_use]
    pub fn takes_lower(&self, lower: &str) -> bool {
        self.takes_all()
            || self.patterns.iter().any(|pattern| {
                match pattern.strip_prefix('*').filter(|end| !end.contains(WILD)) {
                    // Nearly every pattern is `*.jpg`, and a folder can have a hundred thousand names.
                    Some(end) => lower.ends_with(end),
                    None => matches(&pattern.chars().collect::<Vec<_>>(), &lower.chars().collect::<Vec<_>>()),
                }
            })
    }

    /// Whether it leaves no file out.
    #[must_use]
    pub fn takes_all(&self) -> bool {
        self.patterns.is_empty()
    }

    /// What a file's name must match to be of this kind, in lower case (`*.jpg`). Empty when every file is.
    #[must_use]
    pub fn patterns(&self) -> &[String] {
        &self.patterns
    }

    /// The extensions of its patterns (`jpg`, `jpeg`), the first of which Windows gives a name without one.
    pub fn extensions(&self) -> impl Iterator<Item = &str> {
        self.patterns
            .iter()
            .filter_map(|pattern| pattern.strip_prefix("*."))
            .filter(|extension| !extension.is_empty() && !extension.contains(WILD))
    }
}

/// The characters that stand for others in a pattern.
const WILD: [char; 2] = ['*', '?'];

/// The patterns in `text`, in lower case: `*.jpg;*.jpeg`. `None` unless every part of it is one.
fn patterns(text: &str) -> Option<Vec<String>> {
    let found: Vec<String> = text
        .split([';', ','])
        .map(|part| part.trim().to_lowercase())
        .filter(|part| !part.is_empty())
        .collect();
    (!found.is_empty() && found.iter().all(|part| part.contains(WILD))).then_some(found)
}

/// Whether `name` matches `pattern`, where `*` stands for any characters and `?` for one.
fn matches(pattern: &[char], name: &[char]) -> bool {
    let (mut at, mut of) = (0, 0);
    // Where the last `*` was, and how much of the name it stands for so far.
    let mut star: Option<(usize, usize)> = None;
    while let Some(&letter) = name.get(of) {
        match pattern.get(at) {
            Some('*') => {
                star = Some((at, of));
                at += 1;
            }
            Some(&wanted) if wanted == '?' || wanted == letter => {
                at += 1;
                of += 1;
            }
            _ => {
                let Some((was, taken)) = star else {
                    return false;
                };
                star = Some((was, taken + 1));
                at = was + 1;
                of = taken + 1;
            }
        }
    }
    pattern.iter().skip(at).all(|&rest| rest == '*')
}

/// What is at a path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum There {
    /// Nothing, or nothing this account may see.
    Nothing,
    /// A file.
    File,
    /// A folder.
    Folder,
}

/// What the text in the name box means.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Typed {
    /// Nothing is typed.
    Nothing,
    /// Glint's window goes to this folder.
    GoTo(PathBuf),
    /// The dialog's answer.
    Answer(Answer),
    /// Only the files that match are shown.
    Only(FileKind),
    /// No answer yet, and why.
    Refused(Refused),
}

/// The answer to a dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    /// The files to open, by their whole paths.
    Files(Vec<PathBuf>),
    /// The folder.
    Folder(PathBuf),
    /// Where to save.
    Save(SaveAs),
    /// A web address, whose file the dialog fetches itself.
    Address(String),
}

impl Answer {
    /// The folder that is chosen, or that what is chosen is in.
    #[must_use]
    pub fn folder(&self) -> Option<&Path> {
        match self {
            Self::Files(files) => files.first()?.parent(),
            Self::Folder(folder) => Some(folder),
            Self::Save(save) => save.path.parent(),
            Self::Address(_) => None,
        }
    }

    /// The files that the program has once it used this answer: the ones it opens, or what the one it saves can be
    /// named when `kind` is the kind chosen ([`SaveAs::may_be`]). None for a folder or a web address.
    #[must_use]
    pub fn files(&self, kind: &FileKind) -> Vec<PathBuf> {
        match self {
            Self::Files(files) => files.clone(),
            Self::Save(save) => save.may_be(kind),
            Self::Folder(_) | Self::Address(_) => Vec::new(),
        }
    }
}

/// Where a file is saved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SaveAs {
    /// The whole path. The dialog adds the extension of the kind chosen to one without.
    pub path: PathBuf,
    /// The name was typed in quotes: the dialog adds nothing to it.
    pub exactly: bool,
    /// The file of this name that is there, which the dialog asks about.
    pub taken: Option<PathBuf>,
}

impl SaveAs {
    /// The most extensions of a kind that [`SaveAs::may_be`] tries.
    const MOST_EXTENSIONS: usize = 4;

    /// The names the saved file can have, of which the program writes one: the file that is replaced; or the path as it
    /// is and, unless it was typed in quotes, with each extension of `kind` that it doesn't end in, as the dialog or its
    /// program can add one. But for the file replaced, none of them was there when this was read.
    #[must_use]
    pub fn may_be(&self, kind: &FileKind) -> Vec<PathBuf> {
        if let Some(taken) = &self.taken {
            return vec![taken.clone()];
        }
        let mut files = vec![self.path.clone()];
        if self.exactly {
            return files;
        }
        let has = self.path.extension().and_then(OsStr::to_str).map(str::to_lowercase);
        let extensions = kind.extensions().filter(|extension| has.as_deref() != Some(*extension));
        for extension in extensions.take(Self::MOST_EXTENSIONS) {
            let mut with = self.path.clone().into_os_string();
            with.push(".");
            with.push(extension);
            files.push(with.into());
        }
        files
    }
}

/// Why a typed name isn't an answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refused {
    /// There is no file of this name.
    NoFile(String),
    /// There is no such folder.
    NoFolder(String),
    /// A file can't have this name.
    BadName(String),
    /// The program takes one file only.
    OneOnly,
    /// Glint shows a place that isn't a folder, such as Recent: a file can't be saved there.
    NotHere,
}

/// What the dialog is, as far as what is typed into it goes.
#[derive(Clone, Copy, Debug)]
pub struct Asks<'a> {
    /// What it asks for.
    pub wants: Wants,
    /// The folder Glint's window shows, which a name alone is in. `None` while it shows a place that isn't a folder.
    pub folder: Option<&'a str>,
    /// The kind of file chosen in its box.
    pub kind: &'a FileKind,
}

impl Asks<'_> {
    /// What `text` means, typed into the name box. `whole` makes a path absolute, with its variables filled in, and
    /// `there` says what is at one.
    pub fn read(&self, text: &str, whole: &dyn Fn(&str) -> Option<String>, there: &dyn Fn(&Path) -> There) -> Typed {
        let text = text.trim();
        if text.is_empty() {
            return Typed::Nothing;
        }
        if is_web_address(text) && matches!(self.wants, Wants::Open { .. }) {
            return Typed::Answer(Answer::Address(text.to_owned()));
        }
        let quoted = in_quotes(text);
        match (&quoted, self.wants) {
            // Several names, each in quotes.
            (Some(names), Wants::Open { several }) if names.len() > 1 => {
                if !several {
                    return Typed::Refused(Refused::OneOnly);
                }
                return self.each(names, whole, there);
            }
            (Some(names), _) if names.len() > 1 => return Typed::Refused(Refused::BadName(text.to_owned())),
            _ => {}
        }
        let name = match quoted.as_deref() {
            Some([one]) => *one,
            _ => text,
        };
        // A file is saved as `what?` by mistake, and `*.txt` is no name.
        if name.starts_with('*') || (name.contains(WILD) && self.wants != Wants::Save) {
            return match FileKind::typed(name).filter(|_| !name.contains(SEPARATORS)) {
                Some(kind) => Typed::Only(kind),
                None => Typed::Refused(Refused::BadName(name.to_owned())),
            };
        }
        let Some(path) = self.place(name, whole) else {
            return Typed::Refused(Refused::NotHere);
        };
        // `..` is a way to a folder, not one of its names.
        if name.split(SEPARATORS).all(|step| matches!(step, "" | "." | ".."))
            && there(Path::new(&path)) == There::Folder
        {
            return Typed::GoTo(path.into());
        }
        match self.wants {
            Wants::Folder => match there(Path::new(&path)) {
                There::Folder => Typed::Answer(Answer::Folder(path.into())),
                There::File | There::Nothing => Typed::Refused(Refused::NoFolder(name.to_owned())),
            },
            Wants::Open { .. } => match there(Path::new(&path)) {
                There::Folder => Typed::GoTo(path.into()),
                There::File => Typed::Answer(Answer::Files(vec![path.into()])),
                There::Nothing => match self.with_extension(&path, there) {
                    Some(found) => Typed::Answer(Answer::Files(vec![found.into()])),
                    None => Typed::Refused(Refused::NoFile(name.to_owned())),
                },
            },
            Wants::Save => self.save_as(name, &path, quoted.is_some(), there),
        }
    }

    /// The files of these names, which are all there.
    fn each(&self, names: &[&str], whole: &dyn Fn(&str) -> Option<String>, there: &dyn Fn(&Path) -> There) -> Typed {
        let mut files = Vec::with_capacity(names.len());
        for &name in names {
            let Some(path) = self.place(name, whole) else {
                return Typed::Refused(Refused::NotHere);
            };
            match there(Path::new(&path)) {
                There::File => files.push(path.into()),
                There::Folder | There::Nothing => match self.with_extension(&path, there) {
                    Some(found) => files.push(found.into()),
                    None => return Typed::Refused(Refused::NoFile(name.to_owned())),
                },
            }
        }
        Typed::Answer(Answer::Files(files))
    }

    /// The whole path of `name`: itself when it starts at a drive, a share, the home folder or a variable, and in the
    /// folder shown otherwise. `None` without a folder for it to be in.
    fn place(&self, name: &str, whole: &dyn Fn(&str) -> Option<String>) -> Option<String> {
        let flipped = name.replace('/', "\\");
        if stands_alone(&flipped) {
            return whole(&flipped);
        }
        let folder = self.folder?;
        // `\Work` is at the top of the drive, or of the share, the folder is on.
        if flipped.starts_with('\\') {
            return whole(&join_path(volume_of(folder), flipped.trim_start_matches('\\')));
        }
        whole(&join_path(folder, &flipped))
    }

    /// The file at `path` with one of the chosen kind's extensions, when it was typed without one.
    fn with_extension(&self, path: &str, there: &dyn Fn(&Path) -> There) -> Option<String> {
        self.kind
            .extensions()
            .map(|extension| format!("{path}.{extension}"))
            .find(|path| there(Path::new(path)) == There::File)
    }

    /// Where a file is saved as `name`, at `path`: into a folder that is there, under a name a file can have. One in
    /// quotes (`exactly`) is kept as it is, where the dialog would add an extension.
    fn save_as(&self, name: &str, path: &str, exactly: bool, there: &dyn Fn(&Path) -> There) -> Typed {
        let at = there(Path::new(path));
        if at == There::Folder {
            return Typed::GoTo(path.into());
        }
        let after_drive = match name.split_at_checked(2) {
            Some((drive, rest)) if stands_alone(drive) => rest,
            _ => name,
        };
        let last = last_name(name).unwrap_or_default();
        if after_drive.contains(NOT_IN_NAMES) || (!last.is_empty() && !can_name_a_file(last)) {
            return Typed::Refused(Refused::BadName(name.to_owned()));
        }
        // `C:\Work\` names a folder, and it isn't there.
        if last.is_empty() {
            return Typed::Refused(Refused::NoFolder(name.to_owned()));
        }
        let folder = parent_path(path);
        if there(Path::new(&folder)) != There::Folder {
            return Typed::Refused(Refused::NoFolder(folder));
        }
        let taken = match at {
            There::File => Some(path.to_owned()),
            There::Folder | There::Nothing if exactly => None,
            There::Folder | There::Nothing => self.with_extension(path, there),
        };
        Typed::Answer(Answer::Save(SaveAs {
            path: path.into(),
            exactly,
            taken: taken.map(PathBuf::from),
        }))
    }
}

/// The characters no name has, the separators aside.
const NOT_IN_NAMES: [char; 7] = [':', '*', '?', '"', '<', '>', '|'];

/// What a file dialog's box takes as the end of a folder's name.
const SEPARATORS: [char; 2] = ['\\', '/'];

/// The last name of a path, which is empty for one that ends with a separator.
fn last_name(path: &str) -> Option<&str> {
    path.rsplit(SEPARATORS).next()
}

/// Whether `path` says where it is without a folder to start from: `C:…`, `\\server…`, `~`, `%USERPROFILE%…`.
fn stands_alone(path: &str) -> bool {
    let mut letters = path.chars();
    let drive = letters.next().is_some_and(|letter| letter.is_ascii_alphabetic()) && letters.next() == Some(':');
    drive || path.starts_with("\\\\") || path == "~" || path.starts_with("~\\") || path.starts_with('%')
}

/// Whether `text` is an address Windows' Open dialog fetches a file from.
fn is_web_address(text: &str) -> bool {
    ["https://", "http://"].iter().any(|scheme| {
        text.split_at_checked(scheme.len())
            .is_some_and(|(start, rest)| start.eq_ignore_ascii_case(scheme) && !rest.is_empty())
    })
}

/// The names in `text` when each is in quotes, as a dialog writes several: `"a.txt" "b.txt"`.
fn in_quotes(text: &str) -> Option<Vec<&str>> {
    let mut names = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        let (name, after) = rest.strip_prefix('"')?.split_once('"')?;
        let name = name.trim();
        if !name.is_empty() {
            names.push(name);
        }
        rest = after.trim_start();
    }
    (!names.is_empty()).then_some(names)
}

/// Whether Windows lets a file have this name.
#[must_use]
pub fn can_name_a_file(name: &str) -> bool {
    /// The names that stand for a device, whatever extension follows.
    const DEVICES: [&str; 4] = ["con", "prn", "aux", "nul"];
    let stem = name.split('.').next().unwrap_or_default().trim_end().to_lowercase();
    let numbered = |device: &str| {
        stem.strip_prefix(device)
            .is_some_and(|number| matches!(number.as_bytes(), [b'1'..=b'9']))
    };
    !name.trim_end_matches(['.', ' ']).is_empty()
        && !name.contains(NOT_IN_NAMES)
        && !name.contains(SEPARATORS)
        && !name.contains(char::is_control)
        && !DEVICES.contains(&stem.as_str())
        && !numbered("com")
        && !numbered("lpt")
}

/// What goes into the dialog's name box for `paths`, with every unit of them kept: one as it is, several each in
/// quotes.
#[must_use]
pub fn written(paths: &[PathBuf]) -> OsString {
    if let [one] = paths {
        return one.clone().into_os_string();
    }
    let mut text = OsString::new();
    for path in paths {
        text.push(if text.is_empty() { "\"" } else { " \"" });
        text.push(path);
        text.push("\"");
    }
    text
}

/// What a program wrote on a button or beside a box to tick.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Label {
    /// The words.
    pub text: String,
    /// The letter that presses it together with Alt, in lower case.
    pub key: Option<char>,
}

impl Label {
    /// Reads `&Save`, where the letter after the `&` is the key, or `保存(&S)`, where the brackets are only there for it.
    /// Two of them are the character itself.
    #[must_use]
    pub fn read(text: &str) -> Self {
        let mut label = Self::default();
        let mut letters = text.trim().chars().peekable();
        while let Some(letter) = letters.next() {
            if letter != '&' {
                label.text.push(letter);
                continue;
            }
            let Some(next) = letters.next() else { break };
            if next == '&' || !next.is_alphanumeric() {
                label.text.push(next);
                continue;
            }
            label.key = next.to_lowercase().next();
            let only_for_it = label.text.ends_with('(') && letters.peek() == Some(&')');
            if only_for_it {
                label.text.pop();
                letters.next();
            } else {
                label.text.push(next);
            }
        }
        let words = label.text.trim_end().len();
        label.text.truncate(words);
        label
    }
}

/// A folder that Windows shows by a name of its own, such as Documents.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Named {
    /// The name, in Windows' language.
    pub name: String,
    /// Where the folder is, as Glint writes places.
    pub path: String,
}

/// The folder a dialog's address box shows, from what the box calls itself, such as `Address: D:\Work`: Windows writes
/// the first word in its own language, and a folder it has a name for, one of `named`, by that name alone. `None` for a
/// place Glint has no folder for.
#[must_use]
pub fn address(text: &str, named: &[Named]) -> Option<String> {
    let text = text.trim();
    // A path starts at its drive or its server, wherever in the text that is.
    let drive = text
        .char_indices()
        .find(|&(at, letter)| {
            letter.is_ascii_alphabetic()
                && text
                    .split_at_checked(at + 1)
                    .is_some_and(|(_, rest)| rest.starts_with(":\\"))
        })
        .map(|(at, _)| at);
    if let Some((_, path)) = drive
        .or_else(|| text.find("\\\\"))
        .and_then(|at| text.split_at_checked(at))
    {
        let short = trim_separators(path);
        // `D:\` keeps its separator.
        return Some(if short.ends_with(':') {
            format!("{short}\\")
        } else {
            short.to_owned()
        });
    }
    named
        .iter()
        .filter(|place| {
            !place.name.is_empty()
                && text
                    .strip_suffix(place.name.as_str())
                    .is_some_and(|before| !before.ends_with(char::is_alphanumeric))
        })
        .max_by_key(|place| place.name.len())
        .map(|place| place.path.clone())
}

#[cfg(test)]
mod tests;
