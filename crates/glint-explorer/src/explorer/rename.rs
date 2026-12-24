//! Rename.
//!
//! The file list shows the rename box while [`Tab::renaming`](super::Tab::renaming) is `Some`. F2 sets it
//! ([`Explorer::begin_rename`]), and new items start renaming the same way. Enter and Tab in the box ask to rename the
//! item to what was typed ([`Explorer::commit_rename_in`], [`Explorer::step_rename_in`]), which clears it when the item
//! has its new name: a name that can't be stays in the box. Leaving the box ([`Explorer::leave_rename_in`]) and Escape
//! ([`Explorer::cancel_rename_in`]) clear it whatever comes of the rename.

use super::model::{Explorer, Seen};
use super::nav::same_item;
use super::ops::{in_folder, notify_failed, run_op, sharing};
use super::ops_types::{Failing, FileOp, NewItem, OpNotice, RenameStep};
use super::tab::{Selection, Tab};
use super::types::{ExplorerEvent, TabId};
use super::undo_types::{UndoAction, UndoWhat};
use glint_model::better_names::{Idea, Told, ideas, today};
use glint_model::entries::{FileEntry, RawEntry, is_archived, is_closed, is_online_only, is_recycled, with_details};
use glint_model::paths::into_text;
use glint_model::text::trim;
use gpui_kit::{AsyncApp, Context, Task, WeakEntity};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Instant;

/// The characters no Windows file name can contain.
pub(super) const INVALID_NAME_CHARS: [char; 9] = ['\\', '/', ':', '*', '?', '"', '<', '>', '|'];

/// What a typed name comes to, or `None` when there is nothing to rename to: Windows drops trailing dots and
/// spaces itself, so they go here too (`name.trim().replace(/[. ]+$/, "")`). `Err(())` for a name with a
/// character no Windows name can hold.
pub(super) fn clean_name(name: &str) -> Option<Result<&str, ()>> {
    let trimmed = trim(name).trim_end_matches(['.', ' ']);
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.contains(INVALID_NAME_CHARS) {
        return Some(Err(()));
    }
    Some(Ok(trimmed))
}

/// The folders typed as a new one's name, as in `2024\Q3`: its own name, and the folders that go in it, each in the one
/// before it. `None` for a name that is no such path.
fn folders_in(typed: &str) -> Option<(&str, Vec<String>)> {
    let names = trim(typed).trim_end_matches('\\').split('\\');
    let mut names = names.map(|name| clean_name(name)?.ok());
    let own = names.next()??;
    let inside = names.map(|name| name.map(str::to_owned));
    Some((own, inside.collect::<Option<_>>()?))
}

/// Makes the folders `names` in `folder`, each in the one before it. Where one can't be made, that is said, and those that
/// would be in it aren't tried.
async fn make_folders_in(this: &WeakEntity<Explorer>, cx: &mut AsyncApp, folder: &Path, names: Vec<String>) {
    let mut folder = folder.to_path_buf();
    for name in names {
        let Ok(making) = this.read_with(cx, |this, _| this.source.create_entry(&folder, &name, NewItem::Folder)) else {
            return;
        };
        match making.await {
            Ok(made) => folder = made,
            Err(error) => return notify_failed(this, cx, Failing::Create(NewItem::Folder), error),
        }
    }
}

/// Whether the item in the rename box of `tab` is gone from its folder, which was just read again. A Tab rename that is
/// still running moves the box on by itself, and an item deeper down, as in a search's results, isn't in the listing.
pub(super) fn renames_what_is_gone(tab: &Tab) -> bool {
    let Some(item) = tab.renaming.as_deref().filter(|_| !tab.rename_busy) else {
        return false;
    };
    let listed = |entry: &FileEntry| entry.path.as_os_str() == item.as_os_str();
    in_folder(item, Path::new(&tab.location.os_text())) && !tab.entries().iter().any(listed)
}

/// What follows a rename.
enum AfterRename {
    /// Nothing: the box is closed already.
    Nothing,
    /// The box opens on the next item (`Some`), or closes (`None`). When the rename fails it stays as it is.
    Step(Option<PathBuf>),
}

