//! The passwords and keys that plugins keep, in Windows' Credential Manager.

use super::given::{Kind, Record};
use crate::remote::secrets::{self, delete_target, read_target, write_target};
use glint_model::plugins::wire::Failure;

/// The most characters of the name of one, and the most bytes that Windows keeps under it.
const LONGEST_NAME: usize = 100;
const MOST_BYTES: usize = 2_560;

/// What the plugin called `id` keeps as `name`, if it keeps anything.
///
/// # Errors
///
/// When Windows can't say.
pub(super) fn get(id: &str, name: &str) -> Result<Option<String>, Failure> {
    read_target(&target(id, name)).map_err(|error| Failure::Said(error.to_string()))
}

/// Keeps `password` as `name` for the plugin called `id`, whose `record` has the names. Without a password there is none
/// any more.
///
/// # Errors
///
/// When the name or the password is too long, there are too many, or Windows can't keep it.
pub(super) fn set(id: &str, name: &str, password: Option<&str>, record: &Record) -> Result<(), Failure> {
    let length = name.chars().count();
    if length == 0 || length > LONGEST_NAME || name.contains(char::is_control) {
        let why = format!("the name of a secret has 1 to {LONGEST_NAME} characters");
        return Err(Failure::Broken(why));
    }
    let Some(password) = password else {
        forget(id, name);
        return record.remove(Kind::Password, name);
    };
    if password.len() > MOST_BYTES {
        return Err(Failure::Broken(format!("a secret can have {MOST_BYTES} bytes")));
    }
    // First, so that there is none that nobody knows of.
    record.add(Kind::Password, name)?;
    write_target(&target(id, name), password).map_err(|error| Failure::Said(error.to_string()))
}

/// Takes away what the plugin called `id` keeps as `name`, if it is there.
pub(super) fn forget(id: &str, name: &str) {
    let target = target(id, name);
    let is_kept = !matches!(read_target(&target), Ok(None));
    if is_kept && let Err(error) = delete_target(&target) {
        crate::crash::note(format_args!("a password of the plugin {id} is still there: {error}"));
    }
}

/// What Credential Manager calls it.
fn target(id: &str, name: &str) -> String {
    secrets::name_of(&format!("plugin/{id}/{name}"))
}
