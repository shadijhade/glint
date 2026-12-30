//! How the host opens each kind of menu: for the items, a folder's background, a folder and the windows.

use super::windows::own_run;
use super::{Awaited, FolderHead, LOOK_FIRST, MenuHost, Shown, Waiting, editor_name, folder_entry};
use super::{Connection, FolderCtx, FolderView, ItemCtx, SidebarSeat, folder_menu, on_disk, shell_menu_fits};
use super::{custom, folder};
use crate::components::disk_usage;
use crate::components::preview::Cover;
use crate::components::this_pc::is_ejectable;
use crate::core_bridge::{self, main_window};
use crate::explorer::{drive_name, same_item, try_explorer};
use crate::kit::prelude::*;
use crate::{aware, persistence, plugins, state, t};
use glint_core::shellmenu::Subject;
use glint_model::aware::Kind;
use glint_model::entries::FileEntry;
use glint_model::location::Location;
use std::path::Path;

impl MenuHost {
    /// Where a menu asked for with no point goes: the middle of the window, a third of the way down.
    // The file list and grid pass the focused row's place as `at` for the keyboard's menu; this fallback is for
    // a window with no list.
    fn anchor(at: Option<Point<Pixels>>, window: &Window) -> Point<Pixels> {
        at.unwrap_or_else(|| {
            let size = window.viewport_size();
            point(size.width * 0.5, size.height / 3.)
        })
    }

    /// Whether a right-click asks for Windows' own menu: with Shift held, as in File Explorer, or without it once
    /// that was chosen in Settings (`RightClickSettings::windows_first`), and Shift then asks for Glint's.
    fn wants_windows_menu(shift: bool, cx: &App) -> bool {
        shift != state::settings(cx).right_click.windows_first
    }

    /// The right-click on a row or on the empty part of the list or grid, or the menu key or Shift+F10 (from
    /// `FileListEvent::ContextMenu`; the grid passes its tile and position).
    ///
    /// `target` is the item pressed (selected already) or the one the keyboard is on; `at` is the pointer, or None
    /// for the keyboard. What is selected gets its menu (the item pressed alone when it isn't part of the
    /// selection); with nothing selected the folder's own menu shows. `shift` is Shift+right-click: Windows' own
    /// menu at once, as in File Explorer, when it has these items or this folder ([`Self::wants_windows_menu`]).
    pub fn open_list_menu(
        &mut self,
        pane: usize,
        target: Option<&Path>,
        at: Option<Point<Pixels>>,
        shift: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let at = Self::anchor(at, window);
        let chosen = Self::chosen(pane, target, cx);
        if chosen.is_empty() {
            return self.open_background_menu(pane, Some(at), shift, window, cx);
        }
        // Windows' own menu at once.
        if Self::wants_windows_menu(shift, cx) && shell_menu_fits(&chosen) {
            let items = Subject::chosen(chosen.iter().map(|e| e.path.clone()).collect());
            return self.show_windows_menu(items, at, window, cx);
        }
        // What the menu says from what is found out and isn't known yet is asked for at once ([`Self::look`]),
        // and the menu waits up to [`LOOK_FIRST`] for it. It opens the moment every item's answers are in, or when
        // the run that looks for them has ended. What is suggested is decided once, when the menu opens. A
        // selection bigger than [`aware::MOST_TO_LOOK_AT`] isn't probed, so its menu opens at once.
        let aware = aware::try_shared(cx).filter(|_| chosen.len() <= aware::MOST_TO_LOOK_AT);
        if let Some(aware) = &aware {
            aware.update(cx, |aware, cx| Self::look(aware, &chosen, cx));
        }
        self.open_once_known(pane, Awaited::Items(chosen), at, aware.as_ref(), window, cx);
    }

