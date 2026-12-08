//! What the window does for the views' events, the menus' commands and the command bar.

use super::{MAIN, Workspace};
use crate::components::address_bar::{AddressBar, AddressBarEvent};
use crate::components::command_bar::CommandBarEvent;
use crate::components::copy_queue::{CopyQueue, CopyQueueEvent};
use crate::components::disk_usage::{self, DiskUsageEvent};
use crate::components::file_grid::{FileGrid, FileGridEvent};
use crate::components::file_list::FileListEvent;
use crate::components::menus::{self, MenuEvent};
use crate::components::preview;
use crate::components::settings;
use crate::components::sidebar::{Sidebar, SidebarEvent, SidebarRequest};
use crate::components::status_bar::{Insight, StatusBar, StatusBarEvent};
use crate::components::this_pc::ThisPcEvent;
use crate::components::time_machine::{self, TimeMachineEvent};
use crate::dialogs::batch_rename::quick;
use crate::explorer;
use crate::explorer::same_item;
use crate::explorer::{Explorer, Tab};
use crate::kit::prelude::*;
use crate::platform::haptics::{self, HapticCue};
use crate::platform::{dragdrop, pickers, secondary};
use crate::{actions, core_bridge, dialogs, notices, state, t};
use glint_core::host::Manager as _;
use glint_model::entries::FileEntry;
use glint_model::format::plural;
use glint_model::paths::{base_name, into_text, same_path};
use glint_model::store::ViewMode;
use std::collections::HashSet;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

impl Workspace {
    /// "Search here" on a folder (the folder menu, the sidebar's): the folder opens in this tab and the search
    /// box takes the keyboard. What is typed there is looked for in names and inside the files.
    fn search_in(folder: &str, window: &mut Window, cx: &mut Context<Self>) {
        let folder = folder.to_string();
        let opening = explorer::explorer(cx).update(cx, |e, cx| {
            if same_path(e.current_path(), &folder) {
                gpui_kit::Task::ready(true)
            } else {
                e.navigate_task(folder, explorer::NavOptions::default(), cx)
            }
        });
        cx.spawn_in(window, async move |this, cx| {
            if opening.await {
                this.update_in(cx, |this, window, cx| {
                    this.address.update(cx, |bar, cx| bar.focus_search(window, cx));
                })
                .ok();
            }
        })
        .detach();
    }

    /// Items inside an archive dragged out: extracted first, then dragged as copies (the same items dragged again
    /// go at once). `grid` is the grid they were dragged from, whose tiles stop looking lifted afterwards.
    pub(super) fn drag_from_archive(paths: Vec<String>, grid: Option<Entity<FileGrid>>, cx: &mut App) {
        let explorer = explorer::explorer(cx);
        let extracting = explorer.update(cx, |e, cx| e.drag_from_archive(paths.clone(), cx));
        cx.spawn(async move |cx| {
            // A failure was told already (and a cancel says nothing).
            let copies = extracting.await;
            let effect = match &copies {
                // The staged copies are named as text.
                Ok(copies) => {
                    let copies = copies.iter().map(PathBuf::from).collect();
                    Some(cx.update(|cx| dragdrop::drag_out(cx, MAIN, copies, true)).await)
                }
                Err(_) => None,
            };
            cx.update(|cx| {
                if let Some(grid) = grid {
                    grid.update(cx, FileGrid::end_drag);
                }
                match (copies, effect) {
                    (Ok(copies), Some(Ok(effect))) if effect == "released" => {
                        explorer.update(cx, |e, cx| e.drag_released(&paths, copies, cx));
                    }
                    (_, Some(Err(message))) => explorer.update(cx, |_, cx| Explorer::drag_failed(message, cx)),
                    _ => {}
                }
            });
        })
        .detach();
    }

    /// The file the menu names, as the active tab lists it (an archive's items open from their entries).
    fn entry_of(path: &str, cx: &App) -> Option<FileEntry> {
        let explorer = explorer::explorer(cx);
        let explorer = explorer.read(cx);
        explorer
            .active_tab()?
            .rows
            .iter()
            .find(|entry| entry.path.as_os_str() == path)
            .cloned()
    }

    /// A file inside an archive, extracted first, then opened `how`.
    fn open_archived(path: &str, how: explorer::OpenHow, cx: &mut App) {
        if let Some(entry) = Self::entry_of(path, cx) {
            Self::explorer(cx, |_, cx| Explorer::open_archived_with(&entry, how, cx).detach());
        }
    }

    /// The two files Ctrl+M compares: the two selected here, the one selected here against the one selected in the
    /// other pane, or its namesake in the other pane's folder. The first pane's is on the left.
    pub(super) fn compare_pair(cx: &App) -> Option<(String, String)> {
        let explorer = explorer::explorer(cx);
        let explorer = explorer.read(cx);
        let here = explorer.active_pane().min(1);
        let files_chosen = |tab: &explorer::Tab| -> Vec<FileEntry> {
            tab.rows
                .chosen(&tab.selection)
                .into_iter()
                .filter(|e| !e.dir && menus::on_disk(e))
                .cloned()
                .collect()
        };
        let tab = explorer.active_tab()?;
        // The compare dialog opens files by their paths as text.
        let text = |entry: &FileEntry| into_text(entry.path.clone());
        let own = files_chosen(tab);
        if own.len() == 2 && tab.selection.len() == 2 {
            return Some((text(&own[0]), text(&own[1])));
        }
        let [one] = own.as_slice() else { return None };
        if !explorer.is_dual() {
            return None;
        }
        let other = explorer.pane_tab(1 - here)?;
        let ordered = |a: &FileEntry, b: &FileEntry| {
            if here == 0 {
                (text(a), text(b))
            } else {
                (text(b), text(a))
            }
        };
        if let [theirs] = files_chosen(other).as_slice()
            && !same_item(&one.path, &theirs.path)
        {
            return Some(ordered(one, theirs));
        }
        if other.archive().is_some() || same_path(&tab.path, &other.path) {
            return None;
        }
        let namesake = other
            .entries()
            .iter()
            .find(|e| !e.dir && e.lower == one.lower && menus::on_disk(e))?;
        Some(ordered(one, namesake))
    }

