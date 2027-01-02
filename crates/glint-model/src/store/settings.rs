//! Glint's settings: their types, defaults and the order they are saved in.

use super::saved_paths::PathOut;
use super::{PathsOut, ViewMode, read_paths};
use crate::columns::{ColumnId, with_column};
use crate::custom::{CustomCommand, read_commands};
use crate::entries::{FoldersAt, Sort, SortKey};
use crate::file_dialog::FileDialogSettings;
use crate::file_types::brings_an_icon;
use crate::grid::TileSize;
use crate::groups::GroupBy;
use crate::i18n::Language;
use crate::marks::{Label, default_labels};
use crate::menu_rows::MenuRows;
use crate::path_json;
use crate::plugins::{OfPlugin, extension};
use crate::shortcuts::Shortcuts;
use crate::style::{BarAt, Head, HeadSize, Style, ThemeFile};
use crate::wallpaper::WallpaperSettings;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// The interface's theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    /// The dark palette whatever Windows' mode is.
    Dark,
    /// The light palette whatever Windows' mode is.
    Light,
    /// The palette that matches Windows' app color mode.
    System,
}

/// Windows 11's Mica behind the title bar and the sidebar, or a solid window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Backdrop {
    /// Windows 11's Mica material.
    Mica,
    /// An opaque window background.
    Solid,
}

/// Glint's pink, or the accent color chosen in Windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Accent {
    /// Glint's own pink.
    Glint,
    /// The accent color set in Windows.
    Windows,
}

/// The text size.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FontSize {
    /// The smallest text size.
    Small,
    /// The default text size.
    Medium,
    /// Larger than the default.
    Large,
    /// The largest text size.
    ExtraLarge,
}

/// How heavy text is drawn.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TextWeight {
    /// Each text as it is meant, which for most of it is regular.
    #[default]
    Regular,
    /// What is regular is semibold, and what stands out bold.
    Semibold,
    /// All of it is bold.
    Bold,
}

impl TextWeight {
    /// How much heavier than meant each text is, up to bold, in the units fonts are weighed in (regular is 400 and bold
    /// 700).
    #[must_use]
    pub const fn raise(self) -> u16 {
        match self {
            Self::Regular => 0,
            Self::Semibold => 200,
            Self::Bold => 300,
        }
    }
}

/// How large the interface is drawn, in percent of what the scale set in Windows asks for: 100, the default, to 200. A
/// number outside these, which only an edited file has, is the nearest of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "u16", into = "u16")]
pub struct InterfaceSize(u16);

impl InterfaceSize {
    /// The sizes Settings offers.
    pub const OFFERED: [Self; 5] = [Self(100), Self(125), Self(150), Self(175), Self(200)];

    /// The size in percent.
    #[must_use]
    pub const fn percent(self) -> u16 {
        self.0
    }

    /// How many times as large as Windows asks for: 1.25 for 125 percent.
    #[must_use]
    pub fn times(self) -> f32 {
        f32::from(self.0) / 100.
    }
}

impl Default for InterfaceSize {
    fn default() -> Self {
        Self(100)
    }
}

impl From<u16> for InterfaceSize {
    fn from(percent: u16) -> Self {
        Self(percent.clamp(100, 200))
    }
}

impl From<InterfaceSize> for u16 {
    fn from(size: InterfaceSize) -> Self {
        size.0
    }
}

/// Where Glint opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StartFolder {
    /// The home folder, the default.
    Home,
    /// The This PC page.
    ThisPc,
    /// The Recent files page.
    Recent,
    /// The folder that was open when Glint last closed, or the home folder when none is remembered.
    Last,
    /// The folder picked for it ([`Settings::picked_start_folder`]), or the home folder while there is none.
    Picked,
}

/// What a new tab shows that is opened for no folder: with `Ctrl+T`, or with the + beside the tabs.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NewTabAt {
    /// The folder of the tab in front, the default.
    #[default]
    Here,
    /// The home folder.
    Home,
    /// The This PC page.
    ThisPc,
    /// The Recent files page.
    Recent,
    /// The folder picked for it ([`TabSettings::folder`]), or that of the tab in front while there is none.
    Picked,
}

/// The list's columns whose width can be dragged (the name takes what's left).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Column {
    /// The modified-date column.
    Date,
    /// The file type's name.
    Type,
    /// The file size.
    Size,
    /// What a file takes up on the disk.
    OnDisk,
    /// The date a photo was taken.
    Taken,
    /// The pixel size of pictures and videos.
    Dimensions,
    /// How many pixels pictures and videos are wide.
    Width,
    /// How many pixels they are high.
    Height,
    /// The length of audio and video.
    Duration,
    /// How many pictures a second a video shows.
    FrameRate,
    /// The artist from an audio file's tags.
    Artist,
    /// The album from an audio file's tags.
    Album,
    /// The item's label.
    Label,
    /// The item's tags.
    Tags,
    /// The first line of the item's comment.
    Comment,
    /// What a plugin says of the item.
    #[serde(untagged)]
    Plugin(OfPlugin),
}

/// Widths dragged in the list's header, in pixels; unset: the default (`Partial<Record<Column, number>>`).
#[derive(Debug, Clone, PartialEq, Serialize, Default)]
pub struct ColumnWidths {
    /// The width of the names' column, which counts only where the list scrolls sideways: elsewhere the names have the room
    /// that the others leave.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<f64>,
    /// The modified-date column's width.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub date: Option<f64>,
    /// The type column's width.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub r#type: Option<f64>,
    /// The size column's width.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<f64>,
    /// The width of the column of the size on disk.
    #[serde(rename = "ondisk", skip_serializing_if = "Option::is_none")]
    pub on_disk: Option<f64>,
    /// The taken-date column's width.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub taken: Option<f64>,
    /// The dimensions column's width.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dimensions: Option<f64>,
    /// The width column's width.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<f64>,
    /// The height column's width.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<f64>,
    /// The duration column's width.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration: Option<f64>,
    /// The frame rate column's width.
    #[serde(rename = "framerate", skip_serializing_if = "Option::is_none")]
    pub frame_rate: Option<f64>,
    /// The artist column's width.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub artist: Option<f64>,
    /// The album column's width.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub album: Option<f64>,
    /// The label column's width.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<f64>,
    /// The tags column's width.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tags: Option<f64>,
    /// The comment column's width.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub comment: Option<f64>,
    /// The widths of the columns of plugins, by the text that names each ([`OfPlugin::text`]).
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub plugins: BTreeMap<String, f64>,
}

