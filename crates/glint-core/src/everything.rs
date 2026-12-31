//! Names and folder sizes from an installed Everything, voidtools' own index of file names, for whoever has one and has
//! said so in Settings. It answers a portable copy too, and needs no administrator.
//!
//! Everything 1.5 is asked over its named pipe (`wire.rs` has what is said there, `pipe.rs` the line). What it answers goes
//! through Glint's own rules (`search.rs`), so a query finds the same with it as without. Whatever it can't answer (it
//! doesn't run, still reads its index, doesn't know a folder) goes to Glint's own index or the disk, as if there was no
//! Everything. The questions block: they are for a thread of their own.

mod pipe;
mod search;
#[cfg(test)]
mod stand_in;
mod wire;

use crate::fsx::{Entry, read_dir};
use crate::host::async_runtime::{JoinError, block_on, spawn_blocking};
use crate::said;
use glint_model::english;
use glint_model::paths::into_text;
use glint_win::volumes::DriveLetters;
use glint_win::window::Hwnd;
use pipe::{Door, Line};
pub(crate) use search::{Answered, Search, Wanted, search};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use wire::Ask;

/// Whether searches and folder sizes ask it. Not until Settings has said so.
static WANTED: AtomicBool = AtomicBool::new(false);

/// Says whether finding by name and folder sizes ask Everything first, as Settings has it.
pub fn want(on: bool) {
    WANTED.store(on, Ordering::Relaxed);
}

/// Whether [`want`] asked for it.
#[must_use]
pub fn is_wanted() -> bool {
    WANTED.load(Ordering::Relaxed)
}

/// Why Everything gave no answer. The text is what follows "Everything can't be asked:" and the like.
#[derive(Debug, thiserror::Error)]
pub enum Failure {
    /// It doesn't run, or it is one without a pipe.
    #[error("{}", said(english!("Everything isn't running"), &[]))]
    Away,
    /// It runs for somebody else, or as administrator with a pipe that others can't open.
    #[error("{}", said(english!("Windows doesn't let Glint talk to it"), &[]))]
    NoAccess,
    /// The pipe is another person's, or a program's that Windows trusts less than others.
    #[error("{}", said(english!("another account's program answers in its place"), &[]))]
    Stranger,
    /// It took too long.
    #[error("{}", said(english!("it doesn't answer"), &[]))]
    Silent,
    /// It answered with an error, which has this number.
    #[error("{}", said(english!("it answered with error {code}"), &[("code", &.0.to_string())]))]
    Refused(u32),
    /// What it said isn't an answer to what it was asked.
    #[error("{}", said(english!("Glint can't read its answer"), &[]))]
    Garbled,
    /// The pipe broke.
    #[error("{0}")]
    Broken(#[source] io::Error),
}

/// Where Everything stands.
#[derive(Debug, Default)]
pub enum State {
    /// It isn't running.
    #[default]
    Away,
    /// One runs that is older than 1.5, which can't be asked.
    TooOld,
    /// It still reads its index.
    Reading,
    /// It answers.
    Ready,
    /// It is there and can't be asked.
    Failed(Failure),
}

/// What Settings says of Everything, and what the explorer asks it for.
#[derive(Debug, Default)]
pub struct Info {
    /// Whether it answers.
    pub state: State,
    /// Its version, such as "1.5.0.1423".
    pub version: Option<String>,
    /// The program that answers, if Windows says which it is.
    pub program: Option<PathBuf>,
    /// The drives that it knows, such as "C:".
    pub drives: Vec<String>,
    /// Whether it knows the sizes of folders on all of them. Everything doesn't, until its own settings say so.
    pub knows_sizes: bool,
}

/// Where Everything stands. Read on a blocking thread, whether Settings wants it or not.
///
/// # Errors
///
/// When the blocking task that asks is cancelled or panics.
pub async fn status() -> Result<Info, JoinError> {
    spawn_blocking(|| info(&Door::of_this_session())).await
}

/// [`status`], of the Everything behind `door`.
fn info(door: &Door) -> Info {
    let mut info = Info::default();
    info.state = match block_on(look(door, &mut info)) {
        Ok(state) => state,
        Err(Failure::Away) if has_old_window() => State::TooOld,
        Err(Failure::Away) => State::Away,
        Err(failure) => State::Failed(failure),
    };
    info
}

/// Asks who is there, and what it knows.
///
/// # Errors
///
/// When it can't be asked.
async fn look(door: &Door, info: &mut Info) -> Result<State, Failure> {
    let mut line = door.open().await?;
    info.program = line.program();
    let mut version = Vec::new();
    for part in [Ask::Major, Ask::Minor, Ask::Revision, Ask::Build] {
        version.push(line.number(part, &[]).await?.unwrap_or_default().to_string());
    }
    info.version = Some(version.join("."));
    if !is_loaded(&mut line).await? {
        return Ok(State::Reading);
    }
    let mut knows_sizes = true;
    for letter in DriveLetters::now().iter() {
        let root = format!("{letter}:\\");
        if line.attributes_of(&root).await?.is_some() {
            knows_sizes = knows_sizes && line.size_of(&root).await?.is_some();
            info.drives.push(format!("{letter}:"));
        }
    }
    info.knows_sizes = knows_sizes && !info.drives.is_empty();
    Ok(State::Ready)
}

/// Whether Everything has read its index. Until then a search would wait for it.
///
/// # Errors
///
/// When it can't be asked.
async fn is_loaded(line: &mut Line) -> Result<bool, Failure> {
    Ok(line.number(Ask::IsLoaded, &[]).await?.is_some_and(|loaded| loaded != 0))
}

/// Whether an Everything without a pipe runs: it has a window for its icon in the taskbar, which is how programs find it.
fn has_old_window() -> bool {
    Hwnd::of_class("EVERYTHING_TASKBAR_NOTIFICATION").is_some()
}

/// The size of a folder, and those of the folders in it by name.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Sizes {
    pub(crate) total: u64,
    pub(crate) folders: Vec<(String, u64)>,
}

