//! A folder the keyboard comes to rest on in the list or the grid is read ahead: Enter is likely next.

use crate::explorer::Explorer;
use crate::keep::Keep;
use crate::kit::prelude::*;
use std::path::PathBuf;
use std::time::Duration;

/// How long the keyboard stays on a folder before it is read ahead. Its row or tile says what is in it as soon as it
/// has been read, so the wait is what is felt: long enough that holding an arrow key down reads nothing on the way,
/// and no longer.
const AFTER: Duration = Duration::from_millis(80);

/// The item the keyboard is on in a pane's tab, and the wait before it is read ahead when it is a folder.
#[derive(Default)]
pub(crate) struct ReadAhead {
    /// The focused item last looked at, once it was among the rows.
    focused: Option<PathBuf>,
    wait: Keep<Task<()>>,
}

impl ReadAhead {
    /// Follows the keyboard in pane `pane`'s tab: when it is on another item than before, the wait for the last one
    /// is dropped, and a folder is read ahead once the keyboard has stayed on it a moment.
    pub(crate) fn follow<T: 'static>(&mut self, explorer: &Entity<Explorer>, pane: usize, cx: &mut Context<T>) {
        let read = explorer.read(cx);
        let Some(tab) = read.pane_tab(pane) else { return };
        let focused = tab
            .selection
            .focus()
            .and_then(|path| tab.rows.position_of(path))
            .and_then(|at| tab.rows.get(at));
        if self.focused.as_deref() == focused.map(|entry| entry.path.as_path()) {
            return;
        }
        self.focused = focused.map(|entry| entry.path.clone());
        let folder = focused.filter(|entry| entry.dir).map(|entry| entry.path.clone());
        self.wait.hold(folder.map(|folder| after_rest(explorer, folder, cx)));
    }

    /// Another place is shown: the item focused there is read ahead even when its path is the one before.
    pub(crate) fn forget(&mut self) {
        self.focused = None;
    }
}

/// Reads `folder` ahead once the keyboard has stayed on it a moment. Dropping the task, as the keyboard moves on,
/// cancels it.
fn after_rest<T: 'static>(explorer: &Entity<Explorer>, folder: PathBuf, cx: &mut Context<T>) -> Task<()> {
    let explorer = explorer.downgrade();
    cx.spawn(async move |_, cx| {
        cx.background_executor().timer(AFTER).await;
        explorer
            .update(cx, |explorer, cx| explorer.prefetch_folder(&folder, cx))
            .ok();
    })
}
