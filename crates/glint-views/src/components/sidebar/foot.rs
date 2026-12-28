//! The sidebar's foot: Plugins, Themes and Settings, under the places, and under the preview pane where that is in the
//! sidebar too. Each can be hidden or reordered in Edit sidebar, or laid side by side as icons with Compact sidebar footer.

use super::draw::tooltip_of;
use super::{Sidebar, row_pad};
use crate::components::hop;
use crate::components::keyed::keys_of;
use crate::components::slim::Along;
use crate::dialogs::plugin::market;
use crate::kit::prelude::*;
use crate::{actions, art, state, t, theme};
use glint_model::format::plural;
use glint_model::sidebar::{SidebarFoot, SidebarPart};

/// The buttons at the foot of the rail that `sidebar` is in, in the user's chosen order and leaving out any hidden ones.
/// Returns `None` while editing the sidebar or when all three buttons are hidden.
pub fn foot_buttons(sidebar: &Entity<Sidebar>, cx: &App) -> Option<Div> {
    if sidebar.read(cx).is_edited() {
        return None;
    }
    let (items, compact_setting) = {
        let s = state::settings(cx);
        let items: Vec<SidebarFoot> = SidebarFoot::in_order(&s.sidebar_foot_order)
            .into_iter()
            .filter(|foot| !SidebarPart::Foot(*foot).is_hidden(&s.sidebar_hidden))
            .collect();
        (items, s.rail.compact_footer)
    };
    if items.is_empty() {
        return None;
    }
    let t = theme::tokens(cx).clone();
    let slim = sidebar.read(cx).slim().get();
    let compact = compact_setting && slim.is_none();
    let updates = market::updates(cx);
    let buttons = items
        .into_iter()
        .map(|foot| draw_foot_button(foot, sidebar, compact, updates, slim, &t, cx));

    let line = if compact {
        row_start().w_full().gap(space(1.)).children(buttons)
    } else {
        col().w_full().gap(space(0.5)).children(buttons)
    };
    let inner = div()
        .w_full()
        .pt(space(1.5))
        .mt(space(0.5))
        .when(slim.is_none(), |inner| inner.border_t_1().border_color(t.stroke))
        .child(line);
    Some(div().flex_none().w_full().px(space(2.)).child(inner))
}

fn foot_spec(
    foot: SidebarFoot,
    updates: usize,
) -> (
    &'static str,
    SharedString,
    art::Emblem,
    SharedString,
    Option<SharedString>,
) {
    match foot {
        SidebarFoot::Plugins => {
            let update_note = (updates > 0).then(|| t!("{count} available", count = plural(updates, "update")));
            let keys = keys_of(&actions::OpenPlugins).unwrap_or_default();
            (
                "sidebar-plugins",
                t!("Plugins"),
                art::Emblem::Plugins,
                keys,
                update_note,
            )
        }
        SidebarFoot::Themes => (
            "sidebar-themes",
            t!("Themes"),
            art::Emblem::Themes,
            keys_of(&actions::OpenThemes).unwrap_or_default(),
            None,
        ),
        SidebarFoot::Settings => (
            "sidebar-settings",
            t!("Settings"),
            art::Emblem::Settings,
            keys_of(&actions::OpenSettings).unwrap_or_default(),
            None,
        ),
    }
}

fn dispatch_foot(foot: SidebarFoot, window: &mut Window, cx: &mut App) {
    match foot {
        SidebarFoot::Plugins => window.dispatch_action(Box::new(actions::OpenPlugins), cx),
        SidebarFoot::Themes => window.dispatch_action(Box::new(actions::OpenThemes), cx),
        SidebarFoot::Settings => window.dispatch_action(Box::new(actions::OpenSettings), cx),
    }
}

fn draw_foot_button(
    foot: SidebarFoot,
    sidebar: &Entity<Sidebar>,
    compact: bool,
    updates: usize,
    slim: Option<crate::components::slim::Slim>,
    t: &theme::Tokens,
    cx: &App,
) -> AnyElement {
    let (id, name, emblem, keys, update_note) = foot_spec(foot, updates);
    let detail = match (&update_note, keys.is_empty()) {
        (Some(note), true) => note.clone(),
        (Some(note), false) => format!("{note} · {keys}").into(),
        (None, _) => keys,
    };
    let open = move |window: &mut Window, cx: &mut App| dispatch_foot(foot, window, cx);
    let menu_sidebar = sidebar.clone();
    let button = row_start()
        .id(id)
        .role(Role::Button)
        .aria_label(name.clone())
        .when(!detail.is_empty(), |button| button.aria_description(detail.clone()))
        .test_support()
        .tab_index(0)
        .py(row_pad())
        .rounded(theme::size::RADIUS_ROW)
        .border_1()
        .border_color(transparent_black())
        .cursor_pointer()
        .text_size(theme::size::SM)
        .text_color(t.muted_foreground)
        .hover(|s| s.bg(t.accent).text_color(t.foreground))
        .active(|s| s.bg(t.pressed))
        .focus_visible(|s| s.border_color(t.ring))
        .tooltip(tooltip_of(name.clone(), &detail))
        // The keyboard stays with the files, which have it again once the dialog closes.
        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
        .on_click(move |_, window, cx| {
            // A tooltip that is up, or on its way, would lie over what opens.
            window.dismiss_tooltips();
            open(window, cx);
        })
        .on_mouse_up(MouseButton::Right, move |event: &MouseUpEvent, window, cx| {
            cx.stop_propagation();
            menu_sidebar.update(cx, |this, cx| this.open_foot_menu(foot, event.position, window, cx));
        });
    let show_dot = foot == SidebarFoot::Plugins && updates > 0 && (compact || slim.is_some());
    let picture = foot_picture(emblem, show_dot, t, cx);
    if compact {
        let button = button.flex_1().min_w_0().justify_center().child(picture);
        return hop::mark(button, || {
            hop::Mark::new(hop::Kind::Place, sidebar.entity_id().as_u64(), name, open)
        })
        .into_any_element();
    }
    let along = Along {
        start: 2.,
        icon: 4.5,
        gap: 2.,
        end: 2.,
    };
    let mut words = vec![
        div()
            .flex_1()
            .min_w_0()
            .truncate()
            .child(name.clone())
            .into_any_element(),
    ];
    if foot == SidebarFoot::Plugins && updates > 0 && slim.is_none() {
        words.push(
            div()
                .flex_none()
                .px(space(1.5))
                .py(px(1.))
                .rounded_full()
                .bg(t.primary.opacity(0.16))
                .text_color(t.primary)
                .text_size(theme::size::XS)
                .font_weight(FontWeight::MEDIUM)
                .child(updates.to_string())
                .into_any_element(),
        );
    }
    let laid = along.lay(button.w_full(), slim, picture, words, cx);
    let laid = hop::mark(laid, || {
        hop::Mark::new(hop::Kind::Place, sidebar.entity_id().as_u64(), name, open)
    });
    match slim {
        Some(slim) => slim.narrow(laid, cx).into_any_element(),
        None => laid.into_any_element(),
    }
}

fn foot_picture(emblem: art::Emblem, show_dot: bool, t: &theme::Tokens, cx: &App) -> Div {
    let picture = art::emblem(emblem, theme::rem_size(cx) * 1.125, t.primary, false, cx);
    if !show_dot {
        return picture;
    }
    let dot = div().absolute().top(px(-1.)).size(px(6.)).rounded_full().bg(t.primary);
    let dot = if crate::i18n::is_rtl() {
        dot.left(px(-1.))
    } else {
        dot.right(px(-1.))
    };
    div().relative().flex_none().child(picture).child(dot)
}
