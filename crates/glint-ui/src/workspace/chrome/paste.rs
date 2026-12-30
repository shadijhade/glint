//! Ctrl+V, once nothing in the window has used it.

use super::escape::is_covered;
use crate::components::shown::{Shown, shown_in};
use crate::explorer;
use crate::kit::prelude::*;
use crate::workspace::Workspace;
use crate::{actions, shortcuts};

/// Whether `event` pastes into the folder shown: the key of Paste, with that folder's files in sight. The map and Time
/// Machine stand in their place, and what is pasted under those couldn't be seen.
fn pastes(event: &KeyDownEvent, window: &mut Window, cx: &mut App) -> bool {
    // Held down, the key repeats: once is enough.
    if event.is_held || !shortcuts::runs(&event.keystroke, &actions::Paste) || is_covered(window, cx) {
        return false;
    }
    let pane = explorer::explorer(cx).read(cx).active_pane();
    matches!(shown_in(pane, cx), Some(Shown::Grid | Shown::List | Shown::Columns))
}

impl Workspace {
    /// Paste with the keyboard outside the files (#173): on a button, in the preview, in the window itself.
    ///
    /// It is a listener on the root, as [`Workspace::escape_fallback`] is, and for the same reason: a text box has the key
    /// for itself.
    pub(super) fn paste_fallback(root: Stateful<Div>, cx: &mut Context<Self>) -> Stateful<Div> {
        root.on_key_down(cx.listener(|_, event: &KeyDownEvent, window, cx| {
            if pastes(event, window, cx) {
                Self::explorer(cx, |e, cx| e.paste(None, cx).detach());
                cx.stop_propagation();
            }
        }))
    }
}
