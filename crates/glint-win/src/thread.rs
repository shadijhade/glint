//! How Windows schedules the calling thread: its priority, and the efficiency mode.

use crate::abi::size_u32;
use crate::error::{CallError, Named};
use windows::Win32::System::Threading::{
    GetCurrentThread, SetThreadInformation, SetThreadPriority, THREAD_MODE_BACKGROUND_BEGIN,
    THREAD_POWER_THROTTLING_CURRENT_VERSION, THREAD_POWER_THROTTLING_EXECUTION_SPEED, THREAD_POWER_THROTTLING_STATE,
    THREAD_PRIORITY_BELOW_NORMAL, ThreadPowerThrottling,
};

/// Runs the calling thread below normal priority.
///
/// # Errors
///
/// When Windows refuses.
pub fn below_normal_priority() -> Result<(), CallError> {
    // SAFETY: the handle is the calling thread's own pseudo-handle.
    unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL) }.named("SetThreadPriority")
}

/// Puts the calling thread in background mode, which lowers the priority of its disk and memory use with its CPU's.
///
/// # Errors
///
/// When the thread is in background mode already.
pub fn background_mode() -> Result<(), CallError> {
    // SAFETY: the handle is the calling thread's own pseudo-handle.
    unsafe { SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN) }.named("SetThreadPriority")
}

/// Asks Windows to run the calling thread for efficiency (EcoQoS), on the efficiency cores of a hybrid CPU.
///
/// # Errors
///
/// When this Windows has no such mode.
pub fn efficiency_mode() -> Result<(), CallError> {
    let state = THREAD_POWER_THROTTLING_STATE {
        Version: THREAD_POWER_THROTTLING_CURRENT_VERSION,
        ControlMask: THREAD_POWER_THROTTLING_EXECUTION_SPEED,
        StateMask: THREAD_POWER_THROTTLING_EXECUTION_SPEED,
    };
    // SAFETY: the handle is the calling thread's own pseudo-handle, and `state` is a local of the size the call is
    // told.
    unsafe {
        SetThreadInformation(
            GetCurrentThread(),
            ThreadPowerThrottling,
            (&raw const state).cast(),
            size_u32::<THREAD_POWER_THROTTLING_STATE>(),
        )
    }
    .named("SetThreadInformation")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_thread_of_its_own_takes_each_setting() {
        std::thread::spawn(|| {
            below_normal_priority().expect("a lower priority");
            efficiency_mode().expect("the efficiency mode");
            background_mode().expect("background mode");
            assert!(background_mode().is_err(), "background mode twice");
        })
        .join()
        .expect("the thread ends");
    }
}
