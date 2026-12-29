//! The dialog's frame: the header, the kind list, the options bar and the footer.

use super::frame::{Group, Pick, Snap, pick_item};
use super::{CleanupDialog, crumb_names};
use crate::components::keyed::keyed;
use crate::dialogs::cleanup::model::{Cleanup, Outcome};
use crate::dialogs::cleanup::rules::{
    BadgeTier, Kind, Options, SIZES, grouping_at, grouping_titles, in_root, size_at, size_titles, sort_at, sort_titles,
    summary,
};
use crate::explorer::Deleting;
use crate::kit::prelude::*;
use crate::{actions, i18n, state, t, theme};
use glint_core::recycle::has_no_bin;
use glint_model::format::{format_count, format_size};
use glint_model::paths::base_name;
use std::rc::Rc;

impl CleanupDialog {
    /// What is looked for and the badge for what was found, over the folder as a breadcrumb, with another folder and
    /// Refresh at its end.
    pub(super) fn header(snap: &Snap, t: &theme::Tokens, cx: &mut Context<Self>) -> Div {
        let badge = match &snap.outcome {
            Some(Outcome::Ready(ready))
                if !ready.scan.items.is_empty() && (snap.kind == Kind::Empty || ready.scan.total > 0) =>
            {
                Some((snap.kind.badge(&ready.scan), BadgeTier::of(&ready.scan)))
            }
            _ => None,
        };
        let badge = badge.map(|(badge, tier)| {
            // The badge's words are the kind's; only how loud it is changes: quiet when there is nothing to
            // free, amber for something, red for a very large amount (`HUGE`).
            let (words, fill) = match tier {
                BadgeTier::Neutral => (t.muted_foreground, t.muted),
                BadgeTier::Amber => (theme::Tone::Amber.bar_text(t.dark), t.warning.opacity(0.15)),
                BadgeTier::Red => (t.destructive, t.destructive.opacity(0.15)),
            };
            div()
                .id("cleanup-badge")
                .role(Role::Status)
                .aria_label(badge.clone())
                .test_support()
                .flex_none()
                .rounded_full()
                .bg(fill)
                .px(space(2.5))
                .py(space(0.5))
                .text_size(theme::size::XS)
                .font_weight(FontWeight::MEDIUM)
                .text_color(words)
                .child(badge)
        });
        let title = col()
            // Clear of the dialog's close button.
            .map(|words| {
                if i18n::is_rtl() {
                    words.pl(space(8.))
                } else {
                    words.pr(space(8.))
                }
            })
            .gap(space(0.5))
            .child(
                row_start()
                    .gap(space(2.5))
                    .child(
                        div()
                            .text_size(rems(1.375))
                            .line_height(rems(1.75))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(snap.kind.label()),
                    )
                    .children(badge),
            )
            .child(div().text_color(t.muted_foreground).child(snap.kind.about()));
        col()
            .flex_none()
            .gap(space(3.))
            .px(space(6.))
            .pt(space(5.))
            .pb(space(2.))
            .child(title)
            .child(Self::place(snap, t, cx))
    }

