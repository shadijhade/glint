//! The pinned groups in the sidebar: several folders tiled in one tab, kept under Pinned. A click opens them all as they
//! were left, or brings their tab in front when they are open.

use super::draw::Look;
use super::rows::{self, Group};
use super::{Sidebar, hidden, ring, row_pad, shown_here};
use crate::components::menus::{Entry, Node};
use crate::components::mosaic::miniature::as_icon;
use crate::components::slim::{self, Along};
use crate::components::tab_strip::{menu as tab_menu, names_drawn};
use crate::kit::prelude::*;
use crate::{explorer, i18n, t, theme};
use glint_model::mosaic::Mosaic;
use glint_model::sidebar::SidebarSection;
use glint_model::store::PinnedSet;
use theme::Tokens;

/// Pins the group whose tab is `lead`, and has the sidebar show Pinned if that was hidden.
pub fn pin(lead: explorer::TabId, cx: &mut App) {
    let pinned = explorer::explorer(cx).update(cx, |e, cx| e.pin_set(lead, cx));
    if pinned {
        hidden::show_section(SidebarSection::Pinned, cx);
    }
}

/// What the row of a group's menu does.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Choice {
    Open(String),
    Rename(String),
    Unpin(String),
}

/// The names of a group's folders, in the order they read in, as its tab has them.
fn names_of(kept: &PinnedSet) -> Vec<String> {
    let paths = &kept.set.folders.paths;
    let order = laid_out(kept)
        .panes()
        .into_iter()
        .filter_map(|number| paths.get(number));
    order.map(rows::own_name).collect()
}

/// What a group is called that wasn't given a name: its folders.
pub(super) fn own_name(kept: &PinnedSet) -> String {
    i18n::list(&names_of(kept))
}

/// How the folders of a pinned group are laid out, each by its number in it.
fn laid_out(kept: &PinnedSet) -> Mosaic<usize> {
    let count = kept.set.folders.paths.len();
    let saved = kept
        .set
        .mosaic
        .as_ref()
        .and_then(|saved| Mosaic::from_saved(saved, count));
    saved.unwrap_or_else(|| glint_model::mosaic::Arrangement::Columns.mosaic(count))
}

/// The pinned groups as the sidebar lists them. `front` is the one that is on screen, if one is.
pub(super) fn listed(kept: &[PinnedSet], front: Option<&str>) -> Vec<Group> {
    let group = |kept: &PinnedSet| {
        let paths = kept.set.folders.paths.iter();
        Group {
            id: kept.id.clone(),
            name: kept.name.clone().unwrap_or_else(|| own_name(kept)),
            shown: match &kept.name {
                Some(name) => isolate(name.clone()),
                None => names_drawn(&names_of(kept)),
            },
            detail: paths
                .map(|path| path.text().into_owned())
                .collect::<Vec<_>>()
                .join("\n"),
            laid: laid_out(kept),
            active: front == Some(kept.id.as_str()),
            gutter: false,
            under_tiles: false,
        }
    };
    kept.iter().map(group).collect()
}

/// The pinned group that is on screen, by its id.
pub(super) fn front(explorer: &explorer::Explorer) -> Option<&str> {
    explorer
        .set_of(explorer.lead_of(explorer.active_tab_id()))?
        .pin
        .as_deref()
}

impl Sidebar {
    /// The row of a pinned group: how it is laid out in small, and its name.
    pub(super) fn draw_group(ix: usize, group: &Group, t: &Tokens, look: Look, cx: &mut Context<Self>) -> AnyElement {
        let (accent, pressed, foreground) = (t.accent, t.pressed, t.foreground);
        let name = SharedString::from(group.name.clone());
        let button = row_start()
            .id(("group", ix))
            .role(Role::TreeItem)
            .aria_label(name.clone())
            .aria_description(SharedString::from(group.detail.clone()))
            .aria_selected(group.active)
            .when(look.focused, StatefulInteractiveElement::aria_active_descendant)
            .test_support()
            .w_full()
            .py(row_pad())
            .rounded(theme::size::RADIUS_ROW)
            .border_1()
            .cursor_pointer()
            .text_color(t.foreground.opacity(0.9))
            .hover(move |s| s.bg(accent))
            .active(move |s| s.bg(pressed))
            .when(group.active, |d| {
                shown_here(d, cx).text_color(foreground).font_weight(FontWeight::MEDIUM)
            })
            .when(look.focused || !group.active, |d| d.border_color(ring(t, look.focused)))
            .on_click(cx.listener(move |this, _, window, cx| this.click(ix, window, cx)))
            .on_mouse_up(MouseButton::Right, Self::menu_at(ix, cx))
            .tooltip(tab_menu::tip(SharedString::from(group.detail.clone())));
        let along = Self::along_group(group);
        let picture = as_icon(&group.laid, None, theme::rem_size(cx) * 1.125, group.active, cx);
        let words = div().flex_1().min_w_0().truncate().child(group.shown.clone());
        let button = along.lay(button, look.slim, picture, [words.into_any_element()], cx);
        let button = Self::hop(button, ix, name, cx);
        div().w_full().pb(space(0.25)).child(button).into_any_element()
    }

    /// What the row of a group has along it but its words: it begins as the places over it do.
    pub(super) fn along_group(group: &Group) -> Along {
        Along {
            start: match (group.under_tiles, group.gutter) {
                (true, _) => 1.,
                (false, true) => slim::GUTTER,
                (false, false) => 2.,
            },
            icon: 4.5,
            gap: 2.5,
            end: 2.,
        }
    }

    /// Opens the menu of a pinned group at `at`.
    pub(super) fn open_group_menu(
        &mut self,
        group: &Group,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = || group.id.clone();
        let nodes: Vec<Node> = vec![
            Entry::pick(t!("Open"), IconName::FolderOpen, Choice::Open(id())).node(),
            Node::Separator,
            Entry::pick(t!("Rename in sidebar…"), IconName::Pencil, Choice::Rename(id())).node(),
            Entry::pick(t!("Unpin group"), IconName::PinOff, Choice::Unpin(id())).node(),
        ];
        self.workspace_menu = None;
        let label = SharedString::from(group.name.clone());
        self.row_menu = tab_menu::Popup::show(nodes, label, at, window, cx, |this, chose, window, cx| {
            let menu = this.row_menu.take();
            this.menu_closed(menu, window, cx);
            match chose {
                Some(Choice::Open(id)) => this.explorer.update(cx, |e, cx| e.open_pinned(&id, cx)),
                Some(Choice::Rename(id)) => super::pins::ask_group_name(window, cx, &id),
                Some(Choice::Unpin(id)) => this.explorer.update(cx, |e, cx| e.unpin_set(&id, cx)),
                None => {}
            }
            cx.notify();
        });
        cx.notify();
    }
}
