//! The item, background and folder menus, and Windows' own menu.
//!
//! # How the menus are made
//!
//! - [`Node`], [`Entry`] in [`spec`]: a menu's items, as data.
//! - [`visible_items`]: what a menu shows once the hidden items are gone.
//! - [`MenuView`] ([`view`]), shown by [`MenuHost`]: the popover and its keys.
//! - [`OpenMenu`] ([`open`]): a `MenuView` that a bar or the list's header shows itself.
//! - [`item_menu`] ([`item`]): the menu of items, and of items in the Recycle Bin.
//! - [`folder_menu`] ([`folder`]): a folder's menu.
//! - `folder::new_items`, [`item::open_in_menu`]: the New and Open in submenus.
//! - [`MenuHost::open_list_menu`], [`MenuHost::open_background_menu`], [`MenuHost::open_folder_menu`]: opening a menu
//!   for a row, the empty part, or a place.
//! - [`MenuHost::show_windows_menu`], [`shell_menu_fits`]: Windows' own menu.
//!
//! A menu is data first ([`spec`]): `item_menu` and `folder_menu` read the items and the facts about their pane and
//! return a list, and the tests read that list. [`MenuHost`] reads the explorer and the saved state to fill in the
//! facts, shows the list in a [`MenuView`] at a point in the window (an anchored, deferred layer that closes on Escape,
//! a press outside, or a choice), and runs what is chosen.
//!
//! # What choosing an item does
//!
//! - File operations are dispatched as workspace actions (Copy, Cut, Paste, Delete, Rename, Undo,
//!   Properties, Copy path, Quick Look, Open, New folder, Select all, Refresh) to what had the keyboard when the
//!   menu opened, so the workspace's own handlers do them, with their undo and confirmations. The key a menu
//!   shows beside an item is the one `actions::BINDINGS` gives that action.
//! - Navigation is done here, with the explorer: Open, Open in new tab(s), Open in the other pane, Get
//!   access, Refresh on This PC, and Pin. So are a few shell calls with nothing more to them: Copy path, Open in
//!   Terminal, Open with…, Run as administrator, Properties of a folder, Open in an editor, Open in File Explorer.
//! - "Show more options" (and Shift+right-click) shows Windows' own menu through
//!   `glint_core::shellmenu::shell_menu`, posted to the UI thread's message window by `core_bridge::run`, never
//!   inside a GPUI callback. Rename and Delete come back from it and run as Glint's own, with Undo.
//! - Everything whose part isn't built (share, compress, inspect, tags, the dialogs of the tools)
//!   is a [`MenuEvent`] naming what was chosen and for which paths. [`MenuHost`] emits it.
//!
//! # Wiring
//!
//! 1. Make the host once per window, keep it, and draw it as the last child of the window's root so the
//!    menu is above everything: `let menus = cx.new(MenuHost::new);` ... `.child(self.menus.clone())`.
//! 2. Subscribe to it for [`MenuEvent`]s and hand each to its part.
//! 3. Call it from the views' events:
//!    - `FileListEvent::ContextMenu { target, at, shift }` -> `menus.update(cx, |m, cx| m.open_list_menu(pane, target.as_deref(), at, shift, window, cx))`.
//!      `None` for `at` puts the menu at the middle of the window (the list passes the focused row's bottom edge
//!      for the keyboard, see [`MenuHost::anchor`]).
//!    - `FileGridEvent::ContextMenu { path, position, shift }` -> `open_list_menu(pane, Some(&path), Some(position), shift, ..)`.
//!    - `FileGridEvent::BackgroundContextMenu { position }` -> `open_background_menu(pane, Some(position), ..)`.
//!    - `ThisPcEvent::ContextMenu { path, position }` -> `open_folder_menu(&path, position, ..)`.
//!    - The sidebar has a menu of its own (`components/sidebar/menu.rs`) with the places' items; the shared one is
//!      `open_folder_menu`, once `SidebarEvent` can ask for it.
//!
//! What Undo would take back is read from the explorer (`next_undo`) each time a folder menu opens.

mod data;
mod event;
pub mod filter;
mod folder;
pub mod head;
mod item;
pub(crate) mod kinds;
mod open;
pub mod quick;
pub mod send_to;
mod spec;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_content;
#[cfg(test)]
mod tests_flyout;
#[cfg(test)]
mod tests_head;
#[cfg(test)]
mod tests_host;
#[cfg(test)]
mod tests_keys;
#[cfg(test)]
mod tests_quick;
#[cfg(test)]
mod tests_send_to;
#[cfg(test)]
mod tests_view;
mod view;

