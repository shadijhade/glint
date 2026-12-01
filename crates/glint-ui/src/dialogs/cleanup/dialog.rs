//! The dialog view and the functions that open it.

use super::model::{Cleanup, CleanupEvent, LastKind, Outcome};
use super::rules::{
    Kind, Line, Options, Ready, SIZES, Source, core_source, entry_of, in_root, size_at, size_titles, summary,
};
use super::{DAY, Item, LANE};
use crate::components::file_grid::thumbnail::{self, Look, Thumbnails, Want};
use crate::explorer::{self, LaunchTarget};
use crate::kit::prelude::*;
use crate::{i18n, t, theme};
use glint_model::file_types::{is_picture_or_video, kind_of};
use glint_model::format::{format_count, format_date, format_duration, format_size, now_ms, plural};
use glint_model::paths::{base_name, parent_path};
use gpui_kit::UniformListScrollHandle;
use std::collections::HashSet;
use std::hash::{Hash, Hasher};
use std::ops::Range;
use std::rc::Rc;

// ---- The dialog ------------------------------------------------------------------------------------------------

/// A line of the results is this tall (a picture's thumbnail fits).
const ROW: Rems = gpui_kit::rems(3.);
/// A thumbnail's square, CSS pixels.
const THUMB: f32 = 40.;
/// Lines past the ones on screen whose thumbnails are asked for early.
const OVERSCAN: usize = 8;
/// The share of the window's height the dialog may take, and what the rest of it needs, in rems.
const OF_WINDOW: f32 = 0.88;
const OTHER_REMS: f32 = 17.;

/// Whether a checkbox's square is empty, dashed or ticked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mark {
    Off,
    Some,
    All,
}

/// A checkbox's square, drawn: the line it sits in is the control.
fn box_mark(mark: Mark, t: &theme::Tokens) -> Div {
    let on = mark != Mark::Off;
    div()
        .flex_none()
        .size(rems(0.875))
        .rounded(theme::size::RADIUS_SM)
        .border_1()
        .border_color(if on { t.primary } else { t.input })
        .bg(if on { t.primary } else { t.field })
        .flex()
        .items_center()
        .justify_center()
        .when(mark == Mark::All, |square| {
            square.child(icon(IconName::Check).size(rems(0.625)).text_color(t.primary_foreground))
        })
        .when(mark == Mark::Some, |square| {
            square.child(icon(IconName::Minus).size(rems(0.625)).text_color(t.primary_foreground))
        })
}

/// What the view reads from the model each frame.
struct Snap {
    kind: Kind,
    root: String,
    options: Options,
    busy: bool,
    outcome: Option<Outcome>,
    chosen: Rc<HashSet<String>>,
}

/// What picking an item does: its place in the group.
type PickFn = dyn Fn(usize, &mut Window, &mut App);

/// A group where one item is picked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pick {
    /// A vertical list of tabs (the kinds): Up and Down move and pick.
    Tab,
}

