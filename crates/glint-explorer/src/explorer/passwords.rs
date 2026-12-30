//! The passwords of archives: how long Glint keeps them, and what is on screen once it has forgotten one.
//!
//! glint-core keeps the password that opened an archive, so that it is asked for once. Glint forgets all of them when
//! its window closes or goes to the tray ([`Explorer::forget_passwords`]) and before the PC sleeps, and each one that
//! nothing has used for a while ([`KEPT_FOR`]). Looking at an archive uses its password: its tab is on screen, or its
//! preview, in the window that has the keyboard, and somebody is at the PC.
//!
//! An archive without its password is as it was at first. A tab in it is read again, and its files are locked. One whose
//! list of files is encrypted too can't be read: its tab goes to the folder that the archive is in, and Back leads into it
//! again, which asks for the password.

use super::model::Explorer;
use super::nav::{Landed, Walk, navigate_in};
use super::types::{ExplorerEvent, ListKind, NavOptions, TabId};
use glint_core::archive::Forgotten;
use glint_model::location::Location;
use gpui_kit::{App, AsyncApp, Context, EntityId, Subscription, Task, WeakEntity};
use std::time::Duration;

/// How long a password is kept that nothing uses. The dialog that asks for one says it too.
pub const KEPT_FOR: Duration = Duration::from_mins(15);
/// How often Glint looks for those. Somebody who hasn't touched the keyboard or the mouse since the last time isn't looking
/// at anything.
pub(super) const LOOKS_EVERY: Duration = Duration::from_mins(1);

/// What has Glint forget the passwords that it keeps, for as long as it keeps any.
pub(super) struct Forgetting {
    /// Looks for those that nothing uses.
    _looks: Task<()>,
    /// Hears that the PC is about to sleep.
    _sleep: Subscription,
}

