//! The item, background and folder menus, and Windows' own menu.
//!
//! A menu is data first (`spec`): `item_menu` and `folder_menu` read the items and the facts about their pane and
//! return a list of [`Node`]s, and the tests read that list. [`MenuHost`] fills in the facts, shows the list in a
//! [`MenuView`] at a point in the window, and runs what is chosen. File operations go out as workspace actions to what
//! had the keyboard, so the workspace's handlers do them with Undo; navigation is done here; Windows' own menu comes
//! from `glint_core::shellmenu`: beside this one on a thread of its own (`windows`), or alone in its place (`alone`), posted
//! to the UI thread's message window. What has no handler here is a [`MenuEvent`].
//! Make the host once per window, draw it as the last child of the root, and subscribe to its events.

mod alone;
pub(crate) mod custom;
mod data;
mod dropdown;
mod event;
pub mod filter;
mod folder;

pub mod head;
mod hidden;
mod in_dialog;
mod item;
pub(crate) mod kinds;
mod open;
mod opening;
mod parts;
pub(crate) mod plugins;
pub mod quick;
mod running;
pub mod send_to;
pub mod sheet;
mod spec;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_alone;
#[cfg(test)]
mod tests_content;
#[cfg(test)]
mod tests_custom;
#[cfg(test)]
mod tests_fit;
#[cfg(test)]
mod tests_flyout;
#[cfg(test)]
mod tests_head;
#[cfg(test)]
mod tests_host;
#[cfg(test)]
mod tests_keys;
#[cfg(test)]
mod tests_plugins;
#[cfg(test)]
mod tests_quick;
#[cfg(test)]
mod tests_rows;
#[cfg(test)]
mod tests_send_to;
#[cfg(test)]
mod tests_sheet;
#[cfg(test)]
mod tests_view;
#[cfg(test)]
mod tests_windows;
mod view;
mod windows;

#[cfg(test)]
pub(crate) use alone::fake as alone_fake;
pub use alone::{MenuAlone, MenusAlone};
pub use data::{MenuData, Sources};
pub(crate) use dropdown::{Dropdown, SAME_PRESS};
pub use event::{CloudPin, CompressFormat, MenuEvent};
pub use folder::{Connection, FolderCtx, FolderView, SidebarSeat, folder_menu};
pub(crate) use folder::{can_reselect, reselect_label};
pub use hidden::HiddenRow;
pub use item::{ItemCtx, item_menu, shell_menu_fits};
pub use kinds::on_disk;
pub use open::{OpenMenu, Opens};
pub use running::{show_properties, show_windows_properties};
pub use spec::{Choice, Command, Entry, Glyph, Head, Node, Picked, Run, Switch, Task, Tone, visible_items};
pub use view::{MenuView, MenuViewEvent};
pub use windows::{ReadMenu, WindowsMenu};

use crate::components::preview::Cover;
use crate::core_bridge;
use crate::explorer::{Tab, try_explorer};
use crate::kit::prelude::*;
use crate::{aware, i18n, t};
use alone::Alone;
use glint_model::aware::Probed;
use glint_model::entries::FileEntry;
use glint_model::location::Location;
use glint_model::paths::{base_name, into_text};
use gpui_kit::{Anchor, StyledText, anchored, deferred};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// How long the lists read from glint-core are reused: a menu opened sooner doesn't read them again.
const FRESH_FOR: Duration = Duration::from_secs(10);
/// How long an item menu waits for what is still being found out about its items (who has a file open, where it
/// came from, who signed it), so that what it suggests is there from its first frame and never moves. That is two
/// or three frames, which nobody sees, and a menu whose items are already known doesn't wait at all.
const LOOK_FIRST: Duration = Duration::from_millis(40);

/// How near the window's edge a menu comes: the transparent ring that keeps it from touching the edge.
const EDGE: f32 = 8.;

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
    _cover: Cover,
    _subscription: Subscription,
    /// Hears Aware's answers while the menu is open.
    _aware: Option<Subscription>,
    /// Hears that the window moved, which Windows' menu beside this one doesn't follow, nor does a menu in a window of its
    /// own.
    _moved: Subscription,
    /// For a menu in a window of its own (`sheet`).
    apart: Option<Apart>,
}

