//! The plain types of the menu actions part: what the menus' remaining events ask of glint-core and answer, the folder
//! sizes the list shows, and what the part tells the person.
//!
//! Nothing here touches GPUI or the disk. The wording each notice has is given in its doc (English, `{x}` marking what
//! goes in): the workspace says it with `t!`. A name is the last part of a path (`base_name`, which keeps the whole
//! path for a drive); `“…”` are curly quotes. `{what}` for several items is `plural(count, "item")` ("3 items").
//!
//! These are not variants of [`OpNotice`](super::OpNotice), [`Notice`](super::Notice) or
//! [`ArchiveNotice`](super::ArchiveNotice) so that the exhaustive matches over those in notices.rs and
//! startup.rs keep compiling. They travel in their own [`ExplorerEvent`](super::ExplorerEvent) variants
//! ([`Action`](super::ExplorerEvent::Action), `Export`,
//! [`Request`](super::ExplorerEvent::Request)).

use super::types::TabId;
use glint_core::plugins::Shows;
use glint_core::sizes::SizesOnDisk;
use glint_model::custom::Target;
use glint_model::entries::FileEntry;
use glint_model::location::Location;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

/// Which way cloud files are kept ([`Explorer::cloud_pin`](super::Explorer::cloud_pin)).
pub use glint_core::shell::PinState;

/// Which way "Rotate right" and "Rotate left" turn a picture
/// ([`Explorer::rotate_pictures`](super::Explorer::rotate_pictures)).
pub use glint_core::shell::QuarterTurn;

/// What measuring a folder came to.
#[derive(Clone, Debug, PartialEq)]
pub struct Measured {
    /// Everything in the folder, files included, in bytes.
    pub total: u64,
    /// Subfolder name to bytes.
    pub sizes: Vec<(String, u64)>,
    /// What it and each of `sizes`, in their order, take up on the disk, where that was wanted and could be said.
    pub on_disk: Option<SizesOnDisk>,
    /// Milliseconds it took.
    pub elapsed: f64,
    /// "index", "pdu" or "Glint", or the archive's format ("zip", "7z") for a folder in one.
    pub engine: String,
}

/// What the subfolders of a folder take up on the disk.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum TakenUp {
    /// Nobody said: Settings doesn't want it, or who measured the folder can't tell.
    #[default]
    Unknown,
    /// The index still reads it. It is asked again until it knows.
    Reading,
    /// All of it.
    Known {
        /// The folder itself, files included, in bytes.
        total: u64,
        /// Subfolder name (as the listing spells it) to bytes. Shared, never copied.
        sizes: Arc<HashMap<String, u64>>,
    },
}

/// Subfolder sizes for one folder, from the index or pdu (`SizeRun`). The list's Size column, the grid, the
/// preview card, sorting and grouping by size, and the status bar read it from
/// [`Explorer::size_run`](super::Explorer::size_run).
#[derive(Clone, Debug)]
pub struct SizeRun {
    /// Subfolder name (as the listing spells it) to bytes. Shared, never copied.
    pub sizes: Arc<HashMap<String, u64>>,
    /// Everything in the folder, files included, in bytes.
    pub total: u64,
    /// What they take up on the disk.
    pub on_disk: TakenUp,
    /// Milliseconds the measuring took.
    pub elapsed: f64,
    /// Being measured now (the list shows "…" for a folder with no size yet; the button says Stop).
    pub running: bool,
    /// The index, pdu or Glint, or the archive's format for a folder in one (its sizes come with its listing).
    pub engine: String,
    /// The tab measuring it, so Stop stops the right run.
    pub lane: TabId,
    /// Changes whenever `sizes` or `on_disk` do (not when only `running` does): rows are rebuilt for a new one.
    pub version: u64,
    /// The newest run that touched this entry, to tell a stale answer from the current one.
    pub(super) run: u64,
}

impl SizeRun {
    /// A finished run with these sizes, as the `version`th.
    #[cfg(any(test, feature = "test-support"))]
    #[must_use]
    pub fn measured(sizes: HashMap<String, u64>, version: u64) -> SizeRun {
        SizeRun {
            total: sizes.values().sum(),
            sizes: Arc::new(sizes),
            on_disk: TakenUp::Unknown,
            elapsed: 1.,
            running: false,
            engine: "index".into(),
            lane: TabId(1),
            version,
            run: 0,
        }
    }

    /// A subfolder's size by its name, if it has been measured.
    #[must_use]
    pub fn size_of(&self, name: &str) -> Option<u64> {
        self.sizes.get(name).copied()
    }

    /// What a subfolder takes up on the disk by its name, if that is known.
    #[must_use]
    pub fn on_disk_of(&self, name: &str) -> Option<u64> {
        match &self.on_disk {
            TakenUp::Known { sizes, .. } => sizes.get(name).copied(),
            TakenUp::Unknown | TakenUp::Reading => None,
        }
    }

    /// Whether what a subfolder without one takes up on the disk is still to come.
    #[must_use]
    pub fn reads_the_disk(&self) -> bool {
        self.on_disk == TakenUp::Reading || (self.running && self.on_disk == TakenUp::Unknown)
    }

    /// What the status bar says once measured (`sizes && !sizes.running`).
    #[must_use]
    pub fn sized(&self) -> Option<SizedLine<'_>> {
        (!self.running).then_some(SizedLine {
            engine: &self.engine,
            total: self.total,
            elapsed: self.elapsed,
        })
    }
}

