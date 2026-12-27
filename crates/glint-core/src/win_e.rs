//! Win+E where Windows no longer reads its entry in the registry (#62).
//!
//! `verbs.rs` gives Win+E to Glint through a key of Windows' own. Since an update of late 2026, builds 26100 and later
//! of Windows 11 may start File Explorer without reading it, whichever file manager wrote it. Microsoft turns that on
//! PC by PC, with nothing documented to tell by, so on those builds a running Glint takes the keys themselves
//! ([`glint_win::hotkey::taken`]) whenever the entry is its own. With Glint not running, Windows decides. A portable
//! copy does the same on every build, and has no entry.

use crate::portable::is_portable;
use crate::{crash, named_thread, verbs};
use glint_win::hotkey::Stopper;
use glint_win::hotkey::taken::TakenKey;
use glint_win::system_information::windows_build;
use glint_win::thread::highest_priority;
use std::sync::{Mutex, OnceLock, PoisonError, mpsc};
use std::thread::JoinHandle;

/// The first build that may not read the entry: Windows 11 24H2.
const FIRST_BUILD: u32 = 26100;
const E: u16 = b'E' as u16;

/// What a press does, once [`listen`] has said. Process-wide, as the keys are the main Glint's.
static OPEN: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();
/// The thread that has the keys, and what stops it. Behind a lock, as Settings and start-up change it from threads of
/// their own.
static LISTENER: Mutex<Option<(Stopper, JoinHandle<()>)>> = Mutex::new(None);

/// Whether Win+E reaches Glint only while Glint runs, as far as the build tells: Settings says so.
#[must_use]
pub fn needs_glint_running() -> bool {
    is_portable() || windows_build().is_ok_and(|build| build >= FIRST_BUILD)
}

/// From now on Win+E calls `open` while it is this copy's ([`verbs::win_e_opens_here`]), where Windows may not read its
/// entry in the registry. `open` must return at once, as every key typed waits for it. Only the first call counts.
pub fn listen(open: impl Fn() + Send + Sync + 'static) {
    if OPEN.set(Box::new(open)).is_ok() {
        // Off the caller's thread, the window's: it reads the registry.
        named_thread("glint-win-e-start", follow);
    }
}

/// Takes the keys or lets them go, as is now asked for. Nothing before [`listen`].
pub(crate) fn follow() {
    let Some(open) = OPEN.get() else { return };
    let mut listener = LISTENER.lock().unwrap_or_else(PoisonError::into_inner);
    // Read under the lock, so the last to change it has the last word.
    let wanted = needs_glint_running() && verbs::win_e_opens_here();
    if wanted == listener.is_some() {
        return;
    }
    if let Some((stopper, thread)) = listener.take() {
        // A thread that has already ended has nothing left to stop.
        let _ = stopper.stop();
        let _ = thread.join();
        return;
    }
    let (ready, taken) = mpsc::channel();
    let thread = named_thread("glint-win-e", move || {
        // Every key typed waits for this thread, and Windows drops a hook that keeps it waiting.
        let _ = highest_priority();
        let key = match TakenKey::take(E) {
            Ok(key) => key,
            Err(error) => {
                crash::note(format_args!("Win+E couldn't be taken: {error}"));
                return;
            }
        };
        // `follow` waits for this, so it is always heard.
        let _ = ready.send(key.stopper());
        key.listen(open);
    });
    // No stopper when the thread ended without the keys.
    if let Ok(stopper) = taken.recv() {
        *listener = Some((stopper, thread));
    }
}
