//! The results list and its lines: a group's heading and an item with its thumbnail.

use super::frame::{Frame, Mark, Snap, box_mark};
use super::{CleanupDialog, ROW, THUMB};
use crate::components::file_grid::thumbnail::{self, Look};
use crate::dialogs::cleanup::DAY;
use crate::dialogs::cleanup::model::Outcome;
use crate::dialogs::cleanup::rules::{Group, Kind, Line, Ready, entry_of, in_root};
use crate::kit::prelude::*;
use crate::{i18n, t, theme};
use glint_model::file_types::{is_picture_or_video, kind_of};
use glint_model::format::{format_count, format_date, format_size, now_ms, plural};
use glint_model::paths::base_name;
use std::ops::Range;
use std::rc::Rc;

impl CleanupDialog {
    /// One line of the results.
    pub(super) fn line(
        &self,
        ix: usize,
        line: Line,
        frame: &Frame,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let on_cursor = frame.focused && ix == self.cursor;
        match line {
            Line::Group(g) => Self::group_line(ix, g, on_cursor, frame, cx),
            Line::Row { item, .. } => self.item_line(ix, item, on_cursor, frame, window, cx),
        }
    }

    /// The heading of a group of results: its checkbox, its title, how many it holds and their size, and what is
    /// chosen of them.
    pub(super) fn group_line(
        ix: usize,
        g: usize,
        on_cursor: bool,
        frame: &Frame,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (t, ready) = (&frame.t, &*frame.ready);
        let Some(group) = ready.groups.get(g) else {
            return div().into_any_element();
        };
        let mut chosen = 0usize;
        let mut chosen_size = 0u64;
        for item in group
            .items
            .iter()
            .filter_map(|&item| ready.scan.items.get(item))
            .filter(|item| frame.chosen.contains(&item.path))
        {
            chosen += 1;
            chosen_size += item.size;
        }
        let mark = if chosen == 0 {
            Mark::Off
        } else if chosen == group.items.len() {
            Mark::All
        } else {
            Mark::Some
        };
        let (named, parts) = group_facts(group, chosen, chosen_size, frame.kind.folders(), t);
        row_start()
            .id(("cleanup-line", ix))
            .role(Role::CheckBox)
            .aria_label(named)
            .aria_toggled(match mark {
                Mark::Off => Toggled::False,
                Mark::Some => Toggled::Mixed,
                Mark::All => Toggled::True,
            })
            .aria_disabled(frame.busy)
            .test_support()
            .h(ROW)
            .px(space(3.))
            .gap(space(2.))
            .when(!frame.busy, Styled::cursor_pointer)
            .border_b_1()
            .border_color(t.border)
            .bg(if on_cursor { t.accent } else { t.muted.opacity(0.4) })
            .text_size(theme::size::XS)
            .when(!frame.busy, |row| {
                row.on_click(cx.listener(move |this, _, window, cx| {
                    window.focus(&this.focus, cx);
                    this.cursor = ix;
                    this.model.update(cx, |model, cx| model.toggle_line(ix, cx));
                }))
            })
            .child(box_mark(mark, t))
            .children(crate::kit::set_apart(parts, i18n::Separator::Dot))
            .into_any_element()
    }