/// One item of a group where one is picked: the item is the control (focusable, with its role, name and state),
/// so a screen reader hears "Big files, tab, selected". Add its content with `.child(..)`. Enter and Space pick
/// it; the arrows move to a neighbour and pick it, as native tabs do. Only the picked item is a tab stop, so Tab
/// passes through the group in one stop.
#[expect(
    clippy::too_many_arguments,
    reason = "independent properties of one control; a struct would only rename them"
)]
fn pick_item(
    id: impl Into<ElementId>,
    pick: Pick,
    label: SharedString,
    on: bool,
    at: usize,
    handles: Rc<Vec<FocusHandle>>,
    t: &theme::Tokens,
    on_pick: Rc<PickFn>,
) -> impl ParentElement + Styled + IntoElement {
    // A group has a handle for each of its items; without one the item is simply not focusable.
    let focus = handles.get(at).cloned();
    let click_pick = on_pick.clone();
    let click_focus = focus.clone();
    let ring = t.ring;
    let item = row_start()
        .id(id)
        .when_some(focus, |item, focus| item.track_focus(&focus.tab_stop(on)))
        .role(Role::Tab)
        .aria_label(label)
        .aria_selected(on)
        .test_support()
        .cursor_pointer()
        .gap(space(2.))
        .px(space(2.))
        .rounded(theme::size::RADIUS)
        .border_1()
        .focus_visible(move |style| style.border_color(ring))
        .on_click(move |_, window, cx| {
            if let Some(focus) = &click_focus {
                window.focus(focus, cx);
            }
            if !on {
                click_pick(at, window, cx);
            }
        })
        .on_key_down(move |event, window, cx| {
            let to = match (pick, event.keystroke.key.as_str()) {
                (_, "enter" | "space") => Some(at),
                (Pick::Tab, "down") => at.checked_add(1),
                (Pick::Tab, "up") => at.checked_sub(1),
                _ => None,
            };
            let Some(to) = to.filter(|&to| to < handles.len()) else {
                return;
            };
            if to != at
                && let Some(next) = handles.get(to)
            {
                window.focus(next, cx);
            }
            if to != at || !on {
                on_pick(to, window, cx);
            }
            cx.stop_propagation();
        });
    match pick {
        Pick::Tab => item
            .w_full()
            .h(rems(1.75))
            .border_color(t.background.opacity(0.))
            .text_size(theme::size::XS)
            .font_weight(FontWeight::MEDIUM)
            .when(on, |item| item.bg(t.background).text_color(t.primary))
            .when(!on, |item| {
                item.text_color(t.muted_foreground)
                    .hover(|item| item.bg(t.foreground.opacity(0.05)).text_color(t.foreground))
            }),
    }
}

/// What the lines of one frame are drawn from.
struct Frame {
    kind: Kind,
    root: String,
    chosen: Rc<HashSet<String>>,
    ready: Rc<Ready>,
    /// The results have the keyboard.
    focused: bool,
    /// Unix milliseconds.
    now: i64,
    t: theme::Tokens,
    mono: SharedString,
}

/// The dialog: kinds at the start, the results beside them, the helpers and the big button under them.
pub struct CleanupDialog {
    model: Entity<Cleanup>,
    thumbs: Entity<Thumbnails>,
    viewer: EntityId,
    focus: FocusHandle,
    /// The dialog's content as a whole: where focus goes when the control that had it goes away.
    root_focus: FocusHandle,
    /// One for each kind in the list, in `Kind::ALL` order (the arrow keys move between them).
    pub(super) tab_focus: Rc<Vec<FocusHandle>>,
    /// The "At least" box (Big files).
    pub(super) at_least: Entity<SelectState<Vec<SharedString>>>,
    scroll: UniformListScrollHandle,
    /// The line the keyboard is on.
    cursor: usize,
    /// What the thumbnail service was last told is on screen.
    shown: u64,
    _subscriptions: Vec<Subscription>,
}

