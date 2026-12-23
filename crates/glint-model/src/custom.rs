//! The commands a person adds to the right-click menus (Settings → Right-click menu): what one holds, the rules
//! it keeps, and the programs it starts on the items a menu was opened on.
//!
//! A command is a program and its arguments, never a line for a shell. Each argument is a template that is filled in on
//! its own, so a name with spaces or an `&` in it stays inside the argument it was written in. What follows the `/C` of
//! Command Prompt is the exception: a line it reads by rules of its own, kept as it is typed in one argument.
//!
//! The tokens of both are:
//!
//! | Token | What it becomes |
//! | --- | --- |
//! | `{path}` | the first item |
//! | `{paths}` | every item, an argument each |
//! | `{folder}` | the folder the command is for: the item itself when it is one folder, else the folder the items are in |
//! | `{parent}` | the folder the first item is in |
//! | `{name}` | the first item's name |
//! | `{names}` | every item, an argument each: its name where the command starts in its folder, else its path |
//!
//! `{{` and `}}` are a brace each, and a brace that isn't a token's stands for itself.
//!
//! The commands of a plugin ([`crate::plugins`]) are read and run by the same rules. They have one more token, in their
//! program too: `{plugin}`, the plugin's folder.

use crate::paths::into_text;
use crate::store::{clean_name, lenient_deserialize};
use crate::text::shortened;
use regex::Regex;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use std::borrow::Cow;
use std::ffi::{OsStr, OsString};
use std::iter::once;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

pub use line::for_terminal;

pub(crate) mod line;

/// The most commands kept.
pub const MOST_COMMANDS: usize = 50;

/// The most arguments a command is written with.
pub const MOST_ARGS: usize = 32;

/// The longest a command's label can be, in characters.
pub const LONGEST_LABEL: usize = 80;

/// The most programs one click starts ([`Repeat::Each`]): a command for each of ten thousand selected files would take
/// the PC down with it.
pub const MOST_RUNS: usize = 100;

/// The token of a plugin's folder.
const PLUGIN: &str = "plugin";

/// The most spaces and tabs there can be in a row in the command line of a plugin.
pub const WIDEST_GAP: usize = 8;

/// The longest command line a command of a plugin has, in characters: whoever is asked to allow it reads all of it.
pub const LONGEST_LINE: usize = 2_000;

/// A command the person added to Glint's right-click menus.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomCommand {
    /// What names it whatever its label says: "cmd-1", "cmd-2"…
    pub id: String,
    /// What its row says, in the person's own words.
    pub label: String,
    /// The program, by its path or by a name that is on the PATH.
    pub program: String,
    /// The program's arguments, each a template (the module's tokens).
    pub args: Vec<String>,
    /// Which right-click menus have a row for it.
    pub scope: Scope,
    /// Which items it is for, where the menu is of items.
    pub kinds: Kinds,
    /// The sign before its label, by the name the menus know it by. One they don't know draws as none chosen.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// Whether several items are one run or a run each.
    pub repeat: Repeat,
    /// Whether its rows show. Off, it stays in Settings alone.
    pub enabled: bool,
}

/// Which right-click menus have a row for a command.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Scope {
    /// The menu of the files and folders right-clicked.
    Items,
    /// The menu of a folder itself: the empty space of its list, or its place in the sidebar.
    Folders,
    /// Both menus.
    #[default]
    Both,
}

/// Which items a command is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kinds {
    /// Files and folders, mixed too.
    #[default]
    Any,
    /// Files alone.
    Files,
    /// Folders alone.
    Folders,
}

impl Kinds {
    /// The kind each of some items is, told whether each is a folder. `Any` for some of both, and for no items.
    pub fn of(folders: impl IntoIterator<Item = bool>) -> Self {
        let mut folders = folders.into_iter();
        match folders.next() {
            Some(first) if folders.all(|folder| folder == first) => {
                if first {
                    Self::Folders
                } else {
                    Self::Files
                }
            }
            _ => Self::Any,
        }
    }
}

/// How a command runs on several items.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Repeat {
    /// The program starts once, for all of them.
    #[default]
    Once,
    /// It starts once for each of them, at most [`MOST_RUNS`] times.
    Each,
}

/// A right-click menu that can have commands in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Menu {
    /// The menu of some items, with the kind they all are.
    Items(Kinds),
    /// The menu of a folder itself.
    Folder,
}

impl Default for CustomCommand {
    fn default() -> Self {
        Self {
            id: String::new(),
            label: String::new(),
            program: String::new(),
            args: Vec::new(),
            scope: Scope::default(),
            kinds: Kinds::default(),
            icon: None,
            repeat: Repeat::default(),
            enabled: true,
        }
    }
}

lenient_deserialize!(CustomCommand {
    "id" => id,
    "label" => label,
    "program" => program,
    "args" => args,
    "scope" => scope,
    "kinds" => kinds,
    "icon" => icon,
    "repeat" => repeat,
    "enabled" => enabled,
});

impl CustomCommand {
    /// Whether `menu` has a row for it.
    #[must_use]
    pub fn is_in(&self, menu: Menu) -> bool {
        self.enabled
            && match menu {
                Menu::Items(kinds) => self.scope != Scope::Folders && (self.kinds == Kinds::Any || self.kinds == kinds),
                Menu::Folder => self.scope != Scope::Items,
            }
    }

    /// The program and its arguments on one line, as [`read_command_line`] reads them.
    #[must_use]
    pub fn command_line(&self) -> String {
        let (args, prompt_line) = self.parted();
        let mut line = line::join(once(&self.program).chain(args));
        if !prompt_line.is_empty() {
            line.push(' ');
            line.push_str(&prompt_line);
        }
        line
    }

    /// Its program as it is started. `plugin` is the folder of the plugin that it is a command of, if it is one's.
    #[must_use]
    pub fn program_in(&self, plugin: Option<&Path>) -> String {
        let Some(plugin) = plugin else {
            return self.program.clone();
        };
        let text = |piece| match piece {
            Piece::Text(own) => own.to_owned(),
            Piece::Token(PLUGIN) => into_text(plugin),
            Piece::Token(other) => as_written(other),
        };
        pieces(&self.program).into_iter().map(text).collect()
    }