impl Explorer {
    /// A password has opened something, so Glint keeps it from now on, until one of the times it forgets it.
    pub fn password_given(&mut self, cx: &mut Context<Self>) {
        if self.forgetting.is_some() {
            return;
        }
        let explorer = cx.weak_entity();
        let sleep = cx.on_system_sleep(move |cx| {
            explorer.update(cx, Self::forget_passwords).ok();
        });
        // This ends when nothing is kept any more, as `forget` drops it then.
        let looks = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(LOOKS_EVERY).await;
                if this.update(cx, Self::forget_unused).is_err() {
                    return;
                }
            }
        });
        self.forgetting = Some(Forgetting {
            _looks: looks,
            _sleep: sleep,
        });
    }

    /// Forgets every password: nobody sees the window any more.
    pub fn forget_passwords(&mut self, cx: &mut Context<Self>) {
        self.forget(&[], Duration::ZERO, cx);
    }

    /// Forgets the passwords that nothing has used for a while.
    fn forget_unused(&mut self, cx: &mut Context<Self>) {
        let looked_at = self.looked_at(cx);
        self.forget(&looked_at, KEPT_FOR, cx);
    }

    /// The preview `shown_by` of an archive shows the folder `place` in it from now on, or none any more.
    pub fn set_previewed(&mut self, shown_by: EntityId, place: Option<Location>) {
        self.previewed.retain(|(by, _)| *by != shown_by);
        self.previewed.extend(place.map(|place| (shown_by, place)));
    }

    /// The places that somebody is looking at now.
    fn looked_at(&self, cx: &App) -> Vec<String> {
        if cx.active_window().is_none() || self.source.idle() >= LOOKS_EVERY {
            return Vec::new();
        }
        let shown = self.visible_tabs().into_iter().filter_map(|id| self.tabs.get(&id));
        let previewed = self.previewed.iter().map(|(_, place)| place);
        let places = shown.map(|tab| &tab.location).chain(previewed);
        places.map(|place| place.text().into_owned()).collect()
    }

    /// Forgets the passwords that nothing has used for `unused`, and shows what they opened as locked.
    fn forget(&mut self, looked_at: &[String], unused: Duration, cx: &mut Context<Self>) {
        if self.forgetting.is_none() {
            return;
        }
        let Forgotten { locked, more } = self.source.forget_passwords(looked_at, unused);
        if !more {
            self.forgetting = None;
        }
        if !locked.is_empty() {
            self.show_locked(locked, cx);
        }
    }

    /// Nothing is left on screen, or kept for later, that was read with the passwords of the archives `locked`.
    fn show_locked(&mut self, locked: Vec<String>, cx: &mut Context<Self>) {
        self.drop_results_in(&locked);
        self.drop_ready_drag_of(&locked, cx);
        let inside = |location: &Location| locked.iter().any(|archive| location.is_in(archive));
        let tabs: Vec<TabId> = self
            .tabs
            .values()
            .filter(|tab| tab.ready && inside(&tab.location))
            .map(|tab| tab.id)
            .collect();
        for tab in tabs {
            self.show_tab_locked(tab, &locked, cx);
        }
        // The Columns view lists the folders beside the tab's by itself.
        cx.emit(ExplorerEvent::ListAgain);
        cx.emit(ExplorerEvent::Locked(locked));
    }

    /// Reads tab `id` again, which is in one of the archives `locked`.
    fn show_tab_locked(&mut self, id: TabId, locked: &[String], cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get_mut(&id) else {
            return;
        };
        if tab.loading || tab.nav.selecting {
            // On its way elsewhere. Only if that doesn't open is this one read again.
            tab.nav.reload_waiting = true;
            return;
        }
        let from = tab.location.clone();
        let search = tab.find.as_ref().map(|find| (find.query.clone(), find.again()));
        let again = NavOptions {
            no_history: true,
            quiet: true,
            silent: true,
            ..NavOptions::in_tab(id)
        };
        let landing = self.navigate_landing(from.clone(), again, cx);
        let locked = locked.to_vec();
        cx.spawn(async move |this, cx| match landing.await {
            // The results of a search stay when the folder is read again.
            Landed::Opened => {
                if let Some((query, wider)) = search
                    && let Ok(searching) = this.update(cx, |this, cx| this.run_find_in(id, &query, &wider, cx))
                {
                    searching.await;
                }
            }
            Landed::Failed(ListKind::Password, _) => {
                leave_locked(&this, cx, id, from).await;
                // The search that the tab showed there is a place in its Back now.
                this.update(cx, |this, _| this.drop_results_in(&locked)).ok();
            }
            Landed::Failed(..) => {
                // It says why, as whenever a folder can't be read again.
                if let Ok(reading) = this.update(cx, |this, cx| this.reload(Some(id), cx)) {
                    reading.await;
                }
            }
            Landed::Superseded => {}
        })
        .detach();
    }

    /// Lets go of the results kept for Back and Forward of the searches in `archives`. A search without them runs again when
    /// it comes back.
    fn drop_results_in(&mut self, archives: &[String]) {
        for tab in self.tabs.values_mut() {
            let visits = tab.back.iter_mut().chain(&mut tab.forward);
            for search in visits.filter_map(|visit| visit.search.as_mut()) {
                if archives.iter().any(|archive| search.scope.is_in(archive)) {
                    search.run = None;
                }
            }
        }
    }
}

/// Takes tab `id`, which is at `from` in an archive that doesn't open any more, to the nearest folder above it that does,
/// with the archive selected there.
async fn leave_locked(this: &WeakEntity<Explorer>, cx: &mut AsyncApp, id: TabId, mut from: Location) {
    while !from.is_this_pc() {
        let above = from.parent();
        let up = NavOptions {
            silent: true,
            select: Some(vec![from.to_path_buf()]),
            ..NavOptions::in_tab(id)
        };
        if navigate_in(this, cx, above.clone(), up).await != Walk::Failed {
            return;
        }
        from = above;
    }
}
