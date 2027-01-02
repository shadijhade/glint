//! The status bar under the file list: counts, the selection, how the folder was read and shown, the folder's
//! breakdown by kind, the search run, and instant search's state.
//!
//! The bar follows the active tab and keeps no copy of the explorer's state: `summary::Summary` is worked out
//! when the explorer changes. Instant search is read through [`index`], which asks glint-core in the background.
//!
//! The bar is the dock at the foot of the sheet: counts at the start edge, the work line at the end, and the
//! commands' island over the middle. The window says how much room each end has ([`StatusBar::ends`]), and each end
//! drops its least important words first. Where the island isn't between them the start goes on until it meets the end.
//! Alone in a window (tests), the bar goes by the window's width.

mod activity;
pub mod chips;
pub mod index;
mod notice;
mod pieces;
pub mod sentence;
pub(crate) mod summary;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_aware;
#[cfg(test)]
mod tests_notice;

use crate::components::file_grid::thumbnail::{self, Thumbnails};
use crate::components::shortened::width_at;
use crate::explorer::{self, Explorer};
use crate::kit::prelude::*;
use crate::{clipboard, i18n, state, t, theme};
use glint_model::entries::FileEntry;
use glint_model::format::plural;
use glint_model::paths::into_text;
use glint_model::store::StatusDates;
use index::{Index, IndexModel, Volume};
use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};
use summary::{Summary, Thumbs, Work, stages, thumbs_line, thumbs_stage};

/// The bar's height: the dock's, at the foot of the sheet (the commands' island sits over its middle).
pub const HEIGHT: Pixels = px(52.);
/// The widths the bar drops words at, in rems.
const TWO_XS: f32 = 18.;
const MEDIUM: f32 = 28.;
const LARGE: f32 = 32.;
const EXTRA_LARGE: f32 = 36.;
/// How many kinds the popover lists as chips.
const CHIPS: usize = 6;
/// How wide the two buttons for the view are at the bar's end, with what keeps them from the words, in rems.
const VIEWS: f32 = 3.25;
/// How long the room of the line under what is selected is kept while nothing is known to say there. Aware
/// looks into a folder once the selection has settled, and most answer within this.
const LINE_WAIT: Duration = Duration::from_millis(400);
/// How long it is kept while Aware is still looking into what is selected (a slow drive).
const LINE_WAIT_LOOKING: Duration = Duration::from_secs(2);

pub use chips::Insight;

/// What the bar tells the window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StatusBarEvent {
    /// The chip at the dock's end was pressed: the window shows what it points at (Recent changes for
    /// `Changing`, the files themselves for `Since`, Disk usage for `NearlyFull`).
    Insight(Insight),
}

/// The room that the window gives the bar's two ends in the dock.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Ends {
    /// How wide each may be, in pixels. Zero while the bar has its whole width to itself.
    pub each: f32,
    /// The commands' island isn't between them: the start has all that the end leaves.
    pub meet: bool,
}

/// The last two values of a number that rolls to its new value: where the roll starts, and where it is going.
#[derive(Clone, Copy, Debug, Default)]
struct Rolled {
    to: Option<u64>,
    from: u64,
}

/// Where the size and the files inside roll from and to, when each is known.
type Rolls = (Option<(u64, u64)>, Option<(u64, u64)>);

impl Rolled {
    /// The number drawn now is `to`: a new one rolls from the one drawn before; none at all forgets the roll.
    fn step(&mut self, to: Option<u64>) -> Option<(u64, u64)> {
        let Some(value) = to else {
            *self = Rolled::default();
            return None;
        };
        if self.to != Some(value) {
            self.from = self.to.unwrap_or(value);
            self.to = Some(value);
        }
        Some((self.from, value))
    }
}

/// The line under what is selected, in the dock's two lines.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Line {
    /// Its room is kept though nothing stands there yet.
    kept: bool,
    /// How far under their place the words are drawn, on their way to it.
    lift: Pixels,
}

