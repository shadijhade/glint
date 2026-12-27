//! Windows platform services for the app. Each module exposes calls and events.

use windows::Win32::System::Registry::KEY_QUERY_VALUE;
use windows_registry::{CURRENT_USER, Type};

pub mod dragdrop;
pub mod drive_events;
pub mod file_dialog;
pub mod haptics;
pub mod launch;
pub mod local_time;
pub mod pickers;
pub mod preview_host;
pub mod restart;
pub mod secondary;
pub mod shell_window;
pub mod tray;
pub mod window_state;

/// The `REG_DWORD` called `name` under `path` in `HKEY_CURRENT_USER`, if there is one.
fn reg_dword(path: &str, name: &str) -> Option<u32> {
    let key = CURRENT_USER.options().access(KEY_QUERY_VALUE.0).open(path).ok()?;
    if key.get_type(name).ok()? != Type::U32 {
        return None;
    }
    key.get_u32(name).ok()
}
