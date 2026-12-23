//! What the person gave a plugin while it ran: the folders and files they picked for it, and the servers they let it reach.
//! Also the names of the passwords it keeps, which go with it. Each plugin has a file of Glint's own for these. It can't
//! write there, or it could give itself more.

use crate::fsx::{file_error, write_whole};
use glint_model::plugins::wire::Failure;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, PoisonError};

/// The most things of one kind that a plugin has.
const MOST: usize = 100;

/// What a plugin has, each kind in the order it came.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Given {
    /// The paths of the folders that the person picked.
    pub folders: Vec<String>,
    /// Those of the files.
    pub files: Vec<String>,
    /// The addresses of the servers that they let it reach, each up to its first `/`.
    pub servers: Vec<String>,
    /// The names of the passwords and keys that it keeps.
    pub passwords: Vec<String>,
}

/// The kinds of what a plugin has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A folder that the person picked.
    Folder,
    /// A file that they picked.
    File,
    /// A server that they let it reach.
    Server,
    /// A password that it keeps.
    Password,
}

/// The file that says what a plugin has, and what is in it.
#[derive(Debug)]
pub(super) struct Record {
    file: PathBuf,
    now: Mutex<Given>,
}

impl Given {
    /// All that it has, one kind after the other.
    pub fn each(&self) -> impl Iterator<Item = (Kind, &str)> {
        fn of(kind: Kind, all: &[String]) -> impl Iterator<Item = (Kind, &str)> {
            all.iter().map(move |one| (kind, one.as_str()))
        }
        of(Kind::Folder, &self.folders)
            .chain(of(Kind::File, &self.files))
            .chain(of(Kind::Server, &self.servers))
            .chain(of(Kind::Password, &self.passwords))
    }

    fn all(&mut self, kind: Kind) -> &mut Vec<String> {
        match kind {
            Kind::Folder => &mut self.folders,
            Kind::File => &mut self.files,
            Kind::Server => &mut self.servers,
            Kind::Password => &mut self.passwords,
        }
    }
}

impl Record {
    /// What the `file` says, which needn't be there.
    pub(super) fn at(file: PathBuf) -> Self {
        // What another program made of it is as good as nothing.
        let now = read(&file).unwrap_or_default();
        Self {
            file,
            now: Mutex::new(now),
        }
    }

    /// What the plugin has.
    pub(super) fn now(&self) -> Given {
        self.lock().clone()
    }

    /// Where all is that was picked among that, and whether each is a folder.
    pub(super) fn picked(&self) -> Vec<(PathBuf, bool)> {
        let Given { folders, files, .. } = self.now();
        let folders = folders.into_iter().map(|path| (path.into(), true));
        folders
            .chain(files.into_iter().map(|path| (path.into(), false)))
            .collect()
    }

    /// Whether it has the server at this `address`.
    pub(super) fn has_server(&self, address: &str) -> bool {
        self.lock().servers.iter().any(|one| one == address)
    }

    /// From now on the plugin has `one` as well.
    ///
    /// # Errors
    ///
    /// When it has too many already, or Windows can't write that down.
    pub(super) fn add(&self, kind: Kind, one: &str) -> Result<(), Failure> {
        self.change(|given| {
            let all = given.all(kind);
            if !all.iter().any(|other| is_same(other, one)) {
                all.push(one.to_owned());
            }
            if all.len() > MOST {
                return Err(Failure::Broken(format!("a plugin can have {MOST} of these")));
            }
            Ok(())
        })
    }

    /// The plugin doesn't have `one` any more.
    ///
    /// # Errors
    ///
    /// When Windows can't write that down.
    pub(super) fn remove(&self, kind: Kind, one: &str) -> Result<(), Failure> {
        self.change(|given| {
            given.all(kind).retain(|other| !is_same(other, one));
            Ok(())
        })
    }

    /// Changes what is in the file. Another Glint can have written it since this one read it.
    ///
    /// # Errors
    ///
    /// The one of `change`, or when Windows can't read or write the file.
    fn change(&self, change: impl FnOnce(&mut Given) -> Result<(), Failure>) -> Result<(), Failure> {
        let mut now = self.lock();
        let failed = |error: io::Error| Failure::Said(file_error(&error));
        let written = read(&self.file).map_err(failed)?;
        let mut given = written.clone();
        change(&mut given)?;
        if given != written {
            let text = serde_json::to_vec_pretty(&given).map_err(|error| Failure::Broken(error.to_string()))?;
            let made = self.file.parent().map_or(Ok(()), fs::create_dir_all);
            made.and_then(|()| write_whole(&self.file, &text)).map_err(failed)?;
        }
        *now = given;
        Ok(())
    }

    fn lock(&self) -> MutexGuard<'_, Given> {
        self.now.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// What is in the `file`. Nothing when it isn't there, or has something else in it.
///
/// # Errors
///
/// When Windows can't read it.
fn read(file: &PathBuf) -> io::Result<Given> {
    match fs::read(file) {
        Ok(text) => Ok(serde_json::from_slice(&text).unwrap_or_default()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Given::default()),
        Err(error) => Err(error),
    }
}

/// Whether both are the same folder, file, server or password: Windows doesn't mind how they are written.
pub(super) fn is_same(one: &str, other: &str) -> bool {
    one == other || one.to_lowercase() == other.to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Scratch;

    #[test]
    fn what_a_plugin_has_is_written_down() {
        let scratch = Scratch::new("given");
        let file = scratch.path().join(r"plugin-data\.given\servers.json");
        let record = Record::at(file.clone());
        assert_eq!(record.now(), Given::default());
        record.add(Kind::Folder, r"C:\Pictures").unwrap();
        record.add(Kind::Folder, r"c:\pictures").unwrap();
        record.add(Kind::File, r"C:\logo.png").unwrap();
        record.add(Kind::Server, "https://files.example.com").unwrap();
        // Another Glint adds something as well.
        Record::at(file.clone()).add(Kind::Password, "key").unwrap();
        record.add(Kind::Server, "http://nas:8080").unwrap();
        let all = Given {
            folders: vec![r"C:\Pictures".into()],
            files: vec![r"C:\logo.png".into()],
            servers: vec!["https://files.example.com".into(), "http://nas:8080".into()],
            passwords: vec!["key".into()],
        };
        assert_eq!(record.now(), all);
        assert_eq!(Record::at(file.clone()).now(), all);
        assert!(record.has_server("http://nas:8080") && !record.has_server("https://nas:8080"));
        let picked = [(r"C:\Pictures".into(), true), (r"C:\logo.png".into(), false)];
        assert_eq!(record.picked(), picked);
        record.remove(Kind::Folder, r"C:\PICTURES").unwrap();
        record.remove(Kind::Server, "http://none").unwrap();
        assert_eq!(record.picked(), picked[1..]);
        fs::write(&file, "not JSON").unwrap();
        assert_eq!(Record::at(file).now(), Given::default());
    }

    #[test]
    fn there_is_an_end_to_what_a_plugin_has() {
        let scratch = Scratch::new("given-much");
        let record = Record::at(scratch.path().join("much.json"));
        for number in 0..MOST {
            record.add(Kind::Password, &number.to_string()).unwrap();
        }
        assert!(matches!(record.add(Kind::Password, "more"), Err(Failure::Broken(_))));
        assert_eq!(record.now().passwords.len(), MOST);
        assert!(record.add(Kind::Password, "5").is_ok(), "that one is there");
        assert!(record.add(Kind::Server, "http://nas").is_ok());
    }
}
