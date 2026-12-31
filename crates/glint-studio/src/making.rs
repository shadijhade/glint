//! How the studio makes themes: colors as people see them, chance that can be had again, and all that thinks up,
//! changes, checks and draws a theme. Nothing here talks to Glint or shows a page, except what needs Glint to read a
//! picture.
//!
//! It was written for a script first, whose numbers and texts behave as JavaScript's do. Where a theme, a name's
//! shield or a drawing has to come out as it did there, [`js`] has what behaves the same.

pub mod arms;
pub mod chance;
pub mod check;
pub mod color;
pub mod drawn;
pub mod effects;
pub mod eyes;
pub mod famous;
pub mod fits;
pub mod garden;
pub mod harmony;
pub mod history;
pub mod hour;
pub mod js;
pub mod kept;
pub mod letters;
pub mod math;
pub mod mix;
pub mod modes;
pub mod options;
pub mod palette;
pub mod pasted;
pub mod photo;
pub mod pixels;
pub mod poster;
pub mod record;
pub mod ribbon;
pub mod samples;
pub mod schemes;
pub mod screens;
#[cfg(test)]
pub(crate) mod seen;
pub mod take;
pub mod taste;
pub mod theme;
pub mod wheel;