pub use data::{MenuData, Sources};
pub use event::{CloudPin, CompressFormat, MenuEvent};
pub use folder::{Connection, FolderCtx, FolderView, folder_menu};
pub use item::{ItemCtx, item_menu, shell_menu_fits};
pub use kinds::on_disk;
pub use open::OpenMenu;
pub use spec::{Command, Entry, Head, Node, Run, Task, Tone, key_text, visible_items};
pub use view::{MenuView, MenuViewEvent};

use crate::core_bridge::{self, main_window};
use crate::explorer::{Explorer, NavOptions, same_item, try_explorer};
use crate::kit::prelude::*;
use crate::notices::report;
use crate::{aware, i18n, persistence, state, t};
use glint_model::aware::{Kind, Probed};
use glint_model::entries::FileEntry;
use glint_model::paths::{base_name, into_text, is_folder_path};
use gpui_kit::{Anchor, anchored, deferred};
use open::give_back;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// How long the lists read from glint-core are reused: a menu opened sooner doesn't read them again.
const FRESH_FOR: Duration = Duration::from_secs(10);
/// How long an item menu waits for what is still being found out about its items (who has a file open, where it
/// came from, who signed it), so that what it suggests is there from its first frame and never moves. That is two
/// or three frames, which nobody sees, and a menu whose items are already known doesn't wait at all.
const LOOK_FIRST: Duration = Duration::from_millis(40);

/// How near the window's edge a menu comes: the transparent ring that keeps it from touching the edge.
const EDGE: f32 = 8.;

/// A call that would have shown Windows' own menu: the paths and the point (tests).
#[cfg(test)]
pub(crate) type ShellCall = (Vec<String>, Point<Pixels>);

/// A menu on screen: where it is, what it is made of, and what had the keyboard before it.
struct Open {
    view: Entity<MenuView>,
    /// The point it was asked for, in window coordinates.
    at: Point<Pixels>,
    /// The pane it is for, for Open in the other pane.
    pane: usize,
    /// What had the keyboard: the file list, so a chosen command is dispatched to it and the keys return to it.
    focus: Option<FocusHandle>,
    /// The items it is for (none for a folder's menu): the head follows what is found out about the one.
    targets: Vec<FileEntry>,
    /// The open folder's head, for the folder's own menu of the folder shown: it follows what is found out about
    /// the folder.
    folder: Option<FolderHead>,
    _subscription: Subscription,
    /// Hears Aware's answers while the menu is open.
    _aware: Option<Subscription>,
}

/// A menu ready to be shown.
struct Shown {
    nodes: Vec<Node>,
    at: Point<Pixels>,
    pane: usize,
    label: SharedString,
    targets: Vec<FileEntry>,
    folder: Option<FolderHead>,
}

/// What a waiting menu is for.
enum Awaited {
    /// The menu of these items.
    Items(Vec<FileEntry>),
    /// The folder's own menu: the folder that is open, once its date has been read.
    Folder(Option<FileEntry>),
}

impl Awaited {
    /// The items or the folder whose answers are waited for: none yet while the folder's date is being read.
    fn entries(&self) -> Option<&[FileEntry]> {
        match self {
            Awaited::Items(chosen) => Some(chosen),
            Awaited::Folder(folder) => folder.as_ref().map(std::slice::from_ref),
        }
    }
}

/// What the head of the folder's own menu follows while the menu is open.
struct FolderHead {
    /// The open folder's path.
    path: String,
    /// The open folder as Aware keeps what it finds out about it, once its date has been read.
    entry: Option<FileEntry>,
    title: SharedString,
    items: Option<usize>,
}

/// A menu asked for that waits up to [`LOOK_FIRST`] for what is being found out about its items or folder.
struct Waiting {
    /// Which asking it is: the menu opens only if no other was asked for since.
    turn: u64,
    pane: usize,
    what: Awaited,
    at: Point<Pixels>,
    /// Hears Aware's answers, so the menu opens the moment everything it waits for is known.
    _wake: Subscription,
}

/// The window's menu host, kept where the commands' island can ask it what it would suggest.
struct SharedHost(WeakEntity<MenuHost>);

impl Global for SharedHost {}

/// The window's menu host, once it has been made.
/// Whether a menu is on screen or about to be: what is under it (a row, a tile) opens no tooltip then.
pub fn showing(cx: &App) -> bool {
    host(cx).is_some_and(|host| host.read(cx).is_showing())
}

pub fn host(cx: &App) -> Option<Entity<MenuHost>> {
    cx.try_global::<SharedHost>().and_then(|shared| shared.0.upgrade())
}

