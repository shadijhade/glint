//! What reading XYplorer's tag list holds in memory. In a test binary of its own, whose global allocator keeps the
//! most bytes each thread has held at once: an allocator needs unsafe code, which the library forbids.

// A test panics when it fails. clippy.toml's check-private-items, there so that private unsafe functions document
// their safety, also makes missing_panics_doc ask every test function for a section saying so.
#![cfg_attr(test, allow(clippy::missing_panics_doc, reason = "a test panics when it fails"))]

use glint_model::marks::xyplorer::{self, XY_MAX_EXTRAS};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

/// Counts the bytes this thread holds, and the most it has held, so a test can say what a piece of code needs at once.
struct Peak;

thread_local! {
    static HELD: Cell<usize> = const { Cell::new(0) };
    static MOST: Cell<usize> = const { Cell::new(0) };
}

/// Adds `grown` bytes to what this thread holds and takes away `shrunk`.
fn count(grown: usize, shrunk: usize) {
    let _ = HELD.try_with(|held| {
        held.set(held.get().saturating_add(grown).saturating_sub(shrunk));
        let _ = MOST.try_with(|most| most.set(most.get().max(held.get())));
    });
}

// SAFETY: every call goes straight to the system allocator, which upholds the contract; the counters are plain
// thread-local cells that never allocate.
unsafe impl GlobalAlloc for Peak {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: as above.
        let block = unsafe { System.alloc(layout) };
        if !block.is_null() {
            count(layout.size(), 0);
        }
        block
    }

    unsafe fn dealloc(&self, block: *mut u8, layout: Layout) {
        // SAFETY: as above.
        unsafe { System.dealloc(block, layout) };
        count(0, layout.size());
    }
}

#[global_allocator]
static PEAK: Peak = Peak;

/// The most bytes this thread held at once while `read` ran, beyond what it held before.
fn peak_of<T>(read: impl FnOnce() -> T) -> usize {
    let before = HELD.with(Cell::get);
    MOST.with(|most| most.set(before));
    drop(read());
    MOST.with(Cell::get) - before
}

/// A tag list with `extras` extra fields defined and `lines` data lines that have none of them.
fn tag_dat(extras: usize, lines: usize) -> Vec<u8> {
    format!(
        "XYplorer File Tags v5\nExtra Tags:\n{}\nData:\n{}",
        "x|0\n".repeat(extras),
        "a\n".repeat(lines)
    )
    .into_bytes()
}

/// Each line of a crafted file is given only what it has, so the definitions don't multiply the lines: a file costs
/// about what its definitions alone and its lines alone do. Before, every line held a value for each definition.
#[test]
fn extra_fields_defined_dont_multiply_what_each_line_holds() {
    const LINES: usize = 20_000;
    let (alone, plain, both) = (
        tag_dat(XY_MAX_EXTRAS, 0),
        tag_dat(0, LINES),
        tag_dat(XY_MAX_EXTRAS, LINES),
    );
    assert_eq!(
        xyplorer::read(&both).map(|file| (file.extras.len(), file.items.len())),
        Ok((XY_MAX_EXTRAS, LINES))
    );
    let definitions = peak_of(|| xyplorer::read(&alone));
    let lines = peak_of(|| xyplorer::read(&plain));
    let together = peak_of(|| xyplorer::read(&both));
    assert!(
        together <= definitions + lines,
        "{together} bytes held at once, {definitions} for the definitions alone and {lines} for the lines alone"
    );
}
