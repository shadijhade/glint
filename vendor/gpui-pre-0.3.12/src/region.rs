//! Parts of a window with a theme of their own.
//!
//! A sidebar can be dark beside light files. What is made, laid out or painted for a part runs in [`in_region`], and
//! whoever keeps the themes answers with that part's while [`region`] says it is. Views and components ask for the theme
//! as they always do and need not know.

use std::cell::Cell;

thread_local! {
    static REGION: Cell<u8> = const { Cell::new(0) };
}

/// The part of the window whose elements are being made, laid out or painted now. 0 is the window at large, and what
/// every event handler runs in.
pub fn region() -> u8 {
    REGION.get()
}

/// Runs `f` in `region`, and what was before is so again after it, also when it panics.
pub fn in_region<R>(region: u8, f: impl FnOnce() -> R) -> R {
    struct Before(u8);
    impl Drop for Before {
        fn drop(&mut self) {
            REGION.set(self.0);
        }
    }
    let _before = Before(REGION.replace(region));
    f()
}
