//! Two-phase atomic batch renamer with cycle/chain resolution and automatic rollback.
//!
//! Standard sequential renames fail when files swap names (`a.txt <-> b.txt`), shift along a
//! numbered chain (`01.txt -> 02.txt`, `02.txt -> 03.txt`), or change only letter case on NTFS
//! (`readme.md -> README.md`). By staging all participating paths through deterministic sibling
//! temporary names on the same volume, the entire batch succeeds or rolls back cleanly.

use crate::fsx;
use crate::host::async_runtime::{JoinError, spawn_blocking};
use crate::said;
use glint_model::english;
use glint_model::format::plural;
use glint_model::paths::into_text;
// Not std's rename, which replaces what is at `to`: if something appeared there after the checks, the batch rolls back
// instead of overwriting it.
use glint_win::files::move_no_replace;
use glint_win::text::exact_path;
use std::collections::HashSet;
use std::ffi::OsStr;
use std::fmt;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

/// Numbers each batch, so that batches running at once in this process never pick the same temporary names.
static BATCH_COUNTER: AtomicU64 = AtomicU64::new(1);

/// One rename, from an item's path to the path it takes.
#[derive(Clone, Debug)]
pub struct RenamePair {
    /// The item's path now.
    pub from: String,
    /// The item's path after the rename. It must be in the same folder.
    pub to: String,
}

/// What a batch rename did.
#[derive(Clone, Debug)]
pub struct BatchRenameResult {
    /// The number of items renamed.
    pub renamed: usize,
    /** Inverse pairs (`from: new_path, to: old_path`) so the UI can undo the batch in one click. */
    pub undo_ops: Vec<RenamePair>,
    /// How long the batch took, in milliseconds.
    pub elapsed_ms: f64,
}

/// Why a batch wasn't renamed, said in the interface's language with Windows' words in it as Windows gives them. A
/// failed rename is rolled back.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// An item to rename isn't there. Holds its path.
    #[error("{}", said(english!("Can't find “{path}”, so nothing was renamed."), &[("path", .0.as_str())]))]
    NotFound(String),
    /// An item's text stands for more than one item on the disk, as a name that holds U+FFFD may. Holds its path.
    #[error("{}", said(english!("Can't tell which item “{path}” is, so nothing was renamed."), &[("path", .0.as_str())]))]
    Ambiguous(String),
    /// A new path has no file name that is valid text. Holds the path.
    #[error("{}", said(english!("“{path}” isn't a name an item can be renamed to."), &[("path", .0.as_str())]))]
    BadDestination(String),
    /// A new name is empty.
    #[error("{}", said(english!("File name cannot be empty."), &[]))]
    EmptyName,
    /// A new name ends in a space or a period, which Windows drops. Holds the name.
    #[error("{}", said(english!("“{name}” cannot end with a space or period on Windows."), &[("name", .0.as_str())]))]
    BadEnd(String),
    /// A new name has a character Windows doesn't allow in file names. Holds the name.
    #[error(
        "{}",
        said(english!("“{name}” contains characters not allowed in Windows file names."), &[("name", .0.as_str())])
    )]
    BadCharacters(String),
    /// A new name is a reserved device name such as `CON` or `NUL`. Holds the name.
    #[error("{}", said(english!("“{name}” is a reserved Windows device name."), &[("name", .0.as_str())]))]
    ReservedName(String),
    /// A new path is in another folder than the item's. Holds the new name.
    #[error("{}", said(english!("“{name}” would move to another folder."), &[("name", .0.as_str())]))]
    OtherFolder(String),
    /// The batch lists one item twice. Holds its path.
    #[error("{}", said(english!("“{path}” is in the batch twice."), &[("path", .0.as_str())]))]
    SameSource(String),
    /// Two items in the batch get the same new name, ignoring case. Holds the name.
    #[error("{}", said(english!("Two items would be renamed to “{name}”."), &[("name", .0.as_str())]))]
    SameName(String),
    /// A new name belongs to an item that isn't part of the batch. Holds the name.
    #[error("{}", said(english!("“{name}” already exists in this folder."), &[("name", .0.as_str())]))]
    NameTaken(String),
    /// An item's folder can't be told from its path. Holds the path.
    #[error("{}", said(english!("Glint can't tell which folder “{path}” is in."), &[("path", .0.as_str())]))]
    NoFolder(String),
    /// An item couldn't be renamed to its temporary name.
    #[error("{}", with_left(said(english!("Couldn't rename “{path}”: {error}"), &[("path", .path.as_str()), ("error", &fsx::words(.error))]), .left))]
    Stage {
        /// The item's path.
        path: String,
        /// Why Windows refused.
        error: io::Error,
        /// The items of the batch that couldn't be put back.
        left: Left,
    },
    /// An item that a program has open (or a file in it), which Windows won't rename meanwhile: the programs, as
    /// Windows names them.
    #[error("{}", with_left(said(english!("“{name}” is open in {apps}: close it there and try again."), &[("name", &file_name(.path)), ("apps", &.apps.join(", "))]), .left))]
    InUse {
        /// The item's path.
        path: String,
        /// The names of the programs that have it open.
        apps: Vec<String>,
        /// The items of the batch that couldn't be put back.
        left: Left,
    },
    /// The second phase failed because an item couldn't take its new name.
    #[error("{}", with_left(said(english!("Couldn't rename to “{path}”: {error}"), &[("path", &.path.display().to_string()), ("error", &fsx::words(.error))]), .left))]
    Rename {
        /// The new path that Windows refused.
        path: PathBuf,
        /// Why Windows refused.
        error: io::Error,
        /// The items of the batch that couldn't be put back.
        left: Left,
    },
    /// The blocking task panicked or ended without an answer.
    #[error(transparent)]
    Task(#[from] JoinError),
}