/// Glint's settings. They are saved flat, in the order of the `lenient_deserialize!` list below, whichever group a
/// switch is kept in here (`Serialize` is written out for that). Clean up's group is the one object, `cleanup`,
/// written only once it differs from the default.
#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    /// The interface's language. `None`, the default, which isn't written, for the one Windows is in.
    pub language: Option<Language>,
    /// The interface theme, `System` by default.
    pub theme: Theme,
    /// The window backdrop, `Solid` by default.
    pub backdrop: Backdrop,
    /// Where the accent color comes from, Glint's pink by default.
    pub accent: Accent,
    /// The text size, `Medium` by default.
    pub font_size: FontSize,
    /// How heavy text is, `Regular` by default. Not written while it is.
    pub text_weight: TextWeight,
    /// The font family of everything but code. Empty, which isn't written, for Glint's own.
    pub font: String,
    /// The font family of the folder's name over its files. Empty for the one of everything else.
    pub head_font: String,
    /// The font family of code, paths and other text whose characters are all as wide. Empty for Glint's own.
    pub code_font: String,
    /// The font family of sizes, dates and counts. Empty for the one of everything else.
    pub number_font: String,
    /// How large the interface is drawn, text included, 100 percent by default.
    pub interface_size: InterfaceSize,
    /// The picture behind the window, off until chosen.
    pub wallpaper: WallpaperSettings,
    /// How the window is dressed: its colors, its corners and where its parts are. Not written while it is Glint's own.
    pub style: Style,
    /// The themes the person saved, in the order they were. Not written while there are none.
    pub themes: Vec<ThemeFile>,
    /// The most matching lines a text search returns, 10 000 by default. `None` means no limit.
    pub max_results: Option<u64>,
    /// Program used to open files; empty = system default.
    pub editor_path: PathBuf,
    /// Glob patterns the text search skips, such as folder names and `*.dll`. The default lists build output,
    /// binary formats and lock files.
    pub exclusions: Vec<String>,
    /// The most entries each history list keeps, 1000 by default. At least 10 are always kept.
    pub max_history_items: u32,
    // Files
    /// Where Glint opens when it has neither launch arguments nor tabs to restore, `Home` by default.
    pub start_folder: StartFolder,
    /// The folder last picked for [`StartFolder::Picked`], which stays while another answer is chosen. Empty until one is.
    pub picked_start_folder: PathBuf,
    /// Whether the list shows items that Windows marks as hidden, off by default.
    pub show_hidden: bool,
    /// Where folders are among files whatever the sort key, in a folder that has no place for them of its own. First by
    /// default.
    pub folders_at: FoldersAt,
    /// Group by in the list, headers over each kind, date, size, type or label, in a folder that has no grouping of
    /// its own. Nothing by default.
    pub group_by: GroupBy,
    /// The columns the list shows after the name, in order. The default is Modified, Type and Size.
    pub list_columns: Vec<ColumnId>,
    /// Gallery: folders whose photos and videos it shows, besides Pictures and Videos.
    pub gallery_folders: Vec<PathBuf>,
    /// How a folder is shown that has no view of its own, in every tab that wasn't given another one. A list by default.
    pub view: ViewMode,
    /// How big the grid's tiles are, in every tab that wasn't zoomed to a size of its own.
    pub tile_size: TileSize,
    /// The sort of a folder that has no view of its own, by name ascending by default.
    pub sort: Sort,
    // Find files (fd)
    /// Whether find-files searches leave out what `.gitignore` files list, off by default.
    pub find_respect_ignore: bool,
    /// The most files and folders a find returns, 50 000 by default. `None` means no limit.
    pub find_max_results: Option<u64>,
    /// Names that find, quick search and the pane comparison skip, `node_modules` and `.git` by default.
    pub find_exclusions: Vec<String>,
    /// Who finds names and tells folder sizes besides Glint.
    pub instant: InstantSettings,
    // Quick search: a shortcut from anywhere (None: off)
    /// The global shortcut that opens quick search from any application, `Ctrl+Alt+F` by default. `None` turns it off.
    pub quick_shortcut: Option<String>,
    /// The keys of the commands whose keys were changed. Glint's own for every command by default.
    pub shortcuts: Shortcuts,
    /// Widths dragged in the list's header.
    pub columns: ColumnWidths,
    /// The preview pane's width in pixels (None: the default).
    pub preview_width: Option<f64>,
    /// Where the preview pane is: beside the files by default.
    pub preview_place: PreviewPlace,
    /// The preview pane's height in pixels at the foot of the sidebar, once it was dragged.
    pub preview_height: Option<f64>,
    /// The sidebar's width in pixels, once it was dragged.
    pub sidebar_width: Option<f64>,
    /// Dual-pane view: the first pane's share of the width (None: half).
    pub dual_split: Option<f64>,
    /// The disk-usage map's Growth colors: what grew in the last this many days (1, 7 or 30).
    pub growth_days: u32,
    /// The labels a file can carry, in their order (Settings → Labels).
    pub labels: Vec<Label>,
    /// The sidebar's sections that are folded to their title, by that title as the code names it ("Tags").
    pub sidebar_folded: Vec<String>,
    /// The places and sections hidden from the sidebar, each by its code ([`crate::sidebar::SidebarPart::code`]).
    /// Not written while none is.
    pub sidebar_hidden: Vec<String>,
    /// The sidebar's sections in the order they were put in, each by its code
    /// ([`crate::sidebar::SidebarSection::code`]). Not written while they stand as they come.
    pub sidebar_order: Vec<String>,
    /// The sidebar's foot buttons in the order they were put in, each by its code
    /// ([`crate::sidebar::SidebarFoot::code`]). Not written while they stand as they come.
    pub sidebar_foot_order: Vec<String>,
    /// The item menu's "Rename as": patterns of the batch renamer, applied in one press (`{now:yyyyMMdd}_{name}`).
    pub quick_renames: Vec<String>,
    /// New's quick folders: the names a folder made in one press gets, dates in them (`{now:yyyy-MM-dd}`).
    pub quick_folders: Vec<String>,
    /// The person's own commands in the right-click menus, in their order there. Not written while there are none.
    pub custom_commands: Vec<CustomCommand>,
    /// The rows of the right-click menus that are hidden, and the order of a menu whose rows were moved. Not written while
    /// the menus are as they come.
    pub menu_rows: MenuRows,
    /// What the text search shows and asks.
    pub text_search: TextSearchSettings,
    /// Previews of files.
    pub preview: PreviewSettings,
    /// The strip under a preview.
    pub strip: StripSettings,
    /// The signs of labels and tags, and dragging them.
    pub marks: MarkSettings,
    /// What a folder keeps and shows of its own.
    pub folder: FolderSettings,
    /// What the grid's tiles show.
    pub grid: GridSettings,
    /// What stands on thumbnails.
    pub thumbnails: ThumbnailSettings,
    /// How the list's rows look.
    pub list: ListSettings,
    /// When the box for an item's name opens by itself.
    pub naming: NamingSettings,
    /// What happens around packing files into an archive.
    pub archives: ArchiveSettings,
    /// What Quick Look does when it opens.
    pub quick_look: QuickLookSettings,
    /// What Properties open.
    pub properties: PropertiesSettings,
    /// Which menu a right-click opens.
    pub right_click: RightClickSettings,
    /// What previews show of videos.
    pub videos: VideoSettings,
    /// What previews let a person do with a text.
    pub texts: TextSettings,
    /// How the two panes look side by side.
    pub panes: PanesSettings,
    /// What new tabs show, and when they are in front.
    pub tabs: TabSettings,
    /// What This PC shows.
    pub this_pc: ThisPcSettings,
    /// What dragged files do to the folders under them.
    pub drag: DragSettings,
    /// What Recent lists.
    pub recent: RecentSettings,
    /// How Glint starts and stays.
    pub startup: StartupSettings,
    /// Glint's icon in the tray.
    pub tray: TraySettings,
    /// Glint's dialog in place of other programs' Open and Save dialogs.
    pub file_dialogs: FileDialogSettings,
    /// The sidebar.
    pub sidebar: SidebarSettings,
    /// The folders under the sidebar's places.
    pub tree: TreeSettings,
    /// The cloud drives' folders.
    pub clouds: CloudSettings,
    /// The room the sidebar takes.
    pub rail: RailSettings,
    /// What of the window is hidden, whatever the theme has there.
    pub hides: HiddenSettings,
    /// What the bar under the files says.
    pub status: StatusSettings,
    /// What the title bar has besides.
    pub title_bar: TitleBarSettings,
    /// Which files are shown by Windows' icons.
    pub windows_icons: WindowsIcons,
    /// The sidebar's pinned folders.
    pub pinned: PinnedSettings,
    /// How the sidebar's drives are laid out.
    pub drive_tiles: DriveTileSettings,
    /// How much higher or lower some rows are than the theme has them.
    pub row_heights: RowHeights,
    /// Copying and deleting.
    pub file_ops: FileOpSettings,
    /// Deleting for good.
    pub for_good: ForGoodSettings,
    /// What is copied, moved and deleted without the queue.
    pub transfers: TransferSettings,
    /// Cleaning up a folder.
    pub cleanup: CleanupSettings,
    /// Comparing the two panes.
    pub compare: CompareSettings,
    /// The app itself.
    pub app: AppSettings,
}

/// What the text search shows and asks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextSearchSettings {
    /// Whether preview shows line numbers beside text, on by default.
    pub show_line_numbers: bool,
    /// Whether text searches are recorded in the search history, on by default.
    pub save_search_history: bool,
}

impl Default for TextSearchSettings {
    fn default() -> Self {
        Self {
            show_line_numbers: true,
            save_search_history: true,
        }
    }
}

/// Previews of files.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PreviewSettings {
    /// Whether the preview pane is shown beside the list, on by default.
    pub show_preview_pane: bool,
    /// Small thumbnails of pictures and videos in the list's icon column.
    pub list_thumbnails: bool,
    /// Whether Windows' previewers show the files that Glint doesn't show itself, on by default.
    pub windows_previewers: bool,
}

/// The strip under a preview: what of it was left open.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct StripSettings {
    /// Whether the details are open as rows rather than folded to one line, off by default.
    pub details_open: bool,
    /// Whether the label dots stay out rather than folded into the label, off by default.
    pub labels_open: bool,
}

/// The labels and tags of files: how their signs look, and whether they can be dragged.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MarkSettings {
    /// Whether the sign of one is a ribbon in its color rather than a dot, off by default.
    pub ribbons: bool,
    /// Whether files dropped on one in the sidebar get it, and one that is dragged from there is put on what it is dropped on,
    /// off by default.
    pub drag: bool,
    /// Whether the tags on a tile of the grid say their names, off by default: each is its sign alone.
    pub names: bool,
}

