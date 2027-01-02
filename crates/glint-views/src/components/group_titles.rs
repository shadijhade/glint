//! The titles of a list's and a grid's groups: an arrow that folds the group and unfolds it, its name, how many items it
//! has and their size. A press on the name selects the group, and a right-click has a menu for it and all the others.
//!
//! The title of a folded group is all there is to see of its items, so it stands for them: the keyboard stops on it, and it
//! is marked while they are selected.

use crate::components::file_list::{ROW_HEIGHT, header_count};
use crate::components::menus::{Entry, MenuViewEvent, Node, OpenMenu, Opens, tooltip_under, visible_items};
use crate::explorer::{Explorer, Rows, Selection};
use crate::kit::prelude::*;
use crate::theme::Tokens;
use crate::{i18n, state, t, theme};
use glint_model::groups::GroupHeader;
use glint_model::store::GroupTitles;

/// A view that shows the items of its pane in groups.
pub(crate) trait Grouped: Sized + 'static {
    /// The pane that it shows.
    fn pane(&self) -> usize;
    /// Its explorer.
    fn explorer(&self) -> Entity<Explorer>;
    /// The keyboard goes to it, and its pane is the active one.
    fn take_keyboard(&mut self, window: &mut Window, cx: &mut Context<Self>);
    /// The menu of a title, while it is open.
    fn title_menu(&mut self) -> &mut Option<TitleMenu>;
}

/// The menu of a group's title on screen.
pub(crate) struct TitleMenu {
    menu: OpenMenu,
    /// Its group: what it is told by, and its first row.
    key: String,
    first: usize,
}

impl TitleMenu {
    /// It in a layer over the window.
    pub(crate) fn layer(&self) -> AnyElement {
        self.menu.layer().into_any_element()
    }
}

/// What a row of a title's menu does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pick {
    Fold(bool),
    FoldAll(bool),
    Select,
}

/// How a title is drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct TitleState {
    /// The items of the folded group are selected.
    marked: bool,
    /// The keyboard is on the title: on an item of the folded group.
    focused: bool,
    /// In the pane that the keyboard isn't acting on.
    inactive: bool,
}

impl TitleState {
    /// That of the title `header` among `rows`, with `selection` in the pane and the keyboard on the row `focus`.
    pub(crate) fn of(
        rows: &Rows,
        header: &GroupHeader,
        (selection, focus): (&Selection, Option<usize>),
        inactive: bool,
    ) -> Self {
        if !header.folded {
            return Self::default();
        }
        // Folding leaves all of a group selected or nothing of it: its ends say which.
        let last = (header.first + header.count).saturating_sub(1);
        let is_marked = |at: usize| rows.get(at).is_some_and(|entry| selection.contains(&entry.path));
        Self {
            marked: is_marked(header.first) || is_marked(last),
            focused: focus.is_some_and(|at| (header.first..=last).contains(&at)),
            inactive,
        }
    }
}

/// The line of a title, as Settings say that titles look ([issue 231](https://github.com/shadijhade/glint/issues/231)).
fn lined<E: Styled>(title: E, look: GroupTitles, t: &Tokens) -> E {
    match look {
        GroupTitles::Small => title
            .items_end()
            .pb(space(1.))
            .border_b_1()
            .border_color(t.border.opacity(0.7))
            .text_size(theme::size::XS),
        GroupTitles::Accent => title
            .items_end()
            .pb(space(0.5))
            .border_b_1()
            .border_color(t.primary.opacity(0.5))
            .text_size(theme::size::SM),
        GroupTitles::Band => title
            .items_center()
            .rounded(theme::size::RADIUS_ROW)
            .bg(t.primary.opacity(0.12))
            .text_size(theme::size::SM),
    }
}

