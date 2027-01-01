//! Glint, for the tests: the one that the kit plays, with a look that the studio can change, and the walks that its script
//! has gone before.

mod look;
mod walk;

pub use glint_plugin::test::{At, File, Looks, Pixels, STOPPED, Uses, keeps};
pub use look::Look;
pub use walk::{State, Walk, World};

/// A window of Glint with the studio in it.
pub type Window = glint_plugin::test::Window<Look>;

/// A page of the studio.
pub type Page = glint_plugin::test::Page<Look>;

/// Some tiles on a page of it.
pub type List = glint_plugin::test::List<Look>;
