//! Windows platform services for the app. Each module exposes calls and events; `crate::startup` wires them into the
//! app.

pub mod dragdrop;
pub mod haptics;
pub mod launch;
pub mod local_time;
mod on_thread;
/// Windows' open and save pickers, with file-type filters, for every view.
pub mod pickers;
pub mod preview_host;
/// Second windows: Glint.exe in secondary mode, started with `--window <folder>`.
pub mod secondary;
/// A folder handed to Glint, findable among the shell's windows for a while: an app's "Show in folder" selects its item.
pub mod shell_window;
pub mod tray;
pub mod window_state;
