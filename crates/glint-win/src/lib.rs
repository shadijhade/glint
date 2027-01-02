//! Glint's calls into Windows, behind safe types. Of Glint's crates it depends only on glint-num, which depends on
//! none, so that each of them can use it.
//!
//! The modules follow Windows' areas, such as COM, windows and their messages, the shell, and GDI.
//!
//! A type that holds a Windows resource releases it when dropped. A failed call is a [`CallError`], which names the
//! call and keeps Windows' error as its source.

// A test panics when it fails. clippy.toml's check-private-items, there so that private unsafe functions document
// their safety, also makes missing_panics_doc ask every test function for a section saying so.
#![cfg_attr(test, expect(clippy::missing_panics_doc, reason = "tests panic when they fail"))]
#![warn(missing_docs)]

mod automation;
pub mod clipboard;
pub mod collation;
pub mod com;
pub mod dates;
pub mod delete_question;
pub mod desktop;
pub mod dialogs;
mod direct3d;
pub mod disks;
pub mod domains;
mod error;
pub mod file_dialog;
pub mod files;
pub mod fonts;
pub mod gdi;
pub mod hotkey;
pub mod icon;
mod icu;
pub mod input;
pub mod job_objects;
pub mod jump_list;
pub mod languages;
pub mod locale;
pub mod media;
pub mod memory;
pub mod menu;
pub mod message;
pub mod network;
pub mod operation_window;
pub mod pdf;
pub mod pipes;
pub mod popup;
pub mod power;
pub mod preview;
pub mod process;
pub mod registry;
pub mod restart_manager;
pub mod security;
pub mod session_end;
pub mod shell;
pub mod shell_windows;
pub mod subclass;
pub mod sync;
pub mod system_information;
pub mod taskbar;
pub mod text;
pub mod thread;
pub mod time;
pub mod tray;
pub mod unicode;
pub mod volumes;
pub mod window;

pub use error::CallError;
