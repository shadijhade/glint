//! What is over the window. Windows' previewers draw above everything GPUI draws, so they are hidden while a menu or a
//! drawer is open. Dialogs need no cover, as the window knows of those.

use gpui_kit::{App, AppContext as _, AsyncApp, Entity, EventEmitter, Global};
use std::cell::Cell;

thread_local! {
    /// How many [`Cover`]s there are. Per thread, as the windows and what is over them live on the UI thread.
    static COVERS: Cell<usize> = const { Cell::new(0) };
}

/// Whether something that isn't a dialog is over the window.
pub(crate) fn is_covered() -> bool {
    COVERS.get() > 0
}

/// Emitted by [`covers`] when something came over the window.
pub(super) struct Covered;

/// The emitter of [`Covered`]. A previewer hears it at once: what came can be in the place of all that the window has, so
/// that the box it follows isn't drawn any more.
pub(super) struct Covers;

impl EventEmitter<Covered> for Covers {}

struct SharedCovers(Entity<Covers>);

impl Global for SharedCovers {}

/// The shared [`Covers`].
pub(super) fn covers(cx: &mut App) -> Entity<Covers> {
    if let Some(shared) = cx.try_global::<SharedCovers>() {
        return shared.0.clone();
    }
    let covers = cx.new(|_| Covers);
    cx.set_global(SharedCovers(covers.clone()));
    covers
}

/// Hides Windows' previewers for as long as this is held. What opens over the window, such as a menu, keeps one while
/// it is open. They come back once the last is gone.
#[must_use = "Windows' previewers come back as soon as this is dropped"]
pub struct Cover(AsyncApp);

impl Cover {
    /// Hides Windows' previewers.
    pub fn new(cx: &mut App) -> Self {
        let others = COVERS.get();
        COVERS.set(others + 1);
        if others == 0 {
            covers(cx).update(cx, |_, cx| cx.emit(Covered));
            cx.refresh_windows();
        }
        Self(cx.to_async())
    }
}

impl Drop for Cover {
    fn drop(&mut self) {
        let others = COVERS.get() - 1;
        COVERS.set(others);
        if others == 0 {
            // From a task, as the app is in use now by whoever drops this.
            self.0.spawn(async |cx| cx.refresh()).detach();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::TestAppContext;

    #[gpui_kit::test]
    fn the_previewers_stay_hidden_until_the_last_cover_is_gone(cx: &mut TestAppContext) {
        let menu = cx.update(Cover::new);
        let drawer = cx.update(Cover::new);
        drop(menu);
        assert!(is_covered(), "the drawer is still open");
        drop(drawer);
        assert!(!is_covered());
    }
}
