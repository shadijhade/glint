//! What a frame of the dialog is drawn from: the snapshot of the model, the groups and picks, and the checkbox marks.

use super::{
    App, Div, ElementId, FluentBuilder, FocusHandle, FontWeight, HashSet, IconName, InteractiveElement, IntoElement,
    Kind, Options, Outcome, ParentElement, Rc, Ready, Role, SharedString, StatefulInteractiveElement, Styled,
    TestSupportExt, Window, div, icon, rems, row_start, space, theme,
};
use glint_core::cleanup::Progress;

/// Whether a checkbox's square is empty, dashed or ticked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Mark {
    Off,
    Some,
    All,
}

/// A checkbox's square, drawn: the line it sits in is the control.
pub(super) fn box_mark(mark: Mark, t: &theme::Tokens) -> Div {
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
pub(super) struct Snap {
    pub(super) kind: Kind,
    pub(super) root: String,
    pub(super) options: Options,
    pub(super) busy: bool,
    /// Stop was pressed and the look hasn't answered: the loading notice says it is stopping.
    pub(super) stopping: bool,
    /// A recycle's rescan listed fewer items: the footer offers to look for folders that are now empty.
    pub(super) empties_hint: bool,
    pub(super) outcome: Option<Outcome>,
    /// The results as shown: the answer narrowed by the search and in the sort's order.
    pub(super) shown: Option<Rc<Ready>>,
    /// What the search box holds.
    pub(super) query: String,
    pub(super) chosen: Rc<HashSet<String>>,
    /// How far the scan under way has got, and how long it has run (ms): what the Loading notice says.
    pub(super) progress: Option<Progress>,
    pub(super) elapsed: Option<f64>,
}

/// What picking an item does: its place in the group.
pub(super) type PickFn = dyn Fn(usize, &mut Window, &mut App);

/// A group where one item is picked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Pick {
    /// A vertical list of tabs (the kinds): Up and Down move and pick.
    Tab,
}

/// What the items of one group share: a focus handle for each, in order, and what picking one does.
pub(super) struct Group {
    pub(super) handles: Rc<Vec<FocusHandle>>,
    pub(super) on_pick: Rc<PickFn>,
    /// Whether picking does anything now (a recycle disables the kinds).
    pub(super) enabled: bool,
}

/// One item of a group where one is picked: the item is the control (focusable, with its role, name and state),
/// so a screen reader hears "Big files, tab, selected". Add its content with `.child(..)`. Enter and Space pick
/// it; the arrows move to a neighbour and pick it, as native tabs do. Only the picked item is a tab stop, so Tab
/// passes through the group in one stop.
pub(super) fn pick_item(
    id: impl Into<ElementId>,
    pick: Pick,
    label: SharedString,
    on: bool,
    at: usize,
    group: Group,
    t: &theme::Tokens,
) -> impl ParentElement + Styled + IntoElement {
    let Group {
        handles,
        on_pick,
        enabled,
    } = group;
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
        .aria_disabled(!enabled)
        .test_support()
        .when(enabled, Styled::cursor_pointer)
        .when(!enabled, |item| item.opacity(0.5))
        .gap(space(2.))
        .px(space(2.))
        .rounded(theme::size::RADIUS)
        .border_1()
        .focus_visible(move |style| style.border_color(ring))
        .when(enabled, |item| {
            item.on_click(move |_, window, cx| {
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
            })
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
                item.text_color(t.muted_foreground).when(enabled, |item| {
                    item.hover(|item| item.bg(t.foreground.opacity(0.05)).text_color(t.foreground))
                })
            }),
    }
}

/// What the lines of one frame are drawn from.
pub(super) struct Frame {
    pub(super) kind: Kind,
    pub(super) root: String,
    pub(super) chosen: Rc<HashSet<String>>,
    pub(super) ready: Rc<Ready>,
    /// The results have the keyboard.
    pub(super) focused: bool,
    /// The line the keyboard is on (the list's cursor), focused or not.
    pub(super) cursor: usize,
    /// Unix milliseconds.
    pub(super) now: i64,
    /// A recycle is under way: the lines choose nothing until it ends.
    pub(super) busy: bool,
    pub(super) t: theme::Tokens,
    pub(super) mono: SharedString,
}
