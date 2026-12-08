//! Glint's calls into Windows, behind safe types. It depends on no other Glint crate, so that each of them can use it.
//!
//! The modules follow Windows' areas: `com` (apartments, and values kept to one thread), `window` (handles to any
//! window, placement and monitors), `message` (hidden windows of our own and their messages), `subclass` (the messages
//! of a window this thread made), `menu`, `tray` (the notification area), `taskbar` (a window's taskbar button),
//! `jump_list`, `icon`, `gdi` (drawing in memory), `hotkey` (system-wide shortcuts), `dialogs` (the file pickers),
//! `files` (a folder's changes), `process` (waiting for another process) and `time` (local time).
//!
//! A type that holds a Windows resource releases it when dropped. A failed call is a [`CallError`], which names the
//! call and keeps Windows' error as its source.

// A test panics when it fails. clippy.toml's check-private-items, there so that private unsafe functions document
// their safety, also makes missing_panics_doc ask every test function for a section saying so.
#![cfg_attr(test, expect(clippy::missing_panics_doc, reason = "tests panic when they fail"))]

mod abi;
pub mod com;
pub mod dialogs;
mod error;
pub mod files;
pub mod gdi;
pub mod hotkey;
pub mod icon;
pub mod jump_list;
pub mod menu;
pub mod message;
pub mod process;
pub mod subclass;
mod sync;
pub mod taskbar;
mod text;
pub mod time;
pub mod tray;
pub mod window;

pub use error::CallError;