    /// Whether a whole path is filled in somewhere in its arguments, so that it can find the items wherever it starts.
    #[must_use]
    pub fn has_paths(&self) -> bool {
        self.args
            .iter()
            .flat_map(|arg| tokens(arg))
            .any(|token| matches!(token, "path" | "paths" | "folder" | "parent"))
    }

    /// Its arguments, and the line Command Prompt reads after them: an empty one for any other program.
    fn parted(&self) -> (&[String], Cow<'_, str>) {
        let switch = self.args.iter().position(|arg| line::ends_in_switch(arg));
        let before = switch.filter(|_| line::is_prompt(&self.program));
        let (args, rest) = self.args.split_at(before.map_or(self.args.len(), |switch| switch + 1));
        let prompt_line = match rest {
            [line] => Cow::Borrowed(line.as_str()),
            // A settings file edited by hand can have an argument for each word.
            words => Cow::Owned(line::join(words)),
        };
        (args, prompt_line)
    }
}

/// Why a command can't be kept as it is written. Settings words it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    /// There is nothing in the label.
    EmptyLabel,
    /// The label is over [`LONGEST_LABEL`] characters.
    LongLabel,
    /// Another command has the label, in any case: two rows alike couldn't be told apart.
    DuplicateLabel,
    /// The command line names no program.
    EmptyProgram,
    /// The program has this token in it. Tokens are filled in the arguments alone.
    ProgramHasToken(String),
    /// There are over [`MOST_ARGS`] arguments.
    TooManyArgs,
    /// A quote in the command line is never closed.
    OpenQuote,
    /// This word in braces is none of the tokens.
    UnknownToken(String),
    /// This token becomes several arguments, so it can't be a part of one.
    ListInsideText(String),
    /// With a `^` before this token, or before a quote it counts on, Command Prompt would take a name apart.
    EscapedToken(String),
    /// This character in the command line of a plugin draws as nothing or turns the text around it, so the line would
    /// look like another one to whoever is asked to allow it.
    HiddenCharacter(char),
    /// There is a longer gap in the command line of a plugin than [`WIDEST_GAP`]: what comes after it would be out of
    /// sight for whoever is asked to allow it.
    WideGap,
    /// The command line of a plugin is over [`LONGEST_LINE`] characters.
    LongLine,
    /// This path in the command line of a plugin leads to what isn't read in its folder before each run, so nobody would
    /// be asked again once it has changed.
    Unread(String),
    /// This is written for the end of a file's name in a plugin, and no name ends like it.
    NotAnExtension(String),
}

/// `label` as command `id` of `commands` can have it, its words with single spaces between them.
///
/// # Errors
///
/// When it is empty or too long, or another command has it.
pub fn check_label(commands: &[CustomCommand], id: &str, label: &str) -> Result<String, Problem> {
    label_beside(labels(commands.iter().filter(|command| command.id != id)), label)
}

/// `label` as a command beside those that are called `others` can have it, its words with single spaces between them.
///
/// # Errors
///
/// As [`check_label`].
pub(crate) fn label_beside<'a>(others: impl Iterator<Item = &'a str>, label: &str) -> Result<String, Problem> {
    let label = clean_name(label, usize::MAX);
    if label.is_empty() {
        return Err(Problem::EmptyLabel);
    }
    if label.chars().count() > LONGEST_LABEL {
        return Err(Problem::LongLabel);
    }
    if has_label(others, &label) {
        return Err(Problem::DuplicateLabel);
    }
    Ok(label)
}

/// What `commands` are called.
fn labels<'a>(commands: impl IntoIterator<Item = &'a CustomCommand>) -> impl Iterator<Item = &'a str> {
    commands.into_iter().map(|command| command.label.as_str())
}

/// Whether `label` is one of `labels`, in any case.
fn has_label<'a>(mut labels: impl Iterator<Item = &'a str>, label: &str) -> bool {
    let label = label.to_lowercase();
    labels.any(|other| other.to_lowercase() == label)
}

/// `label`, with a number after it when one of `commands` has it.
fn free_label(commands: &[CustomCommand], label: String) -> String {
    if !has_label(labels(commands), &label) {
        return label;
    }
    // Room for a space and a number below a hundred, which is more than there are commands.
    let label = clean_name(&label, LONGEST_LABEL - 3);
    (2..=commands.len() + 1)
        .map(|n| format!("{label} {n}"))
        .find(|numbered| !has_label(labels(commands), numbered))
        .unwrap_or(label)
}

/// The program and the arguments `line` names, written as in a shortcut: spaces part them, and quotes keep one with
/// spaces whole. All that follows the `/C` or `/K` of Command Prompt is one argument, quotes and all.
///
/// # Errors
///
/// When a quote isn't closed, no program is named, there are too many arguments, or a token is unknown or where it
/// can't be filled in.
pub fn read_command_line(line: &str) -> Result<(String, Vec<String>), Problem> {
    read_line(line, is_one)
}

/// [`read_command_line`] for a command of a plugin, which can have `{plugin}` in it. Whoever is asked to allow the
/// plugin has to see all that the line has.
///
/// # Errors
///
/// As [`read_command_line`], and when something in it wouldn't be seen or isn't read before each run, or its program has
/// a token that isn't `{plugin}`.
pub(crate) fn read_plugin_line(line: &str) -> Result<(String, Vec<String>), Problem> {
    if line.chars().count() > LONGEST_LINE {
        return Err(Problem::LongLine);
    }
    if let Some(hidden) = hidden_in(line) {
        return Err(Problem::HiddenCharacter(hidden));
    }
    if line.split(|c| !is_blank(c)).any(|gap| gap.len() > WIDEST_GAP) {
        return Err(Problem::WideGap);
    }
    if let Some(path) = unread_path(line) {
        return Err(Problem::Unread(shortened(&path, LONGEST_LABEL).into_owned()));
    }
    let read = |line: &str| read_line(line, |token| is_one(token) || token == PLUGIN);
    let (program, args) = read(line)?;
    // What runs is the line as it is drawn, where a quote inside a word is gone: it can hide Command Prompt's switch.
    let drawn = CustomCommand {
        program,
        args,
        ..CustomCommand::default()
    };
    let (program, args) = read(&drawn.command_line())?;
    // In a command of the person's own, such a word is a part of the program's name.
    if let Some(unknown) = tokens(&program).find(|token| *token != PLUGIN) {
        return Err(Problem::UnknownToken(unknown.to_owned()));
    }
    Ok((program, args))
}

