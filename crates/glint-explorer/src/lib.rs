//! The model of Glint's window and the services under it, which every view reads and which holds no views.
//!
//! `explorer` has the panes, tabs, listings and selection, `aware` what is known ahead about the items under the
//! pointer and in the selection, `core_bridge` glint-core inside the window, `state` the live settings,
//! `persistence` the saved state, and `platform` the Windows services the window uses. glint-ui re-exports each
//! module at its root under the same name. docs/architecture/ui.md says how views use them.

// A test panics when it fails. clippy.toml's check-private-items, there so that private unsafe functions document
// their safety, also makes missing_panics_doc ask every test function for a section saying so.
#![cfg_attr(test, expect(clippy::missing_panics_doc, reason = "tests panic when they fail"))]
// Windows calls belong in glint-win. The one exception, the COM object windows-rs' macro builds, names its reason.
#![deny(unsafe_code)]
// Every public item says what it is for. The `test-support` helpers are public items too.
#![warn(missing_docs)]

pub mod aware;
pub mod core_bridge;
pub mod explorer;
pub mod persistence;
pub mod platform;
pub mod state;

#[cfg(any(test, feature = "test-support"))]
pub mod testing;

// The kit's modules keep their paths here (`crate::kit`, `crate::theme`, `crate::t!`).
pub(crate) use glint_kit::{i18n, interface_size, kit, perf, shortcuts, t, theme, unheard};