    /// Opens the menu of `what` once all is known that it says, at once if it is already, and after [`LOOK_FIRST`]
    /// without the rest. `aware` finds out about it, when it was asked.
    fn open_once_known(
        &mut self,
        pane: usize,
        what: Awaited,
        at: Point<Pixels>,
        aware: Option<&Entity<aware::Aware>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.opening = self.opening.wrapping_add(1);
        let turn = self.opening;
        let wake = aware.map(|aware| {
            cx.subscribe_in(aware, window, move |this, _, _: &aware::Answered, window, cx| {
                this.open_if_known(turn, window, cx);
            })
        });
        self.waiting = Some(Waiting {
            turn,
            pane,
            looks_around: self.look_around(pane, &what, window, cx),
            what,
            at,
            wake,
        });
        self.open_if_known(turn, window, cx);
        if self.waiting.is_none() {
            return;
        }
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(LOOK_FIRST).await;
            this.update_in(cx, |this, window, cx| this.open_waiting(turn, window, cx))
                .ok();
        })
        .detach();
    }

    /// Looks at what lies around what a menu is for, when a plugin's command asks for that. Says whether it does.
    fn look_around(&mut self, pane: usize, what: &Awaited, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.data.around.clear();
        let folder = |place: &Location| {
            (place.is_folder_path() && !place.is_on_device()).then(|| custom::folder(place.to_path_buf()))
        };
        let items = match what {
            Awaited::Items(chosen) => chosen.iter().all(on_disk).then(|| custom::items(chosen)),
            Awaited::Folder(_) => try_explorer(cx).and_then(|e| folder(&e.read(cx).pane_tab(pane)?.location)),
            Awaited::Place(place, _) => folder(place),
        };
        let looks = items.and_then(|items| plugins::look_around(&self.data.plugins, || items, cx));
        let Some(looks) = looks else {
            return false;
        };
        let turn = self.opening;
        cx.spawn_in(window, async move |this, cx| {
            let around = looks.await;
            this.update_in(cx, |this, window, cx| {
                // The rows of a menu that is open never move.
                if let Some(waiting) = this.waiting.as_mut().filter(|waiting| waiting.turn == turn) {
                    waiting.looks_around = false;
                    this.data.around = around;
                    this.open_if_known(turn, window, cx);
                }
            })
            .ok();
        })
        .detach();
        true
    }

    /// Asks at once about what a menu for `entries` says: everything about one item, and only whether Windows
    /// marked each of several as downloaded (for Unblock).
    fn look(aware: &mut aware::Aware, entries: &[FileEntry], cx: &mut Context<aware::Aware>) {
        if entries.len() == 1 {
            aware.look_now(entries, cx);
        } else {
            aware.look_now_for(entries, Kind::Origin, cx);
        }
    }

    /// Whether what [`Self::look`] asks about `entries` has come in, or can't.
    fn answered(aware: &Entity<aware::Aware>, entries: &[FileEntry], cx: &App) -> bool {
        let aware = aware.read(cx);
        match entries {
            [entry] => aware.answered(entry),
            _ => entries.iter().all(|entry| aware.answered_about(entry, Kind::Origin)),
        }
    }

    /// Something was found out: the menu that waits opens if there is nothing left that it waits for.
    fn open_if_known(&mut self, turn: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(waiting) = self.waiting.as_ref().filter(|waiting| waiting.turn == turn) else {
            return;
        };
        let entries = match &waiting.what {
            Awaited::Items(chosen) => Some(chosen.as_slice()),
            Awaited::Folder(folder) => folder.as_ref().map(std::slice::from_ref),
            Awaited::Place(..) => None,
        };
        let is_answered = waiting.wake.is_none()
            || aware::try_shared(cx)
                .zip(entries)
                .is_some_and(|(aware, entries)| Self::answered(&aware, entries, cx));
        if is_answered && !waiting.looks_around {
            self.open_waiting(turn, window, cx);
        }
    }

    /// The menu that waited is shown, unless another was asked for (or this one closed) since.
    fn open_waiting(&mut self, turn: u64, window: &mut Window, cx: &mut Context<Self>) {
        if self.opening != turn {
            return;
        }
        let Some(Waiting { pane, what, at, .. }) = self.waiting.take() else {
            return;
        };
        match what {
            Awaited::Items(chosen) => self.open_items(pane, chosen, at, window, cx),
            Awaited::Folder(folder) => self.show_background(pane, at, folder, window, cx),
            Awaited::Place(folder, seat) => self.show_place(pane, &folder, seat, at, window, cx),
        }
    }

    /// Shows the item menu for `chosen` (never empty) at `at`.
    fn open_items(
        &mut self,
        pane: usize,
        chosen: Vec<FileEntry>,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut ctx = self.item_ctx(pane, cx);
        // Tags are read by the path as text, so an item whose path isn't Unicode has none.
        ctx.data.read_tags(cx, chosen.iter().filter_map(|e| e.path.to_str()));
        let nodes = Self::item_nodes(&chosen, &mut ctx, cx);
        let label = t!("Item menu");
        self.show(
            Shown {
                nodes,
                at,
                pane,
                label,
                targets: chosen,
                folder: None,
            },
            window,
            cx,
        );
    }

    /// The item menu for `entries` as they are, at `at`: items the tab's rows don't hold, such as the disk usage
    /// map's items deeper than its folder. With none, the folder's own menu.
    pub fn open_entries_menu(
        &mut self,
        pane: usize,
        entries: Vec<FileEntry>,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if entries.is_empty() {
            return self.open_background_menu(pane, Some(at), false, window, cx);
        }
        self.open_once_known(pane, Awaited::Items(entries), at, None, window, cx);
    }

    /// The folder's own menu: right-click on the empty part of the list, the grid, or a folder with nothing
    /// selected for the keyboard. With `shift` it is Windows' own for the folder's empty space
    /// ([`Self::wants_windows_menu`]).
    ///
    /// For a real folder on a drive, its date is read off the UI thread first
    /// ([`crate::explorer::Explorer::folder_date`]): with it, the folder's own menu and its row in the parent's list
    /// share what Aware finds out until the folder changes. Then what isn't known about it yet (its size, what a build
    /// left in it) is asked for at once, and the menu waits for it as the item menus do (`LOOK_FIRST`, the read
    /// included), so that its Suggested rows can offer "Clean up…" in a project folder; what comes in later, the date
    /// too, still goes into its head.
    pub fn open_background_menu(
        &mut self,
        pane: usize,
        at: Option<Point<Pixels>>,
        shift: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let at = Self::anchor(at, window);
        let space = || folder::space_shown(try_explorer(cx)?.read(cx).pane_tab(pane)?);
        if let Some(space) = Self::wants_windows_menu(shift, cx).then(space).flatten() {
            return self.show_windows_menu(space, at, window, cx);
        }
        let dates = aware::try_shared(cx)
            .zip(try_explorer(cx))
            .zip(Self::folder_shown(pane, cx));
        let aware = dates.as_ref().map(|((aware, _), _)| aware);
        self.open_once_known(pane, Awaited::Folder(None), at, aware, window, cx);
        let Some(((_, explorer), path)) = dates else {
            return;
        };
        let turn = self.opening;
        let date = explorer.read(cx).folder_date(&path);
        cx.spawn_in(window, async move |this, cx| {
            let folder = folder_entry(&path, date.await);
            this.update_in(cx, |this, window, cx| this.dated(turn, folder, window, cx))
                .ok();
        })
        .detach();
    }

    /// The open folder's date was read ([`Self::open_background_menu`]): what isn't known about the folder is
    /// asked for at once. The menu that waits for it opens when that is known, at once if nothing is left to ask;
    /// a menu that opened before the date came in follows what is found out from now on.
    fn dated(&mut self, turn: u64, folder: FileEntry, window: &mut Window, cx: &mut Context<Self>) {
        let Some(aware) = aware::try_shared(cx) else { return };
        if let Some(waiting) = self.waiting.as_mut().filter(|waiting| waiting.turn == turn) {
            aware.update(cx, |aware, cx| aware.look_now(std::slice::from_ref(&folder), cx));
            waiting.what = Awaited::Folder(Some(folder));
            self.open_if_known(turn, window, cx);
            return;
        }
        let Some(head) = self
            .open
            .as_mut()
            .and_then(|open| open.folder.as_mut())
            .filter(|head| head.entry.is_none() && same_item(Path::new(&head.path), &folder.path))
        else {
            return;
        };
        aware.update(cx, |aware, cx| aware.look_now(std::slice::from_ref(&folder), cx));
        head.entry = Some(folder);
        self.follow_answers(cx);
    }

    /// The folder `pane` shows, when Aware can find out about it; None when it isn't a plain folder on a drive
    /// (search results, an archive, a phone's folder, a folder with no access, the Recycle Bin, This PC).
    fn folder_shown(pane: usize, cx: &App) -> Option<String> {
        let explorer = try_explorer(cx)?;
        let ex = explorer.read(cx);
        let tab = ex.pane_tab(pane)?;
        let plain =
            tab.find.is_none() && tab.archive().is_none() && tab.no_access().is_none() && !tab.location.is_on_device();
        // Aware and the menus name the folder as text.
        (plain && !tab.is_recycle_bin() && tab.location.is_folder_path()).then(|| tab.location.text().into_owned())
    }

    /// Shows the folder's own menu at `at`, with what is known about the folder now. `dated` is the open folder as
    /// Aware keeps what it finds out about it, once its date has been read.
    fn show_background(
        &mut self,
        pane: usize,
        at: Point<Pixels>,
        dated: Option<FileEntry>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(explorer) = try_explorer(cx) else { return };
        let (folder, view, title, rows) = {
            let ex = explorer.read(cx);
            let settings = state::settings(cx);
            let Some(tab) = ex.pane_tab(pane) else { return };
            let restore_shown = (tab.is_recycle_bin() && !tab.rows.is_empty()).then(|| {
                let label = restore_label(tab.rows.len(), tab.entries().len());
                (label, tab.rows.iter().map(|e| e.path.clone()).collect())
            });
            let look = folder::Look {
                view: tab.view,
                sort: tab.sort,
                media_sorts: tab.rows.media_sorts(),
                folders_at: tab.place_of_folders(),
                group: tab.group,
                hidden: settings.show_hidden,
                preview: settings.preview.show_preview_pane,
                on_disk: tab.says_on_disk(settings),
                tile: tab.tile_size(settings),
            };
            let folder = tab.location.clone();
            // The title names the folder by its text.
            let title = Self::folder_title(&folder.text(), cx);
            (
                folder,
                FolderView {
                    find: tab.find.is_some(),
                    archive: tab.archive().cloned(),
                    no_access: tab.no_access().copied(),
                    from_index: tab.listing.as_ref().is_some_and(|l| l.from_index),
                    tab: Some(tab.id),
                    restore_shown,
                    can_reselect: folder::can_reselect(tab, cx),
                    look,
                },
                title,
                tab.rows.len(),
            )
        };
        let mut ctx = self.folder_ctx(&folder, cx);
        ctx.view = Some(view);
        let nodes = Self::fitted(folder_menu(&folder, true, &ctx), false, cx);
        // The tab may have gone to another folder while the menu waited.
        let follow = Self::folder_shown(pane, cx).map(|path| FolderHead {
            entry: dated.filter(|entry| same_item(&entry.path, Path::new(&path))),
            path,
            title: title.clone(),
            items: Some(rows),
        });
        let probed = follow
            .as_ref()
            .and_then(|head| head.entry.as_ref())
            .and_then(|entry| aware::try_shared(cx)?.read(cx).probed(entry).cloned());
        let nodes = Self::folder_nodes(nodes, &folder, title, Some(rows), probed.as_ref(), cx);
        let label = t!("Folder menu");
        self.show(
            Shown {
                nodes,
                at,
                pane,
                label,
                targets: Vec::new(),
                folder: follow,
            },
            window,
            cx,
        );
    }

    /// The menu of a folder that isn't the one shown: a tile of This PC, a folder of a path.
    pub fn open_folder_menu(
        &mut self,
        folder: &Location,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_sidebar_menu(folder, SidebarSeat::default(), at, window, cx);
    }

    /// The menu of a place or a folder in the sidebar. `seat` is where it is there.
    pub fn open_sidebar_menu(
        &mut self,
        folder: &Location,
        seat: SidebarSeat,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let pane = try_explorer(cx).map_or(0, |e| e.read(cx).active_pane());
        self.open_once_known(pane, Awaited::Place(folder.clone(), seat), at, None, window, cx);
    }

    /// Shows the menu of `folder`, which isn't the one that `pane` shows, at `at`.
    fn show_place(
        &mut self,
        pane: usize,
        folder: &Location,
        seat: SidebarSeat,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut ctx = self.folder_ctx(folder, cx);
        ctx.seat = seat;
        let nodes = Self::fitted(folder_menu(folder, false, &ctx), false, cx);
        // The title names the folder by its text.
        let title = Self::folder_title(&folder.text(), cx);
        let nodes = Self::folder_nodes(nodes, folder, title, None, None, cx);
        let label = t!("Folder menu");
        self.show(
            Shown {
                nodes,
                at,
                pane,
                label,
                targets: Vec::new(),
                folder: None,
            },
            window,
            cx,
        );
    }

    /// Windows' own menu alone for `subject` at `at` in the window: File Explorer's "Show more options", for
    /// Shift+right-click and for the row found by typing. The shell draws and runs it, on the UI thread's message loop,
    /// outside every GPUI callback; what is Glint's own of it (`own_run`) comes back and runs here.
    pub fn show_windows_menu(
        &mut self,
        subject: Subject,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close(cx);
        #[cfg(any(test, feature = "test-support"))]
        self.shell_calls.borrow_mut().push((subject.clone(), at));
        // Headless tests can't show the shell's menu.
        if cfg!(any(test, feature = "test-support")) {
            return;
        }
        let Some(main) = main_window(cx) else {
            window.push_notification(
                Notification::error(t!("Windows didn't answer")).title(t!("Couldn't show Windows' menu")),
                cx,
            );
            return;
        };
        let focus = window.focused(cx);
        let (x, y) = (f64::from(f32::from(at.x)), f64::from(f32::from(at.y)));
        let pane = try_explorer(cx).map_or(0, |e| e.read(cx).active_pane());
        let cover = Cover::new(cx);
        cx.spawn_in(window, async move |this, cx| {
            let chosen = core_bridge::call(glint_core::shellmenu::shell_menu(main, subject.clone(), x, y)).await;
            drop(cover);
            let ran = match chosen {
                Ok(None) => return,
                Ok(Some(chosen)) => match own_run(chosen.choice.clone(), &subject) {
                    None => chosen.ran().await,
                    Some(own) => {
                        this.update_in(cx, |this, window, cx| {
                            if let Some(focus) = &focus {
                                focus.focus(window, cx);
                            }
                            this.run(own, pane, at, window, cx);
                        })
                        .ok();
                        return;
                    }
                },
                Err(reason) => Err(reason),
            };
            if let Err(reason) = ran {
                cx.update(|window, cx| {
                    window.push_notification(
                        Notification::error(reason.to_string()).title(t!("Couldn't show Windows' menu")),
                        cx,
                    );
                })
                .ok();
            }
        })
        .detach();
    }

    /// The items to act on: what is selected in `pane`, in the order shown, or the item named when it isn't part of the
    /// selection.
    fn chosen(pane: usize, target: Option<&Path>, cx: &App) -> Vec<FileEntry> {
        let Some(explorer) = try_explorer(cx) else {
            return Vec::new();
        };
        let ex = explorer.read(cx);
        let Some(tab) = ex.pane_tab(pane) else {
            return Vec::new();
        };
        let mut chosen: Vec<FileEntry> = if tab.selection.is_empty() {
            Vec::new()
        } else {
            tab.rows.chosen(&tab.selection).into_iter().cloned().collect()
        };
        if let Some(path) = target
            && !chosen.iter().any(|e| e.path == path)
        {
            chosen = tab.rows.iter().find(|e| e.path == path).cloned().into_iter().collect();
        }
        chosen
    }

    /// The facts about `pane` that decide the item menu's items.
    pub(super) fn item_ctx(&self, pane: usize, cx: &App) -> ItemCtx {
        let mut ctx = ItemCtx {
            pane,
            data: self.data.clone(),
            ..ItemCtx::default()
        };
        ctx.editor_path = state::editor(cx).unwrap_or_default();
        ctx.editor_name = editor_name(&ctx.editor_path);
        ctx.data.read_quick(cx);
        if let Some(app) = persistence::app(cx) {
            ctx.pinned = app.pins().cloned().collect();
        }
        let Some(explorer) = try_explorer(cx) else { return ctx };
        let ex = explorer.read(cx);
        if let Some(tab) = ex.pane_tab(pane) {
            // The menus name the folder as text.
            ctx.folder = tab.location.text().into_owned();
            ctx.find = tab.find.is_some();
            ctx.archive = tab.archive().cloned();
            ctx.adds_files = ex.adds_to_archive(&tab.location.to_path_buf());
        }
        ctx.archives = state::settings(cx).archives;
        ctx.split = ex.is_split();
        ctx.tiles = !ex.is_dual();
        if ctx.split {
            const MOST_TO_PAIR: usize = 64;
            let other = ex.other_pane(ex.active_pane());
            ctx.reads_first = other.is_some_and(|other| ex.reads_before(pane, other));
            if let Some(tab) = other.and_then(|other| ex.pane_tab(other)) {
                if tab.ready
                    && tab.location.is_folder_path()
                    && tab.find.is_none()
                    && ex.takes_files(&tab.location.to_path_buf())
                    && tab.no_access().is_none()
                {
                    ctx.other_folder = Some(ex.tab_name(&tab.location));
                }
                // The menu asks only whether exactly one file is chosen there (to compare with): two say "more than
                // one" as well as all of them do, and a selection of more than a few dozen is never that one file (the
                // dock's own limit for a pair). A big selection there was gone through, and copied whole, at every
                // key press here.
                if tab.selection.len() <= MOST_TO_PAIR {
                    ctx.other_selected = tab
                        .rows
                        .chosen(&tab.selection)
                        .into_iter()
                        .filter(|e| !e.dir && on_disk(e))
                        .take(2)
                        .cloned()
                        .collect();
                }
                if tab.archive().is_none() {
                    // The menus name the other pane's folder as text.
                    ctx.other_listing = tab
                        .shared_entries()
                        .map(|entries| (tab.location.text().into_owned(), entries));
                }
            }
        }
        ctx
    }

    /// The facts about `folder` that decide the folder menu's items (not its view, which only a pane has).
    fn folder_ctx(&self, folder: &Location, cx: &App) -> FolderCtx {
        let mut ctx = FolderCtx {
            data: self.data.clone(),
            ..FolderCtx::default()
        };
        ctx.files_on_clipboard = aware::try_shared(cx)
            .is_some_and(|aware| matches!(aware.read(cx).clip(), glint_model::aware::Clip::Files { .. }));
        ctx.beside = try_explorer(cx).map(|e| e.read(cx).active_pane());
        // What Undo would take back and Redo do again: their rows say it.
        if let Some(explorer) = try_explorer(cx).map(|e| e.read(cx)) {
            ctx.adds_files = explorer.adds_to_archive(&folder.to_path_buf());
            ctx.data.undo = explorer.next_undo().map(|(_, what)| what.clone());
            ctx.data.redo = explorer.next_redo().cloned();
            let mut drives = explorer.drives().iter().filter(|drive| is_ejectable(drive.kind));
            let drive = drives.find(|drive| Location::parse(&drive.path).same(folder));
            ctx.eject = drive.map(|drive| drive_name(drive).into());
            let shown = explorer.active_tab().filter(|tab| tab.location.same(folder));
            ctx.mapped = shown.is_some_and(|tab| disk_usage::visible(cx, tab.id));
        }
        ctx.data.read_quick(cx);
        if let Some(app) = persistence::app(cx) {
            ctx.pinned = app.pins().cloned().collect();
            // The top of a Windows share's connection (its own path) can be edited and removed.
            ctx.remote = app
                .remotes
                .iter()
                // A connection keeps its share's path as text.
                .find(|r| glint_model::paths::same_path(&r.endpoint, &folder.text()))
                .map(|r| Connection {
                    id: r.id.clone(),
                    name: r.name.clone(),
                });
        }
        ctx
    }
}

/// The folder menu's row that restores the Recycle Bin's items: all of them, or the `shown` ones a search or filter
/// leaves of `all`.
pub(super) fn restore_label(shown: usize, all: usize) -> SharedString {
    if shown == all {
        t!("Restore all items")
    } else {
        t!(
            "Restore the {items} shown",
            items = glint_model::format::plural(shown, "item")
        )
    }
}
