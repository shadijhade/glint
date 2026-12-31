//! Memory that keeps nothing of a secret: pages of their own, which Windows leaves out of the pagefile, the program's
//! heap, which wipes what it takes back while a secret is being used, and the stack, which is wiped after that.

use crate::error::CallError;
use std::alloc::{GlobalAlloc, Layout, System};
use std::mem::MaybeUninit;
use std::ops::{Deref, DerefMut};
use std::ptr::NonNull;
use std::sync::atomic::{AtomicUsize, Ordering, compiler_fence};
use windows::Win32::System::Memory::{
    MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_READWRITE, VirtualAlloc, VirtualFree, VirtualLock, VirtualUnlock,
};

#[cfg(any(test, feature = "test-support"))]
pub mod testing;

/// Zeros the `len` bytes at `start`, in writes that the compiler keeps although nothing reads the bytes afterwards.
///
/// # Safety
///
/// `start` must be valid for writes of `len` bytes, which nothing else reads or writes meanwhile.
unsafe fn wipe(start: *mut u8, len: usize) {
    // SAFETY: the bytes are this function's alone by its contract, and `MaybeUninit` takes whatever is in them.
    let bytes = unsafe { std::slice::from_raw_parts_mut(start.cast::<MaybeUninit<u8>>(), len) };
    // SAFETY: any eight bytes are a `MaybeUninit<u64>`.
    let (head, words, tail) = unsafe { bytes.align_to_mut::<MaybeUninit<u64>>() };
    for word in words {
        // SAFETY: an exclusive reference, which is valid for the write.
        unsafe { std::ptr::write_volatile(word, MaybeUninit::zeroed()) };
    }
    for byte in head.iter_mut().chain(tail) {
        // SAFETY: as above.
        unsafe { std::ptr::write_volatile(byte, MaybeUninit::zeroed()) };
    }
    compiler_fence(Ordering::SeqCst);
}

/// Zeros the part of this thread's stack that the calls made before this one had: what they kept of a secret in their
/// variables is still there when they are done, until other calls happen to write over it. That is all of the stack from
/// here down to the lowest page it has ever grown to: a window that draws views in views goes megabytes deep.
pub fn wipe_stack() {
    // SAFETY: what is below the stack pointer belongs to no call, as Windows has no red zone, and code that isn't
    // `nostack` may write there, as a call would. The pages down to `StackLimit`, which every thread's information block
    // (`NT_TIB`) has at 0x10, are the ones that the stack has grown to, and are this thread's alone.
    unsafe {
        std::arch::asm!(
            "mov rdi, gs:[0x10]",
            "mov rcx, rsp",
            "sub rcx, rdi",
            "shr rcx, 3",
            "xor eax, eax",
            "rep stosq",
            out("rdi") _,
            out("rcx") _,
            out("rax") _,
        );
    }
}

/// Memory in pages of its own, zeros at first and wiped when it is let go. Windows doesn't write it to the pagefile
/// while it lives, unless this process has as many pages locked as Windows lets it lock.
pub(crate) struct Pages {
    start: NonNull<u8>,
    len: usize,
}

// SAFETY: the pages are this value's alone, and no thread's.
unsafe impl Send for Pages {}
// SAFETY: a shared reference to it only reads the pages.
unsafe impl Sync for Pages {}

impl Pages {
    /// `len` bytes.
    ///
    /// # Errors
    ///
    /// When Windows has no memory for them, or `len` is zero.
    pub(crate) fn new(len: usize) -> Result<Self, CallError> {
        // SAFETY: Windows chooses the address of the new pages.
        let start = unsafe { VirtualAlloc(None, len, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE) };
        let start = NonNull::new(start.cast::<u8>()).ok_or_else(|| CallError::last("VirtualAlloc"))?;
        // Pages that Windows doesn't lock are used all the same: they are wiped like any others.
        // SAFETY: the pages were just allocated, and are `len` bytes long.
        let _ = unsafe { VirtualLock(start.as_ptr().cast(), len) };
        Ok(Self { start, len })
    }
}

impl Deref for Pages {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        // SAFETY: the pages are `len` bytes that Windows zeroed, and live as long as `self`, which the slice borrows.
        unsafe { std::slice::from_raw_parts(self.start.as_ptr(), self.len) }
    }
}

impl DerefMut for Pages {
    fn deref_mut(&mut self) -> &mut [u8] {
        // SAFETY: as in `deref`, and the slice borrows `self` for itself alone.
        unsafe { std::slice::from_raw_parts_mut(self.start.as_ptr(), self.len) }
    }
}

