//! The marketplace: its list (`glint_model::plugins::market`), what is in it, and installing from there.
//!
//! It is a website that only has files. Nothing is told to it but which of them somebody wants. The list is kept, and so
//! are the icons and pages in it: it is there at once the next time, and without a connection too. The list says what
//! each file is by its SHA-256, and what comes as anything else is thrown away.

use super::{folder, running};
use crate::fsx::{tidy, write_whole};
use crate::host::async_runtime::{JoinError, spawn, spawn_blocking};
use crate::host::ipc::Channel;
use crate::host::{self, PathResolver};
use crate::{said, shell};
use glint_model::english;
use glint_model::plugins::Agreed;
use glint_model::plugins::market::{Counts, Hosted, Index, NoIndex, Release};
use home::{Got, Home, How, is_it};
use reqwest::StatusCode;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

mod home;
mod install;
mod unpack;

pub use install::Over;
pub(super) use install::{Record, fresh, is_off, switch};

/// The most bytes of the list.
const MOST_OF_LIST: u64 = 8 << 20;

/// The most bytes of an icon, a page or a picture.
const MOST_OF_FILE: u64 = 4 << 20;

/// The files that the website has beside those in the list, and the one that all of it is kept in here.
const INDEX: &str = "index.json";
const COUNTS: &str = "counts.json";
const KEPT: &str = "list.json";

/// How long the list waits for the numbers, which are asked for beside it.
const COUNTS_WAIT: Duration = Duration::from_secs(10);

/// Stops nothing.
static NEVER: AtomicBool = AtomicBool::new(false);

