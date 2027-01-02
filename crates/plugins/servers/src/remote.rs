//! What a server is for the pages, whatever language it speaks.

use crate::dav::Dav;
use crate::names::Named;
use crate::reasons::Came;
use crate::s3::Buckets;
use crate::sftp::files::Files;
use glint_plugin::files::Item;
use glint_plugin::talk::Going;
use std::rc::Rc;

/// A file or a folder on a server.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Entry {
    /// What it is called.
    pub name: String,
    /// Where it is, in the server's own words. Nobody else understands them.
    pub path: String,
    /// Whether it is a folder.
    pub is_folder: bool,
    /// Whether it leads to something elsewhere on the server.
    pub is_link: bool,
    /// How many bytes it has, if the server says that.
    pub size: Option<f64>,
    /// When it was changed, in milliseconds since 1970.
    pub modified: Option<f64>,
}

impl Entry {
    /// Whether what is in it belongs to it. What a link leads to doesn't.
    #[must_use]
    pub const fn is_opened(&self) -> bool {
        self.is_folder && !self.is_link
    }
}

impl Named for Entry {
    fn name(&self) -> &str {
        &self.name
    }
}

/// A folder on the way to another one. The first one has no name of its own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    /// What it is called.
    pub name: String,
    /// Where it is, as in [`Entry::path`].
    pub path: String,
}

/// Whether more of something is wanted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum More {
    /// Yes.
    Wanted,
    /// No: what came is enough.
    Enough,
}

/// Hears how many bytes or files more are done, so that a page can say how far all is.
pub type Hears = Rc<dyn Fn(f64) -> Going<Came>>;

/// A server that somebody is connected to.
#[derive(Clone)]
pub enum Remote {
    /// Over `ssh`.
    Sftp(Rc<Files>),
    /// By WebDAV.
    Dav(Rc<Dav>),
    /// As S3 has it.
    S3(Rc<Buckets>),
}

impl Remote {
    /// The way to the folder in which the person begins, from the server's first folder on.
    ///
    /// # Errors
    ///
    /// As whatever is asked of a server: it says no, it is gone, or the person has stopped it.
    pub async fn start(&self) -> Came<Vec<Step>> {
        match self {
            Self::Sftp(files) => files.start().await,
            Self::Dav(dav) => Ok(dav.start()),
            Self::S3(buckets) => Ok(buckets.start()),
        }
    }

    /// What is in the folder at `path`. `each` gets as many of them at once as the server says.
    pub async fn list(&self, path: &str, mut each: impl AsyncFnMut(Vec<Entry>) -> Came) -> Came {
        match self {
            Self::Sftp(files) => files.list(path, &mut each).await,
            Self::Dav(dav) => each(dav.list(path).await?).await,
            Self::S3(buckets) => buckets.list(path, &mut each).await,
        }
    }

    /// All that is in the folder at `path`.
    pub async fn listed(&self, path: &str) -> Came<Vec<Entry>> {
        let mut all = Vec::new();
        self.list(path, async |some| {
            all.extend(some);
            Ok(())
        })
        .await?;
        Ok(all)
    }

    /// The bytes of a file, or only the first `length` of them. `each` gets one part after another, for as long as it wants
    /// more.
    pub async fn read(
        &self,
        file: &Entry,
        length: Option<u64>,
        mut each: impl AsyncFnMut(&[u8]) -> Came<More>,
    ) -> Came {
        match self {
            Self::Sftp(files) => files.read(file, length, &mut each).await,
            Self::Dav(dav) => dav.read(file, length, &mut each).await,
            Self::S3(buckets) => buckets.read(file, length, &mut each).await,
        }
    }

    /// Writes `file` to `path`: over what is there, or where nothing was yet when it `is_new`.
    pub async fn write(&self, path: &str, file: &Item, sent: &Hears, is_new: bool) -> Came {
        match self {
            Self::Sftp(files) => files.write(path, file, sent, is_new).await,
            Self::Dav(dav) => dav.write(path, file, sent, is_new).await,
            Self::S3(buckets) => buckets.write(path, file, sent, is_new).await,
        }
    }

    /// Makes a folder.
    pub async fn make_folder(&self, path: &str) -> Came {
        match self {
            Self::Sftp(files) => files.make_folder(path).await,
            Self::Dav(dav) => dav.make_folder(path).await,
            Self::S3(buckets) => buckets.make_folder(path).await,
        }
    }

    /// Whether a folder has to be made before something goes into it.
    #[must_use]
    pub const fn needs_folders(&self) -> bool {
        !matches!(self, Self::S3(_))
    }

    /// Gives it another name in the same folder. Where all in it has to be copied for that, `moved` hears of each file.
    pub async fn rename(&self, entry: &Entry, name: &str, moved: &Hears) -> Came {
        match self {
            Self::Sftp(files) => files.rename(entry, name).await,
            Self::Dav(dav) => dav.rename(entry, name).await,
            Self::S3(buckets) => buckets.rename(entry, name, moved).await,
        }
    }

    /// Removes a file or a folder.
    pub async fn remove(&self, entry: &Entry) -> Came {
        match self {
            Self::Sftp(files) => files.remove(entry).await,
            Self::Dav(dav) => dav.remove(entry).await,
            Self::S3(buckets) => buckets.remove(entry).await,
        }
    }

    /// Whether a folder is removed with all that is in it. Elsewhere it has to be empty.
    #[must_use]
    pub const fn removes_whole(&self) -> bool {
        matches!(self, Self::Dav(_))
    }

    /// Whether something can be made, renamed and removed in the folder at `path`. A list of buckets is only to look at.
    #[must_use]
    pub fn can_change(&self, path: &str) -> bool {
        match self {
            Self::Sftp(_) | Self::Dav(_) => true,
            Self::S3(buckets) => buckets.can_change(path),
        }
    }

    /// The path of what is in the folder at `path` by this `name`, or will be.
    #[must_use]
    pub fn child_of(&self, path: &str, name: &str, is_folder: bool) -> String {
        match self {
            Self::Sftp(_) => Files::child_of(path, name),
            Self::Dav(_) => Dav::child_of(path, name, is_folder),
            Self::S3(_) => Buckets::child_of(path, name, is_folder),
        }
    }

    /// The address of a file, where servers of this kind have one. On S3 it holds for so many `seconds`.
    #[must_use]
    pub fn link_to(&self, file: &Entry, seconds: f64) -> Option<Came<String>> {
        match self {
            Self::Sftp(_) => None,
            Self::Dav(dav) => Some(Ok(dav.link_to(file))),
            Self::S3(buckets) => Some(buckets.link_to(file, seconds)),
        }
    }

    /// Takes away what transfers have left there that were cut off.
    pub async fn sweep(&self) -> Came {
        match self {
            Self::Sftp(files) => files.sweep().await,
            Self::Dav(_) => Ok(()),
            Self::S3(buckets) => buckets.sweep().await,
        }
    }
}
