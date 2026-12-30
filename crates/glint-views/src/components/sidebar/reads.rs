//! The reads the sidebar starts on core's runtime: a folder's subfolders, the cloud drives, what the Recycle Bin holds,
//! the saved searches' counts and the tags.

use super::Sidebar;
use super::rows::{count_key, reads_files};
use crate::explorer::DriveKind;
use crate::kit::prelude::*;
use crate::{core_bridge, persistence, state};

impl Sidebar {
    /// Reads (again) the folders in `path`, on core's runtime (`load`).
    pub(super) fn load(&mut self, path: String, cx: &mut Context<Self>) {
        let read = self.tree.begin_read(&path);
        let hidden = state::settings(cx).show_hidden;
        let reading = (self.sources.subfolders)(path.clone(), hidden);
        cx.spawn(async move |this, cx| {
            let found = core_bridge::call(reading).await;
            this.update(cx, |this, cx| {
                if this.tree.finish_read(&path, read, found) {
                    this.refresh(cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Looks for the cloud drives on this PC, when they are wanted in the sidebar. One look at a time: a folder that
    /// doesn't answer keeps its thread, and every look in that time would leave one more waiting.
    pub(super) fn read_clouds(&mut self, cx: &mut Context<Self>) {
        if self.clouds.reading || !state::settings(cx).clouds.in_sidebar {
            return;
        }
        self.clouds.reading = true;
        let reading = (self.sources.clouds)();
        cx.spawn(async move |this, cx| {
            let found = core_bridge::call(reading).await;
            this.update(cx, |this, cx| {
                this.clouds.reading = false;
                if let Ok(found) = found
                    && this.clouds.found != found
                {
                    this.clouds.found = found;
                    this.refresh(cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Asks what the Recycle Bin holds, while it has a line here. One question at a time, as with the cloud drives: what
    /// changes meanwhile is asked about after it.
    pub(super) fn read_bin(&mut self, cx: &mut Context<Self>) {
        if self.bin.reading {
            self.bin.has_changed = true;
            return;
        }
        if !self.has_bin() {
            return;
        }
        self.bin.reading = true;
        let reading = self.explorer.read(cx).bin_holds();
        cx.spawn(async move |this, cx| {
            let held = reading.await;
            this.update(cx, |this, cx| {
                this.bin.reading = false;
                if this.bin.held != held {
                    this.bin.held = held;
                    this.refresh(cx);
                }
                if std::mem::take(&mut this.bin.has_changed) {
                    this.read_bin(cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Asks instant search how many items each saved search finds now. Searches whose filters read the files can't be
    /// counted by the index and show nothing.
    pub(super) fn recount(&mut self, cx: &mut Context<Self>) {
        // No index has what is on a phone.
        let drives = self.explorer.read(cx).drives().iter();
        let on_disk = drives.filter(|drive| drive.kind != DriveKind::Device);
        let drives: Vec<String> = on_disk.map(|drive| drive.path.clone()).collect();
        let saved = persistence::app(cx)
            .map(|a| a.saved_searches.clone())
            .unwrap_or_default();
        for search in saved {
            if reads_files(&search.query) {
                continue;
            }
            let roots = if search.folder.is_this_pc() {
                drives.clone()
            } else {
                // Instant search takes its roots as text.
                vec![search.folder.text().into_owned()]
            };
            if roots.is_empty() {
                continue;
            }
            let key = count_key(&search);
            let reading = (self.sources.saved_count)(search.query.clone(), roots);
            cx.spawn(async move |this, cx| {
                let found = core_bridge::call(reading).await;
                this.update(cx, |this, cx| {
                    let changed = match found {
                        Ok(Some(text)) => this.counts.insert(key, text.clone()).as_ref() != Some(&text),
                        _ => this.counts.remove(&key).is_some(),
                    };
                    if changed {
                        this.refresh(cx);
                    }
                })
                .ok();
            })
            .detach();
        }
    }

    /// Asks for every label and tag in use, with its count (`marks_all`, asked again whenever the recent tags change,
    /// and when what a search leaves out does): of what a search with the settings' "show hidden" and exclusions finds,
    /// as a click on a tag runs one.
    /// Where marks can't be counted the tags are asked of instant search as before, and where it can't either (it is
    /// off, or from before tags) the recent tags show instead.
    pub(super) fn read_tags(&mut self, cx: &mut Context<Self>) {
        self.tags_asked += 1;
        let asked = self.tags_asked;
        let counting = {
            let s = state::settings(cx);
            (s.show_hidden, s.find_exclusions.clone())
        };
        let marks = (self.sources.marks)(counting.0, counting.1.clone());
        self.counted_with = counting;
        let tags = (self.sources.tags)();
        cx.spawn(async move |this, cx| {
            let found = match core_bridge::call(marks).await {
                Ok(counted) => counted,
                Err(_) => (Vec::new(), core_bridge::call(tags).await.unwrap_or_default()),
            };
            this.update(cx, |this, cx| {
                if this.tags_asked != asked {
                    return;
                }
                let (labels, tags) = found;
                if this.indexed_tags != tags || this.indexed_labels != labels {
                    this.indexed_tags = tags;
                    this.indexed_labels = labels;
                    this.refresh(cx);
                }
            })
            .ok();
        })
        .detach();
    }
}
