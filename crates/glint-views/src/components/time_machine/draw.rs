//! Drawing the panel: its header, the scrubber with its rail, and the list of what changed.

use super::{
    AnyElement, App, Button, ButtonCustomVariant, ButtonVariants as _, Context, Disableable as _, Div, ElementId,
    EntryDelta, FilterKind, FluentBuilder as _, FontWeight, Header, Hsla, Icon, IconName, InteractiveElement as _,
    IntoElement, Logical as _, Moment, MomentSource, MouseButton, MouseDownEvent, MouseMoveEvent, ParentElement as _,
    Range, RestoreSource, Role, SharedString, Spinner, StatefulInteractiveElement as _, Styled as _, TabState,
    TestSupportExt as _, TimeEntry, TimeMachineView, back_icon, canvas, col, div, format_count, format_date,
    format_size, forward_icon, i18n, icon, look, panel_header, px, rail, relative, row_start, shared, space,
    summarize_entries, t, theme, tool_button, tooltip, uniform_list,
};

impl TimeMachineView {
    /// The panel's title with the folder, the buttons that step through the snapshots, and Close.
    pub(super) fn header(state: &TabState, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let none = state.moments.is_empty();
        panel_header(
            Header {
                close_id: "tm-close".into(),
                glyph: IconName::RotateCcwClock,
                title: t!("Time Machine"),
                subtitle: Some(state.folder.clone().into()),
                tools: vec![
                    tool_button(
                        "tm-prev",
                        back_icon(),
                        t!("Older snapshot"),
                        t!("Older snapshot (Left arrow)"),
                        cx.listener(|this, _, _, cx| this.step(-1, cx)),
                    )
                    .disabled(none)
                    .into_any_element(),
                    tool_button(
                        "tm-next",
                        forward_icon(),
                        t!("Newer snapshot"),
                        t!("Newer snapshot (Right arrow)"),
                        cx.listener(|this, _, _, cx| this.step(1, cx)),
                    )
                    .disabled(none)
                    .into_any_element(),
                ],
                close_name: None,
            },
            cx.listener(|this, _, _, cx| this.close(cx)),
            t,
        )
        .into_any_element()
    }

    /// The timeline: source chips, the sparkline, the rail with its playhead, and the stop's line.
    pub(super) fn scrubber(
        &self,
        state: &TabState,
        t: &theme::Tokens,
        now_ms: i64,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if state.moments.is_empty() && state.loading.moments {
            return row_start()
                .w_full()
                .px(space(4.))
                .py(space(3.))
                .items_center()
                .gap(space(2.))
                .border_b_1()
                .border_color(t.stroke)
                .child(Spinner::new().color(t.primary))
                .child(div().text_size(theme::size::XS).child(t!("Scanning snapshots…")))
                .into_any_element();
        }
        if state.moments.is_empty() {
            // Nothing found: the body says so once, in its own words.
            return div().into_any_element();
        }
        let visible_ix = state.visible();
        let times: Vec<i64> = visible_ix.iter().map(|&i| state.moments[i].timestamp_ms).collect();
        let width = f32::from(self.geom.borrow().bounds.size.width);
        let gap = if width > 1.0 {
            (10.0 / width).max(0.002)
        } else {
            rail::MIN_GAP
        };
        let places = rail::positions(&times, gap);
        let bars = rail::density(&times);
        {
            let mut geom = self.geom.borrow_mut();
            geom.positions.clone_from(&places);
            geom.visible.clone_from(&visible_ix);
        }
        let chips = Self::source_chips(state, t, cx);
        let rail_box = self.rail_box(state, &visible_ix, &places, t, now_ms, cx);
        col()
            .w_full()
            .px(space(4.))
            .py(space(2.5))
            .gap(space(1.5))
            .border_b_1()
            .border_color(t.stroke)
            .child(
                row_start()
                    .w_full()
                    .min_h(space(6.))
                    .items_center()
                    .justify_between()
                    .gap(space(2.))
                    .children(chips)
                    .when(state.loading.moments, |r| {
                        r.child(
                            row_start()
                                .items_center()
                                .gap(space(1.5))
                                .child(Spinner::new().color(t.muted_foreground))
                                .child(
                                    div()
                                        .text_size(theme::size::XS)
                                        .text_color(t.muted_foreground)
                                        .child(t!("Still looking for more…")),
                                ),
                        )
                    }),
            )
            .child(Self::sparkline(&bars, t))
            .child(rail_box)
            .when_some(state.selected_moment().cloned(), |bar, m| {
                bar.child(Self::stop_line(state, &m, t, now_ms, cx))
            })
            .into_any_element()
    }