impl Explorer {
    /// Puts `path` in the rename box, and makes it the whole selection, the focus and the anchor.
    fn start_renaming(&mut self, tab: TabId, path: &Path, cx: &mut Context<Self>) {
        self.update_tab(tab, |t| {
            t.renaming = Some(path.to_path_buf());
            t.rename_busy = false;
            t.chosen = Some(Instant::now());
            t.selection = Selection::of([path]);
            t.selection.anchor = Some(path.to_path_buf());
            t.selection.focus = Some(path.to_path_buf());
        });
        cx.emit(ExplorerEvent::SelectionChanged(tab));
        self.tab_changed(tab, cx);
    }

    /// Starts renaming `made`, an item just made and shown in `tab` selected and focused: only while it is still the
    /// tab's focus, so a person who has moved on since gets no rename box on what they turned to. Answers whether it does.
    pub(super) fn rename_made(&mut self, tab: TabId, made: &Path, cx: &mut Context<Self>) -> bool {
        let is_on = self.is_on(tab, made);
        if is_on {
            self.update_tab(tab, |t| {
                t.renaming.clone_from(&t.selection.focus);
                t.rename_busy = false;
            });
            self.tab_changed(tab, cx);
        }
        is_on
    }

    /// Whether the keyboard is on `made` in `tab`, as it is once that is shown there, unless the person went on meanwhile.
    pub(super) fn is_on(&self, tab: TabId, made: &Path) -> bool {
        let focus = self.tabs.get(&tab).and_then(|t| t.selection.focus());
        focus.is_some_and(|focus| same_item(focus, made))
    }

    /// F2 (or Rename in a menu): puts `path` (by default the focused item, else the first selected) in the rename box
    /// and selects only it. Several items selected and no `path` given open the batch rename instead
    /// ([`ExplorerEvent::BatchRename`]). Archives, closed folders, the Recycle Bin and a server's shares say they can't be
    /// changed.
    pub fn begin_rename(&mut self, path: Option<&Path>, cx: &mut Context<Self>) {
        let id = self.active_tab_id();
        let Some(tab) = self.tabs.get(&id) else {
            return;
        };
        if tab.archive().is_some() {
            Self::read_only_notice(cx);
            return;
        }
        if tab.is_closed() {
            self.closed_notice(Some(id), cx);
            return;
        }
        if tab.is_recycle_bin() {
            Self::recycled_notice(cx);
            return;
        }
        if path.is_none() {
            // The items chosen are those of the selection that the list shows. The batch rename takes them as text.
            let chosen = tab
                .selection
                .iter()
                .filter(|p| tab.rows.position_of(p).is_some())
                .map(into_text)
                .collect::<Vec<_>>();
            if chosen.len() > 1 {
                if !Self::shared_notice(sharing(&chosen), cx) {
                    cx.emit(ExplorerEvent::BatchRename(chosen));
                }
                return;
            }
        }
        let target = path
            .map(Path::to_path_buf)
            .or_else(|| tab.selection.focus.clone())
            .or_else(|| tab.selection.iter().next().map(Path::to_path_buf));
        if let Some(target) = target
            && !Self::shared_notice(sharing(&[&target]), cx)
        {
            self.start_renaming(id, &target, cx);
        }
    }

    /// A pen's second tap on the name of `path`, the only item selected in `pane`: its rename box opens, as in File
    /// Explorer. Where nothing can be renamed it does nothing, and doesn't say why as F2 does: such a tap is often made
    /// for nothing at all.
    pub fn rename_clicked(&mut self, pane: usize, path: &Path, cx: &mut Context<Self>) {
        let id = self.pane_tab_id(pane);
        let Some(tab) = self.tabs.get(&id) else {
            return;
        };
        let fixed = tab.archive().is_some() || tab.is_closed() || tab.is_recycle_bin() || sharing(&[path]).is_some();
        let alone = tab.selection.len() == 1 && tab.selection.contains(path) && tab.rows.position_of(path).is_some();
        if alone && !fixed && tab.renaming.is_none() {
            self.start_renaming(id, path, cx);
        }
    }

