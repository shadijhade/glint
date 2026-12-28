//! Glint's views: every pane, bar, list, preview, dialog and notice, which the window's top places and wires.
//!
//! `components` has the views the workspace places, `dialogs` the dialogs, `notices` what the file operations tell
//! the person, `marking` the label, tag and comment commands, `drops` the files dragged in from other apps,
//! `clipboard` the text copied to the clipboard, `frame` the frame that Windows draws round a window, and `plugins` the
//! pages that plugins show.
//! glint-ui re-exports each module at its root under the same name. docs/architecture/ui.md says how views are built.

// A test panics when it fails. clippy.toml's check-private-items, there so that private unsafe functions document
// their safety, also makes missing_panics_doc ask every test function for a section saying so.
#![cfg_attr(test, expect(clippy::missing_panics_doc, reason = "tests panic when they fail"))]
// Unsafe code belongs in glint-win, behind safe wrappers: the shipped crate forbids it, so no module can allow it.
// The tests only deny it, for the allocator the file list's tests count with, which names its reason.
#![cfg_attr(not(test), forbid(unsafe_code))]
#![cfg_attr(test, deny(unsafe_code))]

pub mod clipboard;
pub mod components;
pub mod dialogs;
pub mod drops;
pub mod frame;
pub mod marking;
pub mod notices;
pub mod plugins;

#[cfg(any(test, feature = "test-support"))]
pub mod testing;

// The kit's modules keep their paths here (`crate::kit`, `crate::theme`, `crate::t!`).
pub(crate) use glint_kit::{
    actions, art, frames, i18n, interface_size, keep, kit, perf, shortcuts, stage, t, theme, unheard,
};
// So do the explorer's (`crate::explorer`, `crate::core_bridge`, `crate::state`).
pub(crate) use glint_explorer::{aware, core_bridge, explorer, persistence, platform, state};
