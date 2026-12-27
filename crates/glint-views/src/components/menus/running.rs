//! How the host shows a menu, and carries out what a menu's row chose.

use super::open::give_back;
use super::{Command, MenuHost, MenuView, MenuViewEvent, Open, Run, Shown, Task};
use crate::components::preview::Cover;
use crate::components::sidebar::pins;
use crate::components::this_pc;
use crate::core_bridge::{self, main_window};
use crate::explorer::{ClipboardMode, Explorer, NavOptions, OpenHow, try_explorer};
use crate::kit::prelude::*;
use crate::notices::{corner, report};
use crate::{aware, clipboard, t};
use glint_model::entries::FileEntry;
use glint_model::location::Location;
use glint_model::paths::{into_text, is_network_path};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Whether `item` is what pane `pane` has selected, which the commands go to.
fn is_selected(item: &FileEntry, pane: usize, cx: &App) -> bool {
    try_explorer(cx)
        .and_then(|explorer| Some(explorer.read(cx).pane_tab(pane)?.selection.contains(&item.path)))
        .unwrap_or(true)
}

impl MenuHost {
    /// Shows `nodes` at `at`, taking the keyboard.
    pub(super) fn show(&mut self, shown: Shown, window: &mut Window, cx: &mut Context<Self>) {
        // A menu that was waiting a breath gives way to this one.
        self.opening = self.opening.wrapping_add(1);
        self.waiting = None;
        let Shown {
            nodes,
            at,
            pane,
            label,
            targets,
            folder,
        } = shown;
        if nodes.is_empty() {
            self.close(cx);
            return;
        }
        self.read_lists(false, cx);
        crate::plugins::look_again(cx);
        let focus = window.focused(cx);
        let view = cx.new(|cx| MenuView::new(nodes, label, cx));
        let windows = self.windows_menus(&view, window);
        view.update(cx, |view, cx| {
            view.anchored_at(at);
            view.windows_from(windows);
            view.focus(window, cx);
        });
        let subscription = cx.subscribe_in(&view, window, |this, _, event: &MenuViewEvent, window, cx| {
            this.on_view(event.clone(), window, cx);
        });
        // What is found out while the menu is open goes into its head, and nowhere else.
        let watch = aware::try_shared(cx).map(|aware| cx.observe(&aware, |this, _, cx| this.follow_answers(cx)));
        let place = window.bounds();
        let moved = cx.observe_window_bounds(window, move |this, window, cx| {
            // Said when the window only comes to the front or leaves it, too, as it does for a press in Windows' menu.
            if window.bounds() != place
                && let Some(open) = &this.open
            {
                open.view.update(cx, MenuView::close_windows_menu);
            }
        });
        self.open = Some(Open {
            view,
            at,
            pane,
            focus,
            targets,
            folder,
            _cover: Cover::new(cx),
            _subscription: subscription,
            _aware: watch,
            _moved: moved,
        });
        cx.notify();
    }

    fn on_view(&mut self, event: MenuViewEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = self.open.take() else { return };
        Self::rest_aware(cx);
        cx.notify();
        give_back(&open.view, open.focus.as_ref(), &event, window, cx);
        let MenuViewEvent::Chose(run) = event else { return };
        match (run, open.targets.as_slice()) {
            (Run::Command(command), [item]) if !is_selected(item, open.pane, cx) => {
                Self::run_beside(command, item, window, cx);
            }
            (run, _) => self.run(run, open.pane, open.at, window, cx),
        }
    }

    /// Chooses `command` in the menu that is open, for a test that doesn't draw it.
    #[cfg(test)]
    pub(crate) fn choose(&mut self, command: Command, window: &mut Window, cx: &mut Context<Self>) {
        self.on_view(MenuViewEvent::Chose(Run::Command(command)), window, cx);
    }

