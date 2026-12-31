//! How the host shows a menu, and carries out what a menu's row chose.

use super::open::give_back;
use super::{Apart, Command, MenuHost, MenuView, MenuViewEvent, Open, Run, Shown, Task, sheet};
use crate::components::preview::Cover;
use crate::components::properties::{self, Basics};
use crate::components::sidebar::pins;
use crate::components::this_pc;
use crate::core_bridge::{self, main_window};
use crate::explorer::{ClipboardMode, Explorer, NavOptions, OpenHow, try_explorer};
use crate::kit::prelude::*;
use crate::notices::{corner, report};
use crate::platform::file_dialog;
use crate::{aware, clipboard, state, t};
use glint_core::host::async_runtime::spawn_blocking;
use glint_model::location::Location;
use glint_model::paths::{into_text, is_network_path};
use gpui_kit::FutureExt as _;
use std::convert::Infallible;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Whether the item at `path` is what pane `pane` has selected, which the commands go to.
fn is_selected(path: &Path, pane: usize, cx: &App) -> bool {
    try_explorer(cx)
        .and_then(|explorer| Some(explorer.read(cx).pane_tab(pane)?.selection.contains(path)))
        .unwrap_or(true)
}

/// How long after Windows' menu took the front from Glint's window it is looked at again whether it has it back.
const LOOK_AGAIN: Duration = Duration::from_millis(100);

impl MenuHost {
    /// Whether a menu may go past the edges of the window. A screen reader follows the keyboard, which stays in this window:
    /// it would hear nothing of a menu in another one. A program's dialog has this window for its own.
    fn goes_past(&self, cx: &App) -> bool {
        state::settings(cx).right_click.past_window && !file_dialog::is_one(cx) && !(self.sources.has_screen_reader)()
    }

    /// Glint's window came to the front or left it. A menu in a window of its own goes with the front, but a press in Windows'
    /// menu beside it takes that only for a moment.
    fn heed_front(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = &mut self.open else { return };
        let Some(apart) = &mut open.apart else { return };
        apart.look_again = None;
        if window.is_window_active() {
            return;
        }
        if !open.view.read(cx).has_windows_menu() {
            open.view.update(cx, MenuView::say_dismissed);
            return;
        }
        apart.look_again = Some(cx.spawn_in(window, async move |host, cx| {
            cx.background_executor().timer(LOOK_AGAIN).await;
            host.update_in(cx, Self::heed_front).ok();
        }));
    }