/// Whether `c` parts the words of a command line.
fn is_blank(c: char) -> bool {
    matches!(c, ' ' | '\t')
}

/// The first path in `line` to what `glint_core::plugins` doesn't read in the plugin's folder: a second stream of a file,
/// whose name follows a `:`, and what is in Git's own folder.
fn unread_path(line: &str) -> Option<String> {
    let mut quoted = false;
    let ends = |c| {
        quoted ^= c == '"';
        !quoted && is_blank(c)
    };
    let folder = as_written(PLUGIN);
    // Docker takes the folder as `{plugin}:/plugin`.
    let is_stream = |name: &str| name.split_once(':').is_some_and(|(_, stream)| !stream.is_empty());
    line.split(ends).find_map(|word| {
        // Command Prompt takes a `^` out of a name, and a quote.
        let word = word.replace(['"', '^'], "");
        let (_, inside) = word.split_once(&folder)?;
        let is_unread = inside.split(['/', '\\']).any(|name| is_git(name) || is_stream(name));
        is_unread.then(|| format!("{folder}{inside}"))
    })
}

/// Whether Windows takes `name` for Git's own folder: in any case, with dots and spaces after it, and by the short name
/// it gives a folder called that.
fn is_git(name: &str) -> bool {
    let name = name.trim_end_matches(['.', ' ']).to_ascii_lowercase();
    let is_number = |number: &str| !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit());
    name == ".git" || name.strip_prefix("git~").is_some_and(is_number)
}

/// A character that draws as nothing, or turns the text around it: controls, spaces but the common one and the tab, what
/// only shapes the letters beside it, numbers that no character has, and the braille sign without a dot. For each of the
/// others Consolas has a sign or a box.
static HIDDEN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"[\p{C}\p{Z}\p{Default_Ignorable_Code_Point}\x{2800}--[ \t]]").expect("a pattern that compiles")
});

/// The first character of `text` that isn't seen, or not for what it is, if there is one.
pub(crate) fn hidden_in(text: &str) -> Option<char> {
    HIDDEN.find(text).and_then(|found| found.as_str().chars().next())
}

/// The program and the arguments of `line`. `is_one` is whether a token is filled in with one text there.
///
/// # Errors
///
/// As [`read_command_line`].
fn read_line(line: &str, is_one: impl Fn(&str) -> bool) -> Result<(String, Vec<String>), Problem> {
    let (line, prompt_line) = line::split_at_switch(line);
    let prompt_line = prompt_line.trim();
    line::check_prompt_line(prompt_line)?;
    let mut words = line::split(line).ok_or(Problem::OpenQuote)?.into_iter();
    let program = words
        .next()
        .filter(|program| !program.trim().is_empty())
        .ok_or(Problem::EmptyProgram)?;
    if let Some(token) = tokens(&program).find(|token| *token != PLUGIN && (is_one(token) || is_list(token))) {
        return Err(Problem::ProgramHasToken(token.to_owned()));
    }
    let mut args: Vec<String> = words.collect();
    for arg in &args {
        let is_alone = matches!(*pieces(arg), [Piece::Token(_)]);
        if let Some(token) = tokens(arg).find(|token| is_list(token) && !is_alone) {
            return Err(Problem::ListInsideText(token.to_owned()));
        }
    }
    if !prompt_line.is_empty() {
        args.push(prompt_line.to_owned());
    }
    if args.len() > MOST_ARGS {
        return Err(Problem::TooManyArgs);
    }
    let unknown = args
        .iter()
        .flat_map(|arg| tokens(arg))
        .find(|token| !is_one(token) && !is_list(token))
        .map(str::to_owned);
    if let Some(token) = unknown {
        return Err(Problem::UnknownToken(token));
    }
    Ok((program, args))
}

/// A part of an argument as it is written.
#[derive(Debug, PartialEq, Eq)]
enum Piece<'a> {
    /// Text that stands for itself.
    Text(&'a str),
    /// A word in braces: what is filled in, when it is one of the module's tokens.
    Token(&'a str),
}

/// `template` taken apart. Only letters alone in braces are a token, so a PowerShell block or a piece of JSON can be
/// written as it is.
fn pieces(template: &str) -> Vec<Piece<'_>> {
    let mut pieces = Vec::new();
    let mut rest = template;
    while let Some((text, from)) = rest.find(['{', '}']).and_then(|at| rest.split_at_checked(at)) {
        // A brace is one byte.
        let Some((brace, after)) = from.split_at_checked(1) else {
            break;
        };
        if !text.is_empty() {
            pieces.push(Piece::Text(text));
        }
        let token = after
            .split_once('}')
            .filter(|(word, _)| brace == "{" && !word.is_empty() && word.bytes().all(|b| b.is_ascii_alphabetic()));
        if let Some((word, after)) = token {
            pieces.push(Piece::Token(word));
            rest = after;
        } else {
            pieces.push(Piece::Text(brace));
            // Doubled, it is the one brace.
            rest = after.strip_prefix(brace).unwrap_or(after);
        }
    }
    if !rest.is_empty() {
        pieces.push(Piece::Text(rest));
    }
    pieces
}

/// The words in braces in `template`.
fn tokens(template: &str) -> impl Iterator<Item = &str> {
    pieces(template).into_iter().filter_map(|piece| match piece {
        Piece::Token(token) => Some(token),
        Piece::Text(_) => None,
    })
}

/// Whether `token` is filled in with one text, so it can be a part of an argument.
fn is_one(token: &str) -> bool {
    matches!(token, "path" | "folder" | "parent" | "name")
}

/// Whether `token` becomes an argument for each item.
fn is_list(token: &str) -> bool {
    matches!(token, "paths" | "names")
}

