//! The main window, which is one bar, a rail, and a sheet with a dock at its foot (docs/architecture/ui.md, "The
//! window"). The views in `components` fill it. This module places them and wires their events and the window's
//! actions to the explorer model and to the parts that own the rest.
//!
//! - The root has `key_context("Workspace")` and tracks focus, so the key bindings in [`crate::actions`] are
//!   live; handlers are `.on_action(cx.listener(...))` on the root. The views handle their own contexts
//!   (`FileList`, `AddressBar`...) and let the rest bubble up to here.
//! - Each view reads the explorer itself; the workspace only decides which view a pane shows and forwards
//!   what the views can't do alone.
//! - The window's background material (Mica) follows the theme, and while it is on the chrome is see-through.

mod chrome;
mod commands;
mod dialog;
#[cfg(test)]
mod gallery_tests;
#[cfg(test)]
mod look_tests;
#[cfg(test)]
mod one_row_tests;
#[cfg(test)]
mod pane_tests;
#[cfg(test)]
mod plugin_tests;
#[cfg(test)]
mod tests;

use crate::art::FilesAt;
use crate::components::address_bar::AddressBar;
use crate::components::answer_bar;
use crate::components::columns_view::ColumnsView;
use crate::components::command_bar::CommandBar;
use crate::components::compare_bar::CompareBar;
use crate::components::copy_queue::CopyQueue;
use crate::components::disk_usage::{self, DiskUsage};
use crate::components::file_grid::FileGrid;
use crate::components::file_list::DragFromArchive;
use crate::components::file_list::FileList;
use crate::components::frequent_folders::{FrequentFolders, FrequentFoldersEvent};
use crate::components::gallery_months::{GalleryMonths, GalleryMonthsEvent};
use crate::components::hop::HopOverlay;
use crate::components::menus::MenuHost;
use crate::components::mosaic::MosaicHand;
use crate::components::pane_bars::PaneBars;
use crate::components::pane_head::{PaneHead, PaneHeadEvent};
use crate::components::pane_path::{PanePath, PanePathEvent};
use crate::components::places::KnownPlace;
use crate::components::plugin_pages::PluginPages;
use crate::components::preview::{self, PreviewPane};
use crate::components::readme::{self, ReadmeCard};
use crate::components::shown::{Shown, shown_in};
use crate::components::sidebar::Sidebar;
use crate::components::status_bar::StatusBar;
use crate::components::status_bar::index::{IndexModel, shared_model};
use crate::components::tab_strip::{TabStrip, menu as tab_menu};
use crate::components::theme_gallery::Presses;
use crate::components::this_pc::ThisPc;
use crate::components::time_machine::{self, TimeMachineView};
use crate::explorer::{self, ArchiveNotice, BusyEvent, ExplorerEvent, OpNotice};
use crate::frame::Frame;
use crate::kit::prelude::*;
use crate::platform::{dragdrop, drive_events};
use crate::{core_bridge, dialogs, interface_size, notices, stage, state, theme};
use glint_model::entries::FileEntry;
use glint_model::mosaic::Mosaic;
use glint_model::num::nearest_f32;
use glint_model::store::ViewMode;
use std::cell::Cell;
use std::ops::Range;
use std::rc::Rc;

pub(crate) use crate::core_bridge::MAIN;

/// The sidebar's width: what it starts at, and how far it can be dragged.
const SIDEBAR: Range<Pixels> = px(160.)..px(420.);
const SIDEBAR_START: Pixels = px(240.);
/// The bar's height: room for the address field with air above and below.
const TITLE_BAR_HEIGHT: Pixels = px(48.);
/// What the kit's title bar keeps beside the bar's own row: its padding at the left, and the window's three buttons at
/// the right.
const TITLE_BAR_ENDS: (f32, f32) = (12., 3. * 34.);
/// The least the bar's start keeps, however narrow the window: Glint's mark (40 px) and 64 px of empty room beside it.
const BAR_START_LEAST: f32 = 104.;
/// The room, in rems, the address has before the bar's start gets more than its least: enough for the folder shown and
/// one or two above it, beside the search box.
const ADDRESS_FIRST: f32 = crate::components::command_bar::beside::ADDRESS_FIRST;
/// The dock's height, at the foot of the sheet: the status bar's, with the commands' island over its middle.
const DOCK_HEIGHT: Pixels = crate::components::status_bar::HEIGHT;
/// The room, in rems, the dock keeps at each side of the commands' island for the status bar's words.
const DOCK_SIDE_ROOM: f32 = 10.;
/// The air under the rail's last row, above the window's bottom edge.
const RAIL_FOOT: Pixels = px(8.);
/// Glint's mark in the bar.
const MARK_SIZE: Pixels = px(20.);
/// The room between the mark and the menu that opens under it.
const MARK_MENU_GAP: Pixels = px(4.);
/// Where the mark's menu opens when the mark hasn't been laid out yet.
const MARK_MENU_UNPLACED: Point<Pixels> = point(px(12.), TITLE_BAR_HEIGHT);
/// The line along the active pane's top while two panes show.
const ACTIVE_PANE_LINE: Pixels = px(2.);
/// The strip over the sidebar's edge that drags its width.
const SIDEBAR_GRIP: Pixels = px(8.);
/// The pill drawn in the middle of [`SIDEBAR_GRIP`].
const SIDEBAR_GRIP_PILL: Size<Pixels> = size(px(2.), px(40.));
/// How long the window's light takes to turn to another place's color.
const LIGHT_TURNS_IN: std::time::Duration = std::time::Duration::from_millis(700);

/// What a pane showed at the last frame: when it changes, the pane's stage flies from the one to the other.
#[derive(Clone, Debug, PartialEq)]
struct Showing {
    tab: explorer::TabId,
    /// The folder or the search (`Tab::view_key`), and the folder's path.
    key: String,
    path: String,
    find: bool,
    shown: Option<Shown>,
    /// Whether the tab had anything to show yet (a tab still opening its first folder has not).
    ready: bool,
}