/// What a finished measuring says of itself.
///
/// - The status bar's line (shown from the xl width, and in the tooltip as ` The {line}.`):
///   `{engine} sized {format_size(total)} in {format_duration(elapsed)}`, e.g. "index sized 1.2 GB in 3 ms".
/// - The popover's stage: label `Folder sizes ({engine})`, `ms` = `elapsed`, detail `format_size(total)`; it is shown
///   only when measured (`!running`).
///
/// The engine word is never translated.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SizedLine<'a> {
    /// The engine's word, never translated: `index`, `pdu`, or an archive's format.
    pub engine: &'a str,
    /// Everything in the folder, in bytes.
    pub total: u64,
    /// Milliseconds the measuring took.
    pub elapsed: f64,
}

/// Work for the workspace: what a menu action needs a window or a part the explorer doesn't own for. Carried by
/// [`ExplorerEvent::Request`](super::ExplorerEvent::Request).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
    /// Open a window of its own on this folder, as Ctrl+N and "Open in new window" do. It is always
    /// a folder (This PC and the other places get the home folder).
    NewWindow {
        /// The folder to open.
        folder: Location,
    },
    /// Ask whether to open this many files, and open them on a yes
    /// ([`Explorer::open_entries`](super::Explorer::open_entries)).
    OpenMany {
        /// What to open.
        files: Vec<FileEntry>,
    },
    /// Ask whether to open this many folders in tabs, and open them on a yes
    /// ([`Explorer::open_in_tabs`](super::Explorer::open_in_tabs)).
    OpenTabs {
        /// What to open.
        folders: Vec<Location>,
    },
    /// Hand these files to the dialog that the window answers: where another window would open them, this one chooses
    /// them ([`Choosing`](super::Choosing)).
    Choose {
        /// The files, by paths that any program can read.
        files: Vec<PathBuf>,
    },
    /// List files of every kind, whichever the dialog that the window answers asks for.
    EveryKind,
    /// Show this page of a plugin beside the files.
    PageBeside(PageBeside),
}

/// A page of a plugin that belongs beside the files, and not in a tab or in a dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageBeside {
    /// The plugin, by its folder's name.
    pub plugin: String,
    /// The place or the command that has the page, by its label.
    pub shows: (Shows, String),
    /// What the command is for.
    pub targets: Arc<[Target]>,
}

/// What failed, for the title of the error notice that says why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ActionFailure {
    /// `Couldn't open the file` (Open with the editor).
    OpenFile,
    /// `Couldn't open the app picker` (Open with…).
    AppPicker,
    /// `Couldn't open File Explorer` (Show in File Explorer, Show the archive in File Explorer, and the
    /// notices' Open button).
    FileExplorer,
    /// `Couldn't take it out of Recent`.
    Recent,
    /// `Couldn't set the desktop background`.
    Wallpaper,
    /// `Couldn't free up space` (Free up space).
    FreeUpSpace,
    /// `Couldn't change what's kept on this device` (Always keep on this device, and taking it back).
    CloudKept,
    /// `Couldn't calculate folder sizes`.
    FolderSizes,
}

/// What the menu actions tell the person. Carried by [`ExplorerEvent::Action`](super::ExplorerEvent::Action):
/// the workspace turns each into a notification with `t!`, the wording in the docs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ActionNotice {
    /// Error with `message` as the description, the title of the failure.
    Failed {
        /// What failed, which gives the title.
        what: ActionFailure,
        /// Why it failed, as the description.
        message: String,
    },
    /// Success: `“{name}” is now your desktop background`.
    WallpaperSet {
        /// The picture that is now the background.
        path: String,
    },
    /// Error, description `detail` (up to three `{name}: {error}` lines joined by a line break): `Couldn't
    /// rotate {what}`, `{what}` being `plural(count, "picture")`.
    RotateFailed {
        /// How many pictures couldn't be rotated.
        count: usize,
        /// Up to three `{name}: {error}` lines.
        detail: String,
    },
    /// Success, 2.5 s: `Took “{name of the path}” out of Recent` for one path, else `Took {plural(count,
    /// "item")} out of Recent`.
    TookOutOfRecent {
        /// The paths taken out of Recent.
        paths: Vec<String>,
    },
    /// Success: `Keeping “{name}” on this device` (Keep), `Freeing up space from “{name}”` (Free) or `“{name}” no
    /// longer always kept on this device` (Auto) for one path, and the same sentences with `{items}`,
    /// `plural(count, "item")`, in place of `“{name}”` for several.
    CloudPinned {
        /// How the files are kept now.
        state: PinState,
        /// The paths of the cloud files that were changed.
        paths: Vec<String>,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_size_run_tells_its_total_only_once_it_is_over() {
        let mut run = SizeRun {
            sizes: Arc::new(HashMap::from([("src".to_string(), 7)])),
            total: 10,
            on_disk: TakenUp::Unknown,
            elapsed: 2.0,
            running: true,
            engine: "pdu".into(),
            lane: TabId(1),
            version: 1,
            run: 1,
        };
        assert_eq!(run.size_of("src"), Some(7));
        assert_eq!(
            run.size_of("SRC"),
            None,
            "names are compared as the listing spells them"
        );
        assert!(run.sized().is_none());
        run.running = false;
        assert_eq!(
            run.sized(),
            Some(SizedLine {
                engine: "pdu",
                total: 10,
                elapsed: 2.0
            })
        );
    }
}
