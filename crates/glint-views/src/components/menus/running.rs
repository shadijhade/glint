//! How the host shows a menu, and carries out what a menu's row chose.

use super::open::give_back;
use super::{MenuEvent, MenuHost, MenuView, MenuViewEvent, Open, Run, Shown, Task, apps_changed};
use crate::core_bridge::{self, main_window};
use crate::explorer::{Explorer, NavOptions, try_explorer};
use crate::kit::prelude::*;
use crate::notices::report;
use crate::{aware, clipboard, state, t};
use glint_model::paths::into_text;
use std::path::PathBuf;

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
        let focus = window.focused(cx);
        let view = cx.new(|cx| MenuView::new(nodes, label, cx));
        view.update(cx, |view, cx| {
            view.anchored_at(at);
            view.focus(window, cx);
        });
        let subscription = cx.subscribe_in(&view, window, |this, _, event: &MenuViewEvent, window, cx| {
            this.on_view(event.clone(), window, cx);
        });
        // What is found out while the menu is open goes into its head, and nowhere else.
        let watch = aware::try_shared(cx).map(|aware| cx.observe(&aware, |this, _, cx| this.follow_answers(cx)));
        self.open = Some(Open {
            view,
            at,
            pane,
            focus,
            targets,
            folder,
            _subscription: subscription,
            _aware: watch,
        });
        cx.emit(MenuEvent::Shown);
        cx.notify();
    }

    fn on_view(&mut self, event: MenuViewEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = self.open.take() else { return };
        Self::rest_aware(cx);
        cx.emit(MenuEvent::Closed);
        cx.notify();
        give_back(&open.view, open.focus.as_ref(), &event, window, cx);
        if let MenuViewEvent::Chose(run) = event {
            self.run(run, open.pane, open.at, window, cx);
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
                    explorer.update(cx, |e, cx| {
                        for path in paths {
                            e.open_in_new_tab(path, cx);
                        }
                    });
                }
            }
            Task::OpenInOtherPane { path, from } => {
                if let Some(explorer) = explorer {
                    explorer.update(cx, |e, cx| e.open_in_other_pane(path, Some(from), cx).detach());
                }
            }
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
            Task::TogglePin(place) => crate::components::sidebar::pins::toggle(&place, window, cx),
            Task::NamePin(place) => crate::components::sidebar::pins::ask_name(window, cx, place),
            Task::RefreshDrives => {
                if let Some(explorer) = explorer {
                    explorer.update(cx, |e, cx| e.refresh_drives(cx).detach());
                }
            }
            Task::GetAccess(tab) => {
                if let Some(explorer) = explorer {
                    explorer.update(cx, |e, cx| e.get_access(tab, cx).detach());
                }
            }
            Task::WindowsMenu { paths } => self.show_windows_menu(paths, at, window, cx),
            Task::OpenTerminal(folder) => {
                let work = glint_core::shell::open_terminal(folder.to_path_buf());
                report(t!("Couldn't open a terminal"), work, window, cx);
            }
            Task::OpenWith(path) => match main_window(cx) {
                Some(main) => Self::pick_app(main, path, window, cx),
                None => unanswered(t!("Couldn't open the app picker"), window, cx),
            },
            Task::RunAsAdmin(path) => match main_window(cx) {
                Some(main) => {
                    let work = glint_core::shell::run_as_admin(main, path);
                    report(t!("Couldn't run it as administrator"), work, window, cx);
                }
                None => unanswered(t!("Couldn't run it as administrator"), window, cx),
            },
            Task::ShowProperties(path) => show_properties(&path, window, cx),
            Task::OpenIn { opener, name, path } => {
                let work = glint_core::openers::open_in(opener, path);
                report(t!("Couldn't open it in {name}", name = name), work, window, cx);
            }
            Task::SortBy(key) => Self::sort_by(explorer, key, cx),
            Task::SortOrder { desc } => Self::sort_order(explorer, desc, cx),
            Task::GroupBy(by) => {
                if let Some(explorer) = explorer {
                    explorer.update(cx, |_, cx| Explorer::set_group(by, cx));
                }
            }
            Task::TileSize(size) => {
                state::update(cx, |settings| settings.tile_size = size);
                if let Some(explorer) = explorer {
                    explorer.update(cx, |e, cx| e.set_view(glint_model::store::ViewMode::Grid, None, cx));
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

    /// Windows' app picker for the file at `path`, owned by `main`. Its "Always use this app" can change what
    /// opens every file of the kind, so the apps named before are forgotten once it closes ([`apps_changed`]).
    fn pick_app(main: glint_core::host::Window, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let work = glint_core::shell::open_with(main, path);
        cx.spawn_in(window, async move |_, cx| {
            let picked = core_bridge::call(work).await;
            cx.update(|window, cx| {
                apps_changed(cx);
                if let Err(reason) = picked {
                    window.push_notification(
                        Notification::error(reason.to_string()).title(t!("Couldn't open the app picker")),
                        cx,
                    );
                }
            })
            .ok();
        })
        .detach();
    }
}

/// "Properties" on an item: Windows' own dialog, which runs beside the window. A failure is shown in `window`.
pub fn show_properties(path: &std::path::Path, window: &mut Window, cx: &mut App) {
    match main_window(cx) {
        Some(main) => report(
            t!("Couldn't show the properties"),
            // glint-core names the item as text.
            glint_core::shell::show_properties(main, into_text(path)),
            window,
            cx,
        ),
        None => unanswered(t!("Couldn't show the properties"), window, cx),
    }
}

/// Windows' window isn't there to be the owner of a shell dialog.
fn unanswered(what: SharedString, window: &mut Window, cx: &mut App) {
    window.push_notification(Notification::error(t!("Windows didn't answer")).title(what), cx);
}
