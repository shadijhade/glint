//! What is left of a secret in this process's memory, for the tests of the code that has one.

use super::Pages;
use std::ffi::c_void;
use std::ops::Deref;
use windows::Win32::System::Diagnostics::Debug::ReadProcessMemory;
use windows::Win32::System::Memory::{
    MEM_COMMIT, MEM_PRIVATE, MEMORY_BASIC_INFORMATION, PAGE_EXECUTE_READWRITE, PAGE_EXECUTE_WRITECOPY, PAGE_GUARD,
    PAGE_NOACCESS, PAGE_PROTECTION_FLAGS, PAGE_READWRITE, PAGE_WRITECOPY, VirtualQuery,
};
use windows::Win32::System::Threading::GetCurrentProcess;

/// A password made up as the test runs, in pages of its own: all else that is in memory of it was copied from here.
pub struct MadeUp(Pages);

impl MadeUp {
    /// One of 32 letters. `number` tells it from those of the program's other tests.
    ///
    /// # Panics
    ///
    /// When there is no memory for it.
    #[must_use]
    pub fn new(number: u8) -> Self {
        let mut letters = Pages::new(32).expect("there is memory");
        let first = std::process::id() % 26 + u32::from(number);
        for (letter, at) in letters.iter_mut().zip((first..).step_by(7)) {
            *letter = b"abcdefghijklmnopqrstuvwxyz"[at as usize % 26];
        }
        Self(letters)
    }
}

impl Deref for MadeUp {
    type Target = str;

    fn deref(&self) -> &str {
        std::str::from_utf8(&self.0).expect("they are letters")
    }
}

/// Leaves `text` in every kilobyte of this thread's stack, about `depth` bytes down: in the variables of calls that are
/// done.
#[inline(never)]
pub fn leave_on_the_stack(text: &str, depth: usize) {
    let mut variable = [0; 1024];
    for (to, from) in variable.iter_mut().zip(text.bytes()) {
        *to = from;
    }
    std::hint::black_box(&mut variable);
    if let Some(deeper) = depth.checked_sub(variable.len()) {
        leave_on_the_stack(text, deeper);
    }
    // Used until here, so every call has its own.
    std::hint::black_box(&mut variable);
}

/// The pages that a program can write to. Its statics are in some that Windows copies once it does.
const WRITABLE: PAGE_PROTECTION_FLAGS =
    PAGE_PROTECTION_FLAGS(PAGE_READWRITE.0 | PAGE_WRITECOPY.0 | PAGE_EXECUTE_READWRITE.0 | PAGE_EXECUTE_WRITECOPY.0);

/// How much of the memory is looked through at a time.
const PIECE: usize = 1 << 20;

/// Bytes to look for. Each is inverted, so that they aren't found here.
pub struct Trace(Vec<u8>);

impl Trace {
    /// These bytes, of which there is at least one.
    #[must_use]
    pub fn of(bytes: &[u8]) -> Self {
        Self(bytes.iter().map(|byte| !byte).collect())
    }

    /// The bytes of `text` in UTF-8, as Rust has it, and in UTF-16, as Windows does.
    #[must_use]
    pub fn of_text(text: &str) -> [Self; 2] {
        let wide = text.encode_utf16().flat_map(u16::to_le_bytes);
        [Self::of(text.as_bytes()), Self(wide.map(|byte| !byte).collect())]
    }

    /// How often they are in the memory that this process can write to: its heaps, its stacks, its programs' statics and
    /// other pages.
    ///
    /// # Panics
    ///
    /// When there is no memory for reading it.
    #[must_use]
    pub fn count(&self) -> usize {
        let mut piece = Pages::new(PIECE).expect("there is memory");
        let mut found = 0;
        let mut at = 0;
        while let Some(region) = region_at(at) {
            let start = region.BaseAddress.addr();
            let end = start + region.RegionSize;
            // What was read last is in `piece` itself.
            let is_piece = region.AllocationBase.addr() == piece.as_ptr().addr();
            let is_read = region.State == MEM_COMMIT
                && !region.Protect.contains(PAGE_GUARD)
                && !region.Protect.contains(PAGE_NOACCESS)
                // Pages of its own may have been written to before they were made read-only.
                && (region.Type == MEM_PRIVATE || region.Protect & WRITABLE != PAGE_PROTECTION_FLAGS(0));
            if is_read && !is_piece {
                // One piece begins with the last bytes of the one before: what is looked for may be in both.
                for from in (start..end).step_by(PIECE - self.0.len() + 1) {
                    found += self.count_in(read(from, end, &mut piece));
                }
            }
            at = end;
        }
        found
    }

    /// How often they are in `bytes`. It goes by the last of them (Horspool's way), which is fast enough unoptimised.
    fn count_in(&self, bytes: &[u8]) -> usize {
        let Some((last, before)) = self.0.split_last() else {
            return 0;
        };
        let mut steps = [self.0.len(); 256];
        for (at, byte) in before.iter().enumerate() {
            steps[usize::from(!byte)] = before.len() - at;
        }
        let mut found = 0;
        let mut at = before.len();
        while let Some(byte) = bytes.get(at) {
            if *byte == !last
                && bytes[at - before.len()..at]
                    .iter()
                    .zip(before)
                    .all(|(is, want)| *is == !want)
            {
                found += 1;
            }
            at += steps[usize::from(*byte)];
        }
        found
    }
}

/// The pages from `address` on that are alike.
fn region_at(address: usize) -> Option<MEMORY_BASIC_INFORMATION> {
    let mut region = MEMORY_BASIC_INFORMATION::default();
    let address = std::ptr::without_provenance::<c_void>(address);
    // SAFETY: Windows only asks what is at the address, and writes to a struct of the size it is told.
    let written = unsafe { VirtualQuery(Some(address), &raw mut region, size_of_val(&region)) };
    (written > 0).then_some(region)
}

/// Reads what is `from` this address on into `piece`, up to `end` or as much as there is room for: nothing when another
/// thread has let go of it meanwhile.
fn read(from: usize, end: usize, piece: &mut Pages) -> &[u8] {
    let len = piece.len().min(end - from);
    let source = std::ptr::without_provenance::<c_void>(from);
    // SAFETY: Windows checks the address it reads from, and writes no more than `len` bytes, which `piece` has room for.
    let is_read = unsafe { ReadProcessMemory(GetCurrentProcess(), source, piece.as_mut_ptr().cast(), len, None) };
    if is_read.is_ok() { &piece[..len] } else { &[] }
}
