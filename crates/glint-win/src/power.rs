//! Keeping the PC from going to sleep in the middle of work.

use crate::error::{CallError, Named};
use crate::text::wide;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::Power::{PowerCreateRequest, PowerRequestSystemRequired, PowerSetRequest};
use windows::Win32::System::SystemServices::POWER_REQUEST_CONTEXT_VERSION;
use windows::Win32::System::Threading::{POWER_REQUEST_CONTEXT_SIMPLE_STRING, REASON_CONTEXT, REASON_CONTEXT_0};
use windows::core::PWSTR;

/// Keeps the PC from going to sleep by itself while it lives. The screen still goes dark when nobody is there, and
/// whoever wants the PC to sleep can send it there.
#[derive(Debug)]
pub struct Awake {
    /// Kept only to be closed on drop, which takes the request back.
    _request: OwnedHandle,
}

impl Awake {
    /// Asks Windows to stay awake because of `reason`, which `powercfg /requests` shows.
    ///
    /// # Errors
    ///
    /// When Windows won't take the request.
    pub fn new(reason: &str) -> Result<Self, CallError> {
        let mut reason = wide(reason);
        let context = REASON_CONTEXT {
            Version: POWER_REQUEST_CONTEXT_VERSION,
            Flags: POWER_REQUEST_CONTEXT_SIMPLE_STRING,
            Reason: REASON_CONTEXT_0 {
                SimpleReasonString: PWSTR(reason.as_mut_ptr()),
            },
        };
        // SAFETY: the context is a local whose flag says that it holds a string, and that string ends in a zero and
        // outlives the call.
        let request = unsafe { PowerCreateRequest(&raw const context) }.named("PowerCreateRequest")?;
        // SAFETY: a handle just made, which nothing else owns or closes.
        let request = unsafe { OwnedHandle::from_raw_handle(request.0) };
        // SAFETY: the handle is open, and the kind of request is one of the call's.
        unsafe { PowerSetRequest(HANDLE(request.as_raw_handle()), PowerRequestSystemRequired) }
            .named("PowerSetRequest")?;
        Ok(Self { _request: request })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_takes_the_request_as_often_as_it_is_made() {
        let first = Awake::new("Glint's tests are running").expect("a request");
        let second = Awake::new("Glint's tests are running").expect("another one");
        drop((first, second));
        Awake::new("Glint's tests are running").expect("a request again");
    }
}