    /// The folder that is looked through, another one, and Refresh.
    fn place(snap: &Snap, t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let refreshing = matches!(snap.outcome, Some(Outcome::Loading)) || snap.busy;
        row_start()
            .gap(space(1.))
            .child(Self::root_crumb(snap, t))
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
    fn root_crumb(snap: &Snap, t: &theme::Tokens) -> impl IntoElement + use<> {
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

    /// The kinds, under the dialog's name and their section's title: the dialog's start side, from its top to its foot.
    pub(super) fn nav(&self, snap: &Snap, t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let model = self.model.read(cx);
        let mut kinds_of = col()
            .id("cleanup-nav")
            .role(Role::Navigation)
            .aria_label(t!("What to look for"))
            .test_support()
            .w_full()
            .flex_1()
            .min_h_0()
            .gap(space(3.))
            .px(space(2.5))
            .pb(space(3.))
            .overflow_y_scrollbar();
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
                        .pb(space(1.))
                        .text_size(theme::size::XS)
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(t.muted_foreground)
                        .child(title),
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
                    .child(icon(kind.icon()).size_4().flex_none().text_color(if on {
                        t.primary
                    } else {
                        t.muted_foreground
                    }))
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
            kinds_of = kinds_of.child(section);
        }
        // As round as the dialog inside its border, whose corners it has.
        let corner = theme::size::RADIUS_XL - px(1.);
        let nav = col()
            .flex_none()
            .w(space(52.))
            .h_full()
            .bg(theme::glass::side(t.chrome, cx))
            .border_color(t.border);
        let nav = if i18n::is_rtl() {
            nav.border_l_1().rounded_tr(corner).rounded_br(corner)
        } else {
            nav.border_r_1().rounded_tl(corner).rounded_bl(corner)
        };
        nav.child(
            div()
                .flex_none()
                .px(space(4.5))
                .pt(space(4.5))
                .pb(space(4.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(t!("Clean up")),
        )
        .child(kinds_of)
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
                div().w(space(36.)).child(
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
            .flex_none()
            .px(space(6.))
            .pb(space(3.))
            .border_b_1()
            .border_color(t.border)
            .child(
                row_start()
                    .flex_wrap()
                    .gap_x(space(3.))
                    .gap_y(space(2.))
                    .items_center()
                    .child(
                        div().id("cleanup-search").flex_1().min_w(rems(12.)).child(
                            Input::new(&self.query)
                                .small()
                                .prefix(icon(IconName::Search).size_3p5().text_color(t.muted_foreground))
                                .cleanable(true)
                                .aria_label(t!("Search the results by path")),
                        ),
                    )
                    .children(picker)
                    .children(grouping)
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
            .tells(role, label)
            .test_support()
            .w_full()
            .items_center()
            .justify_center()
            .gap(space(2.))
            .py(space(12.))
            .text_center()
            .text_size(theme::size::SM)
    }

    /// The footer's facts to draw: the answer's, or the last one's (kept, greyed) while a fresh look runs.
    fn footer_shown(&mut self, snap: &Snap) -> Option<(Foot, bool)> {
        let loading = matches!(snap.outcome, Some(Outcome::Loading));
        let current = Foot::of(snap);
        // A fresh look has no answer of its own yet: the last one's line stays, greyed, so the footer doesn't
        // blank while it runs.
        if !loading {
            self.last_footer.clone_from(&current);
        }
        if let Some(foot) = current {
            Some((foot, false))
        } else if loading {
            self.last_footer
                .clone()
                .filter(|last| last.kind == snap.kind && last.root == snap.root)
                .map(|last| (last, true))
        } else {
            None
        }
    }

    /// The action that lists everything found, when the answer says there is more; it waits while a look runs.
    fn show_everything_button(shown: Option<&(Foot, bool)>, snap: &Snap, cx: &mut Context<Self>) -> Option<Button> {
        let (foot, greyed) = shown.filter(|(foot, _)| foot.more > 0)?;
        let more = format_count(foot.more);
        Some(
            Button::new("cleanup-show-everything")
                .ghost()
                .small()
                .icon(IconName::List)
                .label(t!("Show everything"))
                .tooltip(t!("List everything found: {n} more than is listed", n = more))
                .disabled(*greyed || snap.busy)
                .on_click(cx.listener(|this, _, window, cx| {
                    this.park_focus(window, cx);
                    this.model.update(cx, Cleanup::show_everything);
                })),
        )
    }

    /// The quick ways to choose, None, and at the end Delete for good and Recycle; nothing while a fresh look
    /// has no answer to act on.
    fn footer_actions(shown: Option<&(Foot, bool)>, snap: &Snap, cx: &mut Context<Self>) -> Option<Div> {
        let (foot, greyed) = shown?;
        if *greyed {
            return None;
        }
        let chosen_count = foot.chosen;
        let chosen_bytes = foot.chosen_bytes;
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
        let no_bin = has_no_bin(&snap.root);
        let label = if no_bin {
            t!("Delete for good")
        } else if chosen_count == 0 {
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
            .tooltip(if no_bin {
                t!("There is no Recycle Bin on this drive: they can't be restored afterwards")
            } else {
                keyed(
                    "Move them to the Recycle Bin: {0} takes it back. Windows asks first about one too big for the Recycle Bin.",
                    &[&actions::Undo],
                )
            })
            .loading(snap.busy && snap.going != Some(Deleting::ForGood))
            .disabled(snap.busy || chosen_count == 0)
            .on_click(cx.listener(|this, _, window, cx| {
                this.park_focus(window, cx);
                this.remove(Deleting::ToRecycleBin, window, cx);
            }));
        // Where there is no Recycle Bin, the big button is this one already.
        let for_good = (!no_bin).then(|| {
            Button::new("cleanup-delete-for-good")
                .danger()
                .outline()
                .small()
                .label(t!("Delete for good"))
                .loading(snap.going == Some(Deleting::ForGood))
                .disabled(snap.busy || chosen_count == 0)
                .on_click(cx.listener(|this, _, window, cx| {
                    this.park_focus(window, cx);
                    this.remove(Deleting::ForGood, window, cx);
                }))
        });
        // The quick ways to choose, one compact row, then what takes the chosen away, at the end: on a line of its own
        // where the dialog is too narrow for both.
        Some(
            row_start()
                .flex_wrap()
                .items_center()
                .gap(space(2.))
                .child(
                    align_row(1.5).flex_wrap().min_w_0().children(helpers).child(
                        Button::new("cleanup-none")
                            .ghost()
                            .small()
                            .label(t!("Select none"))
                            .disabled(snap.busy || snap.chosen.is_empty())
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.park_focus(window, cx);
                                this.model.update(cx, Cleanup::choose_none);
                            })),
                    ),
                )
                .child(
                    row_start()
                        .flex_grow(1.)
                        .flex_wrap()
                        .min_w_0()
                        .items_center()
                        .gap(space(2.))
                        .child(div().flex_1())
                        .children(for_good)
                        .child(main),
                ),
        )
    }

    /// The footer: the line about what was found and what is chosen, then the quick ways to choose and Recycle.
    pub(super) fn footer(
        &mut self,
        snap: &Snap,
        t: &theme::Tokens,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let shown = self.footer_shown(snap);
        let line = shown.as_ref().map(|(foot, _)| foot.words());
        // With nothing found there is nothing to say or to choose.
        if line.is_none() && !snap.empties_hint {
            return None;
        }
        let greyed = shown.as_ref().is_some_and(|(_, greyed)| *greyed);
        let show_everything = Self::show_everything_button(shown.as_ref(), snap, cx);
        // A recycle's rescan listed fewer: folders may be empty now. It only offers to look; it never recycles.
        let check_empties = snap.empties_hint.then(|| {
            Button::new("cleanup-check-empties")
                .ghost()
                .small()
                .icon(IconName::FolderX)
                .label(t!("Check for folders that are now empty"))
                .tooltip(t!(
                    "Looks below this folder for folders that are empty now, after the recycle"
                ))
                .disabled(snap.busy)
                .on_click(cx.listener(|this, _, window, cx| {
                    this.park_focus(window, cx);
                    this.model.update(cx, Cleanup::check_empties);
                }))
        });
        // Both rows keep their height with nothing in them, so the results don't move as looks come and go.
        let actions = Self::footer_actions(shown.as_ref(), snap, cx).unwrap_or_else(|| div().h(rems(1.5)));
        let footer = col()
            .flex_none()
            .gap(space(1.))
            .px(space(6.))
            .py(space(2.5))
            .border_t_1()
            .border_color(t.border)
            .text_size(theme::size::XS)
            .text_color(t.muted_foreground)
            .child(
                row_start()
                    .h(rems(1.5))
                    .items_center()
                    .gap(space(2.))
                    .child(
                        div()
                            .id("cleanup-summary")
                            .role(Role::Status)
                            .aria_label(line.clone().unwrap_or_default())
                            .test_support()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_start()
                            .when(greyed, |line| line.opacity(0.55))
                            .when_some(line.clone(), |line, text| {
                                line.tooltip(move |window, cx| tooltip(text.clone(), window, cx))
                            })
                            .children(line.map(crate::kit::rtl_line)),
                    )
                    .children(check_empties)
                    .children(show_everything),
            )
            .child(actions);
        Some(footer)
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

    /// Recycles what is chosen, asking first (with how many and how much) unless Settings says not to, or deletes it for
    /// good, as `how` says. That is always asked about: nothing brings it back, and the button is beside Recycle.
    fn remove(&mut self, how: Deleting, window: &mut Window, cx: &mut Context<Self>) {
        let chosen = self.model.read(cx).chosen_items();
        if chosen.is_empty() || self.model.read(cx).busy() {
            return;
        }
        let ask = how == Deleting::ForGood
            || state::try_settings(cx).is_none_or(|settings| settings.cleanup.confirm_before_recycle);
        if !ask {
            self.model.update(cx, |model, cx| model.remove(how, cx));
            return;
        }
        let model = self.model.read(cx);
        let what = model.kind().count(chosen.len());
        let size: u64 = chosen.iter().map(|item| item.size).sum();
        let (title, message, yes) = if how == Deleting::ForGood || has_no_bin(model.root()) {
            let one = match chosen.as_slice() {
                [one] => Some(base_name(&one.path)),
                _ => None,
            };
            (
                t!("Delete for good"),
                crate::notices::for_good_question(one, &what),
                t!("Delete"),
            )
        } else {
            let message = if size > 0 {
                t!(
                    "Move {what} ({size}) to the Recycle Bin?",
                    what = what,
                    size = format_size(size)
                )
            } else {
                t!("Move {what} to the Recycle Bin?", what = what)
            };
            (t!("Move to the Recycle Bin"), message, t!("Move"))
        };
        let model = self.model.clone();
        crate::dialogs::confirm(
            window,
            cx,
            title,
            message,
            yes,
            crate::dialogs::Question::Danger,
            move |_, cx| {
                model.update(cx, |model, cx| model.remove(how, cx));
            },
        );
    }
}

/// The footer's facts from one answer: what was found, and what is chosen of it. Kept so the line can stay,
/// greyed, while a fresh look runs.
#[derive(Clone)]
pub(super) struct Foot {
    /// The folder and the kind it is of, so a line is not kept into another.
    root: String,
    kind: Kind,
    /// What the look found, as the summary says it.
    summary: SharedString,
    chosen: usize,
    chosen_bytes: u64,
    total: usize,
    total_bytes: u64,
    /// How many were found past what is listed.
    more: usize,
}

impl Foot {
    /// The footer's facts for the answer shown, when it has items.
    fn of(snap: &Snap) -> Option<Foot> {
        let Some(Outcome::Ready(ready)) = &snap.outcome else {
            return None;
        };
        if ready.scan.items.is_empty() {
            return None;
        }
        // Summing walks the whole answer, so it is skipped while nothing is chosen (a wide answer can be long).
        let (chosen, chosen_bytes) = if snap.chosen.is_empty() {
            (0, 0)
        } else {
            ready
                .scan
                .items
                .iter()
                .filter(|item| snap.chosen.contains(&item.path))
                .fold((0usize, 0u64), |(count, bytes), item| (count + 1, bytes + item.size))
        };
        Some(Foot {
            root: snap.root.clone(),
            kind: snap.kind,
            summary: summary(snap.kind, &ready.scan).into(),
            chosen,
            chosen_bytes,
            total: ready.scan.items.len(),
            total_bytes: ready.scan.total,
            more: ready.scan.more,
        })
    }

    /// The line: what is chosen of what was found, then what was found ("1 of 51 chosen · 40 of 251 GB · 51
    /// folders · …"). The choice comes first so a narrow footer cuts the summary, not it.
    fn words(&self) -> SharedString {
        let selection = if self.chosen == 0 || self.total_bytes == 0 {
            t!(
                "{chosen} of {total} chosen",
                chosen = format_count(self.chosen),
                total = format_count(self.total)
            )
        } else {
            t!(
                "{chosen} of {total} chosen · {chosen_size} of {total_size}",
                chosen = format_count(self.chosen),
                total = format_count(self.total),
                chosen_size = format_size(self.chosen_bytes),
                total_size = format_size(self.total_bytes)
            )
        };
        i18n::join(&[selection.to_string(), self.summary.to_string()], i18n::Separator::Dot).into()
    }
}