    /// Runs `command` with `item`, which the tab doesn't have selected, as a column beside its own shows it. Commands go
    /// to the selection, so the item's folder opens first, with it selected, and what is renamed or deleted is seen.
    /// The clipboard takes it from where it is, and a folder is just opened.
    fn run_beside(command: Command, item: &FileEntry, window: &mut Window, cx: &mut Context<Self>) {
        let Some(explorer) = try_explorer(cx) else {
            return;
        };
        let path = &item.path;
        let mut take = |mode| {
            let paths = vec![path.clone()];
            explorer.update(cx, |e, cx| e.copy_to_clipboard(paths, mode, cx).detach());
        };
        match command {
            Command::Copy => take(ClipboardMode::Copy),
            Command::Cut => take(ClipboardMode::Cut),
            Command::CopyPath => clipboard::copy_paths(&[into_text(path)], window, cx),
            Command::Open if item.dir => {
                let folder = Location::from_path(path.clone());
                explorer.update(cx, |e, cx| e.navigate(folder, NavOptions::default(), cx));
            }
            _ => {
                let going = explorer.update(cx, |e, cx| e.reveal_in_app(path, cx));
                cx.spawn_in(window, async move |_, cx| {
                    if going.await {
                        cx.update(|window, cx| window.dispatch_action(command.action(), cx))
                            .ok();
                    }
                })
                .detach();
            }
        }
    }

    /// Runs what was chosen.
    pub fn run(&mut self, run: Run, pane: usize, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        match run {
            Run::Command(command) => window.dispatch_action(command.action(), cx),
            Run::Do(task) => self.perform(task, pane, at, window, cx),
            Run::Ask(event) => cx.emit(event),
            Run::Pick(_) | Run::Nothing => {}
        }
    }

    /// Tiles the folders beside pane `from`, in its tab.
    fn open_side_by_side(folders: Vec<Location>, from: usize, cx: &mut App) {
        let Some(explorer) = try_explorer(cx) else {
            return;
        };
        explorer.update(cx, |e, cx| {
            let spot = e.spot_beside(from);
            e.tile_folders(folders, &spot, cx);
        });
    }