    /// Ctrl+Shift+R, and the palette's batch rename: the batch rename opens with the items selected when several are,
    /// and with every item of the folder otherwise ([`Self::batch_rename_folder`]), as the item menu's "Rename items
    /// in this folder…" does. A search's results aren't a folder: there F2's rule holds ([`Self::begin_rename`]).
    pub fn batch_rename(&mut self, cx: &mut Context<Self>) {
        let folder = self.active_tab().is_some_and(|tab| {
            let mut chosen = tab.selection.iter().filter(|path| tab.rows.position_of(path).is_some());
            tab.find.is_none() && chosen.nth(1).is_none()
        });
        if folder {
            self.batch_rename_folder(cx);
        } else {
            self.begin_rename(None, cx);
        }
    }

    /// Better names for the item at `path` in `tab`, the best first: made of the name it has, and of what a file says of
    /// itself ([`Source::told`](super::source::Source::told)). That is read in the background, but not where Windows
    /// would have to download the file first.
    #[must_use = "dropping the task gives up on the names"]
    pub fn better_names(&self, tab: TabId, path: &Path, cx: &mut Context<Self>) -> Task<Vec<Idea>> {
        let Some(entry) = self.renamed_entry(tab, path) else {
            return Task::ready(Vec::new());
        };
        let source = self.source.clone();
        let telling = (!entry.dir && !is_online_only(&entry)).then(|| source.told(path));
        cx.spawn(async move |this, cx| {
            let told = match telling {
                Some(telling) => telling.await,
                None => Told::default(),
            };
            let listed = this.read_with(cx, |this, _| {
                let tab = this.tabs.get(&tab)?;
                Some((tab.listed_shared()?, tab.find.is_some()))
            });
            let Ok(Some((listed, is_search))) = listed else {
                return Vec::new();
            };
            let path = entry.path.clone();
            let making = cx.background_executor().spawn(async move {
                let folder = entry.path.parent();
                let beside = listed.iter().filter(|other| other.path.parent() == folder);
                let taken: HashSet<&str> = beside.map(|other| other.lower.as_str()).collect();
                let is_taken = |name: &str| taken.contains(name.to_lowercase().as_str());
                ideas(&entry.name, entry.dir, &told, &today(), is_taken)
            });
            let mut ideas = making.await;
            if is_search {
                // Its results don't say what else is in the item's folder.
                let places = ideas.iter().map(|idea| path.with_file_name(&idea.name)).collect();
                let free = source.missing(places).await;
                ideas.retain(|idea| free.contains(&path.with_file_name(&idea.name)));
            }
            ideas
        })
    }

    /// Escape in the rename box: closes it, renaming nothing. The active tab's.
    #[cfg(test)]
    pub fn cancel_rename(&mut self, cx: &mut Context<Self>) {
        let id = self.active_tab_id();
        self.cancel_rename_in(id, cx);
    }

    /// `Explorer::cancel_rename` for a tab (the pane the box is in may not be the active one).
    pub fn cancel_rename_in(&mut self, tab: TabId, cx: &mut Context<Self>) {
        if self.tabs.get(&tab).is_none_or(|t| t.renaming.is_none()) {
            return;
        }
        // A rename still running is called off too: when it was Tab's, the box doesn't open on the next item.
        self.update_tab(tab, |t| {
            t.renaming = None;
            t.rename_busy = false;
        });
        self.tab_changed(tab, cx);
    }

    /// [`Explorer::commit_rename_in`] in the active tab.
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    #[cfg(test)]
    pub fn commit_rename(&mut self, name: &str, cx: &mut Context<Self>) -> Task<bool> {
        let id = self.active_tab_id();
        self.commit_rename_in(id, name, cx)
    }

    /// Enter in the tab's rename box: renames the item to `name`, selects it under its new name and closes the box. A
    /// rename that fails (a name Windows refuses, one that is taken) is told and leaves the box where it is, with
    /// what was typed in it. An empty or unchanged name only closes it. Resolves whether the box closed.
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn commit_rename_in(&mut self, tab: TabId, name: &str, cx: &mut Context<Self>) -> Task<bool> {
        self.rename_and_open(tab, name, |_, _| None, cx)
    }