/// The preview pane beside the files. One that came into a window which already showed a folder arrives; what a window
/// opens with, and what a change of folder brings, is simply there.
#[derive(Clone, Copy, Debug, Default)]
struct Beside {
    /// The preview pane came as its setting was turned on, or as it was moved to its other place.
    preview_came: bool,
    /// The preview pane's setting as last seen, to tell when it is turned on.
    preview_wanted: bool,
    /// Whether the preview pane's place was the sidebar's foot when last seen, to tell when it is moved.
    preview_in_sidebar: bool,
}

/// The line over the pane the keyboard is in, with several panes on show, and where it came from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct ActiveLine {
    /// The pane it is over. None with one pane.
    over: Option<usize>,
    /// The pane the keyboard left for that one while both stayed on show: the line goes from it to the other.
    left: Option<usize>,
    /// Counts the times it went anywhere, so each is drawn once.
    turns: usize,
}

/// A pane's stage (`crate::stage`): what the pane showed last, and the cue for where it went from there.
#[derive(Default)]
struct Staged {
    /// What the stage itself keeps between frames.
    hand: stage::Stagehand,
    showing: Option<Showing>,
    cue: Option<stage::Cue>,
    cues: u64,
}

/// What a pane can show: one of each, kept for the window's life so each keeps its scroll and its state.
struct PaneViews {
    list: Entity<FileList>,
    grid: Entity<FileGrid>,
    this_pc: Entity<ThisPc>,
    /// The map of what fills the tab's folder, while the tab shows it (`disk_usage::visible`).
    usage: Entity<DiskUsage>,
    /// Live Folder Time-Machine Scrubber, while the tab shows it (`time_machine::visible`).
    time_machine: Entity<TimeMachineView>,
    /// The folder above and the focused folder on each side of the list, in the Columns view.
    columns: Entity<ColumnsView>,
    /// The Gallery's months, at the end edge of its list or grid.
    months: Entity<GalleryMonths>,
    /// The folders used most, above Recent.
    frequent: Entity<FrequentFolders>,
    /// The compare bar above the pane while the panes are compared (and the bar for two files selected across them).
    compare: Entity<CompareBar>,
    /// The search bar and the closed-folder bar above the pane (above the compare bar).
    bars: Entity<PaneBars>,
    /// The folder's name, large, with what is in it and a chip for each kind, at the top of the pane.
    head: Entity<PaneHead>,
    /// The pane's own path, over everything else in it (nothing unless Settings asks for it and there are two panes).
    path: Entity<PanePath>,
    /// What the pane's views tell the window, dropped with them: closing dual view lets them all go.
    subscriptions: Vec<Subscription>,
}

/// A pane's README as last looked for, with the listing it was looked for in (Weak so `let_go` frees it off-thread).
type ReadmeFound = Option<(std::sync::Weak<[FileEntry]>, Option<FileEntry>)>;

/// A pane of the window, by its number in the explorer: what it can show, and what the window keeps of it between frames.
#[derive(Default)]
struct PaneSlot {
    /// Its views, made when it is first shown and let go of when it closes: each of them observes the explorer, and would
    /// work at every key press with the pane out of sight.
    views: Option<PaneViews>,
    /// The README card above its files, with the README's path, while the folder has one.
    readme: Option<(std::path::PathBuf, Entity<ReadmeCard>)>,
    /// The README as last looked for: the explorer changes on every key press, its listings far less often.
    readme_found: ReadmeFound,
    /// What it showed at the last look, so a grid going out of sight lets its thumbnails go.
    shown: Option<Shown>,
    /// What it showed at the last frame and the flight from there.
    stage: Staged,
    /// Where the zoom asked its next view to be (the item it was over), until the frame that brings it.
    anchor: Option<stage::Anchor>,
    /// The tiles that a zoom left for the list, and the tab and the folder or search it did that in: they come back.
    zoomed_out: Option<(explorer::TabId, String, ViewMode)>,
    /// Where its grid drew its tiles when it went out of sight, until the next frame: the list that took its place flies
    /// its rows from them.
    tiles_left: Option<crate::components::file_grid::Tiles>,
    /// Which arrival it is, for a pane that a person opened in a window which already showed a folder.
    came: Option<usize>,
}

/// What the panes on screen were at the last frame, to tell how one comes and how one goes.
#[derive(Default)]
struct Tiled {
    /// The tab in front of each list.
    fronts: Vec<explorer::TabId>,
    laid_out: Option<Mosaic<usize>>,
    /// The pane that closed last, when it was one that slides out over the other (`shuts`).
    closed: Option<usize>,
    /// The panes that went in this frame and don't slide out: another tab came in front, or the others take their room.
    gone: Vec<usize>,
    /// The panes that weren't there at the frame before, or all of them when another tab came in front.
    new: Vec<usize>,
    /// Counts the panes that arrived.
    arrivals: usize,
}