/// The sizes of the folder at `path` and of each folder in it, while Settings wants Everything asked. `None` unless it
/// knows them all: half of them would look like the whole.
pub(crate) fn sizes_of(path: &str) -> Option<Sizes> {
    is_wanted().then(|| sizes_behind(&Door::of_this_session(), path))?
}

/// [`sizes_of`], from the Everything behind `door`.
fn sizes_behind(door: &Door, path: &str) -> Option<Sizes> {
    let real = real_path(path)?;
    let entries = read_dir(Path::new(&real)).ok()?;
    let asked = async {
        let mut line = door.open().await?;
        if !is_loaded(&mut line).await? {
            return Ok(None);
        }
        let Some(total) = line.size_of(&real).await? else {
            return Ok(None);
        };
        let mut folders = Vec::new();
        for entry in entries.iter().filter(|entry| entry.dir) {
            let name = into_text(&entry.name);
            // What a link leads to is somewhere else, and isn't counted here.
            let size = if is_link(&real, entry) {
                0
            } else {
                match line.size_of(&joined(&real, &name)).await? {
                    // A folder can't be bigger than the one it is in.
                    Some(size) if size <= total => size,
                    _ => return Ok(None),
                }
            };
            folders.push((name, size));
        }
        Ok::<_, Failure>(Some(Sizes { total, folders }))
    };
    block_on(asked).ok().flatten()
}

/// Whether the folder `entry` in the one at `folder` leads to another. A folder of a cloud has a reparse point too, and is
/// what it looks like.
fn is_link(folder: &str, entry: &Entry) -> bool {
    /// `FILE_ATTRIBUTE_REPARSE_POINT`.
    const REPARSE_POINT: u32 = 0x400;
    entry.attrs & REPARSE_POINT != 0
        && std::fs::symlink_metadata(Path::new(folder).join(&entry.name)).is_ok_and(|found| found.is_symlink())
}

/// The path that a folder really has, through no link, as Everything has it. `None` when it can't be opened, or its name
/// can't be written.
fn real_path(path: &str) -> Option<String> {
    let real = std::fs::canonicalize(path).ok()?;
    let real = real.to_str()?;
    Some(match real.strip_prefix(r"\\?\UNC\") {
        Some(share) => format!(r"\\{share}"),
        None => real.strip_prefix(r"\\?\").unwrap_or(real).to_owned(),
    })
}

/// `name` in the folder at `path`.
fn joined(path: &str, name: &str) -> String {
    format!(r"{}\{name}", path.trim_end_matches('\\'))
}

#[cfg(test)]
mod tests;
