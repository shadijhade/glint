//! Settings' pages: what the list on the left offers, in groups, and which sections each page shows; and the
//! search that finds a setting by its words.
//!
//! Settings opens on the Overview; a section asked for (`open_at("settings-about")`) opens the page that has it. One
//! page is drawn at a time.
//!
//! [`find`] matches the words typed against each setting's name and the other words people use for it, every word
//! typed having to match the start of one of them. The entries name rows by the label they are drawn with
//! (`settings-row-<label>`), and a test checks every entry against its page.

use crate::kit::prelude::*;
use crate::t;

/// A page of Settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Page {
    Overview,
    Appearance,
    Wallpaper,
    Files,
    Preview,
    Copying,
    Labels,
    Menu,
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
    pub const ALL: [Page; 16] = [
        Page::Overview,
        Page::Appearance,
        Page::Wallpaper,
        Page::Files,
        Page::Preview,
        Page::Copying,
        Page::Labels,
        Page::Menu,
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
            Page::Appearance => "appearance",
            Page::Wallpaper => "wallpaper",
            Page::Files => "files",
            Page::Preview => "preview",
            Page::Copying => "copying",
            Page::Labels => "labels",
            Page::Menu => "context-menu",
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
            Page::Appearance => t!("Appearance"),
            Page::Wallpaper => t!("Wallpapers"),
            Page::Files => t!("Files"),
            Page::Preview => t!("Preview"),
            Page::Copying => t!("Copying and deleting"),
            Page::Labels => t!("Labels"),
            Page::Menu => t!("Right-click menu"),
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
            Page::Appearance => IconName::Palette,
            Page::Wallpaper => IconName::Wallpaper,
            Page::Files => IconName::Files,
            Page::Preview => IconName::PanelRight,
            Page::Copying => IconName::Copy,
            Page::Labels => IconName::Tag,
            Page::Menu => IconName::MousePointerClick,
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
            Page::Appearance => t!("Theme, colors, and the font, size and weight of text"),
            Page::Wallpaper => t!("Pictures behind Glint's window, when they change and the effects over them"),
            Page::Files => t!("What folders show, how they open, and the sidebar beside them"),
            Page::Preview => t!("The preview pane, and Quick Look on Space"),
            Page::Copying => t!("Who copies and moves, how it is checked, and what is asked first"),
            Page::Labels => t!("Colors, tags and comments on your files, and where they are kept"),
            Page::Menu => t!("Commands of your own, and names given in one press"),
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
            Page::Appearance | Page::Wallpaper => Group::Look,
            Page::Files | Page::Preview | Page::Copying | Page::Labels | Page::Menu | Page::History | Page::Cleanup => {
                Group::Browse
            }
            Page::Instant | Page::Quick | Page::Find => Group::Search,
            Page::Tools | Page::Windows | Page::About => Group::Glint,
        }
    }

    /// The sections the page shows, in order (their ids after `settings-`).
    #[must_use]
    pub fn sections(self) -> &'static [&'static str] {
        match self {
            Page::Overview => &["overview"],
            Page::Appearance => &["appearance", "text", "touchpad"],
            Page::Wallpaper => &["wallpaper"],
            Page::Files => &["files", "listing", "grid", "sidebar", "panes", "gallery"],
            Page::Preview => &["preview", "quick-look"],
            Page::Copying => &["copying", "deleting"],
            Page::Labels => &["labels", "marks"],
            Page::Menu => &["context-menu", "quick-names"],
            Page::History => &["history"],
            Page::Cleanup => &["cleanup"],
            Page::Instant => &["instant-search"],
            Page::Find => &["find-files-by-name", "search-text-ripgrep", "text-search-skips"],
            Page::Quick => &["quick-search", "background"],
            Page::Tools => &["tools"],
            Page::Windows => &["main-explorer", "file-explorer", "file-dialogs"],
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
pub struct Entry {
    pub page: Page,
    pub label: &'static str,
    pub words: &'static str,
}

const fn entry(page: Page, label: &'static str, words: &'static str) -> Entry {
    Entry { page, label, words }
}

/// The row of About that says where Glint keeps its settings.
const SETTINGS_FOLDER: &str = glint_model::english!("Settings folder");

/// Every setting search finds. The labels are the rows' own (English is the key of the words drawn), so a
/// row renamed in its page must be renamed here too, and a new switch needs an entry:
/// `search_brings_what_it_found_into_view_in_another_language` and
/// `search_finds_every_switch_that_settings_draws` say so.
pub const SEARCH: &[Entry] = &[
    // Appearance
    entry(
        Page::Appearance,
        glint_model::english!("Theme"),
        "dark mode light mode colors night",
    ),
    entry(
        Page::Appearance,
        glint_model::english!("Backdrop"),
        "mica transparency glass solid window",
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
        "restore session tabs startup",
    ),
    entry(
        Page::Files,
        glint_model::english!("Show hidden items"),
        "hidden files system files dotfiles",
    ),
    entry(
        Page::Files,
        glint_model::english!("Folders first"),
        "sort order folders on top",
    ),
    entry(
        Page::Files,
        glint_model::english!("Each folder keeps its own view"),
        "per folder view sort columns group by",
    ),
    entry(
        Page::Files,
        glint_model::english!("A path over each pane"),
        "dual two panes side by side breadcrumbs address bar folders split",
    ),
    entry(
        Page::Files,
        glint_model::english!("Stripes in the list"),
        "zebra alternate alternating rows shade lines color",
    ),
    entry(
        Page::Files,
        glint_model::english!("Names in the grid"),
        "hide file names tiles thumbnails pictures icons labels",
    ),
    entry(
        Page::Preview,
        glint_model::english!("Play music and videos with Space"),
        "autoplay auto start quick look mp3 audio sound video",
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
        Page::Files,
        glint_model::english!("Folders in the sidebar"),
        "tree navigation pane sidebar",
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
        glint_model::english!("Cloud drives in the sidebar"),
        "icloud google drive onedrive dropbox cloud places navigation pane",
    ),
    entry(
        Page::Files,
        glint_model::english!("What the sidebar shows"),
        "hide show remove order reorder move edit customize sections quick access places recent gallery home desktop documents downloads pictures music videos drives network linux wsl recycle bin labels tags searches navigation pane",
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
        glint_model::english!("A folder's README above the list"),
        "readme markdown",
    ),
    entry(
        Page::Files,
        glint_model::english!("Tile size in the grid"),
        "icons size grid zoom",
    ),
    entry(
        Page::Copying,
        glint_model::english!("Ask before moving to the Recycle Bin"),
        "delete confirm recycle bin trash",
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
        glint_model::english!("Win+E opens Glint"),
        "explorer windows key shortcut this pc replace",
    ),
    entry(
        Page::Windows,
        glint_model::english!("Use Glint in Open and Save dialogs"),
        "file dialog save as open browse select folder picker download other programs replace windows",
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
        Page::Labels,
        glint_model::english!("Labels"),
        "label colors names rename tags marks",
    ),
    entry(Page::Labels, glint_model::english!("Add a label"), "new label color"),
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
        "searches history privacy",
    ),
    entry(
        Page::History,
        glint_model::english!("Keep up to"),
        "history length limit",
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
        "gitignore ignore",
    ),
    // Quick search
    entry(
        Page::Quick,
        glint_model::english!("Keyboard shortcut"),
        "hotkey ctrl alt",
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
        "index indexing everything drives ntfs mft service fast search",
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
        SETTINGS_FOLDER,
        "portable data configuration config backup back up state.json appdata location path move another pc",
    ),
];

/// What search found: each entry whose name or words have every word typed at the start of one of theirs, the
/// ones named by the words first. In another language than English an entry is found by the name it has on screen as
/// well. Nothing for nothing typed.
pub fn find(query: &str) -> Vec<&'static Entry> {
    let wanted: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    if wanted.is_empty() {
        return Vec::new();
    }
    let starts = |haystack: &str, word: &str| {
        haystack
            .split(|c: char| !c.is_alphanumeric() && c != '.' && c != '+' && c != '-')
            .any(|w| w.to_lowercase().starts_with(word))
    };
    let mut found: Vec<(bool, &'static Entry)> = SEARCH
        .iter()
        // The Microsoft Store's copy can't show its folder, so it has no such row.
        .filter(|entry| entry.label != SETTINGS_FOLDER || !glint_core::packaged())
        .filter_map(|entry| {
            // The name on screen, when it isn't the English one. A word is looked for anywhere in it: Chinese puts no
            // spaces between words, German joins them, and Arabic puts the article on them.
            let shown = Some(crate::i18n::translate(entry.label)).filter(|shown| *shown != entry.label);
            let shown = shown.as_deref().map(str::to_lowercase).unwrap_or_default();
            let names = |word: &String| starts(entry.label, word) || shown.contains(word.as_str());
            wanted
                .iter()
                .all(|word| names(word) || starts(entry.words, word))
                .then(|| (wanted.iter().all(names), entry))
        })
        .collect();
    // Named by it first; otherwise as the pages come.
    found.sort_by_key(|(named, entry)| (!*named, Page::ALL.iter().position(|p| *p == entry.page).unwrap_or(0)));
    found.into_iter().map(|(_, entry)| entry).collect()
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
        assert_eq!(labels("dark"), ["Theme"]);
        assert_eq!(labels("startup"), ["Reopen my tabs", "Start with Windows"]);
        assert!(labels("hid").contains(&"Show hidden items"));
        assert!(labels("index drives").contains(&"Instant search"));
        assert!(labels("").is_empty() && labels("   ").is_empty());
        assert_eq!(labels("zzzz"), Vec::<&str>::new());
        // A word that names an entry outranks one that's only among its other words.
        let shortcut = labels("shortcut");
        assert_eq!(shortcut.first(), Some(&"Keyboard shortcut"));
    }

    /// Search knew the settings' English names only, whatever language they were shown in.
    #[test]
    fn a_setting_is_found_by_the_name_it_has_on_screen() {
        use glint_model::i18n::{Language, speaking};

        for language in [Language::De, Language::ZhHans, Language::Ar, Language::Ru] {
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
