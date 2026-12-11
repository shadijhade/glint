//! Moving the service from the names it had until 0.21 ([`Names::FORMER`]) to the current ones ([`Names::CURRENT`]).
//!
//! Installing the service moves one it finds under the former names (`install::put_in_place`), and so does the
//! update such a service takes from the app without asking for administrator approval. That service takes an update
//! only to `shadui-index.exe` (update.rs), so the app hands it this build signed under that name. It swaps the build in
//! for its own executable and runs its `finish-update`, as LocalSystem, from its folder: [`take_over`] then installs
//! the build under the current names.
//!
//! Either way the new service keeps who could use the former one and its snapshots. The former service stays
//! registered, stopped, until the new one runs: if a step fails, what changed is undone and the former service is
//! started again. Windows keeps display names unique, and both go by Glint's: the former service gives its display
//! name up for the move, and has it back if the move fails.

#![forbid(unsafe_code)]

use crate::Names;
use crate::install::{self, Manager, Parameters, Places, Record};
use std::fs;
use std::io;
use std::path::Path;

/// A service found under the former names, and what moving it changed so far.
pub(crate) struct Former<S> {
    service: S,
    /// Who could use it, and the Store package it went with.
    parameters: Parameters,
    /// It ran when it was found: undoing a move starts it again.
    was_running: bool,
    /// It gave its display name up for the new service.
    display_freed: bool,
    /// Its data folder moved to the current names' place.
    data_moved: bool,
    /// What failed along the way without stopping the move, each as it happened.
    failures: Vec<String>,
}

impl<S> Former<S> {
    /// The service under the former names, with what it records; `None` when there is none.
    ///
    /// # Errors
    ///
    /// When it is there but can't be opened, or its state or what it records can't be read.
    pub(crate) fn find<M: Manager<Service = S>>(manager: &M) -> io::Result<Option<Former<S>>> {
        let Some(service) = manager.open(Names::FORMER.service)? else {
            return Ok(None);
        };
        Ok(Some(Former {
            parameters: manager.parameters(&Names::FORMER)?,
            was_running: manager.running(&service)?,
            service,
            display_freed: false,
            data_moved: false,
            failures: Vec::new(),
        }))
    }

    /// Who could use it, and the Store package it went with.
    pub(crate) fn parameters(&self) -> &Parameters {
        &self.parameters
    }

    /// Stops it and waits until it has, so its snapshots are saved and its folders are free.
    ///
    /// # Errors
    ///
    /// When it refuses to stop, or hasn't stopped within a minute.
    pub(crate) fn stop<M: Manager<Service = S>>(&self, manager: &M) -> io::Result<()> {
        manager.stop(&self.service)
    }

    /// Gives its display name up for the new service: it goes by its service name until it is removed, or until a
    /// failed move gives the display name back.
    ///
    /// # Errors
    ///
    /// When Windows refuses the change.
    pub(crate) fn free_display_name<M: Manager<Service = S>>(&mut self, manager: &M) -> io::Result<()> {
        manager.change(&self.service, None, Names::FORMER.service)?;
        self.display_freed = true;
        Ok(())
    }

    /// Moves its snapshots and log to the current names' data folder, unless that folder is there already (the
    /// current service's own then stays). One that can't move stays, and the new service reads the drives afresh.
    pub(crate) fn move_data(&mut self, places: &Places) {
        match move_folder(&places.former.data, &places.current.data) {
            Ok(moved) => self.data_moved = moved,
            Err(e) => self.failures.push(format!(
                "couldn't move the snapshots from {}, so the drives are read afresh: {e}",
                places.former.data.display()
            )),
        }
    }

    /// Once the new service runs: removes this one from Windows' list, with its executable and the data folder it
    /// left. `own` is the executable this process runs. What failed, each as it happened.
    pub(crate) fn remove<M: Manager<Service = S>>(self, manager: &M, places: &Places, own: &Path) -> Vec<String> {
        let mut failures = self.failures;
        if let Err(e) = manager.delete(self.service) {
            failures.push(format!("couldn't remove {}: {e}", Names::FORMER.service));
        }
        if let Err(e) = install::remove_data(&places.former.data) {
            failures.push(format!("couldn't delete {}: {e}", places.former.data.display()));
        }
        failures.extend(install::remove_installed(&places.former.dir, &Names::FORMER, own));
        failures
    }