/// What a folder keeps and shows of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FolderSettings {
    /// Each folder keeps its own columns, sort, grouping and view; off, every folder has `list_columns`, `sort` and
    /// `group_by`.
    pub per_folder_views: bool,
    /// A folder's README.md above its list, and whether it's open (or folded to its title).
    pub show_readme: bool,
    /// Whether the README above the list is open rather than folded to its title, off by default.
    pub readme_open: bool,
}

/// Where the preview pane is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PreviewPlace {
    /// Beside the files, at the window's end edge.
    #[default]
    Files,
    /// At the foot of the sidebar.
    Sidebar,
}

/// What the grid's tiles show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[expect(clippy::struct_excessive_bools, reason = "each is a switch of its own")]
pub struct GridSettings {
    /// Whether a folder's tile shows the first pictures in it, on by default.
    pub folder_pictures: bool,
    /// Whether those lie on the folder's front, larger and with nothing before them, and don't stand in its pocket, off by
    /// default.
    pub pictures_in_front: bool,
    /// Whether a tile says its item's name under the picture, on by default.
    pub names: bool,
    /// Whether a folder is as wide as a photo in a tile of any size, not only in a large one, off by default.
    pub wide_folders: bool,
    /// Whether Ctrl+wheel and a pinch change the size of the tiles alone, off by default: past the smallest they go to the
    /// list, and from there back to the tiles.
    pub zoom_keeps_view: bool,
}

impl Default for GridSettings {
    fn default() -> Self {
        Self {
            folder_pictures: true,
            pictures_in_front: false,
            names: true,
            wide_folders: false,
            zoom_keeps_view: false,
        }
    }
}

/// What stands on a file's thumbnail besides the marks of the file.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ThumbnailSettings {
    /// Whether the icon of its type stands in its corner, in the grid and among photos, off by default.
    pub type_icons: bool,
}

/// How the list's rows look and what they say, and what a double-click beside them and beside the grid's cells does.
#[expect(
    clippy::struct_excessive_bools,
    reason = "each is a switch of its own in the settings"
)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ListSettings {
    /// Whether every other row has a light ground, off by default.
    pub stripes: bool,
    /// Whether a double-click on the empty part beside the files goes up a folder, off by default.
    pub double_click_up: bool,
    /// Whether files and folders also say what they take up on the disk, off by default: in a column beside the size, as a
    /// sort, and in the Disk usage map.
    pub on_disk: bool,
    /// Whether the folders in one on another computer are measured as that opens, off by default: no index has their
    /// sizes, and all that is in them is read over the network for it.
    pub network_sizes: bool,
    /// Whether Downloads is grouped by date where nothing else was chosen for it, off by default.
    pub group_downloads: bool,
    /// How the titles of groups look, in the list and in the grid.
    pub group_titles: GroupTitles,
    /// Whether the left button held down on a file or a folder for a second opens it, off by default: a double-click does.
    pub hold_opens: bool,
    /// Whether the list keeps all of its columns where they don't fit and scrolls sideways, off by default: columns are left
    /// out.
    pub keep_columns: bool,
}

/// Who finds names and tells folder sizes besides Glint's own index and the disk.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct InstantSettings {
    /// Whether an Everything that runs on the PC is asked first, off by default.
    pub everything: bool,
}

/// How the lists show an item's name, and when the box for it opens without a command for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NamingSettings {
    /// Whether a file's name is there without its extension, off by default
    /// ([`without_extension`](crate::shown_name::without_extension)).
    pub hides_extensions: bool,
    /// Whether it does on an archive that was just made, on by default. Off, the archive is only selected.
    pub new_archives: bool,
    /// Whether it does on a slow second click on the name of the one item selected, on by default.
    pub slow_click: bool,
}

impl Default for NamingSettings {
    fn default() -> Self {
        Self {
            hides_extensions: false,
            new_archives: true,
            slow_click: true,
        }
    }
}

/// What happens around packing files into an archive.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ArchiveSettings {
    /// Whether the files go to the Recycle Bin once the archive that holds them was checked, off by default. Those that
    /// were cut or moved into one always do.
    pub deletes_originals: bool,
    /// Whether a new one is made in the folder of the other pane, while there is one, off by default. Otherwise it is
    /// made beside the files.
    pub in_other_pane: bool,
    /// Whether a double-click and Enter open one with the app that Windows has for it, off by default. Otherwise it opens
    /// like a folder.
    pub in_their_app: bool,
}

/// What Quick Look does when Space opens it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QuickLookSettings {
    /// Whether a song or a video starts playing at once, on by default.
    pub plays: bool,
    /// Whether it has a window to itself, off by default. Otherwise it is over Glint's.
    pub own_window: bool,
}

/// What Properties open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PropertiesSettings {
    /// Whether it is Glint's own window, on by default. Otherwise it is Windows'.
    pub own_window: bool,
}

/// Which menu a right-click opens on files, folders and drives, except in the sidebar.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RightClickSettings {
    /// Whether it is Windows' own, where Windows has one, and Glint's with Shift held; off by default, which is the other
    /// way around.
    pub windows_first: bool,
    /// Whether Windows' own menu always has what its apps add only while Shift is held, off by default, as in File Explorer.
    pub extended: bool,
    /// Whether Glint's own may go past the edges of its window, off by default.
    pub past_window: bool,
}

/// What previews show of videos.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct VideoSettings {
    /// Whether one shows its cover until it is played, off by default. Quick Look shows the video itself while it plays
    /// what it opens ([`QuickLookSettings::plays`]).
    pub covers: bool,
}

/// What previews let a person do with a text.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TextSettings {
    /// Whether it can be changed and saved there, off by default.
    pub edited: bool,
}

/// How the two panes look side by side.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PanesSettings {
    /// Whether each pane has its folder's path over its files, off by default.
    pub paths: bool,
}

/// New tabs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TabSettings {
    /// Whether one that is opened for a folder (with the middle button, by a key or from a menu) is shown at once rather
    /// than beside the one in front, off by default.
    pub new_in_front: bool,
    /// What one shows that is opened for no folder.
    pub opens_at: NewTabAt,
    /// The folder of [`NewTabAt::Picked`], empty until one is picked.
    pub folder: PathBuf,
}

/// What happens while files are dragged over the folders.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DragSettings {
    /// Whether a folder in the list, the grid or the columns opens once files rest on it, on by default.
    pub opens_folders: bool,
}

/// What This PC shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThisPcSettings {
    /// Whether Home, Desktop, Documents and the others are over the drives, on by default.
    pub folders: bool,
}

/// What Recent lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecentSettings {
    /// Whether Glint notes the files it opens, and the ones that other programs open or save through its dialog, in a
    /// list of its own, on by default. Off, Recent lists only what Windows keeps.
    pub keeps: bool,
}

/// How Glint starts and stays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StartupSettings {
    /// Reopen last time's tabs and panes; `start_folder` when there are none.
    pub restore_tabs: bool,
    /// Whether closing the window leaves Glint running in the tray, off by default.
    pub keep_in_tray: bool,
    /// Whether Glint starts when the user signs in to Windows, off by default. It takes effect only with
    /// `keep_in_tray`.
    pub start_with_windows: bool,
}

impl Default for StartupSettings {
    fn default() -> Self {
        Self {
            restore_tabs: true,
            keep_in_tray: false,
            start_with_windows: false,
        }
    }
}

/// Glint's icon in the tray.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TraySettings {
    /// Whether Glint keeps running without its icon, off by default. It takes effect only with
    /// [`StartupSettings::keep_in_tray`].
    pub hide_icon: bool,
}

/// The sidebar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SidebarSettings {
    /// The sidebar's folder tree: drives, Quick access and pinned folders open to show their folders.
    pub folder_tree: bool,
    /// The tree opens down to the folder shown, as File Explorer's "Expand to open folder".
    pub tree_follows: bool,
    /// The sidebar's Quick access as tiles, two to a line; off, one place a line, each with the folder tree's
    /// arrow.
    pub sidebar_tiles: bool,
}

impl Default for SidebarSettings {
    fn default() -> Self {
        Self {
            folder_tree: true,
            tree_follows: false,
            sidebar_tiles: true,
        }
    }
}

/// The folders under the sidebar's places, which open in it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TreeSettings {
    /// Whether a click on one goes to it. Off by default: a click shows the folders in it, and the tab stays where it is.
    pub click_opens: bool,
}

