//! What the person reads of a file that isn't as its format wants it, or that is too large.

use glint_plugin::fault::Fault;
use glint_plugin::say;

/// The file isn't as it should be.
#[must_use]
pub fn broken() -> Fault {
    Fault::said(say!("The file is broken, or a part of it is missing"))
}

/// Something in it is larger than anything that is read here.
#[must_use]
pub fn too_large() -> Fault {
    Fault::said(say!("A part of the file is too large to be read here"))
}
