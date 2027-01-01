//! A program that is a plugin's code, in place of a file that Deno runs (`glint_model::plugins::Native`).
//!
//! Deno shuts a plugin's code in: it reads nothing but its own folder, and asks Glint for all else. Nothing of the kind
//! shuts a program in. It runs as the person does, in the job that every plugin's process is in (`running`), and what
//! holds it back is who wrote it: Glint starts none but one that Glint's own makers signed, with the key that its
//! updates are signed with. What a manifest says of itself counts for nothing in that, and neither does where the
//! plugin came from.
//!
//! The signature says which plugin and which version of it the program belongs to: its trusted comment has
//! `file:<id>/<exe>@<version>`, and no `version:`. So the signature of an update is none of a plugin's program, and
//! the other way around: an update's names a file without a `/` in it, and a version.
//!
//! The bytes that were looked at are the ones that run. Glint keeps a copy of them that is its own, in a folder with
//! nothing else in it, and starts that one while it holds it open. A program in the plugin's folder would load what
//! lies beside it there, which nobody signed.

use super::agents::base64;
use super::running::{Engine, Patience};
use super::{Error, exact, open_file, real};
use crate::{fsx, tools};
use glint_index::update::{check, update_key};
use glint_model::plugins::{Native, Plugin, Version};
use glint_win::text::exact_path;
use std::borrow::Cow;
use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read as _};
use std::os::windows::fs::{MetadataExt as _, OpenOptionsExt as _};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use windows::Win32::Storage::FileSystem::FILE_SHARE_READ;

/// The most bytes of a program. All of them are read each time before it starts.
pub const LARGEST: u64 = 32 << 20;

/// What a signature begins with as minisign writes it. A manifest can have that text, or the text in base64.
const AS_TEXT: &str = "untrusted comment:";

/// The most programs that are remembered as looked at.
const MOST_LOOKED: usize = 128;

/// Why the program that is a plugin's code doesn't run. Settings words it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unsigned {
    /// This build of Glint has no key to look at a signature with.
    NoKey,
    /// The program isn't in the plugin's folder.
    Missing,
    /// It is over [`LARGEST`].
    TooLarge,
    /// Windows couldn't read it, and says why.
    Unreadable(String),
    /// What the manifest has for its signature is none that Glint's makers made of this program.
    DoesNotHold,
    /// Glint's makers signed these bytes as something else: the program of another plugin, of another version of this
    /// one, or an update.
    ForAnother,
}

/// A program as it was when its signature was looked at last, for [`holds`].
struct Looked {
    size: u64,
    /// When it was written last, as Windows has it.
    written: u64,
    /// Whose program it is to be, and with which signature.
    as_what: String,
    found: Result<(), Unsigned>,
}

/// What [`holds`] found, by where the program is.
static LOOKED: Mutex<Option<HashMap<PathBuf, Looked>>> = Mutex::new(None);

/// The key that the programs of plugins are signed with: the one of Glint's updates.
#[cfg(not(test))]
fn key() -> Option<String> {
    // For who works on Glint: a key of their own, for a program that they have just built.
    #[cfg(debug_assertions)]
    if let Ok(key) = std::env::var("GLINT_PLUGIN_NATIVE_KEY") {
        return Some(key);
    }
    update_key()
}

/// The key that the tests sign with, so that none of them needs the one of Glint's updates.
#[cfg(test)]
#[expect(clippy::unnecessary_wraps, reason = "as the one outside of the tests answers")]
fn key() -> Option<String> {
    // Read once so that the one of the updates is no dead code here.
    let _ = update_key();
    Some(tests::KEY.to_owned())
}

/// Whether the program that is the code of `plugin`, in the folder at `folder`, runs: `plugin` has none, or one that
/// Glint's makers signed as that. This is for telling of a plugin, and remembers what it found for as long as the file
/// looks the same. Before the program starts, all of it is read again ([`for_code`]).
///
/// # Errors
///
/// Why it doesn't.
pub(super) fn holds(folder: &Path, plugin: &Plugin) -> Result<(), Unsigned> {
    let Some(native) = &plugin.native else {
        return Ok(());
    };
    let path = folder.join(&native.exe);
    let version = plugin.about.version;
    let as_what = format!(
        "{}\n{}\n{}",
        plugin.id,
        version.map(|v| v.to_string()).unwrap_or_default(),
        native.sig
    );
    let seen = fs::metadata(exact_path(&exact(folder).join(&native.exe)))
        .ok()
        .map(|found| (found.len(), found.last_write_time()));
    if let Some((size, written)) = seen {
        let looked = LOOKED.lock().unwrap_or_else(PoisonError::into_inner);
        let known = looked.as_ref().and_then(|looked| looked.get(&path));
        if let Some(known) =
            known.filter(|known| (known.size, known.written, &known.as_what) == (size, written, &as_what))
        {
            return known.found.clone();
        }
    }
    let found = checked(folder, &plugin.id, version, native, key().as_deref()).map(drop);
    // What Windows couldn't read just now may be read the next time.
    let is_settled = !matches!(found, Err(Unsigned::Missing | Unsigned::Unreadable(_)));
    if let (Some((size, written)), true) = (seen, is_settled) {
        let mut looked = LOOKED.lock().unwrap_or_else(PoisonError::into_inner);
        let looked = looked.get_or_insert_default();
        if looked.len() >= MOST_LOOKED {
            looked.clear();
        }
        let found = found.clone();
        looked.insert(
            path,
            Looked {
                size,
                written,
                as_what,
                found,
            },
        );
    }
    found
}