/// The menu with its head first, and `extra` (Import marks… for a marks file) after the rows it leads with. The menu's
/// own rows are never moved or changed.
fn with_head(nodes: Vec<Node>, head: Head, extra: Vec<Node>) -> Vec<Node> {
    let mut dressed = Vec::with_capacity(nodes.len() + extra.len() + 2);
    dressed.push(Node::Head(head));
    let mut rest = nodes.into_iter().peekable();
    if matches!(rest.peek(), Some(Node::Strip(_))) {
        dressed.extend(rest.next());
    }
    // The rows the menu leads with come first; `extra` is under them.
    while rest
        .peek()
        .is_some_and(|node| !matches!(node, Node::Separator | Node::Heading(_)))
    {
        dressed.extend(rest.next());
    }
    let has_extra = !extra.is_empty();
    dressed.extend(extra);
    if has_extra && !matches!(rest.peek(), None | Some(Node::Heading(_) | Node::Separator)) {
        dressed.push(Node::Separator);
    }
    dressed.extend(rest);
    dressed
}

/// Shows the menus of the explorer window and runs what is chosen. One per window, drawn last in its root.
pub struct MenuHost {
    open: Option<Open>,
    data: MenuData,
    sources: Sources,
    read_at: Option<Instant>,
    /// Counts the menus asked for: one that waited a breath opens only if no other was asked for meanwhile.
    opening: u64,
    /// A menu was asked for and waits its breath ([`LOOK_FIRST`]): it is as good as open to what is under it.
    waiting: Option<Waiting>,
    /// Tests: stands in for Windows' own menu, which can't be shown headless.
    #[cfg(test)]
    pub(crate) shell_calls: std::rc::Rc<std::cell::RefCell<Vec<ShellCall>>>,
}

/// The folder at `path` as Aware keeps what it finds out about it: like its row in its parent's list, with no size
/// and the folder's date (`modified`, [`Explorer::folder_date`]), so the row and the folder's own menu share what is
/// found out. Another date is another folder to Aware: one that changed is asked about again.
fn folder_entry(path: &str, modified: i64) -> FileEntry {
    let name = base_name(path).to_string();
    FileEntry {
        lower: name.to_lowercase(),
        name,
        path: path.into(),
        dir: true,
        size: 0,
        modified,
        attrs: glint_model::entries::attr::DIRECTORY,
        ext_at: glint_model::entries::NO_EXT,
        origin: None,
    }
}

impl EventEmitter<MenuEvent> for MenuHost {}