/// The main window's content.
pub(crate) struct Workspace {
    focus: FocusHandle,
    tabs: Entity<TabStrip>,
    address: Entity<AddressBar>,
    sidebar: Entity<Sidebar>,
    status: Entity<StatusBar>,
    /// The copy queue's panel (or its pill), over the bottom end of the window.
    queue: Entity<CopyQueue>,
    /// The item, background and folder menus, drawn over everything when one is open.
    menus: Entity<MenuHost>,
    /// Hop mode's layer (Alt+J), drawn over everything.
    hop: Entity<HopOverlay>,
    /// The preview pane at the end edge, while the setting shows it: dropped while hidden, since Windows'
    /// previewers are windows of their own that go only with it.
    preview: Option<Entity<PreviewPane>>,
    /// The panes, by their numbers in the explorer: the first and, while several folders are on screen, the others.
    panes: Vec<PaneSlot>,
    /// What they were at the last frame.
    tiled: Tiled,
    /// The pages of plugins that tabs are at, whichever pane those are in.
    plugin_pages: Entity<PluginPages>,
    /// The commands' island over the middle of the dock.
    command_bar: Entity<CommandBar>,
    /// The sidebar's width, as dragged (within [`SIDEBAR`]); it starts at [`SIDEBAR_START`].
    sidebar_width: Pixels,
    /// While the sidebar's edge is held: where the pointer was pressed and the width then.
    sidebar_drag: Option<(Pixels, Pixels)>,
    /// The sidebar while it opens on hover.
    slim: chrome::SlimRail,
    /// The light behind the window: the one it has, and the one it is leaving.
    light: chrome::Light,
    /// The known folder the active pane's folder is in, which colors the light.
    known_place: KnownPlace,
    /// Whether the bar was last told folder sizes are being measured.
    sizing: bool,
    /// The Theme Studio at the window's end, while it is open.
    docked: Option<chrome::Docked>,
    /// Such pages that were closed while an agent was at work for them, and go on out of sight.
    aside: Vec<chrome::Docked>,
    /// How wide that is.
    docked_wide: chrome::Wide,
    /// The gallery of themes over all of the window, while it is open.
    gallery: Option<chrome::Gallery>,
    /// What is pressed since the window has the place of the gallery again: the files aren't what the second press of a
    /// double click on something in that was meant for.
    presses: Option<Presses>,
    /// The app's own menu opened from Glint's logo mark.
    mark_menu: Option<tab_menu::Popup>,
    /// Where the mark sits, for anchoring its menu under it.
    mark_bounds: Rc<Cell<Bounds<Pixels>>>,
    /// The toolbar beside the address, for whoever wants it there.
    one_row: chrome::OneRow,
    /// How two panes share their room as Settings last had it, to tell when something else changes it there: a
    /// workspace that is opened.
    dual_split_seen: Option<f64>,
    /// The panes' mosaic between frames: what is on its way, the seam that is held, the pane that is carried.
    mosaic: MosaicHand,
    /// Which of the panes beside the files arrive.
    beside: Beside,
    /// Where the files are on their sheet, as what is stuck on that under them goes by it.
    files_at: FilesAt,
    active_line: ActiveLine,
    /// The frame Windows draws round the window.
    frame: Option<Frame>,
    /// The strip and the rest of what the window has of its own while it answers another program's file dialog.
    dialog: Option<dialog::ForDialog>,
    /// Files dragged over the window from File Explorer and other apps arrive here, as long as it lives
    /// (dropping it takes the window's drop target away). None in tests, which have no Windows window.
    _drop_target: Option<dragdrop::DropTarget>,
    /// What the window's own views tell it, held for as long as it lives: dropping a subscription ends it.
    _subscriptions: Vec<Subscription>,
}

impl Workspace {
    /// The preview pane, while the setting shows it (tests wait for it to have what it reads).
    #[cfg(test)]
    pub(crate) fn preview_pane(&self) -> Option<&Entity<PreviewPane>> {
        self.preview.as_ref()
    }

    /// The tabs, which stand over the panes that `mosaic` draws.
    fn tabs_over(mosaic: &MosaicHand, window: &mut Window, cx: &mut Context<Self>) -> Entity<TabStrip> {
        cx.new(|cx| {
            let mut tabs = TabStrip::new(window, cx);
            tabs.stand_over(mosaic);
            tabs
        })
    }

    /// Builds the window's views, their wiring, and the window's place in core's window list.
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut subscriptions = Vec::new();
        // Windows switched between light and dark: the "System" theme follows it, and so would the material behind the window,
        // whatever the theme is.
        subscriptions.push(cx.observe_window_appearance(window, |this, window, cx| {
            theme::on_appearance_changed(cx);
            this.frame = None;
            this.follow_frame(window, cx);
        }));
        // The theme changed (the setting, Windows' accent, Mica): the window's material and frame follow, and it redraws.
        subscriptions.push(cx.observe_global_in::<theme::GlintTheme>(window, |this, window, cx| {
            window.set_background_appearance(theme::window_background(cx));
            this.follow_frame(window, cx);
            cx.notify();
        }));

        core_bridge::register_window(cx, MAIN, window);
        // Leaving core's window list when this view goes away with its window.
        subscriptions.push(cx.on_release(|_, cx| core_bridge::unregister_window(cx, MAIN)));
        if let Some(hwnd) = core_bridge::hwnd_of(window) {
            drive_events::follow(hwnd, &explorer::explorer(cx), cx);
        }

        let mosaic = MosaicHand::default();
        let tabs = Self::tabs_over(&mosaic, window, cx);
        let address = cx.new(|cx| AddressBar::new(window, cx));
        let sidebar = cx.new(|cx| Sidebar::new(window, cx));
        let status = cx.new(|cx| StatusBar::new(window, cx));
        let queue = cx.new(|cx| CopyQueue::new(window, cx));
        let menus = cx.new(MenuHost::new);
        let hop = cx.new(|cx| HopOverlay::new(window, cx));
        let first = Self::build_pane(0, window, cx);
        // Before the window follows the explorer itself, so that a tab that comes to a page has it by then.
        let plugin_pages = cx.new(|cx| PluginPages::new(window, cx));
        let command_bar = cx.new(|cx| CommandBar::new(window, cx));
        // In the dock the status bar's words are at the island's two sides: it leaves them room.
        command_bar.update(cx, |bar, cx| bar.set_side_room(DOCK_SIDE_ROOM, cx));
        subscriptions.push(cx.subscribe_in(&command_bar, window, |_, _, event, window, cx| {
            Self::on_command_bar_event(event, window, cx);
        }));
        subscriptions.push(cx.subscribe_in(&status, window, Self::on_status_bar_event));

