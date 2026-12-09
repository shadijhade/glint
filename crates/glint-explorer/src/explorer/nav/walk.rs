//! Navigations that an async task waits for.

use crate::explorer::model::Explorer;
use crate::explorer::types::{NavOptions, TabId};
use glint_model::location::Location;
use gpui_kit::{AsyncApp, Context, Task, WeakEntity};

/// How a navigation inside an async task ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::explorer) enum Walk {
    /// The folder opened.
    Opened,
    /// It couldn't be listed (or the tab is gone).
    Failed,
    /// A newer navigation in the same tab took over while it was under way.
    Superseded,
}

/// A navigation started on behalf of a walk (opening a tab's folder, then its parents), to be waited for.
pub(in crate::explorer) struct Walking {
    task: Task<bool>,
    id: TabId,
    /// The tab's navigation number the walk's own took.
    seq: Option<u64>,
}

impl Walking {
    /// Waits for it.
    pub(crate) async fn finish(self, this: &WeakEntity<Explorer>, cx: &mut AsyncApp) -> Walk {
        if self.task.await {
            return Walk::Opened;
        }
        // A walk up to the parent folder stops when the tab's newest navigation isn't its own: the person has meanwhile
        // opened something else in the tab, and the walk would take the tab away from them.
        match this.update(cx, |this, _| this.tabs.get(&self.id).map(|t| t.nav.seq)) {
            Ok(now) if now == self.seq => Walk::Failed,
            Ok(_) => Walk::Superseded,
            Err(_) => Walk::Failed,
        }
    }
}

impl Explorer {
    /// Starts opening `target` in a tab now (the tab's navigation number is taken at once), to wait for with
    /// [`Walking::finish`].
    pub(in crate::explorer) fn begin_walk(
        &mut self,
        id: TabId,
        target: Location,
        options: NavOptions,
        cx: &mut Context<Self>,
    ) -> Walking {
        let options = NavOptions {
            tab: Some(id),
            ..options
        };
        let task = self.navigate_task(target, options, cx);
        Walking {
            task,
            id,
            seq: self.tabs.get(&id).map(|t| t.nav.seq),
        }
    }
}

/// Opens a folder from inside an async task and waits for the answer.
pub(in crate::explorer) async fn navigate_in(
    this: &WeakEntity<Explorer>,
    cx: &mut AsyncApp,
    target: Location,
    options: NavOptions,
) -> Walk {
    let started = this.update(cx, |this, cx| {
        let id = options.tab.unwrap_or_else(|| this.active_tab_id());
        this.begin_walk(id, target, options, cx)
    });
    match started {
        Ok(walking) => walking.finish(this, cx).await,
        Err(_) => Walk::Failed,
    }
}