/// The items a failed batch couldn't put back, each as where it is now and the name it had. Empty when all of them
/// went back, which is the usual case: then it says nothing.
#[derive(Debug, Default)]
pub struct Left(pub Vec<(PathBuf, PathBuf)>);

impl fmt::Display for Left {
    /// What couldn't be put back, as a sentence in the interface's language naming the first few.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        /// The names the text spells out; the rest are counted.
        const NAMED: usize = 3;
        let name = |path: &Path| path.file_name().unwrap_or(path.as_os_str()).display().to_string();
        let sentence = match self.0.as_slice() {
            [] => return Ok(()),
            [(now, was)] => said(
                english!("“{was}” couldn't be put back, and is now “{now}”."),
                &[("was", &name(was)), ("now", &name(now))],
            ),
            all => {
                let renames = all
                    .iter()
                    .take(NAMED)
                    .map(|(now, was)| {
                        said(
                            english!("“{was}” is now “{now}”"),
                            &[("was", &name(was)), ("now", &name(now))],
                        )
                    })
                    .collect::<Vec<String>>();
                let names = glint_model::i18n::list_with_more(&renames, all.len());
                said(
                    english!("{items} couldn't be put back: {names}."),
                    &[("items", &plural(all.len(), "item")), ("names", &names)],
                )
            }
        };
        f.write_str(&sentence)
    }
}

/// `text`, then what couldn't be put back, if anything, as a sentence of its own.
fn with_left(text: String, left: &Left) -> String {
    if left.0.is_empty() {
        text
    } else {
        format!("{text} {left}")
    }
}

/// The last part of `path`, as an error names an item.
fn file_name(path: &str) -> String {
    Path::new(path)
        .file_name()
        .and_then(OsStr::to_str)
        .map_or_else(|| path.to_string(), str::to_owned)
}

/// Whether Windows refused to move an item because a program has it open: a sharing or lock violation, or access
/// denied, which is what a folder with an open file in it gives.
fn held_open(error: &io::Error) -> bool {
    use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_LOCK_VIOLATION, ERROR_SHARING_VIOLATION, WIN32_ERROR};
    let code = error
        .raw_os_error()
        .and_then(|code| u32::try_from(code).ok())
        .map(WIN32_ERROR);
    matches!(
        code,
        Some(ERROR_ACCESS_DENIED | ERROR_SHARING_VIOLATION | ERROR_LOCK_VIOLATION)
    )
}

/// Renames the files of `ops` together, on a thread of the engine's.
///
/// # Errors
///
/// Any error from [`execute_batch_rename`], or from the task that runs it.
pub async fn batch_rename(ops: Vec<RenamePair>) -> Result<BatchRenameResult, Error> {
    rename_off_the_window(ops, Names::New).await
}

/// Gives the files of `ops` names that they had before, on a thread of the engine's. Among them may be one that nobody could
/// type today, such as "Vol. 1." or "aux.c".
///
/// # Errors
///
/// Those of [`batch_rename`], except for a name that Windows wouldn't take.
pub async fn put_names_back(ops: Vec<RenamePair>) -> Result<BatchRenameResult, Error> {
    rename_off_the_window(ops, Names::Had).await
}