    /// The person left the tab's rename box, which closes: renames the item to `name` as Enter does, but the box is gone
    /// whatever comes of it. Resolves whether the item was renamed.
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn leave_rename_in(&mut self, tab: TabId, name: &str, cx: &mut Context<Self>) -> Task<bool> {
        if self.rename_busy(tab) {
            return Task::ready(false);
        }
        let Some(renaming) = self.tabs.get_mut(&tab).and_then(|t| t.renaming.take()) else {
            return Task::ready(false);
        };
        self.tab_changed(tab, cx);
        self.rename_to(tab, &renaming, name, AfterRename::Nothing, cx)
    }

    /// Whether a rename started with Enter or Tab is still being done in the tab (the box has nothing more to say).
    #[must_use]
    pub fn rename_busy(&self, tab: TabId) -> bool {
        self.tabs.get(&tab).is_some_and(|t| t.rename_busy)
    }

    /// Tab or Shift+Tab in the rename box: renames the item to `name` as Enter does, then opens the box on the next or
    /// previous item, as `step` says, in the order the list shows, sorted, grouped and filtered. An empty or unchanged
    /// name moves on as well. At the last (or first) item the box closes. Resolves whether it renamed or moved on.
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn step_rename_in(&mut self, tab: TabId, name: &str, step: RenameStep, cx: &mut Context<Self>) -> Task<bool> {
        let next = |t: &Tab, renaming: &Path| {
            let at = t.rows.position_of(renaming)?;
            let next = match step {
                RenameStep::Next => at.checked_add(1),
                RenameStep::Previous => at.checked_sub(1),
            };
            Some(t.rows.get(next?)?.path.clone())
        };
        self.rename_and_open(tab, name, next, cx)
    }

    /// Renames the item in the tab's box to `name`, then opens the box on the item that `next` finds, or closes it.
    fn rename_and_open(
        &mut self,
        tab: TabId,
        name: &str,
        next: impl FnOnce(&Tab, &Path) -> Option<PathBuf>,
        cx: &mut Context<Self>,
    ) -> Task<bool> {
        let Some(t) = self.tabs.get(&tab).filter(|t| !t.rename_busy) else {
            return Task::ready(false);
        };
        let Some(renaming) = t.renaming.clone() else {
            return Task::ready(false);
        };
        let next = next(t, &renaming);
        self.update_tab(tab, |t| t.rename_busy = true);
        self.rename_to(tab, &renaming, name, AfterRename::Step(next), cx)
    }

    /// The rename of the item at `renamed` is over, and its box can be used again. Answers whether that is still open: a
    /// slow drive leaves the time to close it with Escape or to open it on another item.
    fn rename_ended(&mut self, tab: TabId, renamed: &Path) -> bool {
        let open = |t: &Tab| t.rename_busy && t.renaming.as_deref() == Some(renamed);
        let is_open = self.tabs.get(&tab).is_some_and(open);
        if is_open {
            self.update_tab(tab, |t| t.rename_busy = false);
        }
        is_open
    }

    /// Opens the box on `next` (when it is still shown), or closes it, once the rename of the item at `renamed` is over.
    fn finish_step(&mut self, tab: TabId, renamed: &Path, next: Option<PathBuf>, cx: &mut Context<Self>) {
        if !self.rename_ended(tab, renamed) {
            return;
        }
        let is_shown = |path: &PathBuf| self.tabs.get(&tab).is_some_and(|t| t.rows.position_of(path).is_some());
        if let Some(next) = next.filter(is_shown) {
            self.start_renaming(tab, &next, cx);
        } else {
            self.update_tab(tab, |t| t.renaming = None);
            self.tab_changed(tab, cx);
        }
    }

