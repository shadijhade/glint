//! Installing a plugin of the marketplace, and removing any.
//!
//! A plugin comes together in a folder that Glint takes for none, and takes its place in one step, so there is never half
//! of one. What was put there is written down beside it: by that Glint knows which plugins are from the marketplace, and
//! which of those somebody has changed since.

use super::home::{Got, How, is_it};
use super::unpack::unpack;
use super::{Error, Shop};
use crate::fsx::{patiently, tidy, write_whole};
use crate::host::async_runtime::spawn_blocking;
use crate::plugins::{MOST_BYTES, MOST_FILES, fingerprint, parts_in, read};
use crate::{shell, tools};
use glint_model::plugins::market::{Index, Release};
use glint_model::plugins::{Agreed, Plugin, Version};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

/// The folder among the plugins that is Glint's own. No plugin's name begins with a dot.
const OWN: &str = ".market";

/// What a file in there is called that says a plugin is switched off, after the plugin's id.
const OFF: &str = "off";

/// The most bytes of a plugin's zip.
const MOST_OF_ZIP: u64 = 32 << 20;

/// How long a folder of an install that broke off is left alone: another Glint may be filling it.
const SETTLED: Duration = Duration::from_hours(1);

/// What an install may put the plugin in the place of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Over {
    /// Nothing: there is no such plugin yet.
    Nothing,
    /// An earlier version from the marketplace, as it was put there.
    Unchanged,
    /// An earlier version from the marketplace, which goes to the Recycle Bin if somebody has changed it.
    Changed,
}

/// What was put in a plugin's folder from the marketplace.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(in crate::plugins) struct Record {
    /// Its version.
    version: String,
    /// The fingerprint of its files.
    files: String,
    /// Why the marketplace took it back, if it did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(in crate::plugins) taken_back: Option<String>,
}

impl Record {
    /// What is written down of the plugin called `id` in the folder at `plugins`. `None` if it isn't from the marketplace.
    pub(in crate::plugins) fn of(plugins: &Path, id: &str) -> Option<Self> {
        let text = fs::read(Self::path(plugins, id)).ok()?;
        serde_json::from_slice(&text).ok()
    }

    /// Which version it is of.
    pub(in crate::plugins) fn version(&self) -> Option<Version> {
        Version::read(&self.version)
    }

    fn path(plugins: &Path, id: &str) -> PathBuf {
        noted(plugins, id, "json")
    }

    /// Writes it down.
    ///
    /// # Errors
    ///
    /// When the file can't be written.
    fn keep(&self, plugins: &Path, id: &str) -> Result<(), Error> {
        let text = serde_json::to_vec(self).map_err(io::Error::from)?;
        Ok(write_whole(&Self::path(plugins, id), &text)?)
    }

    /// Whether the folder at `folder` has what was put there, and nothing else.
    fn is_all_in(&self, folder: &Path, id: &str) -> bool {
        fingerprint_of(folder, id).is_ok_and(|(_, files)| files == self.files)
    }
}

/// The plugin in the folder at `folder`, which is called `id`, and the fingerprint of its files.
///
/// # Errors
///
/// When there is none, or its files can't be read or are too many.
fn fingerprint_of(folder: &Path, id: &str) -> Result<(Plugin, String), Error> {
    let (plugin, manifest) = read(folder, id).map_err(|_| Error::NotAsListed)?;
    let parts = parts_in(folder, MOST_FILES, MOST_BYTES)?;
    Ok((plugin, fingerprint(folder, &parts, &manifest)?))
}

/// Whether the plugin called `id` in the folder at `plugins` is switched off.
pub(in crate::plugins) fn is_off(plugins: &Path, id: &str) -> bool {
    noted(plugins, id, OFF).exists()
}

/// Switches it on or off. Its commands are in no menu while it is off.
///
/// # Errors
///
/// When that can't be written down.
pub(in crate::plugins) fn switch(plugins: &Path, id: &str, on: bool) -> io::Result<()> {
    let file = noted(plugins, id, OFF);
    if on {
        return match fs::remove_file(&file) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        };
    }
    fs::create_dir_all(plugins.join(OWN))?;
    fs::write(file, [])
}

/// Where something is written down of the plugin called `id`, which `what` says.
fn noted(plugins: &Path, id: &str, what: &str) -> PathBuf {
    plugins.join(OWN).join(format!("{id}.{what}"))
}

/// Where the plugin called `id` can come together in the folder at `plugins`, to take its place in one step. What is left
/// there when that breaks off is deleted later.
pub(in crate::plugins) fn fresh(plugins: &Path, id: &str) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let number = NEXT.fetch_add(1, Ordering::Relaxed);
    let name = format!("{id}-{}-{number}.new", std::process::id());
    plugins.join(OWN).join(name)
}

