//! What Tidy knows of files and folders, and what it would do with them. It only looks: whatever is to be done goes to Glint
//! as a plan.

pub mod clean;
pub mod clusters;
pub mod collect;
pub mod kept;
pub mod kinds;
pub mod names;
pub mod plan;
pub mod recipes;
pub mod rules;

use glint_plugin::files::Item;
use glint_plugin::{js, say};
use std::collections::HashMap;
use std::rc::Rc;

/// What is done with a file or a folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// It goes into another folder.
    Move,
    /// It is called something else.
    Rename,
    /// It goes into another folder under another name.
    Both,
    /// It goes to the Recycle Bin.
    Recycle,
}

impl Action {
    /// All of them.
    pub const ALL: [Self; 4] = [Self::Move, Self::Rename, Self::Both, Self::Recycle];

    /// What it is called where it is stored, and by an agent.
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::Move => "move",
            Self::Rename => "rename",
            Self::Both => "both",
            Self::Recycle => "recycle",
        }
    }

    /// The one with this name.
    #[must_use]
    pub fn of(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|action| action.id() == id)
    }

    /// The one that moves, or renames, or does both. `None` for one that does nothing.
    #[must_use]
    pub const fn that(moves: bool, renames: bool) -> Option<Self> {
        match (moves, renames) {
            (true, true) => Some(Self::Both),
            (true, false) => Some(Self::Move),
            (false, true) => Some(Self::Rename),
            (false, false) => None,
        }
    }
}

/// One thing that Tidy would do. Nothing happens before the person agrees.
#[derive(Debug, Clone)]
pub struct Proposal {
    /// What it goes by on the page, as long as it is about the same.
    pub id: String,
    /// What it is about.
    pub item: Rc<Item>,
    /// The folder that `folder` is in.
    pub base: Rc<str>,
    /// What is done.
    pub action: Action,
    /// The path of the folder that it goes into, from `base` on: `Paperwork\2026`. It is empty when it stays, goes up to
    /// `base` or is recycled.
    pub folder: String,
    /// What it is called then.
    pub to_name: String,
    /// Why, in a few words.
    pub reason: String,
    /// A folder that is empty then, and goes too.
    pub shell: Option<Rc<Item>>,
}

/// Something that Tidy leaves alone, and why.
#[derive(Debug, Clone)]
pub struct Skipped {
    /// What it is.
    pub item: Rc<Item>,
    /// Why.
    pub why: String,
}

/// A folder with nothing in it but one file, maybe in folders of its own.
#[derive(Debug, Clone)]
pub struct Wrapper {
    /// The folder.
    pub folder: Rc<Item>,
    /// The file.
    pub inner: Rc<Item>,
    /// How many folders are around it.
    pub depth: usize,
}

/// The folders that are there already.
#[derive(Debug, Clone, Default)]
pub struct Folders(HashMap<String, String>);

impl Folders {
    /// What the one is called that has this name, however it is written.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&str> {
        self.0.get(&name.to_lowercase()).map(String::as_str)
    }

    /// Takes in one with this name.
    pub fn add(&mut self, name: &str) {
        self.0.insert(name.to_lowercase(), name.to_owned());
    }

    /// The names of all of them, in the order of their letters.
    #[must_use]
    pub fn names(&self) -> Vec<&str> {
        let mut names: Vec<&str> = self.0.values().map(String::as_str).collect();
        names.sort_by(|one, other| js::order(one, other));
        names
    }

    /// The path of a folder as it is written where the first one of it is there already.
    #[must_use]
    pub fn as_there(&self, folder: &str) -> String {
        let (top, rest) = folder
            .split_once('\\')
            .map_or((folder, None), |(top, rest)| (top, Some(rest)));
        let top = self.get(top).unwrap_or(top);
        rest.map_or_else(|| top.to_owned(), |rest| format!("{top}\\{rest}"))
    }
}

/// What is to be put in order.
#[derive(Debug, Clone)]
pub struct Scope {
    /// The folder that new ones are made in.
    pub base: Rc<str>,
    /// What that is called.
    pub base_name: String,
    /// Whether the person has chosen files, and not whole folders.
    pub is_selection: bool,
    /// The files.
    pub files: Vec<Rc<Item>>,
    /// The folders that are in `base` already.
    pub folders: Folders,
    /// Folders around a single file.
    pub wrappers: Vec<Wrapper>,
    /// Folders with nothing in them.
    pub empty: Vec<Rc<Item>>,
    /// The names of the originals that some files are copies of to the last byte, by the paths of the copies.
    pub copies: HashMap<String, String>,
    /// What is left alone.
    pub skipped: Vec<Skipped>,
}

/// Recipes that are there from the beginning.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Recipe {
    /// For a folder that everything is downloaded to.
    Downloads,
    /// By what the names have in common.
    Clusters,
    /// By when the files were changed.
    Timeline,
    /// Cleans names.
    Polish,
    /// By what the files are.
    Kind,
    /// By their types.
    Extension,
    /// Takes single files out of their folders.
    Unbox,
    /// Clears away what nobody needs any more.
    Spring,
}

