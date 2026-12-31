//! The button over the corner of a picture, which copies it. It is at the same place for every picture, while the row
//! under a picture has that tool only where there is room for it.

use super::tools::{Tool, hint};
use super::{PictureView, Ready, say_copied};
use crate::clipboard::Check;
use crate::components::preview::toolbar::tool_button;
use crate::kit::prelude::*;

impl PictureView {
    /// The button that copies the picture, to be placed over its corner. None where the picture can't be copied, nor
    /// while the colors lens is on, which is for what the button would hide too.
    pub(super) fn copy_button(&self, ready: &Ready, window: &mut Window, cx: &mut Context<Self>) -> Option<Button> {
        if self.colors || !self.tools_for(ready).contains(&Tool::Copy) {
            return None;
        }
        let check = window.use_keyed_state("preview-copied", cx, |_, _| Check::default());
        let (glyph, name) = self.look(Tool::Copy);
        let (glyph, hint) = check.read(cx).or(glyph, hint(Tool::Copy));
        let check = check.downgrade();
        let button = tool_button("preview-copy-over", glyph, name, hint)
            .disabled(self.copying.is_some())
            .on_click(cx.listener(move |this, _, window, cx| {
                // That of an earlier copy.
                check.update(cx, |check, cx| check.show(false, cx)).ok();
                this.copy(by_check(check.clone()), window, cx);
            }));
        Some(button)
    }
}

/// Says that a picture is on the clipboard: by `check` on the button that was pressed, or in a notice once that is gone,
/// since another file may be shown by then.
fn by_check(check: WeakEntity<Check>) -> impl FnOnce(&mut Window, &mut App) {
    move |window, cx| {
        if check.update(cx, |check, cx| check.show(true, cx)).is_err() {
            say_copied(window, cx);
        }
    }
}