/// The folders that cloud drives (iCloud Drive, Google Drive…) keep on this PC.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CloudSettings {
    /// Whether they are in the sidebar, under This PC, off by default.
    pub in_sidebar: bool,
}

/// The room the sidebar takes from the files.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RailSettings {
    /// Whether it is a strip of icons that opens over the files while the pointer is on it, off by default.
    pub opens_on_hover: bool,
    /// Whether the buttons at its foot are icons side by side, off by default: each is a row with its name.
    pub compact_footer: bool,
}

/// What of the window is hidden. A theme that is put on changes nothing of it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct HiddenSettings {
    /// Whether the head over the files is, with the folder's name, off by default.
    pub head: bool,
    /// Whether the heads of the list's columns are, and the row over the grid that sorts it, off by default.
    pub column_heads: bool,
    /// Whether the toolbar is, off by default.
    pub toolbar: bool,
}

/// What the bar under the files says.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[expect(clippy::struct_excessive_bools, reason = "each is a switch of its own")]
pub struct StatusSettings {
    /// Whether it leaves out how long things took, off by default.
    pub hide_times: bool,
    /// Whether it leaves out the buttons for what is selected, off by default.
    pub hide_buttons: bool,
    /// The dates of the one selected item that it says.
    pub dates: StatusDates,
    /// Whether the notices are on it and not over the files, off by default.
    pub notices: bool,
    /// How it counts the items.
    pub counts: StatusCounts,
    /// Whether the list and the grid have a button each at its end, off by default.
    pub view_buttons: bool,
}

/// How the titles of groups stand out among the files.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GroupTitles {
    /// In small letters, over a quiet line.
    #[default]
    Small,
    /// As large as the files' names and in the accent color, over a line of that.
    Accent,
    /// As large as the files' names, on a band of the accent color.
    Band,
}

/// How the bar under the files counts the items.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StatusCounts {
    /// "56 items · 1 hidden item · 12 selected items".
    #[default]
    Words,
    /// The selected, all and the hidden ones: "12 / 56 / 1".
    Numbers,
}

/// The dates of the one selected item that the bar under the files says, none by default.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "SavedDates", into = "SavedDates")]
pub struct StatusDates {
    /// Whether it says when the item was made.
    pub created: bool,
    /// Whether it says when the item was changed.
    pub modified: bool,
}

/// [`StatusDates`] as the file has them. Up to 1.3 they were one switch, whose answer still stands for both.
#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum SavedDates {
    Both(bool),
    Only(OneDate),
}

/// The one date that is said, without the other.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum OneDate {
    Created,
    Modified,
}

impl From<SavedDates> for StatusDates {
    fn from(saved: SavedDates) -> Self {
        let (created, modified) = match saved {
            SavedDates::Both(on) => (on, on),
            SavedDates::Only(OneDate::Created) => (true, false),
            SavedDates::Only(OneDate::Modified) => (false, true),
        };
        Self { created, modified }
    }
}

impl From<StatusDates> for SavedDates {
    fn from(dates: StatusDates) -> Self {
        match (dates.created, dates.modified) {
            (true, false) => Self::Only(OneDate::Created),
            (false, true) => Self::Only(OneDate::Modified),
            (on, _) => Self::Both(on),
        }
    }
}

/// What the title bar has besides the address or the tabs.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TitleBarSettings {
    /// Whether there is a button that turns Glint light or dark, for whoever makes a theme, off by default.
    pub mode_switch: bool,
    /// Whether the toolbar is beside the address, as symbols and in a low row, wherever the style has it, off by default. A
    /// window too narrow for both has it where the style does.
    pub one_row: bool,
}

/// Which files and folders are shown by the icon that Windows has for them, as File Explorer shows them, in the place of
/// Glint's own picture.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WindowsIcons {
    /// Whether folders are, off by default. Whichever way it is, one that was given an icon in Windows has that.
    pub folders: bool,
    /// Whether any files are, by the icon of their type, off by default.
    pub on: bool,
    /// The extensions of those that are, in lower case and without the dot. All are while there is none.
    pub types: Vec<String>,
}

impl WindowsIcons {
    /// Whether the files with this `extension` are, in lower case and without its dot. Programs and shortcuts have icons of
    /// their own, which they are shown by anyway.
    #[must_use]
    pub fn has(&self, extension: &str) -> bool {
        self.on
            && !extension.is_empty()
            && !brings_an_icon(extension)
            && (self.types.is_empty() || self.types.iter().any(|of| of == extension))
    }

    /// The extensions that someone wrote as `text`, such as "docx, *.xlsx": a space, or a comma or a semicolon of any
    /// language, is between two of them. What no name ends like is left out.
    pub fn written(text: &str) -> impl Iterator<Item = String> {
        let ending = |of: &str| of.rsplit_once('.').map_or(of, |(_, ending)| ending).to_owned();
        text.split(|c: char| c.is_whitespace() || ",;،؛，；、".contains(c))
            .filter_map(move |of| extension(&ending(of)).ok())
    }
}

/// The sidebar's Pinned section.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PinnedSettings {
    /// Whether its folders and files are tiles, two to a line, as [`SidebarSettings::sidebar_tiles`] says of Quick access. Off by default.
    pub tiles: bool,
}

/// How much higher or lower some rows are than the theme has them ([issue
/// 235](https://github.com/shadijhade/glint/issues/235)). None is by default.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RowHeights {
    /// The files' in the list.
    pub files: Steps,
    /// The places' in the sidebar.
    pub places: Steps,
    /// The tabs'.
    pub tabs: Steps,
}

impl RowHeights {
    /// All as the theme has them.
    pub const USUAL: Self = Self {
        files: Steps::NONE,
        places: Steps::NONE,
        tabs: Steps::NONE,
    };
}

/// So many steps up, or down below zero: 2 pixels each at the usual text size. More or fewer than there can be, which only an
/// edited file has, are the most or the fewest.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "i64", into = "i8")]
pub struct Steps(i8);

impl Steps {
    /// Neither up nor down.
    pub const NONE: Self = Self(0);
    /// The fewest there can be.
    pub const LEAST: i8 = -4;
    /// The most there can be.
    pub const MOST: i8 = 16;

    /// `steps`, as far as they can go.
    #[must_use]
    pub fn new(steps: i8) -> Self {
        Self(steps.clamp(Self::LEAST, Self::MOST))
    }

    /// How many there are.
    #[must_use]
    pub const fn get(self) -> i8 {
        self.0
    }

    /// How far they go, in rems.
    #[must_use]
    pub fn rems(self) -> f32 {
        f32::from(self.0) / 8.
    }
}

impl From<i64> for Steps {
    fn from(steps: i64) -> Self {
        let steps = steps.clamp(Self::LEAST.into(), Self::MOST.into());
        Self::new(i8::try_from(steps).unwrap_or_default())
    }
}

impl From<Steps> for i8 {
    fn from(steps: Steps) -> Self {
        steps.0
    }
}

/// Which of the sidebar's sections of drives are tiles, two to a line, as [`SidebarSettings::sidebar_tiles`] says of Quick
/// access. Neither is by default.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DriveTileSettings {
    /// Whether what is under This PC is: the drives and the Recycle Bin.
    pub this_pc: bool,
    /// Whether what is under Network is: the drives, the shares and the folders on other computers.
    pub network: bool,
}

/// Copying, moving and deleting without the queue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TransferSettings {
    /// Glint copies and moves what it can itself, and leaves the rest to Windows.
    pub fast: bool,
    /// A window of Glint's shows how far Windows is with what is left to it, in the place of Windows' own.
    pub own_progress: bool,
    /// The same window shows what other programs have Windows copy, move and delete, and asks before a delete.
    pub others_progress: bool,
}

impl Default for TransferSettings {
    fn default() -> Self {
        Self {
            fast: true,
            own_progress: true,
            others_progress: false,
        }
    }
}

/// Copying and deleting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileOpSettings {
    /// Copies and moves go through Glint's copy queue rather than Windows' copy dialog.
    pub copy_queue: bool,
    /// The queue reads each copy back to check it against its original.
    pub verify_copies: bool,
    /// Ask before moving to the Recycle Bin.
    pub confirm_delete: bool,
}

/// Deleting for good.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ForGoodSettings {
    /// Ask before Shift+Delete does it, on by default.
    pub confirm: bool,
}

