//! The passwords given for archives: encrypted for as long as they're kept, plain only while something is read with them,
//! and forgotten together with what was read, once nobody has used them for a while (the window says when).

use super::open::under;
use super::{Copied, Failure, State, extract, state};
use crate::host::async_runtime::spawn_blocking;
use glint_win::CallError;
use glint_win::memory::{Wiping, wipe_stack};
use glint_win::security::secret::{Plain, Secret};
use std::ops::Deref;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use std::{fs, io};

/// A password's text while an archive is read or written with it. The archive readers make copies of their own: until this
/// is dropped, what they let go of is wiped.
pub(super) struct Text {
    plain: Plain,
    _wiping: Wiping,
}

impl Text {
    /// The text of `password`.
    ///
    /// # Errors
    ///
    /// When Windows can't decrypt it.
    pub(super) fn of(password: &Secret) -> Result<Self, Failure> {
        let wiping = Wiping::start();
        Ok(Self {
            plain: password.reveal().map_err(|error| refused(&error))?,
            _wiping: wiping,
        })
    }
}

impl Deref for Text {
    type Target = str;

    fn deref(&self) -> &str {
        &self.plain
    }
}

impl Drop for Text {
    fn drop(&mut self) {
        wipe_stack();
    }
}

/// What Windows says of a password it can't encrypt or decrypt.
fn refused(error: &CallError) -> Failure {
    io::Error::other(error.message()).into()
}

/// The password of an archive, for as long as it's kept.
pub(crate) struct Kept {
    password: Secret,
    /// The archive it's for, as the UI writes it.
    archive: String,
    /// When something last used it.
    used: Mutex<Instant>,
    /// How many reads are using it.
    reads: AtomicUsize,
}

impl Kept {
    /// `password`, kept for `archive`, and used just now.
    pub(super) fn new(password: Secret, archive: String) -> Self {
        Self {
            password,
            archive,
            used: Mutex::new(Instant::now()),
            reads: AtomicUsize::new(0),
        }
    }

    /// Counts as a read with it, until what this returns is dropped.
    pub(super) fn in_use(self: &Arc<Self>) -> InUse {
        self.reads.fetch_add(1, Ordering::SeqCst);
        InUse(self.clone())
    }

    /// Its text, for a read with it.
    ///
    /// # Errors
    ///
    /// When Windows can't decrypt it.
    pub(super) fn read(self: &Arc<Self>) -> Result<Reading, Failure> {
        let in_use = self.in_use();
        Ok(Reading {
            text: Text::of(&self.password)?,
            _in_use: in_use,
        })
    }

    /// It as the process that reads RAR archives takes it.
    ///
    /// # Errors
    ///
    /// When Windows can't encrypt it for that.
    pub(super) fn to_hand_over(&self) -> Result<Vec<u8>, Failure> {
        self.password.to_hand_over().map_err(|error| refused(&error))
    }

    fn last_used(&self) -> MutexGuard<'_, Instant> {
        self.used.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Has it as one that nothing has used for `time`.
    #[cfg(test)]
    pub(super) fn rest(&self, time: Duration) {
        let mut used = self.last_used();
        *used = used.checked_sub(time).unwrap();
    }

    /// How long nothing has used it at `now`.
    fn unused(&self, now: Instant) -> Duration {
        if self.reads.load(Ordering::SeqCst) > 0 {
            return Duration::ZERO;
        }
        now.saturating_duration_since(*self.last_used())
    }
}

/// A read with a password, which counts as using it until this is dropped.
pub(super) struct InUse(Arc<Kept>);

impl Drop for InUse {
    fn drop(&mut self) {
        *self.0.last_used() = Instant::now();
        self.0.reads.fetch_sub(1, Ordering::SeqCst);
    }
}

/// A read with a password, and its text.
pub(super) struct Reading {
    text: Text,
    _in_use: InUse,
}

impl Deref for Reading {
    type Target = str;

    fn deref(&self) -> &str {
        &self.text
    }
}

/// The passwords of archives that something from them is used with, which counts as using them until this is dropped.
pub struct PasswordsInUse {
    _reads: Vec<InUse>,
}

