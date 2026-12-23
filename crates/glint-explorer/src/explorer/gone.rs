//! What an operation took from where it was leaves the lists at once.
//!
//! Reading a folder again can take seconds on the disk that has just moved or deleted something, and nothing reads a
//! search's results again. The operation's report says which items went, so every list that has them loses them as the
//! notice comes up. The read that follows only confirms it.

use super::model::{Explorer, ROWS_IN_BACKGROUND, let_go};
use super::nav::same_item;
use super::ops_types::{FileOp, ItemResult, Performed};
use super::tab::{PathSet, Selection, Tab};
use super::types::TabId;
use glint_model::entries::FileEntry;
use glint_model::location::Location;
use gpui_kit::{AppContext as _, Context};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The items that `op` took from where they were, as far as `performed` says so. One deleted for good has no new
/// place in it, and neither has a skipped one: those count once nothing was skipped. One moved to where it was is
/// still there.
fn gone_by(op: &FileOp, performed: &Performed) -> PathSet {
    let all: &[PathBuf] = match op {
        FileOp::Delete { paths, .. } | FileOp::Purge { paths } if performed.completed => paths,
        FileOp::Delete { .. } | FileOp::Purge { .. } | FileOp::Move { .. } => &[],
        _ => return PathSet::default(),
    };
    let went = |item: &&ItemResult| item.to.as_deref().is_some_and(|to| !same_item(to, &item.from));
    let gone = performed.items.iter().filter(went).map(|item| &item.from).chain(all);
    gone.map(PathBuf::as_path).collect()
}

/// The list that `tab` shows, a search's or a folder's.
fn list_of(tab: &mut Tab) -> Option<&mut Arc<[FileEntry]>> {
    match (&mut tab.find, &mut tab.listing) {
        (Some(find), _) => Some(&mut find.entries),
        (None, Some(listing)) => Some(&mut listing.entries),
        (None, None) => None,
    }
}

impl Explorer {
    /// Takes what `op` took from where it was out of every list that has it, on screen or not.
    pub(super) fn drop_gone(&mut self, op: &FileOp, performed: &Performed, cx: &mut Context<Self>) {
        let gone = Arc::new(gone_by(op, performed));
        if gone.is_empty() {
            return;
        }
        let folders: HashSet<&Path> = gone.iter().filter_map(Path::parent).collect();
        // A folder's list has nothing from another folder. A search's, Recent's and the Gallery's have.
        let may_have = self.tabs.values().filter(|tab| match &tab.location {
            Location::Disk(folder) if tab.find.is_none() => folders.contains(folder.as_path()),
            _ => true,
        });
        let lists: Vec<TabId> = may_have.map(|tab| tab.id).collect();
        let on_screen = self.visible_tabs();
        for id in lists {
            self.drop_gone_from(id, &gone, cx);
            if on_screen.contains(&id) {
                self.confirm_soon(id, cx);
            }
        }
    }

    /// Takes the items at `gone` out of the list that tab `id` shows and out of its selection. A frozen folder keeps
    /// them in their places, and dims them once it is read again.
    pub(super) fn drop_gone_from(&mut self, id: TabId, gone: &Arc<PathSet>, cx: &mut Context<Self>) {
        let frozen = self.freezes.holds(id);
        let Some(tab) = self.tabs.get_mut(&id) else {
            return;
        };
        let searched = tab.find.is_some();
        // A search can have found what is in a folder that went, too.
        let depth = if searched { usize::MAX } else { 1 };
        let set = gone.clone();
        let stays = move |path: &Path| !path.ancestors().take(depth).any(|at| set.contains(at));
        let list = list_of(tab).filter(|_| searched || !frozen).cloned();

        let was = &tab.selection;
        if !was.iter().all(&stays) {
            let left: Vec<&Path> = was.iter().filter(|path| stays(path)).collect();
            let keep = |path: Option<&Path>| path.filter(|path| stays(path)).map(Path::to_path_buf);
            let focus = keep(was.focus()).or_else(|| left.last().map(|path| path.to_path_buf()));
            let anchor = keep(was.anchor()).or_else(|| focus.clone());
            let selection = Selection {
                paths: Arc::new(left.into_iter().collect()),
                anchor,
                focus,
            };
            self.apply_selection(id, selection, cx);
        }

        let Some(was) = list else {
            return;
        };
        let from = was.clone();
        let left = move || -> Option<Arc<[FileEntry]>> {
            let went = !from.iter().all(|entry| stays(&entry.path));
            went.then(|| from.iter().filter(|entry| stays(&entry.path)).cloned().collect())
        };
        // Copying what stays of 100,000 items takes some 50 ms. A search's results are changed here all the same: more
        // of them can be on their way, which are added to these.
        if searched || was.len() <= ROWS_IN_BACKGROUND {
            self.list_instead(id, &was, left(), cx);
            return;
        }
        let left = cx.background_spawn(async move { left() });
        cx.spawn(async move |this, cx| {
            let left = left.await;
            this.update(cx, |this, cx| this.list_instead(id, &was, left, cx)).ok();
        })
        .detach();
    }