/// `token` as it stands in a template.
fn as_written(token: &str) -> String {
    format!("{{{token}}}")
}

/// An item a command runs on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    /// Its path on disk.
    pub path: PathBuf,
    /// Whether it is a folder.
    pub is_folder: bool,
}

impl Target {
    /// The folder it is in. A drive or a share is in none, and gives itself.
    fn parent(&self) -> &Path {
        self.path.parent().unwrap_or(&self.path)
    }

    /// Its name. A drive or a share has none, and goes by its path.
    fn name(&self) -> &OsStr {
        self.path.file_name().unwrap_or(self.path.as_os_str())
    }
}

/// One run of a command: what its program is started with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Run {
    /// The program's arguments.
    pub args: Vec<OsString>,
    /// What comes after them on its command line, just as it is here: the line Command Prompt reads by rules of its
    /// own. Empty for any other program.
    pub prompt_line: OsString,
    /// The folder it starts in: what `{folder}` is in the arguments.
    pub folder: PathBuf,
}

impl Run {
    /// Whether its Command Prompt line has a name with a `%`, kept whole by an escape that needs command extensions on.
    #[must_use]
    pub fn needs_extensions(&self) -> bool {
        line::needs_extensions(&self.prompt_line)
    }
}

/// A command that runs once for each item was chosen on over [`MOST_RUNS`] of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TooManyRuns;

/// The runs of `command` on `targets`, with the tokens of its arguments filled in: `{plugin}` with `plugin`, the folder
/// of the plugin that it is a command of, if it is one's. A token that can't be stays as it is written
/// ([`Problem::UnknownToken`], [`Problem::ListInsideText`], [`Problem::EscapedToken`]): Settings refuses it, and a
/// settings file edited by hand can have it.
///
/// # Errors
///
/// When there would be more than [`MOST_RUNS`].
pub fn runs(command: &CustomCommand, targets: &[Target], plugin: Option<&Path>) -> Result<Vec<Run>, TooManyRuns> {
    let for_each_run = match command.repeat {
        Repeat::Once => targets.len().max(1),
        Repeat::Each => 1,
    };
    let runs = targets.chunks(for_each_run);
    if runs.len() > MOST_RUNS {
        return Err(TooManyRuns);
    }
    Ok(runs.filter_map(|targets| run_on(command, targets, plugin)).collect())
}

/// One run of `command` on all of `targets`, or None when there are none.
fn run_on(command: &CustomCommand, targets: &[Target], plugin: Option<&Path>) -> Option<Run> {
    let first = targets.first()?;
    let folder = match targets {
        [only] if only.is_folder => &only.path,
        _ => first.parent(),
    };
    // What a token becomes: for a list's a text for each item, and nothing when it is none of the module's.
    let texts = |token: &str| match token {
        "path" => vec![first.path.as_os_str()],
        "folder" => vec![folder.as_os_str()],
        "parent" => vec![first.parent().as_os_str()],
        "name" => vec![first.name()],
        "paths" => targets.iter().map(|target| target.path.as_os_str()).collect(),
        // Of an item in any other folder, the name alone would be that of one there which wasn't chosen.
        "names" => targets
            .iter()
            .map(|target| {
                if target.parent() == folder {
                    target.name()
                } else {
                    target.path.as_os_str()
                }
            })
            .collect(),
        PLUGIN => plugin.map(Path::as_os_str).into_iter().collect(),
        _ => Vec::new(),
    };
    let is_one = |token: &str| is_one(token) || (token == PLUGIN && plugin.is_some());
    let in_arg = if line::is_terminal(&command.program) {
        for_terminal
    } else {
        OsStr::to_owned
    };
    let (templates, prompt_line) = command.parted();
    let delayed = line::delayed_expansion(templates) == Some(true);
    let mut args = Vec::new();
    for template in templates {
        match *pieces(template) {
            [Piece::Token(token)] if is_list(token) => args.extend(texts(token).into_iter().map(in_arg)),
            ref pieces => {
                let mut arg = OsString::new();
                for piece in pieces {
                    match *piece {
                        Piece::Text(own) => arg.push(own),
                        Piece::Token(token) if is_one(token) => arg.extend(texts(token).into_iter().map(in_arg)),
                        Piece::Token(other) => arg.push(as_written(other)),
                    }
                }
                args.push(arg);
            }
        }
    }
    Some(Run {
        args,
        prompt_line: line::prompt_line(&prompt_line, texts, delayed),
        folder: folder.to_path_buf(),
    })
}

/// An id none of `commands` has: one past the highest, or the first free one when that can't go on.
fn next_id(commands: &[CustomCommand]) -> String {
    let highest = commands
        .iter()
        .filter_map(|command| command.id.strip_prefix("cmd-")?.parse::<u64>().ok())
        .max();
    let mut next = highest.and_then(|n| n.checked_add(1)).unwrap_or(1);
    while commands.iter().any(|command| command.id == format!("cmd-{next}")) {
        next = next.checked_add(1).unwrap_or(1);
    }
    format!("cmd-{next}")
}

/// The commands of a saved list, each read on its own: a value this version doesn't know costs only its field, and what
/// has no label, no program or arguments that don't read isn't a command and goes. Each one kept has an id and a label
/// of its own, whatever a file edited by hand says, and there are at most [`MOST_COMMANDS`].
///
/// # Errors
///
/// When `saved` isn't a list.
pub(crate) fn read_commands(saved: Value) -> Result<Vec<CustomCommand>, serde_json::Error> {
    let mut kept = Vec::new();
    for saved in serde_json::from_value::<Vec<Value>>(saved)? {
        let Value::Object(fields) = saved else {
            continue;
        };
        let mut command = CustomCommand::default();
        // Without its arguments, the program would do something else.
        let has_args = !command.read_fields(fields).contains(&"args");
        command.label = clean_name(&command.label, LONGEST_LABEL);
        if has_args && !command.label.is_empty() && !command.program.trim().is_empty() {
            add(&mut kept, command);
        }
    }
    Ok(kept)
}

