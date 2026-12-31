//! A small text file changed where its preview shows it. It is saved as it was, but for what the person changed: in its
//! encoding, with its byte order mark if it has one, and with the line ends it has, also where they are mixed.
//!
//! What is read is written again in memory at once ([`open`]). A file that doesn't come out the same, byte for byte, isn't
//! edited: some of its bytes are no characters of the encoding it is read in, and saving would change them.
//!
//! [`save`] writes a new file beside the old one and has Windows put it in that one's place, so a power cut leaves one of
//! the two, whole. The new one gets the old one's attributes, permissions, creation date and streams. Where that can't be
//! done nothing is written. So these aren't edited: files on a server or in an archive, and one with several names (hard
//! links), of which all but one would go on naming the old file.

mod form;
mod lines;

use crate::fsx::{MOST_TEXT, on_other_computer, words};
use crate::host::async_runtime::{JoinError, spawn_blocking};
use crate::{archive, said};
use form::Form;
use glint_model::english;
use glint_model::lines::FirstLines;
use glint_model::paths::into_text;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Why a file isn't edited, in words for the window.
#[derive(Debug, thiserror::Error)]
pub enum NotEdited {
    /// It is binary.
    #[error("{}", said(english!("It isn't a text file"), &[]))]
    NotText,
    /// It is longer than what is shown of a text at the most.
    #[error("{}", said(english!("It's too large to be edited here."), &[]))]
    TooLarge,
    /// Saving it would change what nobody changed. Holds the encoding it is read in.
    #[error(
        "{}",
        said(
            english!("Some of it can't be read as {encoding}, and saving would change that. Another encoding may fit."),
            &[("encoding", .0.as_str())]
        )
    )]
    Unreadable(String),
    /// Its attribute says so.
    #[error("{}", said(english!("It's read-only. You can turn that off in its Properties."), &[]))]
    ReadOnly,
    /// This person may not change it.
    #[error("{}", said(english!("You don't have permission to change this file."), &[]))]
    NoPermission,
    /// It is on another computer.
    #[error("{}", said(english!("Files on a server can't be edited here."), &[]))]
    OnServer,
    /// It is in an archive.
    #[error("{}", said(english!("Files in an archive can't be edited here."), &[]))]
    InArchive,
    /// It has several names.
    #[error("{}", said(english!("This file has several names (hard links), and saving here would keep only one."), &[]))]
    SeveralNames,
    /// It couldn't be read.
    #[error("{}", crate::fsx::file_error(.0))]
    File(#[from] io::Error),
    /// The blocking task panicked or ended without an answer.
    #[error(transparent)]
    Task(#[from] JoinError),
}

/// Why a file wasn't saved, in words for the window. It is as it was then.
#[derive(Debug, thiserror::Error)]
pub enum NotSaved {
    /// Another program wrote it since it was read or saved here.
    #[error("{}", said(english!("Another app has changed this file since you opened it."), &[]))]
    Changed,
    /// It was moved, renamed or deleted.
    #[error("{}", said(english!("This file doesn't exist (anymore)."), &[]))]
    Gone,
    /// The file's encoding has no such character.
    #[error(
        "{}",
        said(
            english!("“{letter}” can't be written as {encoding}, which this file is saved in."),
            &[("letter", letter.to_string().as_str()), ("encoding", encoding)]
        )
    )]
    NoSuchLetter {
        /// The first character that it doesn't have.
        letter: char,
        /// The encoding's name.
        encoding: &'static str,
    },
    /// It was made read-only.
    #[error("{}", said(english!("It's read-only. You can turn that off in its Properties."), &[]))]
    ReadOnly,
    /// This person may not change it.
    #[error("{}", said(english!("You don't have permission to change this file."), &[]))]
    NoPermission,
    /// It has got another name since.
    #[error("{}", said(english!("This file has several names (hard links), and saving here would keep only one."), &[]))]
    SeveralNames,
    /// The folder allows no new file, which is what a file is saved through.
    #[error("{}", said(english!("This folder allows no new files, and saving safely needs one."), &[]))]
    FolderClosed,
    /// Another program has it open and lets nobody replace it.
    #[error("{}", said(english!("Another app is using this file, so it can't be saved right now."), &[]))]
    InUse,
    /// Windows couldn't write it.
    #[error("{}", words(.0))]
    File(#[from] io::Error),
    /// The blocking task panicked or ended without an answer.
    #[error(transparent)]
    Task(#[from] JoinError),
}

impl NotSaved {
    /// Whether it can be saved all the same when the person says so ([`Saving::over_others`]).
    #[must_use]
    pub fn is_overcome(&self) -> bool {
        matches!(self, Self::Changed | Self::Gone)
    }
}

/// How a text is saved.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Saving {
    /// Over what another program wrote meanwhile, or anew where the file is gone.
    pub over_others: bool,
    /// In UTF-8 with its mark, whatever the file was in: for a character that its encoding doesn't have.
    pub as_utf8: bool,
}