/// Cleaning up a folder: what the Clean up dialog keeps between runs. Saved as one object, `cleanup`, and only once
/// something differs from the default, so a file from before it stays as it was.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanupSettings {
    /// The kind the dialog picked last, by its name ("Big", "Junk"...). `None` before one was picked.
    pub last_kind: Option<String>,
    /// Paths or names the person never wants listed.
    pub keep: Vec<String>,
    /// Whether recycling what is chosen asks first, on by default.
    pub confirm_before_recycle: bool,
    /// The size in bytes at or above which a file counts as big. `None` uses the dialog's own threshold.
    pub big_at_least: Option<u64>,
    /// Whether the dialog looks ahead at what it will show, on by default.
    pub prefetch: bool,
}

impl Default for CleanupSettings {
    fn default() -> Self {
        CleanupSettings {
            last_kind: None,
            keep: Vec::new(),
            confirm_before_recycle: true,
            big_at_least: None,
            prefetch: true,
        }
    }
}

/// Comparing the two panes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CompareSettings {
    /// Whether the pane comparison includes subfolders, off by default.
    pub subfolders: bool,
    /// Whether the pane comparison reads file contents when sizes and dates don't settle it, off by default.
    pub contents: bool,
}

/// The app itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AppSettings {
    /// Updates download in the background and install on quitting Glint or after a start with Windows (Settings →
    /// About); off, Glint only says a new version is out.
    pub auto_update: bool,
    /// Subtle tactile cues on Precision Touchpads (zoom detents, boundary bumps, File Basket snaps, checksum match).
    pub haptics: bool,
    /// What XYplorer's `tag.dat` gains comes into Glint when Glint starts or comes to the front.
    /// Off until chosen.
    pub follow_xyplorer: bool,
}

/// What the text search skips until the user says otherwise: build output and dependencies, binary formats, lock files.
fn default_exclusions() -> Vec<String> {
    [
        // Folders
        "node_modules",
        ".git",
        "dist",
        "build",
        "bin",
        "obj",
        ".vs",
        ".idea",
        "__pycache__",
        ".cache",
        "vendor",
        "packages",
        ".nuget",
        "coverage",
        // Binary/Executable files
        "*.exe",
        "*.dll",
        "*.so",
        "*.dylib",
        "*.pdb",
        "*.lib",
        "*.a",
        "*.o",
        // Images
        "*.png",
        "*.jpg",
        "*.jpeg",
        "*.gif",
        "*.ico",
        "*.svg",
        "*.webp",
        "*.bmp",
        // Archives
        "*.zip",
        "*.rar",
        "*.7z",
        "*.tar",
        "*.gz",
        // Other binary formats
        "*.pdf",
        "*.woff",
        "*.woff2",
        "*.ttf",
        "*.eot",
        // Lock files
        "package-lock.json",
        "yarn.lock",
        "pnpm-lock.yaml",
    ]
    .iter()
    .map(|s| (*s).to_string())
    .collect()
}

/// The patterns "Rename as" offers until others are chosen.
const QUICK_RENAMES: [&str; 3] = [
    "{now:yyyyMMdd}_{name}",
    "{now:yyyyMMdd_HHmm}_{name}",
    "{name}_{now:yyyyMMdd}",
];

/// How a list is sorted until somebody sorts it.
const BY_NAME: Sort = Sort {
    key: SortKey::Name,
    desc: false,
};

impl Default for Settings {
    #[expect(clippy::too_many_lines, reason = "one line for each setting")]
    fn default() -> Self {
        let strings = |items: &[&str]| items.iter().map(|s| (*s).to_string()).collect::<Vec<String>>();
        Settings {
            language: None,
            theme: Theme::System,
            backdrop: Backdrop::Solid,
            accent: Accent::Glint,
            font_size: FontSize::Medium,
            text_weight: TextWeight::default(),
            font: String::new(),
            head_font: String::new(),
            code_font: String::new(),
            number_font: String::new(),
            interface_size: InterfaceSize::default(),
            wallpaper: WallpaperSettings::default(),
            style: Style::default(),
            themes: Vec::new(),
            max_results: Some(10000),
            editor_path: PathBuf::new(),
            exclusions: default_exclusions(),
            max_history_items: 1000,
            start_folder: StartFolder::Home,
            picked_start_folder: PathBuf::new(),
            show_hidden: false,
            folders_at: FoldersAt::First,
            group_by: GroupBy::None,
            list_columns: vec![ColumnId::Modified, ColumnId::Type, ColumnId::Size],
            gallery_folders: Vec::new(),
            view: ViewMode::default(),
            tile_size: TileSize::Medium,
            sort: BY_NAME,
            find_respect_ignore: false,
            find_max_results: Some(50000),
            find_exclusions: strings(&["node_modules", ".git"]),
            instant: InstantSettings::default(),
            quick_shortcut: Some("Ctrl+Alt+F".to_string()),
            shortcuts: Shortcuts::default(),
            columns: ColumnWidths::default(),
            preview_width: None,
            preview_place: PreviewPlace::default(),
            preview_height: None,
            sidebar_width: None,
            dual_split: None,
            growth_days: 7,
            labels: default_labels(),
            sidebar_folded: Vec::new(),
            sidebar_hidden: Vec::new(),
            sidebar_order: Vec::new(),
            sidebar_foot_order: Vec::new(),
            quick_renames: strings(&QUICK_RENAMES),
            quick_folders: strings(&["{now:yyyy-MM-dd}", "{now:yyyyMMdd_HHmm}"]),
            custom_commands: Vec::new(),
            menu_rows: MenuRows::default(),
            text_search: TextSearchSettings::default(),
            preview: PreviewSettings {
                show_preview_pane: true,
                list_thumbnails: true,
                windows_previewers: true,
            },
            strip: StripSettings::default(),
            marks: MarkSettings::default(),
            folder: FolderSettings {
                per_folder_views: true,
                show_readme: true,
                readme_open: false,
            },
            grid: GridSettings::default(),
            thumbnails: ThumbnailSettings::default(),
            list: ListSettings::default(),
            naming: NamingSettings::default(),
            archives: ArchiveSettings::default(),
            quick_look: QuickLookSettings {
                plays: true,
                own_window: false,
            },
            properties: PropertiesSettings { own_window: true },
            right_click: RightClickSettings::default(),
            videos: VideoSettings::default(),
            texts: TextSettings::default(),
            panes: PanesSettings::default(),
            tabs: TabSettings::default(),
            this_pc: ThisPcSettings { folders: true },
            drag: DragSettings { opens_folders: true },
            recent: RecentSettings { keeps: true },
            startup: StartupSettings::default(),
            tray: TraySettings::default(),
            file_dialogs: FileDialogSettings::default(),
            sidebar: SidebarSettings::default(),
            tree: TreeSettings::default(),
            clouds: CloudSettings::default(),
            rail: RailSettings::default(),
            hides: HiddenSettings::default(),
            status: StatusSettings::default(),
            title_bar: TitleBarSettings::default(),
            windows_icons: WindowsIcons::default(),
            pinned: PinnedSettings::default(),
            drive_tiles: DriveTileSettings::default(),
            row_heights: RowHeights::default(),
            transfers: TransferSettings::default(),
            file_ops: FileOpSettings {
                copy_queue: false,
                verify_copies: true,
                confirm_delete: false,
            },
            for_good: ForGoodSettings { confirm: true },
            cleanup: CleanupSettings::default(),
            compare: CompareSettings::default(),
            app: AppSettings {
                auto_update: true,
                haptics: true,
                follow_xyplorer: false,
            },
        }
    }
}

/// Whether a setting isn't at its default any more.
fn is_chosen<T: Default + PartialEq>(value: &T) -> bool {
    *value != T::default()
}