    /// Ctrl+M: compares the pair, or says how to choose one.
    pub(super) fn compare_selected(window: &mut Window, cx: &mut App) {
        match Self::compare_pair(cx) {
            Some((left, right)) => dialogs::compare_files::open(window, cx, left, right),
            None => window.push_notification(
                Notification::info(t!("Or one in each pane, side by side (Ctrl+Shift+D)."))
                    .title(t!("Select two files to compare")),
                cx,
            ),
        }
    }

    /// Compress to: a .zip, .7z or .tar.zst beside the items.
    fn compress(paths: Vec<String>, format: explorer::CompressFormat, _window: &mut Window, cx: &mut App) {
        Self::explorer(cx, |e, cx| e.compress(paths, format, None, cx).detach());
    }

    /// Compress with a password: the password (a .7z by default; a .zip keeps its names readable), then the archive
    /// beside the items.
    fn compress_with_password(paths: Vec<String>, window: &mut Window, cx: &mut App) {
        let what = match paths.as_slice() {
            [one] => format!("“{}”", base_name(one)),
            _ => plural(paths.len(), "item"),
        };
        dialogs::password::ask_compress_password(
            window,
            cx,
            what,
            dialogs::password::Format::SevenZ,
            move |format, password, _, cx| {
                let format = match format {
                    dialogs::password::Format::Zip => explorer::CompressFormat::Zip,
                    dialogs::password::Format::SevenZ => explorer::CompressFormat::SevenZ,
                };
                let password = (!password.is_empty()).then_some(password);
                let paths = paths.clone();
                Self::explorer(cx, |e, cx| e.compress(paths, format, password, cx).detach());
            },
        );
    }

    /// The list or the grid for the active tab: a map or Time Machine it showed goes first.
    pub(super) fn choose_view(view: ViewMode, cx: &mut App) {
        let tab = explorer::explorer(cx).read(cx).active_tab_id();
        disk_usage::set(cx, tab, false);
        time_machine::set(cx, tab, false);
        Self::explorer(cx, |e, cx| e.set_view(view, None, cx));
    }

    /// Disk usage, or back to the file list, for the active tab: only in a folder, not a search.
    pub(super) fn toggle_disk_usage(cx: &mut App) {
        let tab = explorer::explorer(cx).read(cx).active_tab_id();
        if Self::can_map(cx) {
            time_machine::set(cx, tab, false);
            disk_usage::toggle(cx, tab);
        }
    }

    /// Live Folder Time-Machine Scrubber, or back to the file list, for the active tab.
    pub(super) fn toggle_time_machine(cx: &mut App) {
        let tab = explorer::explorer(cx).read(cx).active_tab_id();
        if Self::can_map(cx) {
            disk_usage::set(cx, tab, false);
            time_machine::toggle(cx, tab);
        }
    }

