//! What the studio has of Glint: all that the kit of Glint's plugins has, its words in Glint's own catalogs, and for the
//! tests a window with a look of its own.

#[cfg(test)]
pub use glint_plugin::schema;
pub use glint_plugin::{agents, fault, files, looks, now, page, picture, run, serve, store, talk, wire};

#[cfg(test)]
pub mod test;
pub mod words;
