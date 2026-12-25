//! The files that a plugin's code writes, from their beginning until they are in their place.

use super::kinds::is_run;
use super::paths::verbatim;
use crate::fsx::{self, NewItem, numbered, patiently, swap_in, temp_beside};
use crate::host::previews;
use crate::xray::mark_downloaded;
use glint_model::paths::into_text;
use glint_win::files::{move_no_replace, replace};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write as _};
use std::os::windows::fs::OpenOptionsExt as _;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime};
use windows::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT;

/// How many names are tried for a file before there is said to be none.
const MOST_NAMES: u32 = 10_000;

/// How a file is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(in crate::plugins) struct Written {
    /// Whether a program writes it, and not the code.
    pub(in crate::plugins) by_program: bool,
    /// When it was changed last, in milliseconds since 1970, if that isn't when it is written.
    pub(in crate::plugins) modified: Option<i64>,
    /// Whether it is marked as what comes from the internet, whatever kind of file it is.
    pub(in crate::plugins) downloaded: bool,
}

/// A file that the code writes. What there is of it goes when nothing comes of it.
#[derive(Debug)]
pub(super) struct Draft {
    /// Where it is written, as Windows takes that as it stands.
    temp: PathBuf,
    /// Where it goes.
    pub(super) path: PathBuf,
    /// Whether it takes the place of the file that is there. One that wasn't yet when this was begun keeps its place.
    replaces: bool,
    /// When it was changed last, if that isn't now.
    modified: Option<SystemTime>,
    /// Whether a stranger sent it.
    downloaded: bool,
    state: Mutex<State>,
}

/// Who writes it.
#[derive(Debug)]
enum State {
    /// The code, bit by bit.
    Open(File),
    /// A program, which finds an empty file. Glint has it open no more, as many a program can't write it then.
    ByProgram,
    /// Nobody: it is in its place, or gone.
    Over,
}

impl Draft {
    /// Begins a file that goes to `path`.
    ///
    /// # Errors
    ///
    /// When Windows can't make one there.
    pub(super) fn begin(path: PathBuf, replaces: bool, how: Written) -> io::Result<Self> {
        let modified = how.modified.map(|ms| moment(ms).ok_or(io::ErrorKind::InvalidInput));
        let modified = modified.transpose()?;
        let (temp, state) = if how.by_program {
            (beside_for_a_program(&verbatim(&path))?, State::ByProgram)
        } else {
            let (temp, file) = temp_beside(&verbatim(&path))?;
            (temp, State::Open(file))
        };
        Ok(Self {
            temp,
            path,
            replaces,
            modified,
            downloaded: how.downloaded,
            state: Mutex::new(state),
        })
    }

    /// The path that a program writes it at.
    pub(super) fn written_at(&self) -> PathBuf {
        self.path.with_file_name(self.temp.file_name().unwrap_or_default())
    }

    /// Writes `bytes` at its end. `None` when the code doesn't write it.
    pub(super) fn write(&self, bytes: &[u8]) -> Option<io::Result<()>> {
        match &mut *self.state() {
            State::Open(file) => Some(file.write_all(bytes)),
            State::ByProgram | State::Over => None,
        }
    }

    /// Puts the file in its place, and answers where that is.
    ///
    /// # Errors
    ///
    /// When Windows can't, or there is no file any more. What was written is gone then.
    pub(super) fn put_in_place(&self) -> io::Result<PathBuf> {
        let state = std::mem::replace(&mut *self.state(), State::Over);
        let file = match state {
            State::Open(file) => Ok(file),
            // Whoever looks into each new file can have this one still.
            State::ByProgram => patiently(|| written(&self.temp)),
            State::Over => Err(io::ErrorKind::NotFound.into()),
        };
        let name = into_text(self.path.file_name().unwrap_or_default());
        let ready = file.and_then(|file| {
            file.sync_all()?;
            if self.downloaded || is_run(&name) {
                mark_downloaded(&self.temp)?;
            }
            // The last of all: to mark it is to change it. FAT and exFAT have no date before 1980: the file has today's
            // there, which is better than no file.
            if let Some(modified) = self.modified
                && let Err(error) = file.set_modified(modified)
            {
                let at = self.path.display();
                crate::crash::note(format_args!("couldn't set the date of {at}: {error}"));
            }
            Ok(())
        });
        let path = verbatim(&self.path);
        if ready.is_ok() && self.replaces && path.exists() {
            let _freed = previews::release(&[into_text(&self.path)]);
            swap_in(&self.temp, &path, |temp| replace(&path, temp))?;
            return Ok(self.path.clone());
        }
        let placed = ready.and_then(|()| self.take_a_free_name());
        if placed.is_err() {
            fsx::tidy(fs::remove_file(&self.temp));
        }
        placed
    }

    /// Moves the file to where it goes, or to the first name with a number that is free.
    ///
    /// # Errors
    ///
    /// When Windows can't move it.
    fn take_a_free_name(&self) -> io::Result<PathBuf> {
        let name = self.path.file_name().unwrap_or_default();
        for number in 1..MOST_NAMES {
            let path = self.path.with_file_name(numbered(name, NewItem::File, number));
            match patiently(|| move_no_replace(&self.temp, &verbatim(&path))) {
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                moved => return moved.map(|()| path),
            }
        }
        Err(io::ErrorKind::AlreadyExists.into())
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Drop for Draft {
    fn drop(&mut self) {
        let state = std::mem::replace(&mut *self.state(), State::Over);
        if !matches!(state, State::Over) {
            drop(state);
            fsx::tidy(fs::remove_file(&self.temp));
        }
    }
}

/// The moment `ms` milliseconds after the start of 1970, or before it. `None` when Windows has no date for that.
fn moment(ms: i64) -> Option<SystemTime> {
    let since = Duration::from_millis(ms.unsigned_abs());
    if ms < 0 {
        SystemTime::UNIX_EPOCH.checked_sub(since)
    } else {
        SystemTime::UNIX_EPOCH.checked_add(since)
    }
}

/// A new empty file beside `path`, whose name ends as that does: many programs go by it.
///
/// # Errors
///
/// When Windows can't make one there.
fn beside_for_a_program(path: &Path) -> io::Result<PathBuf> {
    let end = path.extension().map(into_text).map(|end| format!(".{end}"));
    let end = end.unwrap_or_default();
    let mut number = 1;
    loop {
        let temp = path.with_file_name(format!("~glint-{}-{number}{end}", std::process::id()));
        match File::create_new(&temp) {
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists && number < MOST_NAMES => number += 1,
            made => return made.map(|_| temp),
        }
    }
}

/// The file that a program has written at `path`, if it is one, and no link to another.
///
/// # Errors
///
/// When it isn't, or Windows can't open it.
fn written(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    let file = options
        .write(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
        .open(path)?;
    if file.metadata()?.is_file() {
        Ok(file)
    } else {
        Err(io::ErrorKind::NotFound.into())
    }
}