impl Recipe {
    /// All of them, in the order that the page has them in.
    pub const ALL: [Self; 8] = [
        Self::Downloads,
        Self::Clusters,
        Self::Timeline,
        Self::Polish,
        Self::Kind,
        Self::Extension,
        Self::Unbox,
        Self::Spring,
    ];

    /// What it is called where it is stored.
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::Downloads => "downloads",
            Self::Clusters => "clusters",
            Self::Timeline => "timeline",
            Self::Polish => "polish",
            Self::Kind => "kind",
            Self::Extension => "extension",
            Self::Unbox => "unbox",
            Self::Spring => "spring",
        }
    }

    /// The one with this name.
    #[must_use]
    pub fn of(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|recipe| recipe.id() == id)
    }

    /// What the person calls it.
    #[must_use]
    pub fn label(self) -> String {
        match self {
            Self::Downloads => say!("Downloads Desk"),
            Self::Clusters => say!("Topic Clusters"),
            Self::Timeline => say!("Timeline Archive"),
            Self::Polish => say!("Name Polish"),
            Self::Kind => say!("By Kind"),
            Self::Extension => say!("By Extension"),
            Self::Unbox => say!("Unbox Wrappers"),
            Self::Spring => say!("Spring Clean"),
        }
    }

    /// What it does.
    #[must_use]
    pub fn hint(self) -> String {
        match self {
            Self::Downloads => {
                say!("Files screenshots, paperwork, installers, archives, media and code into clean folders")
            }
            Self::Clusters => {
                say!("Groups loose files that share a project or topic prefix into their own folders")
            }
            Self::Timeline => {
                say!("Files items by year, month, or age shelves, optionally leaving recent files loose")
            }
            Self::Polish => {
                say!("Decodes %20 links, cleans Copy chains and repeated extensions, and normalizes casing")
            }
            Self::Kind => {
                say!("Sorts files into broad categories: Pictures, Documents, Videos, Audio, Archives, Code")
            }
            Self::Extension => say!("Sorts files into one folder per file type (PDF, PNG, ZIP…)"),
            Self::Unbox => {
                say!("Lifts single files out of redundant wrapper subfolders and recycles the empty shells")
            }
            Self::Spring => {
                say!("Sweeps stale downloads, old installers, empty folders, and hash-verified duplicate copies")
            }
        }
    }
}

/// The folders of [`Recipe::Timeline`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shelves {
    /// `2026\2026-12`
    YearAndFullMonth,
    /// `2026\12`
    YearAndMonth,
    /// `2026`
    Year,
    /// "This week", "This month", "Earlier this year"
    Ages,
}

impl Shelves {
    /// All of them, in the order that the page has them in.
    pub const ALL: [Self; 4] = [Self::YearAndFullMonth, Self::YearAndMonth, Self::Year, Self::Ages];

    /// What it is called where it is stored.
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::YearAndFullMonth => "yearFullMonth",
            Self::YearAndMonth => "yearMonth",
            Self::Year => "year",
            Self::Ages => "shelves",
        }
    }

    /// The one with this name.
    #[must_use]
    pub fn of(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|shelves| shelves.id() == id)
    }
}

/// Where the capitals are in a name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Casing {
    /// Where they were.
    Keep,
    /// `Report of the Year`
    Title,
    /// `Report of the year`
    Sentence,
    /// `report-of-the-year`
    Kebab,
    /// `report_of_the_year`
    Snake,
    /// `report of the year`
    Lower,
}

impl Casing {
    /// All of them, in the order that the page has them in.
    pub const ALL: [Self; 6] = [
        Self::Keep,
        Self::Title,
        Self::Sentence,
        Self::Kebab,
        Self::Snake,
        Self::Lower,
    ];

    /// What it is called where it is stored.
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::Keep => "keep",
            Self::Title => "title",
            Self::Sentence => "sentence",
            Self::Kebab => "kebab",
            Self::Snake => "snake",
            Self::Lower => "lower",
        }
    }

    /// The one with this name.
    #[must_use]
    pub fn of(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|casing| casing.id() == id)
    }
}

/// How the recipes do what they do.
#[derive(Debug, Clone, Copy, PartialEq)]
#[expect(clippy::struct_excessive_bools, reason = "each is a switch of its own on the page")]
pub struct Options {
    /// The folders by time.
    pub shelves: Shelves,
    /// Only what is older than so many days goes into them.
    pub older_than_days: f64,
    /// The capitals in names.
    pub casing: Casing,
    /// Whether names begin with the day.
    pub adds_date: bool,
    /// Whether "(1)" goes from the end of a name.
    pub strips_numbers: bool,
    /// Whether hidden files are put in order too.
    pub includes_hidden: bool,
    /// From how many days on an installer is old.
    pub old_installer_days: f64,
    /// How many files a topic has to have.
    pub least_of_topic: f64,
    /// Whether screenshots and papers are in folders by time.
    pub splits_years: bool,
    /// Whether downloads that were never finished are recycled.
    pub recycles_unfinished: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            shelves: Shelves::YearAndFullMonth,
            older_than_days: 0.0,
            casing: Casing::Keep,
            adds_date: false,
            strips_numbers: false,
            includes_hidden: false,
            old_installer_days: 30.0,
            least_of_topic: 2.0,
            splits_years: true,
            recycles_unfinished: true,
        }
    }
}
