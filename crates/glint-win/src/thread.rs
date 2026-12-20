//! How Windows schedules the calling thread: its priority, background mode, and the efficiency mode.

use crate::error::{CallError, Named};
use glint_num::size_u32;
use std::marker::PhantomData;
use windows::Win32::System::Threading::{
    GetCurrentThread, SetThreadInformation, SetThreadPriority, THREAD_MODE_BACKGROUND_BEGIN,
    THREAD_MODE_BACKGROUND_END, THREAD_POWER_THROTTLING_CURRENT_VERSION, THREAD_POWER_THROTTLING_EXECUTION_SPEED,
    THREAD_POWER_THROTTLING_STATE, THREAD_PRIORITY_BELOW_NORMAL, THREAD_PRIORITY_HIGHEST, ThreadPowerThrottling,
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

/// Runs the calling thread above the rest of this program, for one that must answer Windows at once and does little.
///
/// # Errors
///
/// When Windows refuses.
pub fn highest_priority() -> Result<(), CallError> {
    // SAFETY: the handle is the calling thread's own pseudo-handle.
    unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST) }.named("SetThreadPriority")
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

/// The calling thread in background mode until this is dropped. Only that thread can end the mode, so this stays
/// there: it isn't `Send`.
#[derive(Debug)]
pub struct BackgroundMode {
    _thread: PhantomData<*const ()>,
}

impl BackgroundMode {
    /// Puts the calling thread in background mode, as [`background_mode`] does.
    ///
    /// # Errors
    ///
    /// When the thread is in background mode already.
    pub fn begin() -> Result<Self, CallError> {
        background_mode()?;
        Ok(Self { _thread: PhantomData })
    }
}

impl Drop for BackgroundMode {
    fn drop(&mut self) {
        // SAFETY: the handle is the calling thread's own pseudo-handle, and this thread began the mode.
        let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_END) };
    }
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

    #[test]
    fn background_mode_ends_when_its_guard_drops() {
        std::thread::spawn(|| {
            let mode = BackgroundMode::begin().expect("background mode");
            assert!(background_mode().is_err(), "in background mode while the guard lives");
            drop(mode);
            let _again = BackgroundMode::begin().expect("background mode again once it ended");
        })
        .join()
        .expect("the thread ends");
    }
}
