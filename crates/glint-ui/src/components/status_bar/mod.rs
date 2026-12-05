//! The status bar under the file list: counts, the selection, how the folder was read and shown, the folder's
//! breakdown by kind, the search run, and instant search's state.
//!
//! The bar follows the active tab and keeps no copy of the explorer's state: [`summary::Summary`] is worked out
//! from the explorer when it changes, and redrawn with the bar. Instant search is read through [`index`], which asks
//! glint-core in the background (the explorer doesn't hold the index).
//!
//! **What's here and what isn't.** The counts, the selection and its size, Copy paths, the work line (read and shown
//! times, archives, the index, searches), instant search's progress and its turn-on button, the "What's in this folder"
//! popover with its breakdown, filter chips and "How long it took". The bar has no view switch and no zoom: those live
//! in the toolbar.
//!
//! The thumbnails' line (`N thumbnails in X`) comes from the file grid's burst for the tab, and shows only while the
//! tab shows the grid.
//!
//! **In the dock.** The bar is the dock at the foot of the sheet: its counts at the start edge, its work line at the
//! end, and the commands' island over its middle. The window says how much room each end has beside the island
//! ([`StatusBar::beside`]); each end then says what fits there (`Wide::beside`) and is cut at its own room, so
//! nothing of it runs under the island. What acted on the selection from here (Rename, Zip, Copy paths) is the
//! island's while the bar is docked. Alone in a window (tests), the bar goes by the window's width as before.
//!
//! **Keyboard.** The breakdown's segments are tab stops: Enter or Space filters to the kind, as a click does.
//!
//! Once "Folder sizes" has measured the folder, the work line also says `index sized 1.2 GB in 3 ms` (from the xl
//! width), and the popover's "How long it took" has a "Folder sizes" stage.
//!
//! **Buttons for the selection.** One selected file (in a folder that can be changed) offers File X-Ray; several
//! offer Rename (the batch rename dialog, as F2 opens it) and Zip (a zip beside the items, after looking for
//! secrets, as "Compress to > Zip file" does). X-Ray and Rename show from the medium width, Zip from the large.
//!
//! **Narrow windows.** The bar drops the least important words first, by the window's width in rems: GPUI has no
//! container queries, and the bar spans the window's full width.

/// The popover of "Changing now": the files being written, and Freeze order.
mod activity;
/// What the dock's end notices about the folder shown.
pub mod chips;
pub mod index;
mod pieces;
/// What the selection weighs and holds, in the dock's words.
pub mod sentence;
pub(crate) mod summary;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_aware;

use crate::components::file_grid::thumbnail::{self, Thumbnails};
use crate::components::viz;
use crate::explorer::{self, Explorer};
use crate::kit::prelude::*;
use crate::{i18n, t, theme};
use glint_model::entries::FileEntry;
use glint_model::format::format_size;
use index::{Index, IndexModel, Volume};
use std::cell::Cell;
use std::rc::Rc;
use summary::{
    Category, Summary, Thumbs, Work, chip_active, chip_title, drives, items, segment_title, stages, thumbs_line,
    thumbs_stage, thumbs_title,
};

/// The bar's height: the dock's, at the foot of the sheet (the commands' island sits over its middle).
pub const HEIGHT: Pixels = px(52.);
/// The widths the bar drops words at, in rems.
const TWO_XS: f32 = 18.;
const MEDIUM: f32 = 28.;
const LARGE: f32 = 32.;
const EXTRA_LARGE: f32 = 36.;
/// How many kinds the popover lists as chips.
const CHIPS: usize = 6;

pub use chips::Insight;