impl Drop for Pages {
    fn drop(&mut self) {
        // SAFETY: the pages are `len` bytes that nothing borrows any more.
        unsafe { wipe(self.start.as_ptr(), self.len) };
        // Wiped before they are unlocked, so that what Windows may write to the pagefile from here on is zeros.
        // SAFETY: the pages are still allocated. The call only fails for pages that were never locked.
        let _ = unsafe { VirtualUnlock(self.start.as_ptr().cast(), self.len) };
        // SAFETY: `new` allocated the pages at this address, and they are freed once, here.
        let _ = unsafe { VirtualFree(self.start.as_ptr().cast(), 0, MEM_RELEASE) };
    }
}

/// How many [`Wiping`]s there are.
static WIPING: AtomicUsize = AtomicUsize::new(0);

/// While there is one, the program's heap wipes what it takes back, if that is a [`WipingHeap`]: what copies a secret on
/// the way to its use, such as a text box or a library, leaves nothing of it behind.
#[derive(Debug)]
#[must_use = "the heap wipes only while there is one"]
pub struct Wiping(());

impl Wiping {
    /// Has the heap wipe what it takes back from now on.
    pub fn start() -> Self {
        WIPING.fetch_add(1, Ordering::SeqCst);
        Self(())
    }
}

impl Drop for Wiping {
    fn drop(&mut self) {
        WIPING.fetch_sub(1, Ordering::SeqCst);
    }
}

/// The most bytes a block may have to be wiped. A copy of a secret is far smaller, and wiping the megabytes that a
/// decompressor takes would have Windows find memory for the part of them it never used.
const MOST_WIPED: usize = 64 << 10;

/// A heap that wipes a block before it takes it back while there is a [`Wiping`], also the block that one has grown or
/// shrunk out of. A program has it as its `#[global_allocator]`.
#[derive(Debug)]
pub struct WipingHeap<A = System>(pub A);

/// Whether a block of `size` bytes is wiped before the heap takes it back.
fn is_wiped(size: usize) -> bool {
    WIPING.load(Ordering::Relaxed) > 0 && size <= MOST_WIPED
}

// SAFETY: every call goes on to the heap inside as it came, which upholds the contract. The bytes of a block that is
// given back are written to before that, while they are still the caller's, and one that changes its size while blocks
// are wiped is moved into a new one, as `GlobalAlloc::realloc` does by itself.
unsafe impl<A: GlobalAlloc> GlobalAlloc for WipingHeap<A> {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: the caller's side of the contract is the one the heap inside asks for.
        unsafe { self.0.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        // SAFETY: as in `alloc`.
        unsafe { self.0.alloc_zeroed(layout) }
    }

    // Not inlined: LLVM put a copy of it, `wipe`'s loops and all, into 89,000 of the places that free memory, which
    // made Glint.exe 24 MB larger and no faster.
    #[inline(never)]
    unsafe fn dealloc(&self, block: *mut u8, layout: Layout) {
        if is_wiped(layout.size()) {
            // SAFETY: the block has this size, and is the caller's alone until it is given back.
            unsafe { wipe(block, layout.size()) };
        }
        // SAFETY: as in `alloc`.
        unsafe { self.0.dealloc(block, layout) };
    }

    unsafe fn realloc(&self, block: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        if !is_wiped(layout.size()) {
            // SAFETY: as in `alloc`.
            return unsafe { self.0.realloc(block, layout, new_size) };
        }
        // SAFETY: the caller answers for the new size, which isn't zero or more than a layout can have, and the
        // alignment is one of a layout already.
        let new_layout = unsafe { Layout::from_size_align_unchecked(new_size, layout.align()) };
        // SAFETY: the new layout's size isn't zero.
        let moved = unsafe { self.alloc(new_layout) };
        if !moved.is_null() {
            // SAFETY: two blocks that don't overlap, each at least as long as what is copied.
            unsafe { std::ptr::copy_nonoverlapping(block, moved, layout.size().min(new_size)) };
            // SAFETY: the old block, with the layout it was made with, which nobody uses from here on.
            unsafe { self.dealloc(block, layout) };
        }
        moved
    }
}

#[cfg(test)]
mod tests {
    use super::testing::{MadeUp, Trace, leave_on_the_stack};
    use super::*;
    use std::cell::Cell;