    pub(super) fn on_time_machine_event(event: &TimeMachineEvent, window: &mut Window, cx: &mut App) {
        match event {
            TimeMachineEvent::Restored { folder, path } => {
                let name = base_name(path).to_string();
                let folder = folder.clone();
                let path = path.clone();
                Self::explorer(cx, |e, cx| {
                    e.reload_folder(&folder, cx);
                    e.flash_paths([PathBuf::from(path)], cx);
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

    /// Whether the active tab can show a map: a folder on a drive, no search running in it.
    fn can_map(cx: &App) -> bool {
        let explorer = explorer::explorer(cx);
        let explorer = explorer.read(cx);
        explorer
            .active_tab()
            .is_some_and(|tab| tab.find.is_none() && glint_model::paths::is_folder_path(&tab.path))
    }

    /// The chip at the dock's end was pressed: what it points at is shown.
    pub(super) fn on_status_bar_event(
        &mut self,
        _: &Entity<StatusBar>,
        event: &StatusBarEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            // What is changing in the folder: Recent changes.
            StatusBarEvent::Insight(Insight::Changing(_)) => {
                let folder = explorer::explorer(cx).read(cx).active_tab().map(|tab| tab.path.clone());
                if let Some(folder) = folder {
                    dialogs::timeline::open(window, cx, folder);
                }
            }
            // What fills the drive: the folder's disk usage map, as the island's button shows it.
            StatusBarEvent::Insight(Insight::NearlyFull(_)) => {
                self.command_bar
                    .update(cx, |bar, cx| bar.dispatch(Box::new(actions::DiskUsage), window, cx));
            }
        }
    }

    pub(super) fn on_command_bar_event(event: &CommandBarEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            // Its menus choose what the item and folder menus choose: the same handler does it.
            CommandBarEvent::Menu(menu) => Self::menu_command(menu, window, cx),
            CommandBarEvent::FolderSizes { stop } => {
                Self::explorer(cx, |e, cx| if *stop { e.stop_sizes() } else { e.calc_sizes(cx) });
            }
        }
    }

    /// What the explorer asks of the window: another window.
    pub(super) fn on_request(request: explorer::Request, window: &mut Window, cx: &mut Context<Self>) {
        match request {
            // Another Glint.exe in secondary mode on the folder, centred (`open_window`); the tab strip asks for
            // one at a drop point itself. A failure says so in this window.
            explorer::Request::NewWindow { path } => secondary::open_window(window, cx, &path, None, |_, _| {}),
        }
    }

    /// Whether the active tab shows a folder in an archive (opening a file there extracts a copy first).
    fn in_an_archive(cx: &App) -> bool {
        explorer::explorer(cx)
            .read(cx)
            .active_tab()
            .is_some_and(|tab| tab.archive().is_some())
    }

    pub(super) fn on_address_event(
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
        }
    }

    pub(super) fn on_sidebar_event(event: &SidebarEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            SidebarEvent::RunSavedSearch(saved) => {
                let saved = saved.clone();
                Self::explorer(cx, |e, cx| e.run_saved_search(saved, cx).detach());
            }
            SidebarEvent::AddConnection => dialogs::remote::open_add(window, cx),
        }
    }

    /// The sidebar's places and folders open the shared folder menu.
    pub(super) fn on_sidebar_request(
        &mut self,
        _: &Entity<Sidebar>,
        request: &SidebarRequest,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match request {
            SidebarRequest::ContextMenu { path, position } => self
                .menus
                .update(cx, |menus, cx| menus.open_folder_menu(path, *position, window, cx)),
        }
    }

    pub(super) fn on_list_event(
        &mut self,
        pane: usize,
        event: &FileListEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let tab = explorer::explorer(cx).read(cx).pane_tab_id(pane);
        match event {
            FileListEvent::OpenInFileExplorer { path } => {
                crate::platform::launch::hand_to_explorer(std::slice::from_ref(path));
            }
            FileListEvent::ShowProperties { path } => Self::show_properties(path.clone(), cx),
            FileListEvent::SignInToShare { path } => dialogs::remote::sign_in_to_share(window, cx, path),
            FileListEvent::WakeServer { path } => Self::wake_server(path, window, cx),
            FileListEvent::CommitRename { name, .. } => {
                Self::explorer(cx, |e, cx| e.commit_rename_in(tab, name, cx).detach());
            }
            FileListEvent::CancelRename => Self::explorer(cx, |e, cx| e.cancel_rename_in(tab, cx)),
            FileListEvent::ContextMenu { target, at, shift } => self.menus.update(cx, |menus, cx| {
                menus.open_list_menu(pane, target.as_deref(), *at, *shift, window, cx);
            }),
            FileListEvent::ConfirmOpenMany { paths } => Self::open_many(paths.clone(), window, cx),
            FileListEvent::SetColumns { columns } => Self::explorer(cx, |e, cx| e.set_columns(columns.clone(), cx)),
            FileListEvent::ResetFolderView => Self::explorer(cx, |e, cx| {
                let path = e.tab(tab).map(|t| t.path.clone()).unwrap_or_default();
                e.reset_folder_view(&path, cx);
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
                    let _ = cx.update(|window, cx| {
                        window.push_notification(
                            Notification::error(reason.to_string()).title(t!("Couldn't wake it")),
                            cx,
                        );
                    });
                }
            })
            .detach();
    }

    pub(super) fn on_grid_event(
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
            FileGridEvent::BackgroundContextMenu { position } => self.menus.update(cx, |menus, cx| {
                menus.open_background_menu(pane, Some(*position), window, cx);
            }),
            FileGridEvent::DragStart { paths, from_archive } => {
                let Some(grid) = self.panes[pane].as_ref().map(|views| views.grid.clone()) else {
                    return;
                };
                if *from_archive {
                    // They're extracted first, then dragged as copies. Paths inside an archive are text.
                    Self::drag_from_archive(paths.iter().map(into_text).collect(), Some(grid), cx);
                } else {
                    let drag = dragdrop::drag_out(cx, MAIN, paths.clone(), false);
                    cx.spawn(async move |_, cx| {
                        let effect = drag.await;
                        if let Err(error) = &effect {
                            glint_core::crash::note(format_args!("couldn't drag the items: {error}"));
                        }
                        cx.update(|cx| {
                            // The dragged tiles stop looking lifted; a move took them away, so the folder is read again.
                            grid.update(cx, FileGrid::end_drag);
                            if effect.as_deref() == Ok("move") {
                                Self::explorer(cx, |e, cx| e.reload(None, cx).detach());
                            }
                        });
                    })
                    .detach();
                }
            }
            FileGridEvent::OpenMany { paths } => Self::open_many(paths.clone(), window, cx),
            FileGridEvent::ZoomOut { anchor } => self.zoom_view(pane, false, anchor.clone(), cx),
            FileGridEvent::Limit { inward } => self.bump(pane, *inward, window, cx),
            FileGridEvent::FileLego(recipe) => Self::run_file_lego(recipe.clone(), window, cx),
        }
    }

