//! The pages of the commands.

pub mod clock;
pub mod dated;
pub mod facts;
pub mod files;
pub mod folders;
pub mod groups;
pub mod names;
pub mod settings;
pub mod take_out;

use crate::photo::found::Size;
use glint_plugin::js;
use glint_plugin::threads::Says;
use std::rc::Rc;

/// Tells the person nothing new.
#[must_use]
pub fn says_nothing() -> Says {
    Rc::new(|_, _| Box::pin(async { Ok(()) }))
}

/// "6000 × 4000".
#[must_use]
pub fn size_text(size: &Size) -> String {
    format!("{} × {}", js::text(size.width), js::text(size.height))
}