/// The status bar: a GPUI entity the workspace places at the bottom of the window.
pub struct StatusBar {
    explorer: Entity<Explorer>,
    index: Entity<IndexModel>,
    /// The index's last answer, copied from the model when it changes (so a frame doesn't clone it).
    index_info: Option<Index>,
    summary: Summary,
    /// The selected entries, while there are between one and `sentence::MOST` of them: what the dock's words look
    /// into. Empty otherwise (a big selection costs the bar nothing).
    selected: Vec<FileEntry>,
    /// The folder shown, when the dock's end may say something about it (empty on This PC, in a search's results,
    /// in an archive, on a remote…).
    folder: String,
    /// The weight of the selection and the files inside it, as last drawn: where their next roll starts.
    rolled_size: Rolled,
    rolled_inside: Rolled,
    /// Since when what is selected, on its own line beside the island, has had nothing under it, and the task
    /// that draws the bar again when the room kept for a line may be given up. None once another selection is
    /// made.
    bare: Option<(Instant, Task<()>)>,
    /// The room of the line under what is selected was given up: nothing came there in time. What is selected
    /// then stays in the bar's middle until a line does come.
    line_gone: bool,
    /// The chip at the dock's end is a tab stop.
    insight_focus: FocusHandle,
    /// The selection's counts, kept from one change of the explorer to the next.
    counted: summary::SelectedCount,
    /// The explorer changed since the summary was made.
    dirty: bool,
    /// Counts the folders (and their times to screen) that arrived: the work line fades in once for each.
    arrived: u64,
    /// The "What's in this folder" popover is open.
    details_open: bool,
    /// The popover of "Changing now" (`activity.rs`).
    feed: activity::Feed,
    /// The "Order frozen" chip is a tab stop.
    frozen_focus: FocusHandle,
    /// Where the last press outside the popover landed. The click that follows that press, on the same spot, is
    /// the press closing the popover, so it doesn't open it again.
    dismissed_at: Option<Point<Pixels>>,
    details_focus: FocusHandle,
    /// The file grid's thumbnails: the bar reads the tab's burst from them.
    thumbs: Entity<Thumbnails>,
    /// One focus handle per segment of the breakdown, so the keyboard can reach them (kept across frames).
    segment_focus: Vec<FocusHandle>,
    /// In the dock: the room of the bar's two ends (the window says, each frame).
    ends: Rc<Cell<Ends>>,
    /// The notices, where they are on the bar.
    notices: notice::Notices,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<StatusBarEvent> for StatusBar {}

impl StatusBar {
    /// Where the window says what room the bar's two ends have.
    pub fn ends(&self) -> Rc<Cell<Ends>> {
        self.ends.clone()
    }
}

/// Start-up: the status bars read instant search through glint-core. Call after `core_bridge::init`.
pub fn init(cx: &mut App) {
    index::init(cx);
}

/// [`init`] with an index source of your own (tests, tools).
#[cfg(test)]
pub fn init_with(cx: &mut App, source: index::Source) {
    index::init_with(cx, source);
}

impl StatusBar {
    /// A status bar for the active tab, reading instant search from the source [`init`] set. The explorer must
    /// exist (`explorer::init`).
    pub fn new(_window: &mut Window, cx: &mut Context<Self>) -> Self {
        let explorer = explorer::explorer(cx);
        let model = index::shared_model(cx);
        let thumbs = thumbnail::thumbnails(cx);
        let usage = crate::components::disk_usage::shared(cx);
        let mut subscriptions = vec![
            // Any change to the explorer may change what the bar says; the summary is made on the next frame.
            cx.observe(&explorer, |this: &mut Self, _, cx| {
                this.dirty = true;
                cx.notify();
            }),
            cx.subscribe(
                &explorer,
                |this: &mut Self, _, event: &explorer::ExplorerEvent, cx| match event {
                    // Recording the nav timing emits `ShownTimed` rather than notifying every Explorer observer.
                    explorer::ExplorerEvent::ShownTimed(_) => {
                        this.dirty = true;
                        cx.notify();
                    }
                    // Another folder shows its sizes from the index, which may have read its drive by now.
                    explorer::ExplorerEvent::ListingChanged { same: false, .. } => {
                        this.index.update(cx, IndexModel::look_again);
                    }
                    _ => {}
                },
            ),
            // The map's measuring and its time, for the work line while a tab shows it.
            cx.observe(&usage, |_, _, cx| cx.notify()),
            cx.observe(&model, |this: &mut Self, model, cx| {
                this.index_info = model.read(cx).info().cloned();
                cx.notify();
            }),
            // A thumbnail that arrives changes the thumbnails' line.
            cx.observe(&thumbs, |_: &mut Self, _, cx| cx.notify()),
        ];
        // What Aware found out about the selection, and the folder's changes: the words and the chip follow.
        if let Some(aware) = crate::aware::try_shared(cx) {
            subscriptions.push(cx.observe(&aware, |_: &mut Self, _, cx| cx.notify()));
        }
        // A bar made once the model has answered starts from that answer, as the model won't say it again.
        let index_info = model.read(cx).info().cloned();
        StatusBar {
            explorer,
            index: model,
            index_info,
            summary: Summary::default(),
            selected: Vec::new(),
            folder: String::new(),
            rolled_size: Rolled::default(),
            rolled_inside: Rolled::default(),
            insight_focus: cx.focus_handle().tab_stop(true),
            counted: summary::SelectedCount::default(),
            dirty: true,
            arrived: 0,
            details_open: false,
            feed: activity::Feed::new(cx),
            frozen_focus: cx.focus_handle().tab_stop(true),
            dismissed_at: None,
            details_focus: cx.focus_handle(),
            thumbs,
            segment_focus: Vec::new(),
            bare: None,
            line_gone: false,
            ends: Rc::default(),
            notices: notice::Notices::new(cx),
            _subscriptions: subscriptions,
        }
    }