    /// The chips: which sources' stops the rail shows.
    fn source_chips(state: &TabState, t: &theme::Tokens, cx: &mut Context<Self>) -> Option<Div> {
        let present = state.sources_present();
        (present.len() > 1).then(|| {
            let mut row = row_start().items_center().gap(space(1.5)).flex_wrap().child(
                pill("tm-source-all", t!("All"), state.source_filter.is_none(), None, t, cx)
                    .on_click(cx.listener(|this, _, _, cx| {
                        if let Some(tab) = this.tab_id(cx) {
                            shared(cx).update(cx, |m, cx| m.set_source_filter(tab, None, cx));
                        }
                    }))
                    .child(div().px(space(1.5)).text_size(theme::size::XS).child(t!("All"))),
            );
            for (n, source) in present.iter().copied().enumerate() {
                let color = rail::source_color(source, t);
                let label = source_label(source);
                let count = state.moments.iter().filter(|m| m.kind.source() == source).count();
                row = row.child(
                    pill(
                        ("tm-source", n),
                        label.clone(),
                        state.source_filter == Some(source),
                        Some(color),
                        t,
                        cx,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(tab) = this.tab_id(cx) {
                            shared(cx).update(cx, |m, cx| m.set_source_filter(tab, Some(source), cx));
                        }
                    }))
                    .child(
                        row_start()
                            .items_center()
                            .gap(space(1.))
                            .px(space(1.5))
                            .child(div().size(px(7.)).rounded_full().bg(color))
                            .child(div().text_size(theme::size::XS).child(label))
                            .child(
                                div()
                                    .text_size(theme::size::XS)
                                    .text_color(t.muted_foreground)
                                    .child(format_count(count)),
                            ),
                    ),
                );
            }
            row
        })
    }

    /// The sparkline of how crowded the history is, drawn quietly over the rail.
    fn sparkline(bars: &[f32], t: &theme::Tokens) -> Div {
        row_start()
            .w_full()
            .h(px(16.))
            .items_end()
            .children(bars.iter().enumerate().map(|(i, v)| {
                div()
                    .id(("tm-bar", i))
                    .flex_1()
                    .mx(px(0.5))
                    .h(px((2.0 + v * 14.0).min(16.0)))
                    .rounded_t(px(1.))
                    .bg(t.muted_foreground.opacity(0.16 + 0.22 * v))
            }))
    }

    /// The stops on the rail, each a button.
    fn ticks(
        state: &TabState,
        visible_ix: &[usize],
        places: &[f32],
        t: &theme::Tokens,
        now_ms: i64,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let rtl = i18n::is_rtl();
        visible_ix
            .iter()
            .enumerate()
            .map(|(v, &mi)| {
                let m = &state.moments[mi];
                let active = mi == state.selected;
                let color = rail::source_color(m.kind.source(), t);
                let name = rail::stop_name(m, now_ms);
                let tip = rail::stop_words(m, now_ms);
                div()
                    .id(("tm-moment", mi))
                    .role(Role::Button)
                    .aria_label(name)
                    .test_support()
                    .absolute()
                    .left(relative(along(rtl, places.get(v).copied().unwrap_or(0.5))))
                    .ml(px(-6.))
                    .top_0()
                    .w(px(12.))
                    .h_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .tooltip(move |window, cx| tooltip(tip.clone(), window, cx))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if let Some(tab) = this.tab_id(cx) {
                            shared(cx).update(cx, |model, cx| model.select_moment(tab, mi, cx));
                            window.focus(&this.focus_handle, cx);
                        }
                    }))
                    .child(
                        div()
                            .w(px(2.))
                            .h(px(if active { 24. } else { 14. }))
                            .rounded_full()
                            .bg(color.opacity(if active { 1. } else { 0.85 })),
                    )
                    .into_any_element()
            })
            .collect()
    }

    /// The playhead, on the stop shown when the rail has it.
    fn playhead(
        &self,
        state: &TabState,
        visible_ix: &[usize],
        places: &[f32],
        t: &theme::Tokens,
        now_ms: i64,
    ) -> Option<AnyElement> {
        let rtl = i18n::is_rtl();
        visible_ix.iter().position(|&i| i == state.selected).map(|v| {
            let m = &state.moments[state.selected];
            let color = rail::source_color(m.kind.source(), t);
            div()
                .id(("tm-playhead", self.pane))
                .role(Role::Slider)
                .aria_label(t!("Time Machine position"))
                .aria_description(rail::stop_name(m, now_ms))
                .test_support()
                .absolute()
                .left(relative(along(rtl, places.get(v).copied().unwrap_or(0.5))))
                .ml(px(-7.))
                .top_0()
                .w(px(14.))
                .h_full()
                .flex()
                .flex_col()
                .items_center()
                .child(
                    div()
                        .size(px(12.))
                        .flex_none()
                        .rounded_full()
                        .bg(t.background)
                        .border_2()
                        .border_color(color),
                )
                .child(div().w(px(2.)).flex_1().bg(color.opacity(0.7)))
                .into_any_element()
        })
    }

    /// The rail: its line, the stops and the playhead, pressed and dragged to move the playhead.
    fn rail_box(
        &self,
        state: &TabState,
        visible_ix: &[usize],
        places: &[f32],
        t: &theme::Tokens,
        now_ms: i64,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ticks = Self::ticks(state, visible_ix, places, t, now_ms, cx);
        let playhead = self.playhead(state, visible_ix, places, t, now_ms);
        let geom = self.geom.clone();
        let dragging = self.dragging.clone();
        let drag_move = self.dragging.clone();
        div()
            .id(("tm-rail", self.pane))
            .role(Role::Group)
            .aria_label(t!("Timeline"))
            .w_full()
            .h(px(40.))
            .px(px(7.))
            .cursor_pointer()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                    window.focus(&this.focus_handle, cx);
                    dragging.set(true);
                    this.playhead_to(ev.position.x, true, cx);
                }),
            )
            .on_mouse_move(cx.listener(move |this, ev: &MouseMoveEvent, _, cx| {
                if drag_move.get() && ev.dragging() {
                    this.playhead_to(ev.position.x, true, cx);
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, cx| this.end_drag(cx)))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _, _, cx| this.end_drag(cx)))
            .child(
                div()
                    .relative()
                    .size_full()
                    .child(
                        canvas(
                            move |bounds, _, _| {
                                geom.borrow_mut().bounds = bounds;
                                bounds
                            },
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .size_full(),
                    )
                    .child(
                        div()
                            .absolute()
                            .left_0()
                            .right_0()
                            .top(px(19.))
                            .h(px(2.))
                            .rounded_full()
                            .bg(t.stroke),
                    )
                    .children(ticks)
                    .children(playhead),
            )
            .into_any_element()
    }

    /// The stop shown: its name and when it was, what changed since, and the filters of the entries.
    fn stop_line(state: &TabState, m: &Moment, t: &theme::Tokens, now_ms: i64, cx: &mut Context<Self>) -> Div {
        let (deleted_n, modified_n, unchanged_n) = summarize_entries(&state.entries);
        let summary = t!(
            "{deleted} deleted · {modified} modified · {unchanged} unchanged",
            deleted = format_count(deleted_n),
            modified = format_count(modified_n),
            unchanged = format_count(unchanged_n)
        );
        let make_filter = |id: &'static str, kind: FilterKind, label: SharedString, cx: &mut Context<Self>| {
            pill(id, label.clone(), state.filter == kind, None, t, cx)
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(tab) = this.tab_id(cx) {
                        shared(cx).update(cx, |model, cx| model.set_filter(tab, kind, cx));
                    }
                }))
                .child(div().px(space(1.5)).text_size(theme::size::XS).child(label))
        };
        // In a narrow pane the filters go under the words.
        row_start()
            .w_full()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(space(2.))
            .child(
                row_start()
                    .min_w_0()
                    .flex_wrap()
                    .items_center()
                    .gap_x(space(2.))
                    .child(
                        div()
                            .text_size(theme::size::XS)
                            .font_weight(FontWeight::MEDIUM)
                            .child(rail::stop_words(m, now_ms)),
                    )
                    .child(
                        div()
                            .text_size(theme::size::XS)
                            .text_color(t.muted_foreground)
                            .child(summary),
                    ),
            )
            .child(
                row_start()
                    .items_center()
                    .gap(space(1.))
                    .child(make_filter("tm-filter-all", FilterKind::All, t!("All"), cx))
                    .child(make_filter(
                        "tm-filter-changes",
                        FilterKind::ChangesOnly,
                        t!("Changes only"),
                        cx,
                    ))
                    .child(make_filter("tm-filter-deleted", FilterKind::Deleted, t!("Deleted"), cx)),
            )
    }

    /// The entries of the stop shown, or why there are none.
    pub(super) fn body(&self, state: &TabState, t: &theme::Tokens, now_ms: i64, cx: &mut Context<Self>) -> AnyElement {
        let filtered_idx = state.filtered_entries();
        if state.loading.entries {
            col()
                .flex_1()
                .size_full()
                .items_center()
                .justify_center()
                .gap(space(2.))
                .child(Spinner::new().color(t.primary))
                .child(
                    div()
                        .text_size(theme::size::XS)
                        .text_color(t.muted_foreground)
                        .child(t!("Reading snapshot…")),
                )
                .into_any_element()
        } else if let Some(err) = state.error.as_ref().map(ToString::to_string) {
            col()
                .flex_1()
                .size_full()
                .items_center()
                .justify_center()
                .gap(space(2.))
                .px(space(6.))
                .child(icon(IconName::TriangleAlert).size_6().text_color(t.warning))
                .child(div().text_size(theme::size::SM).child(err))
                .into_any_element()
        } else if state.moments.is_empty() && state.loading.moments {
            // Still asking the sources: the strip above has the spinner, and "nothing" is not known yet.
            div().flex_1().into_any_element()
        } else if state.moments.is_empty() {
            let why = if glint_core::fsx::on_other_computer(&state.folder) {
                glint_core::versions::Error::NotOnADrive.to_string().into()
            } else {
                t!(
                    "Windows keeps them when System Protection is on for the drive (its restore points) or a backup makes shadow copies; then a file's versions show here from the next one on."
                )
            };
            notice(IconName::RotateCcwClock, t!("No past versions yet"), why, t)
        } else if filtered_idx.is_empty() {
            notice(
                IconName::Clock,
                t!("No matching items in this snapshot"),
                t!("Switch filters or pick another point on the timeline above."),
                t,
            )
        } else {
            self.entry_list(state, filtered_idx, now_ms, cx)
        }
    }

    /// The entries that pass the filter, a row each.
    fn entry_list(
        &self,
        state: &TabState,
        filtered_idx: Vec<usize>,
        now_ms: i64,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let entries = state.entries.clone();
        let folder = state.folder.clone();
        let row_count = filtered_idx.len();
        let on_row = state.row;
        uniform_list(
            "tm-entries",
            row_count,
            cx.processor(move |_this, range: Range<usize>, _, cx| {
                let t = theme::tokens(cx).clone();
                range
                    .filter_map(|row_pos| {
                        let ix = *filtered_idx.get(row_pos)?;
                        let entry = entries.get(ix)?;
                        Some(Self::entry_row(ix, entry, &folder, on_row == Some(ix), now_ms, &t, cx))
                    })
                    .collect()
            }),
        )
        .track_scroll(&self.scroll)
        .flex_1()
        .size_full()
        .into_any_element()
    }

    /// One entry: its icon, name and what changed, its size and date, and what can be done with it.
    fn entry_row(
        ix: usize,
        entry: &TimeEntry,
        folder: &str,
        at_row: bool,
        now_ms: i64,
        t: &theme::Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let when: SharedString = if entry.modified > 0 {
            format_date(entry.modified, Some(now_ms), i18n::language()).into()
        } else {
            SharedString::default()
        };
        let size_label: SharedString = if entry.dir {
            t!("Folder")
        } else {
            format_size(entry.size).into()
        };
        let badge = delta_badge(&entry.delta, t);
        let hover = t.accent;
        row_start()
            .id(("tm-row", ix))
            .role(Role::ListItem)
            .aria_label(match &badge {
                Some((label, _)) => {
                    SharedString::from(i18n::join(&[entry.name.as_str(), label], i18n::Separator::Comma))
                }
                None => SharedString::from(entry.name.clone()),
            })
            .test_support()
            .w_full()
            .h(space(9.))
            .px(space(4.))
            .gap(space(2.))
            .items_center()
            .justify_between()
            .border_b_1()
            .border_color(t.stroke.opacity(0.4))
            .when(at_row, |r| r.bg(t.selected))
            .hover(move |s| s.bg(hover))
            .on_click(cx.listener(move |this, _, window, cx| {
                if let Some(tab) = this.tab_id(cx) {
                    shared(cx).update(cx, |m, cx| m.pick_row(tab, ix, cx));
                    window.focus(&this.focus_handle, cx);
                }
            }))
            .child(Self::entry_name(entry, badge, t))
            .child(Self::entry_facts(ix, entry, folder, size_label, when, t, cx))
            .into_any_element()
    }

    /// An entry's icon and name, and the badge that says what changed.
    fn entry_name(entry: &TimeEntry, badge: Option<(SharedString, Hsla)>, t: &theme::Tokens) -> impl IntoElement {
        row_start()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap(space(2.))
            .child(
                icon(if entry.dir { IconName::Folder } else { IconName::File })
                    .size_4()
                    .flex_none()
                    .text_color(t.muted_foreground),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(theme::size::SM)
                    .child(entry.name.clone()),
            )
            .when_some(badge, |row, (label, color)| {
                row.child(
                    div()
                        .px(space(1.5))
                        .py(px(1.))
                        .rounded_full()
                        .bg(color.opacity(0.16))
                        .text_color(color)
                        .text_size(theme::size::XS)
                        .child(label),
                )
            })
    }

    /// An entry's size and date, and what can be done with it.
    fn entry_facts(
        ix: usize,
        entry: &TimeEntry,
        folder: &str,
        size_label: SharedString,
        when: SharedString,
        t: &theme::Tokens,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        row_start()
            .flex_none()
            .items_center()
            .gap(space(3.))
            .child(
                div()
                    .w(space(19.))
                    .whitespace_nowrap()
                    .text_end()
                    .text_size(theme::size::XS)
                    .text_color(t.muted_foreground)
                    .child(size_label),
            )
            .child(
                div()
                    .w(space(36.))
                    .whitespace_nowrap()
                    .text_end()
                    .text_size(theme::size::XS)
                    .text_color(t.muted_foreground)
                    .child(when),
            )
            .children(Self::entry_actions(ix, entry, folder, cx))
    }

    /// Quick Look, Compare with today and Restore, for what each can be done to.
    fn entry_actions(ix: usize, entry: &TimeEntry, folder: &str, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let can_compare = !entry.dir
            && !matches!(entry.delta, EntryDelta::Deleted)
            && !matches!(entry.restore, RestoreSource::UsnMoved { .. });
        let can_restore = match &entry.restore {
            RestoreSource::UsnMoved { now_path, .. } => now_path.is_some(),
            RestoreSource::ShadowPath(_) => true,
        };
        let mut actions = Vec::new();
        if look::can_look(entry) {
            actions.push(
                Button::new(("tm-look", ix))
                    .compact()
                    .ghost()
                    .icon(Icon::new(IconName::Eye))
                    .accessibility_label(t!("Quick Look {name}", name = entry.name.clone()))
                    .tooltip(t!("Quick Look (Space)"))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if let Some(tab) = this.tab_id(cx) {
                            shared(cx).update(cx, |m, cx| m.pick_row(tab, ix, cx));
                        }
                        this.quick_look_row(window, cx);
                    }))
                    .into_any_element(),
            );
        }
        if can_compare {
            let (cmp_entry, cmp_folder) = (entry.clone(), folder.to_string());
            actions.push(
                Button::new(("tm-compare", ix))
                    .compact()
                    .ghost()
                    .label(t!("Compare"))
                    .accessibility_label(t!("Compare {name} with today", name = entry.name.clone()))
                    .on_click(cx.listener(move |_, _, _, cx| {
                        Self::compare_entry(&cmp_folder, cmp_entry.clone(), cx);
                    }))
                    .into_any_element(),
            );
        }
        if can_restore {
            let (row_entry, restore_folder) = (entry.clone(), folder.to_string());
            actions.push(
                Button::new(("tm-restore", ix))
                    .compact()
                    .ghost()
                    .icon(Icon::new(IconName::RotateCcw))
                    .label(t!("Restore"))
                    .accessibility_label(t!("Restore {name}", name = entry.name.clone()))
                    .on_click(cx.listener(move |_, _, _, cx| {
                        Self::restore_entry(restore_folder.clone(), row_entry.clone(), cx);
                    }))
                    .into_any_element(),
            );
        }
        actions
    }
}

