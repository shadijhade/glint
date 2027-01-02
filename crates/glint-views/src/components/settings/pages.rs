//! Settings' pages: what the list on the left offers, in groups, and which sections each page shows; and the
//! search that finds a setting by its words.
//!
//! Settings opens on the Overview; a section asked for (`open_at("settings-about")`) opens the page that has it. One
//! page is drawn at a time.
//!
//! [`find`] matches the words typed against each setting's name and the other words people use for it, every word
//! typed having to match the start of one of them. The entries name rows by the label they are drawn with
//! (`settings-row-<label>`), and a test checks every entry against its page.

use crate::components::keyed::keyed;
use crate::kit::prelude::*;
use crate::{actions, t};

/// A page of Settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Page {
    Overview,
    Themes,
    Appearance,
    Layout,
    Scenery,
    Wallpaper,
    Files,
    Preview,
    Copying,
    Labels,
    Menu,
    Shortcuts,
    History,
    Cleanup,
    Instant,
    Quick,
    Find,
    Tools,
    Windows,
    About,
}

/// The groups of the list on the left, each under a small heading.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Start,
    Look,
    Browse,
    Search,
    Glint,
}

impl Group {
    /// The heading over the group; none over the first.
    #[must_use]
    pub fn heading(self) -> Option<SharedString> {
        match self {
            Group::Start => None,
            Group::Look => Some(t!("Look")),
            Group::Browse => Some(t!("Browse")),
            Group::Search => Some(t!("Search")),
            Group::Glint => Some(t!("Glint")),
        }
    }
}

impl Page {
    /// Every page, in the list's order.
    pub const ALL: [Page; 20] = [
        Page::Overview,
        Page::Themes,
        Page::Appearance,
        Page::Layout,
        Page::Scenery,
        Page::Wallpaper,
        Page::Files,
        Page::Preview,
        Page::Copying,
        Page::Labels,
        Page::Menu,
        Page::Shortcuts,
        Page::History,
        Page::Cleanup,
        Page::Instant,
        Page::Quick,
        Page::Find,
        Page::Tools,
        Page::Windows,
        Page::About,
    ];

    /// The page's id (after `settings-nav-`), the same as its first section's.
    #[must_use]
    pub fn slot(self) -> &'static str {
        match self {
            Page::Overview => "overview",
            Page::Themes => "themes",
            Page::Appearance => "appearance",
            Page::Layout => "layout",
            Page::Scenery => "scene",
            Page::Wallpaper => "wallpaper",
            Page::Files => "files",
            Page::Preview => "preview",
            Page::Copying => "copying",
            Page::Labels => "labels",
            Page::Menu => "context-menu",
            Page::Shortcuts => "shortcuts",
            Page::History => "history",
            Page::Cleanup => "cleanup",
            Page::Instant => "instant-search",
            Page::Find => "find-files-by-name",
            Page::Quick => "quick-search",
            Page::Tools => "tools",
            Page::Windows => "file-explorer",
            Page::About => "about",
        }
    }

    /// Its name in the list.
    #[must_use]
    pub fn name(self) -> SharedString {
        match self {
            Page::Overview => t!("Overview"),
            Page::Themes => t!("Themes"),
            Page::Appearance => t!("Appearance"),
            Page::Layout => t!("Layout"),
            Page::Scenery => t!("Scenery"),
            Page::Wallpaper => t!("Wallpapers"),
            Page::Files => t!("Files"),
            Page::Preview => t!("Preview"),
            Page::Copying => t!("Copying and deleting"),
            Page::Labels => t!("Labels"),
            Page::Menu => t!("Right-click menu"),
            Page::Shortcuts => t!("Keyboard shortcuts"),
            Page::History => t!("History"),
            Page::Cleanup => t!("Clean up"),
            Page::Instant => t!("Instant search"),
            Page::Find => t!("Find files"),
            Page::Quick => t!("Quick search"),
            Page::Tools => t!("Tools"),
            Page::Windows => t!("Windows"),
            Page::About => t!("About"),
        }
    }

    /// Its sign in the list and at the top of the page.
    #[must_use]
    pub fn icon(self) -> IconName {
        match self {
            Page::Overview => IconName::LayoutDashboard,
            Page::Themes => IconName::SwatchBook,
            Page::Appearance => IconName::Palette,
            Page::Layout => IconName::PanelsTopLeft,
            Page::Scenery => IconName::MountainSnow,
            Page::Wallpaper => IconName::Wallpaper,
            Page::Files => IconName::Files,
            Page::Preview => IconName::PanelRight,
            Page::Copying => IconName::Copy,
            Page::Labels => IconName::Tag,
            Page::Menu => IconName::MousePointerClick,
            Page::Shortcuts => IconName::Keyboard,
            Page::History => IconName::ClockArrowLeft,
            Page::Cleanup => IconName::BrushCleaning,
            Page::Instant => IconName::Zap,
            Page::Find => IconName::FileSearch,
            Page::Quick => IconName::Search,
            Page::Tools => IconName::Wrench,
            Page::Windows => IconName::AppWindow,
            Page::About => IconName::Info,
        }
    }

    /// The line under the page's title.
    #[must_use]
    pub fn about(self) -> SharedString {
        match self {
            Page::Overview => t!("How Glint is set up, and what could make it better"),
            Page::Themes => t!("Whole looks to put on in one press, the community's and your own"),
            Page::Appearance => t!("Light or dark, every color, and the font, size and weight of text"),
            Page::Layout => t!("Where the window's parts are, how large and how round, and how files are drawn"),
            Page::Scenery => t!("What is behind the window: a scene, a pattern, weather and light"),
            Page::Wallpaper => t!("Pictures behind Glint's window, when they change and the effects over them"),
            Page::Files => t!("What folders show, how they open, and the sidebar beside them"),
            Page::Preview => keyed("The preview pane, and Quick Look ({0})", &[&actions::QuickLook]),
            Page::Copying => t!("Who copies and moves, how it is checked, and what is asked first"),
            Page::Labels => t!("Colors, tags and comments on your files, and where they are kept"),
            Page::Menu => t!("Commands of your own, plugins, and names given in one press"),
            // For translators: under "Keyboard shortcuts", the title of a page of Settings.
            Page::Shortcuts => t!("The keys of every command, and your own in their place"),
            Page::History => t!("Where you've been, and what Glint remembers of it"),
            Page::Cleanup => t!("What Clean up asks, looks ahead at and leaves out"),
            Page::Instant => t!("Every drive's files found as you type, kept up to date as they change"),
            Page::Find => t!("Searching a folder by name and by what files say, and what to leave out"),
            Page::Quick => t!("A search box from anywhere, on a shortcut of yours"),
            Page::Tools => t!("The programs Glint drives, installed and kept up to date here"),
            Page::Windows => t!("Glint in the place of File Explorer, and of other programs' Open and Save dialogs"),
            Page::About => t!("Version, updates, your settings file and help"),
        }
    }

    #[must_use]
    pub fn group(self) -> Group {
        match self {
            Page::Overview => Group::Start,
            Page::Themes | Page::Appearance | Page::Layout | Page::Scenery | Page::Wallpaper => Group::Look,
            Page::Files
            | Page::Preview
            | Page::Copying
            | Page::Labels
            | Page::Menu
            | Page::Shortcuts
            | Page::History
            | Page::Cleanup => Group::Browse,
            Page::Instant | Page::Quick | Page::Find => Group::Search,
            Page::Tools | Page::Windows | Page::About => Group::Glint,
        }
    }

    /// The sections the page shows, in order (their ids after `settings-`).
    #[must_use]
    pub fn sections(self) -> &'static [&'static str] {
        match self {
            Page::Overview => &["overview"],
            Page::Themes => &["themes"],
            Page::Appearance => &["appearance", "colors", "text-colors", "sign-colors", "text", "touchpad"],
            Page::Layout => &[
                "layout",
                "row-heights",
                "hidden-parts",
                "status-bar",
                "folder-header",
                "toolbar",
                "corners",
                "surfaces",
                "file-look",
                "icons",
            ],
            Page::Scenery => &["scene", "pattern", "weather", "glow", "backdrop", "effects"],
            Page::Wallpaper => &["wallpaper"],
            Page::Files => &[
                "files",
                "listing",
                "grid",
                "file-icons",
                "renaming",
                "sidebar",
                "tabs",
                "panes",
                "this-pc",
                "gallery",
            ],
            Page::Preview => &["preview", "quick-look", "properties"],
            Page::Copying => &["copying", "deleting", "archives"],
            Page::Labels => &["labels", "label-signs", "marks"],
            Page::Menu => &["context-menu", "menu-rows", "windows-menu", "plugins", "quick-names"],
            Page::Shortcuts => &["shortcuts"],
            Page::History => &["history"],
            Page::Cleanup => &["cleanup"],
            Page::Instant => &["instant-search", "everything"],
            Page::Find => &["find-files-by-name", "search-text-ripgrep", "text-search-skips"],
            Page::Quick => &["quick-search", "background"],
            Page::Tools => &["tools"],
            Page::Windows => &["main-explorer", "file-explorer", "file-dialogs", "others-operations"],
            Page::About => &["about"],
        }
    }

    /// The page that shows `section` ("settings-about" or "about"), or whose id it is.
    #[must_use]
    pub fn of_section(section: &str) -> Option<Page> {
        let slot = section.strip_prefix("settings-").unwrap_or(section);
        Page::ALL
            .into_iter()
            .find(|page| page.slot() == slot || page.sections().contains(&slot))
    }
}