/// The title `header` of the group `index`, drawn as `seen` says, with `pad` beside it.
pub(crate) fn title<V: Grouped>(
    header: &GroupHeader,
    index: usize,
    seen: TitleState,
    pad: Rems,
    t: &Tokens,
    cx: &mut Context<V>,
) -> AnyElement {
    let look = state::settings(cx).list.group_titles;
    let counted = header_count(header.count, (header.size > 0).then_some(header.size));
    let is_current = seen.focused && !seen.inactive;
    let mark = seen.marked.then(|| theme::selected_mark(seen.inactive, cx).fill);
    let edge = if is_current {
        t.primary.opacity(0.7)
    } else {
        transparent_black()
    };
    // Named groups, so a screen reader hears which kind the rows after one belong to.
    lined(row_start(), look, t)
        .id(("file-group", index))
        .role(Role::Group)
        .aria_label(header.label.clone())
        .aria_description(counted.clone())
        .when(header.folded, |title| title.aria_expanded(false))
        .when(seen.focused, StatefulInteractiveElement::aria_active_descendant)
        .w_full()
        .h(ROW_HEIGHT)
        .flex_none()
        .px(pad)
        .on_mouse_down(
            MouseButton::Right,
            cx.listener({
                let header = header.clone();
                move |this, event: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    this.take_keyboard(window, cx);
                    open_menu(this, &header, event.position, window, cx);
                }
            }),
        )
        .on_mouse_up(MouseButton::Right, |_, _, cx| cx.stop_propagation())
        .child(
            row_start()
                .id(("file-group-mark", index))
                .test_support()
                .ms(-1.5)
                .rounded(theme::size::RADIUS_SM)
                .border_1()
                .border_color(edge)
                .when_some(mark, Styled::bg)
                .children((!header.key.is_empty()).then(|| arrow(header, index, t, cx)))
                .child(words(header, index, counted, look, t, cx)),
        )
        .test_support()
        .into_any_element()
}

/// The arrow of a title.
fn arrow<V: Grouped>(header: &GroupHeader, index: usize, t: &Tokens, cx: &mut Context<V>) -> impl IntoElement + use<V> {
    let (folded, over, key) = (header.folded, t.accent, header.key.clone());
    let does = if folded {
        t!("Expand group")
    } else {
        t!("Collapse group")
    };
    let shape = match (folded, i18n::is_rtl()) {
        (false, _) => IconName::ChevronDown,
        (true, false) => IconName::ChevronRight,
        (true, true) => IconName::ChevronLeft,
    };
    let tip = does.clone();
    row_start()
        .justify_center()
        .id(("file-group-arrow", index))
        .role(Role::Button)
        .aria_label(does)
        .aria_description(header.label.clone())
        .aria_expanded(!folded)
        .flex_none()
        .size(space(5.))
        .rounded(theme::size::RADIUS_SM)
        .hover(move |style| style.bg(over))
        .tooltip(move |window, cx| tooltip_under(tip.clone(), window, cx))
        // The rectangle that selects doesn't begin here, and the selection stays.
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
            cx.stop_propagation();
            this.take_keyboard(window, cx);
            fold(this, &key, !folded, cx);
        }))
        .child(icon(shape).size_3p5().text_color(t.muted_foreground))
        .test_support()
}

/// What a title says, a press on which selects the group.
fn words<V: Grouped>(
    header: &GroupHeader,
    index: usize,
    counted: String,
    look: GroupTitles,
    t: &Tokens,
    cx: &mut Context<V>,
) -> impl IntoElement + use<V> {
    let (first, over) = (header.first, t.accent);
    let ink = if look == GroupTitles::Accent {
        t.primary
    } else {
        t.foreground
    };
    row_start()
        .id(("file-group-title", index))
        .role(Role::Button)
        .aria_label(t!("Select the whole group"))
        .aria_description(header.label.clone())
        .px(space(1.5))
        .gap(space(2.))
        .rounded(theme::size::RADIUS_SM)
        .hover(move |style| style.bg(over))
        .tooltip(|window, cx| tooltip_under(t!("Select the whole group"), window, cx))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                this.take_keyboard(window, cx);
                select(this, first, event.modifiers.control || event.modifiers.platform, cx);
            }),
        )
        .child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(ink)
                .child(isolate(header.label.clone())),
        )
        .child(
            div()
                .text_size(theme::size::XS)
                .text_color(t.muted_foreground)
                .child(counted),
        )
        .test_support()
}