impl CleanupDialog {
    /// The dialog over `model`.
    pub fn new(model: Entity<Cleanup>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        // F5 is the Refresh button's key.
        crate::dialogs::refresh_on_f5(cx, |this, window, cx| {
            {
                this.park_focus(window, cx);
                this.model.update(cx, |model, cx| model.refresh(cx));
            };
        });
        let thumbs = thumbnail::thumbnails(cx);
        let viewer = cx.entity_id();
        let service = thumbs.clone();
        let options = model.read(cx).options();
        let at_least = cx.new(|cx| SelectState::new(size_titles(), size_at(options.at_least), window, cx));
        let subscriptions = vec![
            cx.subscribe(&at_least, |this, _, event: &SelectEvent<Vec<SharedString>>, cx| {
                if let SelectEvent::Confirm(Some(title)) = event {
                    this.pick_size(title, cx);
                }
            }),
            cx.observe(&model, |_, _, cx| cx.notify()),
            cx.observe(&thumbs, |_, _, cx| cx.notify()),
            cx.subscribe_in(&model, window, |this, _, event: &CleanupEvent, window, cx| {
                this.say(event, window, cx)
            }),
            // Closing the dialog lets go of its pictures.
            cx.on_release(move |_, cx| {
                service.update(cx, |thumbs, cx| {
                    thumbs.release(viewer, cx);
                    thumbs.forget_lane(LANE, cx);
                })
            }),
        ];
        CleanupDialog {
            model,
            thumbs,
            viewer,
            focus: cx.focus_handle().tab_stop(true),
            root_focus: cx.focus_handle(),
            tab_focus: Rc::new(Kind::ALL.iter().map(|_| cx.focus_handle()).collect()),
            at_least,
            scroll: UniformListScrollHandle::new(),
            cursor: 0,
            shown: 0,
            _subscriptions: subscriptions,
        }
    }

    /// The model.
    #[cfg(test)]
    pub fn model(&self) -> &Entity<Cleanup> {
        &self.model
    }

    /// The results' focus handle (the keyboard's one tab stop).
    #[cfg(test)]
    pub fn focus_handle(&self) -> &FocusHandle {
        &self.focus
    }

    /// The line the keyboard is on.
    #[cfg(test)]
    pub fn cursor(&self) -> usize {
        self.cursor
    }