/// The program that is the code of `plugin`, which is in the folder at `folder`, as what runs that code.
///
/// # Errors
///
/// When it has none, when its signature doesn't hold for it as it is now, or when Glint's copy of it can't be written.
pub(super) fn for_code(folder: &Path, plugin: &Plugin) -> Result<Engine, Error> {
    let data = tools::data_dir().ok_or_else(|| Error::Start(io::ErrorKind::NotFound.into()))?;
    // Beside what is written for Deno, and swept with it (`engine::sweep`).
    for_code_in(&data.join("plugin-engine").join("native"), folder, plugin)
}

/// As [`for_code`], with Glint's copies of such programs below the folder `root`.
///
/// # Errors
///
/// As [`for_code`].
fn for_code_in(root: &Path, folder: &Path, plugin: &Plugin) -> Result<Engine, Error> {
    let native = plugin.native.as_ref().ok_or(Error::NotRead)?;
    let bytes =
        checked(folder, &plugin.id, plugin.about.version, native, key().as_deref()).map_err(|_| Error::NotRead)?;
    in_place(root, &native.exe, &bytes).map_err(Error::Start)
}

/// The bytes of the program that `native` names in the folder at `folder`, once `key` says that Glint's makers signed
/// them as the program of the plugin called `id`, in this `version` of it.
///
/// # Errors
///
/// Why it doesn't say so.
fn checked(
    folder: &Path,
    id: &str,
    version: Option<Version>,
    native: &Native,
    key: Option<&str>,
) -> Result<Vec<u8>, Unsigned> {
    let key = key.ok_or(Unsigned::NoKey)?;
    let unreadable = |error: io::Error| Unsigned::Unreadable(error.to_string());
    let file = match open_file(&exact_path(&exact(folder).join(&native.exe))) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Err(Unsigned::Missing),
        Err(error) => return Err(unreadable(error)),
    };
    let mut bytes = Vec::new();
    let length = file.take(LARGEST + 1).read_to_end(&mut bytes).map_err(unreadable)?;
    if length as u64 > LARGEST {
        return Err(Unsigned::TooLarge);
    }
    // As minisign writes it, or that in base64, as the files beside Glint's updates have it.
    let signature = if native.sig.starts_with(AS_TEXT) {
        Cow::Owned(base64(native.sig.as_bytes()))
    } else {
        Cow::Borrowed(native.sig.as_str())
    };
    let signed = check(&bytes, &signature, key).map_err(|_| Unsigned::DoesNotHold)?;
    let ours = version.map(|version| format!("{id}/{exe}@{version}", exe = native.exe));
    // One with a version could be taken for an update of Glint itself.
    if signed.version.is_none() && ours.is_some_and(|ours| ours == signed.file) {
        Ok(bytes)
    } else {
        Err(Unsigned::ForAnother)
    }
}

/// What runs a program that has these `bytes` and is called `exe`: a copy of it that is Glint's own, below the folder
/// `root`, and held as it is until it has started.
///
/// # Errors
///
/// When the copy can't be written, or isn't what was written.
fn in_place(root: &Path, exe: &str, bytes: &[u8]) -> io::Result<Engine> {
    // By what is in it, so that no other program is ever beside it, nor an older one in its place.
    let mut name = blake3::hash(bytes).to_hex().to_string();
    name.truncate(32);
    let folder = root.join(name);
    let path = folder.join(exe);
    let held = kept(&path, bytes).map_or_else(|| written(&folder, &path, bytes), Ok)?;
    Ok(Engine {
        // A copy of Glint from the Microsoft Store has its data where Windows keeps it for that copy alone.
        program: real(&folder)?.join(exe),
        arguments: Vec::new(),
        environment: Vec::new(),
        patience: Patience::default(),
        _held: Some(Arc::new(held)),
    })
}

/// Writes the copy at `path`, which is the only file in `folder`, and gives it as [`kept`] does.
///
/// # Errors
///
/// As [`in_place`].
fn written(folder: &Path, path: &Path, bytes: &[u8]) -> io::Result<File> {
    // A folder with thumbnails asks for several things at once, and each of them finds no copy the first time. One writes it
    // for all: once it runs, Windows lets nobody write over it.
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(held) = kept(path, bytes) {
        return Ok(held);
    }
    fs::create_dir_all(folder)?;
    let wrote = fsx::write_whole(path, bytes);
    // Another Glint may have been first. Then this one couldn't write, and what it needs is there.
    kept(path, bytes).ok_or_else(|| wrote.err().unwrap_or_else(|| io::ErrorKind::InvalidData.into()))
}

/// The copy at `path`, open so that nobody writes to it, deletes or renames it meanwhile, when it has just these
/// `bytes`.
fn kept(path: &Path, bytes: &[u8]) -> Option<File> {
    let file = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ.0)
        .open(path)
        .ok()?;
    let mut there = Vec::with_capacity(bytes.len() + 1);
    (&file).take(bytes.len() as u64 + 1).read_to_end(&mut there).ok()?;
    (there == bytes).then_some(file)
}

#[cfg(test)]
pub(super) mod tests;
