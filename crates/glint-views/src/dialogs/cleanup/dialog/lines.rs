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
use glint_model::num::nearest_f32;
use glint_model::paths::base_name;
use std::ops::Range;
use std::rc::Rc;

/// What a row's action runs when it is pressed (a click, or Enter or Space with the keyboard).
type Press = Rc<dyn Fn(&mut Window, &mut App)>;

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
            Line::Group(g) => self.group_line(ix, g, on_cursor, frame, cx),
            Line::Row { item, .. } => self.item_line(ix, item, on_cursor, frame, window, cx),
        }
    }

    /// The heading of a group of results: its fold arrow, its checkbox, its title (and the ecosystems inside a
    /// project), how many it holds and their size, and what is chosen of them.
    pub(super) fn group_line(
        &self,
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
        let folded = self.folded.contains(&group.key);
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
            .aria_selected(ix == frame.cursor)
            .when(
                frame.focused && ix == frame.cursor,
                StatefulInteractiveElement::aria_active_descendant,
            )
            .aria_disabled(frame.busy)
            .test_support()
            .w_full()
            .h(ROW)
            .px(space(6.))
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
                    this.toggle_shown(ix, cx);
                }))
            })
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    this.open_line_menu(ix, event.position, window, cx);
                }),
            )
            .child(Self::fold_arrow(ix, group, folded, t, cx))
            .child(box_mark(mark, t))
            .children(crate::kit::set_apart(parts, i18n::Separator::Dot))
            .into_any_element()
    }

    /// The chevron before a heading's checkbox: a control of its own that folds the group's rows away (Left and
    /// Right on the heading do the same).
    fn fold_arrow(ix: usize, group: &Group, folded: bool, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let say = if folded {
            t!("Show {section}", section = group.title.clone())
        } else {
            t!("Fold {section}", section = group.title.clone())
        };
        let turn = SharedString::from(format!("cleanup-turn-{}", group.title));
        let (hover, strong) = (t.accent, t.foreground);
        let tip = say.clone();
        div()
            .id(("cleanup-fold", ix))
            .role(Role::Button)
            .aria_label(say)
            .aria_expanded(!folded)
            .test_support()
            .flex_none()
            .size(rems(1.5))
            .flex()
            .items_center()
            .justify_center()
            .rounded(theme::size::RADIUS_SM)
            .cursor_pointer()
            .text_color(t.muted_foreground)
            .hover(move |style| style.bg(hover).text_color(strong))
            .tooltip(move |window, cx| tooltip(tip.clone(), window, cx))
            .on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                window.focus(&this.focus, cx);
                this.toggle_fold(ix, cx);
            }))
            .child(fold_arrow(turn, !folded, rems(0.75)))
            .into_any_element()
    }

    /// The reveal and ignore buttons' focus handles of line `ix`, made the first time it is drawn.
    fn row_focus(&self, ix: usize, cx: &mut Context<Self>) -> [FocusHandle; 2] {
        let mut rows = self.row_focus.borrow_mut();
        let handles = rows.entry(ix).or_insert_with(|| [cx.focus_handle(), cx.focus_handle()]);
        [handles[0].clone(), handles[1].clone()]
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
        let (t, ready) = (&frame.t, &*frame.ready);
        let Some(found) = ready.scan.items.get(item) else {
            return div().into_any_element();
        };
        let on = frame.chosen.contains(&found.path);
        let shown_path = in_root(&frame.root, &found.path);
        let entry = entry_of(frame.kind, found);
        let kind = kind_of(&entry);
        let mark = self.item_mark(&entry, kind, window, cx);
        let buttons = self.line_buttons(ix, &found.path, frame, cx);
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
            .role(Role::ListBoxOption)
            .aria_label(named)
            .aria_toggled(if on { Toggled::True } else { Toggled::False })
            .aria_selected(ix == frame.cursor)
            .when(
                frame.focused && ix == frame.cursor,
                StatefulInteractiveElement::aria_active_descendant,
            )
            .aria_disabled(frame.busy)
            .test_support()
            .w_full()
            .h(ROW)
            // Its box is under its group's, which has the arrow before it.
            .ps(14.)
            .pe(6.)
            .gap(space(2.5))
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
                row.on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                    window.focus(&this.focus, cx);
                    this.cursor = ix;
                    if event.modifiers().shift {
                        this.toggle_to(ix, cx);
                    } else {
                        this.toggle_shown(ix, cx);
                    }
                }))
            })
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    this.open_line_menu(ix, event.position, window, cx);
                }),
            )
            .child(box_mark(if on { Mark::All } else { Mark::Off }, t))
            .child(mark)
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .align_start()
                    .child(Self::path_line(ix, &shown_path, full_path)),
            )
            .children(date)
            .when(size_shown, |line| {
                line.child(div().w(rems(4.)).flex_none().text_end().child(format_size(found.size)))
            })
            .children(buttons)
            .into_any_element()
    }

    /// The buttons a row holds (showing it in its folder, ignoring it), each named. Only the cursor line's are
    /// tab stops: a virtualized list would otherwise put a pair in the ring for every row on screen.
    fn line_buttons(&self, ix: usize, path: &str, frame: &Frame, cx: &mut Context<Self>) -> [AnyElement; 2] {
        let at_cursor = ix == frame.cursor;
        let [reveal_focus, ignore_focus] = self.row_focus(ix, cx);
        let [reveal_focus, ignore_focus] = [reveal_focus.tab_stop(at_cursor), ignore_focus.tab_stop(at_cursor)];
        let ignore_label = if frame.kind.folders() {
            t!("Ignore this folder")
        } else {
            t!("Ignore this file")
        };
        let ignore_path = path.to_string();
        let view = cx.entity();
        let revealed = view.clone();
        [
            Self::row_action(
                ("cleanup-reveal", ix),
                IconName::FolderInput,
                t!("Show it in its folder"),
                &reveal_focus,
                !frame.busy,
                Rc::new(move |window, cx| {
                    revealed.update(cx, |this, cx| this.reveal(ix, window, cx));
                }),
                &frame.t,
            ),
            Self::row_action(
                ("cleanup-ignore", ix),
                IconName::EyeOff,
                ignore_label,
                &ignore_focus,
                !frame.busy,
                Rc::new(move |_, cx| {
                    view.update(cx, |this, cx| {
                        this.model.update(cx, |model, cx| model.ignore(&ignore_path, cx));
                    });
                }),
                &frame.t,
            ),
        ]
    }

    /// One of a row's buttons, drawn as a control of the dialog's own rather than a kit `Button`: a kit Button is
    /// always a tab stop (the button under it marks its focus handle so), and a virtualized list would put one in
    /// the ring for every row on screen. It takes `focus`, which only the cursor row's is a tab stop, and presses
    /// on a click or on Enter or Space while it has the keyboard.
    fn row_action(
        id: impl Into<ElementId>,
        icon_name: IconName,
        label: SharedString,
        focus: &FocusHandle,
        enabled: bool,
        press: Press,
        t: &theme::Tokens,
    ) -> AnyElement {
        let tip = label.clone();
        let ring = t.ring;
        let clicked = press.clone();
        div()
            .id(id)
            .role(Role::Button)
            .aria_label(label)
            .track_focus(focus)
            .test_support()
            .when(enabled, Styled::cursor_pointer)
            .when(!enabled, |this| this.opacity(0.4).aria_disabled(true))
            .flex_none()
            .size(rems(1.5))
            .rounded(theme::size::RADIUS_SM)
            .flex()
            .items_center()
            .justify_center()
            .text_color(t.muted_foreground)
            .when(enabled, |this| {
                this.hover(|this| this.bg(t.accent).text_color(t.foreground))
                    .focus_visible(move |this| this.border_1().border_color(ring))
                    .on_click(move |_, window, cx| {
                        cx.stop_propagation();
                        clicked(window, cx);
                    })
                    .on_key_down(move |event, window, cx| {
                        if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                            press(window, cx);
                            cx.stop_propagation();
                        }
                    })
            })
            .tooltip(move |window, cx| tooltip(tip.clone(), window, cx))
            .child(icon(icon_name).size_3p5())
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
            crate::art::kind(kind, (theme::rem_size(cx) * 1.25).round(), cx).into_any_element()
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
            .text_color(if old { t.muted_foreground } else { t.foreground })
            .tooltip(move |window, cx| tooltip(tip.clone(), window, cx))
            .child(text)
    }

    /// An item's path, kept legible when it is cut: the folder part gives way first, so the leaf stays in sight.
    /// The whole path is the tooltip.
    fn path_line(ix: usize, shown: &str, full: SharedString) -> impl IntoElement + use<> {
        let (head, leaf) = split_path(shown);
        div()
            .id(("cleanup-path", ix))
            .flex()
            .items_center()
            .min_w_0()
            .w_full()
            .text_size(theme::size::SM)
            .tooltip(move |window, cx| tooltip(full.clone(), window, cx))
            // A path reads left to right in every language: its pieces keep that order, and in the mirrored
            // layout the line sits at the start edge.
            .when(i18n::is_rtl(), Styled::justify_end)
            .when(!head.is_empty(), |line| {
                line.child(
                    div()
                        .flex_shrink(100.)
                        .min_w_0()
                        .truncate()
                        .child(isolate(head.to_string())),
                )
            })
            .child(
                div()
                    .flex_shrink(1.)
                    .min_w_0()
                    .truncate()
                    .child(isolate(leaf.to_string())),
            )
    }

    /// Opens the cursor line's menu at its row's start corner: the menu key and Shift+F10.
    pub(super) fn open_cursor_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let row = ROW.to_pixels(window.rem_size());
        let (bounds, offset) = {
            let scroll = self.scroll.0.borrow();
            (scroll.base_handle.bounds(), scroll.base_handle.offset())
        };
        let top = bounds.origin.y + row * nearest_f32(self.cursor) - offset.y;
        let y = top.clamp(bounds.origin.y, (bounds.bottom() - row).max(bounds.origin.y)) + row;
        let inset = space(6.).to_pixels(window.rem_size());
        let x = if i18n::is_rtl() {
            bounds.right() - inset
        } else {
            bounds.origin.x + inset
        };
        self.open_line_menu(self.cursor, point(x, y), window, cx);
    }

    /// The results area: a message for each state that isn't a list, else the list. `page` is about how tall it is.
    pub(super) fn results(
        &mut self,
        snap: &Snap,
        page: Pixels,
        t: &theme::Tokens,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.page = super::page_rows(page, window.rem_size());
        let folder = base_name(&snap.root).to_string();
        let folder = if folder.is_empty() { snap.root.clone() } else { folder };
        let shown_folder = isolate(folder.clone());
        let body = match &snap.outcome {
            None | Some(Outcome::Loading) => Self::loading_notice(
                &folder,
                &shown_folder,
                snap.progress,
                snap.elapsed,
                snap.stopping,
                t,
                cx,
            ),
            Some(Outcome::Stopped) => Self::stopped_notice(t, cx),
            Some(Outcome::Failed(reason)) => Self::failed_notice(&folder, &shown_folder, reason, t, cx),
            Some(Outcome::Ready(ready)) if ready.scan.items.is_empty() => Self::nothing_found_notice(ready, snap, t),
            Some(Outcome::Ready(_)) => match &snap.shown {
                // The answer has items, but the search hides them all.
                Some(shown) if shown.lines.is_empty() => Self::nothing_matches_notice(snap, t, cx),
                Some(shown) => self.list(shown, snap, t, window, cx),
                None => div().into_any_element(),
            },
        };
        div()
            .id("cleanup-results")
            .relative()
            .w_full()
            .flex_1()
            .min_h_0()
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
        let now = now_ms();
        let frame = Rc::new(Frame {
            kind: snap.kind,
            root: snap.root.clone(),
            chosen: snap.chosen.clone(),
            ready: ready.clone(),
            focused,
            cursor: self.cursor,
            now,
            busy: snap.busy,
            t: t.clone(),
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
            .role(Role::ListBox)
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

/// A path cut into the folder part (with its separator) and the leaf: what stays in sight when the line is too
/// narrow. A path with no separator is all leaf.
fn split_path(path: &str) -> (&str, &str) {
    match path.rfind(['\\', '/']) {
        Some(at) => path.split_at(at + 1),
        None => ("", path),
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
    let mut words: Vec<SharedString> = vec![title.clone()];
    if let Some(subtitle) = &group.subtitle {
        words.push(subtitle.clone());
    }
    words.push(count.clone().into());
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
    ];
    if let Some(subtitle) = &group.subtitle {
        parts.push(
            div()
                .min_w_0()
                .truncate()
                .text_color(t.muted_foreground)
                .child(isolate(subtitle.clone()))
                .into_any_element(),
        );
    }
    parts.push(
        div()
            .flex_none()
            .text_color(t.muted_foreground)
            .child(count)
            .into_any_element(),
    );
    if group.size > 0 {
        parts.push(
            div()
                .flex_none()
                .text_color(theme::Tone::Amber.bar_text(t.dark))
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
                    .text_color(theme::Tone::Amber.bar_text(t.dark))
                    .child(format_size(chosen_size))
                    .into_any_element(),
            );
        }
    }
    (named.into(), parts)
}

#[cfg(test)]
mod tests {
    use super::split_path;

    /// The line is cut before the leaf, at either separator, and a name with no folder is all leaf.
    #[test]
    fn a_path_is_cut_before_its_leaf() {
        assert_eq!(split_path("app\\node_modules"), ("app\\", "node_modules"));
        assert_eq!(split_path("C:\\مشاريع\\تطبيق"), ("C:\\مشاريع\\", "تطبيق"));
        assert_eq!(split_path("a/b"), ("a/", "b"));
        assert_eq!(split_path("just_a_name"), ("", "just_a_name"));
        assert_eq!(split_path(""), ("", ""));
    }
}