    /// What the notifications say.
    fn say(&mut self, event: &CleanupEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            CleanupEvent::RecycleFailed { folders, reason } => window.push_notification(
                Notification::error(reason.clone()).title(if *folders {
                    t!("Couldn't recycle the folders")
                } else {
                    t!("Couldn't recycle the files")
                }),
                cx,
            ),
        }
    }

    fn snapshot(&self, cx: &App) -> Snap {
        let model = self.model.read(cx);
        let kind = model.kind();
        Snap {
            kind,
            root: model.root().to_string(),
            options: model.options(),
            busy: model.busy(),
            outcome: model.outcome(kind).cloned(),
            chosen: model.chosen(),
        }
    }

    /// Shows the item at line `ix` in its folder, closing the dialog first.
    fn reveal(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let path = {
            let model = self.model.read(cx);
            match model.outcome(model.kind()) {
                Some(Outcome::Ready(ready)) => match ready.lines.get(ix) {
                    Some(Line::Row { item, .. }) => ready.scan.items.get(*item).map(|found| found.path.clone()),
                    _ => None,
                },
                _ => None,
            }
        };
        let Some(path) = path else {
            return;
        };
        window.close_dialog(cx);
        if let Some(explorer) = explorer::try_explorer(cx) {
            explorer.update(cx, |explorer, cx| {
                explorer.open_requested(
                    vec![LaunchTarget {
                        path: parent_path(&path),
                        select: Some(path.clone()),
                    }],
                    cx,
                );
            });
        }
    }

    /// A button that is about to go away or be disabled (Stop, Recycle, None…) hands focus to the dialog's
    /// content first: focus lost to nowhere would leave Escape without a dialog to close.
    fn park_focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.root_focus, cx);
    }

    /// Moves the keyboard to line `ix` (clamped), keeping it in view.
    fn move_cursor(&mut self, to: usize, lines: usize, cx: &mut Context<Self>) {
        self.cursor = to.min(lines.saturating_sub(1));
        self.scroll
            .scroll_to_item(self.cursor, gpui_kit::ScrollStrategy::Nearest);
        cx.notify();
    }

    fn line_count(&self, cx: &App) -> usize {
        let model = self.model.read(cx);
        match model.outcome(model.kind()) {
            Some(Outcome::Ready(ready)) => ready.lines.len(),
            _ => 0,
        }
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let lines = self.line_count(cx);
        if lines == 0 || event.keystroke.modifiers.modified() {
            return;
        }
        let at = self.cursor.min(lines - 1);
        let to = match event.keystroke.key.as_str() {
            "down" => at + 1,
            "up" => at.saturating_sub(1),
            "pagedown" => at + 8,
            "pageup" => at.saturating_sub(8),
            "home" => 0,
            "end" => lines - 1,
            "space" => {
                self.model.update(cx, |model, cx| model.toggle_line(at, cx));
                cx.stop_propagation();
                return;
            }
            _ => return,
        };
        self.move_cursor(to, lines, cx);
        cx.stop_propagation();
    }

    /// Tells the thumbnail service which pictures the lines on screen (and a few past them) need, if that
    /// changed, and frees what it let go of from the GPU's atlas.
    fn show_thumbnails(&mut self, ready: &Ready, kind: Kind, range: &Range<usize>, window: &mut Window, cx: &mut App) {
        // The list measures one line first: telling the service about that would make it drop the real ones.
        if *range == (0..1) && ready.lines.len() > 1 {
            return;
        }
        let from = range.start.saturating_sub(OVERSCAN);
        let to = range.end.saturating_add(OVERSCAN).min(ready.lines.len());
        let scale = window.scale_factor();
        let mut wants: Vec<Want> = Vec::new();
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        scale.to_bits().hash(&mut hasher);
        if !kind.folders() {
            for line in ready.lines.get(from..to).unwrap_or_default() {
                let Line::Row { item, .. } = line else {
                    continue;
                };
                let Some(found) = ready.scan.items.get(*item) else {
                    continue;
                };
                let entry = entry_of(kind, found);
                if !is_picture_or_video(&entry) {
                    continue;
                }
                (&entry.path, entry.modified, entry.size).hash(&mut hasher);
                if let Some(want) = Want::for_entry(&entry, THUMB, scale) {
                    wants.push(want);
                }
            }
        }
        let fingerprint = hasher.finish();
        if self.shown != fingerprint {
            self.shown = fingerprint;
            let viewer = self.viewer;
            self.thumbs
                .update(cx, |thumbs, cx| thumbs.show(viewer, LANE, wants, cx));
        }
        for freed in self.thumbs.update(cx, |thumbs, _| thumbs.take_evicted()) {
            window.drop_image(freed).ok();
        }
    }

    // ---- Drawing the parts -----------------------------------------------------------------------------

    /// The path, the badge for what was found, and Refresh.
    fn header(&self, snap: &Snap, t: &theme::Tokens, mono: &SharedString, cx: &mut Context<Self>) -> Div {
        let badge = match &snap.outcome {
            Some(Outcome::Ready(ready))
                if !ready.scan.items.is_empty() && (snap.kind == Kind::Empty || ready.scan.total > 0) =>
            {
                Some(snap.kind.badge(&ready.scan))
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
            .child(
                div()
                    .id("cleanup-root")
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_start()
                    .text_size(theme::size::XS)
                    .text_color(t.muted_foreground)
                    .font_family(mono.clone())
                    .child(snap.root.clone()),
            )
            .children(badge.map(|badge| {
                div()
                    .id("cleanup-badge")
                    .role(Role::Status)
                    .aria_label(badge.clone())
                    .test_support()
                    .flex_none()
                    .rounded(theme::size::RADIUS)
                    .bg(t.warning.opacity(0.15))
                    .px(space(2.))
                    .py(space(0.5))
                    .text_size(theme::size::XS)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(t.warning)
                    .child(badge)
            }))
            .child(
                Button::new("cleanup-refresh")
                    .ghost()
                    .small()
                    .icon(IconName::RefreshCw)
                    .accessibility_label(t!("Refresh"))
                    .tooltip(t!("Refresh (F5)"))
                    .loading(refreshing)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.park_focus(window, cx);
                        this.model.update(cx, |model, cx| model.refresh(cx));
                    })),
            )
    }

    /// The kinds, under their section's title.
    fn nav(&self, snap: &Snap, t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement + use<> {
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
                        self.tab_focus.clone(),
                        t,
                        Rc::new(move |to, _, cx| {
                            if let Some(&kind) = Kind::ALL.get(to) {
                                model.update(cx, |model, cx| model.select_kind(kind, cx));
                            }
                        }),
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
    fn select_row(
        id: &'static str,
        label: SharedString,
        state: &Entity<SelectState<Vec<SharedString>>>,
        t: &theme::Tokens,
    ) -> impl IntoElement {
        row_start()
            .id(id)
            .test_support()
            .flex_none()
            .items_center()
            .gap(space(1.5))
            .text_size(theme::size::XS)
            .child(div().text_color(t.muted_foreground).child(label.clone()))
            .child(
                div()
                    .w(space(44.))
                    .child(Select::new(state).id((id, 0_usize)).small().accessibility_label(label)),
            )
    }

    /// "At least" was picked: the scan looks again with the new size.
    fn pick_size(&mut self, title: &SharedString, cx: &mut Context<Self>) {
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
    fn sync_selects(&mut self, options: &Options, window: &mut Window, cx: &mut Context<Self>) {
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
    }

    /// What the kind looks for, and the options that shape it.
    fn options_bar(&self, snap: &Snap, t: &theme::Tokens) -> impl IntoElement + use<> {
        let picker = (snap.kind == Kind::Big)
            .then(|| Self::select_row("cleanup-at-least", t!("At least"), &self.at_least, t).into_any_element());
        row_start()
            .gap(space(3.))
            .px(space(3.5))
            .py(space(2.))
            .border_b_1()
            .border_color(t.border)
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
    }

    /// A centred message with an icon, for the states that are not a list.
    fn notice(id: &'static str, role: Role, label: SharedString) -> impl ParentElement + Styled + IntoElement {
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

    /// One line of the results.
    fn line(&self, ix: usize, line: Line, frame: &Frame, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let (t, ready, mono) = (&frame.t, &*frame.ready, &frame.mono);
        let (focused, now) = (frame.focused, frame.now);
        let on_cursor = focused && ix == self.cursor;
        match line {
            Line::Group(g) => {
                let Some(group) = ready.groups.get(g) else {
                    return div().into_any_element();
                };
                let chosen = group
                    .items
                    .iter()
                    .filter_map(|&item| ready.scan.items.get(item))
                    .filter(|item| frame.chosen.contains(&item.path))
                    .count();
                let mark = if chosen == 0 {
                    Mark::Off
                } else if chosen == group.items.len() {
                    Mark::All
                } else {
                    Mark::Some
                };
                let title = group.title.clone();
                row_start()
                    .id(("cleanup-line", ix))
                    .role(Role::CheckBox)
                    .aria_label(title.clone())
                    .aria_toggled(match mark {
                        Mark::Off => Toggled::False,
                        Mark::Some => Toggled::Mixed,
                        Mark::All => Toggled::True,
                    })
                    .test_support()
                    .h(ROW)
                    .px(space(3.))
                    .gap(space(2.))
                    .cursor_pointer()
                    .border_b_1()
                    .border_color(t.border)
                    .bg(if on_cursor { t.accent } else { t.muted.opacity(0.4) })
                    .text_size(theme::size::XS)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        window.focus(&this.focus, cx);
                        this.cursor = ix;
                        this.model.update(cx, |model, cx| model.toggle_line(ix, cx));
                    }))
                    .child(box_mark(mark, t))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(isolate(title)),
                    )
                    .child(div().flex_none().text_color(t.muted_foreground).child(format!(
                        "· {}",
                        plural(group.items.len(), if frame.kind.folders() { "folder" } else { "file" })
                    )))
                    .when(group.size > 0, |line| {
                        line.child(
                            div()
                                .flex_1()
                                .text_end()
                                .text_color(t.warning)
                                .font_weight(FontWeight::MEDIUM)
                                .child(format_size(group.size)),
                        )
                    })
                    .into_any_element()
            }
            Line::Row { item, .. } => {
                let Some(found) = ready.scan.items.get(item) else {
                    return div().into_any_element();
                };
                let on = frame.chosen.contains(&found.path);
                let shown_path = in_root(&frame.root, &found.path);
                let entry = entry_of(frame.kind, found);
                let kind = kind_of(&entry);
                let tone = theme::kind_tone(kind, cx);
                let picture = !entry.dir && is_picture_or_video(&entry);
                let mark = if picture {
                    let look = self.thumbs.read(cx).look(&entry, THUMB, window.scale_factor());
                    let look = if matches!(look, Look::Icon) { Look::Icon } else { look };
                    div()
                        .flex_none()
                        .size(px(THUMB))
                        .overflow_hidden()
                        .rounded(theme::size::RADIUS_SM)
                        .child(thumbnail::thumbnail_square(&look, kind, THUMB, 18., false, cx))
                        .into_any_element()
                } else {
                    icon(kind_icon(kind.icon))
                        .size(rems(0.875))
                        .flex_none()
                        .text_color(tone.color)
                        .into_any_element()
                };
                let date = (found.date > 0).then(|| {
                    // Developer junk of a project untouched for a month is quieter: it is the safer to clear.
                    let old = frame.kind == Kind::Junk && found.date < now - 30 * DAY;
                    let tip = frame.kind.dated();
                    div()
                        .id(("cleanup-date", ix))
                        .flex_none()
                        .text_size(theme::size::XXS)
                        .text_color(if old { t.muted_foreground } else { t.foreground })
                        .tooltip(move |window, cx| tooltip(tip.clone(), window, cx))
                        .child(format_date(found.date, None, i18n::language()))
                });
                let full_path = SharedString::from(found.path.clone());
                row_start()
                    .id(("cleanup-line", ix))
                    .role(Role::CheckBox)
                    .aria_label(shown_path.clone())
                    .aria_toggled(if on { Toggled::True } else { Toggled::False })
                    .test_support()
                    .h(ROW)
                    .px(space(3.))
                    .gap(space(2.))
                    .cursor_pointer()
                    .border_b_1()
                    .border_color(t.border)
                    .bg(if on_cursor {
                        t.accent
                    } else if on {
                        t.primary.opacity(0.04)
                    } else {
                        t.background.opacity(0.)
                    })
                    .hover(|row| row.bg(t.accent.opacity(0.4)))
                    .text_size(theme::size::XS)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        window.focus(&this.focus, cx);
                        this.cursor = ix;
                        this.model.update(cx, |model, cx| model.toggle_line(ix, cx));
                    }))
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
                    .when(found.size > 0 || !frame.kind.folders(), |line| {
                        line.child(div().w(rems(4.)).flex_none().text_end().child(format_size(found.size)))
                    })
                    .child(
                        Button::new(("cleanup-reveal", ix))
                            .ghost()
                            .small()
                            .icon(IconName::FolderInput)
                            .accessibility_label(t!("Show it in its folder"))
                            .tooltip(t!("Show it in its folder"))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.reveal(ix, window, cx);
                            })),
                    )
                    .into_any_element()
            }
        }
    }

    /// The results area: a message for each state that isn't a list, else the list.
    fn results(
        &mut self,
        snap: &Snap,
        height: Pixels,
        t: &theme::Tokens,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let folder = base_name(&snap.root).to_string();
        let folder = if folder.is_empty() { snap.root.clone() } else { folder };
        let shown_folder = isolate(folder.clone());
        let body = match &snap.outcome {
            None | Some(Outcome::Loading) => Self::notice(
                "cleanup-loading",
                Role::Status,
                t!("Looking below “{folder}”…", folder = folder),
            )
            .text_color(t.muted_foreground)
            .child(Spinner::new())
            .child(t!("Looking below “{folder}”…", folder = shown_folder))
            .child(
                Button::new("cleanup-stop")
                    .outline()
                    .small()
                    .icon(IconName::Square)
                    .label(t!("Stop"))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.park_focus(window, cx);
                        this.model.read(cx).stop();
                    })),
            )
            .into_any_element(),
            Some(Outcome::Stopped) => Self::notice("cleanup-stopped", Role::Status, t!("Stopped before it finished"))
                .text_color(t.muted_foreground)
                .child(
                    div()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(t.foreground)
                        .child(t!("Stopped before it finished")),
                )
                .child(
                    Button::new("cleanup-look-again")
                        .outline()
                        .small()
                        .icon(IconName::RotateCw)
                        .label(t!("Look again"))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.park_focus(window, cx);
                            this.model.update(cx, |model, cx| model.refresh(cx));
                        })),
                )
                .into_any_element(),
            Some(Outcome::Failed(reason)) => Self::notice(
                "cleanup-error",
                Role::Alert,
                t!(
                    "Couldn't look below “{folder}”: {reason}",
                    folder = folder,
                    reason = reason
                ),
            )
            .child(icon(IconName::TriangleAlert).size_6().text_color(t.destructive))
            .child(
                div()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(t.foreground)
                    .child(t!("Couldn't look below “{folder}”", folder = shown_folder)),
            )
            .child(
                div()
                    .max_w(rems(28.))
                    .text_size(theme::size::XS)
                    .text_color(t.muted_foreground)
                    .child(reason.clone()),
            )
            .into_any_element(),
            Some(Outcome::Ready(ready)) if ready.scan.items.is_empty() => {
                let what = snap.kind.nothing_found(&snap.options);
                let time = format_duration(ready.scan.elapsed);
                let held = ready.scan.held;
                let detail = if held > 0 {
                    t!(
                        "Looked through in {time}; {files} a program has open {was} left out.",
                        time = time,
                        files = plural(held, "file"),
                        was = if held == 1 { t!("was") } else { t!("were") }
                    )
                } else {
                    t!("Looked through in {time}.", time = time)
                };
                Self::notice("cleanup-nothing", Role::Status, what.clone())
                    .text_color(t.muted_foreground)
                    .child(icon(IconName::CircleCheck).size_8().text_color(t.success))
                    .child(
                        div()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(t.foreground)
                            .child(what),
                    )
                    .child(div().max_w(rems(24.)).text_size(theme::size::XS).child(detail))
                    .into_any_element()
            }
            Some(Outcome::Ready(ready)) => self.list(ready.clone(), snap, t, window, cx),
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
    fn list(
        &mut self,
        ready: Rc<Ready>,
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
            .size_full()
            .child(list)
            .child(Scrollbar::vertical(&self.scroll).viewport_from_layout())
            .into_any_element()
    }

    /// The summary, the quick ways to choose, None, and the big button.
    fn footer(&self, snap: &Snap, t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement + use<> {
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
        let actions = ready.is_some().then(|| {
            let helpers = snap.kind.helpers().iter().enumerate().map(|(i, &helper)| {
                Button::new(("cleanup-helper", i))
                    .ghost()
                    .small()
                    .label(helper.label())
                    .tooltip(helper.title())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.model
                            .update(cx, |model, cx| model.apply_helper(helper, now_ms(), cx))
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
                    .on_click(cx.listener(|this, _, window, cx| { this.park_focus(window, cx); this.model.update(cx, |model, cx| model.recycle(cx)); }));
            align_row(1.5)
                .flex_none()
                .children(helpers)
                .child(
                    Button::new("cleanup-none")
                        .ghost()
                        .small()
                        .label(t!("None"))
                        .disabled(snap.chosen.is_empty())
                        .on_click(cx.listener(|this, _, window, cx| { this.park_focus(window, cx); this.model.update(cx, |model, cx| model.choose_none(cx)); })),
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
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_start()
                    .when(!summary_text.is_empty(), |line| {
                        let full = SharedString::from(summary_text.clone());
                        line.tooltip(move |window, cx| tooltip(full.clone(), window, cx))
                    })
                    .child(summary_text),
            )
            .children(actions)
    }
}

impl Render for CleanupDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let mono = theme::mono_font(cx);
        let snap = self.snapshot(cx);
        // At most 88% of the window's height, the results filling what the rest of the dialog leaves.
        let rem = window.rem_size();
        let height = (window.viewport_size().height * OF_WINDOW - rem * OTHER_REMS).clamp(rem * 16., rem * 34.);
        let folder = base_name(&snap.root).to_string();
        let folder = if folder.is_empty() { snap.root.clone() } else { folder };

        let header = self.header(&snap, &t, &mono, cx);
        let nav = self.nav(&snap, &t, cx);
        self.sync_selects(&snap.options, window, cx);
        let options = self.options_bar(&snap, &t);
        let results = self.results(&snap, height, &t, window, cx);
        let footer = self.footer(&snap, &t, cx);

        col()
            .id("cleanup")
            .role(Role::Group)
            .aria_label(t!("Clean up {folder}", folder = folder))
            .track_focus(&self.root_focus)
            .test_support()
            // Enter belongs to the dialog's own boxes and buttons: on the results it chooses the line.
            .on_action(cx.listener(|this, _: &Confirm, window, cx| {
                if this.focus.is_focused(window) {
                    let at = this.cursor;
                    this.model.update(cx, |model, cx| model.toggle_line(at, cx));
                } else {
                    cx.propagate();
                }
            }))
            .gap(space(2.))
            .text_size(theme::size::SM)
            // The dialog layer sits outside the workspace's tree, so the start-aligned text is set here too.
            .text_start()
            .pt(space(1.))
            .child(header)
            .child(
                col()
                    .rounded(theme::size::RADIUS_LG)
                    .border_1()
                    .border_color(t.border)
                    .overflow_hidden()
                    .child(
                        row_start()
                            .items_stretch()
                            .child(nav)
                            .child(col().flex_1().min_w_0().child(options).child(results)),
                    )
                    .child(footer),
            )
    }
}

// ---- Opening it ------------------------------------------------------------------------------------------

/// Opens Clean up for the folder `root` on the kind picked last: what can go to free space below it
/// (for `MenuEvent::Cleanup`). Nothing opens for no folder.
pub fn open(window: &mut Window, cx: &mut App, root: &str) {
    open_kind(window, cx, root, None);
}

/// [`open`] on `kind`, or the one picked last.
pub fn open_kind(window: &mut Window, cx: &mut App, root: &str, kind: Option<Kind>) {
    open_with(window, cx, root, kind, core_source());
}

/// [`open_kind`] with a [`Source`] of your own (tests pass fakes). Returns the dialog's view.
pub fn open_with(
    window: &mut Window,
    cx: &mut App,
    root: &str,
    kind: Option<Kind>,
    source: Source,
) -> Option<Entity<CleanupDialog>> {
    if root.is_empty() {
        return None;
    }
    let kind = kind.unwrap_or_else(|| cx.try_global::<LastKind>().map_or(Kind::Junk, |last| last.0));
    cx.set_global(LastKind(kind));
    let root = root.to_string();
    let title_folder = base_name(&root).to_string();
    let title_folder = if title_folder.is_empty() {
        root.clone()
    } else {
        title_folder
    };
    let model = cx.new(|cx| Cleanup::new(root, kind, source, cx));
    let view = cx.new(|cx| CleanupDialog::new(model, window, cx));
    crate::dialogs::show(
        window,
        cx,
        t!("Clean up “{folder}”", folder = isolate(title_folder)),
        px(960.),
        view.clone(),
    );
    Some(view)
}
