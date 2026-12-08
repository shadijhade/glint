//! The calling process, its threads and its console.

use super::{Handle, os_error};
use crate::num;
use std::io;
use std::sync::OnceLock;
use windows::Win32::System::Console::SetConsoleCtrlHandler;
use windows::Win32::System::IO::CancelSynchronousIo;
use windows::Win32::System::Threading::{
    GetCurrentThread, GetCurrentThreadId, OpenThread, SetThreadInformation, THREAD_POWER_THROTTLING_CURRENT_VERSION,
    THREAD_POWER_THROTTLING_EXECUTION_SPEED, THREAD_POWER_THROTTLING_STATE, THREAD_TERMINATE, ThreadPowerThrottling,
};
use windows::core::BOOL;

/// What `on_console_control` was given. Process-wide, because a console belongs to the whole process and Windows
/// calls its control handlers on a thread of its own, with nothing to say which state they are for.
static CONSOLE_CONTROL: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();

/// Runs `handle` when the console sends Ctrl+C or Ctrl+Break or is closed, instead of ending the process. Only the
/// first function given is kept.
///
/// # Errors
///
/// Any error from Windows for adding the console control handler.
pub fn on_console_control(handle: impl Fn() + Send + Sync + 'static) -> io::Result<()> {
    if CONSOLE_CONTROL.set(Box::new(handle)).is_err() {
        return Ok(());
    }
    // SAFETY: `console_control` is a plain function, valid for the life of the process as the handler list needs, and
    // what it reads is `Sync`, for the thread Windows calls it on.
    unsafe { SetConsoleCtrlHandler(Some(console_control), true) }.map_err(os_error)
}

/// The console control handler: every kind of control runs what `on_console_control` was given, and counts as
/// handled.
extern "system" fn console_control(_kind: u32) -> BOOL {
    if let Some(handle) = CONSOLE_CONTROL.get() {
        handle();
    }
    true.into()
}

/// Asks Windows to run the calling thread at high quality of service, as it does for a focused app.
///
/// A service's threads otherwise run at utility quality of service, which Windows confines to the efficient cores of a hybrid
/// processor. On a Core Ultra 7 265K (8 performance cores, 12 efficient ones) the plain pass of a search over
/// C:'s 3.3 million names took 9 ms there, against 4 ms on all cores. Meant for the threads that answer the app
/// and the pool they search with, which also reads a drive's records when the whole drive is read. Threads that
/// follow the change journal keep Windows' default. Windows before 10 version 1709 lacks this setting and
/// refuses it, which changes nothing.
pub fn high_qos() {
    // Request full execution speed, with no power throttling.
    let state = THREAD_POWER_THROTTLING_STATE {
        Version: THREAD_POWER_THROTTLING_CURRENT_VERSION,
        ControlMask: THREAD_POWER_THROTTLING_EXECUTION_SPEED,
        StateMask: 0,
    };
    let size = num::size_u32::<THREAD_POWER_THROTTLING_STATE>();
    // SAFETY: the thread's own pseudo-handle, and `state` a local passed with its own size.
    let _ = unsafe {
        SetThreadInformation(
            GetCurrentThread(),
            ThreadPowerThrottling,
            (&raw const state).cast(),
            size,
        )
    };
}

/// A handle to the calling thread, with the access `cancel_synchronous_io` needs, for another thread to hold.
///
/// # Errors
///
/// Any error from Windows for the handle.
pub fn open_current_thread() -> io::Result<Handle> {
    // SAFETY: the calls take no pointers: a handle to this thread is asked for.
    unsafe { OpenThread(THREAD_TERMINATE, false, GetCurrentThreadId()) }
        .map(Handle)
        .map_err(os_error)
}

/// Cancels the synchronous call, such as a pipe read, that the thread `thread` waits in. It reports no result,
/// because a thread that isn't in a call has nothing to cancel.
pub fn cancel_synchronous_io(thread: &Handle) {
    // SAFETY: `thread` is an open handle for as long as the reference lives.
    let _ = unsafe { CancelSynchronousIo(thread.0) };
}