/// Has one install or removal after another change the plugins' folder: what one of them has put aside is no leftover.
fn one_at_a_time() -> MutexGuard<'static, ()> {
    static ONE: Mutex<()> = Mutex::new(());
    ONE.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Shop {
    /// Fetches `release` and puts it in its place, which is `over` what may be there. What is agreed to with that is the
    /// answer. `heard` hears how many bytes have come.
    ///
    /// # Errors
    ///
    /// When something else is in its place, it can't be fetched or isn't what the list says, was stopped, or its files
    /// can't be written.
    pub(super) async fn install(
        &self,
        release: Release,
        over: Over,
        stop: &AtomicBool,
        heard: &(dyn Fn(u64) + Send + Sync),
    ) -> Result<Agreed, Error> {
        if release.file.size > MOST_OF_ZIP {
            return Err(Error::TooMuch);
        }
        let place = Place::of(&self.plugins, &release.plugin.id);
        let looked = spawn_blocking(move || {
            let _one = one_at_a_time();
            place.sweep();
            // Before anything is fetched for nothing.
            place.before(over).map(|_| place)
        });
        let place = looked.await??;
        let how = How {
            most: release.file.size,
            tag: None,
            packed: false,
            stop,
            heard,
        };
        let at = if over == Over::Nothing {
            &release.file.at
        } else {
            &release.update
        };
        let zip = match self.home.get(at, how).await? {
            Got::New { bytes, .. } if is_it(&bytes, &release.file) => bytes,
            _ => return Err(Error::NotAsListed),
        };
        spawn_blocking(move || {
            let _one = one_at_a_time();
            place.put(&release, zip, over, recycle)
        })
        .await?
    }
}

/// Where a plugin is or will be.
struct Place {
    /// The folder of all plugins.
    plugins: PathBuf,
    id: String,
}

/// What is in a [`Place`] before an install.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Before {
    Nothing,
    /// What the marketplace put there.
    Unchanged,
    /// That, with something of somebody's own in it.
    Changed,
}

impl Place {
    fn of(plugins: &Path, id: &str) -> Self {
        Self {
            plugins: plugins.to_path_buf(),
            id: id.to_owned(),
        }
    }

    fn folder(&self) -> PathBuf {
        self.plugins.join(&self.id)
    }

    /// Looks at what is there, which an install may be `over`.
    ///
    /// # Errors
    ///
    /// When it isn't.
    fn before(&self, over: Over) -> Result<Before, Error> {
        let folder = self.folder();
        if fs::symlink_metadata(&folder).is_err() {
            return Ok(Before::Nothing);
        }
        match Record::of(&self.plugins, &self.id) {
            Some(record) if over != Over::Nothing => {
                let is_unchanged = !is_link(&folder) && record.is_all_in(&folder, &self.id);
                match over {
                    _ if is_unchanged => Ok(Before::Unchanged),
                    Over::Changed => Ok(Before::Changed),
                    _ => Err(Error::Changed),
                }
            }
            _ => Err(Error::Taken(self.id.clone())),
        }
    }

    /// Deletes what installs that broke off left behind.
    fn sweep(&self) {
        tools::sweep_in(&self.plugins.join(OWN), SETTLED);
    }

    /// Puts `release` there, whose files are in `zip` and which is `over` what may be there. That goes away: to the Recycle
    /// Bin, by `recycle`, when somebody has changed it.
    ///
    /// # Errors
    ///
    /// When the zip has another plugin than the list says, or one that can't be unpacked, or what is there can't be moved
    /// or is something else.
    fn put(
        &self,
        release: &Release,
        zip: Vec<u8>,
        over: Over,
        recycle: impl Fn(PathBuf) -> Result<(), Error>,
    ) -> Result<Agreed, Error> {
        let before = self.before(over)?;
        let fresh = fresh(&self.plugins, &self.id);
        fs::create_dir_all(&fresh)?;
        let put = self.put_from(&fresh, release, zip, before, recycle);
        if put.is_err() {
            tidy(fs::remove_dir_all(&fresh));
        }
        put
    }