/// Opens the menu of the title `header` at `at`, in window pixels.
pub(crate) fn open_menu<V: Grouped>(
    view: &mut V,
    header: &GroupHeader,
    at: Point<Pixels>,
    window: &mut Window,
    cx: &mut Context<V>,
) {
    let explorer = view.explorer();
    let folds = explorer.read(cx).pane_tab(view.pane()).map(|tab| {
        let named = tab.rows.headers().iter().filter(|header| !header.key.is_empty());
        named.fold((false, false), |(some, others), header| {
            (some || header.folded, others || !header.folded)
        })
    });
    let (some_folded, some_open) = folds.unwrap_or_default();
    let row = |label: SharedString, icon: IconName, pick: Pick| Entry::pick(label, icon, pick);
    let mut nodes = Vec::new();
    if !header.key.is_empty() {
        nodes.push(Node::Item(if header.folded {
            row(t!("Expand group"), IconName::ChevronDown, Pick::Fold(false))
        } else {
            row(t!("Collapse group"), IconName::ChevronUp, Pick::Fold(true))
        }));
        nodes.push(Node::Separator);
    }
    nodes.push(Node::Item(
        row(t!("Expand all groups"), IconName::ChevronsUpDown, Pick::FoldAll(false)).disabled(!some_folded),
    ));
    nodes.push(Node::Item(
        row(t!("Collapse all groups"), IconName::ChevronsDownUp, Pick::FoldAll(true)).disabled(!some_open),
    ));
    nodes.push(Node::Separator);
    nodes.push(Node::Item(row(
        t!("Select the whole group"),
        IconName::ListChecks,
        Pick::Select,
    )));
    // One that is open goes first, so the keyboard is given back to the files and not to that.
    if let Some(open) = view.title_menu().take() {
        open.menu.close(window, cx);
    }
    let name = header.label.clone().into();
    let menu = OpenMenu::open(visible_items(nodes), name, at, Opens::Down, window, cx, heard::<V>);
    *view.title_menu() = Some(TitleMenu {
        menu,
        key: header.key.clone(),
        first: header.first,
    });
    cx.notify();
}

fn heard<V: Grouped>(view: &mut V, event: MenuViewEvent, _: &mut Window, cx: &mut Context<V>) {
    let Some(open) = view.title_menu().take() else { return };
    cx.notify();
    let MenuViewEvent::Chose(run) = event else { return };
    match run.picked::<Pick>() {
        Some(&Pick::Fold(folded)) => fold(view, &open.key, folded, cx),
        Some(&Pick::FoldAll(folded)) => {
            let pane = view.pane();
            view.explorer().update(cx, |explorer, cx| {
                explorer.fold_groups(explorer.pane_tab_id(pane), folded, cx);
            });
        }
        Some(Pick::Select) => select(view, open.first, false, cx),
        None => {}
    }
}

fn fold<V: Grouped>(view: &V, key: &str, folded: bool, cx: &mut Context<V>) {
    let pane = view.pane();
    view.explorer().update(cx, |explorer, cx| {
        explorer.fold_group(explorer.pane_tab_id(pane), key, folded, cx);
    });
}

/// Selects the group that begins at the row `first`, besides what is selected with `add`.
fn select<V: Grouped>(view: &V, first: usize, add: bool, cx: &mut Context<V>) {
    let pane = view.pane();
    view.explorer().update(cx, |explorer, cx| {
        let Some(rows) = explorer.pane_tab(pane).map(|tab| tab.rows.clone()) else {
            return;
        };
        explorer.select_group(&rows, first, add, cx);
    });
}

/// Space, which is no part of a name being typed: on the title of a folded group with nothing selected it unfolds that.
/// Whether it did.
pub(crate) fn space_unfolds(explorer: &Entity<Explorer>, cx: &mut App) -> bool {
    let nothing = explorer
        .read(cx)
        .active_tab()
        .is_some_and(|tab| tab.selection.is_empty());
    nothing && explorer.update(cx, Explorer::open_folded)
}