    /// Executes a contextual file-on-file drop recipe ("File Lego").
    fn run_file_lego(recipe: glint_model::file_lego::LegoRecipe, window: &mut Window, cx: &mut App) {
        use glint_model::file_lego::LegoAction;
        haptics::trigger(
            HapticCue::BasketSnap,
            state::try_settings(cx).is_none_or(|s| s.app.haptics),
        );
        match recipe.action {
            LegoAction::CompareFiles { left, right } => {
                dialogs::compare_files::open(window, cx, left, right);
            }
            LegoAction::PackArchive { files, target_archive } => {
                let fmt = if target_archive.to_ascii_lowercase().ends_with(".7z") {
                    explorer::CompressFormat::SevenZ
                } else {
                    explorer::CompressFormat::Zip
                };
                let mut all = vec![target_archive];
                all.extend(files);
                Self::compress(all, fmt, window, cx);
            }
            LegoAction::VerifyChecksum { file, sums_file } => {
                window
                    .spawn(cx, async move |cx| {
                        let res = core_bridge::run(glint_core::file_lego::verify_single_against_sums(
                            file.into(),
                            sums_file.into(),
                        ))
                        .await
                        .and_then(|r| r.map_err(|e| e.to_string()));
                        let _ = cx.update(|window, cx| match res {
                            Ok(check) => {
                                if check.matched {
                                    haptics::trigger(
                                        HapticCue::ChecksumMatch,
                                        state::try_settings(cx).is_none_or(|s| s.app.haptics),
                                    );
                                }
                                let note = if check.matched {
                                    Notification::success(check.message)
                                } else {
                                    Notification::error(check.message)
                                };
                                window.push_notification(note, cx);
                            }
                            Err(err) => {
                                window.push_notification(
                                    Notification::error(err).title(t!("Couldn't verify checksum")),
                                    cx,
                                );
                            }
                        });
                    })
                    .detach();
            }
        }
    }

