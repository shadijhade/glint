//! The day list's rows, and the cache that keeps the list from being rebuilt every frame.

use super::list::{Item, Shown, flatten, kind_icon, kind_label, kind_tone};
use super::model::Filter;
use super::words::{describe, in_recycle_bin, old_folder, time_of_day};
use super::{HistoryDialog, list};
use crate::explorer::NavOptions;
use crate::kit::label_and_value;
use crate::kit::prelude::*;
use crate::{explorer, i18n, t, theme};
use glint_core::index::HistoryKind as Kind;
use glint_core::index::{HistoryAnswer, HistoryEvent};
use glint_model::format::format_full_date;
use glint_model::location::Location;
use glint_model::paths::parent_path;
use std::path::PathBuf;
use std::rc::Rc;

/// Where a row says an item was and, when it has moved on since, the folder it is in now, set apart by the
/// language's separator.
pub(super) fn place_line(place: &str, moved_on_to: Option<&str>) -> String {
    match moved_on_to {
        Some(path) => {
            let now_in = t!("now in {folder}", folder = parent_path(path));
            i18n::join(&[place, &now_in], i18n::Separator::Dot)
        }
        None => place.to_owned(),
    }
}

impl HistoryDialog {
    /// The kind of change, as a badge in its color.
    fn kind_badge(kind: Kind, tone: Hsla) -> impl IntoElement {
        row_start()
            .w(space(22.))
            .flex_none()
            .items_center()
            .gap(space(1.))
            .rounded(theme::size::RADIUS_SM)
            .px(space(1.5))
            .py(space(0.5))
            .font_weight(FontWeight::MEDIUM)
            .text_color(tone)
            .bg(tone.opacity(0.15))
            .child(icon(kind_icon(kind)).size_3().flex_none())
            .child(kind_label(kind))
    }

    /// The button that shows the item where it is now or opens the folder it was in, if there is one.
    fn jump_button(
        index: usize,
        still_there: bool,
        jump: Option<(Location, Option<PathBuf>, SharedString)>,
    ) -> impl IntoElement {
        let icon_name = if still_there {
            IconName::FolderInput
        } else {
            IconName::FolderOpen
        };
        row_start()
            .w(space(14.))
            .flex_none()
            .justify_end()
            .children(jump.map(|(folder, select, title)| {
                Button::new(("history-open", index))
                    .ghost()
                    .xsmall()
                    .icon(icon_name)
                    .tooltip(title.clone())
                    .accessibility_label(title)
                    .on_click(move |_, window, cx| {
                        // The dialog closes first, then the folder opens (with the item selected, when it's there).
                        window.close_dialog(cx);
                        let mut options = NavOptions::default();
                        if let Some(path) = select.clone() {
                            options = options.selecting(path);
                        }
                        explorer::explorer(cx).update(cx, |explorer, cx| {
                            explorer.navigate(folder.clone(), options, cx);
                        });
                    })
            }))
    }

