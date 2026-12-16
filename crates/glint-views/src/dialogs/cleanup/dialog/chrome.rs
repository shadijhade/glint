//! The dialog's frame: the header, the kind list, the options bar and the footer.

use super::frame::{Group, Pick, Snap, pick_item};
use super::{CleanupDialog, crumb_names};
use crate::dialogs::cleanup::Item;
use crate::dialogs::cleanup::model::{Cleanup, Outcome};
use crate::dialogs::cleanup::rules::{
    BadgeTier, Kind, Options, SIZES, grouping_at, grouping_titles, in_root, size_at, size_titles, sort_at, sort_titles,
    summary,
};
use crate::kit::prelude::*;
use crate::{i18n, state, t, theme};
use glint_model::format::{format_count, format_size};
use std::rc::Rc;

impl CleanupDialog {
    /// The folder as a breadcrumb, the badge for what was found, another folder, and Refresh (the dialog layer
    /// draws the title).
    pub(super) fn header(snap: &Snap, t: &theme::Tokens, mono: &SharedString, cx: &mut Context<Self>) -> Div {
        let badge = match &snap.outcome {
            Some(Outcome::Ready(ready))
                if !ready.scan.items.is_empty() && (snap.kind == Kind::Empty || ready.scan.total > 0) =>
            {
                Some((snap.kind.badge(&ready.scan), BadgeTier::of(&ready.scan)))
            }
            _ => None,
        };
        let refreshing = matches!(snap.outcome, Some(Outcome::Loading)) || snap.busy;
        row_start()
            .gap(space(2.))
            .child(
                icon(IconName::BrushCleaning)
                    .size_4()
                    .flex_none()
                    .text_color(t.muted_foreground),
            )
            .child(Self::root_crumb(snap, t, mono))
            .children(badge.map(|(badge, tier)| {
                // The badge's words are the kind's; only how loud it is changes: quiet when there is nothing to
                // free, amber for something, red for a very large amount (`HUGE`).
                let (words, fill) = match tier {
                    BadgeTier::Neutral => (t.muted_foreground, t.muted),
                    BadgeTier::Amber => (t.warning, t.warning.opacity(0.15)),
                    BadgeTier::Red => (t.destructive, t.destructive.opacity(0.15)),
                };
                div()
                    .id("cleanup-badge")
                    .role(Role::Status)
                    .aria_label(badge.clone())
                    .test_support()
                    .flex_none()
                    .rounded(theme::size::RADIUS)
                    .bg(fill)
                    .px(space(2.))
                    .py(space(0.5))
                    .text_size(theme::size::XS)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(words)
                    .child(badge)
            }))
            .child(
                Button::new("cleanup-change-folder")
                    .ghost()
                    .small()
                    .icon(IconName::FolderOpen)
                    .accessibility_label(t!("Change folder…"))
                    .tooltip(t!("Clean up another folder"))
                    .disabled(snap.busy)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.change_folder(window, cx);
                    })),
            )
            .child(
                Button::new("cleanup-refresh")
                    .ghost()
                    .small()
                    .icon(IconName::RefreshCw)
                    .accessibility_label(t!("Refresh"))
                    .tooltip(t!("Refresh (F5)"))
                    .loading(refreshing)
                    .disabled(snap.busy)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.park_focus(window, cx);
                        this.model.update(cx, Cleanup::refresh);
                    })),
            )
    }

    /// The folder being cleaned, as its drive and each folder below it, a chevron between them; the whole path is
    /// the tooltip and the group's name.
    fn root_crumb(snap: &Snap, t: &theme::Tokens, mono: &SharedString) -> impl IntoElement {
        let full = SharedString::from(snap.root.clone());
        let chevron = if i18n::is_rtl() {
            IconName::ChevronLeft
        } else {
            IconName::ChevronRight
        };
        let mut trail = row_start()
            .id("cleanup-root")
            .role(Role::Group)
            .aria_label(full.clone())
            .test_support()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap(space(1.))
            .text_size(theme::size::XS)
            .text_start()
            .text_color(t.muted_foreground)
            .font_family(mono.clone())
            .tooltip(move |window, cx| tooltip(full.clone(), window, cx));
        for (ix, name) in crumb_names(&snap.root).into_iter().enumerate() {
            if ix > 0 {
                trail = trail.child(
                    icon(chevron)
                        .size_3()
                        .flex_none()
                        .text_color(t.muted_foreground.opacity(0.6)),
                );
            }
            trail = trail.child(div().min_w_0().truncate().child(isolate(name)));
        }
        trail
    }

    /// The kinds, under their section's title.
    pub(super) fn nav(&self, snap: &Snap, t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let model = self.model.read(cx);
        let mut nav = col()
            .id("cleanup-nav")
            .role(Role::Navigation)
            .aria_label(t!("What to look for"))
            .test_support()
            .w(rems(12.))
            .flex_none()
            .gap(space(3.))
            .p(space(2.))
            .bg(t.chrome.opacity(0.6))
            .overflow_y_scrollbar();
        nav = if i18n::is_rtl() {
            nav.border_l_1()
        } else {
            nav.border_r_1()
        };
        nav = nav.border_color(t.border);
        for (s, (title, kinds)) in Kind::section_list().into_iter().enumerate() {
            let mut section = col()
                .id(("cleanup-section", s))
                .role(Role::TabList)
                .aria_label(title.clone())
                .aria_orientation(Orientation::Vertical)
                .test_support()
                .gap(space(0.5))
                .child(
                    div()
                        .px(space(2.))
                        .pb(space(0.5))
                        .text_size(theme::size::XXS)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(t.muted_foreground)
                        .child(title.to_uppercase()),
                );
            for kind in kinds {
                let label = kind.label();
                let count = model.found_count(kind).filter(|&n| n > 0);
                let ix = Kind::ALL.iter().position(|&k| k == kind).unwrap_or(0);
                let model = self.model.clone();
                let on = kind == snap.kind;
                section = section.child(
                    pick_item(
                        ("cleanup-kind", ix),
                        Pick::Tab,
                        label.clone(),
                        on,
                        ix,
                        Group {
                            handles: self.tab_focus.clone(),
                            on_pick: Rc::new(move |to, _, cx| {
                                if let Some(&kind) = Kind::ALL.get(to) {
                                    model.update(cx, |model, cx| model.select_kind(kind, cx));
                                }
                            }),
                            enabled: !snap.busy,
                        },
                        t,
                    )
                    .child(icon(kind.icon()).size_3p5().flex_none())
                    .child(div().flex_1().min_w_0().truncate().text_start().child(label))
                    .children(count.map(|n| {
                        div()
                            .flex_none()
                            .text_size(theme::size::XXS)
                            .text_color(t.muted_foreground)
                            .child(format_count(n))
                    })),
                );
            }
            nav = nav.child(section);
        }
        nav
    }

    /// A choice: its label, then the drop-down.
    pub(super) fn select_row(
        id: &'static str,
        label: SharedString,
        state: &Entity<SelectState<Vec<SharedString>>>,
        t: &theme::Tokens,
        disabled: bool,
    ) -> impl IntoElement {
        row_start()
            .id(id)
            .aria_disabled(disabled)
            .test_support()
            .flex_none()
            .items_center()
            .gap(space(1.5))
            .text_size(theme::size::XS)
            .child(div().text_color(t.muted_foreground).child(label.clone()))
            .child(
                div().w(space(44.)).child(
                    Select::new(state)
                        .id((id, 0usize))
                        .small()
                        .accessibility_label(label)
                        .disabled(disabled),
                ),
            )
    }

    /// "At least" was picked: the scan looks again with the new size.
    pub(super) fn pick_size(&mut self, title: &SharedString, cx: &mut Context<Self>) {
        let Some(&size) = size_titles().iter().position(|t| t == title).and_then(|i| SIZES.get(i)) else {
            return;
        };
        if self.model.read(cx).options().at_least != size {
            self.model
                .update(cx, |model, cx| model.change_options(|o| o.at_least = size, cx));
        }
    }

    /// Shows the box's choice as the options in force are (the model is the truth; a language change also
    /// re-words the titles).
    pub(super) fn sync_selects(&mut self, options: Options, window: &mut Window, cx: &mut Context<Self>) {
        fn show(
            state: &Entity<SelectState<Vec<SharedString>>>,
            titles: Vec<SharedString>,
            wanted: Option<IndexPath>,
            window: &mut Window,
            cx: &mut Context<CleanupDialog>,
        ) {
            let (words_changed, shown) = {
                let read = state.read(cx);
                let same = read
                    .selected_value()
                    .is_none_or(|title| titles.iter().any(|t| t == title));
                (!same, read.selected_index(cx))
            };
            if words_changed {
                state.update(cx, |state, cx| state.set_items(titles, window, cx));
            }
            if words_changed || shown != wanted {
                state.update(cx, |state, cx| state.set_selected_index(wanted, window, cx));
            }
        }
        show(&self.at_least, size_titles(), size_at(options.at_least), window, cx);
        show(&self.sort_key, sort_titles(), sort_at(self.sort.key), window, cx);
        show(
            &self.group_by,
            grouping_titles(),
            grouping_at(self.grouping),
            window,
            cx,
        );
    }

    /// What the kind looks for, and the options that shape it: the search box and the sort over the results too.
    pub(super) fn options_bar(
        &self,
        snap: &Snap,
        t: &theme::Tokens,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let picker = (snap.kind == Kind::Big).then(|| {
            Self::select_row("cleanup-at-least", t!("Minimum size"), &self.at_least, t, snap.busy).into_any_element()
        });
        // Projects are junk's own: the other kinds group as they did, so they aren't offered it.
        let grouping = (snap.kind == Kind::Junk).then(|| {
            Self::select_row("cleanup-group", t!("Group by"), &self.group_by, t, snap.busy).into_any_element()
        });
        let direction = if self.sort.desc {
            IconName::ArrowDown
        } else {
            IconName::ArrowUp
        };
        let direction_tip = if self.sort.desc {
            t!("Descending: press for ascending")
        } else {
            t!("Ascending: press for descending")
        };
        col()
            .gap(space(2.))
            .px(space(3.5))
            .py(space(2.))
            .border_b_1()
            .border_color(t.border)
            .child(
                row_start()
                    .gap(space(3.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_start()
                            .text_size(theme::size::XXS)
                            .text_color(t.muted_foreground)
                            .child(snap.kind.about()),
                    )
                    .children(picker)
                    .children(grouping),
            )
            .child(
                row_start()
                    .gap(space(2.))
                    .items_center()
                    .child(
                        div()
                            .id("cleanup-search")
                            .flex_1()
                            .min_w_0()
                            .max_w(rems(30.))
                            .on_key_down(clears_on_escape(&self.query))
                            .child(
                                Input::new(&self.query)
                                    .small()
                                    .cleanable(true)
                                    .aria_label(t!("Search the results by path")),
                            ),
                    )
                    .child(Self::select_row(
                        "cleanup-sort",
                        t!("Sort by"),
                        &self.sort_key,
                        t,
                        snap.busy,
                    ))
                    .child(
                        Button::new(("cleanup-sort-direction", 0usize))
                            .ghost()
                            .small()
                            .icon(direction)
                            .accessibility_label(direction_tip.clone())
                            .tooltip(direction_tip)
                            .disabled(snap.busy)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.sort = this.sort.toggled();
                                this.refilter(cx);
                                cx.notify();
                            })),
                    ),
            )
    }

    /// A centred message with an icon, for the states that are not a list.
    pub(super) fn notice(
        id: &'static str,
        role: Role,
        label: SharedString,
    ) -> impl ParentElement + Styled + IntoElement {
        col()
            .id(id)
            .role(role)
            .aria_label(label)
            .test_support()
            .w_full()
            .items_center()
            .justify_center()
            .gap(space(2.))
            .py(space(12.))
            .text_center()
            .text_size(theme::size::SM)
    }

    /// The summary, the quick ways to choose, None, and the big button.
    pub(super) fn footer(snap: &Snap, t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let ready = match &snap.outcome {
            Some(Outcome::Ready(ready)) if !ready.scan.items.is_empty() => Some(ready.clone()),
            _ => None,
        };
        let summary_text = ready
            .as_ref()
            .map(|ready| summary(snap.kind, &ready.scan))
            .unwrap_or_default();
        let chosen: Vec<&Item> = ready
            .as_ref()
            .map(|ready| {
                ready
                    .scan
                    .items
                    .iter()
                    .filter(|item| snap.chosen.contains(&item.path))
                    .collect()
            })
            .unwrap_or_default();
        let chosen_count = chosen.len();
        let chosen_bytes: u64 = chosen.iter().map(|item| item.size).sum();
        let total_count = ready.as_ref().map_or(0, |ready| ready.scan.items.len());
        let total_bytes = ready.as_ref().map_or(0, |ready| ready.scan.total);
        let shown_text = footer_words(&summary_text, chosen_count, chosen_bytes, total_count, total_bytes);
        let actions = ready.is_some().then(|| {
            let helpers = snap.kind.helpers().iter().enumerate().map(|(i, &helper)| {
                Button::new(("cleanup-helper", i))
                    .ghost()
                    .small()
                    .label(helper.label())
                    .tooltip(helper.title())
                    .disabled(snap.busy)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.apply_shown_helper(helper, cx);
                    }))
            });
                let label = if chosen_count == 0 {
                    t!("Recycle")
                } else if chosen_bytes > 0 {
                    t!(
                        "Recycle {count} · {size}",
                        count = format_count(chosen_count),
                        size = format_size(chosen_bytes)
                    )
                } else {
                    t!("Recycle {what}", what = snap.kind.count(chosen_count))
                };
                let main = Button::new("cleanup-recycle")
                    .danger()
                    .small()
                    .icon(IconName::Trash)
                    .label(label)
                    .tooltip(t!(
                        "Move them to the Recycle Bin: Ctrl+Z takes it back. Windows asks first about one too big for the Recycle Bin."
                    ))
                    .loading(snap.busy)
                    .disabled(snap.busy || chosen_count == 0)
                    .on_click(cx.listener(|this, _, window, cx| { this.park_focus(window, cx); this.recycle(window, cx); }));
            align_row(1.5)
                .flex_none()
                .children(helpers)
                .child(
                    Button::new("cleanup-none")
                        .ghost()
                        .small()
                        .label(t!("Select none"))
                        .disabled(snap.busy || snap.chosen.is_empty())
                        .on_click(cx.listener(|this, _, window, cx| { this.park_focus(window, cx); this.model.update(cx, Cleanup::choose_none); })),
                )
                .child(main)
        });
        row_start()
            .h(rems(2.5))
            .flex_none()
            .gap(space(2.))
            .px(space(3.5))
            .border_t_1()
            .border_color(t.border)
            .bg(t.chrome)
            .text_size(theme::size::XS)
            .text_color(t.muted_foreground)
            .child(
                div()
                    .id("cleanup-summary")
                    .role(Role::Status)
                    .aria_label(shown_text.clone())
                    .test_support()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_start()
                    .when(!summary_text.is_empty(), |line| {
                        let full = SharedString::from(summary_text.clone());
                        line.tooltip(move |window, cx| tooltip(full.clone(), window, cx))
                    })
                    .child(crate::kit::rtl_line(shown_text)),
            )
            .children(actions)
    }

    /// The ignored paths, each with a button that shows it again; nothing when there are none.
    pub(super) fn ignored_bar(&self, snap: &Snap, t: &theme::Tokens, cx: &mut Context<Self>) -> Option<AnyElement> {
        let ignored = self.model.read(cx).ignored_paths();
        if ignored.is_empty() {
            return None;
        }
        let title = t!("Ignored ({n})", n = format_count(ignored.len()));
        Some(
            row_start()
                .id("cleanup-ignored")
                .role(Role::Group)
                .aria_label(title.clone())
                .test_support()
                .flex_wrap()
                // A long list scrolls rather than making the dialog taller than the window.
                .max_h(rems(5.5))
                .overflow_y_scrollbar()
                .items_center()
                .gap(space(1.5))
                .px(space(3.5))
                .py(space(1.5))
                .border_b_1()
                .border_color(t.border)
                .text_size(theme::size::XXS)
                .text_color(t.muted_foreground)
                .child(icon(IconName::EyeOff).size_3p5().flex_none())
                .child(div().flex_none().child(title))
                .children(ignored.into_iter().enumerate().map(|(ix, path)| {
                    let shown = in_root(&snap.root, &path);
                    let full = SharedString::from(path.clone());
                    row_start()
                        .flex_none()
                        .max_w(rems(34.))
                        .items_center()
                        .gap(space(0.5))
                        .rounded(theme::size::RADIUS_SM)
                        .bg(t.muted.opacity(0.5))
                        .ps(1.5)
                        .child(
                            div()
                                .id(("cleanup-ignored-path", ix))
                                .min_w_0()
                                .truncate()
                                .tooltip(move |window, cx| tooltip(full.clone(), window, cx))
                                .child(isolate(shown)),
                        )
                        .child(
                            Button::new(("cleanup-unignore", ix))
                                .ghost()
                                .xsmall()
                                .icon(IconName::X)
                                .accessibility_label(t!("Stop ignoring it"))
                                .tooltip(t!("Show it again"))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.model.update(cx, |model, cx| model.unignore(&path, cx));
                                })),
                        )
                }))
                .into_any_element(),
        )
    }

    /// Recycles what is chosen, asking first (with how many and how much) unless Settings says not to.
    fn recycle(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let chosen = self.model.read(cx).chosen_items();
        if chosen.is_empty() || self.model.read(cx).busy() {
            return;
        }
        let ask = state::try_settings(cx).is_none_or(|settings| settings.cleanup.confirm_before_recycle);
        if !ask {
            self.model.update(cx, Cleanup::recycle);
            return;
        }
        let kind = self.model.read(cx).kind();
        let count = chosen.len();
        let size: u64 = chosen.iter().map(|item| item.size).sum();
        let message = if size > 0 {
            t!(
                "Move {what} ({size}) to the Recycle Bin?",
                what = kind.count(count),
                size = format_size(size)
            )
        } else {
            t!("Move {what} to the Recycle Bin?", what = kind.count(count))
        };
        let model = self.model.clone();
        crate::dialogs::confirm(
            window,
            cx,
            t!("Move to the Recycle Bin"),
            message,
            t!("Move"),
            crate::dialogs::Question::Danger,
            move |_, cx| {
                model.update(cx, Cleanup::recycle);
            },
        );
    }
}

/// The footer's line: what was found, or, once something is chosen, what is chosen of it ("3 of 51 chosen ·
/// 40 of 251 GB").
fn footer_words(summary_text: &str, chosen: usize, chosen_bytes: u64, total: usize, total_bytes: u64) -> SharedString {
    if chosen == 0 {
        return summary_text.to_owned().into();
    }
    if total_bytes > 0 {
        t!(
            "{chosen} of {total} chosen · {chosen_size} of {total_size}",
            chosen = format_count(chosen),
            total = format_count(total),
            chosen_size = format_size(chosen_bytes),
            total_size = format_size(total_bytes)
        )
    } else {
        t!(
            "{chosen} of {total} chosen",
            chosen = format_count(chosen),
            total = format_count(total)
        )
    }
}
