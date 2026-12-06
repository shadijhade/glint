//! Windows platform services for the app. Each module exposes calls and events; `crate::startup` wires them into the
//! app.

pub mod dragdrop;
pub mod haptics;
pub mod launch;
pub mod local_time;
mod on_thread;
pub mod pickers;
pub mod preview_host;
pub mod secondary;
pub mod shell_window;
pub mod tray;
pub mod window_state;
