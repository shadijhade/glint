//! What plugins keep: small values, each by a name and in a file of its own. So two Glints that keep something for the
//! same plugin at once don't take each other's away.

use crate::fsx::{file_error, tidy, write_whole};
use glint_model::plugins::wire::Failure;
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;
use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::PathBuf;

/// The most values that a plugin keeps, and the most bytes in all.
const MOST: usize = 1_000;
const MOST_BYTES: u64 = 10 << 20;

/// What a plugin keeps, in its folder.
#[derive(Debug)]
pub(super) struct Stored(PathBuf);

/// A value as it is in its file.
#[derive(Serialize, Deserialize)]
struct Written {
    /// Its name. The file's own is a hash of it: a name can have any character, and be of any length.
    key: String,
    value: Json,
}

impl Stored {
    /// What is kept in the folder at `folder`, which needn't be there.
    pub(super) fn new(folder: PathBuf) -> Self {
        Self(folder)
    }

    /// What is kept as `key`, or null.
    ///
    /// # Errors
    ///
    /// When Windows can't read it.
    pub(super) fn get(&self, key: &str) -> Result<Json, Failure> {
        match fs::read(self.0.join(file_of(key))) {
            // What another program made of it is as good as nothing.
            Ok(text) => Ok(serde_json::from_slice::<Written>(&text).map_or(Json::Null, |written| written.value)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Json::Null),
            Err(error) => Err(failed(&error)),
        }
    }

    /// Keeps `value` as `key`. Null takes away what was there.
    ///
    /// # Errors
    ///
    /// When that is too much for a plugin, or Windows can't write it.
    pub(super) fn set(&self, key: &str, value: Json) -> Result<(), Failure> {
        let file = file_of(key);
        if value.is_null() {
            tidy(fs::remove_file(self.0.join(file)));
            return Ok(());
        }
        let key = key.to_owned();
        let text = serde_json::to_vec(&Written { key, value }).map_err(|error| Failure::Broken(error.to_string()))?;
        fs::create_dir_all(&self.0).map_err(|error| failed(&error))?;
        let (mut count, mut bytes) = (1, text.len() as u64);
        for other in fs::read_dir(&self.0).map_err(|error| failed(&error))?.flatten() {
            if other.file_name() != file {
                count += 1;
                bytes += other.metadata().map_or(0, |found| found.len());
            }
        }
        if count > MOST || bytes > MOST_BYTES {
            let why = format!("a plugin can keep {MOST} values and {MOST_BYTES} bytes in all");
            return Err(Failure::Broken(why));
        }
        write_whole(&self.0.join(file), &text).map_err(|error| failed(&error))
    }
}

/// The name of the file that `key` is kept in.
fn file_of(key: &str) -> OsString {
    format!("{}.json", blake3::hash(key.as_bytes()).to_hex()).into()
}

fn failed(error: &io::Error) -> Failure {
    Failure::Said(file_error(error))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Scratch;
    use serde_json::json;

    #[test]
    fn a_plugin_finds_what_it_kept_by_any_name() {
        let scratch = Scratch::new("stored");
        let stored = Stored::new(scratch.path().join("plugin"));
        assert_eq!(stored.get("last"), Ok(json!(null)));
        let names = ["last", "Last", "", "a/b: \\ \u{1F600}\n", &"long".repeat(1_000)];
        for (number, name) in names.iter().enumerate() {
            assert_eq!(stored.set(name, json!({ "number": number })), Ok(()));
        }
        let same = Stored::new(scratch.path().join("plugin"));
        for (number, name) in names.iter().enumerate() {
            assert_eq!(same.get(name), Ok(json!({ "number": number })), "{name}");
        }
        assert_eq!(same.set("last", json!(null)), Ok(()));
        assert_eq!(stored.get("last"), Ok(json!(null)));
        assert_eq!(stored.get("Last"), Ok(json!({ "number": 1 })));
    }

    #[test]
    fn a_plugin_keeps_only_so_much() {
        let scratch = Scratch::new("stored-much");
        let stored = Stored::new(scratch.path().to_owned());
        let half = json!("x".repeat(5 << 20));
        assert_eq!(stored.set("one", half.clone()), Ok(()));
        // What is written anew counts once.
        assert_eq!(stored.set("one", half.clone()), Ok(()));
        assert!(matches!(stored.set("two", half), Err(Failure::Broken(_))));
        assert_eq!(stored.get("two"), Ok(json!(null)));
        assert_eq!(stored.set("one", json!(1)), Ok(()));
        for number in 1..MOST {
            fs::write(scratch.path().join(format!("{number}.json")), "").expect("a small file");
        }
        assert!(matches!(stored.set("two", json!(1)), Err(Failure::Broken(_))));
        assert_eq!(stored.set("one", json!(2)), Ok(()));
    }

    #[test]
    fn what_another_program_made_of_a_file_is_nothing() {
        let scratch = Scratch::new("stored-odd");
        let stored = Stored::new(scratch.path().to_owned());
        fs::write(scratch.path().join(file_of("last")), "{").expect("a small file");
        assert_eq!(stored.get("last"), Ok(json!(null)));
    }
}