/// Writes a switch that is on by default, and that the file says nothing of while it is on.
///
/// # Errors
///
/// When `out` can't take the field.
fn write_switched_off<S>(out: &mut S, name: &'static str, on: bool) -> Result<(), S::Error>
where
    S: serde::ser::SerializeStruct,
{
    if on { Ok(()) } else { out.serialize_field(name, &on) }
}

/// Writes a setting that the file says nothing of while it is at its default.
///
/// # Errors
///
/// When `out` can't take the field.
fn write_chosen<S, T>(out: &mut S, name: &'static str, value: &T) -> Result<(), S::Error>
where
    S: serde::ser::SerializeStruct,
    T: Serialize + Default + PartialEq,
{
    if is_chosen(value) {
        out.serialize_field(name, value)
    } else {
        out.skip_field(name)
    }
}

impl Settings {
    /// The head over the files as it is drawn: the theme's, or none while it is hidden.
    #[must_use]
    pub const fn head(&self) -> Head {
        let head = self.style.head;
        let size = if self.hides.head { HeadSize::Hidden } else { head.size };
        Head { size, ..head }
    }

    /// Has files and folders say what they take up on the disk too, or no longer. The columns that folders without their own
    /// show get the one for it, or lose it.
    pub fn say_on_disk(&mut self, on: bool) {
        self.list.on_disk = on;
        self.list_columns.retain(|column| *column != ColumnId::OnDisk);
        if on {
            self.list_columns = with_column(&self.list_columns, ColumnId::OnDisk);
        }
    }

    /// Where the toolbar is, or `None` while it is hidden.
    #[must_use]
    pub const fn bar_at(&self) -> Option<BarAt> {
        if self.hides.toolbar {
            None
        } else {
            Some(self.style.bar_at())
        }
    }

    /// How many of the settings that a file says nothing of while they are at their default aren't.
    fn chosen(&self) -> usize {
        let chosen = [
            is_chosen(&self.language),
            is_chosen(&self.text_weight),
            is_chosen(&self.font),
            is_chosen(&self.head_font),
            is_chosen(&self.code_font),
            is_chosen(&self.number_font),
            is_chosen(&self.interface_size),
            is_chosen(&self.wallpaper),
            is_chosen(&self.style),
            is_chosen(&self.themes),
            is_chosen(&self.cleanup),
            is_chosen(&self.view),
            is_chosen(&self.preview_place),
            is_chosen(&self.preview_height),
            is_chosen(&self.sidebar_width),
            is_chosen(&self.sidebar_hidden),
            is_chosen(&self.sidebar_order),
            is_chosen(&self.sidebar_foot_order),
            self.rail.compact_footer,
            self.tree.click_opens,
            self.clouds.in_sidebar,
            self.rail.opens_on_hover,
            self.hides.head,
            self.hides.column_heads,
            self.hides.toolbar,
            self.status.hide_times,
            self.status.hide_buttons,
            is_chosen(&self.status.dates),
            self.status.notices,
            is_chosen(&self.status.counts),
            self.status.view_buttons,
            self.title_bar.mode_switch,
            self.title_bar.one_row,
            self.windows_icons.folders,
            self.windows_icons.on,
            is_chosen(&self.windows_icons.types),
            self.pinned.tiles,
            self.drive_tiles.this_pc,
            self.drive_tiles.network,
            is_chosen(&self.row_heights.files),
            is_chosen(&self.row_heights.places),
            is_chosen(&self.row_heights.tabs),
            is_chosen(&self.custom_commands),
            is_chosen(&self.menu_rows),
            is_chosen(&self.shortcuts),
            !self.transfers.fast,
            !self.transfers.own_progress,
            self.transfers.others_progress,
            !self.grid.folder_pictures,
            self.grid.pictures_in_front,
            !self.grid.names,
            self.grid.wide_folders,
            self.grid.zoom_keeps_view,
            self.thumbnails.type_icons,
            self.list.stripes,
            !self.quick_look.plays,
            self.quick_look.own_window,
            !self.properties.own_window,
            self.right_click.windows_first,
            self.right_click.extended,
            self.right_click.past_window,
            self.videos.covers,
            self.texts.edited,
            self.panes.paths,
            self.tabs.new_in_front,
            is_chosen(&self.tabs.opens_at),
            is_chosen(&self.tabs.folder),
            is_chosen(&self.picked_start_folder),
            !self.this_pc.folders,
            !self.drag.opens_folders,
            !self.recent.keeps,
            !self.for_good.confirm,
            self.list.double_click_up,
            self.list.on_disk,
            self.list.network_sizes,
            self.list.group_downloads,
            is_chosen(&self.list.group_titles),
            self.list.hold_opens,
            self.list.keep_columns,
            self.instant.everything,
            self.naming.hides_extensions,
            !self.naming.new_archives,
            !self.naming.slow_click,
            self.archives.deletes_originals,
            self.archives.in_other_pane,
            self.archives.in_their_app,
            self.tray.hide_icon,
            is_chosen(&self.file_dialogs),
            self.marks.ribbons,
            self.marks.drag,
            self.marks.names,
        ];
        chosen.iter().filter(|chosen| **chosen).count()
    }

    /// The sidebar's part of the file: what it shows, in which order, and how it looks.
    ///
    /// # Errors
    ///
    /// When `out` can't take a field.
    fn write_sidebar<S>(&self, out: &mut S) -> Result<(), S::Error>
    where
        S: serde::ser::SerializeStruct,
    {
        out.serialize_field("sidebarTiles", &self.sidebar.sidebar_tiles)?;
        out.serialize_field("sidebarFolded", &self.sidebar_folded)?;
        write_chosen(out, "sidebarHidden", &self.sidebar_hidden)?;
        write_chosen(out, "sidebarOrder", &self.sidebar_order)?;
        write_chosen(out, "sidebarFootOrder", &self.sidebar_foot_order)?;
        write_chosen(out, "compactFooter", &self.rail.compact_footer)?;
        write_chosen(out, "sidebarClouds", &self.clouds.in_sidebar)?;
        write_chosen(out, "sidebarOpensOnHover", &self.rail.opens_on_hover)
    }

    /// What the file has of copying, moving and deleting.
    ///
    /// # Errors
    ///
    /// When `out` can't take a field.
    fn write_transfers<S>(&self, out: &mut S) -> Result<(), S::Error>
    where
        S: serde::ser::SerializeStruct,
    {
        out.serialize_field("copyQueue", &self.file_ops.copy_queue)?;
        write_switched_off(out, "fastMoves", self.transfers.fast)?;
        write_switched_off(out, "ownProgress", self.transfers.own_progress)?;
        write_chosen(out, "othersProgress", &self.transfers.others_progress)?;
        out.serialize_field("verifyCopies", &self.file_ops.verify_copies)
    }

    /// What the file has of the list, of the box for an item's name and of packing files into archives.
    ///
    /// # Errors
    ///
    /// When `out` can't take a field.
    fn write_list_and_names<S>(&self, out: &mut S) -> Result<(), S::Error>
    where
        S: serde::ser::SerializeStruct,
    {
        write_chosen(out, "doubleClickUp", &self.list.double_click_up)?;
        write_chosen(out, "sizeOnDisk", &self.list.on_disk)?;
        write_chosen(out, "networkFolderSizes", &self.list.network_sizes)?;
        write_chosen(out, "groupDownloads", &self.list.group_downloads)?;
        write_chosen(out, "groupTitles", &self.list.group_titles)?;
        write_chosen(out, "holdOpens", &self.list.hold_opens)?;
        write_chosen(out, "keepColumns", &self.list.keep_columns)?;
        write_chosen(out, "hideExtensions", &self.naming.hides_extensions)?;
        write_switched_off(out, "nameNewArchives", self.naming.new_archives)?;
        write_switched_off(out, "slowClickRenames", self.naming.slow_click)?;
        write_chosen(out, "archivesDeleteOriginals", &self.archives.deletes_originals)?;
        write_chosen(out, "archivesInOtherPane", &self.archives.in_other_pane)?;
        write_chosen(out, "archivesInTheirApp", &self.archives.in_their_app)
    }
}

impl Serialize for Settings {
    #[expect(clippy::too_many_lines, reason = "one line for each setting")]
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct as _;
        let fields = 52 + self.chosen();
        let mut out = serializer.serialize_struct("Settings", fields)?;
        write_chosen(&mut out, "language", &self.language.map(Language::code))?;
        out.serialize_field("theme", &self.theme)?;
        out.serialize_field("backdrop", saved_backdrop(self.backdrop))?;
        out.serialize_field("accent", &self.accent)?;
        out.serialize_field("fontSize", &self.font_size)?;
        write_chosen(&mut out, "textWeight", &self.text_weight)?;
        write_chosen(&mut out, "font", &self.font)?;
        write_chosen(&mut out, "headFont", &self.head_font)?;
        write_chosen(&mut out, "codeFont", &self.code_font)?;
        write_chosen(&mut out, "numberFont", &self.number_font)?;
        write_chosen(&mut out, "interfaceSize", &self.interface_size)?;
        write_chosen(&mut out, "wallpaper", &self.wallpaper)?;
        write_chosen(&mut out, "style", &self.style)?;
        write_chosen(&mut out, "themes", &self.themes)?;
        out.serialize_field("showLineNumbers", &self.text_search.show_line_numbers)?;
        out.serialize_field("maxResults", &self.max_results)?;
        out.serialize_field("editorPath", &PathOut(&self.editor_path))?;
        out.serialize_field("exclusions", &self.exclusions)?;
        out.serialize_field("saveSearchHistory", &self.text_search.save_search_history)?;
        out.serialize_field("maxHistoryItems", &self.max_history_items)?;
        out.serialize_field("startFolder", &self.start_folder)?;
        if is_chosen(&self.picked_start_folder) {
            out.serialize_field("pickedStartFolder", &PathOut(&self.picked_start_folder))?;
        }
        out.serialize_field("restoreTabs", &self.startup.restore_tabs)?;
        out.serialize_field("showHidden", &self.show_hidden)?;
        out.serialize_field("foldersFirst", &self.folders_at)?;
        out.serialize_field("groupBy", &self.group_by)?;
        out.serialize_field("showPreviewPane", &self.preview.show_preview_pane)?;
        out.serialize_field("folderTree", &self.sidebar.folder_tree)?;
        out.serialize_field("treeFollows", &self.sidebar.tree_follows)?;
        write_chosen(&mut out, "treeClickOpens", &self.tree.click_opens)?;
        out.serialize_field("perFolderViews", &self.folder.per_folder_views)?;
        out.serialize_field("listColumns", &self.list_columns)?;
        out.serialize_field("galleryFolders", &PathsOut(&self.gallery_folders))?;
        self.write_transfers(&mut out)?;
        out.serialize_field("listThumbnails", &self.preview.list_thumbnails)?;
        write_chosen(&mut out, "view", &self.view)?;
        out.serialize_field("tileSize", &self.tile_size)?;
        write_switched_off(&mut out, "folderPictures", self.grid.folder_pictures)?;
        write_chosen(&mut out, "folderPicturesInFront", &self.grid.pictures_in_front)?;
        write_switched_off(&mut out, "tileNames", self.grid.names)?;
        write_chosen(&mut out, "wideFolders", &self.grid.wide_folders)?;
        write_chosen(&mut out, "zoomKeepsView", &self.grid.zoom_keeps_view)?;
        write_chosen(&mut out, "thumbnailTypeIcons", &self.thumbnails.type_icons)?;
        write_chosen(&mut out, "listStripes", &self.list.stripes)?;
        write_switched_off(&mut out, "quickLookPlays", self.quick_look.plays)?;
        write_chosen(&mut out, "quickLookWindow", &self.quick_look.own_window)?;
        write_switched_off(&mut out, "ownProperties", self.properties.own_window)?;
        write_chosen(&mut out, "videoCovers", &self.videos.covers)?;
        write_chosen(&mut out, "textsEdited", &self.texts.edited)?;
        write_chosen(&mut out, "panePaths", &self.panes.paths)?;
        write_chosen(&mut out, "newTabsInFront", &self.tabs.new_in_front)?;
        write_chosen(&mut out, "newTabsOpen", &self.tabs.opens_at)?;
        if is_chosen(&self.tabs.folder) {
            out.serialize_field("newTabFolder", &PathOut(&self.tabs.folder))?;
        }
        write_switched_off(&mut out, "thisPcFolders", self.this_pc.folders)?;
        write_switched_off(&mut out, "dragOpensFolders", self.drag.opens_folders)?;
        write_switched_off(&mut out, "keepRecent", self.recent.keeps)?;
        out.serialize_field("confirmDelete", &self.file_ops.confirm_delete)?;
        write_switched_off(&mut out, "confirmDeleteForGood", self.for_good.confirm)?;
        write_chosen(&mut out, "cleanup", &self.cleanup)?;
        out.serialize_field("sort", &self.sort)?;
        out.serialize_field("findRespectIgnore", &self.find_respect_ignore)?;
        out.serialize_field("findMaxResults", &self.find_max_results)?;
        out.serialize_field("findExclusions", &self.find_exclusions)?;
        write_chosen(&mut out, "askEverything", &self.instant.everything)?;
        out.serialize_field("quickShortcut", &self.quick_shortcut)?;
        write_chosen(&mut out, "shortcuts", &self.shortcuts)?;
        out.serialize_field("keepInTray", &self.startup.keep_in_tray)?;
        write_chosen(&mut out, "hideTrayIcon", &self.tray.hide_icon)?;
        out.serialize_field("startWithWindows", &self.startup.start_with_windows)?;
        write_chosen(&mut out, "fileDialogs", &self.file_dialogs)?;
        out.serialize_field("compareSubfolders", &self.compare.subfolders)?;
        out.serialize_field("compareContents", &self.compare.contents)?;
        out.serialize_field("columns", &self.columns)?;
        out.serialize_field("previewWidth", &self.preview_width)?;
        write_chosen(&mut out, "previewPlace", &self.preview_place)?;
        write_chosen(&mut out, "previewHeight", &self.preview_height)?;
        write_chosen(&mut out, "sidebarWidth", &self.sidebar_width)?;
        out.serialize_field("dualSplit", &self.dual_split)?;
        out.serialize_field("growthDays", &self.growth_days)?;
        out.serialize_field("showReadme", &self.folder.show_readme)?;
        out.serialize_field("readmeOpen", &self.folder.readme_open)?;
        self.write_list_and_names(&mut out)?;
        out.serialize_field("autoUpdate", &self.app.auto_update)?;
        out.serialize_field("haptics", &self.app.haptics)?;
        out.serialize_field("labels", &self.labels)?;
        write_chosen(&mut out, "markRibbons", &self.marks.ribbons)?;
        write_chosen(&mut out, "markDrag", &self.marks.drag)?;
        write_chosen(&mut out, "markNames", &self.marks.names)?;
        out.serialize_field("followXyplorer", &self.app.follow_xyplorer)?;
        self.write_sidebar(&mut out)?;
        write_chosen(&mut out, "hideHead", &self.hides.head)?;
        write_chosen(&mut out, "hideColumnHeads", &self.hides.column_heads)?;
        write_chosen(&mut out, "hideToolbar", &self.hides.toolbar)?;
        write_chosen(&mut out, "hideTimes", &self.status.hide_times)?;
        write_chosen(&mut out, "hideStatusButtons", &self.status.hide_buttons)?;
        write_chosen(&mut out, "statusDates", &self.status.dates)?;
        write_chosen(&mut out, "statusCounts", &self.status.counts)?;
        write_chosen(&mut out, "statusViewButtons", &self.status.view_buttons)?;
        write_chosen(&mut out, "noticesInStatusBar", &self.status.notices)?;
        write_chosen(&mut out, "modeSwitch", &self.title_bar.mode_switch)?;
        write_chosen(&mut out, "oneRow", &self.title_bar.one_row)?;
        write_chosen(&mut out, "windowsFolderIcons", &self.windows_icons.folders)?;
        write_chosen(&mut out, "windowsIcons", &self.windows_icons.on)?;
        write_chosen(&mut out, "windowsIconTypes", &self.windows_icons.types)?;
        write_chosen(&mut out, "pinnedTiles", &self.pinned.tiles)?;
        write_chosen(&mut out, "thisPcTiles", &self.drive_tiles.this_pc)?;
        write_chosen(&mut out, "networkTiles", &self.drive_tiles.network)?;
        write_chosen(&mut out, "fileRowHeight", &self.row_heights.files)?;
        write_chosen(&mut out, "placeRowHeight", &self.row_heights.places)?;
        write_chosen(&mut out, "tabRowHeight", &self.row_heights.tabs)?;
        out.serialize_field("quickRenames", &self.quick_renames)?;
        out.serialize_field("quickFolders", &self.quick_folders)?;
        out.serialize_field("windowsPreviewers", &self.preview.windows_previewers)?;
        out.serialize_field("previewDetailsOpen", &self.strip.details_open)?;
        out.serialize_field("previewLabelsOpen", &self.strip.labels_open)?;
        write_chosen(&mut out, "customCommands", &self.custom_commands)?;
        write_chosen(&mut out, "menuRows", &self.menu_rows)?;
        write_chosen(&mut out, "windowsMenuFirst", &self.right_click.windows_first)?;
        write_chosen(&mut out, "windowsMenuExtended", &self.right_click.extended)?;
        write_chosen(&mut out, "menusPastWindow", &self.right_click.past_window)?;
        out.end()
    }
}

lenient_deserialize!(ColumnWidths {
    "name" => name,
    "date" => date,
    "type" => r#type,
    "size" => size,
    "ondisk" => on_disk,
    "taken" => taken,
    "dimensions" => dimensions,
    "width" => width,
    "height" => height,
    "duration" => duration,
    "framerate" => frame_rate,
    "artist" => artist,
    "album" => album,
    "label" => label,
    "tags" => tags,
    "comment" => comment,
    "plugins" => plugins,
});
lenient_deserialize!(CleanupSettings {
    "lastKind" => last_kind,
    "keep" => keep,
    "confirmBeforeRecycle" => confirm_before_recycle,
    "bigAtLeast" => big_at_least,
    "prefetch" => prefetch,
});

/// Reads the interface's language: the code of one that Settings offers. None is chosen for `null`, and for the
/// "system" that Glint wrote up to 0.12.
///
/// # Errors
///
/// When `value` is no text, or names no language that Settings offers.
fn read_language(value: serde_json::Value) -> Result<Option<Language>, serde_json::Error> {
    let code: Option<String> = serde_json::from_value(value)?;
    let Some(code) = code.filter(|code| code != "system") else {
        return Ok(None);
    };
    Language::from_code(&code)
        .filter(|language| Language::OFFERED.contains(language))
        .map(Some)
        .ok_or_else(|| serde::de::Error::custom(format_args!("{code}: no language of Glint's")))
}

/// What the file says of Mica that somebody chose. Up to 1.1 Mica was the default and every file said `mica`, chosen or not.
const CHOSEN_MICA: &str = "micaChosen";

/// The window's backdrop as the file says it.
const fn saved_backdrop(backdrop: Backdrop) -> &'static str {
    match backdrop {
        Backdrop::Mica => CHOSEN_MICA,
        Backdrop::Solid => "solid",
    }
}

