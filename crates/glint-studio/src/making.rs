//! How the studio makes themes: colors as people see them, chance that can be had again, and all that thinks up,
//! changes, checks and draws a theme. Nothing here talks to Glint or shows a page, except what needs Glint to read a
//! picture.
//!
//! It was written for a script first, whose numbers and texts behave as JavaScript's do. Where a theme, a name's
//! shield or a drawing has to come out as it did there, [`js`] has what behaves the same.

pub mod chance;
pub mod color;
pub mod js;
pub mod kept;
pub mod options;
pub mod record;
pub mod theme;
