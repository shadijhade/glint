//! Named pipes.

use super::wide;
use windows::Win32::System::Pipes::WaitNamedPipeW;
use windows::core::PCWSTR;

/// Waits up to `limit_ms` for the pipe `name` to have a free instance. It reports no result, because the caller
/// opens the pipe again either way and that reports any error.
pub fn wait_for_pipe(name: &str, limit_ms: u32) {
    let name = wide(name);
    // SAFETY: `name` ends in a NUL and outlives the call.
    let _ = unsafe { WaitNamedPipeW(PCWSTR(name.as_ptr()), limit_ms) };
}