/// A setting search can find: the page it's on, the label its row is drawn with, and other words for it.
#[derive(Debug)]
pub struct Entry {
    pub page: Page,
    pub label: &'static str,
    pub words: &'static str,
}

const fn entry(page: Page, label: &'static str, words: &'static str) -> Entry {
    Entry { page, label, words }
}

/// The row of About that says where Glint keeps its settings.
const DATA_FOLDER: &str = glint_model::english!("Data folder");
/// A portable copy's own row beside it.
const KEEP_PASSWORDS: &str = glint_model::english!("Keep passwords on this PC");

/// Every setting search finds. The labels are the rows' own (English is the key of the words drawn), so a
/// row renamed in its page must be renamed here too, and a new switch needs an entry:
/// `search_brings_what_it_found_into_view_in_another_language` and
/// `search_finds_every_switch_that_settings_draws` say so.
pub const SEARCH: &[Entry] = &[
    // Themes
    entry(
        Page::Themes,
        glint_model::english!("Theme Studio"),
        "make edit customize theme colors stickers drawing create skin",
    ),
    entry(
        Page::Themes,
        glint_model::english!("As a file"),
        "theme json edit editor text code",
    ),
    entry(
        Page::Themes,
        glint_model::english!("Somebody's theme"),
        "import paste vscode windows terminal color scheme file",
    ),
    entry(
        Page::Themes,
        glint_model::english!("Community themes"),
        "download get gallery presets skins",
    ),
    entry(
        Page::Themes,
        glint_model::english!("Save this look"),
        "theme preset save own custom share export",
    ),
    entry(
        Page::Themes,
        glint_model::english!("Share a theme of yours"),
        "community preset submit publish github download skins",
    ),
    // Appearance
    entry(
        Page::Appearance,
        glint_model::english!("Theme"),
        "dark mode light mode colors night",
    ),
    entry(
        Page::Appearance,
        glint_model::english!("Theme switch in the title bar"),
        "dark mode light mode toggle button header maker creator studio",
    ),
    entry(
        Page::Appearance,
        glint_model::english!("Backdrop"),
        "mica transparency glass solid window desktop wallpaper",
    ),
    entry(
        Page::Appearance,
        glint_model::english!("Accent color"),
        "pink highlight colour windows color",
    ),
    entry(
        Page::Appearance,
        glint_model::english!("Interface size"),
        "bigger larger icons buttons zoom scale dpi 4k 5k monitor",
    ),
    entry(
        Page::Appearance,
        glint_model::english!("Interface language"),
        "translation locale speak words english german deutsch spanish español polish polski portuguese português brasil \
         turkish türkçe russian русский ukrainian українська hebrew עברית arabic العربية vietnamese tiếng việt chinese 简体中文 中文",
    ),
    entry(
        Page::Appearance,
        glint_model::english!("Touchpad haptics"),
        "haptics feedback touchpad vibration tactile",
    ),
    entry(
        Page::Appearance,
        glint_model::english!("Font"),
        "font family typeface letters sans serif",
    ),
    entry(
        Page::Appearance,
        glint_model::english!("Font of titles"),
        "heading header font family typeface letters",
    ),
    entry(
        Page::Appearance,
        glint_model::english!("Font of numbers"),
        "digits figures sizes dates counts font family typeface tabular",
    ),
    entry(
        Page::Appearance,
        glint_model::english!("Text size"),
        "font size bigger smaller zoom scale",
    ),
    entry(
        Page::Appearance,
        glint_model::english!("Text weight"),
        "font bold boldness semibold heavy thick",
    ),
    entry(
        Page::Appearance,
        glint_model::english!("Font for code"),
        "monospace mono typeface editor preview path",
    ),
    entry(
        Page::Appearance,
        glint_model::english!("Line numbers in preview"),
        "code lines numbers",
    ),
    entry(
        Page::Appearance,
        glint_model::english!("Window color"),
        "background title bar sidebar custom palette hex",
    ),
    entry(
        Page::Appearance,
        glint_model::english!("Title bar color"),
        "background top custom palette hex gradient",
    ),
    entry(
        Page::Appearance,
        glint_model::english!("Sidebar color"),
        "background rail custom palette hex gradient",
    ),
    entry(
        Page::Appearance,
        glint_model::english!("File list color"),
        "background sheet custom palette hex",
    ),
    entry(
        Page::Appearance,
        glint_model::english!("Header color"),
        "folder title background custom palette hex gradient",
    ),
    entry(
        Page::Appearance,
        glint_model::english!("Toolbar color"),
        "command bar background custom palette hex gradient",
    ),
    entry(
        Page::Appearance,
        glint_model::english!("Preview color"),
        "pane background custom palette hex gradient",
    ),
    entry(
        Page::Appearance,
        glint_model::english!("Menu color"),
        "background dialogs toolbar popup custom palette hex",
    ),
    entry(
        Page::Appearance,
        glint_model::english!("Text color"),
        "foreground font custom palette hex",
    ),
    entry(
        Page::Appearance,
        glint_model::english!("Second text color"),
        "foreground gray muted details custom palette hex",
    ),
    entry(
        Page::Appearance,
        glint_model::english!("Highlight color from"),
        "accent windows system follow",
    ),
    entry(
        Page::Appearance,
        glint_model::english!("Highlight color"),
        "accent selection custom palette hex",
    ),
    entry(
        Page::Appearance,
        glint_model::english!("Selection color"),
        "selected files mark custom palette hex gradient",
    ),
    entry(
        Page::Appearance,
        glint_model::english!("Line color"),
        "borders dividers custom palette hex",
    ),
    entry(
        Page::Appearance,
        glint_model::english!("Drive bar color"),
        "progress bars drives disk storage capacity used free space custom palette hex",
    ),
    entry(
        Page::Appearance,
        glint_model::english!("Folder color"),
        "folders icons yellow custom palette hex",
    ),
    entry(
        Page::Appearance,
        glint_model::english!("Red"),
        "icons kinds drives tags custom palette hex",
    ),
    entry(
        Page::Appearance,
        glint_model::english!("Orange"),
        "icons kinds drives tags custom palette hex",
    ),
    entry(
        Page::Appearance,
        glint_model::english!("Yellow"),
        "icons kinds drives tags custom palette hex",
    ),
    entry(
        Page::Appearance,
        glint_model::english!("Green"),
        "icons kinds drives tags custom palette hex",
    ),
    entry(
        Page::Appearance,
        glint_model::english!("Teal"),
        "icons kinds drives tags custom palette hex",
    ),
    entry(
        Page::Appearance,
        glint_model::english!("Blue"),
        "icons kinds drives tags custom palette hex",
    ),
    entry(
        Page::Appearance,
        glint_model::english!("Purple"),
        "icons kinds drives tags custom palette hex",
    ),
    entry(
        Page::Appearance,
        glint_model::english!("Pink"),
        "icons kinds drives tags custom palette hex",
    ),
    entry(
        Page::Scenery,
        glint_model::english!("Color of the light"),
        "glow gradient ambient tint",
    ),
    entry(
        Page::Scenery,
        glint_model::english!("Strength of the light"),
        "glow gradient ambient tint",
    ),
    entry(
        Page::Scenery,
        glint_model::english!("Shape of the light"),
        "lamp horizon corners glow gradient",
    ),
    entry(
        Page::Scenery,
        glint_model::english!("See through the files"),
        "transparent opacity glass sheet",
    ),
    entry(
        Page::Scenery,
        glint_model::english!("Scene"),
        "landscape mountains city forest sea sunset background illustration",
    ),
    entry(
        Page::Scenery,
        glint_model::english!("Day and night"),
        "scene pattern weather each mode different two",
    ),
    entry(
        Page::Scenery,
        glint_model::english!("Pattern"),
        "dots grid lines honeycomb leaves stars background",
    ),
    entry(
        Page::Scenery,
        glint_model::english!("Weather"),
        "snow rain petals leaves fireflies bubbles embers animated moving",
    ),
    entry(
        Page::Scenery,
        glint_model::english!("Over everything"),
        "scanlines film grain vignette crt",
    ),
    entry(
        Page::Scenery,
        glint_model::english!("Living backdrop"),
        "aurora nebula mesh waves grid contour shader animated moving background",
    ),
    entry(
        Page::Scenery,
        glint_model::english!("Drifting over the window"),
        "particles specks snow dust sparks rings streaks falling",
    ),
    entry(
        Page::Scenery,
        glint_model::english!("Old screen"),
        "crt scanlines retro curved tube",
    ),
    entry(
        Page::Scenery,
        glint_model::english!("Printed"),
        "halftone risograph dots paper ink",
    ),
    entry(
        Page::Scenery,
        glint_model::english!("Few colors"),
        "dither pixels retro bayer palette",
    ),
    entry(
        Page::Scenery,
        glint_model::english!("Light round what is bright"),
        "bloom glow halo",
    ),
    entry(
        Page::Scenery,
        glint_model::english!("Film grain"),
        "noise speckle analog texture",
    ),
    entry(
        Page::Scenery,
        glint_model::english!("Shaded corners"),
        "vignette edges shade lens",
    ),
    // Layout
    entry(
        Page::Layout,
        glint_model::english!("Tabs"),
        "vertical horizontal top strip row sidebar title bar browser",
    ),
    entry(
        Page::Layout,
        glint_model::english!("Mark on the open tab"),
        "active selected fill underline outline",
    ),
    entry(
        Page::Layout,
        glint_model::english!("Side of the sidebar"),
        "left right move",
    ),
    entry(
        Page::Layout,
        glint_model::english!("Address bar"),
        "breadcrumbs path box pill line shape",
    ),
    entry(
        Page::Layout,
        glint_model::english!("Emblem"),
        "logo mark icon corner window",
    ),
    entry(
        Page::Layout,
        glint_model::english!("Row height"),
        "density compact roomy spacing smaller bigger",
    ),
    entry(
        Page::Layout,
        glint_model::english!("Height of the files' rows"),
        "row list line spacing gap pixels density detail slider narrow wide air",
    ),
    entry(
        Page::Layout,
        glint_model::english!("Height of the sidebar's rows"),
        "row places drives tree spacing gap pixels density detail slider narrow wide air",
    ),
    entry(
        Page::Layout,
        glint_model::english!("Height of the tabs"),
        "tab strip row spacing gap pixels density detail slider narrow wide air",
    ),
    entry(
        Page::Layout,
        glint_model::english!("Address and toolbar in one row"),
        "command bar buttons icons symbols thin slim compact lower title breadcrumbs beside space room",
    ),
    entry(
        Page::Layout,
        glint_model::english!("Hide the folder header"),
        "folder name title heading facts remove off space room",
    ),
    entry(
        Page::Layout,
        glint_model::english!("Hide the column headers"),
        "header row heads titles columns sort by order bar list grid remove off space room",
    ),
    entry(
        Page::Layout,
        glint_model::english!("Hide the toolbar"),
        "command bar buttons bottom island dock remove off space room",
    ),
    entry(
        Page::Layout,
        glint_model::english!("Hide the loading times"),
        "status bar bottom corner speed milliseconds ms seconds read in shown in found in time count remove off",
    ),
    entry(
        Page::Layout,
        glint_model::english!("Hide the buttons in the status bar"),
        "bottom selection x-ray xray remove off space room",
    ),
    entry(
        Page::Layout,
        glint_model::english!("Dates of the selected item"),
        "status bar bottom created modified changed creation date time file selection",
    ),
    entry(
        Page::Layout,
        glint_model::english!("Item counts"),
        "status bar bottom numbers only short selected hidden total compact brief space words",
    ),
    entry(
        Page::Layout,
        glint_model::english!("List and grid buttons"),
        "status bar bottom view switch details thumbnails icons corner toolbar hidden",
    ),
    entry(
        Page::Layout,
        glint_model::english!("Where notices appear"),
        "status bar notification message toast popup corner undo cover files position",
    ),
    entry(Page::Layout, glint_model::english!("Corners"), "rounded square radius"),
    entry(
        Page::Layout,
        glint_model::english!("Corners of the window's parts"),
        "rounded square radius sheet cards",
    ),
    entry(
        Page::Layout,
        glint_model::english!("Corners of files and rows"),
        "rounded square radius selection tiles",
    ),
    entry(
        Page::Layout,
        glint_model::english!("Corners of tabs"),
        "rounded square radius",
    ),
    entry(
        Page::Layout,
        glint_model::english!("Corners of buttons and boxes"),
        "rounded square radius controls fields",
    ),
    entry(
        Page::Layout,
        glint_model::english!("Corners of menus and dialogs"),
        "rounded square radius popups",
    ),
    entry(
        Page::Layout,
        glint_model::english!("Corners of the toolbar"),
        "rounded square radius pill command bar",
    ),
    entry(
        Page::Layout,
        glint_model::english!("Cut of the corners"),
        "squircle chamfer notch step bevel shape cut",
    ),
    entry(
        Page::Layout,
        glint_model::english!("How lines are drawn"),
        "borders dashed dotted double bevel raised sunken ridge glow",
    ),
    entry(
        Page::Layout,
        glint_model::english!("Width of lines"),
        "borders thick thin hairline",
    ),
    entry(
        Page::Layout,
        glint_model::english!("Shape of tabs"),
        "pills angled trapezoid ribbons bookmark editorial numbers",
    ),
    entry(
        Page::Layout,
        glint_model::english!("How the sidebar stands"),
        "rail floating detached pill ruled column",
    ),
    entry(
        Page::Layout,
        glint_model::english!("Lines of the folder tree"),
        "guides indent hairline dotted curved tree",
    ),
    entry(
        Page::Layout,
        glint_model::english!("Room between the window's parts"),
        "gap cards spacing compact wide airy",
    ),
    entry(
        Page::Layout,
        glint_model::english!("Between the folders of the address"),
        "breadcrumbs chevrons slashes pills ribbons tags",
    ),
    entry(
        Page::Layout,
        glint_model::english!("Bars that fill up"),
        "capacity drive copy meter segmented striped thin blocks leds",
    ),
    entry(
        Page::Layout,
        glint_model::english!("Room between the name's letters"),
        "tracking letter spacing title header tight wide",
    ),
    entry(
        Page::Layout,
        glint_model::english!("Round the name's letters"),
        "title header gradient shadow glow outline effect",
    ),
    entry(
        Page::Layout,
        glint_model::english!("What the files lie on"),
        "sheet card islands open panels floating",
    ),
    entry(
        Page::Layout,
        glint_model::english!("Lines"),
        "borders outlines dividers thin bold none",
    ),
    entry(
        Page::Layout,
        glint_model::english!("Shadows"),
        "depth elevation flat hard",
    ),
    entry(
        Page::Layout,
        glint_model::english!("Made of glass"),
        "liquid blur transparent translucent menus toolbar panels sheet",
    ),
    entry(
        Page::Layout,
        glint_model::english!("Kind of glass"),
        "clear frosted milky acrylic blur",
    ),
    entry(
        Page::Layout,
        glint_model::english!("Color in the glass"),
        "tint strength transparent",
    ),
    entry(
        Page::Layout,
        glint_model::english!("Motion"),
        "animations speed quick slow springy bounce",
    ),
    entry(
        Page::Layout,
        glint_model::english!("The window's buttons"),
        "close minimize maximize dots traffic lights",
    ),
    entry(
        Page::Layout,
        glint_model::english!("Rows of the list"),
        "cards ruled lines",
    ),
    entry(
        Page::Layout,
        glint_model::english!("Stripes"),
        "zebra alternate alternating rows shade",
    ),
    entry(
        Page::Layout,
        glint_model::english!("Tiles of the grid"),
        "cards polaroid shelf prints",
    ),
    entry(
        Page::Layout,
        glint_model::english!("Mark on what is selected"),
        "selection outline fill line",
    ),
    entry(
        Page::Layout,
        glint_model::english!("Names of files"),
        "colors by kind folders",
    ),
    entry(
        Page::Layout,
        glint_model::english!("How icons are drawn"),
        "pixel sketch neon glass flat outline icon pack style",
    ),
    entry(
        Page::Layout,
        glint_model::english!("Colors of the icons"),
        "pastel muted monochrome two tone icon pack",
    ),
    entry(
        Page::Layout,
        glint_model::english!("Sign on folders"),
        "emblem badge symbol icon",
    ),
    entry(
        Page::Layout,
        glint_model::english!("Lines of the signs"),
        "thin thick stroke icons buttons windows fluent",
    ),
    entry(
        Page::Layout,
        glint_model::english!("Header size"),
        "folder title heading big small hide",
    ),
    entry(
        Page::Layout,
        glint_model::english!("Behind the header"),
        "cover banner scene block card wash",
    ),
    entry(
        Page::Layout,
        glint_model::english!("Place of the header"),
        "center middle align title",
    ),
    entry(
        Page::Layout,
        glint_model::english!("Letters of the name"),
        "uppercase capitals lowercase title case",
    ),
    entry(
        Page::Layout,
        glint_model::english!("Folder picture"),
        "header icon title",
    ),
    entry(
        Page::Layout,
        glint_model::english!("Folder facts"),
        "header chips items count kinds",
    ),
    entry(
        Page::Layout,
        glint_model::english!("Band of color"),
        "header banner gradient",
    ),
    entry(
        Page::Layout,
        glint_model::english!("Toolbar position"),
        "move top bottom floating command bar",
    ),
    entry(
        Page::Layout,
        glint_model::english!("Toolbar alignment"),
        "move left right middle center floating command bar",
    ),
    entry(
        Page::Layout,
        glint_model::english!("Toolbar shape"),
        "flat floating island command bar",
    ),
    entry(
        Page::Layout,
        glint_model::english!("Toolbar fill"),
        "color accent ink command bar",
    ),
    entry(
        Page::Layout,
        glint_model::english!("Toolbar words"),
        "labels icons only text command bar",
    ),
    entry(
        Page::Layout,
        glint_model::english!("Toolbar buttons"),
        "customize hide show command bar",
    ),
    // Wallpapers
    entry(
        Page::Wallpaper,
        glint_model::english!("Show a wallpaper"),
        "background picture image photo gif animated personalize slideshow",
    ),
    entry(
        Page::Wallpaper,
        glint_model::english!("Pictures"),
        "wallpaper background add images photos folder gif webp several",
    ),
    entry(
        Page::Wallpaper,
        glint_model::english!("Change the picture every"),
        "wallpaper slideshow timer interval minutes hours rotate cycle next",
    ),
    entry(
        Page::Wallpaper,
        glint_model::english!("Shuffle"),
        "wallpaper random order mix",
    ),
    entry(
        Page::Wallpaper,
        glint_model::english!("Picture fit"),
        "wallpaper fill stretch center tile placing position size",
    ),
    entry(
        Page::Wallpaper,
        glint_model::english!("Play animations"),
        "wallpaper gif animated webp apng motion moving",
    ),
    entry(
        Page::Wallpaper,
        glint_model::english!("Style"),
        "wallpaper preset look glass frosted cinema noir neon hologram",
    ),
    entry(
        Page::Wallpaper,
        glint_model::english!("Opacity"),
        "wallpaper transparency transparent see-through alpha",
    ),
    entry(
        Page::Wallpaper,
        glint_model::english!("Dim"),
        "wallpaper dimmer brightness shade overlay",
    ),
    entry(
        Page::Wallpaper,
        glint_model::english!("Keep text readable"),
        "wallpaper contrast legible readability",
    ),
    entry(
        Page::Wallpaper,
        glint_model::english!("Blur"),
        "wallpaper soften gaussian out of focus",
    ),
    entry(
        Page::Wallpaper,
        glint_model::english!("Black and white"),
        "wallpaper grayscale greyscale monochrome colorless",
    ),
    entry(
        Page::Wallpaper,
        glint_model::english!("Accent tint"),
        "wallpaper color wash colorize hue",
    ),
    entry(
        Page::Wallpaper,
        glint_model::english!("Faded edges"),
        "wallpaper vignette corners shadow",
    ),
    entry(
        Page::Wallpaper,
        glint_model::english!("Film grain"),
        "wallpaper noise grainy",
    ),
    entry(
        Page::Wallpaper,
        glint_model::english!("Texture"),
        "wallpaper scanlines dots grid linen paper pattern overlay",
    ),
    entry(
        Page::Wallpaper,
        glint_model::english!("Frosted panes"),
        "wallpaper frost glass acrylic blur file list preview",
    ),
    entry(
        Page::Wallpaper,
        glint_model::english!("Pane opacity"),
        "wallpaper transparency cover file list preview sheet",
    ),
    // Files
    entry(
        Page::Files,
        glint_model::english!("Reopen my tabs"),
        "restore session tabs startup open on start folder home page last",
    ),
    entry(
        Page::Files,
        glint_model::english!("Show hidden items"),
        "hidden files system files dotfiles",
    ),
    entry(
        Page::Files,
        glint_model::english!("Hide file extensions"),
        "suffix ending file name extension known file types show whole names",
    ),
    entry(
        Page::Files,
        glint_model::english!("Folders and files"),
        "folders first files first mixed together sort order on top bottom",
    ),
    entry(
        Page::Files,
        glint_model::english!("Folders open as"),
        "default view layout list grid tiles thumbnails gallery photos masonry justified columns",
    ),
    entry(
        Page::Files,
        glint_model::english!("Keep all columns"),
        "scroll sideways horizontal width list header narrow more hidden",
    ),
    entry(
        Page::Files,
        glint_model::english!("Group Downloads by date"),
        "today yesterday week month sections headers collapse folder",
    ),
    entry(
        Page::Files,
        glint_model::english!("Each folder keeps its own view"),
        "per folder view sort columns group by layout remember same sync synced all folders",
    ),
    entry(
        Page::Files,
        glint_model::english!("Double-click an empty part to go up"),
        "double click background blank space parent folder back mouse",
    ),
    entry(
        Page::Files,
        glint_model::english!("Open folders under dragged files"),
        "drag and drop hover hold spring loaded enter accidentally move mouse",
    ),
    entry(
        Page::Files,
        glint_model::english!("Rename with a second click"),
        "slow double click twice single name edit f2 mouse pen file explorer",
    ),
    entry(
        Page::Files,
        glint_model::english!("Name a new archive right away"),
        "compress zip 7z rename after compressing select only",
    ),
    entry(
        Page::Files,
        glint_model::english!("New tabs open"),
        "new tab page folder location default recent this pc my computer custom path plus ctrl t",
    ),
    entry(
        Page::Files,
        glint_model::english!("Switch to new tabs"),
        "open in new tab front foreground background behind middle click go to follow immediately at once browser",
    ),
    entry(
        Page::Files,
        glint_model::english!("A path over each pane"),
        "dual two panes side by side breadcrumbs address bar folders split",
    ),
    entry(
        Page::Files,
        glint_model::english!("Folders in This PC"),
        "hide show my computer home desktop documents downloads pictures music videos only drives disks tiles",
    ),
    entry(
        Page::Files,
        glint_model::english!("Stripes in the list"),
        "zebra alternate alternating rows shade lines color",
    ),
    entry(
        Page::Files,
        glint_model::english!("Hold the button to open"),
        "long press double-click mouse broken left button second accessibility hand tremor",
    ),
    entry(
        Page::Files,
        glint_model::english!("Group titles"),
        "group by header heading section color accent size bigger larger background band bold date kind",
    ),
    entry(
        Page::Files,
        glint_model::english!("Size on disk"),
        "allocated allocation space taken compressed sparse cluster column sort real actual onedrive",
    ),
    entry(
        Page::Files,
        glint_model::english!("Folder sizes on the network"),
        "measure calculate automatically by itself lan nas smb share server mapped drive unc directory",
    ),
    entry(
        Page::Files,
        glint_model::english!("Names in the grid"),
        "hide file names tiles thumbnails pictures icons labels",
    ),
    entry(
        Page::Files,
        glint_model::english!("Windows' icons for folders"),
        "system default original yellow folder icons directory look file explorer",
    ),
    entry(
        Page::Files,
        glint_model::english!("Windows' icons for files"),
        "system default original icons extensions types exclusion list word excel office winrar programs file explorer",
    ),
    entry(
        Page::Preview,
        glint_model::english!("Play music and videos with Space"),
        "autoplay auto start quick look mp3 audio sound video",
    ),
    entry(
        Page::Preview,
        glint_model::english!("Open Quick Look in its own window"),
        "separate detached floating pop out popout second monitor screen display outside edge space",
    ),
    entry(
        Page::Preview,
        glint_model::english!("Show Properties in Glint's own window"),
        "details info size on disk attributes read-only hidden permissions security alt enter windows sheet dialog",
    ),
    entry(
        Page::Preview,
        glint_model::english!("Preview pane"),
        "preview panel quick look side",
    ),
    entry(
        Page::Preview,
        glint_model::english!("Where the preview pane is"),
        "preview panel place position side sidebar bottom foot",
    ),
    entry(
        Page::Preview,
        glint_model::english!("Use Windows' previewers"),
        "preview handlers office word excel powerpoint fonts explorer",
    ),
    entry(
        Page::Preview,
        glint_model::english!("Edit text files in the preview"),
        "change write save editor notepad txt code ctrl+s quick look",
    ),
    entry(
        Page::Preview,
        glint_model::english!("Show covers for videos"),
        "thumbnail poster art picture embedded film movie clip play autoplay file explorer",
    ),
    entry(
        Page::Files,
        glint_model::english!("Expand the sidebar on hover"),
        "collapse collapsed auto hide autohide strip icons narrow slim compact navigation pane rail",
    ),
    entry(
        Page::Files,
        glint_model::english!("Folders in the sidebar"),
        "tree navigation pane sidebar",
    ),
    entry(
        Page::Files,
        glint_model::english!("Open the tree's folders with a click"),
        "sidebar tree single click navigate go to folder expand navigation pane",
    ),
    entry(
        Page::Files,
        glint_model::english!("Open the sidebar to the folder shown"),
        "tree follows expand",
    ),
    entry(
        Page::Files,
        glint_model::english!("Quick access as tiles"),
        "sidebar tiles grid list compact places rail",
    ),
    entry(
        Page::Files,
        glint_model::english!("Pinned as tiles"),
        "sidebar pins tiles grid list compact places favorites",
    ),
    entry(
        Page::Files,
        glint_model::english!("Drives as tiles"),
        "sidebar this pc disks tiles grid list compact recycle bin",
    ),
    entry(
        Page::Files,
        glint_model::english!("Network as tiles"),
        "sidebar shares nas network drives tiles grid list compact",
    ),
    entry(
        Page::Files,
        glint_model::english!("Compact sidebar footer"),
        "sidebar footer foot plugins themes settings icons compact row",
    ),
    entry(
        Page::Files,
        glint_model::english!("Cloud drives in the sidebar"),
        "icloud google drive onedrive dropbox cloud places navigation pane",
    ),
    entry(
        Page::Files,
        glint_model::english!("What the sidebar shows"),
        "hide show remove order reorder move edit customize sections quick access places recent gallery home desktop documents downloads pictures music videos drives network linux wsl recycle bin labels tags searches navigation pane workspaces connections plugins themes settings footer",
    ),
    entry(
        Page::Files,
        glint_model::english!("Folders pinned in File Explorer"),
        "sidebar pins quick access import take over add windows explorer favorites places",
    ),
    entry(
        Page::Copying,
        glint_model::english!("Copy and move with Glint's queue"),
        "copy queue transfers paste",
    ),
    entry(
        Page::Copying,
        glint_model::english!("Copy and move faster"),
        "fast copies moves transfers windows",
    ),
    entry(
        Page::Copying,
        glint_model::english!("Show progress in Glint's own window"),
        "copies moves deletes dialog windows bar speed pause cancel",
    ),
    entry(
        Page::Copying,
        glint_model::english!("Check each copy the queue makes"),
        "verify copies checksum",
    ),
    entry(
        Page::Files,
        glint_model::english!("Thumbnails in the list"),
        "pictures previews icons",
    ),
    entry(
        Page::Files,
        glint_model::english!("Pictures on folders"),
        "covers thumbnails grid tiles contents inside album",
    ),
    entry(
        Page::Files,
        glint_model::english!("Larger pictures on folders"),
        "folder thumbnails preview cover bigger front flap pocket whole",
    ),
    entry(
        Page::Files,
        glint_model::english!("Larger folders in the grid"),
        "bigger wide size icons tiles thumbnails",
    ),
    entry(
        Page::Files,
        glint_model::english!("Type icons on thumbnails"),
        "badge corner overlay display file icon tell picture photo video apart",
    ),
    entry(
        Page::Files,
        glint_model::english!("A folder's README above the list"),
        "readme markdown",
    ),
    entry(
        Page::Files,
        glint_model::english!("Tile size in the grid"),
        "icons size grid zoom",
    ),
    entry(
        Page::Files,
        glint_model::english!("Ctrl+wheel changes"),
        "zoom mouse scroll pinch touchpad size tiles icons stay keep switch view list grid",
    ),
    entry(
        Page::Copying,
        glint_model::english!("Ask before moving to the Recycle Bin"),
        "delete confirm recycle bin trash",
    ),
    entry(
        Page::Copying,
        glint_model::english!("Ask before deleting for good"),
        "delete confirm permanently shift+del question without asking",
    ),
    entry(
        Page::Copying,
        glint_model::english!("Double-clicking an archive"),
        "zip 7z rar tar open enter default app program winrar 7-zip nanazip bandizip inside like folder",
    ),
    entry(
        Page::Copying,
        glint_model::english!("Delete the originals after archiving"),
        "zip 7z compress pack add move files into archive recycle bin remove source",
    ),
    entry(
        Page::Copying,
        glint_model::english!("Save new archives in the other pane"),
        "zip 7z compress pack to opposite panel two panes dual folder",
    ),
    entry(
        Page::Windows,
        glint_model::english!("Use Glint as the main file explorer"),
        "default replace instead of windows explorer everywhere always take over folders win+e dialogs",
    ),
    entry(
        Page::Windows,
        glint_model::english!("Open in Glint from File Explorer"),
        "explorer right-click context menu shell folders drives",
    ),
    entry(
        Page::Windows,
        glint_model::english!("Open folders in Glint by default"),
        "explorer default file manager replace double-click desktop",
    ),
    entry(
        Page::Windows,
        glint_model::english!("Folders that programs open too"),
        "explorer default open verb other apps launch directory shellexecute replace",
    ),
    entry(
        Page::Windows,
        glint_model::english!("Win+E opens Glint"),
        "explorer windows key shortcut this pc replace",
    ),
    entry(
        Page::Windows,
        glint_model::english!("Use Glint in Open and Save dialogs"),
        "file dialog save as open browse select folder picker download other programs replace windows",
    ),
    entry(
        Page::Windows,
        glint_model::english!("Use Glint for other programs' copies and deletes"),
        "progress window copying moving deleting speed pause cancel confirm question shift+delete explorer replace windows",
    ),
    entry(
        Page::Files,
        glint_model::english!("Gallery folders"),
        "photos pictures gallery",
    ),
    entry(
        Page::Menu,
        glint_model::english!("Right-click menu"),
        "context menu custom commands add a command program open with terminal prompt powershell",
    ),
    entry(
        Page::Menu,
        glint_model::english!("Rows of the menu"),
        "context menu customize hide remove rows entries items order sort move rearrange turn off declutter right-click",
    ),
    entry(
        Page::Menu,
        glint_model::english!("Menus may go past the window"),
        "context menu right-click outside beyond over edge cut off clipped small window height monitor popup",
    ),
    entry(
        Page::Menu,
        glint_model::english!("Open Windows' menu on a right-click"),
        "context menu native classic default file explorer shift show more options 7-zip winrar shell",
    ),
    entry(
        Page::Menu,
        glint_model::english!("Always show what Shift adds"),
        "context menu extended hidden entries powershell window here copy as path show more options fastcopy",
    ),
    entry(
        Page::Menu,
        glint_model::english!("Plugin marketplace"),
        "plugins extensions addons add-ons store install scripts custom commands plugin.json folder",
    ),
    entry(
        Page::Labels,
        glint_model::english!("Labels"),
        "label colors names rename tags marks",
    ),
    entry(Page::Labels, glint_model::english!("Add a label"), "new label color"),
    entry(
        Page::Labels,
        glint_model::english!("Tag icons instead of dots"),
        "ribbon bookmark icon shape color dot label tag sign",
    ),
    entry(
        Page::Labels,
        glint_model::english!("Tag names in the grid"),
        "badge pill text word thumbnail tile picture label tags show",
    ),
    entry(
        Page::Labels,
        glint_model::english!("Drag labels and tags"),
        "drag and drop sidebar files onto a label tag finder",
    ),
    entry(
        Page::Labels,
        glint_model::english!("Keep following XYplorer"),
        "xyplorer tag.dat marks follow import",
    ),
    entry(
        Page::Labels,
        glint_model::english!("Take back the last import"),
        "undo import xyplorer marks",
    ),
    entry(
        Page::Menu,
        glint_model::english!("Quick renames"),
        "rename as batch rename pattern date time one click",
    ),
    entry(
        Page::Menu,
        glint_model::english!("Quick folders"),
        "new folder date time name one click",
    ),
    // History
    entry(
        Page::History,
        glint_model::english!("Save search history"),
        "searches history privacy clear delete forget recent visited folders",
    ),
    entry(
        Page::History,
        glint_model::english!("Keep up to"),
        "history length limit",
    ),
    entry(
        Page::History,
        glint_model::english!("Remember recent files"),
        "opened lately used list keep privacy clear forget",
    ),
    // Clean up
    entry(
        Page::Cleanup,
        glint_model::english!("Clean up"),
        "free space junk big files empty folders temporary recycle bin delete",
    ),
    entry(
        Page::Cleanup,
        glint_model::english!("Ask before moving to the Recycle Bin"),
        "delete confirm recycle bin trash cleanup",
    ),
    entry(
        Page::Cleanup,
        glint_model::english!("Look at the other kinds ahead"),
        "prefetch background scan ahead get ready",
    ),
    entry(
        Page::Cleanup,
        glint_model::english!("At least"),
        "big files size minimum smallest",
    ),
    // Find files
    entry(
        Page::Find,
        glint_model::english!("Result limit"),
        "find files results maximum",
    ),
    entry(
        Page::Find,
        glint_model::english!("Line limit"),
        "search inside files text results maximum matches",
    ),
    entry(
        Page::Find,
        glint_model::english!("Skip what .gitignore lists"),
        "gitignore ignore excluded exclusions folders patterns node_modules",
    ),
    // Quick search
    entry(
        Page::Quick,
        glint_model::english!("Keyboard shortcut"),
        "hotkey ctrl alt custom own change",
    ),
    entry(
        Page::Quick,
        glint_model::english!("Keep running in the tray"),
        "tray background close minimize notification area",
    ),
    entry(
        Page::Quick,
        glint_model::english!("Hide the tray icon"),
        "notification area system background",
    ),
    entry(
        Page::Quick,
        glint_model::english!("Start with Windows"),
        "startup sign in boot autostart login",
    ),
    // Inside files
    entry(
        Page::Find,
        glint_model::english!("Open files with"),
        "editor code notepad open with",
    ),
    // Pages themselves, by the words people use for them.
    entry(
        Page::Instant,
        glint_model::english!("Instant search"),
        "index indexing everything voidtools drives ntfs mft service fast search",
    ),
    entry(
        Page::Shortcuts,
        glint_model::english!("Keyboard shortcuts"),
        "keys hotkeys keybindings bindings custom own change remap rebind assign commands",
    ),
    entry(
        Page::Tools,
        glint_model::english!("Tools"),
        "ffmpeg 7-zip difftastic jaq stet eps install update programs",
    ),
    entry(
        Page::About,
        glint_model::english!("About"),
        "version updates help diagnostics export import settings file shortcuts",
    ),
    entry(
        Page::About,
        glint_model::english!("Install updates automatically"),
        "update upgrade new version background restart scoop",
    ),
    entry(
        Page::About,
        DATA_FOLDER,
        "settings folder portable configuration config backup back up state.json appdata location path move change another pc drive",
    ),
    entry(
        Page::About,
        KEEP_PASSWORDS,
        "portable password credential manager remember forget sign in out network share nas plugin",
    ),
    entry(
        Page::About,
        glint_model::english!("Reset settings"),
        "defaults restore factory original",
    ),
];

