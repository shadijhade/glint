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
        // start edge, the end's against its end edge, whatever is between them.
        let left = div()
            .flex_none()
            .min_w_0()
            .overflow_hidden()
            .when(side > 0., |left| left.max_w(px(side)))
            .child(left);
        let right = right.map(|right| {
            let held = div().min_w_0().overflow_hidden().flex().justify_end().child(right);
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

impl StatusBar {
    /// What is known about the selected entries, from what Aware has found out (nothing without it). Looks up at
    /// most `sentence::MOST` entries, in memory.
    fn deep(&self, cx: &App) -> sentence::Deep {
        let Some(aware) = crate::aware::try_shared(cx) else {
            return sentence::Deep::default();
        };
        let aware = aware.read(cx);
        sentence::deep_with(&self.selected, &|entry| aware.probed(entry).cloned(), aware.copied())
    }

    /// What the dock's end has to say about the folder shown, if anything.
    fn insight(&self, cx: &App) -> Option<Insight> {
        let aware = crate::aware::try_shared(cx)?.read(cx);
        let folder = self.folder.as_str();
        chips::insight(
            folder,
            aware.changing(folder),
            aware.pulse(folder),
            self.explorer.read(cx).drives(),
        )
    }

    /// Copy paths, for several selected items.
    fn copy_paths_button(t: &theme::Tokens, cx: &mut Context<Self>) -> Button {
        Button::new("status-bar-copy-paths")
            .custom(
                ButtonCustomVariant::new(cx)
                    .color(t.foreground.opacity(0.06))
                    .foreground(t.foreground.opacity(0.85))
                    .hover(t.accent)
                    .active(t.accent),
            )
            .compact()
            .tooltip(t!("Copy selected paths (Ctrl+Shift+C)"))
            .accessibility_label(t!("Copy paths"))
            .on_click(cx.listener(|this, _, window, cx| this.copy_paths(window, cx)))
            .child(
                row_start()
                    .items_center()
                    .gap(space(1.))
                    .text_size(theme::size::XXS)
                    .font_weight(FontWeight::MEDIUM)
                    .child(icon(IconName::ClipboardCopy).size_3())
                    .child(t!("Copy paths")),
            )
    }

    /// The counts on the left (`shown`, hidden, selected and the selection's size, with what is known of what
    /// is inside it), and Copy paths when several are selected and the window is wide. `rolls` are where the
    /// size and the files inside roll from, once they are known.
    fn left(
        s: &Summary,
        deep: &sentence::Deep,
        rolls: Rolls,
        wide: Wide,
        t: &theme::Tokens,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        // Beside the island, with little room, the words start at the selection.
        let brief = wide.docked && !wide.reaches(Room::Large) && s.selected > 0;
        let text: SharedString = if s.this_pc {
            drives(s.drives)
        } else if brief {
            sentence::words(&sentence::pieces_in(s, deep, true))
        } else {
            sentence::counts_deep(s, deep)
        };
        // Numbers still growing, or just changed, are drawn rolling: a row of pieces. Else it is one text.
        let moved = |roll: Option<(u64, u64)>| roll.is_some_and(|(from, to)| from != to);
        let rolling = !s.this_pc && deep.bytes.is_some() && (!deep.done || moved(rolls.0) || moved(rolls.1));
        let words: AnyElement = if rolling {
            Self::rolling_words(s, deep, rolls, brief, cx)
        } else if brief {
            // Little room: what is selected on one line, what is known of it under it.
            let pieces = sentence::pieces_in(s, deep, true);
            let head = sentence::words(pieces.get(..1).unwrap_or(&[]));
            let rest = sentence::words(pieces.get(1..).unwrap_or(&[]));
            two_lines(
                div().truncate().child(head).into_any_element(),
                (!rest.is_empty()).then(|| div().truncate().child(rest).into_any_element()),
            )
        } else {
            div().truncate().child(text.clone()).into_any_element()
        };
        // An archive's items, a remote's, a closed folder's and the Recycle Bin's aren't files to look into or
        // rename here.
        let writable = s.rights.writable && !s.this_pc;
        let xray = (writable && s.selected == 1 && s.selected_files == 1 && wide.reaches(Room::Medium)).then(|| {
            Self::tinted(
                "status-bar-xray",
                IconName::FingerprintPattern,
                t!("X-Ray"),
                t!("File X-Ray"),
                true,
                t,
                cx,
            )
            .on_click(cx.listener(|this, _, window, cx| this.xray(window, cx)))
        });
        let rename = (writable && s.selected > 1 && wide.reaches(Room::Medium) && !wide.docked).then(|| {
            Self::tinted(
                "status-bar-rename",
                IconName::PenLine,
                t!("Rename"),
                t!("Rename the selected items (F2)"),
                true,
                t,
                cx,
            )
            .on_click(cx.listener(|this, _, window, cx| this.rename(window, cx)))
        });
        let zip = (writable && s.selected > 1 && wide.reaches(Room::Large) && !wide.docked).then(|| {
            Self::tinted(
                "status-bar-zip",
                IconName::FileArchive,
                t!("Zip"),
                t!("Compress the selected items to a .zip archive"),
                false,
                t,
                cx,
            )
            .on_click(cx.listener(|this, _, window, cx| this.zip(window, cx)))
        });
        let copy = (!s.this_pc && s.selected > 1 && wide.reaches(Room::ExtraLarge) && !wide.docked)
            .then(|| Self::copy_paths_button(t, cx));
        row_start()
            .flex_none()
            .items_center()
            .gap(space(1.5))
            .whitespace_nowrap()
            .child(
                div()
                    .id("status-counts")
                    .role(Role::Status)
                    .aria_label(text.clone())
                    .test_support()
                    // Words longer than the room beside the island end in an ellipsis.
                    .when(wide.side > 0., |counts| counts.max_w(px(wide.side)).overflow_hidden())
                    // No room for a word: none is drawn (a screen reader is still told).
                    .children(wide.words.then_some(words)),
            )
            .children(xray)
            .children(rename)
            .children(zip)
            .children(copy)
    }

    /// The work on the right: instant search's state and progress, and how the folder was read and shown. Gone in a
    /// very narrow window (This PC's drives and index stay).
    fn right(
        &self,
        s: &Summary,
        insight: Option<Insight>,
        wide: Wide,
        thumbs: Option<&Thumbs>,
        t: &theme::Tokens,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        // Beside the island the end folds as the island does, words first, down to a picture; alone, the bar
        // drops its end in a very narrow window.
        let fits = if wide.docked {
            wide.words
        } else {
            wide.reaches(Room::TwoXs)
        };
        if !s.this_pc && !fits {
            return None;
        }
        let index = self.index_info.as_ref();
        let offer = index.is_some_and(Index::can_turn_on);
        let scanning = index.and_then(Index::scanning);

        let content: AnyElement = if s.this_pc {
            // This PC says what instant search is doing, or offers to turn it on.
            row_start()
                .items_center()
                .gap(space(1.))
                .children(offer.then(|| self.turn_on_button(t, cx)))
                .children(scanning.filter(|_| !offer).map(|v| indexing_line(v, t)))
                .into_any_element()
        } else if let Some(find) = &s.find {
            // A search: its engine and what it found; instant search's button when the search used `fd`.
            let fd_offer = offer && find.engine == Some(explorer::FindEngine::Fd);
            row_start()
                .items_center()
                .gap(space(1.))
                .children(
                    wide.reaches(Room::Medium)
                        .then(|| scanning.map(|v| indexing_line(v, t)))
                        .flatten(),
                )
                .children(find.running.then(|| spinner(t)))
                .child(div().child(summary::search_text(find)))
                .children(thumbs.and_then(|th| thumbs_piece(th, wide, t)))
                .children((fd_offer && wide.reaches(Room::Large)).then(|| self.turn_on_button(t, cx)))
                .into_any_element()
        } else if let Some(line) = self.usage_line(cx) {
            // The tab shows its disk usage map: how it was mapped, instead of how the folder was read.
            line.element(cx)
        } else if s.has_listing {
            // The folder's work, with its details one click away (the popover).
            let work = Work::of(s);
            self.work_button(&work, wide, scanning, thumbs, t, cx)
        } else {
            row_start()
                .items_center()
                .gap(space(1.))
                .children(
                    wide.reaches(Room::Medium)
                        .then(|| scanning.map(|v| indexing_line(v, t)))
                        .flatten(),
                )
                .into_any_element()
        };

        // What is happening to the folder, before the work line, where there is room for it.
        let room = if !wide.docked || wide.reaches(Room::Medium) {
            ChipRoom::Whole
        } else if wide.reaches(Room::TwoXs) {
            ChipRoom::Short
        } else {
            ChipRoom::Picture
        };
        let chip = insight
            .filter(|_| !s.this_pc && s.find.is_none())
            .map(|insight| self.insight_chip(&insight, room, t, cx));
        // The list is not sorting itself while the folder changes; the chip says so and ends it.
        let frozen = s
            .tab
            .and_then(|tab| self.explorer.read(cx).frozen_info(tab))
            .filter(|_| !s.this_pc && s.find.is_none())
            .map(|info| self.frozen_chip(info, room, t, cx));
        Some(
            row_start()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .justify_end()
                .items_center()
                .gap(space(1.5))
                .whitespace_nowrap()
                // With little room the chip stands in for how the folder was read: what is happening now
                // matters more than how long the listing took.
                .children(((chip.is_none() && frozen.is_none()) || wide.reaches(Room::Large)).then_some(content))
                .children(frozen)
                .children(chip)
                .into_any_element(),
        )
    }

    /// The selection's words as pieces, the size and the files inside rolling to their new numbers.
    fn rolling_words(s: &Summary, deep: &sentence::Deep, rolls: Rolls, brief: bool, cx: &App) -> AnyElement {
        let mut row = row_start().items_center().gap(space(1.));
        // Where the start is tight, what is selected is a line of its own and the numbers roll under it.
        let mut head: Option<AnyElement> = None;
        for (i, piece) in sentence::pieces_in(s, deep, brief).into_iter().enumerate() {
            if brief
                && i == 0
                && let sentence::Piece::Text(text) = piece
            {
                head = Some(div().child(text).into_any_element());
                continue;
            }
            if i > usize::from(head.is_some()) {
                row = row.child(div().child("·"));
            }
            row = row.child(match piece {
                sentence::Piece::Text(text) => div().child(text).into_any_element(),
                sentence::Piece::Size(bytes) => {
                    match rolls.0.filter(|(_, to)| *to == bytes && deep.bytes == Some(bytes)) {
                        Some((from, to)) => viz::roll("status-size", from, to, |value| format_size(value).into(), cx),
                        None => div().child(format_size(bytes)).into_any_element(),
                    }
                }
                sentence::Piece::Inside(files) => match rolls.1.filter(|(_, to)| *to == files) {
                    Some((from, to)) => viz::roll("status-inside", from, to, sentence::inside_words, cx),
                    None => div().child(sentence::inside_words(files)).into_any_element(),
                },
            });
        }
        match head {
            Some(head) => two_lines(head, Some(row.into_any_element())),
            None => row.into_any_element(),
        }
    }

    /// The pill at the dock's end that says what is happening to the folder, or that its drive is nearly full.
    /// Pressing it (or Enter or Space on it) tells the window. Beside the island with little room it says it in
    /// fewer words and its line is shorter, and with less still it is its picture alone; what a screen reader
    /// calls it is the same.
    fn insight_chip(&self, insight: &Insight, room: ChipRoom, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let tight = room != ChipRoom::Whole;
        let short = match insight {
            Insight::Changing(_) => t!("Changing"),
            Insight::NearlyFull(drive) => t!("{drive} nearly full", drive = drive),
        };
        let (words, tip, color, fill, hover, mark) = match insight {
            Insight::Changing(pulse) => (
                t!("Changing now"),
                t!("Files in this folder are changing. Press to see what."),
                t.foreground,
                t.accent,
                t.pressed,
                viz::spark(pulse, t.primary)
                    .flex_none()
                    .when(tight, |spark| spark.w(px(28.)))
                    .into_any_element(),
            ),
            Insight::NearlyFull(drive) => (
                t!("{drive} is nearly full", drive = drive),
                t!("See what takes the space"),
                t.warning,
                t.warning.opacity(0.13),
                t.warning.opacity(0.22),
                icon(IconName::HardDrive).size_3().flex_none().into_any_element(),
            ),
        };
        let pressed = insight.clone();
        let keyed = insight.clone();
        // "Changing now" opens the list of what is being written; the other chip tells the window.
        let changing = matches!(insight, Insight::Changing(_));
        div()
            .id("status-insight")
            .role(Role::Button)
            .aria_label(words.clone())
            .test_support()
            .track_focus(&self.insight_focus)
            .focus(|style| style.bg(t.ring))
            .flex_none()
            .h(px(22.))
            .px(if room == ChipRoom::Picture {
                space(1.5)
            } else {
                space(2.5)
            })
            .rounded_full()
            .flex()
            .flex_row()
            .items_center()
            .gap(space(1.5))
            .text_size(theme::size::XXS)
            .font_weight(FontWeight::MEDIUM)
            .text_color(color)
            .bg(fill)
            .hover(move |style| style.bg(hover))
            .cursor_pointer()
            .tooltip(move |window, cx| crate::kit::tooltip(tip.clone(), window, cx))
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                if changing {
                    this.toggle_activity(Some(event.position()), window, cx);
                } else {
                    cx.emit(StatusBarEvent::Insight(pressed.clone()));
                }
            }))
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                    if changing {
                        this.toggle_activity(None, window, cx);
                    } else {
                        cx.emit(StatusBarEvent::Insight(keyed.clone()));
                    }
                    cx.stop_propagation();
                }
            }))
            .child(mark)
            .children(match room {
                ChipRoom::Whole => Some(words),
                ChipRoom::Short => Some(short),
                ChipRoom::Picture => None,
            })
            .into_any_element()
    }

    /// The pill that says the folder's list is frozen ("Order frozen · 3 new"). Pressing it (or Enter or Space)
    /// lets the list sort again, once.
    fn frozen_chip(
        &self,
        info: crate::explorer::FrozenInfo,
        room: ChipRoom,
        t: &theme::Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let words = if info.arrived > 0 {
            t!("Order frozen · {count} new", count = info.arrived)
        } else {
            t!("Order frozen")
        };
        let short = if info.arrived > 0 {
            t!("Frozen · {count} new", count = info.arrived)
        } else {
            t!("Frozen")
        };
        let tip = t!("The list keeps its order while the folder changes. Press to sort it again.");
        div()
            .id("status-frozen")
            .role(Role::Button)
            .aria_label(words.clone())
            .aria_description(tip.clone())
            .test_support()
            .track_focus(&self.frozen_focus)
            .focus(|style| style.bg(t.ring))
            .flex_none()
            .h(px(22.))
            .px(if room == ChipRoom::Picture {
                space(1.5)
            } else {
                space(2.5)
            })
            .rounded_full()
            .flex()
            .flex_row()
            .items_center()
            .gap(space(1.5))
            .text_size(theme::size::XXS)
            .font_weight(FontWeight::MEDIUM)
            .text_color(t.primary)
            .bg(tint(t.primary, 0.12))
            .hover(|style| style.bg(tint(t.primary, 0.22)))
            .cursor_pointer()
            .tooltip(move |window, cx| crate::kit::tooltip(tip.clone(), window, cx))
            .on_click(cx.listener(|this, _, _, cx| this.unfreeze(cx)))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                    this.unfreeze(cx);
                    cx.stop_propagation();
                }
            }))
            .child(icon(IconName::Lock).size_3().flex_none())
            .children(match room {
                ChipRoom::Whole => Some(words),
                ChipRoom::Short => Some(short),
                ChipRoom::Picture => None,
            })
            .into_any_element()
    }

    /// The "Order frozen" chip was pressed: the active tab's list sorts again.
    fn unfreeze(&mut self, cx: &mut Context<Self>) {
        self.explorer
            .update(cx, |explorer, cx| explorer.set_frozen(None, false, cx));
        cx.notify();
    }

    /// How the active tab's disk usage map was made ("index · mapped 12 GB in 3.2 ms"), while the tab shows it.
    fn usage_line(&self, cx: &App) -> Option<crate::components::disk_usage::StatusLine> {
        let tab = self.explorer.read(cx).active_tab_id();
        if !crate::components::disk_usage::shows(cx, tab) {
            return None;
        }
        crate::components::disk_usage::status(cx, tab)
    }

    /// The button that opens the folder's details, holding the index's progress and the work line.
    fn work_button(
        &self,
        work: &Work,
        wide: Wide,
        scanning: Option<&Volume>,
        thumbs: Option<&Thumbs>,
        t: &theme::Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (title, pieces): (Option<SharedString>, AnyElement) = match work {
            Work::Archive { lead, shown, title } => (
                Some(title.clone()),
                row_start()
                    .items_center()
                    .gap(space(1.))
                    .child(icon(IconName::FileArchive).size_3().text_color(t.warning).flex_none())
                    .children(
                        wide.reaches(Room::Large)
                            .then(|| div().child(crate::kit::rtl_line(lead.clone()))),
                    )
                    .children(wide.work.then(|| div().child(crate::kit::rtl_line(shown.clone()))))
                    .into_any_element(),
            ),
            Work::Index { lead, shown, title } => (
                Some(title.clone()),
                row_start()
                    .items_center()
                    .gap(space(1.))
                    .child(icon(IconName::FolderLock).size_3().text_color(t.warning).flex_none())
                    .children(
                        wide.reaches(Room::Large)
                            .then(|| div().child(crate::kit::rtl_line(lead.clone()))),
                    )
                    .children(wide.work.then(|| div().child(crate::kit::rtl_line(shown.clone()))))
                    .into_any_element(),
            ),
            Work::Disk {
                lead,
                shown,
                sized,
                title,
            } => {
                // From the xl width on: how the folder sizes were measured.
                let sized = sized
                    .as_ref()
                    .filter(|_| wide.reaches(Room::ExtraLarge))
                    .map(Self::sized_piece);
                (
                    Some(title.clone()),
                    row_start()
                        .items_center()
                        .gap(space(1.))
                        .child(icon(IconName::Zap).size_3().flex_none())
                        // "عُرض خلال 77 ms" as its own right-to-left line, or its time lands first.
                        .children(
                            wide.reaches(Room::Large)
                                .then(|| div().child(crate::kit::rtl_line(lead.clone()))),
                        )
                        .children(wide.work.then(|| div().child(crate::kit::rtl_line(shown.clone()))))
                        .children(sized)
                        .into_any_element(),
                )
            }
            // Nothing to say about the folder yet: the button still opens the popover, with its breakdown.
            Work::Nothing | Work::Search { .. } => (None, div().into_any_element()),
        };
        // How the folder was read fades in after each navigation and then rests.
        let pieces = if cx.reduce_motion() {
            pieces
        } else {
            div()
                .child(pieces)
                .with_animation(
                    ("status-work", glint_model::num::usize_from_u64(self.arrived)),
                    Animation::new(theme::motion::BASE).with_easing(theme::motion::glide),
                    Styled::opacity,
                )
                .into_any_element()
        };
        let trigger = Button::new("status-bar-details")
            .custom(
                ButtonCustomVariant::new(cx)
                    .color(t.accent.opacity(0.))
                    .foreground(t.muted_foreground)
                    .hover(t.accent)
                    .active(t.accent),
            )
            .compact()
            // The popover is the one named "What's in this folder"; the button that opens it says what it is.
            .accessibility_label(t!("Folder details"))
            .on_click(
                cx.listener(|this, event: &ClickEvent, window, cx| this.toggle_details(event.position(), window, cx)),
            )
            .child(
                row_start()
                    .items_center()
                    .gap(space(1.))
                    .min_w_0()
                    .overflow_hidden()
                    // The bar's own letters, not the kit's button's: both ends of the dock read as one line.
                    .text_size(theme::size::XS)
                    .children(
                        wide.reaches(Room::Medium)
                            .then(|| scanning.map(|v| indexing_line(v, t)))
                            .flatten(),
                    )
                    .child(pieces)
                    .children(thumbs.and_then(|th| thumbs_piece(th, wide, t))),
            );
        let trigger = match title {
            Some(title) => trigger.tooltip(title),
            None => trigger,
        };
        trigger.into_any_element()
    }

    /// "· index sized 1.2 GB in 3 ms", after the time to screen, once "Folder sizes" has measured the folder.
    fn sized_piece(sized: &SharedString) -> AnyElement {
        div()
            .id("status-sized")
            .role(Role::Status)
            .aria_label(sized.clone())
            .test_support()
            .child(format!("· {sized}"))
            .into_any_element()
    }

    /// Instant search's button: turns it on.
    fn turn_on_button(&self, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let label = if self.enabling {
            t!("Turning on instant search…")
        } else {
            t!("Turn on instant search")
        };
        Button::new("status-bar-turn-on")
            .custom(
                ButtonCustomVariant::new(cx)
                    .color(tint(t.primary, 0.1))
                    .foreground(t.primary)
                    .hover(tint(t.primary, 0.2))
                    .active(tint(t.primary, 0.2)),
            )
            .compact()
            .disabled(self.enabling)
            .tooltip(t!(
                "Find files on every drive in milliseconds (Windows asks for administrator approval)"
            ))
            .accessibility_label(label.clone())
            .on_click(cx.listener(|this, _, window, cx| this.turn_on(window, cx)))
            .child(
                row_start()
                    .items_center()
                    .gap(space(1.))
                    .text_size(theme::size::XXS)
                    .font_weight(FontWeight::MEDIUM)
                    .child(icon(IconName::Zap).size_3())
                    .child(label),
            )
            .into_any_element()
    }

    /// The folder's make-up as one bar of its kinds, each a click that filters to it.
    fn spectrum_bar(&self, s: &Summary, t: &theme::Tokens, cx: &mut Context<Self>) -> Div {
        let total: usize = s.spectrum.iter().map(|c| c.count).sum::<usize>().max(1);

        // Built now, not lazily: the segments and the chips both need `cx`.
        let segments: Vec<AnyElement> = s
            .spectrum
            .iter()
            .enumerate()
            .map(|(i, category)| {
                let color = theme::hsl(
                    glint_model::num::nearest_f32(category.group.hue),
                    glint_model::num::nearest_f32(category.group.sat),
                    52.,
                );
                let clickable = !category.query.is_empty();
                let query = category.query.clone();
                let fraction =
                    (glint_model::num::nearest_f32(category.count) / glint_model::num::nearest_f32(total)).max(0.04);
                let title = segment_title(category);
                let segment = div()
                    .id(("status-segment", i))
                    .h_full()
                    .flex_none()
                    .w(gpui_kit::relative(fraction))
                    .bg(color)
                    .tooltip(move |window, cx| crate::kit::tooltip(title.clone(), window, cx));
                if clickable {
                    // Enter and Space act as the click, so the segment is a tab stop with its own focus.
                    let key_query = query.clone();
                    let mut segment = segment
                        .cursor_pointer()
                        .hover(|style| style.opacity(0.8))
                        .role(Role::Button)
                        .aria_label(segment_title(category))
                        .test_support()
                        .on_click(cx.listener(move |this, _, _, cx| this.toggle_category(&query, cx)))
                        .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                            if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                                this.toggle_category(&key_query, cx);
                                cx.stop_propagation();
                            }
                        }));
                    if let Some(focus) = self.segment_focus.get(i) {
                        segment = segment.track_focus(focus).focus(|style| style.bg(t.ring));
                    }
                    segment.into_any_element()
                } else {
                    segment.into_any_element()
                }
            })
            .collect();
        row_start()
            .h(space(2.))
            .w_full()
            .gap(space(0.5))
            .rounded_full()
            .overflow_hidden()
            .bg(t.muted)
            .children(segments)
    }

    /// The button that takes the kind filter off.
    fn show_everything_button(t: &theme::Tokens, cx: &mut Context<Self>) -> Button {
        Button::new("status-show-everything")
            .custom(
                ButtonCustomVariant::new(cx)
                    .color(tint(t.primary, 0.12))
                    .foreground(t.primary)
                    .hover(tint(t.primary, 0.2))
                    .active(tint(t.primary, 0.2)),
            )
            .compact()
            .w_full()
            .accessibility_label(t!("Show everything again"))
            .on_click(cx.listener(|this, _, _, cx| this.show_everything(cx)))
            .child(
                row_start()
                    .items_center()
                    .justify_center()
                    .gap(space(1.5))
                    .text_size(theme::size::XXS)
                    .font_weight(FontWeight::MEDIUM)
                    .child(icon(IconName::ListFilter).size_3())
                    .child(t!("Show everything again")),
            )
    }

    /// "What's in this folder": the breakdown by kind, filter chips, and how long showing the folder took. It opens
    /// above the bar, at the end edge.
    fn details(&self, s: &Summary, thumbs: Option<&Thumbs>, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let bar = self.spectrum_bar(s, t, cx);

        let chips: Vec<AnyElement> = s
            .spectrum
            .iter()
            .take(CHIPS)
            .enumerate()
            .map(|(i, category)| Self::chip(i, category, &s.filter, t, cx))
            .collect();

        let show_all = (!s.filter.is_empty()).then(|| Self::show_everything_button(t, cx));

        // Folder read, on screen and folder sizes, then the thumbnails.
        let timing = timing_block(s, thumbs, t);

        let header = row_start()
            .justify_between()
            .items_center()
            .gap(space(2.))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(t.popover_foreground)
                    .child(t!("What's in this folder")),
            )
            .child(
                div()
                    .text_size(theme::size::XXS)
                    .text_color(t.muted_foreground)
                    .child(items(s.listing_entries)),
            );

        let panel = col()
            .id("status-details")
            .role(Role::Group)
            .aria_label(t!("What's in this folder"))
            .test_support()
            .track_focus(&self.details_focus)
            .absolute()
            .bottom_full()
            .mb(space(2.))
            .w(space(80.))
            .p(space(3.))
            .gap(space(2.))
            .text_size(theme::size::XS)
            .rounded(theme::size::RADIUS_LG)
            .border_1()
            .border_color(t.border)
            .bg(t.popover)
            .text_color(t.popover_foreground)
            .shadow_lg()
            .occlude()
            .when(i18n::is_rtl(), Styled::left_0)
            .when(!i18n::is_rtl(), Styled::right_0)
            .on_mouse_down_out(cx.listener(|this, event: &MouseDownEvent, _, cx| {
                this.dismissed_at = Some(event.position);
                this.details_open = false;
                cx.notify();
            }))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    this.details_open = false;
                    cx.notify();
                }
            }))
            .child(header)
            .when(!s.spectrum.is_empty(), |this| {
                this.child(bar)
                    .child(row_start().flex_wrap().gap(space(1.)).children(chips))
            })
            .children(show_all)
            .children(timing);
        panel.into_any_element()
    }

    /// A kind's chip in the popover: its color, name and count; clicking it filters the folder to that kind.
    fn chip(i: usize, category: &Category, filter: &str, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let active = chip_active(category, filter);
        let color = theme::hsl(
            glint_model::num::nearest_f32(category.group.hue),
            glint_model::num::nearest_f32(category.group.sat),
            52.,
        );
        let title = chip_title(category);
        let query = category.query.clone();
        Button::new(("status-chip", i))
            .custom(
                ButtonCustomVariant::new(cx)
                    .color(if active {
                        tint(t.primary, 0.15)
                    } else {
                        t.accent.opacity(0.)
                    })
                    .foreground(if active { t.primary } else { t.muted_foreground })
                    .hover(t.accent)
                    .active(t.accent),
            )
            .compact()
            .disabled(category.query.is_empty())
            .tooltip(title.clone())
            .accessibility_label(title)
            .on_click(cx.listener(move |this, _, _, cx| this.toggle_category(&query, cx)))
            .child(
                row_start()
                    .items_center()
                    .gap(space(1.5))
                    .text_size(theme::size::XXS)
                    .child(div().size_2().flex_none().rounded_full().bg(color))
                    .child(t!(category.group.name))
                    .child(
                        div()
                            .opacity(0.75)
                            .child(glint_model::format::format_count(category.count)),
                    ),
            )
            .into_any_element()
    }
}