    fn perform(&mut self, task: Task, _pane: usize, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let explorer = try_explorer(cx);
        match task {
            Task::Navigate(path) | Task::OpenExtracted(path) => {
                if let Some(explorer) = explorer {
                    explorer.update(cx, |e, cx| e.navigate(path, NavOptions::default(), cx));
                }
            }
            Task::OpenInNewTabs(paths) => {
                if let Some(explorer) = explorer {
                    explorer.update(cx, |e, cx| e.open_in_tabs(paths, cx));
                }
            }
            Task::OpenInOtherPane { path, from } => {
                if let Some(explorer) = explorer {
                    explorer.update(cx, |e, cx| e.open_in_other_pane(path, Some(from), cx).detach());
                }
            }
            Task::OpenSideBySide { paths, from } => Self::open_side_by_side(paths, from, cx),
            Task::CopyText { text, paths } => {
                let notice = match clipboard::copy_text(cx, text) {
                    Ok(()) => Notification::success(if paths == 1 {
                        t!("Copied path")
                    } else {
                        t!("Copied paths")
                    }),
                    Err(clipboard::NotCopied) => clipboard::not_copied(if paths == 1 {
                        t!("Couldn't copy the path")
                    } else {
                        t!("Couldn't copy the paths")
                    }),
                };
                window.push_notification(notice, cx);
            }
            Task::TogglePin(place) => pins::toggle(&place, window, cx),
            Task::PinItems { items, pin } => pins::set(&items, pin, window, cx),
            Task::NamePin(place) => pins::ask_name(window, cx, place),
            Task::MovePin { place, target } => pins::move_to(&place, &target, window, cx),
            Task::PutPin { place, section } => {
                let kind = glint_model::store::PinKind::Folder;
                pins::put_in(&place, kind, section, None, window, cx);
            }
            Task::HideInSidebar(part) => crate::components::sidebar::hidden::hide(part, window, cx),
            Task::RefreshDrives => {
                if let Some(explorer) = explorer {
                    explorer.update(cx, |e, cx| e.refresh_drives(cx).detach());
                }
            }
            Task::Eject { drive, name } => this_pc::eject(&drive, name, window, cx),
            Task::GetAccess(tab) => {
                if let Some(explorer) = explorer {
                    explorer.update(cx, |e, cx| e.get_access(tab, cx).detach());
                }
            }
            Task::WindowsMenu { paths } => self.show_windows_menu(paths.to_vec(), at, window, cx),
            Task::OpenTerminal(folder) => {
                let work = glint_core::shell::open_terminal(folder.to_path_buf());
                report(t!("Couldn't open a terminal"), work, window, cx);
            }
            Task::OpenWith(path) => {
                if let Some(explorer) = explorer {
                    explorer.update(cx, |e, cx| e.open_on_disk(&path, &OpenHow::Picker, cx).detach());
                }
            }
            Task::RunAsAdmin(path) => match main_window(cx) {
                Some(main) => {
                    let work = glint_core::shell::run_as_admin(main, path);
                    report(t!("Couldn't run it as administrator"), work, window, cx);
                }
                None => unanswered(t!("Couldn't run it as administrator"), window, cx),
            },
            Task::ShowProperties(path) => show_properties(vec![path], window, cx),
            Task::OpenIn { opener, name, path } => {
                let work = glint_core::openers::open_in(opener, path);
                report(t!("Couldn't open it in {name}", name = name), work, window, cx);
            }
            Task::SortBy(key) => Self::sort_by(explorer, key, cx),
            Task::SortOrder { desc } => Self::sort_order(explorer, desc, cx),
            Task::FoldersAt(at) => {
                if let Some(explorer) = explorer {
                    explorer.update(cx, |e, cx| e.set_folders_at(at, cx));
                }
            }
            Task::GroupBy(by) => {
                if let Some(explorer) = explorer {
                    explorer.update(cx, |e, cx| e.set_group(by, cx));
                }
            }
            Task::TileSize(size) => {
                if let Some(explorer) = explorer {
                    explorer.update(cx, |e, cx| e.set_tile_size(size, None, cx));
                    crate::components::shown::choose_view(glint_model::store::ViewMode::Grid, cx);
                }
            }
            Task::OpenInFileExplorer(folder) => {
                // Shown by File Explorer's own "open" verb, which can take a moment: off the UI thread.
                cx.background_spawn(async move { crate::platform::launch::hand_to_explorer(&[folder.os_text()]) })
                    .detach();
            }
        }
    }

    /// Sorts the open folder by `key`, in that key's usual order, unless it is sorted by it already.
    fn sort_by(explorer: Option<Entity<Explorer>>, key: glint_model::entries::SortKey, cx: &mut App) {
        let Some(explorer) = explorer else {
            return;
        };
        explorer.update(cx, |e, cx| {
            let Some(current) = e.active_tab().map(|tab| tab.sort) else {
                return;
            };
            if current.key != key {
                let desc = glint_model::columns::DESCENDING.contains(&key);
                e.set_sort(glint_model::entries::Sort { key, desc }, cx);
            }
        });
    }

    /// Sorts the open folder up or down, by the key it is sorted by.
    fn sort_order(explorer: Option<Entity<Explorer>>, desc: bool, cx: &mut App) {
        let Some(explorer) = explorer else {
            return;
        };
        explorer.update(cx, |e, cx| {
            let Some(current) = e.active_tab().map(|tab| tab.sort) else {
                return;
            };
            if current.desc != desc {
                e.set_sort(glint_model::entries::Sort { key: current.key, desc }, cx);
            }
        });
    }
}

