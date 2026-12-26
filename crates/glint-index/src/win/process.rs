//! The calling process, its threads and its console.

use super::{Handle, os_error};
use crate::num;
use std::io;
use std::sync::OnceLock;
use windows::Win32::System::Console::SetConsoleCtrlHandler;
use windows::Win32::System::IO::CancelSynchronousIo;
use windows::Win32::System::Memory::{HeapOptimizeResources, HeapSetInformation};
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
pub(crate) fn on_console_control(handle: impl Fn() + Send + Sync + 'static) -> io::Result<()> {
    if CONSOLE_CONTROL.set(Box::new(handle)).is_err() {
        return Ok(());
    }
    // SAFETY: `console_control` is a plain function, valid for the life of the process as the handler list needs, and
    // what it reads is `Sync`, for the thread Windows calls it on.
    unsafe { SetConsoleCtrlHandler(Some(console_control), true) }.map_err(os_error)
}

/// The console control handler, which runs what `on_console_control` was given for every kind of control and
/// counts the control as handled.
extern "system" fn console_control(_kind: u32) -> BOOL {
    if let Some(handle) = CONSOLE_CONTROL.get() {
        handle();
    }
    true.into()
}

/// Asks Windows to run the calling thread at high quality of service, as it does for a focused app.
///
/// A service's threads otherwise run at utility quality of service, which Windows confines to the efficient cores
/// of a hybrid processor. On a Core Ultra 7 265K (8 performance cores, 12 efficient ones) the plain pass of a
/// search over C:'s 3.3 million names took 9 ms there, against 4 ms on all cores. Meant for the threads that
/// answer the app and the pool they search with, which also reads a drive's records when the whole drive is read.
/// Threads that follow the change journal keep Windows' default. Windows before 10 version 1709 lacks this
/// setting and refuses it, which changes nothing.
pub(crate) fn high_qos() {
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

/// Asks every heap of the process to give the memory it holds free back to Windows. Returns whether Windows took
/// the request.
///
/// A heap keeps much of what a burst of work frees, for the next allocation, and keeps it while the process
/// lives. This is Windows' call for a process that has gone quiet (`HeapOptimizeResources`, since Windows 8.1).
/// It took 20 µs with nothing to give back and 33 ms to give back 326 MB.
pub(crate) fn trim_heaps() -> bool {
    /// `HEAP_OPTIMIZE_RESOURCES_INFORMATION`, at `HEAP_OPTIMIZE_RESOURCES_CURRENT_VERSION`.
    #[repr(C)]
    struct Optimize {
        version: u32,
        flags: u32,
    }
    let optimize = Optimize { version: 1, flags: 0 };
    // SAFETY: no heap named means every heap of the process, and `optimize` is a local passed with its own size.
    unsafe {
        HeapSetInformation(
            None,
            HeapOptimizeResources,
            Some((&raw const optimize).cast()),
            size_of::<Optimize>(),
        )
    }
    .is_ok()
}

/// Sets whether Windows may run the whole process slower to save power, as EcoQoS.
///
/// # Errors
///
/// Any error from Windows for the setting.
#[cfg(test)]
pub(crate) fn set_process_eco(eco: bool) -> windows::core::Result<()> {
    use windows::Win32::System::Threading::{
        GetCurrentProcess, PROCESS_POWER_THROTTLING_CURRENT_VERSION, PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
        PROCESS_POWER_THROTTLING_STATE, ProcessPowerThrottling, SetProcessInformation,
    };
    let state = PROCESS_POWER_THROTTLING_STATE {
        Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
        StateMask: if eco {
            PROCESS_POWER_THROTTLING_EXECUTION_SPEED
        } else {
            0
        },
    };
    // SAFETY: the process's own pseudo-handle, and `state` a local passed with its own size.
    unsafe {
        SetProcessInformation(
            GetCurrentProcess(),
            ProcessPowerThrottling,
            (&raw const state).cast(),
            num::size_u32::<PROCESS_POWER_THROTTLING_STATE>(),
        )
    }
}

/// Keeps the process to the processors that `mask` has a bit for.
///
/// # Errors
///
/// Any error from Windows, as for a mask with none of this PC's processors in it.
#[cfg(test)]
pub(crate) fn set_process_affinity(mask: usize) -> windows::core::Result<()> {
    use windows::Win32::System::Threading::{GetCurrentProcess, SetProcessAffinityMask};
    // SAFETY: the process's own pseudo-handle, and the mask goes by value.
    unsafe { SetProcessAffinityMask(GetCurrentProcess(), mask) }
}

/// The processor time the process has used so far, in kernel and user mode together, in 100 ns ticks.
///
/// # Errors
///
/// Any error from Windows for the times.
#[cfg(test)]
pub(crate) fn process_cpu_time() -> windows::core::Result<u64> {
    use windows::Win32::Foundation::FILETIME;
    use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
    let mut times = [FILETIME::default(); 4];
    let [created, exited, kernel, user] = &mut times;
    // SAFETY: the process's own pseudo-handle, and the four times are locals the call fills.
    unsafe { GetProcessTimes(GetCurrentProcess(), created, exited, kernel, user) }?;
    let ticks = |time: &FILETIME| (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime);
    Ok(ticks(kernel) + ticks(user))
}

/// A handle to the calling thread, with the access `cancel_synchronous_io` needs, for another thread to hold.
///
/// # Errors
///
/// Any error from Windows for the handle.
pub(crate) fn open_current_thread() -> io::Result<Handle> {
    // SAFETY: the calls take no pointers: a handle to this thread is asked for.
    unsafe { OpenThread(THREAD_TERMINATE, false, GetCurrentThreadId()) }
        // SAFETY: `OpenThread` just returned this handle, which nothing else owns or closes.
        .map(|thread| unsafe { Handle::from_raw(thread) })
        .map_err(os_error)
}

/// Cancels the synchronous call, such as a pipe read, that the thread `thread` waits in. It reports no result,
/// because a thread that isn't in a call has nothing to cancel.
pub(crate) fn cancel_synchronous_io(thread: &Handle) {
    // SAFETY: `thread` is an open handle for as long as the reference lives.
    let _ = unsafe { CancelSynchronousIo(thread.raw()) };
}
