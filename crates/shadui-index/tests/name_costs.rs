//! What reading a $`FILE_NAME` value costs the heap. This is a test binary of its own, whose global allocator
//! counts each thread's allocations, because an allocator needs unsafe code and the library forbids it.

// A test panics when it fails. clippy.toml's check-private-items, there so that private unsafe functions document
// their safety, also makes missing_panics_doc ask every test function for a section saying so.
#![cfg_attr(test, allow(clippy::missing_panics_doc, reason = "a test panics when it fails"))]

use shadui_index::record::{NAMESPACE_DOS, NAMESPACE_WIN32, file_name};
use std::cell::Cell;

/// Counts this thread's heap allocations, so a test can say a path allocates nothing.
struct Counting;

thread_local! {
    static ALLOCATIONS: Cell<usize> = const { Cell::new(0) };
}

// SAFETY: every call is forwarded unchanged to the system allocator; only a thread-local counter is added.
unsafe impl std::alloc::GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: std::alloc::Layout) -> *mut u8 {
        // A thread whose locals are already gone has nothing left to count.
        let _ = ALLOCATIONS.try_with(|n| n.set(n.get() + 1));
        // SAFETY: the caller's side of `GlobalAlloc::alloc` is the one `System.alloc` asks, passed on as it is.
        unsafe { std::alloc::System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: std::alloc::Layout) {
        // SAFETY: the caller's side of `GlobalAlloc::dealloc` is the one `System.dealloc` asks, and `ptr` came from
        // `System.alloc` above.
        unsafe { std::alloc::System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static COUNTING: Counting = Counting;

/// What `work` returns, and how many heap allocations this thread made while it ran.
fn allocations_during<T>(work: impl FnOnce() -> T) -> (T, usize) {
    let before = ALLOCATIONS.with(Cell::get);
    let result = work();
    (result, ALLOCATIONS.with(Cell::get) - before)
}

/// A $`FILE_NAME` value that names `name` in the root folder, in `namespace`.
fn name_value(namespace: u8, name: &str) -> Vec<u8> {
    let units: Vec<u16> = name.encode_utf16().collect();
    let mut value = vec![0u8; 0x42 + 2 * units.len()];
    value[0..8].copy_from_slice(&(0x5u64 | (5 << 48)).to_le_bytes());
    value[0x40] = u8::try_from(units.len()).expect("a test name has at most 255 UTF-16 units");
    value[0x41] = namespace;
    for (i, u) in units.iter().enumerate() {
        value[0x42 + 2 * i..0x44 + 2 * i].copy_from_slice(&u.to_le_bytes());
    }
    value
}

#[test]
fn a_dos_alias_is_skipped_without_touching_the_heap() {
    let alias = name_value(NAMESPACE_DOS, "LONGFI~1.TXT");
    assert_eq!(allocations_during(|| file_name(&alias)), (None, 0));
    // Even one whose length byte lies about the value is dropped first, not read.
    let mut lying = alias.clone();
    lying[0x40] = 255;
    assert_eq!(allocations_during(|| file_name(&lying)), (None, 0));
    // A kept name costs only its own String.
    let long = name_value(NAMESPACE_WIN32, "Long file name.txt");
    let (kept, allocations) = allocations_during(|| file_name(&long));
    assert_eq!(kept.unwrap().name, "Long file name.txt");
    assert_eq!(allocations, 1);
}