/// What a menu needs that is in a window of its own.
struct Apart {
    /// Hears that Glint's window is no longer the active one.
    _front: Subscription,
    /// Waits for Windows' menu to be gone, to look at that again.
    look_again: Option<gpui_kit::Task<()>>,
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

/// What a menu that was asked for is for.
enum Awaited {
    /// The menu of these items.
    Items(Vec<FileEntry>),
    /// The folder's own menu: the folder that is open, once its date has been read.
    Folder(Option<FileEntry>),
    /// The menu of a folder that isn't the one shown, and where that is in the sidebar.
    Place(Location, SidebarSeat),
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
    /// Whether what lies around it is still being looked at ([`MenuData::around`]).
    looks_around: bool,
    /// Hears Aware's answers, so the menu opens the moment everything it waits for is known. Without this it waits for
    /// none.
    wake: Option<Subscription>,
}

/// The window's menu host, kept where the commands' island can ask it what it would suggest.
struct SharedHost(WeakEntity<MenuHost>);

impl Global for SharedHost {}

/// Whether a menu is on screen or about to be: what is under it (a row, a tile) opens no tooltip then.
pub fn showing(cx: &App) -> bool {
    host(cx).is_some_and(|host| host.read(cx).is_showing())
}

/// Whether Windows' own menu is open beside one of Glint's. A press in it takes the front from the window until the button
/// is let go, which isn't to be seen.
pub fn has_windows_menu(cx: &App) -> bool {
    host(cx).is_some_and(|host| {
        let open = host.read(cx).open.as_ref();
        open.is_some_and(|open| open.view.read(cx).has_windows_menu())
    })
}

/// The window's menu host, once it has been made.
pub fn host(cx: &App) -> Option<Entity<MenuHost>> {
    cx.try_global::<SharedHost>().and_then(|shared| shared.0.upgrade())
}

/// Tells the window `event` through its menu host, as a menu's row would (nothing before the host is made).
pub fn run(event: MenuEvent, cx: &mut App) {
    if let Some(host) = host(cx) {
        host.update(cx, |_, cx| cx.emit(event));
    }
}

/// The tooltip of something a menu opens over (a row of the list, a tile): [`tooltip`], and nothing while a menu
/// is on screen or about to be. GPUI asks for a tooltip half a second after the pointer came to rest, and the
/// pointer rests where the right-click was: without this the row's name opens over the menu's rows.
pub fn tooltip_under(text: SharedString, window: &mut Window, cx: &mut App) -> AnyView {
    if showing(cx) || crate::components::tab_strip::menu::is_open(cx) {
        return cx.new(|_| NoTooltip).into();
    }
    tooltip(text, window, cx)
}

/// The tooltip of something a menu opens over that has `text` on one `line`: [`tooltip_under`], and nothing where all of
/// it is there to read.
pub fn tooltip_if_cut(text: SharedString, line: &StyledText) -> impl Fn(&mut Window, &mut App) -> AnyView + use<> {
    let drawn = line.layout().clone();
    move |window, cx| {
        if drawn.text() == text.as_ref() {
            return cx.new(|_| NoTooltip).into();
        }
        tooltip_under(text.clone(), window, cx)
    }
}

/// A tooltip that draws nothing.
struct NoTooltip;

impl Render for NoTooltip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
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

/// Why Clean up isn't offered for a folder: the first cause that holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoCleanup {
    /// Not a folder on a disk: a place Glint lists itself (This PC, the Recycle Bin, Recent, the Gallery), or a path
    /// that names no folder.
    NotAFolder,
    /// Inside an archive, where nothing changes.
    Archive,
    /// Windows keeps this account out of the folder.
    Closed,
    /// Nothing in it can be changed.
    ReadOnly,
    /// Windows' own folder, or the Recycle Bin's: Clean up never looks there.
    OffLimits,
}