    /// Makes the summary from the explorer's active tab (`Summary::of`). A tab change closes the popover.
    fn refresh_summary(&mut self, cx: &App) {
        let _span = crate::perf::span("status summary");
        let summary = {
            let explorer = self.explorer.read(cx);
            let tab = explorer.active_tab();
            let sizes = tab.and_then(|tab| explorer.size_run(&tab.location));
            let mut summary = Summary::of_counted(tab, explorer.drives().len(), sizes, &mut self.counted);
            let page = tab
                .and_then(explorer::Tab::plugin_place)
                .and_then(|place| explorer.page_at(place));
            if let Some((plugin, _)) = page {
                summary.page_of = Some(SharedString::new(plugin.title()));
            }
            summary
        };
        // A folder shown (a new tab, a new place, a new time to screen) is news; a selection is not.
        if summary.tab != self.summary.tab || summary.shown_in.to_bits() != self.summary.shown_in.to_bits() {
            self.arrived += 1;
        }
        if summary.tab != self.summary.tab {
            self.details_open = false;
            self.feed.close();
        }
        // The entries the words look into, and the folder the chip may speak of.
        let before = std::mem::take(&mut self.selected);
        (self.selected, self.folder) = match self.explorer.read(cx).active_tab() {
            Some(tab) => {
                let chosen = if (1..=sentence::MOST).contains(&summary.selected) {
                    tab.rows.chosen(&tab.selection).into_iter().cloned().collect()
                } else {
                    Vec::new()
                };
                let folder =
                    if summary.rights.writable && summary.has_listing && !summary.this_pc && summary.find.is_none() {
                        // The chip speaks of the folder as text.
                        tab.location.text().into_owned()
                    } else {
                        String::new()
                    };
                (chosen, folder)
            }
            None => (Vec::new(), String::new()),
        };
        // Another selection: what is known of it has its moment to come (`line_awaited`).
        if !before
            .iter()
            .map(|entry| &entry.path)
            .eq(self.selected.iter().map(|entry| &entry.path))
        {
            self.bare = None;
        }
        self.summary = summary;
        self.dirty = false;
    }

    /// Whether the room of the line under what is selected is kept though nothing stands there (`lines` is
    /// `Some(false)`, see [`Self::lines_of`]): for a moment after the selection is made, in which what is known
    /// of a folder usually comes. Given up at once, what is selected went down and came up again on every folder
    /// the selection passed. Once it was kept for nothing it is not kept again until a line has come: where
    /// nothing is found out about folders, what is selected stays in the bar's middle.
    fn line_awaited(&mut self, lines: Option<bool>, cx: &mut Context<Self>) -> bool {
        if lines != Some(false) {
            (self.bare, self.line_gone) = (None, false);
            return false;
        }
        let Some(aware) = crate::aware::try_shared(cx).filter(|_| !self.line_gone) else {
            self.line_gone = true;
            return false;
        };
        let now = cx.background_executor().now();
        let (since, _) = self.bare.get_or_insert_with(|| {
            // Drawn again when the room may be given up.
            let over = cx.spawn(async move |bar, cx| {
                for wait in [LINE_WAIT, LINE_WAIT_LOOKING.saturating_sub(LINE_WAIT)] {
                    cx.background_executor().timer(wait).await;
                    if bar.update(cx, |_, cx| cx.notify()).is_err() {
                        return;
                    }
                }
            });
            (now, over)
        });
        let waited = now.saturating_duration_since(*since);
        let looking = || {
            let aware = aware.read(cx);
            self.selected.iter().any(|entry| aware.settling(entry))
        };
        self.line_gone = waited >= LINE_WAIT && (waited >= LINE_WAIT_LOOKING || !looking());
        !self.line_gone
    }