impl MenuHost {
    /// A host that reads the editors and New kinds from glint-core.
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self::with_sources(Sources::core(), cx)
    }

    /// A host reading its lists from `sources` (tests give fakes).
    pub fn with_sources(sources: Sources, cx: &mut Context<Self>) -> Self {
        let mut host = MenuHost {
            open: None,
            data: MenuData::default(),
            sources,
            read_at: None,
            opening: 0,
            waiting: None,
            #[cfg(test)]
            shell_calls: std::rc::Rc::default(),
        };
        host.read_lists(true, cx);
        cx.set_global(SharedHost(cx.weak_entity()));
        host
    }

    /// What is known about the one item, if there is one and Aware has it.
    fn probed_of(chosen: &[FileEntry], cx: &App) -> Option<Probed> {
        let [entry] = chosen else { return None };
        aware::try_shared(cx)?.read(cx).probed(entry).cloned()
    }

    /// The chosen items Windows is known to have marked as downloaded from the internet. A selection of more than
    /// [`aware::MOST_TO_LOOK_AT`] items isn't probed, so for one that big no mark counts as known.
    fn blocked_of(chosen: &[FileEntry], cx: &App) -> Vec<PathBuf> {
        let Some(aware) = aware::try_shared(cx).filter(|_| chosen.len() <= aware::MOST_TO_LOOK_AT) else {
            return Vec::new();
        };
        let aware = aware.read(cx);
        chosen
            .iter()
            .filter(|entry| {
                aware
                    .probed(entry)
                    .and_then(|probed| probed.origin.as_ref())
                    .is_some_and(|origin| origin.blocked)
            })
            .map(|entry| entry.path.clone())
            .collect()
    }

    /// `nodes` with their head first, when the app has its Aware entity and the menu is more than a row or two; as
    /// they were otherwise.
    fn dressed(nodes: Vec<Node>, head: impl FnOnce() -> Head, extra: Vec<Node>, cx: &App) -> Vec<Node> {
        if aware::try_shared(cx).is_none() || nodes.len() < 4 {
            return nodes;
        }
        with_head(nodes, head(), extra)
    }

    /// What the head needs besides the items and the answers: the time, and what the one file's checksums say.
    fn extras(one: Option<&FileEntry>, cx: &App) -> head::Extras {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_millis());
        // What the one file's checksums say about the checksum on the clipboard.
        let checksum = one.and_then(|entry| {
            let aware = aware::try_shared(cx)?;
            let aware = aware.read(cx);
            glint_model::aware::verdict(aware.probed(entry)?.sums.as_ref()?, aware.copied()?)
        });
        head::Extras {
            now: i64::try_from(now).unwrap_or(i64::MAX),
            checksum,
        }
    }

    /// The item menu for `chosen`, dressed, and what they are.
    fn item_nodes(chosen: &[FileEntry], ctx: &mut ItemCtx, cx: &mut Context<Self>) -> Vec<Node> {
        // With one item on screen, what isn't known about it is asked for at once; what is, is used now.
        let probed = Self::probed_of(chosen, cx);
        if let (Some(aware), [entry]) = (aware::try_shared(cx), chosen) {
            aware.update(cx, |aware, cx| aware.look_now(std::slice::from_ref(entry), cx));
        }
        ctx.probed.clone_from(&probed);
        ctx.blocked = Self::blocked_of(chosen, cx);
        // A marks file on this PC's disks offers to bring its marks in.
        let movable = chosen.iter().all(kinds::on_disk);
        let extra: Vec<Node> = match (chosen, movable) {
            // Marks are read by the path as text, so a file whose path isn't Unicode isn't offered.
            ([only], true) if !only.dir => only
                .path
                .to_str()
                .and_then(|path| item::import_marks_row(path, &only.name))
                .into_iter()
                .collect(),
            _ => Vec::new(),
        };
        let nodes = item_menu(chosen, ctx);
        let one = match chosen {
            [only] => Some(only),
            _ => None,
        };
        let head = || head::head_of(chosen, probed.as_ref(), &Self::extras(one, cx));
        Self::dressed(nodes, head, extra, cx)
    }

    /// The folder's own menu, dressed: its name and how many items it shows in the head.
    fn folder_nodes(
        nodes: Vec<Node>,
        title: SharedString,
        items: Option<usize>,
        probed: Option<&Probed>,
        cx: &App,
    ) -> Vec<Node> {
        let head = || head::folder_head_with(title, items, probed);
        Self::dressed(nodes, head, Vec::new(), cx)
    }

    /// A folder's name as the tabs say it, in the language shown.
    fn folder_title(folder: &str, cx: &App) -> SharedString {
        try_explorer(cx)
            .map_or_else(|| base_name(folder).to_string(), |e| e.read(cx).tab_name(folder))
            .into()
    }

    /// The menu closed: what was being found out for it is no longer wanted.
    fn rest_aware(cx: &mut Context<Self>) {
        if let Some(aware) = aware::try_shared(cx) {
            aware.update(cx, aware::Aware::rest);
        }
    }

    /// Aware found out something: if the menu is for one item, its head says it (nothing else moves).
    fn follow_answers(&mut self, cx: &mut Context<Self>) {
        let Some(open) = &self.open else { return };
        if let Some(folder) = &open.folder {
            let probed = folder
                .entry
                .as_ref()
                .and_then(|entry| aware::try_shared(cx)?.read(cx).probed(entry).cloned());
            let head = head::folder_head_with(folder.title.clone(), folder.items, probed.as_ref());
            open.view.update(cx, |view, cx| view.set_head(head, cx));
            return;
        }
        let [entry] = open.targets.as_slice() else { return };
        let probed = Self::probed_of(&open.targets, cx);
        let head = head::head_of(&open.targets, probed.as_ref(), &Self::extras(Some(entry), cx));
        open.view.update(cx, |view, cx| view.set_head(head, cx));
    }

    /// Whether a menu is on screen.
    #[cfg(test)]
    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// Whether a menu is on screen or about to be (it waits a breath for what is being found out).
    pub fn is_showing(&self) -> bool {
        self.open.is_some() || self.waiting.is_some()
    }

    /// The menu on screen, for tests and screen-reader checks.
    #[cfg(test)]
    pub fn view(&self) -> Option<&Entity<MenuView>> {
        self.open.as_ref().map(|o| &o.view)
    }

    /// Closes the menu without choosing anything.
    pub fn close(&mut self, cx: &mut Context<Self>) {
        self.opening = self.opening.wrapping_add(1);
        self.waiting = None;
        if self.open.take().is_some() {
            Self::rest_aware(cx);
            cx.emit(MenuEvent::Closed);
            cx.notify();
        }
    }

    /// Reads the editors and New kinds in the background (at most every ten seconds unless `force`).
    fn read_lists(&mut self, force: bool, cx: &mut Context<Self>) {
        if !force && self.read_at.is_some_and(|at| at.elapsed() < FRESH_FOR) {
            return;
        }
        self.read_at = Some(Instant::now());
        let (openers, kinds) = ((self.sources.openers)(), (self.sources.new_kinds)());
        cx.spawn(async move |this, cx| {
            let openers = core_bridge::call(openers).await;
            let kinds = core_bridge::call(kinds).await;
            let _ = this.update(cx, |this, _| {
                // A read that failed leaves the list as it was.
                match openers {
                    Ok(list) => this.data.openers = list,
                    Err(error) => glint_core::crash::note(format_args!("couldn't read the apps for Open in: {error}")),
                }
                match kinds {
                    Ok(list) => this.data.new_kinds = list,
                    Err(error) => glint_core::crash::note(format_args!("couldn't read the kinds of New: {error}")),
                }
            });
        })
        .detach();
    }

    /// Where a menu asked for with no point goes: the middle of the window, a third of the way down.
    // The file list and grid pass the focused row's place as `at` for the keyboard's menu; this fallback is for
    // a window with no list.
    fn anchor(at: Option<Point<Pixels>>, window: &Window) -> Point<Pixels> {
        at.unwrap_or_else(|| {
            let size = window.viewport_size();
            point(size.width * 0.5, size.height / 3.)
        })
    }

    /// The right-click on a row or on the empty part of the list or grid, or the menu key or Shift+F10 (from
    /// `FileListEvent::ContextMenu`; the grid passes its tile and position).
    ///
    /// `target` is the item pressed (selected already) or the one the keyboard is on; `at` is the pointer, or None
    /// for the keyboard. What is selected gets its menu (the item pressed alone when it isn't part of the
    /// selection); with nothing selected the folder's own menu shows. `shift` is Shift+right-click: Windows' own
    /// menu at once, as in File Explorer, when it has these items.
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
            return self.open_background_menu(pane, Some(at), window, cx);
        }
        // Shift+right-click: Windows' own menu at once.
        if shift && shell_menu_fits(&chosen) {
            // Windows' own menu is asked for with the paths as text.
            let paths = chosen.iter().map(|e| into_text(e.path.clone())).collect();
            return self.show_windows_menu(paths, at, window, cx);
        }
        // What the menu says from what is found out and isn't known yet is asked for at once ([`Self::look`]),
        // and the menu waits up to [`LOOK_FIRST`] for it. It opens the moment every item's answers are in, or when
        // the run that looks for them has ended. What is suggested is decided once, when the menu opens. A
        // selection bigger than [`aware::MOST_TO_LOOK_AT`] isn't probed, so its menu opens at once.
        self.opening = self.opening.wrapping_add(1);
        self.waiting = None;
        if let Some(aware) = aware::try_shared(cx).filter(|_| chosen.len() <= aware::MOST_TO_LOOK_AT) {
            aware.update(cx, |aware, cx| Self::look(aware, &chosen, cx));
            if !Self::answered(&aware, &chosen, cx) {
                let turn = self.opening;
                let wake = cx.subscribe_in(&aware, window, move |this, aware, _: &aware::Answered, window, cx| {
                    this.wake(turn, aware, window, cx);
                });
                self.waiting = Some(Waiting {
                    turn,
                    pane,
                    what: Awaited::Items(chosen),
                    at,
                    _wake: wake,
                });
                cx.spawn_in(window, async move |this, cx| {
                    cx.background_executor().timer(LOOK_FIRST).await;
                    this.update_in(cx, |this, window, cx| this.open_waiting(turn, window, cx))
                        .ok();
                })
                .detach();
                return;
            }
        }
        self.open_items(pane, chosen, at, window, cx);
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

    /// Aware has kept answers or finished a run: the waiting menu opens if what it waits for is all known.
    fn wake(&mut self, turn: u64, aware: &Entity<aware::Aware>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(waiting) = self.waiting.as_ref().filter(|waiting| waiting.turn == turn) else {
            return;
        };
        if waiting
            .what
            .entries()
            .is_some_and(|entries| Self::answered(aware, entries, cx))
        {
            self.open_waiting(turn, window, cx);
        }
    }

    /// The menu that waited is shown, unless another was asked for (or this one closed) since.
    fn open_waiting(&mut self, turn: u64, window: &mut Window, cx: &mut Context<Self>) {
        if self.opening != turn {
            return;
        }
        match self.waiting.take() {
            Some(Waiting {
                pane,
                what: Awaited::Items(chosen),
                at,
                ..
            }) => {
                self.open_items(pane, chosen, at, window, cx);
            }
            Some(Waiting {
                pane,
                what: Awaited::Folder(folder),
                at,
                ..
            }) => self.show_background(pane, at, folder, window, cx),
            None => {}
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
            return self.open_background_menu(pane, Some(at), window, cx);
        }
        let mut ctx = self.item_ctx(pane, cx);
        // Tags are read by the path as text, so an item whose path isn't Unicode has none.
        ctx.data.read_tags(cx, entries.iter().filter_map(|e| e.path.to_str()));
        let nodes = Self::item_nodes(&entries, &mut ctx, cx);
        let label = t!("Item menu");
        self.show(
            Shown {
                nodes,
                at,
                pane,
                label,
                targets: entries,
                folder: None,
            },
            window,
            cx,
        );
    }

    /// The folder's own menu: right-click on the empty part of the list, the grid, or a folder with nothing
    /// selected for the keyboard.
    ///
    /// For a real folder on a drive, its date is read off the UI thread first ([`Explorer::folder_date`]): with
    /// it, the folder's own menu and its row in the parent's list share what Aware finds out until the folder
    /// changes. Then what isn't known about it yet (its size, what a build left in it) is asked for at once, and
    /// the menu waits for it as the item menus do ([`LOOK_FIRST`], the read included), so that its Suggested rows
    /// can offer "Clean up…" in a project folder; what comes in later, the date too, still goes into its head.
    pub fn open_background_menu(
        &mut self,
        pane: usize,
        at: Option<Point<Pixels>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let at = Self::anchor(at, window);
        self.opening = self.opening.wrapping_add(1);
        self.waiting = None;
        if let (Some(aware), Some(explorer), Some(path)) =
            (aware::try_shared(cx), try_explorer(cx), Self::folder_shown(pane, cx))
        {
            let turn = self.opening;
            let wake = cx.subscribe_in(&aware, window, move |this, aware, _: &aware::Answered, window, cx| {
                this.wake(turn, aware, window, cx);
            });
            self.waiting = Some(Waiting {
                turn,
                pane,
                what: Awaited::Folder(None),
                at,
                _wake: wake,
            });
            let date = explorer.read(cx).folder_date(&path);
            cx.spawn_in(window, async move |this, cx| {
                let folder = folder_entry(&path, date.await);
                this.update_in(cx, |this, window, cx| this.dated(turn, folder, window, cx))
                    .ok();
            })
            .detach();
            cx.spawn_in(window, async move |this, cx| {
                cx.background_executor().timer(LOOK_FIRST).await;
                this.update_in(cx, |this, window, cx| this.open_waiting(turn, window, cx))
                    .ok();
            })
            .detach();
            return;
        }
        self.show_background(pane, at, None, window, cx);
    }

    /// The open folder's date was read ([`Self::open_background_menu`]): what isn't known about the folder is
    /// asked for at once. The menu that waits for it opens when that is known, at once if nothing is left to ask;
    /// a menu that opened before the date came in follows what is found out from now on.
    fn dated(&mut self, turn: u64, folder: FileEntry, window: &mut Window, cx: &mut Context<Self>) {
        let Some(aware) = aware::try_shared(cx) else { return };
        if let Some(waiting) = self.waiting.as_mut().filter(|waiting| waiting.turn == turn) {
            aware.update(cx, |aware, cx| aware.look_now(std::slice::from_ref(&folder), cx));
            let answered = aware.read(cx).answered(&folder);
            waiting.what = Awaited::Folder(Some(folder));
            if answered {
                self.open_waiting(turn, window, cx);
            }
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
    /// (search results, an archive, a folder with no access, the Recycle Bin, This PC).
    fn folder_shown(pane: usize, cx: &App) -> Option<String> {
        let explorer = try_explorer(cx)?;
        let ex = explorer.read(cx);
        let tab = ex.pane_tab(pane)?;
        let plain = tab.find.is_none() && tab.archive().is_none() && tab.no_access().is_none();
        (plain && !tab.is_recycle_bin() && is_folder_path(&tab.path)).then(|| tab.path.clone())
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
                let label = if tab.rows.len() == tab.entries().len() {
                    t!("Restore all items")
                } else {
                    t!(
                        "Restore the {n} items shown",
                        n = glint_model::format::format_count(tab.rows.len())
                    )
                };
                (label, tab.rows.iter().map(|e| e.path.clone()).collect())
            });
            let look = folder::Look {
                view: tab.view,
                sort: tab.sort,
                group: settings.group_by,
                hidden: settings.show_hidden,
                preview: settings.preview.show_preview_pane,
                tile: settings.tile_size,
            };
            (
                tab.path.clone(),
                FolderView {
                    find: tab.find.is_some(),
                    archive: tab.archive().cloned(),
                    no_access: tab.no_access().copied(),
                    from_index: tab.listing.as_ref().is_some_and(|l| l.from_index),
                    tab: Some(tab.id),
                    restore_shown,
                    look,
                },
                Self::folder_title(&tab.path, cx),
                tab.rows.len(),
            )
        };
        let mut ctx = self.folder_ctx(&folder, cx);
        ctx.view = Some(view);
        let nodes = folder_menu(&folder, true, &ctx);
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
        let nodes = Self::folder_nodes(nodes, title, Some(rows), probed.as_ref(), cx);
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

    /// The menu of a folder that isn't the one shown: a tile of This PC, a place in the sidebar.
    pub fn open_folder_menu(&mut self, folder: &str, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let pane = try_explorer(cx).map_or(0, |e| e.read(cx).active_pane());
        let ctx = self.folder_ctx(folder, cx);
        let nodes = folder_menu(folder, false, &ctx);
        let nodes = Self::folder_nodes(nodes, Self::folder_title(folder, cx), None, None, cx);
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

    /// Windows' own menu for `paths` (all in one folder) at `at` in the window: File Explorer's "Show more
    /// options". The shell draws and runs it, on the UI thread's message loop, outside every GPUI callback;
    /// Rename and Delete come back and run as Glint's own commands.
    pub fn show_windows_menu(
        &mut self,
        paths: Vec<String>,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close(cx);
        #[cfg(test)]
        self.shell_calls.borrow_mut().push((paths.clone(), at));
        // Headless tests can't show the shell's menu.
        if cfg!(test) {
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
        let many = paths.len() > 1;
        cx.spawn_in(window, async move |_, cx| {
            let verb = core_bridge::run(glint_core::shellmenu::shell_menu(
                main,
                paths.into_iter().map(std::path::PathBuf::from).collect(),
                x,
                y,
            ))
            .await
            .and_then(|inner| inner.map_err(|e| e.to_string()));
            let _ = cx.update(|window, cx| match verb {
                // Rename and Delete are Glint's own, with Undo.
                Ok(verb) if verb == "rename" || verb == "delete" => {
                    if let Some(focus) = &focus {
                        focus.focus(window, cx);
                    }
                    let command = match (verb.as_str(), many) {
                        ("rename", true) => Command::BatchRename,
                        ("rename", false) => Command::Rename,
                        _ => Command::Delete,
                    };
                    window.dispatch_action(command.action(), cx);
                }
                Ok(_) => {}
                Err(reason) => {
                    window.push_notification(Notification::error(reason).title(t!("Couldn't show Windows' menu")), cx);
                }
            });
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
    fn item_ctx(&self, pane: usize, cx: &App) -> ItemCtx {
        let mut ctx = ItemCtx {
            pane,
            data: self.data.clone(),
            ..ItemCtx::default()
        };
        let settings = state::settings(cx);
        ctx.editor_path.clone_from(&settings.editor_path);
        ctx.editor_name = editor_name(&settings.editor_path);
        ctx.data.read_quick(cx);
        if let Some(app) = persistence::app(cx) {
            ctx.pinned.clone_from(&app.pinned);
        }
        let Some(explorer) = try_explorer(cx) else { return ctx };
        let ex = explorer.read(cx);
        if let Some(tab) = ex.pane_tab(pane) {
            ctx.folder.clone_from(&tab.path);
            ctx.find = tab.find.is_some();
            ctx.archive = tab.archive().cloned();
        }
        ctx.dual = ex.is_dual();
        if ctx.dual {
            const MOST_TO_PAIR: usize = 64;
            let other = ex
                .panes()
                .get(1usize.saturating_sub(ex.active_pane()).min(1))
                .filter(|_| ex.panes().len() > 1)
                .and_then(|p| ex.tab(p.active));
            if let Some(tab) = other {
                if tab.ready
                    && is_folder_path(&tab.path)
                    && tab.find.is_none()
                    && tab.archive().is_none()
                    && tab.no_access().is_none()
                {
                    ctx.other_folder = Some(ex.tab_name(&tab.path));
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
                        .filter(|e| !e.dir && kinds::on_disk(e))
                        .take(2)
                        .cloned()
                        .collect();
                }
                if tab.archive().is_none() {
                    ctx.other_listing = tab.shared_entries().map(|entries| (tab.path.clone(), entries));
                }
            }
        }
        ctx
    }

    /// The facts about `folder` that decide the folder menu's items (not its view, which only a pane has).
    fn folder_ctx(&self, folder: &str, cx: &App) -> FolderCtx {
        let mut ctx = FolderCtx {
            data: self.data.clone(),
            ..FolderCtx::default()
        };
        ctx.files_on_clipboard = aware::try_shared(cx)
            .is_some_and(|aware| matches!(aware.read(cx).clip(), glint_model::aware::Clip::Files { .. }));
        // What Undo would take back, said in the menu's Undo.
        ctx.data.undo = try_explorer(cx).and_then(|e| e.read(cx).next_undo().map(|(_, label)| label.to_string()));
        ctx.data.read_quick(cx);
        if let Some(app) = persistence::app(cx) {
            ctx.pinned.clone_from(&app.pinned);
            // The top of a Windows share's connection (its own path) can be edited and removed.
            ctx.remote = app
                .remotes
                .iter()
                .find(|r| glint_model::paths::same_path(&r.endpoint, folder))
                .map(|r| Connection {
                    id: r.id.clone(),
                    name: r.name.clone(),
                });
        }
        ctx
    }

    /// Shows `nodes` at `at`, taking the keyboard.
    fn show(&mut self, shown: Shown, window: &mut Window, cx: &mut Context<Self>) {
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
            Run::Nothing => {}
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
                        for path in &paths {
                            e.open_in_new_tab(path, cx);
                        }
                    });
                }
            }
            Task::OpenInOtherPane { path, from } => {
                if let Some(explorer) = explorer {
                    explorer.update(cx, |e, cx| e.open_in_other_pane(&path, Some(from), cx).detach());
                }
            }
            Task::CopyText { text, paths } => {
                cx.write_to_clipboard(ClipboardItem::new_string(text));
                window.push_notification(
                    Notification::success(if paths == 1 {
                        t!("Copied path")
                    } else {
                        t!("Copied paths")
                    }),
                    cx,
                );
            }
            Task::TogglePin(path) => persistence::update_app(cx, |app| app.toggle_pin(&path)),
            Task::NamePin(path) => crate::components::sidebar::pins::ask_name(window, cx, path),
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
            Task::OpenTerminal(path) => {
                let work = glint_core::shell::open_terminal(path.into());
                report(t!("Couldn't open a terminal"), work, window, cx);
            }
            Task::OpenWith(path) => match main_window(cx) {
                Some(main) => Self::pick_app(main, path, window, cx),
                None => Self::unanswered(t!("Couldn't open the app picker"), window, cx),
            },
            Task::RunAsAdmin(path) => match main_window(cx) {
                Some(main) => {
                    let work = glint_core::shell::run_as_admin(main, path.into());
                    report(t!("Couldn't run it as administrator"), work, window, cx);
                }
                None => Self::unanswered(t!("Couldn't run it as administrator"), window, cx),
            },
            Task::ShowProperties(path) => match main_window(cx) {
                Some(main) => {
                    let work = glint_core::shell::show_properties(main, path);
                    report(t!("Couldn't show the properties"), work, window, cx);
                }
                None => Self::unanswered(t!("Couldn't show the properties"), window, cx),
            },
            Task::OpenIn { opener, name, path } => {
                let work = glint_core::openers::open_in(opener, path.into());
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
            Task::OpenInFileExplorer(path) => {
                // Shown by File Explorer's own "open" verb, which can take a moment: off the UI thread.
                cx.background_spawn(async move { crate::platform::launch::hand_to_explorer(&[path]) })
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

    /// Windows' window isn't there to be the owner of a shell dialog.
    fn unanswered(what: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        window.push_notification(Notification::error(t!("Windows didn't answer")).title(what), cx);
    }

    /// Windows' app picker for the file at `path`, owned by `main`. Its "Always use this app" can change what
    /// opens every file of the kind, so the apps named before are forgotten once it closes ([`apps_changed`]).
    fn pick_app(main: glint_core::host::Window, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let work = glint_core::shell::open_with(main, path);
        cx.spawn_in(window, async move |_, cx| {
            let picked = core_bridge::run(work)
                .await
                .and_then(|inner| inner.map_err(|e| e.to_string()));
            let _ = cx.update(|window, cx| {
                apps_changed(cx);
                if let Err(reason) = picked {
                    window.push_notification(
                        Notification::error(reason).title(t!("Couldn't open the app picker")),
                        cx,
                    );
                }
            });
        })
        .detach();
    }
}

/// Forgets the apps Windows named, once what opens a kind of file may have changed. Each file's app is asked
/// again when the file is next shown.
fn apps_changed(cx: &mut App) {
    glint_core::aware::file::forget_apps();
    if let Some(aware) = aware::try_shared(cx) {
        aware.update(cx, |aware, _| aware.forget_apps());
    }
}

/// An editor's name for "Open with `<name>`": its file's name without ".exe".
fn editor_name(editor_path: &str) -> String {
    let name = base_name(editor_path.trim());
    if std::path::Path::new(name)
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
    {
        name.get(..name.len().saturating_sub(4)).unwrap_or(name).to_string()
    } else {
        name.to_string()
    }
}

impl Render for MenuHost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        // The menu is drawn in a deferred layer over the whole window, hanging from its point by its start
        // corner. In the Arabic interface its end edge meets the point, so it opens toward the start, as
        // Windows' menus do. Where it doesn't fit below the point it opens upward from it, and where it doesn't
        // fit to the side it opens the other way (the anchor switches in the layout itself, so there is no frame
        // in the wrong place); never closer than `EDGE` to the window's edge, which the transparent ring around
        // it keeps.
        let rtl = i18n::is_rtl();
        let anchor = if rtl { Anchor::TopRight } else { Anchor::TopLeft };
        div().when_some(self.open.as_ref(), |layer, open| {
            let ring = px(EDGE);
            let from = point(if rtl { open.at.x + ring } else { open.at.x - ring }, open.at.y - ring);
            layer.child(
                deferred(
                    anchored()
                        .position(from)
                        .anchor(anchor)
                        .child(div().p(ring).child(open.view.clone())),
                )
                .with_priority(gpui_kit::base::POPUP_PRIORITY),
            )
        })
    }
}
