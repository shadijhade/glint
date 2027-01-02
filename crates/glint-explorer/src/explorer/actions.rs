//! The menus' remaining actions: open with an app, Run in Windows Sandbox, Open in new window, Open file location,
//! Remove from Recent, Show in File Explorer, Rename items in this folder, Set as desktop background, Rotate, cloud
//! files' pins, scripts, and Show in File Explorer on demand.
//!
//! Each method checks what it needs, then spawns a task that asks the
//! [`Source`](super::Source); the work is glint-core's (or the shell's), on its own threads, and the UI thread only
//! awaits. The person is told with [`ExplorerEvent::Action`] (toasts), and sent work with [`ExplorerEvent::Request`] (a
//! window, the terminal, a tool install). Every method returns a `Task` that resolves when it is all done; detach it to
//! let it run. (The menu event each answers is named in the method's doc; the folder sizes are in `sizes.rs`.)

use super::actions_types::{ActionFailure, ActionNotice, PinState, QuarterTurn, Request, SizeRun};
use super::archive_types::OpenHow;
use super::model::Explorer;
use super::open::open_with;
use super::source::Fut;
use super::tab::Tab;
use super::types::{ExplorerEvent, NavOptions, TabId};
use glint_model::location::Location;
use glint_model::paths::into_text;
use gpui_kit::{AsyncApp, Context, Task, WeakEntity};
use std::collections::{HashMap, HashSet};
use std::fmt::Display;
use std::io;
use std::path::{Path, PathBuf};

/// What the menu actions keep in the [`Explorer`]: the folder sizes measured (`sizes.rs`).
#[derive(Default)]
pub(super) struct ActionState {
    /// Folder sizes by the folder's path (lower case, no trailing separator).
    pub sizes: HashMap<String, SizeRun>,
    /// Counts runs and sizes' versions; never reused.
    pub run_seq: u64,
    /// Folders, as in `sizes`, that aren't measured by themselves until they are opened again: somebody stopped it, or it
    /// failed.
    pub left_unmeasured: HashSet<String>,
}

impl Explorer {
    fn say(notice: ActionNotice, cx: &mut Context<Self>) {
        cx.emit(ExplorerEvent::Action(notice));
    }

    /// Says an action failed, and why in `error`'s words.
    fn failed(what: ActionFailure, error: impl Display, cx: &mut Context<Self>) {
        let message = error.to_string();
        Self::say(ActionNotice::Failed { what, message }, cx);
    }

    /// "Open with its app", "Open with {editor}" and "Open with…" for a file on disk (the menu's
    /// `OpenWithItsApp`, `OpenWithEditor` and `OpenWithPicker` with `extract_first` false): its app as a
    /// double-click opens it ([`Explorer::open_file`]; a shortcut to a folder opens that folder), the editor in
    /// Settings, or Windows' app picker. Failing says `Couldn't open the file` (the editor) or `Couldn't open the
    /// app picker`. (A file in an archive goes through [`Explorer::open_archived_with`].)
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn open_on_disk(&mut self, path: &Path, how: &OpenHow, cx: &mut Context<Self>) -> Task<()> {
        let failure = match how {
            OpenHow::Default => {
                let opening = self.open_file(path, None, cx);
                return cx.spawn(async move |_, _| {
                    opening.await;
                });
            }
            OpenHow::Editor(_) | OpenHow::EditorAt { .. } => ActionFailure::OpenFile,
            OpenHow::Picker => ActionFailure::AppPicker,
        };
        let (path, how) = (path.to_path_buf(), how.clone());
        let from = self.active_tab_id();
        cx.spawn(async move |this, cx| {
            let opened = open_with(&this, cx, &path, &how).await;
            this.update(cx, |this, cx| match opened {
                Ok(()) => this.reload_other_recents(from, cx),
                Err(error) => Self::failed(failure, error, cx),
            })
            .ok();
        })
    }

    /// The folder a new window opens on for `folder`: `folder` when it is one, on a disk or in an archive, else the
    /// folder shown when none is given, and the home folder for a place that isn't a folder (This PC, the Recycle
    /// Bin).
    #[must_use]
    pub fn new_window_folder(&self, folder: Option<&Location>) -> Location {
        let wanted = folder.unwrap_or_else(|| self.current_location());
        if wanted.is_folder_path() {
            wanted.clone()
        } else {
            self.home_folder()
        }
    }