impl NoCleanup {
    /// Why, in the interface's words: the row's tooltip, and what a screen reader adds.
    #[must_use]
    pub fn reason(self) -> SharedString {
        match self {
            NoCleanup::NotAFolder => t!("Clean up works on folders on a disk"),
            NoCleanup::Archive => t!("Nothing changes inside an archive"),
            NoCleanup::Closed => t!("Windows keeps this folder closed"),
            NoCleanup::ReadOnly => t!("Read-only"),
            NoCleanup::OffLimits => t!("Clean up doesn't look in Windows' own folder or the Recycle Bin"),
        }
    }
}

/// Windows' own folder, lowercase, without its closing separator: read once, as it doesn't move while the app runs.
static WINDOWS: LazyLock<String> = LazyLock::new(|| {
    std::env::var("SystemRoot")
        .unwrap_or_else(|_| r"C:\Windows".into())
        .trim_end_matches(['\\', '/'])
        .to_lowercase()
});

/// The Recycle Bin's folder, which is a part of any path inside it.
const RECYCLE_BIN: &str = "$recycle.bin";

/// Whether `place` is a folder on a disk: a location that names a folder by a full path, not a place Glint lists
/// itself nor somewhere in an archive. Nothing is read from the disk to ask (a menu never waits on it): a folder
/// deleted a moment ago still passes, and the scan says it is gone.
#[must_use]
pub fn is_disk_folder(place: &Location) -> bool {
    match place {
        Location::Disk(path) => !path.as_os_str().is_empty() && path.is_absolute(),
        Location::Archive { .. } | Location::Device(_) | Location::Place(_) => false,
    }
}

/// Whether Clean up never looks in the folder whose text (lowercase) is `text`: Windows' own folder, or the
/// Recycle Bin, where its items are kept until they go back or for good.
fn off_limits(text: &str) -> bool {
    text.strip_prefix(WINDOWS.as_str())
        .is_some_and(|rest| rest.is_empty() || rest.starts_with(['\\', '/']))
        || text.split(['\\', '/']).any(|part| part == RECYCLE_BIN)
}

/// Why Clean up can't run on `place`, or None when it can: a folder on a disk that isn't Windows' own folder or
/// the Recycle Bin, that isn't in an archive (`in_archive`, which a surface may know besides the path), that isn't
/// shut to this account, and, since Clean up moves what it finds to the Recycle Bin, that `read_only` doesn't say
/// is read-only.
#[must_use]
pub fn why_not_clean_up(place: &Location, in_archive: bool, shut: bool, read_only: bool) -> Option<NoCleanup> {
    if place.is_recycle_bin() || off_limits(&place.text().to_lowercase()) {
        return Some(NoCleanup::OffLimits);
    }
    if in_archive || place.in_archive_path() {
        return Some(NoCleanup::Archive);
    }
    if !is_disk_folder(place) {
        return Some(NoCleanup::NotAFolder);
    }
    if shut {
        return Some(NoCleanup::Closed);
    }
    if read_only {
        return Some(NoCleanup::ReadOnly);
    }
    None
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
    /// Windows' menu alone, on its way or on screen.
    alone: Option<Alone>,
    /// Takes the plugins once others are found.
    _plugins: Subscription,
}