/// Renames on a thread of the engine's, so the window goes on.
///
/// # Errors
///
/// Those of [`batch_rename`].
async fn rename_off_the_window(ops: Vec<RenamePair>, names: Names) -> Result<BatchRenameResult, Error> {
    spawn_blocking(move || {
        // A preview handler may hold one of them open.
        let leaving: Vec<String> = ops.iter().map(|op| op.from.clone()).collect();
        let _freed = crate::host::previews::release(&leaving);
        let _unwatched = crate::watch::let_go_below(&leaving);
        rename_all(ops, names)
    })
    .await?
}

/// Where the names of a batch are from.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Names {
    /// Somebody's rules or fingers: each is checked.
    New,
    /// The disk, where the items had them before.
    Had,
}

fn is_reserved_dos_name(stem: &str) -> bool {
    matches!(
        stem.to_ascii_uppercase().as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    )
}

/// Checks that `name` is a file name Windows accepts.
///
/// # Errors
///
/// When `name` is empty, ends in a dot or a space, holds a character Windows doesn't allow, or is a reserved name.
fn validate_filename(name: &str) -> Result<(), Error> {
    if name.is_empty() || name == "." || name == ".." {
        return Err(Error::EmptyName);
    }
    if name.ends_with(' ') || name.ends_with('.') {
        return Err(Error::BadEnd(name.into()));
    }
    if name
        .chars()
        .any(|c| matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') || (c as u32) < 32)
    {
        return Err(Error::BadCharacters(name.into()));
    }
    let stem = name.split('.').next().unwrap_or(name);
    if is_reserved_dos_name(stem) {
        return Err(Error::ReservedName(name.into()));
    }
    Ok(())
}

/// Puts a failed batch back. Each of `staged` is an item's own name, its temporary name and its new name; the first
/// `completed` of them have their new names, the rest their temporary ones. Those with new names go back to their
/// temporary names first, so that every name is free again, then each goes from its temporary name to its own.
/// Returns the items Windows wouldn't move, which stay where they are.
fn put_back(staged: &[(PathBuf, PathBuf, PathBuf)], completed: usize) -> Left {
    let mut left = Vec::new();
    let mut kept_new = vec![false; staged.len()];
    for (i, (orig, tmp, dst)) in staged.iter().enumerate().take(completed).rev() {
        if move_no_replace(dst, tmp).is_err() {
            kept_new[i] = true;
            left.push((dst.clone(), orig.clone()));
        }
    }
    for (i, (orig, tmp, _)) in staged.iter().enumerate().rev() {
        // One that kept its new name has nothing under its temporary name to move.
        if !kept_new[i] && move_no_replace(tmp, orig).is_err() {
            left.push((tmp.clone(), orig.clone()));
        }
    }
    Left(left)
}

/// Renames every pair of `ops`, all or none: a failure puts back what was renamed, and its error names what
/// couldn't be put back.
///
/// # Errors
///
/// When a source is missing, ambiguous or named twice, a destination isn't a valid name or is in another folder, a
/// name is taken, or Windows refuses a rename.
pub fn execute_batch_rename(ops: Vec<RenamePair>) -> Result<BatchRenameResult, Error> {
    rename_all(ops, Names::New)
}

/// [`execute_batch_rename`], with `names` saying whether the new ones are to be checked.
///
/// # Errors
///
/// Its own.
fn rename_all(ops: Vec<RenamePair>, names: Names) -> Result<BatchRenameResult, Error> {
    let started = Instant::now();
    // Only a pair that is the same byte for byte is left out: a change of case is still a rename.
    let active: Vec<RenamePair> = ops.into_iter().filter(|p| p.from != p.to).collect();
    if active.is_empty() {
        return Ok(BatchRenameResult {
            renamed: 0,
            undo_ops: Vec::new(),
            elapsed_ms: 0.0,
        });
    }
    let active = resolve(active)?;
    check(&active, names)?;
    let staged = stage(&active)?;
    let renamed = rename_staged(&staged)?;
    // Undo is the window's, and takes the pairs as text: undoing a path that isn't text would write a name with
    // U+FFFD in it, which looks right and isn't the name it had. Such a batch stands, without an undo.
    let exact = staged
        .iter()
        .all(|(orig, _, dst)| orig.to_str().is_some() && dst.to_str().is_some());
    let undo_ops = if exact {
        staged
            .into_iter()
            .map(|(orig, _, dst)| RenamePair {
                from: into_text(dst),
                to: into_text(orig),
            })
            .collect()
    } else {
        Vec::new()
    };

    Ok(BatchRenameResult {
        renamed,
        undo_ops,
        elapsed_ms: started.elapsed().as_secs_f64() * 1000.0,
    })
}

/// Each pair as the disk has it: the source found from its text, because a name that holds U+FFFD may stand for an
/// unpaired surrogate that text can't hold, and the destination in that source's folder.
///
/// # Errors
///
/// When a source is missing or its text stands for more than one item, or a destination has no file name.
fn resolve(pairs: Vec<RenamePair>) -> Result<Vec<(PathBuf, PathBuf)>, Error> {
    let mut resolved = Vec::with_capacity(pairs.len());
    for RenamePair { from, to } in pairs {
        let mut found = fsx::all_real_paths(Path::new(&from));
        let source = match found.len() {
            0 => return Err(Error::NotFound(from)),
            1 => found.remove(0),
            _ => return Err(Error::Ambiguous(from)),
        };
        let name = Path::new(&to)
            .file_name()
            .ok_or_else(|| Error::BadDestination(to.clone()))?;
        // The folder's text may have lost a surrogate too, and only the source says what folder it is. A to in
        // another folder is kept as written, for check to refuse.
        let destination = match source.parent() {
            Some(folder)
                if folder.to_str().is_none()
                    && Path::new(&to)
                        .parent()
                        .is_some_and(|written| into_text(written).eq_ignore_ascii_case(&into_text(folder))) =>
            {
                folder.join(name)
            }
            _ => PathBuf::from(&to),
        };
        resolved.push((source, destination));
    }
    Ok(resolved)
}

/// Checks every pair before anything is renamed.
///
/// # Errors
///
/// When a source is missing or named twice, a destination isn't a valid name or is in another folder, or a name is
/// taken by an item the batch doesn't move away.
fn check(active: &[(PathBuf, PathBuf)], names: Names) -> Result<(), Error> {
    let mut source_keys = HashSet::with_capacity(active.len());
    let mut target_keys = HashSet::with_capacity(active.len());

    for (from_path, to_path) in active {
        if !exact_path(from_path).exists() {
            return Err(Error::NotFound(into_text(from_path.as_os_str())));
        }
        let to_name = to_path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| Error::BadDestination(into_text(to_path.as_os_str())))?;
        if names == Names::New {
            validate_filename(to_name)?;
        }
        // A rename, not a move: every item stays in its folder.
        let folder = |p: &Path| p.parent().map(|parent| into_text(parent).to_lowercase());
        if folder(from_path).is_none() || folder(from_path) != folder(to_path) {
            return Err(Error::OtherFolder(to_name.into()));
        }

        let src_key = into_text(from_path.as_os_str()).to_lowercase();
        let dst_key = into_text(to_path.as_os_str()).to_lowercase();
        if !source_keys.insert(src_key) {
            return Err(Error::SameSource(into_text(from_path.as_os_str())));
        }
        if !target_keys.insert(dst_key) {
            return Err(Error::SameName(to_name.into()));
        }
    }

    // A name that is taken may only be taken by a file this batch moves away.
    for (_, to_path) in active {
        let dst_key = into_text(to_path.as_os_str()).to_lowercase();
        if !source_keys.contains(&dst_key) && exact_path(to_path).exists() {
            let to_name = to_path
                .file_name()
                .map_or_else(|| into_text(to_path.as_os_str()), into_text);
            return Err(Error::NameTaken(to_name));
        }
    }
    Ok(())
}