    /// Has tab `id` show the list `left`, if there is one, instead of `was`. A list that is newer than `was` stays.
    fn list_instead(
        &mut self,
        id: TabId,
        was: &Arc<[FileEntry]>,
        left: Option<Arc<[FileEntry]>>,
        cx: &mut Context<Self>,
    ) {
        let list = self.tabs.get_mut(&id).and_then(list_of);
        let (Some(list), Some(left)) = (list.filter(|list| Arc::ptr_eq(list, was)), left) else {
            return;
        };
        let_go(Some(std::mem::replace(list, left)), cx);
        self.rebuild_rows(id, cx);
        self.tab_changed(id, cx);
    }

    /// Reads tab `id`'s folder again, unless what follows the operation does so first. A read that began before the
    /// operation would bring back what went, until the next one.
    fn confirm_soon(&mut self, id: TabId, cx: &mut Context<Self>) {
        let in_folder = |tab: &&Tab| tab.find.is_none() && matches!(tab.location, Location::Disk(_));
        let Some(seq) = self.tabs.get(&id).filter(in_folder).map(|tab| tab.nav.seq) else {
            return;
        };
        cx.spawn(async move |this, cx| {
            this.update(cx, |this, cx| {
                if this.tabs.get(&id).is_some_and(|tab| tab.nav.seq == seq) {
                    this.reload(Some(id), cx).detach();
                }
            })
            .ok();
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::super::ops_types::{Confirmation, Deleting};
    use super::*;

    #[test]
    fn only_what_left_its_place_is_gone() {
        let gone = |op: &FileOp, completed: bool, items: &[(&str, Option<&str>)]| -> Vec<String> {
            let items = items.iter().map(|(from, to)| ItemResult {
                from: from.into(),
                to: to.map(PathBuf::from),
            });
            let performed = Performed {
                completed,
                items: items.collect(),
                uncarried: Vec::new(),
            };
            let gone = gone_by(op, &performed);
            gone.iter().map(|path| path.display().to_string()).collect()
        };
        let paths = || vec![PathBuf::from("C:\\a\\1"), PathBuf::from("C:\\a\\2")];
        let delete = FileOp::Delete {
            paths: paths(),
            how: Deleting::ToRecycleBin,
            confirm: Confirmation::Skip,
        };
        let binned = ("C:\\a\\1", Some("C:\\$Recycle.Bin\\1"));
        let without_a_place = ("C:\\a\\2", None);
        assert_eq!(
            gone(&delete, true, &[binned, without_a_place]),
            ["C:\\a\\1", "C:\\a\\2"]
        );
        assert_eq!(
            gone(&delete, false, &[binned, without_a_place]),
            ["C:\\a\\1"],
            "one was skipped"
        );
        let purge = FileOp::Purge { paths: paths() };
        assert_eq!(gone(&purge, true, &[]).len(), 2);
        assert!(gone(&purge, false, &[]).is_empty(), "it was cancelled");
        let to = |dest: &str| FileOp::Move {
            sources: paths(),
            dest: dest.into(),
        };
        assert_eq!(
            gone(&to("C:\\b"), true, &[("C:\\a\\1", Some("C:\\b\\1")), without_a_place]),
            ["C:\\a\\1"]
        );
        assert!(
            gone(&to("C:\\a"), true, &[("C:\\a\\1", Some("C:\\A\\1"))]).is_empty(),
            "it was there"
        );
        let copy = FileOp::Copy {
            sources: paths(),
            dest: "C:\\b".into(),
        };
        assert!(
            gone(&copy, true, &[("C:\\a\\1", Some("C:\\b\\1"))]).is_empty(),
            "a copy leaves what it was made from"
        );
    }
}