    /// Shows `nodes` at `at`, taking the keyboard.
    pub(super) fn show(&mut self, shown: Shown, window: &mut Window, cx: &mut Context<Self>) {
        // A menu that was waiting a breath gives way to this one.
        self.next_turn();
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
                let close = if open.apart.is_some() {
                    MenuView::say_dismissed
                } else {
                    MenuView::close_windows_menu
                };
                open.view.update(cx, close);
            }
        });
        if let Some(before) = &self.open {
            sheet::put_away(&before.view, cx);
        }
        let apart = (self.goes_past(cx) && sheet::show(&view, at, window, cx)).then(|| {
            // The menu has the tooltips of its own window put away.
            window.dismiss_tooltips();
            window.defer(cx, component::tooltip::dismiss_all);
            Apart {
                _front: cx.observe_window_activation(window, Self::heed_front),
                look_again: None,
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
            apart,
        });
        cx.notify();
    }

    fn on_view(&mut self, event: MenuViewEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = self.open.take() else { return };
        sheet::put_away(&open.view, cx);
        Self::rest_aware(cx);
        cx.notify();
        give_back(&open.view, open.focus.as_ref(), &event, window, cx);
        let MenuViewEvent::Chose(run) = event else { return };
        match (run, open.targets.as_slice()) {
            // A folder beside the tab's own is just opened.
            (Run::Command(Command::Open), [item]) if item.dir && !is_selected(&item.path, open.pane, cx) => {
                let folder = Location::from_path(item.path.clone());
                Self::explorer(cx, |e, cx| e.navigate(folder, NavOptions::default(), cx));
            }
            (run, [item]) => self.run_for(run, Some(&item.path), open.pane, open.at, window, cx),
            (run, _) => self.run(run, open.pane, open.at, window, cx),
        }
    }

    /// Runs what was chosen in a menu, Glint's or Windows', for the one `item` that it is of, if it is of one. A command
    /// goes to that item, though `pane` doesn't have it selected.
    pub(super) fn run_for(
        &mut self,
        run: Run,
        item: Option<&Path>,
        pane: usize,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match (run, item) {
            (Run::Command(command), Some(item)) if !is_selected(item, pane, cx) => {
                Self::run_beside(command, item, window, cx);
            }
            (run, _) => self.run(run, pane, at, window, cx),
        }
    }

    /// Chooses `command` in the menu that is open, for a test that doesn't draw it.
    #[cfg(test)]
    pub(crate) fn choose(&mut self, command: Command, window: &mut Window, cx: &mut Context<Self>) {
        self.on_view(MenuViewEvent::Chose(Run::Command(command)), window, cx);
    }

    /// Runs `command` with the item at `path`, which the tab doesn't have selected, as a column beside its own shows it.
    /// Commands go to the selection, so the item's folder opens first, with it selected, and what is renamed or deleted is
    /// seen. The clipboard takes it from where it is.
    fn run_beside(command: Command, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        let Some(explorer) = try_explorer(cx) else {
            return;
        };
        let mut take = |mode| {
            let paths = vec![path.to_path_buf()];
            explorer.update(cx, |e, cx| e.copy_to_clipboard(paths, mode, cx).detach());
        };
        match command {
            Command::Copy => take(ClipboardMode::Copy),
            Command::Cut => take(ClipboardMode::Cut),
            Command::CopyPath => clipboard::copy_paths(&[into_text(path)], window, cx),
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
            Run::Pick(_) | Run::Toggle(_) | Run::Nothing => {}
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

    /// Does `act` to the explorer, once there is one.
    fn explorer(cx: &mut App, act: impl FnOnce(&mut Explorer, &mut Context<Explorer>)) {
        if let Some(explorer) = try_explorer(cx) {
            explorer.update(cx, act);
        }
    }

    fn perform(&mut self, task: Task, pane: usize, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        match task {
            Task::Navigate(path) | Task::OpenExtracted(path) => {
                Self::explorer(cx, |e, cx| e.navigate(path, NavOptions::default(), cx));
            }
            Task::OpenInNewTabs(paths) => Self::explorer(cx, |e, cx| e.open_in_tabs(paths, cx)),
            Task::OpenInOtherPane { path, from } => {
                Self::explorer(cx, |e, cx| e.open_in_other_pane(path, Some(from), cx).detach());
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
            Task::RefreshDrives => Self::explorer(cx, |e, cx| e.refresh_drives(cx).detach()),
            Task::Eject { drive, name } => this_pc::eject(&drive, name, window, cx),
            Task::GetAccess(tab) => Self::explorer(cx, |e, cx| e.get_access(tab, cx).detach()),
            Task::WindowsMenu(subject) => self.show_windows_menu(pane, subject, None, at, window, cx),
            Task::NewFile(kind) => Self::explorer(cx, |e, cx| e.new_of_kind(kind, cx).detach()),
            Task::OpenTerminal(folder) => {
                let work = glint_core::shell::open_terminal(folder.to_path_buf());
                report(t!("Couldn't open a terminal"), work, window, cx);
            }
            Task::OpenWith(path) => {
                Self::explorer(cx, |e, cx| e.open_on_disk(&path, &OpenHow::Picker, cx).detach());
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
            Task::SortBy(key) => Self::explorer(cx, |e, cx| sort_by(e, key, cx)),
            Task::SortOrder { desc } => Self::explorer(cx, |e, cx| sort_order(e, desc, cx)),
            Task::FoldersAt(at) => Self::explorer(cx, |e, cx| e.set_folders_at(at, cx)),
            Task::GroupBy(by) => Self::explorer(cx, |e, cx| e.set_group(by, cx)),
            Task::TileSize(size) => {
                if try_explorer(cx).is_some() {
                    crate::components::shown::choose_tiles(size, cx);
                }
            }
            Task::OpenInFileExplorer(folder) => {
                // Shown by File Explorer's own "open" verb, which can take a moment: off the UI thread.
                cx.background_spawn(async move { crate::platform::launch::hand_to_explorer(&[folder.os_text()]) })
                    .detach();
            }
        }
    }
}

/// Sorts the open folder by `key`, in that key's usual order, unless it is sorted by it already.
fn sort_by(e: &mut Explorer, key: glint_model::entries::SortKey, cx: &mut Context<Explorer>) {
    let Some(current) = e.active_tab().map(|tab| tab.sort) else {
        return;
    };
    if current.key != key {
        let desc = glint_model::columns::DESCENDING.contains(&key);
        e.set_sort(glint_model::entries::Sort { key, desc }, cx);
    }
}

/// Sorts the open folder up or down, by the key it is sorted by.
fn sort_order(e: &mut Explorer, desc: bool, cx: &mut Context<Explorer>) {
    let Some(current) = e.active_tab().map(|tab| tab.sort) else {
        return;
    };
    if current.desc != desc {
        e.set_sort(glint_model::entries::Sort { key: current.key, desc }, cx);
    }
}

/// "Properties" on `paths`: one window for all of them, beside the main one. It is Glint's own, and Windows' for what that
/// one knows better, or where Settings says so. A failure is shown in `window`.
pub fn show_properties(paths: Vec<PathBuf>, window: &mut Window, cx: &mut App) {
    if !has_own_properties(&paths, cx) {
        show_windows_properties(paths, window, cx);
        return;
    }
    let Some((followed, main)) = slowest(&paths).zip(main_window(cx)) else {
        unanswered(t!("Couldn't show the properties"), window, cx);
        return;
    };
    let asked = paths.clone();
    let looked = core_bridge::call(async move { spawn_blocking(|| Basics::of(asked)).await? });
    let shown = cx.spawn(async move |cx| match looked.await {
        Ok(basics) => {
            cx.update(|cx| properties::show(basics, cx));
            Ok(())
        }
        Err(refused @ glint_core::shell::Error::Share { .. }) => Err(refused),
        // Something else than a file on a disk, as on a phone.
        Err(_) => core_bridge::call(glint_core::shell::show_properties(main, paths)).await,
    });
    follow_properties(&followed, shown, window, cx);
}

/// Windows' own window with the properties of `paths`, one for all of them, which runs beside Glint's. A failure is shown in
/// `window`.
pub fn show_windows_properties(paths: Vec<PathBuf>, window: &mut Window, cx: &mut App) {
    let Some(followed) = slowest(&paths) else { return };
    match main_window(cx) {
        Some(main) => {
            let shown = core_bridge::call(glint_core::shell::show_properties(main, paths));
            follow_properties(&followed, shown, window, cx);
        }
        None => unanswered(t!("Couldn't show the properties"), window, cx),
    }
}

/// Whether Glint's own window shows the properties of `paths`. A shortcut's are opened to change where it leads, and a
/// drive's for its tools, which only Windows' window has. In a window that answers another program's dialog there is no
/// place for one more.
fn has_own_properties(paths: &[PathBuf], cx: &App) -> bool {
    let is_file = |path: &PathBuf| {
        let ends = |with: &str| path.extension().is_some_and(|ending| ending.eq_ignore_ascii_case(with));
        path.file_name().is_some() && !ends("lnk") && !ends("url")
    };
    let has_place = state::settings(cx).properties.own_window && !file_dialog::is_one(cx);
    has_place && !paths.is_empty() && paths.iter().all(is_file)
}

/// Which of `paths` it can take long to look at: one on the network.
pub(super) fn slowest(paths: &[PathBuf]) -> Option<PathBuf> {
    let on_network = paths.iter().find(|path| is_network_path(&into_text(path.as_path())));
    on_network.or_else(|| paths.first()).cloned()
}

/// How long Windows may look for something before the window says so.
const SLOW: Duration = Duration::from_secs(2);

/// Windows is looking for something, for as long as this is kept. Where that takes long a notice says so: a computer that
/// doesn't answer is waited for for most of a minute. There is one notice for each path.
pub(super) struct Connecting {
    /// The notice goes with it. None for what is on this PC, which has none.
    _looks: Option<async_channel::Sender<Infallible>>,
}

impl Connecting {
    /// Windows looks for `path` from now on, and `window` says it.
    pub(super) fn to(path: &Path, window: &mut Window, cx: &mut App) -> Self {
        // What is said of a path is its text.
        let place = into_text(path);
        if !is_network_path(&place) {
            return Self { _looks: None };
        }
        let (looks, ended) = async_channel::bounded(1);
        window
            .spawn(cx, async move |cx| {
                // Nothing is ever sent: it only hears that the other end is gone.
                let ended_soon = ended.recv().with_timeout(SLOW, cx.background_executor()).await;
                if ended_soon.is_ok() {
                    return;
                }
                let key = ElementId::Name(place.clone().into());
                let connecting = Notification::info(place).title(t!("Connecting…"));
                let connecting = connecting.id1::<Self>(key.clone());
                cx.update(|window, cx| corner::show_under_way(connecting, window, cx))
                    .ok();
                ended.recv().await.ok();
                cx.update(|window, cx| window.remove_notification1::<Self>(key, cx))
                    .ok();
            })
            .detach();
        Self { _looks: Some(looks) }
    }
}

/// Says in `window` why the properties of `path` couldn't be shown, once `shown` is in, and until then that Windows is
/// looking for it.
fn follow_properties<E: ToString + 'static>(
    path: &Path,
    shown: impl Future<Output = Result<(), E>> + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let connecting = Connecting::to(path, window, cx);
    window
        .spawn(cx, async move |cx| {
            let shown = shown.await;
            drop(connecting);
            if let Err(reason) = shown {
                let failed = Notification::error(reason.to_string()).title(t!("Couldn't show the properties"));
                cx.update(|window, cx| window.push_notification(failed, cx)).ok();
            }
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
    fn a_shortcut_and_a_drive_have_the_properties_of_windows(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        cx.update(testing::init);
        let is_own = |paths: &[&str], cx: &App| {
            let paths: Vec<PathBuf> = paths.iter().map(PathBuf::from).collect();
            has_own_properties(&paths, cx)
        };
        cx.update(|cx| {
            assert!(is_own(&[r"C:\x\a.txt"], cx) && is_own(&[r"C:\x"], cx) && is_own(&[r"\\nas\media\a.txt"], cx));
            for path in [r"C:\", r"\\nas\media", r"C:\x\Glint.lnk", r"C:\x\Site.URL"] {
                assert!(!is_own(&[path], cx), "{path}");
                assert!(!is_own(&[r"C:\x\a.txt", path], cx), "{path} and another");
            }
            assert!(!is_own(&[], cx), "of nothing there is no window at all");
            cx.global_mut::<state::UiState>().settings.properties.own_window = false;
            assert!(!is_own(&[r"C:\x\a.txt"], cx), "Settings says so");
        });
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
