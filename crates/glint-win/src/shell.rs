//! The shell: items in its namespace, their properties and right-click menu, the commands that packaged apps have for
//! them, opening them, shortcuts, the copy engine, the Recycle Bin, File Explorer's Home, phones and cameras, dragging
//! items out, news of changes it doesn't watch for, what each file type has registered, the thumbnail cache, known
//! folders, and indirect strings.

pub mod associations;
mod context_menu;
pub mod copy_engine;
pub mod device;
pub mod drag;
mod explorer_command;
mod folder_look;
pub mod home;
mod id_list;
mod indirect_string;
mod item;
mod items;
mod known_folder;
mod notify;
pub mod open;
mod properties;
pub mod recycle_bin;
mod shortcut;
mod thumbnail_cache;

#[cfg(any(test, feature = "test-support"))]
pub use context_menu::stage as menu_stage;
pub use context_menu::{Chosen, ContextMenu, FilledMenu, MenuItems};
#[cfg(any(test, feature = "test-support"))]
pub use explorer_command::stage as command_stage;
pub use explorer_command::{CommandClass, CommandFace, CommandItem, ExplorerCommand};
pub use folder_look::{choose_icon, item_changed, set_folder_icon};
pub(crate) use id_list::IdList;
pub use indirect_string::indirect_string;
pub use item::{PictureKind, ShellItem};
pub(crate) use item::{display_name, items_in, path_of, paths_in};
pub use items::{ItemsError, SharedItems, ShellItems};
pub use known_folder::{KnownFolder, known_folder, named_place};
pub use notify::associations_changed;
pub use properties::{Detail, DetailGroup, Properties, PropertyKey};
pub use shortcut::Shortcut;
pub use thumbnail_cache::{Making, Thumbnail, ThumbnailCache};