    /// The first click of the press that closes the popover is the press's own, so it does nothing else.
    fn toggle_details(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let closed_by_this_press = self.dismissed_at.take() == Some(at);
        if self.details_open {
            self.details_open = false;
        } else if !closed_by_this_press {
            self.details_open = true;
            window.focus(&self.details_focus, cx);
        }
        cx.notify();
    }

    /// A filter chip: shows only that kind, or everything again if the box already shows it.
    fn toggle_category(&mut self, query: &str, cx: &mut Context<Self>) {
        if query.is_empty() {
            return;
        }
        let next = if self.summary.filter.trim() == query {
            String::new()
        } else {
            query.to_string()
        };
        self.explorer
            .update(cx, |explorer, cx| explorer.set_filter(&next, None, cx));
        self.details_open = false;
        cx.notify();
    }

    /// "Show everything again": clears the search box's filter.
    fn show_everything(&mut self, cx: &mut Context<Self>) {
        self.explorer
            .update(cx, |explorer, cx| explorer.set_filter("", None, cx));
        self.details_open = false;
        cx.notify();
    }

    /// A small tinted button with a picture and a word (the X-Ray, Rename and Zip buttons): in the accent color when
    /// `primary`, else in the plain tint Copy paths has.
    fn tinted(
        id: &'static str,
        glyph: IconName,
        label: SharedString,
        tip: SharedString,
        primary: bool,
        t: &theme::Tokens,
        cx: &mut Context<Self>,
    ) -> Button {
        let variant = if primary {
            ButtonCustomVariant::new(cx)
                .color(tint(t.primary, 0.1))
                .foreground(t.primary)
                .hover(tint(t.primary, 0.2))
                .active(tint(t.primary, 0.2))
        } else {
            ButtonCustomVariant::new(cx)
                .color(t.foreground.opacity(0.06))
                .foreground(t.foreground.opacity(0.85))
                .hover(t.accent)
                .active(t.accent)
        };
        Button::new(id)
            .custom(variant)
            .compact()
            .tooltip(tip)
            .accessibility_label(label.clone())
            .child(
                row_start()
                    .items_center()
                    .gap(space(1.))
                    .text_size(theme::size::XXS)
                    .font_weight(FontWeight::MEDIUM)
                    .child(icon(glyph).size_3())
                    .child(label),
            )
    }

    /// The active tab's selected paths, in row order, as text: what the buttons hand them to takes text.
    fn selected_paths(&self, cx: &App) -> Vec<String> {
        self.explorer
            .read(cx)
            .selected_paths()
            .into_iter()
            .map(into_text)
            .collect()
    }

    /// File X-Ray of the one selected file: what "File X-Ray" in its menu opens.
    fn xray(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(path) = self.selected_paths(cx).first().cloned() {
            crate::dialogs::xray::open(window, cx, path);
        }
    }

    /// The batch rename dialog for the selected items: what F2 opens with several selected.
    fn rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let paths = self.selected_paths(cx);
        crate::dialogs::batch_rename::open(window, cx, &paths);
    }

    /// A zip of the selected items beside them: what "Compress to > Zip file" does.
    fn zip(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let paths = self.selected_paths(cx);
        if paths.is_empty() {
            return;
        }
        self.explorer.update(cx, |e, cx| {
            e.compress(paths, explorer::CompressFormat::Zip, None, cx).detach();
        });
    }