impl PasswordsInUse {
    /// The passwords that open what `path` leads to in an archive. None are kept for most.
    #[must_use]
    pub fn of(path: &str) -> Self {
        let path = path.to_lowercase();
        let state = state();
        let opening = state.passwords.iter().filter(|(archive, _)| under(&path, archive));
        Self {
            _reads: opening.map(|(_, kept)| kept.in_use()).collect(),
        }
    }
}

/// What [`forget_passwords`] did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Forgotten {
    /// The archives whose passwords it forgot, as they were written when those were given.
    pub locked: Vec<String>,
    /// Whether anything is left that it has to be called again for.
    pub more: bool,
}

/// Forgets the passwords that nothing has used for `unused`, with all that was read with them: the archives in memory, and
/// the temp copies of their password-protected files, except those another program was given. Reading an archive uses its
/// password, playing something from it does ([`PasswordsInUse`]), and so does looking at it: `shown` are the places that
/// somebody is looking at now.
///
/// With no time at all it forgets every password, also one that is being used: that read goes on to its end.
#[must_use = "what shows an archive that is locked now is to be read again"]
pub fn forget_passwords(shown: &[String], unused: Duration) -> Forgotten {
    let (forgotten, orphans) = forget_in(&mut state(), shown, unused, &|_| true);
    if !orphans.is_empty() {
        // Not waited for: what can't be deleted yet is found again by the next call.
        drop(spawn_blocking(move || delete(orphans)));
    }
    forgotten
}

/// [`forget_passwords`] for the archives that `of` picks by their paths in lowercase. The copies to delete come along, each
/// with its key.
pub(super) fn forget_in(
    state: &mut State,
    shown: &[String],
    unused: Duration,
    of: &dyn Fn(&str) -> bool,
) -> (Forgotten, Vec<(String, Copied)>) {
    let now = Instant::now();
    let shown: Vec<String> = shown.iter().map(|path| path.to_lowercase()).collect();
    let mut locked = Vec::new();
    state.passwords.retain(|archive, kept| {
        if !of(archive) {
            return true;
        }
        if shown.iter().any(|path| under(path, archive)) {
            *kept.last_used() = now;
        }
        let stays = kept.unused(now) < unused;
        if !stays {
            locked.push((archive.clone(), kept.archive.clone()));
        }
        stays
    });
    for (archive, _) in &locked {
        state.drop_archive(archive);
    }
    let orphans = orphans(state, of);
    let copies = state
        .copies
        .iter()
        .chain(state.astray.iter().map(|(key, copy)| (key, copy)));
    let more = !orphans.is_empty()
        || state.passwords.keys().any(|archive| of(archive))
        || copies.into_iter().any(|(key, copy)| copy.goes_when_locked() && of(key))
        // A file may be on its way out of an archive that is locked now.
        || state.reading.keys().any(|(archive, _)| of(archive));
    let locked = locked.into_iter().map(|(_, archive)| archive).collect();
    (Forgotten { locked, more }, orphans)
}

/// Takes from `state` the copies to delete, of those that `of` picks: copies of password-protected files whose archives are
/// locked.
fn orphans(state: &mut State, of: &dyn Fn(&str) -> bool) -> Vec<(String, Copied)> {
    let State {
        copies,
        copy_order,
        astray,
        passwords,
        stages,
        ..
    } = state;
    let goes = |key: &str, copy: &Copied| {
        copy.goes_when_locked()
            && of(key)
            // An archive in an archive, which a copy of the person's may still be reading from.
            && (stages.is_empty() || !copy.nested)
            && !passwords.keys().any(|archive| is_out_of(key, archive))
    };
    let mut orphans: Vec<(String, Copied)> = astray.extract_if(.., |(key, copy)| goes(key, copy)).collect();
    orphans.extend(copies.extract_if(|key, copy| goes(key, copy)));
    copy_order.retain(|key| copies.contains_key(key));
    orphans
}

/// Whether the copy with this key is of a file in `archive` (lowercase), or in an archive in it.
fn is_out_of(key: &str, archive: &str) -> bool {
    key.strip_prefix(archive)
        .is_some_and(|rest| rest.starts_with(['|', '\\']))
}