/// A file that is edited, as it is on the disk.
#[derive(Clone)]
pub struct Edited {
    /// The file itself: where a symbolic link leads.
    path: PathBuf,
    /// All that is in it.
    bytes: Arc<[u8]>,
    form: Form,
}

impl std::fmt::Debug for Edited {
    /// How much is in it, not what.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Edited")
            .field("path", &self.path)
            .field("len", &self.bytes.len())
            .field("form", &self.form)
            .finish()
    }
}

/// Reads the file at `path` to be edited: its text, each line ended by `\n` alone, and what it is saved by. It is read as
/// `encoding` when one is given, or else as detected.
///
/// # Errors
///
/// When the file isn't one to edit here.
pub async fn open(path: PathBuf, encoding: Option<String>) -> Result<(String, Edited), NotEdited> {
    spawn_blocking(move || open_now(&path, encoding.as_deref())).await?
}

/// Saves `text`, whose lines end in `\n` alone, in the place of what `edited` was read from or saved as last, and gives
/// what is on the disk then.
///
/// # Errors
///
/// When it can't be saved. The file is as it was then.
pub async fn save(edited: Edited, text: String, how: Saving) -> Result<Edited, NotSaved> {
    spawn_blocking(move || save_now(&edited, &text, how)).await?
}

/// Whether the file is still as `edited` has it.
///
/// # Errors
///
/// When the task that reads it fails.
pub async fn is_unchanged(edited: Edited) -> Result<bool, JoinError> {
    spawn_blocking(move || read_whole(&edited.path).is_ok_and(|bytes| bytes.as_deref() == Some(&*edited.bytes))).await
}

/// [`open`], on the calling thread.
///
/// # Errors
///
/// As [`open`].
fn open_now(path: &Path, encoding: Option<&str>) -> Result<(String, Edited), NotEdited> {
    // Before anything is asked of it.
    if on_other_computer(&into_text(path)) {
        return Err(NotEdited::OnServer);
    }
    let is_link = match fs::symlink_metadata(path) {
        Ok(found) => found.is_symlink(),
        // What is in an archive has no place on the disk.
        Err(_) if archive::is_inside(&into_text(path)) => return Err(NotEdited::InArchive),
        Err(error) => return Err(error.into()),
    };
    // The file is replaced, and not the link to it.
    let path = if is_link {
        fs::canonicalize(path)?
    } else {
        path.to_path_buf()
    };
    if on_other_computer(&into_text(&path)) {
        return Err(NotEdited::OnServer);
    }
    if fs::metadata(&path)?.permissions().readonly() {
        return Err(NotEdited::ReadOnly);
    }
    // One that another program holds may be free by the time it is saved.
    if let Err(error) = File::options().write(true).open(&path)
        && error.kind() == io::ErrorKind::PermissionDenied
    {
        return Err(NotEdited::NoPermission);
    }
    if has_several_names(&path)? {
        return Err(NotEdited::SeveralNames);
    }
    let bytes = read_whole(&path)?.ok_or(NotEdited::TooLarge)?;
    let (text, form) = Form::of(&bytes, encoding)?;
    if FirstLines::of(&text, usize::MAX, false).cut {
        return Err(NotEdited::TooLarge);
    }
    let bytes = bytes.into();
    Ok((text, Edited { path, bytes, form }))
}

