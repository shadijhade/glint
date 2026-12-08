//! The shell: items in its namespace and the copy engine.

pub mod copy_engine;
mod id_list;
mod item;

pub(crate) use id_list::IdList;
pub use item::ShellItem;
pub(crate) use item::display_name;
