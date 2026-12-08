//! COM apartments, and values kept to the thread of an apartment-threaded object.

use std::mem::ManuallyDrop;
use std::sync::Once;
use windows::Win32::Foundation::RPC_E_WRONG_THREAD;
use windows::Win32::System::Threading::GetCurrentThreadId;

/// Lets the calling thread use COM in the process's multithreaded apartment.
///
/// The apartment is made the first time and kept for the rest of the run (`CoIncrementMTAUsage`), so a thread that
/// never joins an apartment of its own uses it as the implicit MTA. A thread already in a single-threaded apartment
/// stays in it.
pub fn mta() {
    static MADE: Once = Once::new();
    MADE.call_once(|| {
        // It fails only when COM can't start at all, and then every COM call says so itself.
        let _ = windows::core::init_mta();
    });
}

/// A value only the thread that made it can reach.
///
/// windows-rs requires every COM object it implements to be `Send + Sync`. Windows calls an apartment-threaded object,
/// such as a drop target or a shell window, only on the thread that made it, and what such an object keeps (interface
/// pointers, cells, a window handle) mustn't cross threads. Here any other thread gets an error, and a value dropped on
/// another thread is left as it is rather than released there.
pub struct OnThread<T> {
    /// The Windows id of the thread that made it. Windows reuses an id only after its thread has ended, and from then on
    /// the thread that has it is the only one that can reach the value.
    thread: u32,
    value: ManuallyDrop<T>,
}

impl<T> OnThread<T> {
    /// Keeps `value` for the current thread.
    pub fn new(value: T) -> Self {
        Self {
            thread: this_thread(),
            value: ManuallyDrop::new(value),
        }
    }

    /// The value, on the thread that made it.
    ///
    /// # Errors
    ///
    /// `RPC_E_WRONG_THREAD` on any other thread: what COM itself says when an object is called from the wrong thread.
    pub fn get(&self) -> windows::core::Result<&T> {
        if this_thread() == self.thread {
            Ok(&self.value)
        } else {
            Err(RPC_E_WRONG_THREAD.into())
        }
    }
}

impl<T> Drop for OnThread<T> {
    fn drop(&mut self) {
        if this_thread() == self.thread {
            // SAFETY: dropped once, here, on the thread the value belongs to; `value` isn't used again.
            unsafe { ManuallyDrop::drop(&mut self.value) };
        }
    }
}

// SAFETY: the value is reached (`get`) and dropped only on the thread that made it. On any other thread an `OnThread`
// is an id and bytes nothing reads, so moving it there is sound whatever `T` is.
unsafe impl<T> Send for OnThread<T> {}

// SAFETY: a shared `OnThread` gives out `&T` only on the thread that made it (see `get`), so no two threads ever hold
// a `&T` at the same time.
unsafe impl<T> Sync for OnThread<T> {}

/// The Windows id of the calling thread. Unlike `std::thread::current`, it works while a thread's locals are being
/// torn down, when Windows may release a COM object for the last time.
fn this_thread() -> u32 {
    // SAFETY: no arguments, nothing to uphold.
    unsafe { GetCurrentThreadId() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::rc::Rc;
    use std::sync::Arc;
    use windows::Win32::System::Com::{APTTYPE, APTTYPE_MTA, APTTYPEQUALIFIER, CoGetApartmentType};

    #[test]
    fn a_thread_that_joined_nothing_is_in_the_implicit_mta() {
        mta();
        let kind = std::thread::spawn(|| {
            let (mut kind, mut qualifier) = (APTTYPE::default(), APTTYPEQUALIFIER::default());
            // SAFETY: two locals the call writes.
            unsafe { CoGetApartmentType(&raw mut kind, &raw mut qualifier) }.map(|()| kind)
        })
        .join()
        .expect("the thread finishes");
        assert_eq!(kind.map_err(|e| e.code()), Ok(APTTYPE_MTA));
    }

    #[test]
    fn only_the_thread_that_made_it_reaches_the_value() {
        let kept = Arc::new(OnThread::new(Cell::new(7)));
        assert_eq!(kept.get().map(Cell::get), Ok(7));
        let elsewhere = Arc::clone(&kept);
        let code = std::thread::spawn(move || elsewhere.get().map(Cell::get).map_err(|e| e.code()))
            .join()
            .expect("the other thread finishes");
        assert_eq!(code, Err(RPC_E_WRONG_THREAD));
    }

    #[test]
    fn a_value_dropped_on_another_thread_is_left_alone() {
        let shared = Rc::new(());
        let kept = OnThread::new(Rc::clone(&shared));
        // The `Rc` is never touched over there: its count stays as this thread left it.
        std::thread::spawn(move || drop(kept))
            .join()
            .expect("the other thread finishes");
        assert_eq!(Rc::strong_count(&shared), 2);
        let kept = OnThread::new(Rc::clone(&shared));
        drop(kept);
        assert_eq!(Rc::strong_count(&shared), 2);
    }
}
