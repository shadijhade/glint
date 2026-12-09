//! The service control manager.

use super::wide;
use windows::Win32::System::Services::{
    CloseServiceHandle, OpenSCManagerW, OpenServiceW, SC_MANAGER_CONNECT, SERVICE_QUERY_STATUS,
};
use windows::core::PCWSTR;

/// Whether a service called `name` is registered with Windows, running or not.
pub(crate) fn service_exists(name: &str) -> bool {
    // SAFETY: both handles are closed here, once each, after their last use; the service's name ends in a NUL, and the
    // temporary that holds it lives until `OpenServiceW` has returned.
    unsafe {
        let Ok(manager) = OpenSCManagerW(PCWSTR::null(), PCWSTR::null(), SC_MANAGER_CONNECT) else {
            return false;
        };
        let service = OpenServiceW(manager, PCWSTR(wide(name).as_ptr()), SERVICE_QUERY_STATUS);
        // A close that fails leaves nothing to undo, as the answer is known by then.
        if let Ok(service) = service {
            let _ = CloseServiceHandle(service);
        }
        let _ = CloseServiceHandle(manager);
        service.is_ok()
    }
}
