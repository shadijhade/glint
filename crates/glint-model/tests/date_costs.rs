//! What a row's dates cost. In a test binary of its own, whose global allocator counts each thread's allocations:
//! an allocator needs unsafe code, which the library forbids.

// A test panics when it fails. clippy.toml's check-private-items, there so that private unsafe functions document
// their safety, also makes missing_panics_doc ask every test function for a section saying so.
#![cfg_attr(test, allow(clippy::missing_panics_doc, reason = "a test panics when it fails"))]

use chrono::{Local, TimeZone};
use glint_model::format::{format_date, format_date_shared, format_full_date, now_ms};
use glint_model::i18n::Language;
use glint_model::num::nearest_f64;
use std::cell::Cell;

/// Counts this thread's heap allocations, so a test can say how many a piece of code makes.
struct Counting;

thread_local! {
    static ALLOCATIONS: Cell<u64> = const { Cell::new(0) };
}

// SAFETY: every call goes straight to the system allocator, which upholds the contract; the counter is a
// plain thread-local cell that never allocates.
unsafe impl std::alloc::GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: std::alloc::Layout) -> *mut u8 {
        let _ = ALLOCATIONS.try_with(|n| n.set(n.get() + 1));
        // SAFETY: as above.
        unsafe { std::alloc::System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: std::alloc::Layout) {
        // SAFETY: as above.
        unsafe { std::alloc::System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static COUNTING: Counting = Counting;

fn allocations() -> u64 {
    ALLOCATIONS.with(Cell::get)
}

fn local_ms(year: i32, month: u32, day: u32, hour: u32, minute: u32) -> i64 {
    Local
        .with_ymd_and_hms(year, month, day, hour, minute, 0)
        .single()
        .map(|d| d.timestamp_millis())
        .expect("the test time exists in the local zone")
}

/// Cost of the dates of one visible row on every frame, a short date for the cell and a full one for its
/// tooltip. Before, both were built for every row. Now only the short one is.
/// Run with --ignored --nocapture, in release.
#[test]
#[ignore = "a timing measurement: run it with --ignored in release"]
fn dates_cost_little() {
    const ROWS: i64 = 60;
    const FRAMES: i64 = 20_000;
    let base = local_ms(2026, 3, 1, 9, 0);
    let dates: Vec<i64> = (0..ROWS).map(|i| base + i * 7_919_000).collect();
    let language = Language::En;
    // The list's per-frame clock: read once a frame, not once a row.
    let now = now_ms();
    let measure = |per_row: &dyn Fn(i64) -> usize| {
        for &ms in &dates {
            per_row(ms);
        }
        let allocated = allocations();
        let started = std::time::Instant::now();
        let mut length = 0;
        for _ in 0..FRAMES {
            for &ms in &dates {
                length += per_row(ms);
            }
        }
        let rows = nearest_f64(FRAMES * ROWS);
        (
            nearest_f64(started.elapsed().as_nanos()) / rows,
            nearest_f64(allocations() - allocated) / rows,
            length,
        )
    };
    // Before: the short and the full date as Strings, a lock and a clock read for each of them.
    let (then_ns, then_allocs, then_length) =
        measure(&|ms| format_date(ms, None, language).len() + format_full_date(ms).len());
    // Now: the short date shared with the cache (the full one is made when its tooltip is shown).
    let (ns, allocs, length) = measure(&|ms| format_date_shared(ms, now, language).len());
    assert!(then_length > length && length > 0);
    println!("a row's dates: {ns:.0} ns, {allocs:.1} allocations now; {then_ns:.0} ns, {then_allocs:.1} before");
}
