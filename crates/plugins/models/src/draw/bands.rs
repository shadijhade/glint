//! Draws the rows of a picture on several threads. Each has some of them for itself, so what comes of it is the same as with
//! one.

use std::num::NonZero;
use std::thread;

/// So many places of a picture are worth a thread.
const WORTH: usize = 1 << 16;

/// The most threads for one picture.
const MOST: usize = 8;

/// How many rows each thread gets of a picture with so many, which are so `wide`.
#[must_use]
pub fn rows_each(wide: usize, rows: usize) -> usize {
    let cores = thread::available_parallelism().map_or(1, NonZero::get);
    let threads = (rows * wide / WORTH).clamp(1, cores.min(MOST));
    rows.div_ceil(threads).max(1)
}

/// Does all `works` at once, and waits for them.
pub fn at_once<Work: FnOnce() + Send>(works: impl Iterator<Item = Work>) {
    let mut works = works.peekable();
    thread::scope(|scope| {
        while let Some(work) = works.next() {
            // The last one is for this thread.
            if works.peek().is_some() {
                scope.spawn(work);
            } else {
                work();
            }
        }
    });
}
