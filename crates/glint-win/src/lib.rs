//! Glint's calls into Windows, behind safe types. It depends on no other Glint crate, so that each of them can use it.
//!
//! Its modules follow Windows' areas:
//! - `com`: COM apartments, and values kept to the thread of an apartment-threaded object.
//! - `time`: calendar times by this PC's time zone.
//!
//! A type that holds a Windows resource releases it when dropped. A failed call is a [`CallError`], which names the
//! call and keeps Windows' error as its source.

// A test panics when it fails. clippy.toml's check-private-items, there so that private unsafe functions document
// their safety, also makes missing_panics_doc ask every test function for a section saying so.
#![cfg_attr(test, expect(clippy::missing_panics_doc, reason = "tests panic when they fail"))]

pub mod com;
mod error;
pub mod time;

pub use error::CallError;