/// The entries of [`SEARCH`] whose rows this copy of Glint has.
pub fn searched() -> impl Iterator<Item = &'static Entry> {
    SEARCH.iter().filter(|entry| match entry.label {
        // The Microsoft Store's copy can't show its folder, so it has no such row.
        DATA_FOLDER => !glint_core::packaged(),
        KEEP_PASSWORDS => glint_core::portable::is_portable(),
        _ => true,
    })
}

/// What search found: each entry whose name or words have every word typed at the start of one of theirs, the
/// ones named by the words first. In another language than English an entry is found by the name it has on screen as
/// well. Nothing for nothing typed.
#[must_use]
pub fn find(query: &str) -> Vec<&'static Entry> {
    let wanted: Vec<String> = words(query).collect();
    if wanted.is_empty() {
        return Vec::new();
    }
    let mut found: Vec<(bool, &'static Entry)> = searched()
        .filter_map(|entry| {
            // The name on screen, when it isn't the English one. A word is looked for anywhere in it: Chinese puts no
            // spaces between words, German joins them, and Arabic puts the article on them.
            let shown = Some(crate::i18n::translate(entry.label)).filter(|shown| *shown != entry.label);
            let shown = shown.as_deref().map(str::to_lowercase).unwrap_or_default();
            let names = |word: &String| has_word(entry.label, word) || shown.contains(word.as_str());
            wanted
                .iter()
                .all(|word| names(word) || has_word(entry.words, word))
                .then(|| (wanted.iter().all(names), entry))
        })
        .collect();
    // Named by it first; otherwise as the pages come.
    found.sort_by_key(|(named, entry)| (!*named, Page::ALL.iter().position(|p| *p == entry.page).unwrap_or(0)));
    found.into_iter().map(|(_, entry)| entry).collect()
}