/// The folder at `path` as Aware keeps what it finds out about it: like its row in its parent's list, with no size
/// and the folder's date (`modified`, [`crate::explorer::Explorer::folder_date`]), so the row and the folder's own menu
/// share what is found out. Another date is another folder to Aware: one that changed is asked about again.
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
        on_disk: glint_model::entries::OnDisk::UNKNOWN,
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
        let plugins = crate::plugins::known(cx);
        let mut host = MenuHost {
            open: None,
            data: MenuData {
                plugins: plugins.read(cx).plugins().clone(),
                ..MenuData::default()
            },
            sources,
            read_at: None,
            opening: 0,
            waiting: None,
            alone: None,
            _plugins: cx.observe(&plugins, |host: &mut Self, plugins, cx| {
                host.data.plugins = plugins.read(cx).plugins().clone();
            }),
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

    /// `nodes` as this window has them: a window that answers a program's dialog can do less. `files` says that a file is
    /// among what the menu is for.
    fn fitted(nodes: Vec<Node>, files: bool, cx: &App) -> Vec<Node> {
        if try_explorer(cx).is_some_and(|explorer| explorer.read(cx).choosing().is_some()) {
            in_dialog::fitted(nodes, files)
        } else {
            nodes
        }
    }

    /// What the head needs besides the items and the answers: the time, what the one file's checksums say, and whether
    /// `pane` lists the Gallery.
    fn extras(one: Option<&FileEntry>, pane: usize, cx: &App) -> head::Extras {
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
            in_gallery: try_explorer(cx)
                .and_then(|explorer| explorer.read(cx).pane_tab(pane))
                .is_some_and(Tab::is_gallery),
        }
    }

    /// Takes what is known of `chosen` into `ctx`.
    fn know(chosen: &[FileEntry], ctx: &mut ItemCtx, cx: &App) {
        ctx.probed = Self::probed_of(chosen, cx);
        ctx.blocked = Self::blocked_of(chosen, cx);
        ctx.comes_apart = match (chosen, try_explorer(cx)) {
            ([only], Some(explorer)) if explorer.read(cx).can_take_out(only) => Some(only.clone()),
            _ => None,
        };
        ctx.other_holds_archive = try_explorer(cx).is_some_and(|explorer| {
            let chosen: Vec<&Path> = chosen.iter().map(|entry| &*entry.path).collect();
            explorer.read(cx).other_pane_for_archive(&chosen).is_some()
        });
    }

    /// The item menu for `chosen`, dressed, and what they are.
    fn item_nodes(chosen: &[FileEntry], ctx: &mut ItemCtx, cx: &mut Context<Self>) -> Vec<Node> {
        // With one item on screen, what isn't known about it is asked for at once; what is, is used now.
        Self::know(chosen, ctx, cx);
        let probed = ctx.probed.clone();
        if let (Some(aware), [entry]) = (aware::try_shared(cx), chosen) {
            aware.update(cx, |aware, cx| aware.look_now(std::slice::from_ref(entry), cx));
        }
        // A marks file on this PC's disks offers to bring its marks in.
        let movable = chosen.iter().all(on_disk);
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
        let files = chosen.iter().any(|entry| !entry.dir);
        let nodes = Self::fitted(item_menu(chosen, ctx), files, cx);
        let extra = Self::fitted(extra, files, cx);
        let one = match chosen {
            [only] => Some(only),
            _ => None,
        };
        let head = || {
            let head = head::head_of(chosen, probed.as_ref(), &Self::extras(one, ctx.pane, cx));
            match one {
                Some(one) => head.of_folder_at(&one.path, cx),
                None => head,
            }
        };
        Self::dressed(nodes, head, extra, cx)
    }

    /// The own menu of `folder`, dressed: its name and how many items it shows in the head. This PC's has none.
    fn folder_nodes(
        nodes: Vec<Node>,
        folder: &Location,
        title: SharedString,
        items: Option<usize>,
        probed: Option<&Probed>,
        cx: &App,
    ) -> Vec<Node> {
        // It is no folder, and a head would show it as one.
        if folder.is_this_pc() {
            return nodes;
        }
        let head = || {
            let head = head::folder_head_with(title, items, probed);
            match folder {
                Location::Disk(path) => head.of_folder_at(path, cx),
                Location::Archive { .. } | Location::Device(_) | Location::Place(_) => head,
            }
        };
        Self::dressed(nodes, head, Vec::new(), cx)
    }

    /// A folder's name as the tabs say it, in the language shown.
    fn folder_title(folder: &str, cx: &App) -> SharedString {
        try_explorer(cx)
            // The menu keeps its folder as text.
            .map_or_else(
                || base_name(folder).to_string(),
                |e| e.read(cx).tab_name(&Location::parse(folder)),
            )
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
            let head = head.of_folder_at(Path::new(&folder.path), cx);
            open.view.update(cx, |view, cx| view.set_head(head, cx));
            return;
        }
        let [entry] = open.targets.as_slice() else { return };
        let probed = Self::probed_of(&open.targets, cx);
        let head = head::head_of(
            &open.targets,
            probed.as_ref(),
            &Self::extras(Some(entry), open.pane, cx),
        );
        let head = head.of_folder_at(&entry.path, cx);
        open.view.update(cx, |view, cx| view.set_head(head, cx));
    }

    /// Whether a menu is on screen.
    #[cfg(test)]
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// Whether a menu is on screen or about to be, Glint's (it waits a breath for what is being found out) or Windows'.
    #[must_use]
    pub fn is_showing(&self) -> bool {
        self.open.is_some() || self.waiting.is_some() || self.alone.is_some()
    }

    /// The menu on screen, for tests and screen-reader checks.
    #[cfg(test)]
    #[must_use]
    pub fn view(&self) -> Option<&Entity<MenuView>> {
        self.open.as_ref().map(|o| &o.view)
    }

    /// The turn of a menu that is asked for now. One asked for before that isn't on screen yet doesn't come any more.
    fn next_turn(&mut self) -> u64 {
        self.opening = self.opening.wrapping_add(1);
        self.waiting = None;
        self.alone.take_if(|alone| alone.is_coming());
        self.opening
    }

    /// Closes the menu without choosing anything, and calls off one that is on its way. Windows' menu alone, once it is on
    /// screen, closes by itself.
    pub fn close(&mut self, cx: &mut Context<Self>) {
        self.next_turn();
        if let Some(open) = self.open.take() {
            sheet::put_away(&open.view, cx);
            Self::rest_aware(cx);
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
            this.update(cx, |this, _| {
                // A read that failed leaves the list as it was.
                match openers {
                    Ok(list) => this.data.openers = list,
                    Err(error) => glint_core::crash::note(format_args!("couldn't read the apps for Open in: {error}")),
                }
                match kinds {
                    Ok(list) => this.data.new_kinds = list,
                    Err(error) => glint_core::crash::note(format_args!("couldn't read the kinds of New: {error}")),
                }
            })
            .ok();
        })
        .detach();
    }
}

