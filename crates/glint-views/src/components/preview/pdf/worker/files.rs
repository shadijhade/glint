//! The files of the PDFs that are open. Windows' reader has a PDF's file mapped into memory for as long as it is open, and
//! Windows then neither recycles the file nor lets a program write it anew (#161). So a PDF's thread lets go of the file
//! when there was nothing to draw for a while ([`IDLE`](super::IDLE)), and at once when core needs it: it asks from its
//! own threads, before it renames, moves or recycles a file.

use super::Orders;
use glint_core::host::previews::{self, Freed};
use glint_model::paths::{goes_with, into_text};
use std::sync::{Arc, Mutex, MutexGuard, Once, PoisonError, Weak};
use std::time::{Duration, Instant};

/// How long core waits for the threads to let go of files: each finishes the page it draws first.
const PATIENCE: Duration = Duration::from_secs(3);

/// The PDFs whose threads run. Process-wide, as core asks for any file from any thread.
static OPEN: Mutex<Vec<Weak<Orders>>> = Mutex::new(Vec::new());

fn open() -> MutexGuard<'static, Vec<Weak<Orders>>> {
    OPEN.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Has core ask for the file of the PDF that `orders` are for, until its thread and its view are gone.
pub(super) fn add(orders: &Arc<Orders>) {
    // Process-wide: core's hook is added once, however many PDFs are opened.
    static HOOK: Once = Once::new();
    HOOK.call_once(|| previews::add_release_hook(release));
    let mut open = open();
    open.retain(|orders| orders.strong_count() > 0);
    open.push(Arc::downgrade(orders));
}

/// Before Glint moves, renames or deletes `paths`: the PDFs open there, or in folders there, let go of their files. Their
/// pages stay on screen, and more are drawn once what it gives back is dropped. Called by core from any thread; waits
/// (briefly) for the PDFs' own.
fn release(paths: &[String]) -> Freed {
    let running: Vec<Arc<Orders>> = open().iter().filter_map(Weak::upgrade).collect();
    let there = running
        .into_iter()
        .filter(|orders| goes_with(&into_text(&orders.path), paths));
    let lent: Vec<Lent> = there.map(Lent::new).collect();
    if lent.is_empty() {
        return Freed::default();
    }
    let until = Instant::now() + PATIENCE;
    if !lent.iter().all(|lent| lent.0.has_let_go(until)) {
        glint_core::crash::note(format_args!(
            "a PDF was drawn for over 3 seconds; the file operation goes ahead"
        ));
    }
    Freed::until(lent)
}

/// A PDF whose file core has for itself until this is dropped.
struct Lent(Arc<Orders>);

impl Lent {
    fn new(orders: Arc<Orders>) -> Self {
        orders.change(|queue| queue.lent += 1);
        Self(orders)
    }
}

impl Drop for Lent {
    fn drop(&mut self) {
        self.0.change(|queue| queue.lent -= 1);
    }
}