    /// "Open in new window" and Ctrl+N: a window of its own on `folder`, the folder shown when none is given; a place
    /// that isn't a folder (This PC, the Recycle Bin) gets the home folder ([`Explorer::new_window_folder`]). The
    /// window is another Glint.exe in secondary mode (`platform::secondary`), started by the workspace when it hears
    /// [`Request::NewWindow`]; a tab dragged out of its strip starts one at the drop point itself.
    pub fn open_in_new_window(&mut self, folder: Option<&Location>, cx: &mut Context<Self>) {
        if self.keeps_to_one_tab(folder.cloned(), cx) {
            return;
        }
        let folder = self.new_window_folder(folder);
        cx.emit(ExplorerEvent::Request(Request::NewWindow { folder }));
    }

    /// "Open file location": the folder the item is in opens in the active tab with it selected. (The text search mode
    /// is the workspace's: it switches back to Files first.)
    #[must_use = "dropping the task cancels the navigation; `.detach()` it to let it run"]
    pub fn reveal_in_app(&mut self, path: &Path, cx: &mut Context<Self>) -> Task<bool> {
        let options = NavOptions::default().selecting(path);
        self.navigate_task(Location::from_path(path).parent(), options, cx)
    }

    /// "Show in File Explorer" and "Show the archive in File Explorer": File Explorer opens with the items selected, a
    /// window for each folder they are in. Pass the archive file itself for an item in an archive. Failing says
    /// `Couldn't open File Explorer`.
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn reveal_in_file_explorer(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) -> Task<()> {
        let showing = self.source.reveal(paths);
        cx.spawn(async move |this, cx| {
            if let Err(error) = showing.await {
                this.update(cx, |_, cx| Self::failed(ActionFailure::FileExplorer, error, cx))
                    .ok();
            }
        })
    }

    /// Reads Recent again in the tabs on screen that show it. Nothing watches it, so that is done after its list was
    /// cleared, put back, turned on or off, after what it lists was renamed or moved, and when somebody is back at the
    /// window ([`Explorer::look_again`]).
    pub fn reload_recents(&mut self, cx: &mut Context<Self>) {
        self.reload_recents_but(None, cx);
    }

    /// A file was opened from tab `from`, and Recent has it now: it is read again in the other tabs on screen that show
    /// it. In that one the row that was clicked would jump to the top from under the pointer, so it waits until somebody
    /// is back at the window.
    pub(super) fn reload_other_recents(&mut self, from: TabId, cx: &mut Context<Self>) {
        self.reload_recents_but(Some(from), cx);
    }

    fn reload_recents_but(&mut self, left: Option<TabId>, cx: &mut Context<Self>) {
        for id in self.visible_tabs() {
            let shows = |tab: &Tab| tab.location.is_recent() && tab.find.is_none();
            if left != Some(id) && self.tabs.get(&id).is_some_and(shows) {
                self.reload(Some(id), cx).detach();
            }
        }
    }

    /// How many files Glint's own list of recent files has, for Settings to say.
    pub fn count_recent(&self) -> Fut<usize> {
        self.source.count_recent()
    }

    /// "Clear recent files": Glint's own list of them is emptied, and Recent lists what Windows keeps, if it keeps any.
    /// The task gives what the list held, for [`Explorer::restore_recent`] to put back, or why it couldn't be emptied.
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn clear_recent(&mut self, cx: &mut Context<Self>) -> Task<io::Result<Vec<u8>>> {
        let clearing = self.source.clear_recent();
        cx.spawn(async move |this, cx| {
            let held = clearing.await;
            this.update(cx, Self::reload_recents).ok();
            held
        })
    }

    /// Puts back what [`Explorer::clear_recent`] gave, beside what was opened since.
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn restore_recent(&mut self, held: Vec<u8>, cx: &mut Context<Self>) -> Task<io::Result<()>> {
        let restoring = self.source.restore_recent(held);
        cx.spawn(async move |this, cx| {
            let restored = restoring.await;
            this.update(cx, Self::reload_recents).ok();
            restored
        })
    }

    /// "Remove from Recent": they go out of Glint's own list, and their shortcuts out of Windows' Recent Items; the
    /// files stay where they are. Says [`ActionNotice::TookOutOfRecent`] or why it couldn't, and reads the active tab
    /// again either way.
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn forget_recent(&mut self, paths: Vec<String>, cx: &mut Context<Self>) -> Task<()> {
        let tab = self.active_tab_id();
        let forgetting = self.source.forget_recent(paths.clone());
        cx.spawn(async move |this, cx| {
            let notice = match forgetting.await {
                Ok(()) => ActionNotice::TookOutOfRecent { paths },
                Err(error) => ActionNotice::Failed {
                    what: ActionFailure::Recent,
                    message: error.to_string(),
                },
            };
            reload_after(&this, cx, tab, notice).await;
        })
    }

