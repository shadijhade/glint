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
mod opening;
pub mod quick;
mod running;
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
