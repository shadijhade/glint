//! The day list's rows, and the cache that keeps the list from being rebuilt every frame.

use super::list::{Item, Shown, flatten, kind_icon, kind_label, kind_tone};
use super::model::Filter;
use super::words::{describe, in_recycle_bin, old_folder, time_of_day};
use super::{HistoryDialog, list};
use crate::explorer::NavOptions;
use crate::kit::prelude::*;
use crate::kit::{label_and_value, one_line};
use crate::{explorer, i18n, t, theme};
use glint_core::index::HistoryKind as Kind;
use glint_core::index::{HistoryAnswer, HistoryEvent};
use glint_model::format::format_full_date;
use glint_model::location::Location;
use glint_model::paths::parent_path;
use std::path::PathBuf;
use std::rc::Rc;

/// The group of a row, whose button shows while the pointer is on it.
const ROW_GROUP: &str = "history-row";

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

/// Where the button of a change leads.
pub(super) struct Jump {
    pub folder: Location,
    /// The item that is selected there.
    pub select: Option<PathBuf>,
    pub icon: IconName,
    /// What the button does, as its tooltip.
    pub title: SharedString,
}

/// Where the button of `e` leads: to the item where it is now, or into the folder it was in.
pub(super) fn jump_of(e: &HistoryEvent) -> Option<Jump> {
    // Still in the Recycle Bin is no place to show: it's restored from there. The index names paths as text.
    if let Some(path) = e.now.as_deref().filter(|path| !in_recycle_bin(path)) {
        return Some(Jump {
            folder: Location::parse(path).parent(),
            select: Some(PathBuf::from(path)),
            icon: IconName::FolderInput,
            title: t!("Show it where it is now: {now}", now = path),
        });
    }
    let folder = old_folder(e)?;
    Some(Jump {
        folder: Location::parse(&folder),
        select: None,
        icon: IconName::FolderOpen,
        title: t!("Open the folder it was in: {folder}", folder = folder.as_str()),
    })
}

impl HistoryDialog {
    /// The kind of change, as its sign in its color.
    fn kind_sign(kind: Kind, t: &theme::Tokens) -> impl IntoElement + use<> {
        row()
            .size(space(8.))
            .flex_none()
            .justify_center()
            .rounded(theme::size::RADIUS_LG)
            .bg(t.muted)
            .child(icon(kind_icon(kind)).size_4().text_color(kind_tone(kind, t)))
    }

    /// The button of a change that leads somewhere. A `quiet` one shows only while the pointer is on its row, or the
    /// keyboard on it.
    fn jump_button(index: usize, jump: Option<Jump>, quiet: bool) -> impl IntoElement {
        row_start()
            .id(("history-open-place", index))
            .w(space(7.))
            .flex_none()
            .pack_end()
            .when(quiet, |button| {
                button
                    .opacity(0.)
                    .group_hover(ROW_GROUP, |button| button.opacity(1.))
                    .focus_within(|button| button.opacity(1.))
            })
            .children(jump.map(|jump| {
                Button::new(("history-open", index))
                    .ghost()
                    .xsmall()
                    .icon(jump.icon)
                    .tooltip(jump.title.clone())
                    .accessibility_label(jump.title)
                    .on_click(move |_, window, cx| {
                        // The dialog closes first, then the folder opens (with the item selected, when it's there).
                        window.close_dialog(cx);
                        let mut options = NavOptions::default();
                        if let Some(path) = jump.select.clone() {
                            options = options.selecting(path);
                        }
                        explorer::explorer(cx).update(cx, |explorer, cx| {
                            explorer.navigate(jump.folder.clone(), options, cx);
                        });
                    })
            }))
    }

    /// One change: its sign, its name and place, what happened to it and `when`, and the button that leads to `jump`,
    /// which is `quiet` where many rows have one. `index` is the change's place in the answer.
    pub(super) fn event_row(
        index: usize,
        e: &HistoryEvent,
        when: SharedString,
        jump: Option<Jump>,
        quiet: bool,
        t: &theme::Tokens,
    ) -> impl IntoElement + use<> {
        let kind = e.kind;
        let (name, place) = describe(e);
        // Still in the Recycle Bin is no place to name: it's restored from there.
        let still_there = e.now.as_deref().filter(|path| !in_recycle_bin(path));
        let place_text = place_line(&place, still_there.filter(|path| e.to.as_deref() != Some(*path)));
        let action = Self::jump_button(index, jump, quiet);

        row_start()
            .id(("history-row", index))
            .role(Role::Group)
            .aria_label(label_and_value(
                &kind_label(kind),
                &i18n::join(&[name.as_str(), &place], i18n::Separator::Comma),
            ))
            .test_support()
            .group(ROW_GROUP)
            .w_full()
            .items_center()
            .gap(space(3.))
            .px(space(2.))
            .py(space(1.5))
            .text_size(theme::size::XS)
            .rounded(theme::size::RADIUS)
            .hover(|style| style.bg(t.accent))
            .child(Self::kind_sign(kind, t))
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .align_start()
                    .text_start()
                    .child(
                        div()
                            .text_size(theme::size::SM)
                            .text_color(t.foreground)
                            .max_w_full()
                            .child(one_line(("history-name", index), isolate(name))),
                    )
                    .child(
                        div()
                            .text_color(t.muted_foreground)
                            .max_w_full()
                            .child(one_line(("history-place", index), isolate(place_text))),
                    ),
            )
            .child(
                col()
                    .id(("history-time", index))
                    .flex_none()
                    .map(|end| {
                        if i18n::is_rtl() {
                            end.items_start()
                        } else {
                            end.items_end()
                        }
                    })
                    .text_color(t.muted_foreground)
                    .tooltip({
                        let full: SharedString = format_full_date(e.time).into();
                        move |window, cx| tooltip(full.clone(), window, cx)
                    })
                    .child(kind_label(kind))
                    .child(when),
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
                        .px(space(2.))
                        .pt(space(if ix == 0 { 0. } else { 4. }))
                        .pb(space(1.))
                        .text_size(theme::size::XS)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(t.muted_foreground)
                        .child(heading.clone())
                        .into_any_element(),
                    Item::Change(at) => {
                        let Some(event) = this.shown.answer.as_ref().and_then(|answer| answer.events.get(*at)) else {
                            return div().into_any_element();
                        };
                        let time = time_of_day(event.time).into();
                        Self::event_row(*at, event, time, jump_of(event), true, &t).into_any_element()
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
