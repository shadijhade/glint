//! Replacing a tool's folder with a freshly filled one, and deleting what an interrupted replacement left.

use super::{DIR, Error, has_extension};
use crate::fsx::tidy;
use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

/// A name of this install's own beside the tool, ending in `.kind` so the sweep finds it. Two installs of one
/// tool must not fill or remove one folder between them.
fn staging(into: &Path, kind: &str) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let number = NEXT.fetch_add(1, Ordering::Relaxed);
    let mut name = into.file_name().map_or_else(OsString::new, OsString::from);
    name.push(format!("-{}-{number}.{kind}", std::process::id()));
    into.with_file_name(name)
}

/// Fills a fresh folder beside `into`, which then replaces it; one that couldn't be filled is removed.
///
/// # Errors
///
/// When the fresh folder can't be made, `fill` fails, or it can't replace `into`.
pub(super) fn fresh_folder(into: &Path, fill: impl FnOnce(&Path) -> Result<(), Error>) -> Result<(), Error> {
    let fresh = staging(into, "new");
    tidy(fs::remove_dir_all(&fresh));
    fs::create_dir_all(&fresh)?;
    if let Err(e) = fill(&fresh) {
        tidy(fs::remove_dir_all(&fresh));
        return Err(e);
    }
    replace(into, &fresh)
}

/// Puts the filled `fresh` folder where `into` is. The old copy goes aside first and is deleted after, so an update
/// never leaves half a tool: deleting it in place stopped at the first file in use (a copy FFmpeg was still
/// making), with the files before it already gone. When the folder itself can't be moved, because a program in it
/// is running, its files are moved aside one by one (Windows lets a running program's file be renamed, not
/// deleted) and the fresh ones take their place. What can't be deleted yet is swept at the next start ([`sweep`]).
///
/// # Errors
///
/// When the old folder can't be moved aside or deleted, or `fresh` can't be moved.
pub(super) fn replace(into: &Path, fresh: &Path) -> Result<(), Error> {
    if fs::symlink_metadata(into).is_err() {
        return Ok(fs::rename(fresh, into)?);
    }
    let aside = aside_of(fresh);
    tidy(fs::remove_dir_all(&aside));
    if fs::rename(into, &aside).is_ok() {
        if let Err(e) = fs::rename(fresh, into) {
            put_back(&aside, into);
            return Err(e.into());
        }
        tidy(fs::remove_dir_all(&aside));
        return Ok(());
    }
    fs::create_dir_all(&aside)?;
    let mut moved: Vec<OsString> = Vec::new();
    let mut step = || -> io::Result<()> {
        for entry in fs::read_dir(into)? {
            let name = entry?.file_name();
            fs::rename(into.join(&name), aside.join(&name))?;
            moved.push(name);
        }
        for entry in fs::read_dir(fresh)? {
            let name = entry?.file_name();
            fs::rename(fresh.join(&name), into.join(&name))?;
        }
        Ok(())
    };
    if let Err(e) = step() {
        // Back as it was: what came in goes, what went aside comes back.
        for name in &moved {
            tidy(fs::remove_dir_all(into.join(name)).or_else(|_| fs::remove_file(into.join(name))));
            put_back(&aside.join(name), &into.join(name));
        }
        tidy(fs::remove_dir_all(fresh));
        return Err(Error::InUse(e));
    }
    tidy(fs::remove_dir(fresh));
    tidy(fs::remove_dir_all(&aside));
    Ok(())
}

/// Moves what [`replace`] put aside back to where it was. When that fails, the tool is gone from its folder until
/// it is installed again, so the failure is logged.
fn put_back(from: &Path, to: &Path) {
    if let Err(error) = fs::rename(from, to) {
        crate::crash::note(format_args!(
            "couldn't put {} back at {}: {error}",
            from.display(),
            to.display()
        ));
    }
}

/// Where [`replace`] puts a tool's old copy while the new one goes in: beside `fresh`, under the same name with
/// `.old` for `.new`.
pub(super) fn aside_of(fresh: &Path) -> PathBuf {
    fresh.with_extension("old")
}

/// Deletes what installs left in the tools folder: old copies `replace` couldn't delete while they ran
/// (`<id>-<pid>-<n>.old`), fresh folders an install stopped filling (`<id>-<pid>-<n>.new`), and downloads cut off
/// (`.<id>-<pid>-<n>.download`). Once per start, on a background thread (with [`crate::retired::sweep`]). A fresh
/// folder or a download is only taken once it's an hour old: another Glint (the setup's `tools install`) may be
/// filling it now.
pub fn sweep() {
    if let Some(dir) = DIR.get() {
        sweep_in(dir, Duration::from_secs(3600));
    }
}

/// [`sweep`] in the folder `dir`, where what is `settled` for so long is nobody's any more.
pub(crate) fn sweep_in(dir: &Path, settled: Duration) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let path = entry.path();
        let old_enough = || {
            entry
                .metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.elapsed().ok())
                .is_some_and(|age| age >= settled)
        };
        if has_extension(&name, "old") || (has_extension(&name, "new") && old_enough()) {
            tidy(fs::remove_dir_all(&path));
        } else if name.as_encoded_bytes().starts_with(b".")
            && name.as_encoded_bytes().ends_with(b".download")
            && old_enough()
        {
            tidy(fs::remove_file(&path));
        }
    }
}