/// The words of `text`, in small letters.
pub fn words(text: &str) -> impl Iterator<Item = String> {
    let between = |c: char| !c.is_alphanumeric() && c != '.' && c != '+' && c != '-';
    text.split(between)
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
}

/// Whether a word of `text` starts with `typed`, which is in small letters.
#[must_use]
pub fn has_word(text: &str, typed: &str) -> bool {
    words(text).any(|word| word.starts_with(typed))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_section_is_on_one_page() {
        let mut seen = std::collections::HashSet::new();
        for page in Page::ALL {
            for section in page.sections() {
                assert!(seen.insert(*section), "{section} is on two pages");
                assert_eq!(Page::of_section(section), Some(page));
                assert_eq!(Page::of_section(&format!("settings-{section}")), Some(page));
            }
        }
        assert_eq!(Page::of_section("text-search-skips"), Some(Page::Find));
        assert_eq!(Page::of_section("check"), None, "Check went with YARA-X");
    }

    #[test]
    fn search_matches_the_start_of_words_and_puts_names_first() {
        let labels = |q: &str| find(q).iter().map(|e| e.label).collect::<Vec<_>>();
        assert_eq!(labels("tray"), ["Keep running in the tray", "Hide the tray icon"]);
        assert_eq!(labels("dark"), ["Theme", "Theme switch in the title bar"]);
        assert_eq!(labels("startup"), ["Reopen my tabs", "Start with Windows"]);
        assert!(labels("hid").contains(&"Show hidden items"));
        assert!(labels("index drives").contains(&"Instant search"));
        assert!(labels("").is_empty() && labels("   ").is_empty());
        assert_eq!(labels("zzzz"), Vec::<&str>::new());
        // A word that names an entry outranks one that's only among its other words.
        let shortcuts = ["Keyboard shortcuts", "Keyboard shortcut"];
        assert_eq!(labels("shortcut").first_chunk(), Some(&shortcuts));
        assert_eq!(labels("custom shortcut"), shortcuts);
        // The lists and the buttons without an entry are found at the one beside them.
        for (typed, row) in [
            ("start folder", "Reopen my tabs"),
            ("open on start", "Reopen my tabs"),
            ("home page", "Reopen my tabs"),
            ("exclude", "Skip what .gitignore lists"),
            ("skip folders", "Skip what .gitignore lists"),
            ("node_modules", "Skip what .gitignore lists"),
            ("clear history", "Save search history"),
            ("delete history", "Save search history"),
        ] {
            assert_eq!(labels(typed), [row], "{typed}");
        }
        let bars = ["Drive bar color", "Show progress in Glint's own window"];
        assert_eq!(labels("progress bar"), bars);
    }

    /// Search knew the settings' English names only, whatever language they were shown in.
    #[test]
    fn a_setting_is_found_by_the_name_it_has_on_screen() {
        use glint_model::i18n::{Language, speaking};

        let has_row = |label| find(label).iter().any(|entry| entry.label == label);
        assert!(!has_row(KEEP_PASSWORDS), "only a portable copy has it");
        // Which has all the others too.
        let _pretended = glint_core::portable::testing::as_portable(r"E:\Glint");
        assert!(has_row(KEEP_PASSWORDS));
        for language in [Language::De, Language::ZhHans, Language::Ar, Language::Ru, Language::Uk] {
            speaking(language, || {
                for entry in SEARCH {
                    let shown = crate::i18n::translate(entry.label);
                    let found = find(&shown);
                    assert!(
                        found.iter().any(|other| other.label == entry.label),
                        "{language:?}: {shown} ({})",
                        entry.label
                    );
                }
                assert!(find("zzzz").is_empty());
                assert_eq!(
                    find("dark").first().map(|entry| entry.label),
                    Some("Theme"),
                    "English too"
                );
            });
        }
        // Inside a joined word, whatever its case.
        speaking(Language::De, || {
            let shown = crate::i18n::translate("Show hidden items");
            let inside: String = shown.chars().skip(2).collect();
            assert!(
                find(&inside.to_uppercase())
                    .iter()
                    .any(|entry| entry.label == "Show hidden items")
            );
        });
    }
}