/// An editor's name for "Open with `<name>`": its file's name without ".exe".
fn editor_name(editor_path: &Path) -> String {
    // The name is only shown.
    let path = into_text(editor_path);
    let name = base_name(&path);
    if Path::new(name)
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
    {
        name.get(..name.len().saturating_sub(4)).unwrap_or(name).to_string()
    } else {
        name.to_string()
    }
}

/// `view` in a deferred layer over the whole window it is drawn in, hanging from the point `at` by its start corner. In the
/// Arabic interface its end edge meets the point, so it opens toward the start, as Windows' menus do. Where it doesn't fit
/// below the point it opens upward from it, and where it doesn't fit to the side it opens the other way (the anchor switches
/// in the layout itself, so there is no frame in the wrong place); never closer than `EDGE` to the window's edge, which the
/// transparent ring around it keeps.
fn layer(at: Point<Pixels>, view: Entity<MenuView>) -> impl IntoElement {
    let rtl = i18n::is_rtl();
    let anchor = if rtl { Anchor::TopRight } else { Anchor::TopLeft };
    let ring = px(EDGE);
    let from = point(if rtl { at.x + ring } else { at.x - ring }, at.y - ring);
    let hung = anchored()
        .position(from)
        .anchor(anchor)
        .child(div().p(ring).child(view));
    deferred(hung).with_priority(base::POPUP_PRIORITY)
}

impl Render for MenuHost {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let is_coming = self.alone.as_ref().is_some_and(Alone::is_coming);
        // A press anywhere calls off a menu of Windows' that is on its way.
        let call_off = cx.listener(|host, _: &MouseDownEvent, _, cx| host.close(cx));
        let menu = self.open.as_ref().map(|open| match open.apart {
            Some(_) => MenuView::keys(&open.view, window, cx).into_any_element(),
            None => layer(open.at, open.view.clone()).into_any_element(),
        });
        div()
            .when(is_coming, |layer| layer.on_mouse_down_out(call_off))
            .children(menu)
    }
}