    /// Renames the item at `renaming` to what was typed, and does what `then` says.
    fn rename_to(
        &mut self,
        tab: TabId,
        renaming: &Path,
        name: &str,
        then: AfterRename,
        cx: &mut Context<Self>,
    ) -> Task<bool> {
        let Some(entry) = self.renamed_entry(tab, renaming) else {
            if matches!(then, AfterRename::Step(_)) {
                self.update_tab(tab, |t| {
                    t.renaming = None;
                    t.rename_busy = false;
                });
                self.tab_changed(tab, cx);
            }
            return Task::ready(false);
        };
        // A rename that can't happen leaves the box as it is, to be fixed or escaped.
        let refused = |this: &mut Self| {
            if matches!(then, AfterRename::Step(_)) {
                this.update_tab(tab, |t| t.rename_busy = false);
            }
            Task::ready(false)
        };
        if is_archived(&entry) {
            Self::read_only_notice(cx);
            return refused(self);
        }
        if is_closed(&entry) {
            self.closed_notice(Some(tab), cx);
            return refused(self);
        }
        if is_recycled(&entry) {
            Self::recycled_notice(cx);
            return refused(self);
        }
        // A new folder can be given the folders that go in it with its name.
        let folders = self.is_new_folder(&entry.path).then_some(name);
        let (name, inside) = folders.and_then(folders_in).unwrap_or_else(|| (name, Vec::new()));
        // The name it has may end in a dot or a space: left as it is, it is no other name.
        let typed = if name == entry.name { None } else { clean_name(name) };
        let trimmed = match typed {
            Some(Ok(trimmed)) if trimmed != entry.name => trimmed.to_string(),
            Some(Err(())) => {
                cx.emit(ExplorerEvent::Operation(OpNotice::InvalidName));
                return refused(self);
            }
            // The name it was made with, and folders in it.
            _ if !inside.is_empty() => entry.name.clone(),
            // Nothing to rename to (empty, or the name it has): the box is done with this item.
            _ => {
                return match then {
                    AfterRename::Step(next) => {
                        self.finish_step(tab, renaming, next, cx);
                        Task::ready(true)
                    }
                    AfterRename::Nothing => Task::ready(false),
                };
            }
        };
        let seen = self.seen(tab);
        Self::rename_entry(tab, entry, (trimmed, inside), then, seen, cx)
    }

    /// Whether the folder at `path` was just made by New folder, with nothing done since that Undo would take back first. In
    /// its rename box `\` is no sign that a name can't have: `2024\Q3` names it and a folder in it.
    #[must_use]
    pub fn is_new_folder(&self, path: &Path) -> bool {
        self.ops.undo.last().is_some_and(|step| {
            let made = matches!(&step.action, UndoAction::Recycle(made) if made.as_slice() == [path]);
            made && matches!(step.what, UndoWhat::NewFolder(_))
        })
    }

    /// The item at `path` in the tab's listing, or in its search's results when it shows them.
    fn renamed_entry(&self, tab: TabId, path: &Path) -> Option<FileEntry> {
        let entries = self.tabs.get(&tab)?.listed();
        entries.iter().find(|e| e.path.as_os_str() == path.as_os_str()).cloned()
    }

    /// Renames `entry` to `trimmed` on disk and makes the folders `inside` it ([`make_folders_in`]), then shows the new
    /// name and does what `then` says. Answers whether it was renamed.
    fn rename_entry(
        tab: TabId,
        entry: FileEntry,
        (trimmed, inside): (String, Vec<String>),
        then: AfterRename,
        seen: Option<Seen>,
        cx: &mut Context<Self>,
    ) -> Task<bool> {
        cx.spawn(async move |this, cx| {
            let op = FileOp::Rename {
                path: entry.path.clone(),
                name: trimmed.clone().into(),
            };
            let failed = |this: &WeakEntity<Self>, cx: &mut AsyncApp| {
                if matches!(then, AfterRename::Step(_)) {
                    this.update(cx, |this, _| this.rename_ended(tab, &entry.path)).ok();
                }
                false
            };
            let done = if trimmed == entry.name {
                Ok(true)
            } else {
                let done = run_op(&this, cx, op).await;
                done.map(|done| done.is_some_and(|done| done.completed))
            };
            match done {
                Ok(false) => failed(&this, cx),
                Err(error) => {
                    notify_failed(
                        &this,
                        cx,
                        Failing::Rename {
                            name: entry.name.clone(),
                        },
                        error,
                    );
                    failed(&this, cx)
                }
                Ok(true) => {
                    let renamed = entry.path.with_file_name(&trimmed);
                    make_folders_in(&this, cx, &renamed, inside).await;
                    let updated = this
                        .update(cx, |this, cx| {
                            this.show_renamed(tab, &entry, &trimmed, &renamed, seen, cx)
                        })
                        .ok()
                        .flatten();
                    if let Some(navigation) = updated {
                        navigation.await;
                    }
                    if let AfterRename::Step(next) = then {
                        this.update(cx, |this, cx| this.finish_step(tab, &entry.path, next, cx))
                            .ok();
                    }
                    true
                }
            }
        })
    }