        subscriptions.push(cx.subscribe_in(&address, window, Self::on_address_event));
        subscriptions.push(cx.subscribe_in(&sidebar, window, |_, _, event, window, cx| {
            Self::on_sidebar_event(event, window, cx);
        }));
        subscriptions.push(cx.subscribe_in(&sidebar, window, Self::on_sidebar_request));
        subscriptions.push(cx.subscribe_in(&tabs, window, Self::on_sidebar_menu));
        subscriptions.push(cx.subscribe_in(&menus, window, |_, _, event, window, cx| {
            Self::menu_command(event, window, cx);
        }));
        subscriptions.push(cx.subscribe_in(&queue, window, Self::on_queue_event));
        subscriptions.extend(Self::follow_shared_state(window, cx));
        let dialog = dialog::ForDialog::new(window, cx);
        cx.defer_in(window, Workspace::focus_first);

        let mut this = Self {
            focus: cx.focus_handle(),
            tabs,
            address,
            sidebar,
            status,
            queue,
            menus,
            hop,
            preview: None,
            panes: vec![PaneSlot {
                views: Some(first),
                ..PaneSlot::default()
            }],
            tiled: Tiled::default(),
            plugin_pages,
            command_bar,
            sidebar_width: state::settings(cx).sidebar_width.map_or(SIDEBAR_START, |width| {
                px(nearest_f32(width)).clamp(SIDEBAR.start, SIDEBAR.end)
            }),
            sidebar_drag: None,
            slim: chrome::SlimRail::default(),
            light: chrome::Light::default(),
            frame: None,
            known_place: KnownPlace::default(),
            sizing: false,
            docked: None,
            aside: Vec::new(),
            docked_wide: chrome::Wide::default(),
            gallery: None,
            presses: None,
            mark_menu: None,
            mark_bounds: Rc::default(),
            one_row: chrome::OneRow::default(),
            dual_split_seen: state::settings(cx).dual_split,
            mosaic,
            active_line: ActiveLine::default(),
            files_at: FilesAt::default(),
            beside: Beside {
                preview_wanted: state::settings(cx).preview.show_preview_pane,
                preview_in_sidebar: preview::is_in_sidebar(cx),
                ..Beside::default()
            },
            dialog,
            _drop_target: Self::take_drops(window, cx),
            _subscriptions: subscriptions,
        };
        // Two panes share their room as Settings kept it, also in a session from before the panes had a mosaic.
        let split = state::settings(cx).dual_split;
        explorer::explorer(cx).update(cx, |explorer, cx| explorer.set_first_share(split, cx));
        // A session restored with several panes shows them from the first frame.
        this.keep_panes(window, cx);
        this.follow_frame(window, cx);
        this.keep_notices_clear(cx);
        this
    }

    /// Gives the window the frame that goes with the theme, when it has another.
    fn follow_frame(&mut self, window: &Window, cx: &App) {
        let frame = Frame::of(cx);
        if self.frame != Some(frame) {
            self.frame = Some(frame);
            if let Some(hwnd) = core_bridge::hwnd_of(window) {
                frame.give(hwnd);
            }
        }
    }

    /// Redraws or re-lays out the window when state that other parts of the app own changes: the updater, the
    /// disk map, Time Machine, the window's focus, the explorer and the settings.
    fn follow_shared_state(window: &mut Window, cx: &mut Context<Self>) -> Vec<Subscription> {
        let mut subscriptions = Vec::new();
        // The Update button follows the updater (none in tests, which start no updater).
        if let Some(updater) = crate::updater::try_shared(cx) {
            subscriptions.push(cx.observe(&updater, |_, _, cx| cx.notify()));
        }
        // A tab's map or Time Machine turned on or off changes what its pane shows.
        let usage = disk_usage::shared(cx);
        subscriptions.push(cx.observe_in(&usage, window, |this, _, window, cx| this.follow_panes(window, cx)));
        let tm = time_machine::shared(cx);
        subscriptions.push(cx.observe_in(&tm, window, |this, _, window, cx| this.follow_panes(window, cx)));
        // Back in front: the folders on screen and instant search are looked at again, and Windows' "Animation effects",
        // "Transparency effects" and "Always show scrollbars" switches are read again (someone who turns animations off in
        // Settings comes back to a Glint that has stopped moving).
        subscriptions.push(cx.observe_window_activation(window, |_, window, cx| {
            if window.is_window_active() {
                theme::motion::sync_with_windows(cx);
                theme::glass::sync_with_windows(cx);
                theme::sync_scrollbars_with_windows(cx);
                glint_views::plugins::come_back(cx);
                Self::explorer(cx, explorer::Explorer::look_again);
                shared_model(cx).update(cx, IndexModel::look_again);
            }
            // Someone is looking: the updater hears it, and notices that waited while the window was hidden show.
            crate::updater::window_active(window, cx);
            // The light behind the window dims while another window is in front.
            cx.notify();
        }));
        // Minimized or in the tray, where it starts too, no folder that changes is read until the window shows.
        let seen = window.visibility().is_visible();
        Self::explorer(cx, |explorer, cx| explorer.set_seen(seen, cx));
        subscriptions.push(cx.observe_window_visibility(window, |_, visibility, _, cx| {
            Self::explorer(cx, |explorer, cx| explorer.set_seen(visibility.is_visible(), cx));
        }));
        // What had the keyboard is gone (the preview was hidden, or shows another view of the file): the files have it, or
        // the bar of a theme that is tried on, or no key would do anything. In a dialog, a button that went with its press
        // leaves it to what is around it, at the least the dialog, or Escape wouldn't reach it.
        subscriptions.push(cx.on_focus_lost(window, |this, window, cx| {
            if !window.has_active_dialog(cx) {
                this.take_keyboard(window, cx);
            } else if let Some(around) = window.focus_lost_restore_target(cx) {
                window.focus(&around, cx);
            }
        }));
        let workspace = cx.weak_entity();
        dialogs::gives_back(window, cx, move |window, cx| {
            workspace.update(cx, |this, cx| this.take_keyboard(window, cx)).ok();
        });
        // The explorer decides what each pane shows; the keyboard follows the active pane when it moves.
        let explorer = explorer::explorer(cx);
        subscriptions.push(cx.observe_in(&explorer, window, |this, _, window, cx| this.follow_panes(window, cx)));
        // The preview pane comes and goes with its setting (Alt+P) and the folder shown; dual split follows settings.
        subscriptions.push(cx.observe_global_in::<state::UiState>(window, |this, window, cx| {
            this.sync_preview(window, cx);
            this.sync_dual_split(cx);
            this.keep_notices_clear(cx);
        }));
        subscriptions.push(cx.subscribe_in(&explorer, window, Self::on_explorer_event));
        subscriptions
    }

    /// What the explorer tells the window.
    fn on_explorer_event(
        &mut self,
        _: &Entity<explorer::Explorer>,
        event: &ExplorerEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            ExplorerEvent::PaneFocused => self.focus_files(window, cx),
            // A folder read ahead: the window draws again (its row, its tile, a tab's or a crumb's card), and
            // nothing else is worked out again.
            ExplorerEvent::PrefetchReady => cx.notify(),
            // The open copy queue lists what didn't go.
            ExplorerEvent::Operation(OpNotice::QueueErrors { .. }) if self.shows_queue(cx) => {}
            // What the file operations tell the person, and ask first.
            ExplorerEvent::Operation(notice) => notices::show(notice, window, cx),
            ExplorerEvent::Busy(busy) => {
                notices::busy(busy, window, cx);
                if matches!(busy, BusyEvent::Ended { was_shown: true, .. }) {
                    self.queue.update(cx, CopyQueue::show_on_taskbar_again);
                }
            }
            ExplorerEvent::Ask(question) => notices::ask(question, window, cx),
            ExplorerEvent::QueueOpened => self.queue.update(cx, CopyQueue::show),
            ExplorerEvent::BatchRename(paths) => dialogs::batch_rename::open(window, cx, paths),
            ExplorerEvent::Find(notice) => notices::find(notice, window, cx),
            // Two names were changed by hand in the same way: the same is offered for the items like them.
            ExplorerEvent::RestChanged(tab) => notices::rest(*tab, window, cx),
            // Out of an archive to the other pane or the clipboard: extracted first, then copied.
            ExplorerEvent::FromArchive(job) => {
                let job = job.clone();
                Self::explorer(cx, |_, cx| explorer::Explorer::run_archive_job(job, cx).detach());
            }
            ExplorerEvent::Archive(notice) => {
                notices::archive(notice, window, cx);
                if matches!(notice, ArchiveNotice::Ended { .. }) {
                    self.queue.update(cx, CopyQueue::show_on_taskbar_again);
                }
            }
            // The menus' other actions say how they went; a few ask the window for something.
            ExplorerEvent::Action(notice) => notices::action(notice, window, cx),
            ExplorerEvent::Request(request) => self.on_request(request.clone(), window, cx),
            // Opening an item in the Recycle Bin asks for Quick Look, and another tab coming forward closes it.
            ExplorerEvent::QuickLookChanged => preview::quick_look::sync(window, cx),
            _ => {}
        }
    }

    /// Pane `pane`'s views, with what the window hears from them.
    fn build_pane(pane: usize, window: &mut Window, cx: &mut Context<Self>) -> PaneViews {
        let list = cx.new(|cx| FileList::new(pane, window, cx));
        let columns = cx.new(|cx| ColumnsView::new(pane, window, cx));
        // The Columns view draws the pane's own list between its two side columns.
        columns.update(cx, |columns, cx| columns.set_center(list.clone().into(), cx));
        let mut views = PaneViews {
            list,
            grid: cx.new(|cx| FileGrid::new(pane, window, cx)),
            this_pc: cx.new(|cx| ThisPc::new(pane, window, cx)),
            usage: cx.new(|cx| DiskUsage::new(pane, window, cx)),
            time_machine: cx.new(|cx| TimeMachineView::new(pane, window, cx)),
            columns,
            months: cx.new(|cx| GalleryMonths::new(pane, window, cx)),
            frequent: cx.new(|cx| FrequentFolders::new(pane, window, cx)),
            compare: cx.new(|cx| CompareBar::new(pane, window, cx)),
            bars: cx.new(|cx| PaneBars::new(pane, window, cx)),
            head: cx.new(|cx| PaneHead::new(pane, window, cx)),
            path: cx.new(|cx| PanePath::new(pane, window, cx)),
            subscriptions: Vec::new(),
        };
        // Where the pane draws an item, for what opens out of one (Quick Look).
        let (list, grid, this_pc) = (views.list.clone(), views.grid.clone(), views.this_pc.clone());
        stage::set_spotter(
            cx,
            pane,
            Rc::new(move |path, window, cx| match shown_in(pane, cx) {
                Some(Shown::List | Shown::Columns) => list.read(cx).spot_of(path, window),
                Some(Shown::Grid) => grid.read(cx).spot_of(path),
                Some(Shown::ThisPc) => this_pc.read(cx).spot_of(path),
                _ => None,
            }),
        );
        views
            .subscriptions
            .push(cx.subscribe_in(&views.list, window, move |this, _, event, window, cx| {
                this.on_list_event(pane, event, window, cx);
            }));
        // Items inside an archive are extracted first, then dragged as copies.
        views.subscriptions.push(
            cx.subscribe_in(&views.list, window, |_, _, event: &DragFromArchive, _, cx| {
                Self::drag_from_archive(event.paths.clone(), None, cx);
            }),
        );
        views
            .subscriptions
            .push(cx.subscribe_in(&views.grid, window, move |this, _, event, window, cx| {
                this.on_grid_event(pane, event, window, cx);
            }));
        views.subscriptions.push(
            cx.subscribe_in(&views.this_pc, window, move |this, _, event, window, cx| {
                this.on_this_pc_event(event, window, cx);
            }),
        );
        views.subscriptions.push(
            cx.subscribe_in(&views.usage, window, move |this, _, event, window, cx| {
                this.on_usage_event(pane, event, window, cx);
            }),
        );
        views.subscriptions.push(
            cx.subscribe_in(&views.time_machine, window, move |_, _, event, window, cx| {
                Self::on_time_machine_event(event, window, cx);
            }),
        );
        // A right-click on a frequent folder: the shared folder menu, as on This PC's tiles.
        views.subscriptions.push(cx.subscribe_in(
            &views.frequent,
            window,
            |this, _, event: &FrequentFoldersEvent, window, cx| match event {
                FrequentFoldersEvent::ContextMenu { path, position, shift } => this.menus.update(cx, |menus, cx| {
                    menus.open_place_menu(path, *position, *shift, window, cx);
                }),
            },
        ));
        // A folder of the path over the pane has the same menu.
        views.subscriptions.push(cx.subscribe_in(
            &views.path,
            window,
            |this, _, PanePathEvent::FolderMenu { folder, at }: &PanePathEvent, window, cx| {
                this.menus
                    .update(cx, |menus, cx| menus.open_folder_menu(folder, *at, window, cx));
            },
        ));
        // The pane's head has the menu of the empty part beside the files.
        views.subscriptions.push(cx.subscribe_in(
            &views.head,
            window,
            move |this, _, PaneHeadEvent::FolderMenu { at, shift }: &PaneHeadEvent, window, cx| {
                this.menus.update(cx, |menus, cx| {
                    menus.open_background_menu(pane, Some(*at), *shift, window, cx);
                });
            },
        ));
        // A month chosen beside the Gallery starts at the top of the files.
        let (list, grid) = (views.list.clone(), views.grid.clone());
        views.subscriptions.push(cx.subscribe(
            &views.months,
            move |_, _, GalleryMonthsEvent::Go(first): &GalleryMonthsEvent, cx| {
                let first = first.clone();
                if shown_in(pane, cx) == Some(Shown::Grid) {
                    grid.update(cx, |grid, cx| grid.bring_to_top(first, cx));
                } else {
                    list.update(cx, |list, cx| list.bring_to_top(first, cx));
                }
            },
        ));
        views
    }

    /// Makes the views of the panes on screen that have none yet, and lets go of what the others have.
    fn keep_panes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (shown, fronts) = {
            let explorer = explorer::explorer(cx).read(cx);
            (explorer.on_screen(), Self::fronts(explorer))
        };
        // Only a pane that comes beside what is there arrives. With another tab in front they are simply there.
        let same_tab = self.tiled.fronts.iter().zip(&fronts).all(|(before, now)| before == now);
        let arrives = self.has_shown() && same_tab;
        for pane in (0..self.panes.len()).filter(|pane| !shown.contains(pane)) {
            if self.panes[pane].views.is_some() {
                // The views are let go of as they are at start, with what they observed (each of them follows the
                // explorer). The pane's spotter holds them until it is replaced.
                self.panes[pane] = PaneSlot::default();
                stage::set_spotter(cx, pane, Rc::new(|_, _, _| None));
            }
        }
        for pane in shown {
            if self.panes.len() <= pane {
                self.panes.resize_with(pane + 1, PaneSlot::default);
            }
            if self.panes[pane].views.is_none() {
                self.panes[pane].views = Some(Self::build_pane(pane, window, cx));
                self.tiled.arrivals += 1;
                self.panes[pane].came = arrives.then_some(self.tiled.arrivals);
            }
        }
    }

    /// The tab in front of each list of tabs that is on screen.
    fn fronts(explorer: &explorer::Explorer) -> Vec<explorer::TabId> {
        let front = |pane: &usize| explorer.panes().get(*pane).map(|pane| pane.active);
        explorer.lists().iter().filter_map(front).collect()
    }

    /// Whether the window has drawn a folder that was read.
    fn has_shown(&self) -> bool {
        let ready = |slot: &PaneSlot| slot.stage.showing.as_ref().is_some_and(|showing| showing.ready);
        self.panes.iter().any(ready)
    }

    /// Pane `pane`'s views, while it is on screen.
    fn views(&self, pane: usize) -> Option<&PaneViews> {
        self.panes.get(pane)?.views.as_ref()
    }

    /// Whether the copy queue still has a copy or move going (quitting asks first).
    pub(crate) fn copy_queue_running(&self, cx: &App) -> bool {
        self.queue.read(cx).running()
    }

    /// The window is put away: what plays in the preview pane and in Quick Look pauses, what is being measured stops
    /// (folder sizes, disk-usage maps and Clean up's look), and the passwords of archives are forgotten.
    pub(crate) fn put_away(&self, cx: &mut App) {
        if let Some(preview) = &self.preview {
            preview.update(cx, |preview, cx| preview.pause(cx));
        }
        preview::look::pause(cx);
        preview::quick_look::leave_with_main(cx);
        explorer::explorer(cx).update(cx, |explorer, cx| {
            explorer.stop_all_sizes();
            explorer.forget_passwords(cx);
        });
        disk_usage::shared(cx).update(cx, disk_usage::model::Usage::stop_all);
        glint_core::cleanup::cancel_cleanup(dialogs::cleanup::LANE);
    }

    /// The copy queue, which tells of each job as it changes.
    pub(crate) fn copy_queue(&self) -> &Entity<CopyQueue> {
        &self.queue
    }

    /// The explorer changed: a grid that went out of sight lets its thumbnails go, and the window redraws.
    fn follow_panes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.keep_panes(window, cx);
        self.sync_dual_split(cx);
        self.keep_dual_split(cx);
        let active = explorer::explorer(cx).read(cx).active_pane();
        for pane in 0..self.panes.len() {
            let (before, now) = (self.panes[pane].shown, shown_in(pane, cx));
            // The view with the keyboard gave way to another (the list to its map, This PC to a folder): the new
            // one takes it, or the keys would go nowhere until a click.
            if pane == active && now != before && self.view_focused(pane, before, window, cx) {
                cx.defer_in(window, Workspace::focus_files);
            }
            let slot = &mut self.panes[pane];
            slot.shown = now;
            if let Some(views) = &slot.views {
                if before == Some(Shown::Grid) && now != Some(Shown::Grid) {
                    slot.tiles_left = views.grid.read(cx).tiles();
                    views.grid.update(cx, FileGrid::pause);
                }
                // The Columns view draws the list too: going between the two keeps it.
                let lists = |shown: Option<Shown>| shown.is_some_and(Shown::draws_list);
                if lists(before) && !lists(now) {
                    views.list.update(cx, FileList::pause);
                }
            }
        }
        self.sync_readmes(cx);
        // The command bar's Folder sizes says Stop while they are measured.
        let sizing = explorer::explorer(cx).read(cx).is_sizing();
        if sizing != self.sizing {
            self.sizing = sizing;
            self.command_bar
                .update(cx, |bar, cx| bar.set_folder_sizes_running(sizing, cx));
        }
        self.sync_preview(window, cx);
        cx.notify();
    }

    /// Each pane's README card, above the files: the setting on, a folder on a drive read from disk (not from the
    /// index), no search, no map, and a README in it. A window that answers a dialog keeps its room for the files.
    fn sync_readmes(&mut self, cx: &mut Context<Self>) {
        let show = state::settings(cx).folder.show_readme && self.dialog.is_none();
        for (pane, slot) in self.panes.iter_mut().enumerate() {
            let listing = {
                let explorer = explorer::explorer(cx);
                let explorer = explorer.read(cx);
                explorer
                    .pane_tab(pane)
                    .filter(|tab| {
                        show && explorer.is_on_screen(pane)
                            && tab.find.is_none()
                            && tab.location.is_folder_path()
                            && !disk_usage::shows(cx, tab.id)
                    })
                    .and_then(|tab| tab.listing.as_ref())
                    .filter(|listing| !listing.from_index)
                    .map(|listing| listing.entries.clone())
            };
            let wanted: Option<FileEntry> = listing.and_then(|entries| match &slot.readme_found {
                Some((seen, found))
                    if seen.strong_count() > 0
                        && std::ptr::addr_eq(std::sync::Weak::as_ptr(seen), std::sync::Arc::as_ptr(&entries)) =>
                {
                    found.clone()
                }
                _ => {
                    let found = readme::readme_of(&entries).cloned();
                    slot.readme_found = Some((std::sync::Arc::downgrade(&entries), found.clone()));
                    found
                }
            });
            match wanted {
                Some(entry) => {
                    let path = entry.path.clone();
                    match &slot.readme {
                        // The card re-reads only what changed: the path, or the file's date.
                        Some((_, card)) => card.update(cx, |card, cx| card.set_entry(entry, cx)),
                        None => {
                            slot.readme = Some((path.clone(), cx.new(|cx| ReadmeCard::new(entry, cx))));
                        }
                    }
                    // Kept in step with what the card shows, so the next look compares the same file.
                    if let Some((kept, _)) = slot.readme.as_mut() {
                        *kept = path;
                    }
                }
                None => slot.readme = None,
            }
        }
    }

    /// Whether pane `pane`'s view `shown` has the keyboard. The window keeps it for a pane that has shown nothing yet
    /// (see `focus_files`).
    fn view_focused(&self, pane: usize, shown: Option<Shown>, window: &Window, cx: &App) -> bool {
        let Some(views) = self.views(pane) else {
            return false;
        };
        match shown {
            Some(Shown::List | Shown::Columns) => views.list.focus_handle(cx).contains_focused(window, cx),
            Some(Shown::Grid) => views.grid.read(cx).focus_handle().contains_focused(window, cx),
            Some(Shown::DiskUsage) => views.usage.read(cx).focus_handle().contains_focused(window, cx),
            Some(Shown::TimeMachine) => views.time_machine.read(cx).focus_handle().contains_focused(window, cx),
            Some(Shown::Plugin) => self.plugin_pages.read(cx).has_focus(window, cx),
            Some(Shown::ThisPc) | None => self.focus.is_focused(window) || views.this_pc.read(cx).has_focus(window),
        }
    }

    /// Makes or drops the preview pane as its setting and the folder shown say (`preview::should_show`), and as there is
    /// room for it.
    fn sync_preview(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let wanted = state::settings(cx).preview.show_preview_pane;
        let asked = !std::mem::replace(&mut self.beside.preview_wanted, wanted) && wanted;
        let in_sidebar = preview::is_in_sidebar(cx);
        let moved = std::mem::replace(&mut self.beside.preview_in_sidebar, in_sidebar) != in_sidebar;
        let shows = preview::should_show(cx) && self.has_room_for_preview(window, cx);
        match (shows, self.preview.is_some()) {
            (true, false) => {
                self.preview = Some(cx.new(|cx| PreviewPane::new(window, cx)));
                self.beside.preview_came = asked && self.has_shown();
                cx.notify();
            }
            (false, true) => {
                self.preview = None;
                cx.notify();
            }
            // Moved to its other place, it comes there as one that was asked for does.
            (true, true) if moved => {
                self.beside.preview_came = self.has_shown();
                cx.notify();
            }
            _ => {}
        }
    }

    /// Has two panes share their room as `settings.dual_split` says, whenever something else changed it there.
    fn sync_dual_split(&mut self, cx: &mut Context<Self>) {
        let now = state::settings(cx).dual_split;
        if !same_split(now, self.dual_split_seen) {
            self.dual_split_seen = now;
            explorer::explorer(cx).update(cx, |explorer, cx| explorer.set_first_share(now, cx));
            cx.notify();
        }
    }

    /// Has Settings keep how the two panes of dual-pane view share their room, for what reads it there: a workspace kept
    /// under a name, and the next window. Not while the seam between them is held.
    fn keep_dual_split(&mut self, cx: &mut Context<Self>) {
        let explorer = explorer::explorer(cx).read(cx);
        if self.mosaic.is_resizing() || !explorer.is_dual() || explorer.on_screen().len() != 2 {
            return;
        }
        // Half is no split to keep: nothing is uneven then.
        let share = explorer.first_share().filter(|share| (share - 0.5).abs() > 0.002);
        if !same_split(state::settings(cx).dual_split, share) {
            self.dual_split_seen = share;
            state::update(cx, |settings| settings.dual_split = share);
        }
    }

    /// Gives the keyboard to what has it while nothing else asks for it: the bar of a theme that is tried on, or the files.
    pub(super) fn take_keyboard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.focus_trial(window, cx) {
            self.focus_files(window, cx);
        }
    }

    /// Gives the keyboard to the active pane's file view (the list, the grid, the map, or This PC), or to the plugin's
    /// page there. The gallery of themes has it instead while it has all of the window.
    pub(crate) fn focus_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.focus_gallery(window, cx) {
            return;
        }
        let pane = explorer::explorer(cx).read(cx).active_pane();
        let Some(views) = self.views(pane) else {
            window.focus(&self.focus, cx);
            return;
        };
        match shown_in(pane, cx) {
            Some(Shown::DiskUsage) => {
                let handle = views.usage.read(cx).focus_handle().clone();
                window.focus(&handle, cx);
            }
            Some(Shown::TimeMachine) => {
                let handle = views.time_machine.read(cx).focus_handle().clone();
                window.focus(&handle, cx);
            }
            Some(Shown::Grid) => views.grid.update(cx, |grid, cx| grid.focus(window, cx)),
            Some(Shown::List | Shown::Columns) => views.list.update(cx, |list, cx| list.focus(window, cx)),
            Some(Shown::Plugin) => {
                if let Some(plugin_tab) = self.plugin_pages.read(cx).in_pane(pane, cx).cloned() {
                    plugin_tab.update(cx, |plugin_tab, cx| plugin_tab.focus(window, cx));
                } else {
                    window.focus(&self.focus, cx);
                }
            }
            Some(Shown::ThisPc) => views.this_pc.update(cx, |page, cx| page.focus(window, cx)),
            None => window.focus(&self.focus, cx),
        }
    }

    /// Whether the active pane's files have the keyboard themselves, and not a control among them, while there is another
    /// pane to go to.
    fn has_files_beside_others(&self, window: &Window, cx: &App) -> bool {
        let explorer = explorer::explorer(cx).read(cx);
        explorer.is_split()
            && self.views(explorer.active_pane()).is_some_and(|views| {
                views.list.focus_handle(cx).is_focused(window)
                    || views.grid.read(cx).focus_handle().is_focused(window)
                    || views.usage.read(cx).focus_handle().is_focused(window)
            })
    }

    /// Makes the window a drop target; what is dragged over it goes to the views as GPUI's file drops (drops.rs).
    fn take_drops(window: &Window, cx: &App) -> Option<dragdrop::DropTarget> {
        let hwnd = core_bridge::hwnd_of(window)?;
        match dragdrop::register(hwnd, crate::drops::dispatch, window, cx) {
            Ok(target) => Some(target),
            Err(error) => {
                glint_core::crash::note(format_args!("the window won't take dropped files: {error}"));
                None
            }
        }
    }

    /// Runs `act` on the explorer model.
    fn explorer(cx: &mut App, act: impl FnOnce(&mut explorer::Explorer, &mut Context<explorer::Explorer>)) {
        explorer::explorer(cx).update(cx, act);
    }

    /// The mouse's side buttons (Mouse 4 Back, Mouse 5 Forward) walk the folder history of the pane under the
    /// pointer, or the active pane's when the pointer is elsewhere.
    fn side_button(pane: Option<usize>, direction: NavigationDirection, cx: &mut App) {
        Self::explorer(cx, |e, cx| {
            if let Some(pane) = pane {
                e.focus_pane(pane, cx);
            }
            match direction {
                NavigationDirection::Back => e.go_back(cx).detach(),
                NavigationDirection::Forward => e.go_forward(cx).detach(),
            }
        });
    }
}