    /// Copies the selected paths, one to a line (Copy paths).
    fn copy_paths(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let paths = self.selected_paths(cx);
        let count = paths.len();
        let text = paths.join("\r\n");
        let notice = match clipboard::copy_text(cx, text) {
            Ok(()) => Notification::success(copied_paths(count)),
            Err(clipboard::NotCopied) => clipboard::not_copied(if count == 1 {
                t!("Couldn't copy the path")
            } else {
                t!("Couldn't copy the paths")
            }),
        };
        window.push_notification(notice, cx);
    }
}

/// How wide the window is, in the steps the bar drops words at.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Room {
    Narrow,
    TwoXs,
    Medium,
    Large,
    ExtraLarge,
}

impl Room {
    /// The widest step whose width, in rems (`steps`, ascending), `fits`.
    fn widest(steps: [f32; 4], fits: impl Fn(f32) -> bool) -> Self {
        let [two_xs, medium, large, extra_large] = steps;
        if fits(extra_large) {
            Room::ExtraLarge
        } else if fits(large) {
            Room::Large
        } else if fits(medium) {
            Room::Medium
        } else if fits(two_xs) {
            Room::TwoXs
        } else {
            Room::Narrow
        }
    }
}

/// How much the bar's end says of how the folder was read. What comes last goes first where there is little room.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Told {
    /// Nothing, and no time on hover either: Settings leave the times out.
    Never,
    /// Nothing: its picture alone.
    Nothing,
    /// How long it was until the folder was shown.
    Shown,
    /// And how it was read.
    Read,
    /// And how the thumbnails came.
    Thumbs,
    /// And how its sizes were measured.
    Sized,
}

/// The window's width, as the widths the bar drops words at.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Wide {
    room: Room,
    /// What the end has room for of how the folder was read, each part whole.
    told: Told,
    /// The start has room for words at all.
    words: bool,
    /// It has room on one line for what the folder has, what is selected and what that weighs.
    sentence: bool,
    /// How wide each end is beside the island, in pixels: words longer than it end in an ellipsis. Zero when
    /// the bar is not in the dock.
    side: f32,
    /// It is the start's, which ends where it meets the bar's other end and not at `side`.
    meets: bool,
}

/// The room, in rems, from which the whole sentence of a selection is on one line: it is half as long again in German as
/// in English.
const ONE_LINE: f32 = 24.;

impl Wide {
    /// Whether the window is at least as wide as `room`.
    fn reaches(self, room: Room) -> bool {
        self.room >= room
    }

    /// The bar's ends are in the dock, with the commands' island: what acts on the selection is there, not here.
    fn is_docked(self) -> bool {
        self.side > 0.
    }

    /// What fits at one end of the dock, `side` pixels wide: the counts from 3.5 rem (under it, no words: a cut
    /// word says less than none), how the folder was read in short from 8, X-Ray and the index's progress
    /// from 13, how the thumbnails came from 15, the whole sentence of a selection on one line from [`ONE_LINE`], how the
    /// folder's sizes were measured from 28.
    fn beside(side: f32, window: &Window) -> Self {
        let rem = f32::from(window.rem_size());
        let at = |rems: f32| side >= rem * rems;
        let room = Room::widest([6., 13., 15., 28.], at);
        Wide {
            room,
            told: if at(8.) { Self::tells(room) } else { Told::Nothing },
            words: at(3.5),
            sentence: at(ONE_LINE),
            side,
            meets: false,
        }
    }

    /// What fits at the start while the island isn't between it and the end: it has all that the end leaves. How wide the
    /// end is goes by what it mostly says, not by what it says just now: the words would go from one line to two and back
    /// with it. They are on one line once there is room for the `dates` too that are to be said, as those are left out
    /// first.
    fn up_to_the_end(self, dates: StatusDates, window: &Window) -> Self {
        /// How wide the end is, in rems: its picture alone, or with it how long the folder took.
        const PICTURE: f32 = 2.;
        const TIMES: f32 = 15.;
        /// And a date on the line.
        const DATE: f32 = 11.;
        let rem = f32::from(window.rem_size());
        let end = if self.told > Told::Nothing { TIMES } else { PICTURE };
        let start = 2. * self.side - (rem * end).min(self.side);
        let dates = DATE * (f32::from(u8::from(dates.created)) + f32::from(u8::from(dates.modified)));
        Wide {
            told: self.told,
            sentence: start >= rem * (ONE_LINE + dates),
            side: self.side,
            meets: true,
            ..Self::beside(start, window)
        }
    }

