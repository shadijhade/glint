//! The explorer window's views. Each is a GPUI entity the workspace places; each reads the explorer model
//! (`crate::explorer`) and keeps no copy of what it holds. Each folder's mod.rs says what it shows and how the
//! workspace wires it.

pub mod address_bar;
pub mod answer_bar;
pub mod autoscroll;
pub mod basket_drawer;
pub mod columns_view;
pub mod command_bar;
pub mod compare_bar;
pub mod copy_queue;
pub(crate) mod cursor;
pub mod disk_usage;
pub mod file_grid;
pub mod file_list;
pub mod frequent_folders;
pub mod gallery_months;
pub mod hop;
pub mod marked;
pub mod menus;
pub mod mosaic;
pub mod palette;
pub mod pane_bars;
pub mod pane_head;
pub mod pane_path;
pub mod panel_header;
pub mod peek_card;
pub mod places;
pub mod preview;
pub mod quick_search;
pub(crate) mod read_ahead;
pub mod readme;
pub mod row_facts;
pub(crate) mod seen_listing;
pub mod segments;
pub mod settings;
pub mod shown;
pub mod sidebar;
pub mod slim;
pub mod status_bar;
pub mod studio;
pub(crate) mod suggestion_list;
pub mod tab_strip;
pub mod this_pc;
pub mod time_machine;
pub mod viz;
pub mod wallpaper;
