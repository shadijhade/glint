//! COM apartments, cancelling calls, strings COM allocates, and values kept to the thread of an apartment-threaded
//! object.

use crate::error::{CallError, Named};
use std::cell::Cell;
use std::ffi::OsString;
use std::io;
use std::marker::PhantomData;
use std::mem::ManuallyDrop;
use std::os::windows::ffi::OsStringExt;
use std::sync::Once;
use std::sync::atomic::{AtomicU64, Ordering};
use windows::Win32::Foundation::RPC_E_WRONG_THREAD;
use windows::Win32::System::Com::{
    COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoCancelCall, CoEnableCallCancellation, CoInitializeEx,
    CoTaskMemFree, CoUninitialize, IStream,
};
use windows::Win32::System::Ole::OleInitialize;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::core::PWSTR;

/// Lets the calling thread use COM in the process's multithreaded apartment.
///
/// The apartment is made the first time and kept for the rest of the run (`CoIncrementMTAUsage`), so a thread that
/// never joins an apartment of its own uses it as the implicit MTA. A thread already in a single-threaded apartment
/// stays in it.
pub fn mta() {
    // The process has one MTA, so one call makes it for every thread.
    static MADE: Once = Once::new();
    MADE.call_once(|| {
        // It fails only when COM can't start at all, and then every COM call says so itself.
        let _ = windows::core::init_mta();
    });
}

/// Puts the calling thread in a single-threaded apartment for the rest of its life, or leaves it in the apartment it
/// is in. For a thread that runs windows, such as a UI thread.
pub fn sta() {
    // SAFETY: no pointers. A thread in an apartment already fails or only counts it again, and nothing balances
    // the call, so the thread stays in its apartment until it ends.
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
}

/// Puts the calling thread in a single-threaded apartment with OLE's clipboard and drag and drop, for the rest of its
/// life. For a thread that runs what other programs add to the shell, which may copy or drag.
///
/// # Errors
///
/// When the thread is in the multithreaded apartment, or OLE can't start.
pub fn ole() -> Result<(), CallError> {
    // SAFETY: no pointer is passed. Nothing balances the call, so the thread stays in its apartment until it ends.
    unsafe { OleInitialize(None) }.named("OleInitialize")
}

/// Cancels, from any thread, the COM call that the thread which made it is waiting on.
#[derive(Clone, Copy, Debug)]
pub struct CallCanceller {
    thread: u32,
}

impl CallCanceller {
    /// Lets other threads cancel the COM calls the calling thread makes, for the rest of its life.
    ///
    /// # Errors
    ///
    /// When COM won't allow it, as on a thread in no apartment.
    pub fn enable() -> Result<Self, CallError> {
        // SAFETY: no arguments. Nothing balances the call, so cancelling stays allowed until the thread ends.
        unsafe { CoEnableCallCancellation(None) }.named("CoEnableCallCancellation")?;
        Ok(Self { thread: this_thread() })
    }

    /// Cancels the call the thread is waiting on, which then fails with `RPC_E_CALL_CANCELED`.
    ///
    /// # Errors
    ///
    /// When the thread is waiting on no call.
    pub fn cancel(self) -> Result<(), CallError> {
        // SAFETY: numbers only. A timeout of 0 doesn't wait for the call to end.
        unsafe { CoCancelCall(self.thread, 0) }.named("CoCancelCall")
    }
}

/// The calling thread's single-threaded apartment, which the thread stays in until this is dropped.
///
/// Entering the apartment a thread is already in only counts it again. Every COM object made in the apartment must be
/// released before this is dropped, so declare it before them.
#[derive(Debug)]
pub struct Sta(PhantomData<*const ()>);

impl Sta {
    /// Puts the calling thread in a single-threaded apartment, or counts it again in the one it is in.
    ///
    /// # Errors
    ///
    /// When the thread is in the multithreaded apartment, or COM can't start.
    pub fn enter() -> Result<Self, CallError> {
        // SAFETY: no pointers. A success is balanced by `CoUninitialize` when the value is dropped, which happens on
        // this thread because the value isn't `Send`.
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) }
            .ok()
            .named("CoInitializeEx")?;
        Ok(Self(PhantomData))
    }

    /// Runs `work` with the calling thread in a single-threaded apartment, which it leaves before this returns, unless
    /// it was in that apartment before.
    ///
    /// Windows' error may hold a COM object of the apartment (`IErrorInfo`), which mustn't be used or released
    /// after the thread left it, so an error comes back with its code and call only.
    ///
    /// # Errors
    ///
    /// When the thread can't enter the apartment, or `work` fails.
    pub(crate) fn run<T>(work: impl FnOnce() -> Result<T, CallError>) -> Result<T, CallError> {
        let _apartment = Self::enter()?;
        work().or_else(|error| Err(windows::core::Error::from_hresult(error.code())).named(error.call()))
    }
}