/// `here` with the commands of `added` it doesn't have, by their labels.
#[must_use]
pub fn merged(here: &[CustomCommand], added: &[CustomCommand]) -> Vec<CustomCommand> {
    let mut all = here.to_vec();
    for command in added {
        if !has_label(labels(&all), &command.label) {
            add(&mut all, command.clone());
        }
    }
    all
}

/// Puts `command` at the end of `commands` ([`insert`]).
pub fn add(commands: &mut Vec<CustomCommand>, command: CustomCommand) -> Option<String> {
    let end = commands.len();
    insert(commands, end, command)
}

/// Puts `command` at `at` in `commands`, or at the end when they are fewer. It keeps its id unless another has it, and
/// its label gets a number when another has that. Answers the id it has there, or None when there are [`MOST_COMMANDS`]
/// already and it is left out.
pub fn insert(commands: &mut Vec<CustomCommand>, at: usize, mut command: CustomCommand) -> Option<String> {
    if commands.len() >= MOST_COMMANDS {
        return None;
    }
    if command.id.is_empty() || commands.iter().any(|other| other.id == command.id) {
        command.id = next_id(commands);
    }
    command.label = free_label(commands, command.label);
    let id = command.id.clone();
    commands.insert(at.min(commands.len()), command);
    Some(id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::os::windows::ffi::OsStringExt as _;

    fn file(path: impl Into<PathBuf>) -> Target {
        Target {
            path: path.into(),
            is_folder: false,
        }
    }

    fn folder(path: impl Into<PathBuf>) -> Target {
        Target {
            path: path.into(),
            is_folder: true,
        }
    }

    /// A command as Settings reads it from its line.
    fn command(line: &str) -> CustomCommand {
        let (program, args) = read_command_line(line).unwrap_or_else(|problem| panic!("{line}: {problem:?}"));
        CustomCommand {
            id: "cmd-1".into(),
            label: "Run it".into(),
            program,
            args,
            ..CustomCommand::default()
        }
    }

    /// The one run of `line` on `targets`.
    fn run(line: &str, targets: &[Target]) -> Run {
        let mut runs = runs(&command(line), targets, None).expect("few enough runs");
        assert_eq!(runs.len(), 1, "{line}");
        runs.remove(0)
    }

    fn strings(words: &[&str]) -> Vec<String> {
        words.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn a_name_with_a_bang_is_escaped_only_where_delayed_expansion_reads_it() {
        let item = [file(r"D:\!temp!\a!.txt")];
        let line = |switches: &str| run(&format!("cmd.exe {switches} /C echo {{name}}"), &item).prompt_line;
        assert_eq!(line(""), r#"echo "a!.txt""#);
        assert_eq!(line("/V:OFF"), r#"echo "a!.txt""#);
        assert_eq!(line("/V:ON"), r#"echo "a^!.txt""#);
        // After the /C a /V:ON is what is echoed, not a switch.
        assert_eq!(
            run("cmd.exe /C echo /V:ON {name}", &item).prompt_line,
            r#"echo /V:ON "a!.txt""#
        );
    }

    #[test]
    fn a_percent_in_a_name_is_told_as_kept_whole() {
        assert!(run("cmd.exe /C echo {name}", &[file(r"D:\100%.txt")]).needs_extensions());
        assert!(!run("cmd.exe /C echo {name}", &[file(r"D:\plain.txt")]).needs_extensions());
    }

    #[test]
    fn a_command_is_written_on_one_line_quoted_only_where_it_must_be() {
        let mut written = command("x");
        written.program = r"C:\Program Files\wt.exe".into();
        written.args = strings(&["-d", r"D:\a b\", r#"say "hi""#, "", r"C:\plain\"]);
        let line = written.command_line();
        assert_eq!(
            line,
            r#""C:\Program Files\wt.exe" -d "D:\a b\\" "say \"hi\"" "" C:\plain\"#
        );
        assert_eq!(read_command_line(&line), Ok((written.program, written.args)));
    }

    #[test]
    fn a_command_line_glint_cant_run_says_what_is_wrong_with_it() {
        let refused = |line: &str| read_command_line(line).expect_err(line);
        assert_eq!(refused("   "), Problem::EmptyProgram);
        assert_eq!(refused(r#""" a"#), Problem::EmptyProgram);
        assert_eq!(refused(r#"wt.exe -d "{folder}"#), Problem::OpenQuote);
        assert_eq!(refused("{path} -a"), Problem::ProgramHasToken("path".into()));
        assert_eq!(refused(r"C:\{names}\a.exe"), Problem::ProgramHasToken("names".into()));
        assert_eq!(refused("a.exe {fodler}"), Problem::UnknownToken("fodler".into()));
        assert_eq!(refused("a.exe {Path}"), Problem::UnknownToken("Path".into()));
        assert_eq!(
            refused("a.exe --files={paths}"),
            Problem::ListInsideText("paths".into())
        );
        assert_eq!(refused("a.exe {names}{names}"), Problem::ListInsideText("names".into()));
        let most = format!("a.exe{}", " x".repeat(MOST_ARGS));
        assert_eq!(read_command_line(&most).map(|(_, args)| args.len()), Ok(MOST_ARGS));
        assert_eq!(refused(&format!("{most} x")), Problem::TooManyArgs);
        // A folder named by a GUID, a PowerShell block and JSON aren't tokens.
        for line in [
            r"C:\{20D04FE0-3AEA-1069-A2D8-08002B30309D}\a.exe",
            r#"pwsh -Command "ls | % { $_.Name }""#,
            r#"curl -d "{\"a\": {\"b\": 1}}" {{path}}"#,
        ] {
            assert!(read_command_line(line).is_ok(), "{line}");
        }
    }

    #[test]
    fn a_label_is_tidied_and_refused_when_it_is_empty_too_long_or_another_commands() {
        let mut other = command("a.exe");
        other.id = "cmd-2".into();
        other.label = "Open CMD here".into();
        let commands = [command("a.exe"), other];
        assert_eq!(
            check_label(&commands, "cmd-1", "  Open \t here\n"),
            Ok("Open here".into())
        );
        assert_eq!(check_label(&commands, "cmd-1", " \n "), Err(Problem::EmptyLabel));
        let longest = "ن".repeat(LONGEST_LABEL);
        for more in ["x", " x"] {
            let long = format!("{longest}{more}");
            assert_eq!(
                check_label(&commands, "cmd-1", &long),
                Err(Problem::LongLabel),
                "{long}"
            );
        }
        assert_eq!(check_label(&commands, "cmd-1", &longest), Ok(longest));
        assert_eq!(
            check_label(&commands, "cmd-1", "open cmd HERE"),
            Err(Problem::DuplicateLabel)
        );
        assert_eq!(
            check_label(&commands, "cmd-2", "open cmd here"),
            Ok("open cmd here".into()),
            "its own"
        );
    }

    #[test]
    fn a_files_tokens_are_its_path_its_name_and_the_folder_it_is_in() {
        let ready = run(
            r#"a.exe {path} {paths} {name} {names} {folder} {parent} "in={folder}, as {name}""#,
            &[file(r"D:\My Files\a b.txt")],
        );
        assert_eq!(
            ready.args,
            [
                r"D:\My Files\a b.txt",
                r"D:\My Files\a b.txt",
                "a b.txt",
                "a b.txt",
                r"D:\My Files",
                r"D:\My Files",
                r"in=D:\My Files, as a b.txt",
            ]
        );
        assert_eq!(ready.folder, Path::new(r"D:\My Files"));
    }

    #[test]
    fn a_folder_alone_is_the_folder_the_command_is_for() {
        // Issue #18: "Open CMD here" on a folder opens that folder, not the one it is in.
        let ready = run("wt.exe -w 0 nt -d {folder}", &[folder(r"D:\Work\src")]);
        assert_eq!(ready.args, ["-w", "0", "nt", "-d", r"D:\Work\src"]);
        assert_eq!(ready.folder, Path::new(r"D:\Work\src"));
        let ready = run("a.exe {path} {parent} {name}", &[folder(r"D:\Work\src")]);
        assert_eq!(ready.args, [r"D:\Work\src", r"D:\Work", "src"]);
    }

    /// Found by a search, items are in folders of their own: `del {names}` ran in the first one's, on whatever had the
    /// other names there.
    #[test]
    fn an_item_goes_by_its_path_where_its_name_alone_would_be_anothers() {
        let found = [file(r"D:\Work\a.txt"), file(r"D:\Old\b.txt"), file(r"D:\Work\c.txt")];
        let ready = run("a.exe {names}", &found);
        assert_eq!(ready.args, ["a.txt", r"D:\Old\b.txt", "c.txt"]);
        assert_eq!(ready.folder, Path::new(r"D:\Work"));
        // A command for a folder starts in it, and there can be another "src" in there.
        assert_eq!(run("a.exe {names}", &[folder(r"D:\Work\src")]).args, [r"D:\Work\src"]);
    }

    #[test]
    fn several_items_are_an_argument_each_and_the_folder_is_the_one_they_are_in() {
        let both = [folder(r"D:\Work\src"), file(r"D:\Work\a b.txt")];
        let ready = run("a.exe {paths} -- {names} {path} {folder}", &both);
        assert_eq!(
            ready.args,
            [
                r"D:\Work\src",
                r"D:\Work\a b.txt",
                "--",
                "src",
                "a b.txt",
                r"D:\Work\src",
                r"D:\Work"
            ]
        );
        assert_eq!(ready.folder, Path::new(r"D:\Work"));
    }

    #[test]
    fn a_drive_and_a_share_have_no_parent_and_go_by_their_paths() {
        for root in [r"C:\", r"\\nas\photos", r"\\nas\photos\"] {
            let ready = run("a.exe {path} {folder} {parent} {name}", &[folder(root)]);
            assert_eq!(ready.args, [root; 4]);
            assert_eq!(ready.folder, Path::new(root));
        }
        let ready = run("a.exe {folder} {name}", &[file(r"C:\a.txt")]);
        assert_eq!(ready.args, [r"C:\", "a.txt"]);
    }

    #[test]
    fn braces_are_themselves_unless_they_hold_a_token() {
        let targets = [file(r"D:\a.txt")];
        for (arg, becomes) in [
            ("{{path}}", "{path}"),
            ("{{{path}}}", r"{D:\a.txt}"),
            ("{{}}", "{}"),
            ("{}", "{}"),
            ("{a{name}", "{aa.txt"),
            ("{ $_.Name }", "{ $_.Name }"),
            ("}{", "}{"),
            ("{name", "{name"),
            ("{0}", "{0}"),
        ] {
            let mut braces = command("a.exe");
            braces.args = vec![arg.into()];
            let ready = runs(&braces, &targets, None).expect("one run");
            assert_eq!(ready[0].args, [becomes], "{arg}");
        }
    }

    #[test]
    fn a_token_settings_would_refuse_runs_as_it_is_written() {
        let mut edited = command("a.exe");
        edited.args = strings(&["{fodler}", "--files={paths}"]);
        let ready = runs(&edited, &[file(r"D:\a.txt"), file(r"D:\b.txt")], None).expect("one run");
        assert_eq!(ready[0].args, ["{fodler}", "--files={paths}"]);
    }

    #[test]
    fn a_command_for_each_item_runs_once_for_each_up_to_a_hundred() {
        let mut each = command("a.exe {path} {paths} {folder}");
        each.repeat = Repeat::Each;
        let two = runs(&each, &[folder(r"D:\src"), file(r"E:\b.txt")], None).expect("two runs");
        let args: Vec<_> = two.into_iter().map(|run| run.args).collect();
        assert_eq!(args, [[r"D:\src"; 3], [r"E:\b.txt", r"E:\b.txt", r"E:\"]]);
        let many: Vec<Target> = (0..=MOST_RUNS).map(|n| file(format!(r"D:\{n}.txt"))).collect();
        assert_eq!(runs(&each, &many, None), Err(TooManyRuns));
        assert_eq!(runs(&each, &many[1..], None).map(|runs| runs.len()), Ok(MOST_RUNS));
        each.repeat = Repeat::Once;
        assert_eq!(runs(&each, &many, None).map(|runs| runs.len()), Ok(1));
        assert_eq!(runs(&each, &[], None), Ok(Vec::new()), "nothing to run on");
    }

    #[test]
    fn what_command_prompt_runs_is_one_argument_as_it_is_typed() {
        let line = r#"cmd.exe /D /c type {paths} | find "x" > "{folder}\found & kept.txt""#;
        let typed = command(line);
        assert_eq!(
            typed.args,
            ["/D", "/c", r#"type {paths} | find "x" > "{folder}\found & kept.txt""#]
        );
        assert_eq!(typed.command_line(), line);
        let items = [file(r"D:\R&D\a b.txt"), file(r"D:\R&D\c.txt")];
        let ready = run(line, &items);
        assert_eq!(ready.args, ["/D", "/c"]);
        assert_eq!(
            ready.prompt_line,
            r#"type "D:\R&D\a b.txt" "D:\R&D\c.txt" | find "x" > "D:\R&D\found & kept.txt""#
        );
        // A settings file edited by hand can have its words apart.
        let mut edited = command("cmd.exe");
        edited.args = strings(&["/K", "copy", "{path}", r"D:\My Files", "&&", "exit"]);
        assert_eq!(edited.command_line(), r#"cmd.exe /K copy {path} "D:\My Files" && exit"#);
        let ready = runs(&edited, &items, None).expect("one run");
        assert_eq!(ready[0].prompt_line, r#"copy "D:\R&D\a b.txt" "D:\My Files" && exit"#);
        assert_eq!(read_command_line(r#"cmd.exe /C echo "{name}"#), Err(Problem::OpenQuote));
        assert_eq!(
            read_command_line("cmd.exe /C echo {nmae}"),
            Err(Problem::UnknownToken("nmae".into()))
        );
        // Any other program's words are arguments, whatever they say.
        assert_eq!(run("a.exe /C echo {name}", &items).args, ["/C", "echo", "a b.txt"]);
    }

    /// Command Prompt doesn't count a quote after a `^`: in `echo ^"{name}^"` the `&` of a name started a command.
    #[test]
    fn a_name_is_refused_where_command_prompt_might_not_read_it_in_quotes() {
        let item = [file(r"D:\R&D\a&b.txt")];
        for line in [
            r#"echo ^"{name}^""#,
            "echo ^{name}",
            r#"echo ^"x^" | find {name}"#,
            r#""echo ^"{name}^"""#,
            r#"echo "a" ^^^"{name}""#,
            // Two are one, and where the line is read once more, that one is before the quote.
            "echo ^^{name} | clip",
            r#"echo ^^"x" {name} | clip"#,
        ] {
            let line = format!("cmd.exe /C {line}");
            assert_eq!(
                read_command_line(&line),
                Err(Problem::EscapedToken("name".into())),
                "{line}"
            );
        }
        let mut edited = command("cmd.exe");
        edited.args = strings(&["/C", r#"type {path} & echo ^"{name}^""#]);
        let ready = runs(&edited, &item, None).expect("one run");
        assert_eq!(ready[0].prompt_line, r#"type "D:\R&D\a&b.txt" & echo ^"{name}^""#);
        // In quotes a `^` is itself, as in what `findstr` looks for. Others do no harm, nor do those after the name.
        for (line, reads) in [
            (r#"findstr "^{name}" list.txt"#, r#"findstr "^a&b.txt" list.txt"#),
            (r#"echo "^"{name}"#, r#"echo "^""a&b.txt""#),
            (r#"echo ^& "{name}" ^"#, r#"echo ^& "a&b.txt" ^"#),
            (r#"echo {name} ^"x^""#, r#"echo "a&b.txt" ^"x^""#),
        ] {
            assert_eq!(run(&format!("cmd.exe /C {line}"), &item).prompt_line, reads, "{line}");
        }
    }

    #[test]
    fn a_command_has_paths_when_it_is_told_where_its_items_are() {
        for line in [
            "code {folder}",
            "a.exe --at={path}",
            "cmd.exe /C type {paths}",
            "a.exe x {parent}",
        ] {
            assert!(command(line).has_paths(), "{line}");
        }
        for line in [
            "npm install",
            "a.exe {name} {names}",
            "cmd.exe /K git status",
            "a.exe {{path}}",
        ] {
            assert!(!command(line).has_paths(), "{line}");
        }
    }

    #[test]
    fn a_semicolon_in_a_name_ends_no_command_of_windows_terminal() {
        let terminal = run(
            "wt.exe -d {folder} --title={name} ; nt {paths}",
            &[file(r"D:\a;b\c;d.txt")],
        );
        assert_eq!(
            terminal.args,
            ["-d", r"D:\a\;b", r"--title=c\;d.txt", ";", "nt", r"D:\a\;b\c\;d.txt"]
        );
        assert_eq!(run("a.exe {name}", &[file(r"D:\c;d.txt")]).args, ["c;d.txt"]);
    }

    #[test]
    fn a_name_that_is_not_unicode_reaches_the_program_whole() {
        // A name Windows allows and text cannot hold: an unpaired surrogate.
        let name = OsString::from_wide(&[0x61, 0xD800, 0x62]);
        let path = Path::new(r"D:\").join(&name);
        let ready = run("a.exe {path} {names} --at={path}", &[file(&path)]);
        let mut at = OsString::from("--at=");
        at.push(&path);
        assert_eq!(ready.args, [path.into_os_string(), name, at]);
    }

    #[test]
    fn a_command_shows_in_the_menus_and_for_the_items_it_is_for() {
        let files = || Menu::Items(Kinds::of([false, false]));
        let folders = || Menu::Items(Kinds::of([true]));
        let mixed = || Menu::Items(Kinds::of([true, false, true]));
        let shown = |scope: Scope, kinds: Kinds| {
            let command = CustomCommand {
                scope,
                kinds,
                ..command("a.exe")
            };
            [files(), folders(), mixed(), Menu::Folder].map(|menu| command.is_in(menu))
        };
        assert_eq!(shown(Scope::Both, Kinds::Any), [true; 4]);
        assert_eq!(shown(Scope::Both, Kinds::Files), [true, false, false, true]);
        assert_eq!(shown(Scope::Both, Kinds::Folders), [false, true, false, true]);
        assert_eq!(shown(Scope::Items, Kinds::Any), [true, true, true, false]);
        assert_eq!(shown(Scope::Items, Kinds::Folders), [false, true, false, false]);
        assert_eq!(shown(Scope::Folders, Kinds::Any), [false, false, false, true]);
        // What items it is for means nothing where there are none.
        assert_eq!(shown(Scope::Folders, Kinds::Files), [false, false, false, true]);
        let off = CustomCommand {
            enabled: false,
            ..command("a.exe")
        };
        assert!(
            ![files(), folders(), mixed(), Menu::Folder]
                .into_iter()
                .any(|menu| off.is_in(menu))
        );
    }

    #[test]
    fn ids_go_on_from_the_highest_and_are_never_one_in_use() {
        let with = |ids: &[&str]| -> Vec<CustomCommand> {
            let named = |id: &&str| CustomCommand {
                id: (*id).into(),
                ..command("a.exe")
            };
            ids.iter().map(named).collect()
        };
        assert_eq!(next_id(&[]), "cmd-1");
        assert_eq!(next_id(&with(&["cmd-2", "mine", "cmd-x", "cmd-1"])), "cmd-3");
        assert_eq!(next_id(&with(&["cmd-18446744073709551615", "cmd-1"])), "cmd-2");
    }

    #[test]
    fn a_command_put_in_keeps_its_id_unless_another_has_it_and_there_is_room_for_fifty() {
        let named = |id: &str| CustomCommand {
            id: id.into(),
            ..command("a.exe")
        };
        let mut commands = Vec::new();
        assert_eq!(add(&mut commands, named("")).as_deref(), Some("cmd-1"));
        assert_eq!(add(&mut commands, named("cmd-5")).as_deref(), Some("cmd-5"));
        assert_eq!(insert(&mut commands, 1, named("mine")).as_deref(), Some("mine"));
        assert_eq!(insert(&mut commands, 99, named("cmd-1")).as_deref(), Some("cmd-6"));
        let ids: Vec<&str> = commands.iter().map(|command| command.id.as_str()).collect();
        assert_eq!(ids, ["cmd-1", "mine", "cmd-5", "cmd-6"]);
        let labels: Vec<&str> = commands.iter().map(|command| command.label.as_str()).collect();
        assert_eq!(labels, ["Run it", "Run it 3", "Run it 2", "Run it 4"]);
        let longest = CustomCommand {
            label: "x".repeat(LONGEST_LABEL),
            ..command("a.exe")
        };
        add(&mut commands, longest.clone());
        add(&mut commands, longest);
        let label = &commands[5].label;
        assert_eq!(check_label(&commands, &commands[5].id, label).as_ref(), Ok(label));
        while add(&mut commands, named("")).is_some() {}
        assert_eq!(commands.len(), MOST_COMMANDS);
    }

    #[test]
    fn a_saved_command_reads_back_and_a_short_one_gets_the_defaults() {
        let full = CustomCommand {
            id: "cmd-7".into(),
            scope: Scope::Items,
            kinds: Kinds::Files,
            icon: Some("code".into()),
            repeat: Repeat::Each,
            enabled: false,
            ..command("code.cmd {path}")
        };
        let saved = serde_json::to_value([&full]).unwrap();
        assert_eq!(
            saved,
            json!([{
                "id": "cmd-7", "label": "Run it", "program": "code.cmd", "args": ["{path}"], "scope": "items",
                "kinds": "files", "icon": "code", "repeat": "each", "enabled": false,
            }])
        );
        assert_eq!(read_commands(saved).unwrap(), [full]);
        let short = read_commands(json!([{"label": " Open  it ", "program": "a.exe"}])).unwrap();
        assert_eq!(
            short,
            [CustomCommand {
                id: "cmd-1".into(),
                label: "Open it".into(),
                program: "a.exe".into(),
                ..CustomCommand::default()
            }]
        );
        assert!(short[0].enabled);
    }

    #[test]
    fn a_damaged_command_costs_itself_and_a_damaged_field_only_that_field() {
        let read = read_commands(json!([
            {"id": "cmd-1", "label": "Newer", "program": "a.exe", "scope": "desktop", "kinds": 3, "repeat": "each"},
            7,
            {"id": "cmd-2", "label": "No program", "args": ["x"]},
            {"id": "cmd-3", "program": "no-label.exe"},
            {"id": "cmd-1", "label": "Same id", "program": "b.exe"},
            {"id": "cmd-2", "label": "x".repeat(LONGEST_LABEL + 9), "program": "c.exe"},
            {"id": "cmd-9", "label": "Not its arguments", "program": "shutdown.exe", "args": ["/a", 5]},
        ]))
        .unwrap();
        let ids: Vec<&str> = read.iter().map(|command| command.id.as_str()).collect();
        assert_eq!(ids, ["cmd-1", "cmd-2", "cmd-3"], "each has an id of its own");
        assert_eq!(
            (read[0].scope, read[0].kinds, read[0].repeat),
            (Scope::Both, Kinds::Any, Repeat::Each)
        );
        assert_eq!(read[2].label.len(), LONGEST_LABEL);
        assert!(read_commands(json!("cmd")).is_err(), "not a list");
        let many: Vec<_> = (0..70)
            .map(|n| json!({"label": format!("{n}"), "program": "a.exe"}))
            .collect();
        assert_eq!(read_commands(json!(many)).unwrap().len(), MOST_COMMANDS);
    }

    #[test]
    fn commands_added_from_a_file_leave_those_here_as_they_are() {
        let named = |id: &str, label: &str, line: &str| CustomCommand {
            id: id.into(),
            label: label.into(),
            ..command(line)
        };
        let here = [named("cmd-1", "Open here", "mine.exe"), named("cmd-2", "Zip", "7z.exe")];
        let added = [
            named("cmd-1", "Upload", "up.exe"),
            named("cmd-5", "OPEN HERE", "theirs.exe"),
        ];
        let all = merged(&here, &added);
        assert_eq!(all[..2], here);
        assert_eq!(all[2..], [named("cmd-3", "Upload", "up.exe")]);
        assert_eq!(merged(&here, &here), here);
        assert_eq!(merged(&[], &added), added);
    }
}
