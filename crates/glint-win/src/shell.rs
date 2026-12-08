//! The shell: items in its namespace, their properties and right-click menu, opening them, shortcuts, the copy
//! engine, the Recycle Bin, and dragging items out.

mod context_menu;
pub mod copy_engine;
pub mod drag;
mod id_list;
mod item;
mod items;
pub mod open;
mod properties;
pub mod recycle_bin;
mod shortcut;

pub use context_menu::{Chosen, ContextMenu, MenuItems};
pub(crate) use id_list::IdList;
pub(crate) use item::display_name;
pub use item::{PictureKind, ShellItem};
pub use items::{ItemsError, ShellItems};
pub use properties::{Properties, PropertyKey};
pub use shortcut::Shortcut;