impl Drop for Sta {
    fn drop(&mut self) {
        // SAFETY: balances the `CoInitializeEx` of `enter`, on the same thread.
        unsafe { CoUninitialize() };
    }
}

/// Reads from `stream` into `buf`, as [`std::io::Read::read`] says.
///
/// # Errors
///
/// When what is behind the stream can't be read.
pub(crate) fn read_stream(stream: &IStream, buf: &mut [u8]) -> io::Result<usize> {
    let (most, mut read) = (u32::try_from(buf.len()).unwrap_or(u32::MAX), 0);
    // SAFETY: a method of a live stream, given room for at least `most` bytes and a number to say how many it wrote.
    let done = unsafe { stream.Read(buf.as_mut_ptr().cast(), most, Some(&raw mut read)) };
    done.ok()?;
    Ok(read.min(most) as usize)
}

/// A string that COM allocated with `CoTaskMemAlloc`, freed when dropped.
pub(crate) struct CoTaskString(PWSTR);

impl CoTaskString {
    /// Takes `text` over.
    ///
    /// # Safety
    ///
    /// `text` must be null, or a string ending in a zero that `CoTaskMemAlloc` allocated and nothing else frees.
    pub(crate) unsafe fn new(text: PWSTR) -> Self {
        Self(text)
    }

    /// The string, without its closing zero. Empty for a null string.
    pub(crate) fn to_os_string(&self) -> OsString {
        if self.0.is_null() {
            return OsString::new();
        }
        // SAFETY: a string ending in a zero (see `new`), alive while `self` is.
        OsString::from_wide(unsafe { self.0.as_wide() })
    }
}

impl Drop for CoTaskString {
    fn drop(&mut self) {
        // SAFETY: the string came from `CoTaskMemAlloc` (see `new`) and is freed once, here. Freeing null does nothing.
        unsafe { CoTaskMemFree(Some(self.0.0.cast_const().cast())) };
    }
}

/// A value only the thread that made it can reach.
///
/// windows-rs requires every COM object it implements to be `Send + Sync`. Windows calls an apartment-threaded object,
/// such as a drop target or a shell window, only on the thread that made it, and what such an object keeps (interface
/// pointers, cells, a window handle) mustn't cross threads. Here any other thread gets an error, and a value dropped on
/// another thread is left as it is rather than released there.
pub struct OnThread<T> {
    /// The thread that made it.
    thread: ThreadNumber,
    value: ManuallyDrop<T>,
}

// Only the thread: the value is used on that thread alone.
impl<T> std::fmt::Debug for OnThread<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OnThread")
            .field("thread", &self.thread)
            .finish_non_exhaustive()
    }
}

impl<T> OnThread<T> {
    /// Keeps `value` for the current thread.
    pub fn new(value: T) -> Self {
        Self {
            thread: ThreadNumber::current(),
            value: ManuallyDrop::new(value),
        }
    }

    /// The value, on the thread that made it.
    ///
    /// # Errors
    ///
    /// `RPC_E_WRONG_THREAD` on any other thread: what COM itself says when an object is called from the wrong thread.
    pub fn get(&self) -> windows::core::Result<&T> {
        if ThreadNumber::current() == self.thread {
            Ok(&self.value)
        } else {
            Err(RPC_E_WRONG_THREAD.into())
        }
    }
}

impl<T> Drop for OnThread<T> {
    fn drop(&mut self) {
        if ThreadNumber::current() == self.thread {
            // SAFETY: dropped once, here, on the thread the value belongs to; `value` isn't used again.
            unsafe { ManuallyDrop::drop(&mut self.value) };
        }
    }
}

// SAFETY: the value is reached (`get`) and dropped only on the thread that made it, whose number no other thread of the
// run has. On any other thread an `OnThread` is a number and bytes nothing reads, so moving it there is sound whatever
// `T` is.
unsafe impl<T> Send for OnThread<T> {}

// SAFETY: a shared `OnThread` gives out `&T` only on the thread that made it (see `get`), so no two threads ever hold
// a `&T` at the same time.
unsafe impl<T> Sync for OnThread<T> {}