    /// "Rename items in this folder…": the batch rename opens with every row of the folder shown
    /// ([`ExplorerEvent::BatchRename`]). Archives, closed folders, the Recycle Bin, a server's list of shares and phones
    /// say they can't be changed so.
    pub fn batch_rename_folder(&mut self, cx: &mut Context<Self>) {
        let id = self.active_tab_id();
        if self.archive_of(Some(id)).is_some() {
            Self::read_only_notice(cx);
            return;
        }
        if self.closed_of(Some(id)) {
            self.closed_notice(Some(id), cx);
            return;
        }
        if self.recycle_bin_of(Some(id)) {
            Self::recycled_notice(cx);
            return;
        }
        let tab = self.tab(id);
        let folder = tab.map(|tab| tab.location.to_path_buf());
        if Self::kept_notice(tab.and_then(Tab::keeper), cx) || Self::device_notice(folder.as_slice(), cx) {
            return;
        }
        // The batch rename takes its paths as text.
        let paths: Vec<String> = self
            .tab(id)
            .map(|tab| tab.rows.iter().map(|row| into_text(row.path.clone())).collect())
            .unwrap_or_default();
        if !paths.is_empty() {
            cx.emit(ExplorerEvent::BatchRename(paths));
        }
    }

    /// "Set as desktop background". Says [`ActionNotice::WallpaperSet`] or why not.
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn set_wallpaper(&mut self, path: &Path, cx: &mut Context<Self>) -> Task<()> {
        let setting = self.source.set_wallpaper(path);
        // The path is only shown.
        let path = into_text(path);
        cx.spawn(async move |this, cx| {
            let notice = match setting.await {
                Ok(()) => ActionNotice::WallpaperSet { path },
                Err(error) => ActionNotice::Failed {
                    what: ActionFailure::Wallpaper,
                    message: error.to_string(),
                },
            };
            this.update(cx, |_, cx| Self::say(notice, cx)).ok();
        })
    }

    /// "Rotate right" and "Rotate left": each picture turned in place, one after another (a JPEG losslessly). Pictures
    /// that couldn't be turned are told together ([`ActionNotice::RotateFailed`], the first three with their reasons),
    /// and the active tab is read again.
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn rotate_pictures(&mut self, paths: Vec<PathBuf>, turn: QuarterTurn, cx: &mut Context<Self>) -> Task<()> {
        let tab = self.active_tab_id();
        let source = self.source.clone();
        cx.spawn(async move |this, cx| {
            let mut failed: Vec<String> = Vec::new();
            for path in &paths {
                if let Err(error) = source.rotate_image(path, turn).await {
                    // The name is only shown.
                    let name = into_text(path.file_name().unwrap_or_default());
                    failed.push(crate::t!("{name}: {error}", name = name, error = error).to_string());
                }
            }
            let notice = (!failed.is_empty()).then(|| ActionNotice::RotateFailed {
                count: failed.len(),
                detail: failed.iter().take(3).cloned().collect::<Vec<_>>().join("\n"),
            });
            match notice {
                Some(notice) => reload_after(&this, cx, tab, notice).await,
                None => reload_tab(&this, cx, tab).await,
            }
        })
    }

    /// "Always keep on this device", "Free up space" and taking the first back: OneDrive's, iCloud's and Dropbox's
    /// files. Says [`ActionNotice::CloudPinned`] or why not, and reads the active tab again.
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn cloud_pin(&mut self, paths: Vec<PathBuf>, state: PinState, cx: &mut Context<Self>) -> Task<()> {
        let tab = self.active_tab_id();
        let pinning = self.source.set_cloud_pin(paths.clone(), state);
        // The paths are only shown.
        let paths: Vec<String> = paths.into_iter().map(into_text).collect();
        cx.spawn(async move |this, cx| {
            let notice = match pinning.await {
                Ok(()) => ActionNotice::CloudPinned { state, paths },
                Err(error) => ActionNotice::Failed {
                    what: if state == PinState::Free {
                        ActionFailure::FreeUpSpace
                    } else {
                        ActionFailure::CloudKept
                    },
                    message: error.to_string(),
                },
            };
            if matches!(notice, ActionNotice::CloudPinned { .. }) {
                reload_after(&this, cx, tab, notice).await;
            } else {
                // A failure is told, and the folder is not read again (it did not change).
                this.update(cx, |_, cx| Self::say(notice, cx)).ok();
            }
        })
    }
}

/// Says `notice`, then reads the tab's folder again.
async fn reload_after(this: &WeakEntity<Explorer>, cx: &mut AsyncApp, tab: TabId, notice: ActionNotice) {
    this.update(cx, |_, cx| Explorer::say(notice, cx)).ok();
    reload_tab(this, cx, tab).await;
}

async fn reload_tab(this: &WeakEntity<Explorer>, cx: &mut AsyncApp, tab: TabId) {
    if let Ok(reloading) = this.update(cx, |this, cx| this.reload(Some(tab), cx)) {
        reloading.await;
    }
}