/// "Properties" on `paths`: Windows' own dialog, one for all of them, which runs beside the window. A failure is shown in
/// `window`.
pub fn show_properties(paths: Vec<PathBuf>, window: &mut Window, cx: &mut App) {
    // Of several, one on the network is what can take long.
    let slowest = paths.iter().find(|path| is_network_path(&into_text(path.as_path())));
    let Some(followed) = slowest.or_else(|| paths.first()).cloned() else {
        return;
    };
    match main_window(cx) {
        Some(main) => {
            let shown = core_bridge::call(glint_core::shell::show_properties(main, paths));
            follow_properties(&followed, shown, window, cx);
        }
        None => unanswered(t!("Couldn't show the properties"), window, cx),
    }
}

/// The notice that Windows is still looking for an item whose properties it is to show. There is one for each item.
struct Connecting;

/// How long that may take before the window says so.
const SLOW: Duration = Duration::from_secs(2);

/// Says in `window` why the properties of `path` couldn't be shown, once `shown` is in, and until then that Windows is
/// looking for it, where it takes long: a computer that doesn't answer is waited for for most of a minute.
fn follow_properties<E: ToString + 'static>(
    path: &Path,
    shown: impl Future<Output = Result<(), E>> + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    // What is said of a path is its text.
    let place = into_text(path);
    let key = ElementId::Name(place.clone().into());
    let said = key.clone();
    let slow = is_network_path(&place).then(|| {
        window.spawn(cx, async move |cx| {
            cx.background_executor().timer(SLOW).await;
            let connecting = Notification::info(place).title(t!("Connecting…"));
            let connecting = connecting.id1::<Connecting>(said);
            cx.update(|window, cx| corner::show_under_way(connecting, window, cx))
                .ok();
        })
    });
    window
        .spawn(cx, async move |cx| {
            let shown = shown.await;
            drop(slow);
            cx.update(|window, cx| {
                window.remove_notification1::<Connecting>(key, cx);
                if let Err(reason) = shown {
                    let failed = Notification::error(reason.to_string()).title(t!("Couldn't show the properties"));
                    window.push_notification(failed, cx);
                }
            })
            .ok();
        })
        .detach();
}

/// Windows' window isn't there to be the owner of a shell dialog.
fn unanswered(what: SharedString, window: &mut Window, cx: &mut App) {
    window.push_notification(Notification::error(t!("Windows didn't answer")).title(what), cx);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing;
    use gpui_kit::{TestAppContext, VisualTestContext};

    /// Asks for the properties of `path`, and gives what answers the asking.
    fn ask(visual: &mut VisualTestContext, path: &str) -> async_channel::Sender<Result<(), &'static str>> {
        let (answer, answered) = async_channel::bounded(1);
        visual.update(|window, cx| {
            // A test may end without an answer.
            let shown = async move { answered.recv().await.unwrap_or(Ok(())) };
            follow_properties(Path::new(path), shown, window, cx);
        });
        visual.run_until_parked();
        answer
    }

    fn wait(visual: &mut VisualTestContext) {
        visual.executor().advance_clock(SLOW);
        visual.run_until_parked();
    }

    #[gpui_kit::test]
    fn a_share_that_takes_long_is_said_to_be_connected_to_until_it_is_or_isnt(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut visual = testing::window(cx);
        let nas = ask(&mut visual, r"\\nas\photos");
        assert_eq!(testing::notices(&mut visual), 0, "not at once");
        wait(&mut visual);
        assert_eq!(testing::notices(&mut visual), 1);
        nas.send_blocking(Ok(())).expect("it waits");
        visual.run_until_parked();
        testing::settle_notifications(&mut visual);
        assert_eq!(testing::notices(&mut visual), 0, "Windows' window says the rest");

        let nas = ask(&mut visual, r"\\nas\photos");
        nas.send_blocking(Err("nas isn't answering")).expect("it waits");
        visual.run_until_parked();
        wait(&mut visual);
        assert_eq!(testing::notices(&mut visual), 1, "only why not");
    }

    #[gpui_kit::test]
    fn what_is_on_this_pc_isnt_connected_to(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut visual = testing::window(cx);
        let _waits = ask(&mut visual, r"C:\a.txt");
        wait(&mut visual);
        assert_eq!(testing::notices(&mut visual), 0);
    }
}