/// A name in `folder` that nothing has, which begins with `start`.
fn free_name(folder: &Path, start: &str) -> PathBuf {
    let mut attempt = 0u32;
    loop {
        let candidate = folder.join(format!("{start}-{attempt}.tmp"));
        if !candidate.exists() {
            return candidate;
        }
        attempt += 1;
    }
}

/// Gives the item at `path` the name that it has in `to`, for a drive that takes the two for one, as they differ in case alone.
///
/// # Errors
///
/// When it has no folder, or Windows won't rename it. It has the name that it had then.
pub(crate) fn by_way_of_another_name(path: &Path, to: &Path) -> io::Result<()> {
    let folder = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    let (pid, batch_id) = (std::process::id(), BATCH_COUNTER.fetch_add(1, Ordering::Relaxed));
    let between = free_name(folder, &format!(".glint-ren-{pid}-{batch_id}"));
    move_no_replace(path, &between)?;
    move_no_replace(&between, to).inspect_err(|_| {
        fsx::tidy(move_no_replace(&between, path));
    })
}

/// Moves every source to a temporary sibling name (the first phase), returning each item's own, temporary and new
/// names.
///
/// # Errors
///
/// When an item has no folder, or Windows won't move one ([`Error::InUse`] when a program holds it open); what was
/// moved is put back.
fn stage(active: &[(PathBuf, PathBuf)]) -> Result<Vec<(PathBuf, PathBuf, PathBuf)>, Error> {
    let batch_id = BATCH_COUNTER.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    let mut staged: Vec<(PathBuf, PathBuf, PathBuf)> = Vec::with_capacity(active.len());

    for (idx, (from_path, to_path)) in active.iter().enumerate() {
        let parent = from_path
            .parent()
            .ok_or_else(|| Error::NoFolder(into_text(from_path.as_os_str())))?;
        let temp_path = free_name(parent, &format!(".glint-ren-{pid}-{batch_id}-{idx}"));
        if let Err(error) = move_no_replace(from_path, &temp_path) {
            // Roll back all Phase 1 moves completed so far.
            let left = put_back(&staged, 0);
            // A program holds it open: Windows is asked which, as File Explorer's "File In Use" says. A program that
            // opened it so that it can still be renamed is never named, because Windows let the rename through.
            let apps = if held_open(&error) {
                crate::aware::file::locked_by(from_path).unwrap_or_default()
            } else {
                Vec::new()
            };
            let path = into_text(from_path.as_os_str());
            return Err(if apps.is_empty() {
                Error::Stage { path, error, left }
            } else {
                Error::InUse { path, apps, left }
            });
        }
        staged.push((from_path.clone(), temp_path, to_path.clone()));
    }
    Ok(staged)
}