    /// [`Self::put`] by way of the empty folder at `fresh`.
    ///
    /// # Errors
    ///
    /// As [`Self::put`].
    fn put_from(
        &self,
        fresh: &Path,
        release: &Release,
        zip: Vec<u8>,
        before: Before,
        recycle: impl Fn(PathBuf) -> Result<(), Error>,
    ) -> Result<Agreed, Error> {
        unpack(zip, fresh)?;
        let (plugin, files) = fingerprint_of(fresh, &self.id)?;
        // What the person was shown is what the list has.
        if plugin != release.plugin {
            return Err(Error::NotAsListed);
        }
        let agreed = Agreed::to(&plugin.may, plugin.starts_programs().then(|| files.clone()));
        let record = Record {
            version: release.version.to_string(),
            files,
            taken_back: None,
        };
        let folder = self.folder();
        let aside = fresh.with_extension("old");
        match before {
            Before::Nothing => {}
            Before::Unchanged => patiently(|| fs::rename(&folder, &aside)).map_err(Error::InUse)?,
            Before::Changed => recycle(folder.clone())?,
        }
        // Written down first: one that is there and not written down would be the person's own.
        let last = Record::of(&self.plugins, &self.id);
        let put = record
            .keep(&self.plugins, &self.id)
            .and_then(|()| Ok(patiently(|| fs::rename(fresh, &folder))?));
        if let Err(error) = put {
            let back = if let Some(last) = last {
                last.keep(&self.plugins, &self.id)
            } else {
                tidy(fs::remove_file(Record::path(&self.plugins, &self.id)));
                Ok(())
            };
            if let Err(error) = back {
                crate::crash::note(format_args!(
                    "couldn't write down which {} is installed: {error}",
                    self.id
                ));
            }
            if before == Before::Unchanged {
                tidy(patiently(|| fs::rename(&aside, &folder)));
            }
            return Err(error);
        }
        if before == Before::Unchanged {
            tidy(fs::remove_dir_all(&aside));
        }
        Ok(agreed)
    }

    /// Takes away what is there: for good if the marketplace has it, else to the Recycle Bin, by `recycle`. Of a link only
    /// the link goes: where it leads to is where somebody works on the plugin.
    ///
    /// # Errors
    ///
    /// When it can't be moved or deleted.
    fn clear(&self, recycle: impl Fn(PathBuf) -> Result<(), Error>) -> Result<(), Error> {
        let folder = self.folder();
        let record = Record::of(&self.plugins, &self.id);
        if fs::symlink_metadata(&folder).is_err() {
            // Somebody deleted it.
        } else if is_link(&folder) {
            fs::remove_dir(&folder).map_err(Error::InUse)?;
        } else if record.is_some_and(|record| record.is_all_in(&folder, &self.id)) {
            // In one step here too: half a plugin would be told of as a broken one.
            let aside = self
                .plugins
                .join(OWN)
                .join(format!("{}-{}.old", self.id, std::process::id()));
            patiently(|| fs::rename(&folder, &aside)).map_err(Error::InUse)?;
            tidy(fs::remove_dir_all(&aside));
        } else {
            recycle(folder)?;
        }
        tidy(fs::remove_file(Record::path(&self.plugins, &self.id)));
        tidy(switch(&self.plugins, &self.id, true));
        Ok(())
    }
}

/// Whether the folder at `folder` is a link to another one.
fn is_link(folder: &Path) -> bool {
    fs::symlink_metadata(folder).is_ok_and(|found| found.file_type().is_symlink())
}

/// Moves the folder at `folder` to the Recycle Bin.
///
/// # Errors
///
/// When Windows doesn't.
fn recycle(folder: PathBuf) -> Result<(), Error> {
    if shell::recycle(0, vec![folder])?.completed {
        Ok(())
    } else {
        Err(Error::Cancelled)
    }
}

/// Removes the plugin whose folder in the one at `plugins` is called `id`. One that isn't as the marketplace has it goes
/// to the Recycle Bin.
///
/// # Errors
///
/// When it can't be moved or deleted.
pub(super) fn remove_from(plugins: &Path, id: &str) -> Result<(), Error> {
    let _one = one_at_a_time();
    Place::of(plugins, id).clear(recycle)
}

/// Writes down which of the plugins in the folder at `plugins` the marketplace took back, by its list `index`, and which
/// it didn't after all.
pub(super) fn take_back(plugins: &Path, index: &Index) {
    let _one = one_at_a_time();
    let Ok(entries) = fs::read_dir(plugins.join(OWN)) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(id) = name.to_str().and_then(|name| name.strip_suffix(".json")) else {
            continue;
        };
        let Some(mut record) = Record::of(plugins, id) else {
            continue;
        };
        let why = record.version().and_then(|version| index.why_revoked(id, version));
        if record.taken_back.as_deref() != why {
            record.taken_back = why.map(str::to_owned);
            if let Err(error) = record.keep(plugins, id) {
                crate::crash::note(format_args!("couldn't write down that {id} was taken back: {error}"));
            }
        }
    }
}

#[cfg(test)]
mod tests;
