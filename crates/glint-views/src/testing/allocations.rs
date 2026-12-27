//! Counts the allocations each thread makes, in this crate's own tests: for work that must not allocate at every frame,
//! key or row. The heap that counts them wipes what passwords were in, as Glint's own does.

use glint_win::memory::WipingHeap;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

/// The system's allocator, counting.
struct Counting;

thread_local! {
    static ALLOCATIONS: Cell<u64> = const { Cell::new(0) };
}

// SAFETY: every call goes straight to the system allocator, which upholds the contract; the counter is a plain
// thread-local cell that never allocates.
#[expect(unsafe_code, reason = "a global allocator implements GlobalAlloc, an unsafe trait")]
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // At the thread's end the counter is gone before the last allocations.
        let _ = ALLOCATIONS.try_with(|n| n.set(n.get() + 1));
        // SAFETY: as above.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: as above.
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static COUNTING: WipingHeap<Counting> = WipingHeap(Counting);

/// How many allocations `work` makes on this thread, and what it gives.
pub fn allocations_of<T>(work: impl FnOnce() -> T) -> (u64, T) {
    let before = ALLOCATIONS.with(Cell::get);
    let given = work();
    (ALLOCATIONS.with(Cell::get) - before, given)
}