    thread_local! {
        /// How many bytes that weren't zero the block given back last had.
        static LEFT: Cell<Option<usize>> = const { Cell::new(None) };
    }

    /// The system's heap, which looks at what is in the blocks given back to it.
    struct Looking;

    // SAFETY: every call goes straight to the system's heap, which upholds the contract. The bytes of a block given
    // back are read before that.
    unsafe impl GlobalAlloc for Looking {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            // SAFETY: as above.
            unsafe { System.alloc(layout) }
        }

        unsafe fn dealloc(&self, block: *mut u8, layout: Layout) {
            // SAFETY: the tests write to all of a block before they give it back.
            let bytes = unsafe { std::slice::from_raw_parts(block, layout.size()) };
            LEFT.set(Some(bytes.iter().filter(|byte| **byte != 0).count()));
            // SAFETY: as above.
            unsafe { System.dealloc(block, layout) };
        }
    }

    const HEAP: WipingHeap<Looking> = WipingHeap(Looking);

    /// A block of `size` bytes, none of them zero, and its layout.
    fn filled(size: usize) -> (*mut u8, Layout) {
        let layout = Layout::from_size_align(size, 8).unwrap();
        // SAFETY: the size isn't zero.
        let block = unsafe { HEAP.alloc_zeroed(layout) };
        assert!(!block.is_null());
        // SAFETY: the block was just made, with this size.
        unsafe { block.write_bytes(7, size) };
        (block, layout)
    }

    /// How many bytes of a block of `size` bytes are left in it when the heap inside takes it back.
    fn left_of(size: usize) -> Option<usize> {
        let (block, layout) = filled(size);
        // SAFETY: the block was made with this layout.
        unsafe { HEAP.dealloc(block, layout) };
        LEFT.take()
    }

    /// One test, since every thread of the program shares whether the heap wipes.
    #[test]
    fn the_heap_wipes_what_it_takes_back_only_while_it_is_asked_to() {
        assert_eq!(left_of(100), Some(100), "nobody asked yet");
        let first = Wiping::start();
        let second = Wiping::start();
        for size in [1, 7, 8, 9, 100, 4099, MOST_WIPED] {
            assert_eq!(left_of(size), Some(0), "{size}");
        }
        assert_eq!(left_of(MOST_WIPED + 1), Some(MOST_WIPED + 1), "too big for a secret");

        // A block that changes its size takes what is in it along, and leaves nothing where it was.
        for new_size in [40, 100, 400] {
            let (block, layout) = filled(100);
            // SAFETY: the block was made with this layout, and the new size isn't zero.
            let moved = unsafe { HEAP.realloc(block, layout, new_size) };
            assert_eq!(LEFT.take(), Some(0), "{new_size}");
            // SAFETY: what was in the old block is at the start of the new one.
            let kept = unsafe { std::slice::from_raw_parts(moved, new_size.min(100)) };
            assert!(kept.iter().all(|byte| *byte == 7), "{new_size}");
            // SAFETY: the block has the new size now, and is given to the system's heap, which made it.
            unsafe { System.dealloc(moved, Layout::from_size_align(new_size, 8).unwrap()) };
        }

        drop(first);
        assert_eq!(left_of(100), Some(0), "another one is still there");
        drop(second);
        assert_eq!(left_of(100), Some(100), "nobody asks any more");
    }

    #[test]
    fn the_stack_is_wiped_however_deep_it_was_used() {
        let deep = std::thread::Builder::new().stack_size(8 << 20).spawn(|| {
            let made_up = MadeUp::new(1);
            let [trace, _] = Trace::of_text(&made_up);
            leave_on_the_stack(&made_up, 5 << 20);
            assert!(trace.count() > 1000, "in the variables of calls that are done");
            wipe_stack();
            assert_eq!(trace.count(), 1, "only where it was made up");
        });
        deep.unwrap().join().unwrap();
    }

    #[test]
    fn pages_are_zeros_that_can_be_written_to() {
        let mut pages = Pages::new(5000).unwrap();
        assert_eq!(pages.len(), 5000);
        assert!(pages.iter().all(|byte| *byte == 0));
        pages.fill(7);
        assert!(pages.iter().all(|byte| *byte == 7));
        // SAFETY: the pages are 5000 bytes long, and this test's alone.
        unsafe { wipe(pages.start.as_ptr(), 5000) };
        assert!(pages.iter().all(|byte| *byte == 0));
    }
}
