//! The gallery's months, to jump through: a column beside the Gallery's list or grid, one per pane, while that is in the
//! order of its dates. A click selects the month's first item in the pane's tab, and [`GalleryMonthsEvent::Go`] has the
//! window bring it to the top.
//!
//! The months are worked out when the tab's rows change, not on every draw, and for more than 5,000 rows on a
//! background thread. The list is virtualized: a gallery of twenty years has hundreds of lines.

#[cfg(test)]
mod tests;

use crate::explorer::{ExplorerEvent, Rows, explorer};
use crate::kit::prelude::*;
use crate::platform::local_time::local_system_time;
use crate::{t, theme};
use glint_model::entries::SortKey;
use glint_model::format::{format_count, plural};
use glint_model::groups::GroupBy;
use gpui_kit::{ScrollStrategy, UniformListScrollHandle};
use std::ops::Range;
use std::path::PathBuf;

/// Rows above this many are grouped into months on a background thread.
const BACKGROUND_ABOVE: usize = 5_000;

/// The narrowest window the months show in, in rems.
const MIN_WIDTH_REM: f32 = 48.;

/// A line of the list is this tall, a year's heading as well as a month.
const LINE_HEIGHT_REM: f32 = 1.75;

/// What the view asks the window to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GalleryMonthsEvent {
    /// A month was chosen: the files show its first item, at this path, at their top.
    Go(PathBuf),
}

impl EventEmitter<GalleryMonthsEvent> for GalleryMonths {}

/// A month photos and videos were taken in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Month {
    pub year: i64,
    /// 0 for January to 11 for December.
    pub index: u32,
    pub count: usize,
    /// Its first photo or video, in the order shown (the path).
    pub first: PathBuf,
}

/// The months photos and videos were taken in, in the order shown (newest first), each with how many: runs of
/// the same month in `rows`, files only, skipping what has no date.
pub fn months_of(rows: &Rows) -> Vec<Month> {
    let mut months: Vec<Month> = Vec::new();
    for entry in rows.iter() {
        if entry.dir || entry.modified == 0 {
            continue;
        }
        let (year, month) = local_month(entry.modified);
        match months.last_mut() {
            Some(last) if last.year == year && last.index == month => last.count += 1,
            _ => months.push(Month {
                year,
                index: month,
                count: 1,
                first: entry.path.clone(),
            }),
        }
    }
    months
}

/// The local year and month (0 to 11) of a time in Unix milliseconds, by Windows' own time zone rules. A time
/// Windows can't convert falls back to UTC.
#[must_use]
pub fn local_month(ms: i64) -> (i64, u32) {
    local_system_time(ms).map_or_else(
        || utc_month(ms),
        |local| (i64::from(local.wYear), u32::from(local.wMonth).saturating_sub(1)),
    )
}

/// The UTC year and month (0 to 11) of a time.
fn utc_month(ms: i64) -> (i64, u32) {
    let (year, month, _) = glint_model::calendar::civil_from_days(ms.div_euclid(86_400_000));
    (year, month - 1)
}

/// A month's name, translated (`MONTHS[month]`); "" for a number past December.
#[must_use]
pub fn month_name(month: u32) -> SharedString {
    match month {
        0 => t!("January"),
        1 => t!("February"),
        2 => t!("March"),
        3 => t!("April"),
        4 => t!("May"),
        5 => t!("June"),
        6 => t!("July"),
        7 => t!("August"),
        8 => t!("September"),
        9 => t!("October"),
        10 => t!("November"),
        11 => t!("December"),
        _ => SharedString::default(),
    }
}

/// One line of the list: a year's heading, or one of its months.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Line {
    Year(i64),
    /// An index into the months.
    Month(usize),
}

/// The years and months, with a heading before the first month of each year.
fn lines_of(months: &[Month]) -> Vec<Line> {
    let mut lines = Vec::with_capacity(months.len() + months.len() / 6 + 1);
    for (i, month) in months.iter().enumerate() {
        if i == 0 || months.get(i - 1).is_none_or(|before| before.year != month.year) {
            lines.push(Line::Year(month.year));
        }
        lines.push(Line::Month(i));
    }
    lines
}