/// Deletes temp copies, each given with its key, and what was made of them beside them. What something still has open is
/// left for the next time.
pub(super) fn delete(copies: Vec<(String, Copied)>) {
    for (key, copy) in copies {
        // It's in a folder of its own, beside those of the files read together with it.
        if let Some(folder) = copy.file.parent() {
            extract::remove_tree(folder);
            if let Some(together) = folder.parent() {
                // Only the last one's goes: until then it isn't empty.
                let _ = fs::remove_dir(together);
            }
        }
        if copy.file.parent().is_some_and(Path::exists) {
            state().astray.push((key, copy));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::compress::testing::compress_as;
    use super::super::open::spot;
    use super::super::tests::scratch;
    use super::super::unlock::unlock;
    use super::*;
    use glint_model::archives::CompressFormat;
    use glint_win::memory::testing::{MadeUp, Trace};
    use sha2::{Digest as _, Sha256};
    use std::slice;
    use std::sync::atomic::AtomicBool;
    use std::thread::sleep;

    /// The key of the 7z at `path`: its password, hashed half a million times with the salt that is in the archive.
    fn key_of(path: &Path, password: &str) -> Trace {
        let archive = fs::read(path).unwrap();
        // AES-256 with 34 bytes of settings: how often, how long the salt is, and the salt.
        let settings = [0x06, 0xF1, 0x07, 0x01, 34, 0xC0 + 19, 0xFF];
        let at = archive.windows(7).position(|bytes| bytes == settings).unwrap() + 7;
        let password: Vec<u8> = password.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let mut hash = Sha256::new();
        for round in 0..1u64 << 19 {
            hash.update(&archive[at..at + 16]);
            hash.update(&password);
            hash.update(round.to_le_bytes());
        }
        Trace::of(&hash.finalize())
    }

    /// Bug: a password stayed in memory as it was typed until Glint closed, beside the copies that every read of its
    /// archive had made of it, and so did the key made of the last 7z's.
    #[test]
    fn a_password_is_in_memory_only_while_its_archive_is_written_or_read() {
        let dir = scratch("traces");
        let file = dir.join("a.txt");
        fs::write(&file, "hello").unwrap();
        let typed = MadeUp::new(1);
        let secret = Secret::new(&typed).unwrap();
        for (format, name) in [(CompressFormat::Zip, "a.zip"), (CompressFormat::SevenZ, "a.7z")] {
            let archive = dir.join(name);
            let mut traces = Vec::from(Trace::of_text(&typed));
            {
                let text = Text::of(&secret).unwrap();
                let never = AtomicBool::new(false);
                compress_as(
                    slice::from_ref(&file),
                    &archive,
                    format,
                    Some(&text),
                    &never,
                    &|_, _| {},
                )
                .unwrap();
                if format == CompressFormat::SevenZ {
                    traces.push(key_of(&archive, &text));
                }
            }
            let found = || traces.iter().map(Trace::count).collect::<Vec<_>>();
            // Where it was typed, and nowhere else. Other tests may be reading a 7z: its key goes once none does.
            let rests = || {
                (0..600).any(|_| {
                    matches!(found()[..], [1, 0] | [1, 0, 0]) || {
                        sleep(Duration::from_millis(100));
                        false
                    }
                })
            };
            assert!(rests(), "{name}, written: {:?}", found());

            let path = archive.join("a.txt").to_str().unwrap().to_string();
            unlock(&path, secret.clone()).unwrap();
            assert!(rests(), "{name}, unlocked: {:?}", found());

            let spot = spot(&path).unwrap().unwrap();
            let items = [spot.node().item as usize];
            let mut used = Vec::new();
            let failed = spot.archive.source.read_each(
                &spot.archive.file,
                &items,
                &mut |_, from| {
                    used = found();
                    from.read_to_end(&mut Vec::new()).is_ok()
                },
                &mut |_| true,
            );
            assert!(failed.is_empty(), "{name}: {failed:?}");
            assert!(
                used[0] > 1 && used.get(2) != Some(&0),
                "{name}, while it is read: {used:?}"
            );
            assert!(rests(), "{name}, read: {:?}", found());
        }
    }
}
