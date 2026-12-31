//! What the window does for each event its views send.

use crate::components::address_bar::{AddressBar, AddressBarEvent};
use crate::components::command_bar::CommandBarEvent;
use crate::components::disk_usage;
use crate::components::disk_usage::DiskUsageEvent;
use crate::components::file_grid::{FileGrid, FileGridEvent};
use crate::components::file_list::FileListEvent;
use crate::components::menus;
use crate::components::sidebar::{Sidebar, SidebarEvent, SidebarRequest};
use crate::components::status_bar::{Insight, StatusBar, StatusBarEvent};
use crate::components::tab_strip::{AsksForSidebarMenu, TabStrip};
use crate::components::this_pc::ThisPcEvent;
use crate::components::time_machine::TimeMachineEvent;
use crate::explorer::{Explorer, Tab, TabId, UndoAction, UndoWhat};
use crate::kit::prelude::*;
use crate::platform::dragdrop::{self, DragEnd, DragError, Offer};
use crate::platform::haptics::HapticCue;
use crate::platform::{haptics, secondary};
use crate::workspace::{MAIN, Workspace};
use crate::{actions, components, core_bridge, dialogs, explorer, notices, state, t};
use glint_core::file_lego::SingleCheckResult;
use glint_model::file_lego::{LegoAction, program_name};
use glint_model::location::Location;
use glint_model::paths::{base_name, into_text};
use std::path::PathBuf;

impl Workspace {
    pub(in crate::workspace) fn on_time_machine_event(event: &TimeMachineEvent, window: &mut Window, cx: &mut App) {
        match event {
            TimeMachineEvent::Restored { folder, path } => {
                let name = base_name(path).to_string();
                let folder = folder.clone();
                let path = PathBuf::from(path);
                Self::explorer(cx, |e, cx| {
                    e.remember_undo(UndoWhat::Restore(1), UndoAction::Recycle(vec![path.clone()]), cx);
                    e.reload_folder(&folder, cx);
                    e.flash_paths([path], cx);
                });
                window.push_notification(Notification::success(t!("Restored {name}", name = name)), cx);
            }
            TimeMachineEvent::Compare { current, staged } => {
                dialogs::compare_files::open(window, cx, staged.clone(), current.clone());
            }
            TimeMachineEvent::Error { title, message } => {
                window.push_notification(Notification::error(message.clone()).title(title.clone()), cx);
            }
        }
    }

    /// Whether the active tab can show a map: a folder on a drive or a share, not on a phone, no search running in it.
    pub(super) fn can_map(cx: &App) -> bool {
        // Not in a window that answers a program's dialog, which shows the files to choose from.
        if crate::platform::file_dialog::is_one(cx) {
            return false;
        }
        let explorer = explorer::explorer(cx);
        let explorer = explorer.read(cx);
        let is_mapped = |tab: &Tab| tab.shows_a_folder() && !tab.location.is_on_device();
        explorer.active_tab().is_some_and(is_mapped)
    }