/// Why something of the marketplace couldn't be had, installed or removed. The window shows the text.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The website can't be reached, or broke off.
    #[error("{}", said(english!("Couldn't reach the server. Are you online?"), &[]))]
    Unreachable(reqwest::Error),
    /// It answered with an error.
    #[error("{}", said(english!("The plugin marketplace answered with an error: {error}"), &[("error", .0.as_str())]))]
    Refused(StatusCode),
    /// What is there is no list. What the parser says of it.
    #[error("{}", said(english!("The plugin marketplace's list can't be read."), &[]))]
    NoList(String),
    /// Its list is for later versions of Glint.
    #[error("{}", said(english!("The plugin marketplace needs a newer version of Glint."), &[]))]
    Later,
    /// What came is something else than the list says.
    #[error("{}", said(english!("What was downloaded isn't what the plugin marketplace lists, so it was thrown away."), &[]))]
    NotAsListed,
    /// There is more in it than a plugin can have.
    #[error("{}", said(english!("The plugin is larger than plugins can be."), &[]))]
    TooMuch,
    /// It has a file that no plugin can have.
    #[error("{}", said(english!("The plugin can't be unpacked because of “{name}” in it."), &[("name", .0)]))]
    NotUnpacked(String),
    /// Its zip can't be read.
    #[error(transparent)]
    Zip(#[from] zip::result::ZipError),
    /// There is a folder in its place that isn't from the marketplace.
    #[error("{}", said(english!("There is a folder called “{name}” among your plugins already."), &[("name", .0)]))]
    Taken(String),
    /// Somebody has changed the plugin that would be replaced. The person is asked first.
    #[error("{}", said(english!("The files of this plugin were changed since it was installed."), &[]))]
    Changed,
    /// The plugin that is there can't be moved.
    #[error(
        "{}",
        said(english!("The copy there now is in use, so it can't be replaced yet ({error})"), &[("error", &.0.to_string())])
    )]
    InUse(io::Error),
    /// It was stopped, which is never shown.
    #[error("{}", crate::cancel::CANCELLED)]
    Cancelled,
    /// The files of the plugin that came can't be read.
    #[error(transparent)]
    Plugin(#[from] super::Error),
    /// Windows couldn't move the plugin to the Recycle Bin.
    #[error(transparent)]
    Recycle(#[from] shell::Error),
    /// Glint has no data folder.
    #[error(transparent)]
    Host(#[from] host::Error),
    /// A file couldn't be read or written.
    #[error(transparent)]
    Io(#[from] io::Error),
    /// The blocking task panicked or ended without an answer.
    #[error(transparent)]
    Task(#[from] JoinError),
}

/// The marketplace's list.
#[derive(Debug, Clone)]
pub struct List {
    /// What is in it.
    pub index: Index,
    /// How often each plugin was installed.
    pub counts: Counts,
    /// When Glint last looked whether this is the list.
    pub at: SystemTime,
}

/// The list as it was before. `None` if it was never fetched, or can't be read any more.
pub async fn kept() -> Option<List> {
    let shop = shop().ok()?;
    spawn_blocking(|| shop.kept_list()?.read().ok()).await.ok()?
}

/// Fetches the list, and keeps it.
///
/// # Errors
///
/// When it can't be had or read.
pub async fn fetch() -> Result<List, Error> {
    shop()?.fetch().await
}

/// An icon, a page or a picture in the list.
///
/// # Errors
///
/// When it isn't kept and can't be fetched.
pub async fn file(hosted: Hosted) -> Result<Vec<u8>, Error> {
    shop()?.file(hosted).await
}

/// Installs `release`, or updates the plugin to it, which is `over` what may be there. `progress` hears how many bytes of
/// it have come, and `stop` ends it. The answer is what is agreed to with it: the person was shown what is in the list.
///
/// # Errors
///
/// When something else is in its place, it can't be fetched or isn't what the list says, was stopped, or its files can't
/// be written.
pub async fn install(
    release: Release,
    over: Over,
    stop: Arc<AtomicBool>,
    progress: Channel<u64>,
) -> Result<Agreed, Error> {
    let heard = move |bytes| drop(progress.send(bytes));
    shop()?.install(release, over, &stop, &heard).await
}

/// Removes the plugin whose folder is called `id`, with what it has kept. A plugin that isn't as the marketplace has it
/// goes to the Recycle Bin.
///
/// # Errors
///
/// When its folder can't be moved or deleted.
pub async fn remove(id: String) -> Result<(), Error> {
    spawn_blocking(move || {
        running::end_all(&id);
        install::remove_from(&folder()?, &id)?;
        super::calls::forget(&id)?;
        Ok(())
    })
    .await?
}

/// The marketplace, with the folders that what comes from there goes to.
#[derive(Debug)]
struct Shop {
    home: Home,
    /// Where plugins are.
    plugins: PathBuf,
    /// Where everything else is kept. All of it can be fetched again.
    kept: PathBuf,
}

/// The marketplace of this Glint.
///
/// # Errors
///
/// When Glint has no data folder, or no HTTP client can be made.
fn shop() -> Result<&'static Shop, Error> {
    static SHOP: OnceLock<Shop> = OnceLock::new();
    if let Some(shop) = SHOP.get() {
        return Ok(shop);
    }
    let shop = Shop {
        home: Home::new()?,
        plugins: folder()?,
        kept: place()?,
    };
    Ok(SHOP.get_or_init(|| shop))
}

/// The folder that Glint keeps in what is from the marketplace, or on its way there.
///
/// # Errors
///
/// When Glint has no data folder.
pub(super) fn place() -> Result<PathBuf, host::Error> {
    Ok(PathResolver.app_local_data_dir()?.join("plugin-market"))
}

/// The list as it is kept.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Kept {
    /// The address of the marketplace it is from.
    from: String,
    /// What the server called this state of the list.
    tag: Option<String>,
    /// When it was looked for last, in milliseconds since 1970.
    at: u64,
    index: String,
    counts: String,
}

impl Kept {
    /// The list it is.
    ///
    /// # Errors
    ///
    /// When this Glint can't read it.
    fn read(&self) -> Result<List, Error> {
        let index = Index::read(&self.index).map_err(|why| match why {
            NoIndex::Json(why) => Error::NoList(why),
            NoIndex::Later => Error::Later,
        })?;
        Ok(List {
            index,
            counts: Counts::read(&self.counts),
            at: UNIX_EPOCH + Duration::from_millis(self.at),
        })
    }
}

impl Shop {
    /// What is kept of this marketplace's list.
    fn kept_list(&self) -> Option<Kept> {
        let text = fs::read(self.kept.join(KEPT)).ok()?;
        let kept: Kept = serde_json::from_slice(&text).ok()?;
        (kept.from == self.home.address()).then_some(kept)
    }

    /// Fetches the list, and keeps it.
    ///
    /// # Errors
    ///
    /// When it can't be had or read.
    async fn fetch(&'static self) -> Result<List, Error> {
        let mut kept = spawn_blocking(|| self.kept_list()).await?.unwrap_or_default();
        let how = How {
            most: MOST_OF_LIST,
            tag: None,
            packed: false,
            stop: &NEVER,
            heard: &|_| {},
        };
        // Without the numbers there is a list all the same.
        let counts = spawn(tokio::time::timeout(COUNTS_WAIT, self.home.get(COUNTS, how)));
        let listed = How {
            tag: kept.tag.as_deref(),
            packed: true,
            ..how
        };
        let index = self.home.get(INDEX, listed).await?;
        if let Got::New { bytes, tag } = index {
            kept.index = String::from_utf8(bytes).map_err(|error| Error::NoList(error.to_string()))?;
            kept.tag = tag;
        }
        if let Ok(Ok(Ok(Got::New { bytes, .. }))) = counts.await {
            kept.counts = String::from_utf8(bytes).unwrap_or_default();
        }
        kept.from = self.home.address().to_owned();
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
        kept.at = now.as_millis().try_into().unwrap_or_default();
        spawn_blocking(move || {
            let list = kept.read()?;
            self.keep(&kept, &list.index);
            install::take_back(&self.plugins, &list.index);
            Ok(list)
        })
        .await?
    }

    /// Keeps the list `kept`, which has this `index`, and no more files than are in it.
    fn keep(&self, kept: &Kept, index: &Index) {
        let written = fs::create_dir_all(&self.kept)
            .and_then(|()| serde_json::to_vec(kept).map_err(io::Error::from))
            .and_then(|text| write_whole(&self.kept.join(KEPT), &text));
        if let Err(error) = written {
            crate::crash::note(format_args!("couldn't keep the list of the marketplace: {error}"));
        }
        let files = index.offers.iter().flat_map(|offer| {
            let one = [&offer.icon, &offer.page].into_iter().flatten();
            one.chain(&offer.pictures).map(|file| file.sha256.as_str())
        });
        let files: HashSet<&str> = files.collect();
        for entry in fs::read_dir(self.files()).into_iter().flatten().flatten() {
            if entry.file_name().to_str().is_none_or(|name| !files.contains(name)) {
                tidy(fs::remove_file(entry.path()));
            }
        }
    }

    /// Where the files in the list are kept, each called by its SHA-256.
    fn files(&self) -> PathBuf {
        self.kept.join("files")
    }

    /// The file `hosted`, which is kept from now on.
    ///
    /// # Errors
    ///
    /// When it isn't kept and can't be fetched.
    async fn file(&self, hosted: Hosted) -> Result<Vec<u8>, Error> {
        let folder = self.files();
        let path = folder.join(&hosted.sha256);
        let (hosted, there) = {
            let path = path.clone();
            spawn_blocking(move || {
                let there = fs::read(path).ok().filter(|bytes| is_it(bytes, &hosted));
                (hosted, there)
            })
            .await?
        };
        if let Some(bytes) = there {
            return Ok(bytes);
        }
        let bytes = self.home.file(&hosted, MOST_OF_FILE).await?;
        spawn_blocking(move || {
            // If it can't be kept, it is fetched again the next time.
            tidy(fs::create_dir_all(folder).and_then(|()| write_whole(&path, &bytes)));
            Ok(bytes)
        })
        .await?
    }
}

#[cfg(test)]
mod tests;