pub(super) fn source_label(source: MomentSource) -> SharedString {
    match source {
        MomentSource::VssShadow => t!("Windows Restore"),
        MomentSource::UsnActivity => t!("Journal"),
    }
}

pub(super) fn delta_badge(delta: &EntryDelta, t: &theme::Tokens) -> Option<(SharedString, Hsla)> {
    match delta {
        EntryDelta::Deleted => Some((t!("Deleted since"), t.destructive)),
        EntryDelta::Modified { .. } => Some((t!("Modified"), theme::Tone::Amber.bar_text(t.dark))),
        EntryDelta::Unchanged => None,
    }
}

/// A small toggle button: the source chips and the entries filter.
pub(super) fn pill(
    id: impl Into<ElementId>,
    label: SharedString,
    on: bool,
    dot: Option<Hsla>,
    t: &theme::Tokens,
    cx: &App,
) -> Button {
    let tone = dot.unwrap_or(t.primary);
    Button::new(id)
        .compact()
        .custom(
            ButtonCustomVariant::new(cx)
                .color(if on { tone.opacity(0.2) } else { t.accent.opacity(0.4) })
                .foreground(if on { t.foreground } else { t.muted_foreground })
                .hover(t.pressed)
                .active(t.pressed),
        )
        .border_1()
        .border_color(if on { tone } else { t.stroke })
        .accessibility_label(label)
}

/// Where on the rail a stop at `place` (0 for the oldest, 1 for the newest) is: in a right-to-left window the oldest
/// is at the right.
pub(super) fn along(rtl: bool, place: f32) -> f32 {
    if rtl { 1.0 - place } else { place }
}

/// A centered icon, a line and a smaller one under it, where the entries would be.
pub(super) fn notice(glyph: IconName, title: SharedString, detail: SharedString, t: &theme::Tokens) -> AnyElement {
    col()
        .flex_1()
        .size_full()
        .items_center()
        .justify_center()
        .gap(space(2.))
        .px(space(6.))
        .child(icon(glyph).size_8().text_color(t.muted_foreground))
        .child(
            div()
                .text_size(theme::size::SM)
                .font_weight(FontWeight::MEDIUM)
                .child(title),
        )
        .child(
            div()
                .max_w(space(110.))
                .text_center()
                .text_size(theme::size::XS)
                .text_color(t.muted_foreground)
                .child(detail),
        )
        .into_any_element()
}