    /// After a step of the move failed: moves its data folder back, gives it its display name back, and starts it again
    /// if it ran. What couldn't be put back, each as it happened.
    pub(crate) fn restore<M: Manager<Service = S>>(self, manager: &M, places: &Places) -> Vec<String> {
        let mut failures = self.failures;
        if self.data_moved
            && let Err(e) = move_folder(&places.current.data, &places.former.data)
        {
            failures.push(format!(
                "couldn't move the snapshots back to {}: {e}",
                places.former.data.display()
            ));
        }
        if self.display_freed
            && let Err(e) = manager.change(&self.service, None, crate::SERVICE_DISPLAY_NAME)
        {
            failures.push(format!("couldn't give {} its name back: {e}", Names::FORMER.service));
        }
        if self.was_running
            && let Err(e) = manager.start(&self.service)
        {
            failures.push(format!("couldn't start {} again: {e}", Names::FORMER.service));
        }
        failures
    }
}

/// Moves the folder `from` to `to`, unless `from` isn't there or `to` is. True when it moved.
///
/// # Errors
///
/// When the folder above `to` can't be made, or the move is refused (still after a few seconds when something has a
/// file in `from` open).
pub(crate) fn move_folder(from: &Path, to: &Path) -> io::Result<bool> {
    if !from.is_dir() || to.exists() {
        return Ok(false);
    }
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent)?;
    }
    install::retrying(|| fs::rename(from, to))?;
    if let Some(parent) = from.parent() {
        install::remove_if_empty(parent)?;
    }
    Ok(true)
}

/// For `finish-update` run from the former names' executable, which the former service has just swapped in for its
/// own (update.rs): once that service's process (`pid`) has stopped, installs this executable under the current names
/// in its place and starts it. `note` says what failed along the way without stopping it.
///
/// # Errors
///
/// When the former service isn't installed or hasn't stopped within five minutes, and what installing fails with (the
/// former service is put back as it was, but for its executable, which `finish-update` puts back).
pub(crate) fn take_over(pid: u32, note: &dyn Fn(&str)) -> io::Result<()> {
    install::wait_until_stopped(Names::FORMER.service, pid)?;
    let manager = install::Windows::open()?;
    let places = Places::windows()?;
    let exe = std::env::current_exe()?;
    install::put_in_place(&manager, &places, &exe, &Record::Keep, note).map_err(io::Error::other)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("glint-index-former-{tag}-{}", std::process::id()));
        crate::remove_test_files(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_data_folder_moves_only_where_there_is_none() {
        let dir = scratch("move");
        let (from, to) = (
            dir.join(Names::FORMER.folder).join("Index"),
            dir.join(Names::CURRENT.folder).join("Index"),
        );

        // Nothing to move.
        assert!(!move_folder(&from, &to).unwrap());
        assert!(!to.exists());

        // Moved, with what's in it, and the emptied folder above it goes.
        fs::create_dir_all(&from).unwrap();
        fs::write(from.join("service.log"), b"day 1").unwrap();
        assert!(move_folder(&from, &to).unwrap());
        assert_eq!(fs::read(to.join("service.log")).unwrap(), b"day 1");
        assert!(!from.exists() && !dir.join(Names::FORMER.folder).exists());

        // The current names' own folder stays as it is.
        fs::create_dir_all(&from).unwrap();
        fs::write(from.join("service.log"), b"day 2").unwrap();
        assert!(!move_folder(&from, &to).unwrap());
        assert_eq!(fs::read(to.join("service.log")).unwrap(), b"day 1");
        assert!(from.join("service.log").exists());
        crate::remove_test_files(&dir);
    }
}
