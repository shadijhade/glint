//! Windows' own menu beside a menu of Glint's: what the menu's view asks of it, and where it comes from.
//!
//! The engine reads and shows it on a thread of its own ([`glint_core::shellmenu::SideMenu`]), so neither the time that
//! takes nor Windows' own loop around a menu holds the window up. The host listens to it ([`WindowsMenus`]): the view
//! hears how it goes while it is there, and what went wrong is said in the window, also once the menu has closed.

use super::view::MenuView;
use super::{Command, MenuEvent, MenuHost, Run, Sources, Task};
use crate::core_bridge;
use crate::kit::prelude::*;
use crate::{state, t};
use glint_core::host::ipc::Channel;
use glint_core::shellmenu::{self, Choice, MenuKey, Place, Said, SideMenu, Subject};
use gpui_kit::FutureExt as _;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

/// How long Windows' menu may take to be read. An app's extension that holds it up longer is taken to hang: the menu is
/// given up, and the next one is read afresh.
pub(super) const GIVE_UP: Duration = Duration::from_secs(10);

/// Windows' menu beside a menu of Glint's: the engine's, or a test's. It closes when it is dropped.
pub trait WindowsMenu {
    /// Shows it at `place` as soon as it has been read. With `enter` its first item is selected, for the keyboard.
    fn show(&self, place: Place, enter: bool);
    /// Closes it. It can be shown again.
    fn hide(&self);
    /// Gives it a key, as if it had been pressed there.
    fn press(&self, key: MenuKey);
    /// Whether the pointer is on it.
    fn has_pointer(&self) -> bool;
}

impl WindowsMenu for SideMenu {
    fn show(&self, place: Place, enter: bool) {
        SideMenu::show(self, place, enter);
    }

    fn hide(&self) {
        SideMenu::hide(self);
    }

    fn press(&self, key: MenuKey) {
        SideMenu::press(self, key);
    }

    fn has_pointer(&self) -> bool {
        shellmenu::has_pointer()
    }
}

/// Begins to read Windows' menu for what it is given, which says how it goes through the channel. The `bool` says that it
/// has what File Explorer adds while Shift is held, whether it is or not. None when there is no window of Windows' to show
/// it for.
pub type ReadMenu = Arc<dyn Fn(Subject, bool, Channel<Said>, &App) -> Option<Box<dyn WindowsMenu>> + Send + Sync>;

impl Sources {
    /// Windows' menu from glint-core. Tests without a fake of it get none: it would show on the screen.
    pub(super) fn core_menu() -> ReadMenu {
        Arc::new(|subject, extended, heard, cx| {
            if cfg!(any(test, feature = "test-support")) {
                return None;
            }
            let menu = SideMenu::read(core_bridge::main_window(cx)?, subject, extended, heard);
            Some(Box::new(menu))
        })
    }
}

/// Whether Windows' menus always have what File Explorer adds while Shift is held, as Settings say.
pub(super) fn always_extended(cx: &App) -> bool {
    state::settings(cx).right_click.extended
}

/// What a menu's view gets Windows' menus from: given what one is for, one that is being read.
pub(super) type WindowsMenus = Rc<dyn Fn(Subject, &mut App) -> Option<Box<dyn WindowsMenu>>>;

impl MenuHost {
    /// Windows' menus for `view`, a menu in `window`, which hears how they go.
    pub(super) fn windows_menus(&self, view: &Entity<MenuView>, window: &Window) -> WindowsMenus {
        let read = self.sources.windows_menu.clone();
        let (view, window) = (view.downgrade(), window.window_handle());
        Rc::new(move |subject, cx| {
            let (heard, says) = core_bridge::stream::<Said>();
            let Some(menu) = read(subject, always_extended(cx), heard, cx) else {
                // Said once the window is done with what it is doing now.
                cx.defer(move |cx| couldnt_show(t!("Windows didn't answer"), window, cx));
                return None;
            };
            let view = view.clone();
            cx.spawn(async move |cx| listen(says, view, window, cx).await).detach();
            Some(menu)
        })
    }
}

/// Listens to a menu of Windows' for as long as it has something to say: tells `view` how it goes, and `window` why it
/// couldn't be shown, or why what was chosen in it couldn't be run.
async fn listen(
    says: async_channel::Receiver<Said>,
    view: WeakEntity<MenuView>,
    window: AnyWindowHandle,
    cx: &mut AsyncApp,
) {
    let lost = |cx: &mut AsyncApp| view.update(cx, MenuView::lose_windows_menu).unwrap_or(false);
    let first = says.recv().with_timeout(GIVE_UP, cx.background_executor()).await;
    let Ok(Ok(mut said)) = first else {
        // An app's extension holds it up, or its thread is gone. Nobody is told about a menu nobody waits for.
        if lost(cx) {
            cx.update(|cx| couldnt_show(t!("Windows didn't answer"), window, cx));
        }
        return;
    };
    let mut chosen = false;
    loop {
        match said {
            Said::Failed(error) => {
                if lost(cx) || chosen {
                    cx.update(|cx| couldnt_show(error.to_string().into(), window, cx));
                }
            }
            said => {
                chosen |= matches!(said, Said::Chose(_));
                // The menu may have closed by now.
                view.update(cx, |view, cx| view.hear_windows_menu(&said, cx)).ok();
            }
        }
        match says.recv().await {
            Ok(next) => said = next,
            Err(_) => return,
        }
    }
}

/// Says in `window` that Windows' menu couldn't be shown, and why.
fn couldnt_show(reason: SharedString, window: AnyWindowHandle, cx: &mut App) {
    window
        .update(cx, |_, window, cx| window.push_notification(no_menu(reason), cx))
        .ok();
}

/// The notice that Windows' menu couldn't be shown, and why.
pub(super) fn no_menu(reason: impl Into<SharedString>) -> Notification {
    Notification::error(reason).title(t!("Couldn't show Windows' menu"))
}

/// The command of Glint's for what was chosen in Windows' menu for `subject`, with Undo: Rename, Delete, and what is new in a
/// folder.
pub(super) fn own_run(choice: Choice, subject: &Subject) -> Option<Run> {
    match choice {
        Choice::Rename if subject.is_several() => Some(Run::Command(Command::BatchRename)),
        Choice::Rename => Some(Run::Command(Command::Rename)),
        Choice::Delete => Some(Run::Command(Command::Delete)),
        Choice::NewFolder => Some(Run::Command(Command::NewFolder)),
        Choice::NewTextDocument => Some(Run::Ask(MenuEvent::NewTextDocument)),
        Choice::NewFile(kind) => Some(Run::Do(Task::NewFile(kind))),
        Choice::GlintsMenu | Choice::Run => None,
    }
}
