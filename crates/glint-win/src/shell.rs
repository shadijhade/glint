//! The shell: items in its namespace, the copy engine, and dragging items out.

pub mod copy_engine;
pub mod drag;
mod id_list;
mod item;
mod items;

pub(crate) use id_list::IdList;
pub(crate) use item::display_name;
pub use item::{PictureKind, ShellItem};
pub use items::{ItemsError, ShellItems};