/// The gallery's years and months beside its list, newest first, each with how many photos and videos. It reads the
/// pane's rows and focus itself and emits no events. Placed at the list's end edge where the pane's tab shows the
/// Gallery (`is_gallery`) and the disk usage map is off, it is a 10 rem column with a border on its start edge, to be
/// given `h_full`; it draws nothing with fewer than two months or in a window narrower than `MIN_WIDTH_REM`.
pub struct GalleryMonths {
    pane: usize,
    months: Vec<Month>,
    lines: Vec<Line>,
    /// Numbers the background grouping, so an older result is dropped.
    seq: u64,
    scroll: UniformListScrollHandle,
    /// One focus handle (a tab stop) per month, so the keyboard reaches and moves between them.
    focus: Vec<FocusHandle>,
    /// The month last scrolled to, so the list scrolls when the focus moves to another month and not on every draw.
    scrolled_to: Option<usize>,
    _subscriptions: Vec<Subscription>,
}

impl GalleryMonths {
    /// The months of `pane`'s tab.
    pub fn new(pane: usize, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        let explorer = explorer(cx);
        let subscriptions = vec![
            cx.subscribe(&explorer, |this, _, event: &ExplorerEvent, cx| match event {
                ExplorerEvent::RowsChanged(_) | ExplorerEvent::TabsChanged | ExplorerEvent::ListingChanged { .. } => {
                    this.rebuild(cx);
                }
                _ => {}
            }),
            // The focused item's month is marked: redraw when the selection moves.
            cx.observe(&explorer, |_, _, cx| cx.notify()),
        ];
        let mut this = GalleryMonths {
            pane,
            months: Vec::new(),
            lines: Vec::new(),
            seq: 0,
            scroll: UniformListScrollHandle::new(),
            focus: Vec::new(),
            scrolled_to: None,
            _subscriptions: subscriptions,
        };
        this.rebuild(cx);
        this
    }

    /// The months shown, newest first.
    #[cfg(test)]
    #[must_use]
    pub fn months(&self) -> &[Month] {
        &self.months
    }

    /// Whether anything is drawn: two months or more.
    #[must_use]
    pub fn is_shown(&self) -> bool {
        self.months.len() >= 2
    }