    fn of(window: &Window) -> Self {
        let width = window.viewport_size().width;
        let rem = window.rem_size();
        let at = |rems: f32| width >= rem * rems;
        let room = Room::widest([TWO_XS, MEDIUM, LARGE, EXTRA_LARGE], at);
        Wide {
            room,
            told: Self::tells(room),
            words: true,
            sentence: true,
            side: 0.,
            meets: false,
        }
    }

    /// What is said at most of how the folder was read where there is so much `room`.
    const fn tells(room: Room) -> Told {
        match room {
            Room::ExtraLarge => Told::Sized,
            Room::Large => Told::Thumbs,
            _ => Told::Shown,
        }
    }

    /// This, saying no more of `work` and of `thumbs` than the end has room for beside the island: how wide words are is for
    /// their font to say, and a theme can have a wide one. The end says something else too where there are `news`.
    fn with_room_for(self, work: &Work, thumbs: Option<&Thumbs>, news: bool, window: &Window) -> Self {
        /// How wide the button is without its words, what sets two of them apart, and the news, in rem.
        const BUTTON: f32 = 1.75;
        const APART: f32 = 0.625;
        const NEWS: f32 = 9.;
        let (Work::Archive { lead, shown, .. } | Work::Index { lead, shown, .. } | Work::Disk { lead, shown, .. }) =
            work
        else {
            return self;
        };
        if !self.is_docked() {
            return self;
        }
        let sized = if let Work::Disk { sized, .. } = work {
            sized.as_ref()
        } else {
            None
        };
        let wide = |words: &SharedString| f32::from(width_at(theme::size::XS, words, window));
        let rem = f32::from(window.rem_size());
        let thumbs = thumbs.map(thumbs_line);
        let parts = [
            (Told::Shown, Some(shown)),
            (Told::Read, Some(lead)),
            (Told::Thumbs, thumbs.as_ref()),
            (Told::Sized, sized),
        ];
        let mut taken = rem * if news { BUTTON + NEWS } else { BUTTON };
        let mut told = Told::Nothing;
        for (part, words) in parts {
            taken += words.map_or(0., |words| wide(words) + rem * APART);
            if taken > self.side {
                break;
            }
            told = part;
        }
        Wide {
            told: self.told.min(told),
            ..self
        }
    }
}

/// How much the chip at the dock's end says: its words, fewer of them, or its picture alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ChipRoom {
    Whole,
    Short,
    Picture,
}

/// The selection's words where the dock's start is tight: what is selected, and what is known of it under it in
/// smaller letters.
fn two_lines(head: AnyElement, rest: Option<AnyElement>, kept: bool) -> AnyElement {
    let rest = rest
        .map(|rest| div().text_size(theme::size::XXS).child(rest))
        // The room of a line that may yet come is a line of nothing.
        .or_else(|| kept.then(|| div().h(rems(1.))));
    col()
        .justify_center()
        .line_height(rems(1.))
        .child(head)
        .children(rest)
        .into_any_element()
}

