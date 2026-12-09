//! Threads with names, which `panics.log` and a debugger show.

use crate::crash;
use std::io;
use std::thread;

/// `std::thread::spawn` with a name: what `panics.log` and a debugger call the thread.
///
/// # Panics
///
/// When Windows can't start a thread, as `std::thread::spawn` does.
pub fn named_thread<T: Send + 'static>(name: &str, work: impl FnOnce() -> T + Send + 'static) -> thread::JoinHandle<T> {
    spawn_named(name, work).expect("Windows starts a thread")
}

/// Starts a thread of background work that Glint can go without: when Windows can't make it, that is logged.
pub(crate) fn spawn_or_note(name: &str, work: impl FnOnce() + Send + 'static) {
    if let Err(error) = spawn_named(name, work) {
        crash::note(format_args!("couldn't start the {name} thread: {error}"));
    }
}

/// [`named_thread`] for work that can go without its thread: a failure to start it comes back.
///
/// # Errors
///
/// When Windows can't start the thread.
pub fn spawn_named<T: Send + 'static>(
    name: &str,
    work: impl FnOnce() -> T + Send + 'static,
) -> io::Result<thread::JoinHandle<T>> {
    thread::Builder::new().name(name.into()).spawn(work)
}