/// [`save`], on the calling thread.
///
/// # Errors
///
/// As [`save`].
fn save_now(edited: &Edited, text: &str, how: Saving) -> Result<Edited, NotSaved> {
    let form = if how.as_utf8 {
        edited.form.clone().in_utf8()
    } else {
        edited.form.clone()
    };
    let bytes = form.write(text)?;
    let is_there = match fs::metadata(&edited.path) {
        Ok(found) if found.permissions().readonly() => return Err(NotSaved::ReadOnly),
        Ok(_) => true,
        Err(error) if error.kind() == io::ErrorKind::NotFound => false,
        Err(error) => return Err(not_saved(error)),
    };
    if is_there && has_several_names(&edited.path).map_err(not_saved)? {
        return Err(NotSaved::SeveralNames);
    }
    if !how.over_others {
        if !is_there {
            return Err(NotSaved::Gone);
        }
        let now = read_whole(&edited.path).map_err(not_saved)?;
        if now.as_deref() != Some(&*edited.bytes) {
            return Err(NotSaved::Changed);
        }
    }
    replace(&edited.path, &bytes, is_there)?;
    Ok(Edited {
        path: edited.path.clone(),
        // What the lines ended in is told anew from what is on the disk now.
        form: form.written_with(text),
        bytes: bytes.into(),
    })
}

/// Whether the file at `path` has other names too (hard links). They would go on naming the old file once a new one is in
/// its place.
///
/// # Errors
///
/// When it can't be opened.
fn has_several_names(path: &Path) -> io::Result<bool> {
    Ok(glint_win::files::links(&File::open(path)?)? > 1)
}

/// Has a new file with `bytes` in it take the place of the one at `path`, if it `is_there`.
///
/// # Errors
///
/// When it can't. The file at `path` is as it was then.
fn replace(path: &Path, bytes: &[u8], is_there: bool) -> Result<(), NotSaved> {
    use crate::fsx::{patiently, temp_beside, tidy};
    let (temp, mut file) = temp_beside(path).map_err(|error| match error.kind() {
        io::ErrorKind::PermissionDenied => NotSaved::FolderClosed,
        io::ErrorKind::NotFound => NotSaved::Gone,
        _ => error.into(),
    })?;
    let written = file.write_all(bytes).and_then(|()| file.sync_all());
    drop(file);
    let put = written.and_then(|()| {
        patiently(|| {
            if is_there {
                glint_win::files::replace_whole(path, &temp)
            } else {
                glint_win::files::move_no_replace(&temp, path)
            }
        })
    });
    let Err(error) = put else { return Ok(()) };
    // Windows can have taken the old file away and not put the new one there: that one is all there is then.
    if is_there && !path.exists() && fs::rename(&temp, path).is_ok() {
        return Ok(());
    }
    if path.exists() {
        tidy(fs::remove_file(&temp));
    }
    Err(not_saved(error))
}

/// `error` of a file that is there, in the words of [`NotSaved`].
fn not_saved(error: io::Error) -> NotSaved {
    if crate::fsx::held_open(&error) {
        return NotSaved::InUse;
    }
    match error.kind() {
        io::ErrorKind::PermissionDenied => NotSaved::NoPermission,
        _ => NotSaved::File(error),
    }
}

/// All that is in the file at `path`. None when that is more than is edited here.
///
/// # Errors
///
/// When it can't be read.
fn read_whole(path: &Path) -> io::Result<Option<Vec<u8>>> {
    let mut bytes = Vec::new();
    File::open(path)?.take(MOST_TEXT as u64 + 1).read_to_end(&mut bytes)?;
    Ok((bytes.len() <= MOST_TEXT).then_some(bytes))
}

#[cfg(test)]
mod tests;