    /// Groups the pane's rows into months again.
    fn rebuild(&mut self, cx: &mut Context<Self>) {
        // What was being grouped is old by now.
        self.seq += 1;
        // Only the Gallery has months: any other folder's rows are not walked for them. In another order than that of its
        // dates, a month's photos aren't together, nor are they in groups, unless those are the dates' own, newest first.
        let rows = {
            let explorer = explorer(cx);
            explorer
                .read(cx)
                .pane_tab(self.pane)
                .filter(|tab| tab.location.is_gallery() && tab.find.is_none())
                .filter(|tab| tab.sort.key == SortKey::Modified)
                .filter(|tab| !tab.rows.is_grouped() || tab.group == GroupBy::Date && tab.sort.desc)
                .map(|tab| tab.rows.clone())
        };
        let Some(rows) = rows else {
            self.set(Vec::new(), cx);
            return;
        };
        if rows.len() <= BACKGROUND_ABOVE {
            let months = months_of(&rows);
            self.set(months, cx);
            return;
        }
        let seq = self.seq;
        cx.spawn(async move |this, cx| {
            let months = cx.background_spawn(async move { months_of(&rows) }).await;
            this.update(cx, |this, cx| {
                if this.seq == seq {
                    this.set(months, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    fn set(&mut self, months: Vec<Month>, cx: &mut Context<Self>) {
        if months != self.months {
            self.lines = lines_of(&months);
            self.focus.truncate(months.len());
            while self.focus.len() < months.len() {
                self.focus.push(cx.focus_handle().tab_stop(true));
            }
            self.months = months;
            cx.notify();
        }
    }

    /// The index of the month the pane's focused item is in.
    fn current(&self, cx: &App) -> Option<usize> {
        let explorer = explorer(cx);
        let explorer = explorer.read(cx);
        let tab = explorer.pane_tab(self.pane)?;
        let entry = tab
            .selection
            .focus()
            .and_then(|focus| tab.rows.position_of(focus))
            .and_then(|at| tab.rows.get(at))?;
        if entry.modified == 0 {
            return None;
        }
        let (year, month) = local_month(entry.modified);
        self.months.iter().position(|m| m.year == year && m.index == month)
    }

    /// A click: the month's first item is selected and focused.
    fn go(&mut self, month: usize, cx: &mut Context<Self>) {
        let Some(first) = self.months.get(month).map(|m| m.first.clone()) else {
            return;
        };
        let pane = self.pane;
        explorer(cx).update(cx, |explorer, cx| {
            explorer.focus_pane(pane, cx);
            explorer.select_only(Some(&first), cx);
        });
        cx.emit(GalleryMonthsEvent::Go(first));
    }

    /// Keys on a month: Up and Down move to the previous and next month, Home and End to the first and last, Enter
    /// and Space select it. Keys with a modifier are the shortcuts' and pass by.
    fn on_key(&mut self, at: usize, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.modifiers.modified() {
            return;
        }
        let last = self.months.len().saturating_sub(1);
        let target = match event.keystroke.key.as_str() {
            "down" => (at + 1).min(last),
            "up" => at.saturating_sub(1),
            "home" => 0,
            "end" => last,
            "enter" | "space" => {
                self.go(at, cx);
                cx.stop_propagation();
                return;
            }
            _ => return,
        };
        if let Some(handle) = self.focus.get(target) {
            if let Some(line) = self.lines.iter().position(|l| *l == Line::Month(target)) {
                self.scroll.scroll_to_item(line, ScrollStrategy::Nearest);
            }
            handle.focus(window, cx);
            cx.notify();
            cx.stop_propagation();
        }
    }

    fn render_lines(&mut self, range: Range<usize>, _window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let t = theme::tokens(cx).clone();
        let here = self.current(cx);
        range
            .filter_map(|ix| {
                let line = *self.lines.get(ix)?;
                Some(match line {
                    Line::Year(year) => {
                        let label: SharedString = year.to_string().into();
                        div()
                            .id(("gallery-year", ix))
                            .role(Role::Heading)
                            .aria_label(label.clone())
                            .test_support()
                            .h(rems(LINE_HEIGHT_REM))
                            .w_full()
                            .flex_none()
                            .flex()
                            .items_end()
                            .px(space(3.))
                            .pb(space(1.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(t.foreground)
                            .child(label)
                            .into_any_element()
                    }
                    Line::Month(at) => {
                        let month = self.months.get(at)?;
                        let name = month_name(month.index);
                        let count = format_count(month.count);
                        // "January 2026": the name alone repeats every year, and a name shown twice must be told apart.
                        let label = t!("{month} {year}", month = name, year = month.year.to_string());
                        let (accent, foreground, muted) = (t.accent, t.foreground, t.muted_foreground);
                        let marked = here == Some(at);
                        let handle = self.focus.get(at)?.clone();
                        let ring = t.ring;
                        row_start()
                            .id(("gallery-month", at))
                            .role(Role::Button)
                            .aria_label(label)
                            .aria_description(plural(month.count, "item"))
                            .test_support()
                            .track_focus(&handle)
                            .focus(move |style| style.border_1().border_color(ring))
                            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                                this.on_key(at, event, window, cx);
                            }))
                            .h(rems(LINE_HEIGHT_REM))
                            .w_full()
                            .flex_none()
                            .justify_between()
                            .gap(space(2.))
                            .px(space(3.))
                            .text_color(muted)
                            .cursor_pointer()
                            .hover(move |style| style.bg(accent).text_color(foreground))
                            .when(marked, |button| {
                                button.bg(accent).font_weight(FontWeight::MEDIUM).text_color(foreground)
                            })
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.go(at, cx)))
                            .child(div().min_w_0().truncate().child(name))
                            .child(div().flex_none().child(count))
                            .into_any_element()
                    }
                })
            })
            .collect()
    }
}

impl Render for GalleryMonths {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Only in a wide enough window, and only with two months or more to go to.
        let wide = window.viewport_size().width >= window.rem_size() * MIN_WIDTH_REM;
        if !self.is_shown() || !wide {
            return div().into_any_element();
        }
        let t = theme::tokens(cx).clone();
        // Keep the focused item's month in view.
        let current = self.current(cx);
        if current != self.scrolled_to {
            self.scrolled_to = current;
            if let Some(line) = current.and_then(|at| self.lines.iter().position(|l| *l == Line::Month(at))) {
                self.scroll.scroll_to_item(line, ScrollStrategy::Nearest);
            }
        }
        let list = uniform_list(
            "gallery-months-list",
            self.lines.len(),
            cx.processor(GalleryMonths::render_lines),
        )
        .track_scroll(&self.scroll)
        .size_full();
        let frame = div()
            .id("gallery-months")
            .role(Role::Navigation)
            .aria_label(t!("Months"))
            .test_support()
            .relative()
            .h_full()
            .w(rems(10.))
            .flex_none()
            .py(space(2.))
            .text_size(theme::size::XS)
            .text_start()
            .border_color(t.border)
            .child(list)
            .vertical_scrollbar(&self.scroll);
        // A line on the edge the reading starts from: the left in English, the right in Arabic.
        if crate::i18n::is_rtl() {
            frame.border_r_1()
        } else {
            frame.border_l_1()
        }
        .into_any_element()
    }
}