/// Moves every temporary sibling name to its final destination (the second phase), returning how many were renamed.
///
/// # Errors
///
/// When Windows refuses a rename; the whole batch is put back.
fn rename_staged(staged: &[(PathBuf, PathBuf, PathBuf)]) -> Result<usize, Error> {
    let mut completed = 0usize;
    for (_, temp_path, to_path) in staged {
        if let Err(error) = move_no_replace(temp_path, to_path) {
            return Err(Error::Rename {
                path: to_path.clone(),
                error,
                left: put_back(staged, completed),
            });
        }
        completed += 1;
    }
    Ok(completed)
}

#[cfg(test)]
#[expect(clippy::disallowed_methods, reason = "tests check their own paths as text")]
mod tests {
    use super::*;
    use std::fs;
    use std::os::windows::fs::OpenOptionsExt;

    #[test]
    fn an_item_a_program_holds_open_says_which_program() {
        use std::io::{BufRead, BufReader};
        use std::process::{Command, Stdio};
        let dir = std::env::temp_dir().join(format!("glint_batch_rename_in_use_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("held")).unwrap();
        fs::write(dir.join("held").join("locked.txt"), b"x").unwrap();
        // The full Win32 path, as the Restart Manager wants it (a runner's TEMP can be an 8.3 name).
        let canonical = fs::canonicalize(&dir).unwrap();
        let dir = PathBuf::from(canonical.to_string_lossy().trim_start_matches(r"\\?\"));
        let folder = dir.join("held");
        let file = folder.join("locked.txt");
        // The locks tests' helper keeps the file open, sharing nothing, until its stdin closes.
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "--ignored", "locks::imp::tests::holds_a_file_open"])
            .env("GLINT_TEST_HOLD_OPEN", &file)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let opened = BufReader::new(child.stdout.take().unwrap())
            .lines()
            .any(|line| line.is_ok_and(|line| line.contains("the file is open")));

        let result = execute_batch_rename(vec![RenamePair {
            from: file.to_string_lossy().into_owned(),
            to: folder.join("renamed.txt").to_string_lossy().into_owned(),
        }]);
        // The folder the open file is in can't be renamed either, and is said the same way.
        let of_folder = execute_batch_rename(vec![RenamePair {
            from: folder.to_string_lossy().into_owned(),
            to: dir.join("moved").to_string_lossy().into_owned(),
        }]);
        let _ = child.wait();
        assert!(opened, "the helper didn't open locked.txt");
        for (result, name) in [(result, "locked.txt"), (of_folder, "held")] {
            let err = result.unwrap_err();
            assert!(matches!(&err, Error::InUse { apps, .. } if !apps.is_empty()), "{err}");
            assert!(err.to_string().starts_with(&format!("“{name}” is open in ")), "{err}");
            assert!(err.to_string().ends_with(": close it there and try again."), "{err}");
        }
        assert!(file.exists() && !folder.join("renamed.txt").exists() && !dir.join("moved").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    /// Why a batch wasn't renamed is said in the interface's language, and so is what couldn't be put back. Windows'
    /// words and the programs' names go in as Windows gives them.
    #[test]
    fn why_a_batch_was_not_renamed_is_said_in_the_interfaces_language() {
        use glint_model::i18n::{Language, speaking};
        let windows = || io::Error::other("Access is denied.");
        let left = |count: usize| {
            Left(
                (0..count)
                    .map(|i| {
                        (
                            PathBuf::from(format!(r"C:\Work\~glint-{i}.tmp")),
                            PathBuf::from(format!(r"C:\Work\{i}.txt")),
                        )
                    })
                    .collect(),
            )
        };
        let errors = || {
            vec![
                Error::NotFound(r"C:\Work\gone.txt".into()),
                Error::BadDestination(r"C:\Work\c\..".into()),
                Error::EmptyName,
                Error::BadEnd("c.".into()),
                Error::BadCharacters("c?.txt".into()),
                Error::ReservedName("con.txt".into()),
                Error::OtherFolder("note.txt".into()),
                Error::SameSource(r"C:\Work\a.txt".into()),
                Error::SameName("c.txt".into()),
                Error::NameTaken("b.txt".into()),
                Error::NoFolder("a.txt".into()),
                Error::Stage {
                    path: r"C:\Work\a.txt".into(),
                    error: windows(),
                    left: left(0),
                },
                Error::InUse {
                    path: r"C:\Work\a.txt".into(),
                    apps: vec!["Notepad".into()],
                    left: left(1),
                },
                Error::Rename {
                    path: r"C:\Work\b.txt".into(),
                    error: windows(),
                    left: left(5),
                },
                Error::Ambiguous(r"C:\Work\a.txt".into()),
            ]
        };
        let said = speaking(Language::Pseudo, || {
            errors().iter().map(Error::to_string).collect::<Vec<_>>()
        });
        for text in &said {
            assert!(text.starts_with('[') && text.ends_with(']'), "{text}");
        }
        assert!(said[13].contains("Access is denied."), "{}", said[13]);
        // Each in English, as the sentences go together.
        let english: Vec<String> = errors().iter().skip(11).map(Error::to_string).collect();
        assert_eq!(
            english,
            [
                "Couldn't rename “C:\\Work\\a.txt”: Access is denied.",
                "“a.txt” is open in Notepad: close it there and try again. \
                 “0.txt” couldn't be put back, and is now “~glint-0.tmp”.",
                "Couldn't rename to “C:\\Work\\b.txt”: Access is denied. 5 items couldn't be put back: \
                 “0.txt” is now “~glint-0.tmp”, “1.txt” is now “~glint-1.tmp”, “2.txt” is now “~glint-2.tmp” and 2 more.",
                "Can't tell which item “C:\\Work\\a.txt” is, so nothing was renamed.",
            ]
        );
    }

    #[test]
    fn keeps_items_in_their_folder() {
        let dir = std::env::temp_dir().join(format!("glint_batch_rename_folder_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("elsewhere")).unwrap();
        let file = dir.join("note.txt");
        fs::write(&file, b"x").unwrap();

        let err = execute_batch_rename(vec![RenamePair {
            from: file.to_string_lossy().into_owned(),
            to: dir.join("elsewhere").join("note.txt").to_string_lossy().into_owned(),
        }])
        .unwrap_err();
        assert!(matches!(&err, Error::OtherFolder(name) if name == "note.txt"), "{err}");
        assert!(file.exists());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_batch_that_fails_a_check_renames_nothing() {
        let dir = std::env::temp_dir().join(format!("glint_batch_rename_checks_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let at = |name: &str| dir.join(name).to_string_lossy().into_owned();
        fs::write(at("a.txt"), b"a").unwrap();
        fs::write(at("b.txt"), b"b").unwrap();
        let pair = |from: &str, to: &str| RenamePair {
            from: at(from),
            to: at(to),
        };
        let refused = |pairs: Vec<RenamePair>| execute_batch_rename(pairs).unwrap_err();

        let same = execute_batch_rename(vec![pair("a.txt", "a.txt")]).unwrap();
        assert_eq!((same.renamed, same.undo_ops.len()), (0, 0));
        let err = refused(vec![pair("gone.txt", "c.txt")]);
        assert!(
            matches!(&err, Error::NotFound(path) if *path == at("gone.txt")),
            "{err}"
        );
        let err = refused(vec![pair("a.txt", r"c\..")]);
        assert!(
            matches!(&err, Error::BadDestination(path) if *path == at(r"c\..")),
            "{err}"
        );
        let err = refused(vec![pair("a.txt", "c.")]);
        assert!(matches!(&err, Error::BadEnd(name) if name == "c."), "{err}");
        let err = refused(vec![pair("a.txt", "c?.txt")]);
        assert!(matches!(&err, Error::BadCharacters(name) if name == "c?.txt"), "{err}");
        let err = refused(vec![pair("a.txt", "con.txt")]);
        assert!(matches!(&err, Error::ReservedName(name) if name == "con.txt"), "{err}");
        let err = refused(vec![pair("a.txt", "c.txt"), pair("A.TXT", "d.txt")]);
        assert!(matches!(&err, Error::SameSource(path) if *path == at("A.TXT")), "{err}");
        let err = refused(vec![pair("a.txt", "c.txt"), pair("b.txt", "C.txt")]);
        assert!(matches!(&err, Error::SameName(name) if name == "C.txt"), "{err}");
        // A name may be taken only by an item the batch moves away.
        let err = refused(vec![pair("a.txt", "b.txt")]);
        assert!(matches!(&err, Error::NameTaken(name) if name == "b.txt"), "{err}");

        assert_eq!(fs::read_to_string(at("a.txt")).unwrap(), "a");
        assert_eq!(fs::read_to_string(at("b.txt")).unwrap(), "b");
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 2, "nothing else is left behind");
        let _ = fs::remove_dir_all(&dir);
    }

    /// A file whose name holds an unpaired surrogate is named as text with U+FFFD, which a twin that really has
    /// U+FFFD shares: while both are there nothing is guessed, and once only the surrogate one is, it is renamed,
    /// without an undo, which is text and can't write its name back.
    #[test]
    fn a_lossy_name_is_refused_while_two_items_answer_to_it() {
        let dir = std::env::temp_dir().join(format!("glint_batch_rename_lossy_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let (file, _) = crate::testing::surrogate_names(&dir);
        let twin = dir.join("a\u{FFFD}b.txt");
        fs::write(&twin, "twin").unwrap();
        let from = into_text(dir.join(&file));
        let pair = |to: &str| RenamePair {
            from: from.clone(),
            to: into_text(dir.join(to)),
        };

        let err = execute_batch_rename(vec![pair("renamed.txt")]).unwrap_err();
        assert!(matches!(&err, Error::Ambiguous(text) if text == &from), "{err}");
        assert_eq!(fs::read_to_string(dir.join(&file)).unwrap(), "kept");
        assert_eq!(fs::read_to_string(&twin).unwrap(), "twin");

        fs::remove_file(&twin).unwrap();
        let res = execute_batch_rename(vec![pair("renamed.txt")]).unwrap();
        assert_eq!((res.renamed, res.undo_ops.len()), (1, 0));
        assert_eq!(fs::read_to_string(dir.join("renamed.txt")).unwrap(), "kept");
        assert!(!dir.join(&file).exists());

        let _ = fs::remove_dir_all(&dir);
    }

    /// Bug: on a USB stick a name kept its case, and nothing was said.
    #[test]
    fn an_item_gets_the_case_of_the_name_by_way_of_another() {
        let dir = std::env::temp_dir().join(format!("glint-rename-case-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("Album")).unwrap();
        fs::write(dir.join("IMG.JPG"), "picture").unwrap();
        let names = || {
            let found = fs::read_dir(&dir).unwrap().map(|found| found.unwrap().file_name());
            let mut names: Vec<_> = found.map(|name| name.into_string().unwrap()).collect();
            names.sort();
            names
        };
        by_way_of_another_name(&dir.join("IMG.JPG"), &dir.join("img.jpg")).unwrap();
        by_way_of_another_name(&dir.join("Album"), &dir.join("album")).unwrap();
        assert_eq!(names(), ["album", "img.jpg"]);
        // One that a program holds open keeps the name that it has.
        let held = fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(dir.join("img.jpg"))
            .unwrap();
        assert!(by_way_of_another_name(&dir.join("img.jpg"), &dir.join("IMG.jpg")).is_err());
        drop(held);
        assert_eq!(names(), ["album", "img.jpg"]);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn swaps_cyclic_and_case_only_names_and_undoes() {
        let dir = std::env::temp_dir().join(format!("glint_batch_rename_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let f1 = dir.join("alpha.txt");
        let f2 = dir.join("beta.txt");
        let f3 = dir.join("case.txt");
        fs::write(&f1, b"one").unwrap();
        fs::write(&f2, b"two").unwrap();
        fs::write(&f3, b"three").unwrap();

        let f3_upper = dir.join("CASE.txt");
        let res = execute_batch_rename(vec![
            RenamePair {
                from: f1.to_string_lossy().into_owned(),
                to: f2.to_string_lossy().into_owned(),
            },
            RenamePair {
                from: f2.to_string_lossy().into_owned(),
                to: f1.to_string_lossy().into_owned(),
            },
            RenamePair {
                from: f3.to_string_lossy().into_owned(),
                to: f3_upper.to_string_lossy().into_owned(),
            },
        ])
        .unwrap();

        assert_eq!(res.renamed, 3);
        assert_eq!(fs::read_to_string(&f1).unwrap(), "two");
        assert_eq!(fs::read_to_string(&f2).unwrap(), "one");
        assert_eq!(fs::read_to_string(&f3_upper).unwrap(), "three");

        // Undo the entire batch using the returned inverse recipe.
        let undo = execute_batch_rename(res.undo_ops).unwrap();
        assert_eq!(undo.renamed, 3);
        assert_eq!(fs::read_to_string(&f1).unwrap(), "one");
        assert_eq!(fs::read_to_string(&f2).unwrap(), "two");

        let _ = fs::remove_dir_all(&dir);
    }

    /// Bug: after "Vol. 1." had been tidied with others, Ctrl+Z said that a name can't end in a period, and gave none of them
    /// its old name back.
    #[test]
    fn undo_gives_back_a_name_that_nobody_could_type() {
        let scratch = crate::testing::Scratch::new("batch-rename-odd-names");
        let at = |name: &str| into_text(scratch.path().join(name));
        for name in ["Vol. 1.", "b.txt"] {
            fs::write(exact_path(&scratch.path().join(name)), name).unwrap();
        }
        let names = || {
            let listed = fsx::read_dir(scratch.path()).unwrap();
            let mut names: Vec<String> = listed.into_iter().map(|entry| into_text(entry.name)).collect();
            names.sort();
            names
        };
        let pair = |from: &str, to: &str| RenamePair {
            from: at(from),
            to: at(to),
        };
        let done = execute_batch_rename(vec![pair("Vol. 1.", "Vol 1"), pair("b.txt", "c.txt")]).unwrap();
        assert_eq!(names(), ["Vol 1", "c.txt"]);
        // Nobody's rules may give such a name, but the item had it.
        let refused = execute_batch_rename(done.undo_ops.clone());
        assert!(matches!(refused, Err(Error::BadEnd(name)) if name == "Vol. 1."));
        assert_eq!(rename_all(done.undo_ops, Names::Had).unwrap().renamed, 2);
        assert_eq!(names(), ["Vol. 1.", "b.txt"]);
    }

    #[test]
    fn what_a_failed_batch_cannot_put_back_is_named() {
        let dir = std::env::temp_dir().join(format!("glint_batch_rename_left_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let at = |name: &str| dir.join(name);
        // Four items of a batch that failed part way: "a" and "d" have their new names, "b" and "c" their
        // temporary ones.
        fs::write(at("a-new.txt"), b"a").unwrap();
        fs::write(at("d-new.txt"), b"d").unwrap();
        fs::write(at("b.tmp"), b"b").unwrap();
        fs::write(at("c.tmp"), b"c").unwrap();
        // Meanwhile something took d's temporary name and b's own name: neither can go back.
        fs::write(at("d.tmp"), b"other").unwrap();
        fs::write(at("b.txt"), b"other").unwrap();
        let staged = vec![
            (at("a.txt"), at("a.tmp"), at("a-new.txt")),
            (at("d.txt"), at("d.tmp"), at("d-new.txt")),
            (at("b.txt"), at("b.tmp"), at("b-new.txt")),
            (at("c.txt"), at("c.tmp"), at("c-new.txt")),
        ];

        let left = put_back(&staged, 2);
        assert_eq!(
            left.0,
            vec![(at("d-new.txt"), at("d.txt")), (at("b.tmp"), at("b.txt"))],
            "each where it is now, with the name it had"
        );
        assert_eq!(fs::read_to_string(at("a.txt")).unwrap(), "a");
        assert_eq!(fs::read_to_string(at("c.txt")).unwrap(), "c");
        assert_eq!(fs::read_to_string(at("d-new.txt")).unwrap(), "d");
        assert_eq!(fs::read_to_string(at("b.tmp")).unwrap(), "b");
        assert_eq!(fs::read_to_string(at("b.txt")).unwrap(), "other", "nothing is replaced");

        let error = Error::Rename {
            path: at("b-new.txt"),
            error: io::Error::other("Access is denied."),
            left,
        };
        assert!(
            error.to_string().ends_with(
                "Access is denied. 2 items couldn't be put back: “d.txt” is now “d-new.txt” and “b.txt” is now “b.tmp”."
            ),
            "{error}"
        );
        // A batch that went back whole says nothing more.
        let whole = Error::Stage {
            path: "x".into(),
            error: io::Error::other("Access is denied."),
            left: Left::default(),
        };
        assert_eq!(whole.to_string(), "Couldn't rename “x”: Access is denied.");

        let _ = fs::remove_dir_all(&dir);
    }
}