    /// One change: its badge, its name and place, its time, and a button to show it where it is now or to open
    /// the folder it was in. `index` is the change's place in the answer. `first` and `last` say where it sits in
    /// its day's card: the card's top and bottom edges are drawn by its first and last rows.
    fn event_row(index: usize, e: &HistoryEvent, (first, last): (bool, bool), t: &theme::Tokens) -> impl IntoElement {
        let kind = e.kind;
        let tone = kind_tone(kind, t);
        let (name, place) = describe(e);
        // Still in the Recycle Bin is no place to show: it's restored from there.
        let still_there = e.now.as_deref().filter(|path| !in_recycle_bin(path));
        let place_text = place_line(&place, still_there.filter(|path| e.to.as_deref() != Some(*path)));
        // What the button does: show it where it is now, or open the folder it was in.
        // The index names paths as text.
        let jump: Option<(Location, Option<PathBuf>, SharedString)> = match (still_there, old_folder(e)) {
            (Some(path), _) => Some((
                Location::parse(path).parent(),
                Some(PathBuf::from(path)),
                t!("Show it where it is now: {now}", now = path),
            )),
            (None, Some(folder)) => {
                let title = t!("Open the folder it was in: {folder}", folder = folder.as_str());
                Some((Location::parse(&folder), None, title))
            }
            (None, None) => None,
        };
        let action = Self::jump_button(index, still_there.is_some(), jump);

        row_start()
            .id(("history-row", index))
            .role(Role::Group)
            .aria_label(label_and_value(
                &kind_label(kind),
                &i18n::join(&[name.as_str(), &place], i18n::Separator::Comma),
            ))
            .test_support()
            .items_center()
            .gap(space(3.))
            .px(space(3.))
            .py(space(2.))
            .text_size(theme::size::XS)
            // The day's card: its sides and the line under each row, its top on the first row, its corners at both
            // ends.
            .border_x_1()
            .border_b_1()
            .border_color(t.border)
            .bg(t.card)
            .when(first, |this| this.border_t_1().rounded_t(theme::size::RADIUS_LG))
            .when(last, |this| this.rounded_b(theme::size::RADIUS_LG))
            .hover(|style| style.bg(t.accent))
            .child(Self::kind_badge(kind, tone))
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .align_start()
                    .text_start()
                    .child(
                        div()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(t.foreground)
                            .truncate()
                            .child(isolate(name)),
                    )
                    .child(
                        div()
                            .text_color(t.muted_foreground)
                            .truncate()
                            .child(isolate(place_text)),
                    ),
            )
            .child(
                div()
                    .id(("history-time", index))
                    .flex_none()
                    .text_color(t.muted_foreground)
                    .tooltip({
                        let full: SharedString = format_full_date(e.time).into();
                        move |window, cx| tooltip(full.clone(), window, cx)
                    })
                    .child(time_of_day(e.time)),
            )
            .child(action)
    }

    /// The day list: `list` draws the headings and changes on screen only, and asks for each one as it scrolls into
    /// view. Each row reads its change from the cached items and the shared answer; nothing is regrouped here.
    pub(super) fn day_list(&self, loading: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let rows = list(
            self.list.clone(),
            cx.processor(|this: &mut Self, ix: usize, _: &mut Window, cx: &mut Context<Self>| {
                let t = theme::tokens(cx).clone();
                let items = this.shown.items.clone();
                let Some(item) = items.get(ix) else {
                    return div().into_any_element();
                };
                match item {
                    Item::Day(heading) => div()
                        .px(space(1.))
                        .pt(space(if ix == 0 { 0. } else { 4. }))
                        .pb(space(1.5))
                        .text_size(theme::size::XS)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(t.muted_foreground)
                        .child(heading.clone())
                        .into_any_element(),
                    Item::Change(at) => {
                        let Some(event) = this.shown.answer.as_ref().and_then(|answer| answer.events.get(*at)) else {
                            return div().into_any_element();
                        };
                        // The card's top is drawn by its first row (the one after a heading), its bottom by its last.
                        let first = !matches!(
                            ix.checked_sub(1).and_then(|prev| items.get(prev)),
                            Some(Item::Change(_))
                        );
                        let last = !matches!(items.get(ix + 1), Some(Item::Change(_)));
                        div()
                            .px(space(1.))
                            .child(Self::event_row(*at, event, (first, last), &t))
                            .into_any_element()
                    }
                }
            }),
        )
        .flex_1()
        .min_h_0()
        .w_full();
        // A flex column, so the list (a flex child that fills it) gets the body's height to scroll within.
        col()
            .id("history-days")
            .flex_1()
            .min_h_0()
            .w_full()
            .when(loading, |this| this.opacity(0.6))
            .child(rows)
    }

    /// Rebuilds the day list when the answer or the filter has changed (see [`Shown`]).
    pub(super) fn refresh_shown(&mut self, key: (u64, Filter), answer: Option<Rc<HistoryAnswer>>, now: i64) {
        if self.shown.key != Some(key) {
            let items = answer
                .as_deref()
                .map(|answer| flatten(&answer.events, self.filter, now))
                .unwrap_or_default();
            let count = items.iter().filter(|item| matches!(item, Item::Change(_))).count();
            // A new list starts at the top; a redraw for any other reason keeps the place (the reset is only here).
            self.list.reset(items.len());
            self.shown = Shown {
                key: Some(key),
                answer,
                items: Rc::new(items),
                count,
            };
        }
    }
}