/// What the bar tells the window.
#[derive(Clone, Debug, PartialEq)]
pub enum StatusBarEvent {
    /// The chip at the dock's end was pressed: the window shows what it points at (Recent changes for
    /// `Changing`, Disk usage for `NearlyFull`).
    Insight(Insight),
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
    /// Turning instant search on is under way; the button waits for it.
    enabling: bool,
    /// The file grid's thumbnails: the bar reads the tab's burst from them.
    thumbs: Entity<Thumbnails>,
    /// One focus handle per segment of the breakdown, so the keyboard can reach them (kept across frames).
    segment_focus: Vec<FocusHandle>,
    /// In the dock: how wide each of the bar's two ends may be, in pixels, beside the commands' island over its
    /// middle (the window says, each frame). Zero while the bar has its whole width to itself.
    beside: Rc<Cell<f32>>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<StatusBarEvent> for StatusBar {}

impl StatusBar {
    /// Where the window says how wide each end of the bar may be, in pixels, while the commands' island sits
    /// over its middle (zero: the whole width is the bar's).
    pub fn beside(&self) -> Rc<Cell<f32>> {
        self.beside.clone()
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
            // Recording the nav timing emits `ShownTimed` rather than notifying every Explorer observer.
            cx.subscribe(
                &explorer,
                |this: &mut Self, _, event: &crate::explorer::ExplorerEvent, cx| {
                    if matches!(event, crate::explorer::ExplorerEvent::ShownTimed(_)) {
                        this.dirty = true;
                        cx.notify();
                    }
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
        StatusBar {
            explorer,
            index: model,
            index_info: None,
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
            enabling: false,
            thumbs,
            segment_focus: Vec::new(),
            beside: Rc::default(),
            _subscriptions: subscriptions,
        }
    }

    /// Makes the summary from the explorer's active tab (`Summary::of`). A tab change closes the popover.
    fn refresh_summary(&mut self, cx: &App) {
        let _span = crate::perf::span("status summary");
        let summary = {
            let explorer = self.explorer.read(cx);
            let tab = explorer.active_tab();
            let sizes = tab.and_then(|tab| explorer.size_run(&tab.path));
            Summary::of_counted(tab, explorer.drives().len(), sizes, &mut self.counted)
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
        (self.selected, self.folder) = match self.explorer.read(cx).active_tab() {
            Some(tab) => {
                let chosen = if (1..=sentence::MOST).contains(&summary.selected) {
                    tab.rows.chosen(&tab.selection).into_iter().cloned().collect()
                } else {
                    Vec::new()
                };
                let folder =
                    if summary.rights.writable && summary.has_listing && !summary.this_pc && summary.find.is_none() {
                        tab.path.clone()
                    } else {
                        String::new()
                    };
                (chosen, folder)
            }
            None => (Vec::new(), String::new()),
        };
        self.summary = summary;
        self.dirty = false;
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

    /// The active tab's selected paths, in row order.
    fn selected_paths(&self, cx: &App) -> Vec<String> {
        self.explorer
            .read(cx)
            .active_tab()
            .map(summary::selected_paths)
            .unwrap_or_default()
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
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        window.push_notification(Notification::success(t!("Copied {count} paths", count = count)), cx);
    }

    /// Turns instant search on (or starts it). Windows asks for administrator approval; declining says nothing.
    fn turn_on(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.enabling {
            return;
        }
        self.enabling = true;
        cx.notify();
        let answer = self.index.update(cx, IndexModel::enable);
        cx.spawn_in(window, async move |this, cx| {
            let answer = answer.await;
            this.update_in(cx, |this, window, cx| {
                this.enabling = false;
                match answer {
                    Ok(()) => window.push_notification(
                        Notification::success(t!("Each drive is searched with the index as soon as it has been read."))
                            .title(t!("Instant search is on")),
                        cx,
                    ),
                    Err(message) if message != "cancelled" => window.push_notification(
                        Notification::error(message).title(t!("Couldn't turn on instant search")),
                        cx,
                    ),
                    Err(_) => {}
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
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

/// The window's width, as the widths the bar drops words at.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Wide {
    room: Room,
    /// The bar's ends are beside the commands' island: what acts on the selection is there, not here.
    docked: bool,
    /// The end has room for how the folder was read ("shown in 33 ms") whole: under it, its picture alone.
    work: bool,
    /// The start has room for words at all.
    words: bool,
    /// How wide each end is beside the island, in pixels: words longer than it end in an ellipsis. Zero when
    /// the bar is not in the dock.
    side: f32,
}

impl Wide {
    /// Whether the window is at least as wide as `room`.
    fn reaches(self, room: Room) -> bool {
        self.room >= room
    }

    /// What fits at one end of the dock, `side` pixels wide: the counts from 3.5 rem (under it, no words: a cut
    /// word says less than none), how the folder was read in short from 8, X-Ray and the index's progress
    /// from 13, the whole sentence on one line from 15, how its sizes were measured from 28.
    fn beside(side: f32, window: &Window) -> Self {
        let rem = f32::from(window.rem_size());
        let at = |rems: f32| side >= rem * rems;
        Wide {
            room: Room::widest([6., 13., 15., 28.], at),
            docked: true,
            work: at(8.),
            words: at(3.5),
            side,
        }
    }

    fn of(window: &Window) -> Self {
        let width = window.viewport_size().width;
        let rem = window.rem_size();
        let at = |rems: f32| width >= rem * rems;
        Wide {
            room: Room::widest([TWO_XS, MEDIUM, LARGE, EXTRA_LARGE], at),
            docked: false,
            work: true,
            words: true,
            side: 0.,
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
fn two_lines(head: AnyElement, rest: Option<AnyElement>) -> AnyElement {
    col()
        .justify_center()
        .line_height(rems(1.))
        .child(head)
        .children(rest.map(|rest| div().text_size(theme::size::XXS).child(rest)))
        .into_any_element()
}

/// How long showing the folder took, stage by stage, each against the longest.
fn timing_block(s: &Summary, thumbs: Option<&Thumbs>, t: &theme::Tokens) -> Option<Div> {
    // Folder read, on screen and folder sizes, then the thumbnails.
    let mut stage_rows = stages(s);
    stage_rows.extend(thumbs.and_then(thumbs_stage));
    let max_ms = stage_rows.iter().map(|stage| stage.ms).fold(1.0_f64, f64::max);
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
                let line = format!("{} · {}", stage.label, stage.detail);
                let time = glint_model::format::format_duration(stage.ms);
                let fraction = glint_model::num::nearest_f32((stage.ms / max_ms).clamp(0.06, 1.0));
                col()
                    .id(("status-stage", i))
                    .role(Role::Group)
                    .aria_label(format!("{line}: {time}"))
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
                                    .child(time),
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
                                    .w(gpui_kit::relative(fraction))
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

/// The Tailwind-style "bg-primary/10" tint of the instant search button and the active chip.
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
}

impl Render for StatusBar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _span = crate::perf::span("status bar");
        if self.dirty {
            self.refresh_summary(cx);
        }
        // One focus handle per segment of the breakdown, kept across frames so the keyboard stays where it was.
        let kinds = self.summary.spectrum.len();
        while self.segment_focus.len() < kinds {
            self.segment_focus.push(cx.focus_handle().tab_stop(true));
        }
        let t = theme::tokens(cx).clone();
        // In the dock each end has the room beside the island, and says what fits there; alone, the bar goes by
        // the window's width.
        let side = self.beside.get();
        let wide = if side > 0. {
            Wide::beside(side, window)
        } else {
            Wide::of(window)
        };
        let thumbs = self.thumbs_here(cx);
        // What is known about the selection, and the numbers' rolls from what was drawn before.
        let deep = self.deep(cx);
        let size_roll = self.rolled_size.step(deep.bytes);
        let inside_roll = self.rolled_inside.step(deep.inside);
        let insight = self.insight(cx);
        let s = &self.summary;

        let left = Self::left(s, &deep, (size_roll, inside_roll), wide, &t, cx);
        let right = self.right(s, insight, wide, thumbs.as_ref(), &t, cx);
        // An end never runs under the island: it is cut at its own room. The start's words are at the bar's
        // start edge, the end's against its end edge, whatever is between them. Each end takes the pointer over what
        // it shows (it occludes the dock, whose empty room moves the window).
        let left = div()
            .flex_none()
            .min_w_0()
            .overflow_hidden()
            .occlude()
            .when(side > 0., |left| left.max_w(px(side)))
            .child(left);
        let right = right.map(|right| {
            let held = div()
                .min_w_0()
                .overflow_hidden()
                .occlude()
                .flex()
                .justify_end()
                .child(right);
            let held = if side > 0. {
                held.flex_none().max_w(px(side))
            } else {
                held.flex_1()
            };
            div().flex_1().min_w_0().flex().justify_end().child(held)
        });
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
            .h(HEIGHT)
            .px(space(4.))
            .gap(space(1.5))
            .items_center()
            .text_size(theme::size::XS)
            .text_color(t.muted_foreground)
            .text_start()
            .child(left)
            .children(right)
            .children(popover)
            .children(activity)
    }
}