/// A spinner drawn in the primary color, for work that is running.
fn spinner(t: &theme::Tokens) -> AnyElement {
    Spinner::new().color(t.primary).into_any_element()
}

/// The thumbnails' line in the folder's work button: "· 12 thumbnails in 3.2 ms", with its title on hover, or
/// "· 5 thumbnails…" with a spinner while more are on their way. Only in a wide bar (`hidden @lg:inline`).
fn thumbs_piece(th: &Thumbs, wide: Wide, t: &theme::Tokens) -> Option<AnyElement> {
    if !wide.reaches(Room::Large) {
        return None;
    }
    let line = thumbs_line(th);
    let row = row_start()
        .id("status-thumbnails")
        .role(Role::Status)
        .aria_label(line.clone())
        .test_support()
        .items_center()
        .gap(space(1.))
        .flex_none()
        .child(div().child("·"));
    let row = if th.pending {
        row.child(spinner(t)).child(div().child(line))
    } else {
        let title = thumbs_title(th);
        row.tooltip(move |window, cx| crate::kit::tooltip(title.clone(), window, cx))
            .child(div().child(line))
    };
    Some(row.into_any_element())
}

/// "Indexing C: 45%…" with a spinner, while the service reads a drive.
fn indexing_line(volume: &Volume, t: &theme::Tokens) -> AnyElement {
    let text = indexing_text(volume);
    row_start()
        .id("status-indexing")
        .role(Role::Status)
        .aria_label(text.clone())
        .test_support()
        .items_center()
        .gap(space(1.))
        .flex_none()
        .child(spinner(t))
        .child(div().child(text))
        .into_any_element()
}