    pub(super) fn on_this_pc_event(&mut self, event: &ThisPcEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            ThisPcEvent::ContextMenu { path, position } => self
                .menus
                .update(cx, |menus, cx| menus.open_folder_menu(path, *position, window, cx)),
            ThisPcEvent::RecentChanges { path } => dialogs::timeline::open(window, cx, path.clone()),
            // The drive's tile: This PC already opened the drive in the tab; its map comes up.
            ThisPcEvent::DiskUsage { tab } => {
                if !disk_usage::shows(cx, *tab) {
                    disk_usage::toggle(cx, *tab);
                }
            }
        }
    }

    pub(super) fn on_usage_event(
        &mut self,
        pane: usize,
        event: &DiskUsageEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            // The map's items can sit deeper than the folder's own rows: the menu takes them as they are.
            DiskUsageEvent::ItemMenu { entries, position } => self.menus.update(cx, |menus, cx| {
                menus.open_entries_menu(pane, entries.clone(), *position, window, cx);
            }),
            DiskUsageEvent::FolderMenu { folder, position } => self
                .menus
                .update(cx, |menus, cx| menus.open_folder_menu(folder, *position, window, cx)),
            DiskUsageEvent::FreeUpSpace { folder } => dialogs::cleanup::open(window, cx, folder),
            DiskUsageEvent::EnableInstantSearch => notices::turn_on_instant_search(window, cx),
        }
    }

    /// Opens the Time Machine on `folder` in the active tab.
    fn open_time_machine(target: String, cx: &mut Context<Self>) {
        let current_tab = explorer::explorer(cx)
            .read(cx)
            .active_tab()
            .map(|t| (t.id, same_path(&t.path, &target)));
        if let Some((tab, here)) = current_tab {
            disk_usage::set(cx, tab, false);
            if !here {
                Self::explorer(cx, |e, cx| e.navigate(target, explorer::NavOptions::default(), cx));
            }
            time_machine::set(cx, tab, true);
        }
    }

    /// Restores the items at `paths` from the Recycle Bin shown in the active tab.
    fn restore_paths(e: &mut Explorer, paths: &[PathBuf], cx: &mut Context<Explorer>) {
        let entries: Vec<_> = e
            .active_tab()
            .map(|tab| {
                // A set: restoring or purging thousands of a big bin's items compared every row with each.
                let wanted: HashSet<&OsStr> = paths.iter().map(|path| path.as_os_str()).collect();
                tab.rows
                    .iter()
                    .filter(|entry| wanted.contains(entry.path.as_os_str()))
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        Explorer::restore_recycled(&entries, cx).detach();
    }

    /// Zips the basket's items.
    fn zip_basket(window: &mut Window, cx: &mut Context<Self>) {
        // What was moved or deleted since is dropped first, then what is left is zipped.
        let pruning = explorer::explorer(cx).update(cx, Explorer::prune_basket);
        cx.spawn_in(window, async move |this, cx| {
            pruning.await;
            this.update_in(cx, |_, window, cx| {
                let paths = explorer::explorer(cx).read(cx).basket().to_vec();
                if !paths.is_empty() {
                    Self::compress(paths, explorer::CompressFormat::Zip, window, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Asks before the Recycle Bin is emptied for good.
    fn confirm_empty_recycle_bin(window: &mut Window, cx: &mut Context<Self>) {
        dialogs::confirm(
            window,
            cx,
            t!("Empty the Recycle Bin"),
            t!("Delete everything in the Recycle Bin for good? It can't be restored afterwards."),
            t!("Empty"),
            true,
            |_, cx| Self::explorer(cx, |e, cx| e.empty_recycle_bin(cx).detach()),
        );
    }

    /// Opens `path`, a file on disk, the way `how` says.
    fn open_on_disk(path: &str, how: &explorer::OpenHow, cx: &mut Context<Self>) {
        Self::explorer(cx, |e, cx| {
            e.open_on_disk(path, how, cx).detach();
        });
    }

    /// Opens `path` with the app the person picks, extracting it first from an archive.
    fn open_with_picker(path: &str, cx: &mut Context<Self>) {
        if Self::in_an_archive(cx) {
            Self::open_archived(path, explorer::OpenHow::Picker, cx);
        } else {
            Self::open_on_disk(path, &explorer::OpenHow::Picker, cx);
        }
    }

    /// Puts `paths` in the basket, with a snap under the finger.
    fn add_to_basket(paths: &[String], cx: &mut Context<Self>) {
        haptics::trigger(
            HapticCue::BasketSnap,
            state::try_settings(cx).is_none_or(|s| s.app.haptics),
        );
        Self::explorer(cx, |e, cx| e.add_to_basket(paths.to_vec(), cx));
    }

    /// Runs one of the menus' commands as if it were chosen from a menu: the menus, and the Ctrl+K palette through
    /// [`run_menu_command`](super::run_menu_command).
    pub fn menu_command(event: &MenuEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            // A menu covers the preview pane: Windows' previewer (a window of its own) steps aside meanwhile.
            MenuEvent::Shown => preview::cover(cx),
            MenuEvent::Closed => preview::uncover(cx),
            MenuEvent::Timeline { folder } => dialogs::timeline::open(window, cx, folder.clone()),
            MenuEvent::OpenTimeMachine { folder } => Self::open_time_machine(folder.clone(), cx),
            MenuEvent::Cleanup { folder } => dialogs::cleanup::open(window, cx, folder),
            MenuEvent::XRay { path } => dialogs::xray::open(window, cx, path.clone()),
            MenuEvent::CheckSums { path } => dialogs::check_sums::open(window, cx, path.clone()),
            MenuEvent::Restore { paths } => Self::explorer(cx, |e, cx| Self::restore_paths(e, paths, cx)),
            MenuEvent::EmptyRecycleBin => Self::confirm_empty_recycle_bin(window, cx),
            MenuEvent::PasteInto { folder } => Self::explorer(cx, |e, cx| e.paste(Some(folder), cx).detach()),
            MenuEvent::PasteQueued { folder } => Self::explorer(cx, |e, cx| e.paste_queued(Some(folder), cx).detach()),
            MenuEvent::BasketAdd { paths } => Self::add_to_basket(paths, cx),
            MenuEvent::BasketMove => {
                Self::explorer(cx, |e, cx| e.basket_to_here(explorer::JobKind::Move, cx).detach());
            }
            MenuEvent::BasketCopy => {
                Self::explorer(cx, |e, cx| e.basket_to_here(explorer::JobKind::Copy, cx).detach());
            }
            MenuEvent::BasketRename => Self::explorer(cx, |e, cx| e.basket_batch_rename(cx).detach()),
            MenuEvent::BasketEmpty => Self::explorer(cx, Explorer::empty_basket),
            MenuEvent::BasketRemove { path } => Self::explorer(cx, |e, cx| e.remove_from_basket(path, cx)),
            MenuEvent::BasketZip => Self::zip_basket(window, cx),
            MenuEvent::PasteAsLink { folder } => {
                Self::explorer(cx, |e, cx| e.paste_as_links(Some(folder), cx).detach());
            }
            MenuEvent::CopyToOtherPane { paths, moving } => Self::explorer(cx, |e, cx| {
                e.copy_to_other_pane(*moving, Some(paths.clone()), cx).detach();
            }),
            MenuEvent::NewTextDocument => Self::new_of_kind(".txt", cx),
            MenuEvent::NewOfKind { ext } => Self::new_of_kind(ext, cx),
            MenuEvent::NewFolderNamed { name } => Self::explorer(cx, |e, cx| e.new_folder_named(name, cx).detach()),
            MenuEvent::RenameAs { items, pattern, now } => quick::rename_as(window, cx, items.clone(), pattern, *now),
            MenuEvent::EditQuickNames => Self::open_settings_at(Some("quick-names"), window, cx),
            MenuEvent::PreviousVersions { path } => Self::previous_versions(path.clone(), window, cx),
            MenuEvent::History { folder } => dialogs::history::open(window, cx, folder),
            MenuEvent::EditTags { paths } => dialogs::tags::open(window, cx, paths.clone()),
            // Marks.
            MenuEvent::SetLabel { paths, label } => crate::marking::set_label(paths.clone(), label.clone(), window, cx),
            MenuEvent::EditComment { paths } => dialogs::comment::open(window, cx, paths.clone()),
            MenuEvent::CopyMarks { path } => crate::marking::copy_marks(path, window, cx),
            MenuEvent::PasteMarks { paths } => crate::marking::paste_marks(paths.clone(), window, cx),
            MenuEvent::ClearMarks { paths } => crate::marking::clear_marks(paths.clone(), window, cx),
            MenuEvent::ImportMarks { source } => dialogs::marks_import::open(window, cx, source.clone()),
            MenuEvent::ExportMarks { folder } => dialogs::marks_export::open(window, cx, folder.clone()),
            MenuEvent::EditConnection { id } => dialogs::remote::open_edit(window, cx, id),
            MenuEvent::RemoveConnection { id } => dialogs::remote::remove_remote(window, cx, id),
            MenuEvent::SearchText { folder } => Self::search_in(folder, window, cx),
            MenuEvent::Compare { left, right } => dialogs::compare_files::open(window, cx, left.clone(), right.clone()),
            // Archives and disk images.
            MenuEvent::ExtractHere { path } => Self::explorer(cx, |e, cx| e.extract_here(path, cx).detach()),
            MenuEvent::Mount { path } => Self::explorer(cx, |e, cx| e.mount_image(path, None, cx).detach()),
            MenuEvent::OpenWithItsApp {
                path,
                extract_first: true,
            } => Self::open_archived(path, explorer::OpenHow::Default, cx),
            MenuEvent::OpenWithEditor {
                path,
                editor,
                extract_first: true,
            } => Self::open_archived(path, explorer::OpenHow::Editor(editor.clone()), cx),
            MenuEvent::Compress { paths, format } => {
                Self::compress(paths.clone(), compress_format(*format), window, cx);
            }
            MenuEvent::CompressWithPassword { paths } => Self::compress_with_password(paths.clone(), window, cx),
            // Doing things to files.
            MenuEvent::Share { paths } => Self::windows_share(paths.clone(), window, cx),
            // Opening, showing, Recent.
            MenuEvent::OpenWithItsApp {
                path,
                extract_first: false,
            } => Self::open_on_disk(path, &explorer::OpenHow::Default, cx),
            MenuEvent::OpenWithEditor {
                path,
                editor,
                extract_first: false,
            } => Self::open_on_disk(path, &explorer::OpenHow::Editor(editor.clone()), cx),
            MenuEvent::OpenWithPicker { path } => Self::open_with_picker(path, cx),
            MenuEvent::OpenInNewWindow { path } => Self::explorer(cx, |e, cx| e.open_in_new_window(Some(path), cx)),
            MenuEvent::OpenFileLocation { path } => Self::explorer(cx, |e, cx| e.reveal_in_app(path, cx).detach()),
            MenuEvent::ForgetRecent { paths } => {
                Self::explorer(cx, |e, cx| e.forget_recent(paths.clone(), cx).detach());
            }
            MenuEvent::RevealInFileExplorer { paths } => {
                Self::explorer(cx, |e, cx| e.reveal_in_file_explorer(paths.clone(), cx).detach());
            }
            MenuEvent::RevealArchive { archive } => Self::explorer(cx, |e, cx| {
                e.reveal_in_file_explorer(vec![archive.clone()], cx).detach();
            }),
            // Folders and pictures.
            MenuEvent::FolderSizes => Self::explorer(cx, toggle_sizes),
            MenuEvent::BatchRenameFolder => Self::explorer(cx, Explorer::batch_rename_folder),
            MenuEvent::SetWallpaper { path } => Self::explorer(cx, |e, cx| e.set_wallpaper(path, cx).detach()),
            MenuEvent::Rotate { paths, clockwise } => {
                Self::explorer(cx, |e, cx| e.rotate_pictures(paths.clone(), *clockwise, cx).detach());
            }
            MenuEvent::CloudPin { paths, state } => {
                let state = pin_state(*state);
                Self::explorer(cx, |e, cx| e.cloud_pin(paths.clone(), state, cx).detach());
            }
            // Scripts and tools.
            // What Glint knows.
            MenuEvent::Unblock { paths } => Self::unblock(paths.clone(), window, cx),
            MenuEvent::CopyTextIn { path } => Self::copy_text_in(path.clone(), window, cx),
            MenuEvent::ChooseSendTo { paths, moving } => Self::choose_send_to(paths.clone(), *moving, window, cx),
        }
    }

    /// "Unblock": takes Windows' "downloaded" mark off the files, forgets what was known about them, and has the
    /// previews Windows refused for the mark asked for again.
    fn unblock(paths: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |_, cx| {
            let mut failed = Vec::new();
            for path in &paths {
                let work = glint_core::xray::remove_ntfs_stream(path.into(), "Zone.Identifier".to_string());
                if let Err(reason) = core_bridge::run(work)
                    .await
                    .and_then(|inner| inner.map_err(|e| e.to_string()))
                {
                    failed.push((path.as_str(), reason));
                }
            }
            let _ = cx.update(|window, cx| {
                if let Some(aware) = crate::aware::try_shared(cx) {
                    aware.update(cx, |aware, _| paths.iter().for_each(|path| aware.forget(path)));
                }
                preview::unblocked(&paths, cx);
                let notice = match unblock_failure(&failed) {
                    Some((title, reason)) => Notification::error(reason).title(title),
                    None => Notification::success(t!("Unblocked")),
                };
                window.push_notification(notice, cx);
            });
        })
        .detach();
    }

    /// Windows' own Share flyout for `paths` (files), or a notice that says why it didn't open.
    fn windows_share(paths: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        let owner = cx.try_global::<core_bridge::Core>().and_then(|core| {
            core.app
                .window(MAIN)
                .or_else(|| core.app.windows().into_values().next())
        });
        cx.spawn_in(window, async move |_, cx| {
            let shared = match owner {
                // glint-core runs the flyout on the UI thread's message pump, not in a GPUI callback.
                Some(owner) => core_bridge::run(glint_core::shell::windows_share(
                    owner,
                    paths.into_iter().map(std::path::PathBuf::from).collect(),
                ))
                .await
                .and_then(|r| r.map_err(|e| e.to_string())),
                None => Err(t!("Windows didn't answer").to_string()),
            };
            if let Err(reason) = shared {
                let _ = cx.update(|window, cx| {
                    window.push_notification(
                        Notification::error(reason).title(t!("Couldn't open Windows' Share")),
                        cx,
                    );
                });
            }
        })
        .detach();
    }

    /// "Copy the text in it": what Windows reads in the picture, on the clipboard.
    fn copy_text_in(path: String, window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |_, cx| {
            let lines = core_bridge::run(glint_core::ocr::ocr_text(path.into()))
                .await
                .and_then(|inner| inner.map_err(|e| e.to_string()));
            let _ = cx.update(|window, cx| {
                let notice = match lines {
                    Ok(lines) if lines.iter().any(|line| !line.trim().is_empty()) => {
                        cx.write_to_clipboard(ClipboardItem::new_string(lines.join("\r\n")));
                        Notification::success(t!("Copied the text in the picture"))
                    }
                    Ok(_) => Notification::info(t!("Windows found no text in the picture")),
                    Err(reason) => Notification::error(reason).title(t!("Couldn't read the picture")),
                };
                window.push_notification(notice, cx);
            });
        })
        .detach();
    }

    /// "Move or copy to": the items go to `folder` (the explorer counts the place, as for every copy and move).
    fn send_to(paths: Vec<PathBuf>, folder: &Path, moving: bool, cx: &mut Context<Self>) {
        Self::explorer(cx, |_, cx| Explorer::drop_files(paths, folder, moving, cx).detach());
    }

    /// "Choose a folder…": asks where, then moves or copies there.
    fn choose_send_to(paths: Vec<PathBuf>, moving: bool, window: &mut Window, cx: &mut Context<Self>) {
        let title = if moving { t!("Move to") } else { t!("Copy to") };
        let options = pickers::Options::new()
            .title(title.to_string())
            .owner(pickers::owner_of(window));
        let picked = pickers::open_folder(options);
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Some(folder)) = picked.await {
                // The folder picker names its folder as text.
                let _ = this.update(cx, |_, cx| Self::send_to(paths, Path::new(&folder), moving, cx));
            }
        })
        .detach();
    }

    pub(super) fn on_queue_event(
        &mut self,
        _: &Entity<CopyQueue>,
        event: &CopyQueueEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            CopyQueueEvent::Hidden => self.focus_files(window, cx),
        }
    }

    /// A kind of the New menu by its extension (".txt"), or a plain new file when Windows doesn't list it.
    fn new_of_kind(ext: &str, cx: &mut App) {
        Self::explorer(cx, |e, cx| {
            let wanted = if ext.starts_with('.') {
                ext.to_string()
            } else {
                format!(".{ext}")
            };
            match e
                .new_kinds(cx)
                .iter()
                .find(|kind| kind.ext.eq_ignore_ascii_case(&wanted))
                .cloned()
            {
                Some(kind) => e.new_of_kind(kind, cx).detach(),
                None => e.new_item(false, cx).detach(),
            }
        });
    }

    /// Previous versions of `path`, with what the dialog hands back done here.
    fn previous_versions(path: String, window: &mut Window, cx: &mut App) {
        dialogs::versions::open(window, cx, path, |request, window, cx| match request {
            dialogs::versions::Request::OpenFolderInNewTab(folder) => {
                Self::explorer(cx, |e, cx| e.open_in_new_tab(&folder, cx));
            }
            dialogs::versions::Request::Show { folder, select } => Self::explorer(cx, |e, cx| {
                let options = explorer::NavOptions {
                    select: Some(vec![select.into()]),
                    ..Default::default()
                };
                e.navigate(folder, options, cx);
            }),
            // The dialog closed itself first; how it was goes on the left.
            dialogs::versions::Request::CompareFiles { then, now } => {
                dialogs::compare_files::open(window, cx, then, now);
            }
            // This folder now beside how it was, compared in the two panes.
            dialogs::versions::Request::CompareFolders { now, then } => {
                Self::explorer(cx, |e, cx| e.compare_with_version(&now, &then, cx).detach());
            }
        });
    }

    /// The active tab's selection, in the order the rows show it.
    pub(super) fn selection(cx: &App) -> Vec<PathBuf> {
        explorer::explorer(cx).read(cx).selected_paths()
    }

    /// What to select once the selection is deleted, as Explorer does: the row after it, or else before it.
    fn after_deleting(cx: &App) -> Option<PathBuf> {
        let explorer = explorer::explorer(cx);
        let explorer = explorer.read(cx);
        let tab = explorer.active_tab()?;
        let rows: Vec<&glint_model::entries::FileEntry> = tab.rows.iter().collect();
        let last = rows.iter().rposition(|entry| tab.selection.contains(&entry.path))?;
        let first = rows.iter().position(|entry| tab.selection.contains(&entry.path))?;
        rows[last + 1..]
            .iter()
            .find(|entry| !tab.selection.contains(&entry.path))
            .or_else(|| {
                rows[..first]
                    .iter()
                    .rev()
                    .find(|entry| !tab.selection.contains(&entry.path))
            })
            .map(|entry| entry.path.clone())
    }

    /// Delete (or Shift+Delete): to the Recycle Bin, or for good; in the Recycle Bin itself, for good after asking.
    pub(super) fn delete_selection(permanent: bool, cx: &mut App) {
        let paths = Self::selection(cx);
        if paths.is_empty() {
            return;
        }
        let next = Self::after_deleting(cx);
        Self::explorer(cx, |e, cx| {
            if e.active_tab().is_some_and(Tab::is_recycle_bin) {
                let entries: Vec<_> = e
                    .active_tab()
                    .map(|tab| {
                        // A set: restoring or purging thousands of a big bin's items compared every row with each.
                        let wanted: HashSet<&OsStr> = paths.iter().map(|path| path.as_os_str()).collect();
                        tab.rows
                            .iter()
                            .filter(|entry| wanted.contains(entry.path.as_os_str()))
                            .cloned()
                            .collect()
                    })
                    .unwrap_or_default();
                e.purge_recycled(&entries, next.as_deref(), cx);
            } else {
                e.delete_paths(paths, permanent, next, cx).detach();
            }
        });
    }

    /// Ctrl+Shift+C: the selection's paths as text, one per line (the folder shown when nothing is selected).
    pub(super) fn copy_paths(window: &mut Window, cx: &mut App) {
        // The paths go to the clipboard as text.
        let mut paths: Vec<String> = Self::selection(cx).into_iter().map(into_text).collect();
        if paths.is_empty() {
            // With nothing selected, the folder's own path (as the address bar's button says): not This PC's, nor a
            // search's.
            let explorer = explorer::explorer(cx).read(cx);
            let in_folder = explorer
                .active_tab()
                .is_some_and(|tab| tab.find.is_none() && glint_model::paths::is_folder_path(&tab.path));
            if !in_folder {
                return;
            }
            paths.push(explorer.current_path().to_string());
        }
        let count = paths.len();
        cx.write_to_clipboard(ClipboardItem::new_string(paths.join("\r\n")));
        let message = if count == 1 {
            t!("Copied the path")
        } else {
            t!("Copied {n} paths", n = count)
        };
        window.push_notification(Notification::success(message), cx);
    }

    /// Settings, at its top.
    pub(super) fn open_settings(window: &mut Window, cx: &mut Context<Self>) {
        Self::open_settings_at(None, window, cx);
    }

    /// Settings scrolled to `section` ("about"; a secondary window asks the main one for it). A secondary window has
    /// none of its own: it asks the main window.
    pub fn open_settings_at(section: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        if settings::handed_to_main(window, cx, section) {
            return;
        }
        settings::open_at(window, cx, section);
    }

    /// "Properties" on an item: Windows' own dialog, which runs beside the window.
    pub(crate) fn show_properties(path: String, cx: &mut App) {
        let Some(main) = cx
            .try_global::<core_bridge::Core>()
            .and_then(|core| core.app.window(MAIN))
        else {
            return;
        };
        let shown = core_bridge::run(glint_core::shell::show_properties(main, path));
        cx.spawn(async move |_| {
            if let Ok(Err(error)) = shown.await {
                glint_core::crash::note(format_args!("couldn't show the properties: {error}"));
            }
        })
        .detach();
    }

    /// Opening more than ten files at once asks first: "Open N files?" with Open N and Cancel. The lists emit this only
    /// above ten, so it always asks.
    pub(super) fn open_many(paths: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        let count = paths.len();
        dialogs::confirm(
            window,
            cx,
            t!("Open files"),
            t!("Open {count} files?", count = count),
            t!("Open {count}", count = count),
            false,
            move |_, cx| {
                Self::explorer(cx, |e, cx| {
                    // Files are opened by their paths as text.
                    for path in &paths {
                        e.open_file(&into_text(path.as_path()), None, cx).detach();
                    }
                });
            },
        );
    }
}

/// The explorer's name for the archive format a menu offers.
fn compress_format(format: menus::CompressFormat) -> explorer::CompressFormat {
    match format {
        menus::CompressFormat::Zip => explorer::CompressFormat::Zip,
        menus::CompressFormat::SevenZ => explorer::CompressFormat::SevenZ,
        menus::CompressFormat::TarZst => explorer::CompressFormat::TarZst,
    }
}

/// The explorer's name for the cloud pinning a menu offers.
fn pin_state(state: menus::CloudPin) -> explorer::PinState {
    match state {
        menus::CloudPin::Keep => explorer::PinState::Keep,
        menus::CloudPin::Free => explorer::PinState::Free,
        menus::CloudPin::Auto => explorer::PinState::Auto,
    }
}

/// The title and reason of the notice for an Unblock, `failed` being the files it couldn't take the mark off and
/// why; `None` when there were none. The reason is the first failure's.
pub(super) fn unblock_failure(failed: &[(&str, String)]) -> Option<(SharedString, String)> {
    let (path, reason) = failed.first()?;
    let title = match failed.len() {
        1 => t!("Couldn't unblock “{name}”", name = base_name(path)),
        n => t!("Couldn't unblock {n}", n = plural(n, "file")),
    };
    Some((title, reason.clone()))
}

/// Folder sizes: stopped while they are being worked out, started otherwise.
fn toggle_sizes(e: &mut Explorer, cx: &mut Context<Explorer>) {
    if e.is_sizing() {
        e.stop_sizes();
    } else {
        e.calc_sizes(cx);
    }
}