/// Opens the main window, hidden: start-up puts it where it was last time and then shows it (or leaves it in
/// the tray), so it never flashes up somewhere else first. Mica material, minimum size, the title bar the kit
/// draws. Returns the window and its workspace.
///
/// # Errors
///
/// Any error from GPUI opening the window.
pub(crate) fn open_main_window(cx: &mut App) -> Result<(AnyWindowHandle, Entity<Workspace>)> {
    // A window that answers a program's dialog has its title, and is never minimized on its own: it goes with the
    // program's window. It is put over the dialog before it is shown (`startup::dialog`).
    let (title, (width, height), (least_width, least_height), minimizable) =
        match crate::platform::file_dialog::asked(cx).map(answer_bar::title_of) {
            Some(title) => (title, (980., 640.), (620., 420.), false),
            None => ("Glint".into(), (1240., 780.), (520., 360.), true),
        };
    // In the display's pixels: the interface's size is the window's once it is there.
    let grown = interface_size::times();
    let bounds = Bounds::centered(None, size(px(width) * grown, px(height) * grown), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(TitlebarOptions {
            title: Some(title),
            ..TitleBar::title_bar_options()
        }),
        window_background: theme::window_background(cx),
        window_min_size: Some(size(px(least_width), px(least_height))),
        is_minimizable: minimizable,
        show: false,
        ..TitleBar::window_options()
    };
    let options = if crate::perf::kept() {
        // Measured, it draws as often behind another window as in front: what is in front isn't what is measured.
        WindowOptions {
            inactive_frame_interval: None,
            ..options
        }
    } else {
        options
    };
    let (window, workspace) = open_window(options, cx, |window, cx| {
        interface_size::apply(window, cx);
        cx.new(|cx| Workspace::new(window, cx))
    })?;
    window.update(cx, |_, window, cx| theme::uncover(window, cx))?;
    Ok((window, workspace))
}

/// Whether two splits of the panes, as Settings keep them, are the same one.
pub(super) fn same_split(a: Option<f64>, b: Option<f64>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => (a - b).abs() <= 1e-4,
        (None, None) => true,
        _ => false,
    }
}