/// Reads the window's backdrop. The `mica` of a file from up to 1.1 is a solid window: it was the default then, and once
/// it is chosen again the file says [`CHOSEN_MICA`].
///
/// # Errors
///
/// When `value` is no text, or names no backdrop.
fn read_backdrop(value: serde_json::Value) -> Result<Backdrop, serde_json::Error> {
    let name: String = serde_json::from_value(value)?;
    match name.as_str() {
        CHOSEN_MICA => Ok(Backdrop::Mica),
        "solid" | "mica" => Ok(Backdrop::Solid),
        _ => Err(serde::de::Error::custom(format_args!("{name}: no backdrop of Glint's"))),
    }
}

lenient_deserialize!(Settings {
    "language" => language with read_language,
    "theme" => theme,
    "backdrop" => backdrop with read_backdrop,
    "accent" => accent,
    "fontSize" => font_size,
    "textWeight" => text_weight,
    "font" => font,
    "headFont" => head_font,
    "codeFont" => code_font,
    "numberFont" => number_font,
    "interfaceSize" => interface_size,
    "wallpaper" => wallpaper,
    "style" => style,
    "themes" => themes,
    "showLineNumbers" => text_search.show_line_numbers,
    "maxResults" => max_results,
    "editorPath" => editor_path with path_json::deserialize,
    "exclusions" => exclusions,
    "saveSearchHistory" => text_search.save_search_history,
    "maxHistoryItems" => max_history_items,
    "startFolder" => start_folder,
    "pickedStartFolder" => picked_start_folder with path_json::deserialize,
    "restoreTabs" => startup.restore_tabs,
    "showHidden" => show_hidden,
    "foldersFirst" => folders_at,
    "groupBy" => group_by,
    "showPreviewPane" => preview.show_preview_pane,
    "folderTree" => sidebar.folder_tree,
    "treeFollows" => sidebar.tree_follows,
    "treeClickOpens" => tree.click_opens,
    "perFolderViews" => folder.per_folder_views,
    "listColumns" => list_columns,
    "galleryFolders" => gallery_folders with read_paths,
    "copyQueue" => file_ops.copy_queue,
    "fastMoves" => transfers.fast,
    "ownProgress" => transfers.own_progress,
    "othersProgress" => transfers.others_progress,
    "verifyCopies" => file_ops.verify_copies,
    "listThumbnails" => preview.list_thumbnails,
    "view" => view,
    "tileSize" => tile_size,
    "folderPictures" => grid.folder_pictures,
    "folderPicturesInFront" => grid.pictures_in_front,
    "tileNames" => grid.names,
    "wideFolders" => grid.wide_folders,
    "zoomKeepsView" => grid.zoom_keeps_view,
    "thumbnailTypeIcons" => thumbnails.type_icons,
    "listStripes" => list.stripes,
    "quickLookPlays" => quick_look.plays,
    "quickLookWindow" => quick_look.own_window,
    "ownProperties" => properties.own_window,
    "videoCovers" => videos.covers,
    "textsEdited" => texts.edited,
    "panePaths" => panes.paths,
    "newTabsInFront" => tabs.new_in_front,
    "newTabsOpen" => tabs.opens_at,
    "newTabFolder" => tabs.folder with path_json::deserialize,
    "thisPcFolders" => this_pc.folders,
    "dragOpensFolders" => drag.opens_folders,
    "keepRecent" => recent.keeps,
    "confirmDelete" => file_ops.confirm_delete,
    "confirmDeleteForGood" => for_good.confirm,
    "cleanup" => cleanup,
    "sort" => sort,
    "findRespectIgnore" => find_respect_ignore,
    "findMaxResults" => find_max_results,
    "findExclusions" => find_exclusions,
    "askEverything" => instant.everything,
    "quickShortcut" => quick_shortcut,
    "shortcuts" => shortcuts,
    "keepInTray" => startup.keep_in_tray,
    "hideTrayIcon" => tray.hide_icon,
    "startWithWindows" => startup.start_with_windows,
    "fileDialogs" => file_dialogs,
    "compareSubfolders" => compare.subfolders,
    "compareContents" => compare.contents,
    "columns" => columns,
    "previewWidth" => preview_width,
    "previewPlace" => preview_place,
    "previewHeight" => preview_height,
    "sidebarWidth" => sidebar_width,
    "dualSplit" => dual_split,
    "growthDays" => growth_days,
    "showReadme" => folder.show_readme,
    "readmeOpen" => folder.readme_open,
    "doubleClickUp" => list.double_click_up,
    "sizeOnDisk" => list.on_disk,
    "networkFolderSizes" => list.network_sizes,
    "groupDownloads" => list.group_downloads,
    "groupTitles" => list.group_titles,
    "holdOpens" => list.hold_opens,
    "keepColumns" => list.keep_columns,
    "hideExtensions" => naming.hides_extensions,
    "nameNewArchives" => naming.new_archives,
    "slowClickRenames" => naming.slow_click,
    "archivesDeleteOriginals" => archives.deletes_originals,
    "archivesInOtherPane" => archives.in_other_pane,
    "archivesInTheirApp" => archives.in_their_app,
    "autoUpdate" => app.auto_update,
    "haptics" => app.haptics,
    "labels" => labels,
    "markRibbons" => marks.ribbons,
    "markDrag" => marks.drag,
    "markNames" => marks.names,
    "followXyplorer" => app.follow_xyplorer,
    "sidebarTiles" => sidebar.sidebar_tiles,
    "sidebarFolded" => sidebar_folded,
    "sidebarHidden" => sidebar_hidden,
    "sidebarOrder" => sidebar_order,
    "sidebarFootOrder" => sidebar_foot_order,
    "compactFooter" => rail.compact_footer,
    "sidebarClouds" => clouds.in_sidebar,
    "sidebarOpensOnHover" => rail.opens_on_hover,
    "hideHead" => hides.head,
    "hideColumnHeads" => hides.column_heads,
    "hideToolbar" => hides.toolbar,
    "hideTimes" => status.hide_times,
    "hideStatusButtons" => status.hide_buttons,
    "statusDates" => status.dates,
    "statusCounts" => status.counts,
    "statusViewButtons" => status.view_buttons,
    "noticesInStatusBar" => status.notices,
    "modeSwitch" => title_bar.mode_switch,
    "oneRow" => title_bar.one_row,
    "windowsFolderIcons" => windows_icons.folders,
    "windowsIcons" => windows_icons.on,
    "windowsIconTypes" => windows_icons.types,
    "pinnedTiles" => pinned.tiles,
    "thisPcTiles" => drive_tiles.this_pc,
    "networkTiles" => drive_tiles.network,
    "fileRowHeight" => row_heights.files,
    "placeRowHeight" => row_heights.places,
    "tabRowHeight" => row_heights.tabs,
    "quickRenames" => quick_renames,
    "quickFolders" => quick_folders,
    "windowsPreviewers" => preview.windows_previewers,
    "previewDetailsOpen" => strip.details_open,
    "previewLabelsOpen" => strip.labels_open,
    "customCommands" => custom_commands with read_commands,
    "menuRows" => menu_rows,
    "windowsMenuFirst" => right_click.windows_first,
    "windowsMenuExtended" => right_click.extended,
    "menusPastWindow" => right_click.past_window,
});