    /// A found file or folder: its checkbox, picture, path, date and size.
    pub(super) fn item_line(
        &self,
        ix: usize,
        item: usize,
        on_cursor: bool,
        frame: &Frame,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (t, ready, mono) = (&frame.t, &*frame.ready, &frame.mono);
        let Some(found) = ready.scan.items.get(item) else {
            return div().into_any_element();
        };
        let on = frame.chosen.contains(&found.path);
        let shown_path = in_root(&frame.root, &found.path);
        let ignore_path = found.path.clone();
        let ignore_label = if frame.kind.folders() {
            t!("Ignore this folder")
        } else {
            t!("Ignore this file")
        };
        let entry = entry_of(frame.kind, found);
        let kind = kind_of(&entry);
        let mark = self.item_mark(&entry, kind, window, cx);
        let date_text = (found.date > 0).then(|| format_date(found.date, None, i18n::language()));
        let date = date_text
            .as_ref()
            .map(|text| Self::item_date(ix, found.date, text.clone(), frame));
        let size_shown = found.size > 0 || !frame.kind.folders();
        let mut facts: Vec<String> = vec![shown_path.clone()];
        if size_shown {
            facts.push(format_size(found.size));
        }
        facts.extend(date_text.clone());
        let named = i18n::join(&facts, i18n::Separator::Comma);
        let full_path = SharedString::from(found.path.clone());
        row_start()
            .id(("cleanup-line", ix))
            .role(Role::CheckBox)
            .aria_label(named)
            .aria_toggled(if on { Toggled::True } else { Toggled::False })
            .aria_disabled(frame.busy)
            .test_support()
            .h(ROW)
            .px(space(3.))
            .gap(space(2.))
            .when(!frame.busy, Styled::cursor_pointer)
            .border_b_1()
            .border_color(t.border)
            .bg(if on_cursor {
                t.accent
            } else if on {
                t.primary.opacity(0.04)
            } else {
                t.background.opacity(0.)
            })
            .when(!frame.busy, |row| row.hover(|row| row.bg(t.accent.opacity(0.4))))
            .text_size(theme::size::XS)
            .when(!frame.busy, |row| {
                row.on_click(cx.listener(move |this, _, window, cx| {
                    window.focus(&this.focus, cx);
                    this.cursor = ix;
                    this.model.update(cx, |model, cx| model.toggle_line(ix, cx));
                }))
            })
            .child(box_mark(if on { Mark::All } else { Mark::Off }, t))
            .child(mark)
            .child(
                col().flex_1().min_w_0().align_start().child(
                    div()
                        .id(("cleanup-path", ix))
                        .max_w_full()
                        .truncate()
                        .font_family(mono.clone())
                        .tooltip(move |window, cx| tooltip(full_path.clone(), window, cx))
                        .child(isolate(shown_path)),
                ),
            )
            .children(date)
            .when(size_shown, |line| {
                line.child(div().w(rems(4.)).flex_none().text_end().child(format_size(found.size)))
            })
            .child(
                Button::new(("cleanup-reveal", ix))
                    .ghost()
                    .small()
                    .icon(IconName::FolderInput)
                    .accessibility_label(t!("Show it in its folder"))
                    .tooltip(t!("Show it in its folder"))
                    .disabled(frame.busy)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.reveal(ix, window, cx);
                    })),
            )
            .child(
                Button::new(("cleanup-ignore", ix))
                    .ghost()
                    .small()
                    .icon(IconName::EyeOff)
                    .accessibility_label(ignore_label.clone())
                    .tooltip(ignore_label)
                    .disabled(frame.busy)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.model.update(cx, |model, cx| model.ignore(&ignore_path, cx));
                    })),
            )
            .into_any_element()
    }

    /// What stands before an item's path: its thumbnail when it is a picture or a video, else its kind's icon.
    fn item_mark(
        &self,
        entry: &glint_model::entries::FileEntry,
        kind: &glint_model::file_types::Kind,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if !entry.dir && is_picture_or_video(entry) {
            let look = self.thumbs.read(cx).look(entry, THUMB, window.scale_factor());
            let look = if matches!(look, Look::Icon) { Look::Icon } else { look };
            div()
                .flex_none()
                .size(px(THUMB))
                .overflow_hidden()
                .rounded(theme::size::RADIUS_SM)
                .child(thumbnail::thumbnail_square(&look, kind, THUMB, 18., false, cx))
                .into_any_element()
        } else {
            let tone = theme::kind_tone(kind, cx);
            icon(kind_icon(kind.icon))
                .size(rems(0.875))
                .flex_none()
                .text_color(tone.color)
                .into_any_element()
        }
    }

    /// An item's date, with what the date is of in a tooltip.
    fn item_date(ix: usize, date: i64, text: String, frame: &Frame) -> impl IntoElement {
        let t = &frame.t;
        // Developer junk of a project untouched for a month is quieter: it is the safer to clear.
        let old = frame.kind == Kind::Junk && date < frame.now - 30 * DAY;
        let tip = frame.kind.dated();
        div()
            .id(("cleanup-date", ix))
            .flex_none()
            .text_size(theme::size::XXS)
            .text_color(if old { t.muted_foreground } else { t.foreground })
            .tooltip(move |window, cx| tooltip(tip.clone(), window, cx))
            .child(text)
    }

    /// The results area: a message for each state that isn't a list, else the list.
    pub(super) fn results(
        &mut self,
        snap: &Snap,
        height: Pixels,
        t: &theme::Tokens,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.page = super::page_rows(height, window.rem_size());
        let folder = base_name(&snap.root).to_string();
        let folder = if folder.is_empty() { snap.root.clone() } else { folder };
        let shown_folder = isolate(folder.clone());
        let body = match &snap.outcome {
            None | Some(Outcome::Loading) => Self::loading_notice(&folder, &shown_folder, t, cx),
            Some(Outcome::Stopped) => Self::stopped_notice(t, cx),
            Some(Outcome::Failed(reason)) => Self::failed_notice(&folder, &shown_folder, reason, t, cx),
            Some(Outcome::Ready(ready)) if ready.scan.items.is_empty() => Self::nothing_found_notice(ready, snap, t),
            Some(Outcome::Ready(ready)) => self.list(ready, snap, t, window, cx),
        };
        div()
            .id("cleanup-results")
            .relative()
            .w_full()
            .h(height)
            .flex_none()
            .child(body)
            .into_any_element()
    }

    /// The found items, grouped, virtualized.
    pub(super) fn list(
        &mut self,
        ready: &Rc<Ready>,
        snap: &Snap,
        t: &theme::Tokens,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let lines = ready.lines.len();
        self.cursor = self.cursor.min(lines.saturating_sub(1));
        let focused = self.focus.is_focused(window);
        let mono = theme::mono_font(cx);
        let now = now_ms();
        let frame = Rc::new(Frame {
            kind: snap.kind,
            root: snap.root.clone(),
            chosen: snap.chosen.clone(),
            ready: ready.clone(),
            focused,
            now,
            busy: snap.busy,
            t: t.clone(),
            mono,
        });
        let list = uniform_list(
            "cleanup-list",
            lines,
            cx.processor(move |this, range: Range<usize>, window, cx| {
                this.show_thumbnails(&frame.ready, frame.kind, &range, window, cx);
                range
                    .filter_map(|ix| {
                        let line = frame.ready.lines.get(ix).copied()?;
                        Some(this.line(ix, line, &frame, window, cx))
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.scroll)
        .size_full();
        div()
            .id("cleanup-found")
            .role(Role::Group)
            .aria_label(t!("Found"))
            .test_support()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key_down))
            .relative()
            .size_full()
            .child(keeps_wheel(&self.scroll))
            .child(list)
            .vertical_scrollbar(&self.scroll)
            .into_any_element()
    }
}

/// A group's counts as its line's name and as its drawn parts: how many it holds, their size, and what is chosen
/// of them.
fn group_facts(
    group: &Group,
    chosen: usize,
    chosen_size: u64,
    folders: bool,
    t: &theme::Tokens,
) -> (SharedString, Vec<AnyElement>) {
    let title = group.title.clone();
    let count = plural(group.items.len(), if folders { "folder" } else { "file" });
    let mut words: Vec<SharedString> = vec![title.clone(), count.clone().into()];
    if group.size > 0 {
        words.push(format_size(group.size).into());
    }
    if chosen > 0 {
        words.push(t!("{n} chosen", n = format_count(chosen)));
        if chosen_size > 0 {
            words.push(format_size(chosen_size).into());
        }
    }
    let named = i18n::join(&words, i18n::Separator::Dot);
    let mut parts: Vec<AnyElement> = vec![
        div()
            .min_w_0()
            .truncate()
            .font_weight(FontWeight::SEMIBOLD)
            .child(isolate(title))
            .into_any_element(),
        div()
            .flex_none()
            .text_color(t.muted_foreground)
            .child(count)
            .into_any_element(),
    ];
    if group.size > 0 {
        parts.push(
            div()
                .flex_none()
                .text_color(t.warning)
                .font_weight(FontWeight::MEDIUM)
                .child(format_size(group.size))
                .into_any_element(),
        );
    }
    if chosen > 0 {
        parts.push(
            div()
                .flex_none()
                .text_color(t.muted_foreground)
                .child(t!("{n} chosen", n = format_count(chosen)))
                .into_any_element(),
        );
        if chosen_size > 0 {
            parts.push(
                div()
                    .flex_none()
                    .text_color(t.warning)
                    .child(format_size(chosen_size))
                    .into_any_element(),
            );
        }
    }
    (named.into(), parts)
}