/// A number that no other thread of the run has, unlike Windows' id, which a new thread gets once its thread has ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ThreadNumber(u64);

impl ThreadNumber {
    /// The calling thread's, which can be read until the thread ends. `std::thread::current` panics once the thread's
    /// locals are torn down, and Windows may release a COM object for the last time after that.
    fn current() -> Self {
        // Process-wide, so that each thread takes a number no other thread has.
        static NEXT: AtomicU64 = AtomicU64::new(1);
        thread_local! {
            // A `const` thread local of a type without drop glue is never torn down, so it can be read until the
            // thread ends. Zero until the thread first asks.
            static NUMBER: Cell<u64> = const { Cell::new(0) };
        }
        match NUMBER.get() {
            0 => {
                let number = NEXT.fetch_add(1, Ordering::Relaxed);
                NUMBER.set(number);
                Self(number)
            }
            number => Self(number),
        }
    }
}

/// The Windows id of the calling thread.
pub(crate) fn this_thread() -> u32 {
    // SAFETY: no arguments, nothing to uphold.
    unsafe { GetCurrentThreadId() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::rc::Rc;
    use std::sync::atomic::AtomicUsize;
    use std::sync::{Arc, Mutex};
    use windows::Win32::Foundation::{E_FAIL, RPC_E_CHANGED_MODE};
    use windows::Win32::System::Com::{
        APTTYPE, APTTYPE_MAINSTA, APTTYPE_MTA, APTTYPE_STA, APTTYPEQUALIFIER, COINIT_MULTITHREADED, CoGetApartmentType,
        CoTaskMemAlloc,
    };

    #[test]
    fn a_thread_that_joined_nothing_is_in_the_implicit_mta() {
        mta();
        let kind = std::thread::spawn(apartment).join().expect("the thread finishes");
        assert_eq!(kind, Some(APTTYPE_MTA));
    }

    /// The calling thread's apartment, or `None` when it is in none.
    fn apartment() -> Option<APTTYPE> {
        let (mut kind, mut qualifier) = (APTTYPE::default(), APTTYPEQUALIFIER::default());
        // SAFETY: two locals the call writes.
        unsafe { CoGetApartmentType(&raw mut kind, &raw mut qualifier) }
            .ok()
            .map(|()| kind)
    }

    /// Whether the calling thread is in a single-threaded apartment. The first thread in the process to enter one is
    /// in the main one.
    fn single_threaded() -> bool {
        matches!(apartment(), Some(APTTYPE_STA | APTTYPE_MAINSTA))
    }

    #[test]
    fn a_thread_stays_in_its_apartment_until_the_last_entry_is_dropped() {
        std::thread::spawn(|| {
            let first = Sta::enter().expect("a new thread enters an apartment");
            let second = Sta::enter().expect("entering again only counts it");
            assert!(single_threaded());
            drop(second);
            assert!(single_threaded());
            drop(first);
            assert!(!single_threaded());
        })
        .join()
        .expect("the thread finishes");
    }

    #[test]
    fn a_thread_in_the_multithreaded_apartment_cant_enter_one_of_its_own() {
        std::thread::spawn(|| {
            // SAFETY: no pointers; balanced below.
            unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
                .ok()
                .expect("the thread joins the MTA");
            let refused = Sta::enter().map(drop).map_err(|e| e.code());
            // SAFETY: balances the CoInitializeEx above.
            unsafe { CoUninitialize() };
            assert_eq!(refused, Err(RPC_E_CHANGED_MODE));
        })
        .join()
        .expect("the thread finishes");
    }

    #[test]
    fn a_thread_joins_a_single_threaded_apartment_for_good_unless_it_is_in_another() {
        std::thread::spawn(|| {
            sta();
            sta();
            assert!(single_threaded());
        })
        .join()
        .expect("the thread finishes");
        std::thread::spawn(|| {
            // SAFETY: no pointers; balanced below.
            unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
                .ok()
                .expect("the thread joins the MTA");
            sta();
            let kind = apartment();
            // SAFETY: balances the CoInitializeEx above.
            unsafe { CoUninitialize() };
            assert_eq!(kind, Some(APTTYPE_MTA));
        })
        .join()
        .expect("the thread finishes");
    }

    #[test]
    fn work_runs_in_an_apartment_the_thread_leaves_after_it() {
        std::thread::spawn(|| {
            let inside = Sta::run(|| Ok(single_threaded())).expect("a new thread enters an apartment");
            assert!(inside);
            assert!(!single_threaded());
        })
        .join()
        .expect("the thread finishes");
    }

    #[test]
    fn an_error_leaves_the_apartment_without_its_com_object() {
        let failed = Sta::run(|| -> Result<(), CallError> {
            let error = windows::core::Error::new(E_FAIL, "a description");
            assert!(
                !error.as_ptr().is_null(),
                "Windows keeps the description in a COM object"
            );
            Err(error).named("Test")
        })
        .expect_err("the work failed");
        assert_eq!((failed.call(), failed.code()), ("Test", E_FAIL));
        let source = std::error::Error::source(&failed)
            .and_then(|source| source.downcast_ref::<windows::core::Error>())
            .expect("Windows' error is the source");
        assert!(source.as_ptr().is_null());
    }

    #[test]
    fn a_thread_waiting_on_no_call_has_none_to_cancel() {
        std::thread::spawn(|| {
            let _apartment = Sta::enter().expect("a new thread enters an apartment");
            let canceller = CallCanceller::enable().expect("a thread in an apartment allows cancelling");
            assert!(canceller.cancel().is_err());
        })
        .join()
        .expect("the thread finishes");
    }

    #[test]
    fn a_string_from_com_is_read_whole_and_freed() {
        let units = [0x0043_u16, 0x003A, 0xD800, 0x0078, 0];
        // SAFETY: allocates room for `units`, which is copied in whole before the string is handed over.
        let text = unsafe {
            let memory = CoTaskMemAlloc(size_of_val(&units)).cast::<u16>();
            assert!(!memory.is_null(), "COM allocates a few bytes");
            std::ptr::copy_nonoverlapping(units.as_ptr(), memory, units.len());
            CoTaskString::new(PWSTR(memory))
        };
        assert_eq!(text.to_os_string(), OsString::from_wide(&units[..4]));
        // SAFETY: null is allowed.
        let none = unsafe { CoTaskString::new(PWSTR::null()) };
        assert_eq!(none.to_os_string(), OsString::new());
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

    /// Counts the times it is dropped.
    struct Counted(Arc<AtomicUsize>);

    impl Drop for Counted {
        fn drop(&mut self) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }

    #[test]
    fn a_later_thread_with_the_id_of_an_ended_maker_neither_reaches_nor_drops_its_value() {
        let drops = Arc::new(AtomicUsize::new(0));
        // Values made on threads that have ended, by the ids of those threads. Windows gives such an id to a new thread
        // once nothing holds the old one open, which `join` sees to, though only after thousands of other threads were
        // made. Another process may take an id, so there are several.
        let kept: HashMap<u32, OnThread<Counted>> = (0..64)
            .map(|_| {
                let counted = Counted(Arc::clone(&drops));
                std::thread::spawn(move || (this_thread(), OnThread::new(counted)))
                    .join()
                    .expect("the maker finishes")
            })
            .collect();
        let kept = Arc::new(Mutex::new(kept));
        let reached = (0..100_000).find_map(|_| {
            let kept = Arc::clone(&kept);
            std::thread::spawn(move || {
                let value = kept
                    .lock()
                    .expect("no thread panics holding it")
                    .remove(&this_thread())?;
                // Dropped here, on the thread with the maker's id.
                Some(value.get().is_ok())
            })
            .join()
            .expect("the thread finishes")
        });
        assert_eq!(
            reached,
            Some(false),
            "a thread with an ended maker's id can't reach the value"
        );
        assert_eq!(drops.load(Ordering::SeqCst), 0, "nor drop it");
    }

    #[test]
    fn a_value_kept_in_a_thread_local_is_dropped_when_the_thread_ends() {
        thread_local! {
            static KEPT: RefCell<Option<OnThread<Counted>>> = const { RefCell::new(None) };
        }
        let drops = Arc::new(AtomicUsize::new(0));
        let counted = Counted(Arc::clone(&drops));
        std::thread::spawn(move || KEPT.set(Some(OnThread::new(counted))))
            .join()
            .expect("the thread finishes");
        assert_eq!(
            drops.load(Ordering::SeqCst),
            1,
            "dropped while the thread's locals were torn down"
        );
    }

    #[test]
    fn each_thread_keeps_a_number_of_its_own() {
        let here = ThreadNumber::current();
        assert_eq!(ThreadNumber::current(), here);
        let there = std::thread::spawn(ThreadNumber::current)
            .join()
            .expect("the thread finishes");
        assert_ne!(there, here);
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