    /// The chip at the dock's end was pressed: what it points at is shown.
    pub(in crate::workspace) fn on_status_bar_event(
        &mut self,
        _: &Entity<StatusBar>,
        event: &StatusBarEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            // What is changing in the folder: Recent changes.
            StatusBarEvent::Insight(Insight::Changing(_)) => {
                // The timeline names the folder as text.
                let folder = explorer::explorer(cx)
                    .read(cx)
                    .active_tab()
                    .map(|tab| tab.location.text().into_owned());
                if let Some(folder) = folder {
                    dialogs::timeline::open(window, cx, folder);
                }
            }
            // The files that changed since the folder was last open: they are selected.
            StatusBarEvent::Insight(Insight::Since { .. }) => {
                Self::explorer(cx, Explorer::select_changed);
                self.focus_files(window, cx);
            }
            // What fills the drive: the folder's disk usage map, as the island's button shows it.
            StatusBarEvent::Insight(Insight::NearlyFull(_)) => {
                self.command_bar
                    .update(cx, |bar, cx| bar.dispatch(Box::new(actions::DiskUsage), window, cx));
            }
        }
    }

    pub(in crate::workspace) fn on_command_bar_event(
        event: &CommandBarEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            // Its menus choose what the item and folder menus choose: the same handler does it.
            CommandBarEvent::Menu(menu) => Self::menu_command(menu, window, cx),
            CommandBarEvent::FolderSizes { stop } => {
                Self::explorer(cx, |e, cx| if *stop { e.stop_sizes() } else { e.calc_sizes(cx) });
            }
        }
    }

    /// What the explorer asks of the window: another window, or a yes to opening many files.
    pub(in crate::workspace) fn on_request(
        &mut self,
        request: explorer::Request,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match request {
            // Another Glint.exe in secondary mode on the folder, centred (`open_window`); the tab strip asks for
            // one at a drop point itself. A failure says so in this window.
            explorer::Request::NewWindow { folder } => secondary::open_window(window, cx, &folder, None, |_, _| {}),
            explorer::Request::OpenMany { files } => Self::open_many(files, window, cx),
            explorer::Request::OpenTabs { folders } => Self::open_tabs(folders, window, cx),
            // The strip of a window that answers another program's dialog hears these itself.
            explorer::Request::Choose { .. } | explorer::Request::EveryKind => {}
            explorer::Request::PageBeside(page) => self.open_page(page, window, cx),
        }
    }

    /// Whether the active tab shows a folder in an archive or on a phone (opening a file there makes a copy first).
    pub(super) fn opens_copies(cx: &App) -> bool {
        explorer::explorer(cx)
            .read(cx)
            .active_tab()
            .is_some_and(|tab| tab.archive().is_some() || tab.location.is_on_device())
    }

    pub(in crate::workspace) fn on_address_event(
        &mut self,
        _: &Entity<AddressBar>,
        event: &AddressBarEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            AddressBarEvent::FocusFiles { first } => {
                if *first {
                    // Down out of the search box: onto the first item.
                    Self::explorer(cx, |e, cx| {
                        let first = e
                            .active_tab()
                            .and_then(|tab| tab.rows.get(0))
                            .map(|entry| entry.path.clone());
                        if let Some(first) = first {
                            e.select_only(Some(&first), cx);
                        }
                    });
                }
                self.focus_files(window, cx);
            }
            // The bar filters the folder as you type; the explorer searches below it.
            AddressBarEvent::RunFind { query } => {
                Self::explorer(cx, |e, cx| e.run_find(query, &explorer::Wider::default(), cx).detach());
            }
            AddressBarEvent::LeaveFind => Self::explorer(cx, |e, cx| e.leave_find(None, cx)),
            AddressBarEvent::ClearFind => Self::explorer(cx, Explorer::clear_find),
            AddressBarEvent::RerunFind { .. } => Self::explorer(cx, |e, cx| e.rerun_find(cx).detach()),
            AddressBarEvent::FolderMenu { folder, at } => self
                .menus
                .update(cx, |menus, cx| menus.open_folder_menu(folder, *at, window, cx)),
        }
    }

    pub(in crate::workspace) fn on_sidebar_event(event: &SidebarEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            SidebarEvent::RunSavedSearch(saved) => {
                let saved = saved.clone();
                Self::explorer(cx, |e, cx| e.run_saved_search(saved, cx).detach());
            }
            SidebarEvent::AddConnection => dialogs::remote::open_add(window, cx),
        }
    }

    /// The head of the tabs opens the sidebar's own menu: nothing of the sidebar may be empty under many tabs.
    pub(in crate::workspace) fn on_sidebar_menu(
        &mut self,
        _: &Entity<TabStrip>,
        asks: &AsksForSidebarMenu,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let at = asks.0;
        self.sidebar
            .update(cx, |sidebar, cx| sidebar.open_empty_menu(at, window, cx));
    }

    /// The sidebar's places and folders open the shared folder menu.
    pub(in crate::workspace) fn on_sidebar_request(
        &mut self,
        _: &Entity<Sidebar>,
        request: &SidebarRequest,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match request {
            SidebarRequest::ContextMenu { path, seat, position } => self.menus.update(cx, |menus, cx| {
                menus.open_sidebar_menu(path, seat.clone(), *position, window, cx);
            }),
        }
    }

    pub(in crate::workspace) fn on_list_event(
        &mut self,
        pane: usize,
        event: &FileListEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let tab = explorer::explorer(cx).read(cx).pane_tab_id(pane);
        match event {
            FileListEvent::OpenInFileExplorer { folder } => {
                crate::platform::launch::hand_to_explorer(&[folder.os_text()]);
            }
            FileListEvent::ShowProperties { path } => menus::show_windows_properties(vec![path.clone()], window, cx),
            FileListEvent::SignInToShare { path } => dialogs::remote::sign_in_to_share(window, cx, path),
            FileListEvent::WakeServer { path } => Self::wake_server(path, window, cx),
            FileListEvent::ContextMenu { target, at, shift } => self.menus.update(cx, |menus, cx| {
                menus.open_list_menu(pane, target.as_deref(), *at, *shift, window, cx);
            }),
            FileListEvent::SetColumns { columns } => Self::explorer(cx, |e, cx| e.set_columns(columns.clone(), cx)),
            FileListEvent::ResetFolderView => Self::explorer(cx, |e, cx| {
                let location = e.tab(tab).map(|t| t.location.clone()).unwrap_or_default();
                e.reset_folder_view(&location, cx);
            }),
            FileListEvent::ZoomIn { anchor } => self.zoom_view(pane, true, anchor.clone(), cx),
            FileListEvent::Limit { inward } => self.bump(pane, *inward, window, cx),
            FileListEvent::FileLego(recipe) => Self::run_file_lego(recipe.clone(), window, cx),
        }
    }

    /// "Wake …" on a share whose server doesn't answer: a Wake-on-LAN packet to the network card Glint noted for it
    /// (the folder opens by itself once it answers); a notice when it couldn't be sent.
    fn wake_server(path: &str, window: &mut Window, cx: &mut Context<Self>) {
        let server = glint_core::remote::smb::server_of(path).to_string();
        let waking = cx.background_spawn(async move { glint_core::remote::smb::wake(&server) });
        window
            .spawn(cx, async move |cx| {
                if let Err(reason) = waking.await {
                    cx.update(|window, cx| {
                        window.push_notification(
                            Notification::error(reason.to_string()).title(t!("Couldn't wake it")),
                            cx,
                        );
                    })
                    .ok();
                }
            })
            .detach();
    }

    pub(in crate::workspace) fn on_grid_event(
        &mut self,
        pane: usize,
        event: &FileGridEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            FileGridEvent::ContextMenu { path, position, shift } => self.menus.update(cx, |menus, cx| {
                menus.open_list_menu(pane, Some(path), Some(*position), *shift, window, cx);
            }),
            FileGridEvent::BackgroundContextMenu { position, shift } => self.menus.update(cx, |menus, cx| {
                menus.open_background_menu(pane, Some(*position), *shift, window, cx);
            }),
            FileGridEvent::DragStart { paths, from_archive } => {
                let Some(grid) = self.views(pane).map(|views| views.grid.clone()) else {
                    return;
                };
                if *from_archive {
                    // They're extracted first, then dragged as copies. Paths inside an archive are text.
                    Self::drag_from_archive(paths.iter().map(into_text).collect(), Some(grid), cx);
                } else {
                    // The tab the tiles are in: hovering another tab during the drag opens it.
                    let tab = explorer::explorer(cx).read(cx).pane_tab_id(pane);
                    let drag = dragdrop::start_drag_out(cx, MAIN, paths.clone(), Offer::Any);
                    cx.spawn_in(window, async move |_, cx| {
                        let ended = drag.await;
                        cx.update(|window, cx| Self::grid_drag_ended(&grid, tab, ended, window, cx))
                            .ok();
                    })
                    .detach();
                }
            }
            FileGridEvent::ZoomOut { anchor } => self.zoom_view(pane, false, anchor.clone(), cx),
            FileGridEvent::Limit { inward } => self.bump(pane, *inward, window, cx),
            FileGridEvent::FileLego(recipe) => Self::run_file_lego(recipe.clone(), window, cx),
        }
    }

    /// A drag out of the grid of tab `tab` ended. Its tiles stop looking lifted, and the tab is read again when they
    /// may have moved away.
    pub(in crate::workspace) fn grid_drag_ended(
        grid: &Entity<FileGrid>,
        tab: TabId,
        ended: Result<DragEnd, DragError>,
        window: &mut Window,
        cx: &mut App,
    ) {
        grid.update(cx, FileGrid::end_drag);
        dragdrop::finish_drag(ended, window, cx, |cx| {
            Self::explorer(cx, |e, cx| e.reload(Some(tab), cx).detach());
        });
    }

    /// Executes a contextual file-on-file drop recipe ("File Lego").
    fn run_file_lego(recipe: LegoAction, window: &mut Window, cx: &mut App) {
        haptics::trigger(
            HapticCue::BasketSnap,
            state::try_settings(cx).is_none_or(|s| s.app.haptics),
        );
        match recipe {
            LegoAction::CompareFiles { left, right } => {
                // The compare dialog holds its two sides as text.
                dialogs::compare_files::open(window, cx, into_text(left), into_text(right));
            }
            // The list and the grid add the files themselves, as only the drop tells whether they are moved.
            LegoAction::PackArchive { .. } => {}
            LegoAction::OpenIn { files, program } => {
                let failed = t!("Couldn't open it in {name}", name = isolate(program_name(&program)));
                notices::report(failed, glint_core::shell::drop_on(program, files), window, cx);
            }
            LegoAction::VerifyChecksum { file, sums_file } => {
                let name = base_name(&into_text(&file)).to_string();
                window
                    .spawn(cx, async move |cx| {
                        let res =
                            core_bridge::call(glint_core::file_lego::verify_single_against_sums(file, sums_file)).await;
                        cx.update(|window, cx| match res {
                            Ok(check) => {
                                if check.matched {
                                    haptics::trigger(
                                        HapticCue::ChecksumMatch,
                                        state::try_settings(cx).is_none_or(|s| s.app.haptics),
                                    );
                                }
                                let said = Self::checksum_said(&name, check);
                                let note = if check.matched {
                                    Notification::success(said)
                                } else {
                                    Notification::error(said)
                                };
                                window.push_notification(note, cx);
                            }
                            Err(err) => {
                                window.push_notification(
                                    Notification::error(err.to_string()).title(t!("Couldn't verify checksum")),
                                    cx,
                                );
                            }
                        })
                        .ok();
                    })
                    .detach();
            }
        }
    }

    /// What File Lego says of file `name` checked against its sums file.
    pub(in crate::workspace) fn checksum_said(name: &str, check: SingleCheckResult) -> SharedString {
        let algo = check.algo.name();
        if check.matched {
            t!("{name} matches its {algo} checksum", name = name, algo = algo)
        } else {
            t!("{name} doesn't match its {algo} checksum", name = name, algo = algo)
        }
    }

    pub(in crate::workspace) fn on_this_pc_event(
        &mut self,
        event: &ThisPcEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            ThisPcEvent::ContextMenu { path, position, shift } => self.menus.update(cx, |menus, cx| {
                menus.open_place_menu(path, *position, *shift, window, cx);
            }),
            ThisPcEvent::RecentChanges { path } => dialogs::timeline::open(window, cx, path.clone()),
            // The drive's tile: This PC already opened the drive in the tab; its map comes up.
            ThisPcEvent::DiskUsage { tab } => {
                // A window that answers a program's dialog shows the files to choose from.
                if !crate::platform::file_dialog::is_one(cx) && !disk_usage::shows(cx, *tab) {
                    disk_usage::toggle(cx, *tab);
                }
            }
        }
    }

    pub(in crate::workspace) fn on_usage_event(
        &mut self,
        pane: usize,
        event: &DiskUsageEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            // The map's items can sit deeper than the folder's own rows: the menu takes them as they are.
            DiskUsageEvent::ItemMenu {
                entries,
                position,
                shift,
            } => self.menus.update(cx, |menus, cx| {
                menus.open_entries_menu(pane, entries.clone(), *position, *shift, window, cx);
            }),
            DiskUsageEvent::FolderMenu {
                folder,
                position,
                shift,
            } => self.menus.update(cx, |menus, cx| {
                menus.open_place_menu(folder, *position, *shift, window, cx);
            }),
            DiskUsageEvent::FreeUpSpace { folder } => {
                dialogs::cleanup::open(window, cx, &Location::parse(folder));
            }
            DiskUsageEvent::EnableInstantSearch => {
                components::status_bar::index::turn_on(window, cx).detach();
            }
        }
    }
}