/// How long showing the folder took, stage by stage, each against the longest.
fn timing_block(s: &Summary, thumbs: Option<&Thumbs>, t: &theme::Tokens) -> Option<Div> {
    // Folder read, on screen and folder sizes, then the thumbnails.
    let mut stage_rows = stages(s);
    stage_rows.extend(thumbs.and_then(thumbs_stage));
    let max_ms = stage_rows.iter().map(|stage| stage.ms).fold(1.0f64, f64::max);
    (!stage_rows.is_empty()).then(|| {
        col()
            .gap(space(1.5))
            .pt(space(2.5))
            .border_t_1()
            .border_color(t.border)
            .child(
                row_start()
                    .items_center()
                    .gap(space(1.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(icon(IconName::Zap).size_3p5().text_color(t.primary))
                    .child(t!("How long it took")),
            )
            .children(stage_rows.iter().enumerate().map(|(i, stage)| {
                let line = i18n::join(&[&stage.label, &stage.detail], i18n::Separator::Dot);
                let time = glint_model::format::format_duration(stage.ms);
                let fraction = glint_model::num::nearest_f32((stage.ms / max_ms).clamp(0.06, 1.0));
                col()
                    .id(("status-stage", i))
                    .role(Role::Group)
                    .aria_label(crate::kit::spoken(i18n::join(&[&line, &time], i18n::Separator::Comma)))
                    .test_support()
                    .gap(space(0.5))
                    .child(
                        row_start()
                            .justify_between()
                            .text_size(theme::size::XXS)
                            .child(div().text_color(t.muted_foreground).child(line))
                            .child(
                                div()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(t.popover_foreground)
                                    .child(crate::kit::ltr_unit(time)),
                            ),
                    )
                    .child(
                        div()
                            .h(space(0.5))
                            .w_full()
                            .rounded_full()
                            .overflow_hidden()
                            .bg(t.muted)
                            .child(
                                div()
                                    .h_full()
                                    .w(relative(fraction))
                                    .rounded_full()
                                    .bg(tint(t.primary, 0.75)),
                            ),
                    )
            }))
    })
}

/// "Indexing C: 45%…", or without a percentage while the total isn't known.
fn indexing_text(volume: &Volume) -> SharedString {
    match volume.percent() {
        Some(percent) => t!(
            "Indexing {volume} {percent}%…",
            volume = volume.drive.clone(),
            percent = percent
        ),
        None => t!("Indexing {volume}…", volume = volume.drive.clone()),
    }
}

/// What Copy paths says once `count` paths are on the clipboard: one as one, any other count in its language's form.
fn copied_paths(count: usize) -> SharedString {
    if count == 1 {
        t!("Copied the path")
    } else {
        t!("Copied {paths}", paths = plural(count, "path"))
    }
}

/// `color` at `alpha`: the tint of the instant search button and the active chip.
fn tint(color: Hsla, alpha: f32) -> Hsla {
    color.opacity(alpha)
}

impl StatusBar {
    /// The thumbnails of the items on screen: the tab's burst, when the tab shows the grid and some came. Read every
    /// frame, because the service changes while the grid fills.
    fn thumbs_here(&self, cx: &App) -> Option<Thumbs> {
        let s = &self.summary;
        if s.thumbs_scope.is_empty() {
            return None;
        }
        let run = self.thumbs.read(cx).run(&s.lane)?;
        (run.scope == s.thumbs_scope && run.found > 0).then(|| Thumbs::of(run))
    }

    /// What the bar's start and its end have room for. In the dock that is the room beside the island, and alone the bar
    /// goes by the window's width.
    fn rooms(&self, window: &Window, cx: &App) -> [Wide; 2] {
        let Ends { each, meet } = self.ends.get();
        let status = &state::settings(cx).status;
        let beside = |taken: f32| {
            if each > 0. {
                // It is in the dock, however little room that leaves it.
                Wide::beside((each - taken).max(1.), window)
            } else {
                Wide::of(window)
            }
        };
        let views = if self.shows_views(window, cx) {
            f32::from(window.rem_size()) * VIEWS
        } else {
            0.
        };
        let (start, mut end) = (beside(0.), beside(views));
        if status.hide_times {
            end.told = Told::Never;
        }
        let start = if meet && end.is_docked() {
            // Only of one item are they said.
            let dates = if self.summary.selected == 1 {
                status.dates
            } else {
                StatusDates::default()
            };
            end.up_to_the_end(dates, window)
        } else {
            Wide {
                told: end.told,
                ..start
            }
        };
        [start, end]
    }

    /// Whether the buttons for the view are at the bar's end: Settings have them there, the tab shows files, and there is room
    /// for them.
    fn shows_views(&self, window: &Window, cx: &App) -> bool {
        let Ends { each, .. } = self.ends.get();
        let has_room = each <= 0. || each >= f32::from(window.rem_size()) * VIEWS;
        let shows_files = !self.summary.this_pc && self.summary.page_of.is_none();
        state::settings(cx).status.view_buttons && shows_files && has_room
    }

    /// The bar's two ends, each in its room. An end never runs under the island: it is cut at its own room, or the start
    /// where it meets the end. The start's words are at the bar's start edge, the end's against its end edge, whatever is
    /// between them. Each end takes the pointer over what it shows (it occludes the dock, whose empty room moves the
    /// window). The start is as tall as the bar: its words are cut at its sides, not over and under themselves while they
    /// glide.
    fn in_their_rooms(
        left: impl IntoElement,
        right: Option<AnyElement>,
        [start, end]: [Wide; 2],
    ) -> (Div, Option<Div>) {
        let [most, most_at_end] = [start, end].map(|wide| wide.is_docked().then(|| px(wide.side)));
        let left = div()
            .min_w_0()
            .h_full()
            .flex()
            .items_center()
            .overflow_hidden()
            .occlude()
            .child(left);
        let left = if start.meets {
            row_start().flex_1().min_w_0().h_full().child(left)
        } else {
            left.flex_none().when_some(most, Styled::max_w)
        };
        let right = right.map(|right| {
            let held = div()
                .min_w_0()
                .overflow_hidden()
                .occlude()
                .flex()
                .pack_end()
                .child(right);
            let held = match most_at_end {
                Some(most) => held.flex_none().max_w(most),
                None => held.flex_1(),
            };
            if start.meets {
                held
            } else {
                div().flex_1().min_w_0().flex().pack_end().child(held)
            }
        });
        (left, right)
    }
}

impl Render for StatusBar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _span = crate::perf::span("status bar");
        if self.dirty {
            self.refresh_summary(cx);
        }
        self.summary.counts = state::settings(cx).status.counts;
        // One focus handle per segment of the breakdown, kept across frames so the keyboard stays where it was.
        let kinds = self.summary.spectrum.len();
        while self.segment_focus.len() < kinds {
            self.segment_focus.push(cx.focus_handle().tab_stop(true));
        }
        let t = theme::tokens(cx).clone();
        let [start, wide] = self.rooms(window, cx);
        let thumbs = self.thumbs_here(cx);
        // What is known about the selection, and the numbers' rolls from what was drawn before.
        let deep = self.deep(cx);
        let rolls = (self.rolled_size.step(deep.bytes), self.rolled_inside.step(deep.inside));
        let insight = self.insight(cx);
        let frozen = |tab| self.explorer.read(cx).frozen_info(tab).is_some();
        let news = insight.is_some() || self.summary.tab.is_some_and(frozen);
        let wide = wide.with_room_for(&Work::of(&self.summary), thumbs.as_ref(), news, window);
        // What is selected, on a line of its own beside the island, stands half a line lower when nothing is
        // under it. A folder's size comes there a moment after the folder is selected: the line's room is kept
        // for that moment, so nothing moves. When the room is given up, or a line comes later still, what is
        // selected glides the half line.
        let lines = Self::lines_of(&self.summary, &deep, start);
        let kept = self.line_awaited(lines, cx);
        let sunk = lines.map_or(px(0.), |two| {
            let alone = !(two || kept);
            window.rem_size() * 0.5 * settling("status-bar-words", usize::from(alone), true, window, cx)
        });
        // A notice stands at the end instead of the work, for whoever has them here.
        let notice = self.notice(wide.side, window, cx);
        let s = &self.summary;

        let left = Self::left(
            s,
            &deep,
            Self::rolling(s, &deep, rolls, start, window),
            start,
            Line { kept, lift: sunk },
            &t,
            cx,
        );
        let right = notice.or_else(|| self.right(s, insight, wide, thumbs.as_ref(), &t, cx));
        let (left, right) = Self::in_their_rooms(left, right, [start, wide]);
        let views = self.shows_views(window, cx).then(|| self.view_buttons(cx));
        let popover = (s.has_listing && !s.this_pc && s.find.is_none() && self.details_open)
            .then(|| self.details(s, thumbs.as_ref(), &t, cx));
        let activity =
            (s.has_listing && !s.this_pc && s.find.is_none() && self.feed.open).then(|| self.activity_popover(&t, cx));

        row_start()
            .id("status-bar")
            .role(Role::Status)
            .aria_label(t!("Status bar"))
            .test_support()
            .relative()
            .flex_none()
            // The dock at the foot of the sheet: the counts at its start, the work at its end, and the commands'
            // island over its middle (the window puts it there).
            .w_full()
            // The dock is lower where the commands are over the files, and the bar is as high as it.
            .h_full()
            .max_h(HEIGHT)
            .px(space(4.))
            .gap(space(if start.meets { 4. } else { 1.5 }))
            .items_center()
            .text_size(theme::size::XS)
            .text_color(t.muted_foreground)
            .text_start()
            .child(left)
            .children(right)
            .children(views)
            .children(popover)
            .children(activity)
    }
}
