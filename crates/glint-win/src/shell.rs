//! The shell: items in its namespace and the copy engine.

pub mod copy_engine;
mod item;

pub use item::ShellItem;
pub(crate) use item::display_name;
