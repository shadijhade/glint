//! Says that the memory ran out, before the process ends of it. Glint gives a plugin 1 GB, and tells the person that this
//! was too little when it finds such a line in what the process says of its errors (`glint_core`'s `plugins/running.rs`).
//! What Rust says itself isn't one.

use std::alloc::{GlobalAlloc, Layout, System};

/// The memory of the process, as [`System`] gives it.
struct Telling;

#[expect(
    unsafe_code,
    reason = "an allocator is unsafe to write, and only it knows why the process ends"
)]
// SAFETY: every call goes to `System` as it came, which keeps what `GlobalAlloc` asks for, and what it gives is given on as
// it is. Nothing here takes memory itself: what is told is a text that the program has, written without a buffer.
unsafe impl GlobalAlloc for Telling {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: whoever called this keeps what `alloc` asks for, and so does the same call.
        told(unsafe { System.alloc(layout) })
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        // SAFETY: as in `alloc`.
        told(unsafe { System.alloc_zeroed(layout) })
    }

    unsafe fn realloc(&self, held: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        // SAFETY: as in `alloc`: `held` came from `System` with this layout.
        told(unsafe { System.realloc(held, layout, size) })
    }

    unsafe fn dealloc(&self, held: *mut u8, layout: Layout) {
        // SAFETY: as in `realloc`.
        unsafe { System.dealloc(held, layout) };
    }
}

#[global_allocator]
static MEMORY: Telling = Telling;

/// `given`, and a word about it if it is nothing. Who can do without would be told of too, but Glint only looks at this
/// once the process has ended.
fn told(given: *mut u8) -> *mut u8 {
    if given.is_null() {
        use std::io::Write as _;
        let _ = std::io::stderr().write_all(b"fatal: out of memory\n");
    }
    given
}