    /// The folder (or the search's results) shows the new name, selected, if the tab still shows what it showed
    /// when the rename started: a person who moved on keeps their place. So does one who went on to another item, which is
    /// also how the box is left with a click.
    fn show_renamed(
        &mut self,
        tab: TabId,
        entry: &FileEntry,
        name: &str,
        renamed: &Path,
        seen: Option<Seen>,
        cx: &mut Context<Self>,
    ) -> Option<Task<bool>> {
        let seen = seen.filter(|seen| self.still_shows(tab, Some(seen)))?;
        let t = self.tabs.get(&tab)?;
        let is_it = |now: &Path| same_item(now, &entry.path) || same_item(now, renamed);
        let went_on = t.selection.focus().is_some_and(|now| !is_it(now));
        let Some(find) = &t.find else {
            let (location, select) = (t.location.clone(), (!went_on).then(|| vec![renamed.to_path_buf()]));
            return Some(self.show_in(tab, location, select, seen.at, cx));
        };
        let selection = if went_on {
            t.selection.clone()
        } else {
            Selection::only(renamed)
        };
        let entries: Vec<FileEntry> = find
            .entries
            .iter()
            .map(|e| {
                if e.path.as_os_str() == entry.path.as_os_str() {
                    // The path is given, so no folder is joined to the name.
                    with_details(
                        RawEntry {
                            name: name.into(),
                            path: Some(renamed.to_path_buf()),
                            dir: e.dir,
                            size: e.size,
                            modified: e.modified,
                            attrs: e.attrs,
                            origin: e.origin.clone(),
                        },
                        "",
                    )
                } else {
                    e.clone()
                }
            })
            .collect();
        self.set_find_entries(tab, entries, selection, cx);
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_typed_name_loses_trailing_dots_and_spaces_like_windows_does() {
        assert_eq!(clean_name("  report.txt  "), Some(Ok("report.txt")));
        assert_eq!(clean_name("notes. . "), Some(Ok("notes")));
        assert_eq!(clean_name(" . "), None);
        assert_eq!(clean_name(""), None);
        // Dots inside a name stay.
        assert_eq!(clean_name("a.b.c"), Some(Ok("a.b.c")));
    }

    #[test]
    fn a_path_of_folders_is_told_from_what_is_none() {
        let path = |typed| folders_in(typed).map(|(own, inside)| (own, inside.join("|")));
        assert_eq!(path("2024\\Q3"), Some(("2024", "Q3".to_owned())));
        assert_eq!(
            path(" 2024 \\ Q3. \\ drafts\\ "),
            Some(("2024", "Q3|drafts".to_owned()))
        );
        assert_eq!(path("2024"), Some(("2024", String::new())));
        for other in [
            "",
            "\\",
            "\\2024",
            "2024\\\\Q3",
            "C:\\2024",
            "..\\2024",
            "2024\\Q?",
            "\\\\server\\share",
        ] {
            assert_eq!(path(other), None, "{other}");
        }
    }

    #[test]
    fn a_name_with_a_character_windows_refuses_is_told_apart_from_an_empty_one() {
        for bad in ["a\\b", "a/b", "a:b", "a*b", "a?b", "a\"b", "a<b", "a>b", "a|b"] {
            assert_eq!(clean_name(bad), Some(Err(())), "{bad}");
        }
        // Arabic names and spaces are fine.
        assert_eq!(clean_name("تقرير 2024.pdf"), Some(Ok("تقرير 2024.pdf")));
    }
}
