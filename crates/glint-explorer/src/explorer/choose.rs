//! The explorer of a window that answers another program's Open, Save As or folder dialog
//! ([`platform::file_dialog`](crate::platform::file_dialog)).
//!
//! It lists only what the dialog asks for, and hands a file back ([`Request::Choose`]) where another window opens it.
//! It keeps to one tab in one pane: the window is there for one answer, so what opens in a tab, a pane or a window of
//! its own elsewhere opens in that tab here.

use super::actions_types::Request;
use super::archive::{busy_work, extracting};
use super::archive_types::{Doing, StagePurpose, Subject};
use super::model::Explorer;
use super::open::could_not_open;
use super::types::{ExplorerEvent, NavOptions};
use glint_model::entries::{FileEntry, is_off_disk};
use glint_model::file_dialog::FileKind;
use glint_model::location::Location;
use glint_model::paths::{into_text, is_shadow_path};
use gpui_kit::{Context, Task};
use std::path::PathBuf;

/// What a program's dialog asks for, as far as what is listed goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Choosing {
    /// A folder, so no file is listed.
    Folder,
    /// Files, of which the ones of this kind are listed.
    Files(FileKind),
}

impl Choosing {
    /// Whether `entry` is listed. A folder always is: the way to a file goes through it.
    pub(super) fn lists(&self, entry: &FileEntry) -> bool {
        entry.dir
            || match self {
                Self::Folder => false,
                Self::Files(kind) => kind.takes_lower(&entry.lower),
            }
    }

    /// Whether nothing is left out of a listing.
    fn lists_all(&self) -> bool {
        matches!(self, Self::Files(kind) if kind.takes_all())
    }
}

impl Explorer {
    /// What a program's dialog asks for, in the window that answers it. `None` in every other window.
    #[must_use]
    pub fn choosing(&self) -> Option<&Choosing> {
        self.choosing.as_ref()
    }

    /// Sets what the dialog that this window answers asks for: at start, and when another kind of file is chosen.
    pub fn set_choosing(&mut self, choosing: Choosing, cx: &mut Context<Self>) {
        if self.choosing.as_ref() == Some(&choosing) {
            return;
        }
        self.choosing = Some(choosing);
        let tabs: Vec<_> = self.tabs.keys().copied().collect();
        for tab in tabs {
            self.rebuild_rows(tab, cx);
        }
        self.changed(cx);
    }

    /// Asks for files of every kind ([`Request::EveryKind`]), where a folder has only ones that the dialog doesn't ask
    /// for.
    pub fn ask_for_every_kind(&mut self, cx: &mut Context<Self>) {
        cx.emit(ExplorerEvent::Request(Request::EveryKind));
    }

    /// What the rows leave out for the dialog, or `None` when they leave nothing out.
    pub(super) fn narrowed_to(&self) -> Option<Choosing> {
        self.choosing.clone().filter(|choosing| !choosing.lists_all())
    }

    /// Whether the window answers a dialog, and so has one tab. `location`, which another window would open in a tab, a
    /// pane or a window of its own, opens in that one.
    pub(super) fn keeps_to_one_tab(&mut self, location: Option<Location>, cx: &mut Context<Self>) -> bool {
        if self.choosing.is_none() {
            return false;
        }
        if let Some(location) = location {
            self.navigate_task(location, NavOptions::default(), cx).detach();
        }
        true
    }

    /// Hands `files` to the dialog, all of them or none. No program can read a file where it is in an archive, on a phone or
    /// in a previous version, so a copy of such a one is handed over, which is still there once this window has closed.
    pub(super) fn choose(files: Vec<FileEntry>, cx: &mut Context<Self>) -> Task<bool> {
        cx.spawn(async move |this, cx| {
            // All of those kinds of path are text.
            let text = |file: &FileEntry| into_text(file.path.as_path());
            // All that are in archives at once, as an archive may have to be read from its start.
            let off_disk: Vec<String> = files.iter().filter(|file| is_off_disk(file)).map(text).collect();
            let asked = off_disk.len();
            let mut extracted = Vec::new();
            if asked > 0 {
                match extracting(&this, cx, off_disk, StagePurpose::Program).await {
                    Ok(staged) if staged.paths.len() == asked && staged.skipped.is_empty() => extracted = staged.paths,
                    _ => return false,
                }
            }
            let mut extracted = extracted.into_iter();
            let mut paths = Vec::with_capacity(files.len());
            for file in files {
                if is_off_disk(&file) {
                    // In the order they were asked for.
                    paths.extend(extracted.next().map(PathBuf::from));
                } else if is_shadow_path(&text(&file)) {
                    let doing = Doing::CopyingOut(Subject::One(file.name.clone()));
                    match busy_work(&this, cx, doing, |source| source.version_copy(&file.path)).await {
                        Some(Ok(copy)) => paths.push(copy),
                        Some(Err(error)) => {
                            could_not_open(&this, cx, &file.path, error);
                            return false;
                        }
                        None => return false,
                    }
                } else {
                    paths.push(file.path);
                }
            }
            this.update(cx, |_, cx| {
                cx.emit(ExplorerEvent::Request(Request::Choose { files: paths }));
            })
            .is_ok()
        })
    }

    /// The files among the items selected in the active pane, in the order of their rows: what a dialog that asks for
    /// files is given. Empty when only folders are selected, or nothing is.
    #[must_use]
    pub fn chosen_files(&self) -> Vec<PathBuf> {
        self.active_tab()
            .map(|tab| {
                tab.rows
                    .chosen(&tab.selection)
                    .into_iter()
                    .filter(|entry| !entry.dir)
                    .map(|entry| entry.path.clone())
                    .collect()
            })
            .unwrap_or_default()
    }
}
