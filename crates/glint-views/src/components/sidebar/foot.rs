//! The sidebar's foot: Plugins, Themes and Settings, under the places, and under the preview pane where that is in the
//! sidebar too. They are icons side by side, each with its name on hover, or rows with their names where *Compact sidebar
//! footer* is off. Each can be hidden or put elsewhere among them with a right-click, and in Edit sidebar.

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
use glint_model::style::{Drawings, Style};

/// How large the picture is of a button that has its name beside it, in rems.
const PICTURE: f32 = 1.125;
/// And of one in the row, which has to be told by its picture alone: the sign that a theme has on it can be half as large.
const PICTURE_ALONE: f32 = 1.5;

/// The buttons that aren't hidden, in the order the person has them in.
pub(super) fn shown(cx: &App) -> Vec<SidebarFoot> {
    let s = state::settings(cx);
    SidebarFoot::in_order(&s.sidebar_foot_order)
        .into_iter()
        .filter(|foot| !SidebarPart::Foot(*foot).is_hidden(&s.sidebar_hidden))
        .collect()
}

/// Whether the buttons are icons side by side. A sidebar that opens on hover is as wide as one icon until it does, and
/// has them one over another.
pub(super) fn is_compact(sidebar: &Sidebar, cx: &App) -> bool {
    state::settings(cx).rail.compact_footer && sidebar.slim().get().is_none()
}

/// The buttons at the foot of the rail that `sidebar` is in, or `None` while it is edited and where all are hidden.
/// `after_places` says that the places are right over them, and not the preview.
pub fn foot_buttons(sidebar: &Entity<Sidebar>, after_places: bool, cx: &App) -> Option<Div> {
    if sidebar.read(cx).is_edited() {
        return None;
    }
    let items = shown(cx);
    if items.is_empty() {
        return None;
    }
    let t = theme::tokens(cx).clone();
    let slim = sidebar.read(cx).slim().get();
    let compact = is_compact(sidebar.read(cx), cx);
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
        .map(|inner| {
            if after_places && slim.is_none() {
                // Places that go on below end with a line of their own. This one lies on it: two would be side by side.
                inner.mt(px(-1.)).border_t_1().border_color(t.stroke)
            } else {
                // The preview is a card with an edge of its own, and the strip has no lines.
                inner.mt(space(0.5))
            }
        })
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
    let is_alone = compact || slim.is_some();
    let across = if compact { PICTURE_ALONE } else { PICTURE };
    let picture = foot_picture(foot, emblem, is_alone, across, cx);
    let picture = if is_alone && foot == SidebarFoot::Plugins && updates > 0 {
        with_dot(picture, t)
    } else {
        picture
    };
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

/// The picture of a button, `across` rems wide. One that `is_alone`, without the name beside it, has to say which it is.
fn foot_picture(foot: SidebarFoot, emblem: art::Emblem, is_alone: bool, across: f32, cx: &App) -> Div {
    let picture = || art::emblem(emblem, theme::rem_size(cx) * across, theme::page_tone(cx), false, cx);
    if !(is_alone && is_drawn_as_the_others(foot, cx)) {
        return picture();
    }
    // As the theme would have it without drawings of its own.
    let style = Style {
        drawn: theme::drawn(cx),
        ..Style::default()
    };
    art::dressed(&style, theme::settled(cx), theme::second(cx), picture)
}

/// Whether the theme has one drawing for all places and none for this button, with no sign on it, or one that is too small to
/// tell the places apart.
fn is_drawn_as_the_others(foot: SidebarFoot, cx: &App) -> bool {
    /// How large a sign is at the least, next to all of the picture: about ten pixels.
    const LEAST: f64 = 0.4;
    let own = match foot {
        SidebarFoot::Plugins => "place-plugins",
        SidebarFoot::Themes => "place-themes",
        SidebarFoot::Settings => "place-settings",
    };
    let (drawings, dark) = (theme::drawings(cx), theme::mode_is_dark(cx));
    let of_all = drawings.in_mode(Drawings::PLACE, dark);
    of_all.is_some_and(|drawing| drawing.sign_share() < LEAST) && drawings.in_mode(own, dark).is_none()
}

/// `picture` with a dot at its corner: there is something new.
fn with_dot(picture: Div, t: &theme::Tokens) -> Div {
    let dot = div().absolute().top(px(-1.)).size(px(6.)).rounded_full().bg(t.primary);
    let dot = if crate::i18n::is_rtl() {
        dot.left(px(-1.))
    } else {
        dot.right(px(-1.))
    };
    div().relative().flex_none().child(picture).child(dot)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing;
    use glint_model::style::Drawing;
    use gpui_kit::TestAppContext;

    #[gpui_kit::test]
    fn a_button_needs_a_picture_of_its_own_where_a_theme_draws_all_places_the_same(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        cx.update(testing::init);
        let drawing = |mark: &str| {
            let svg = format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M0 0h24v24H0z"/>{mark}</svg>"#
            );
            Some(Drawing::read(&svg).expect("it reads"))
        };
        let (plain, signed) = (drawing(""), drawing(r#"<rect id="mark" width="12" height="12"/>"#));
        let small = drawing(r#"<rect id="mark" width="6" height="6"/>"#);
        let same = |drawings: Drawings| {
            cx.update(|cx| {
                state::update(cx, |s| s.style.drawings = drawings);
                theme::set_looks(cx, theme::Looks::from(state::settings(cx)));
                theme::apply(cx);
                [SidebarFoot::Plugins, SidebarFoot::Themes, SidebarFoot::Settings]
                    .map(|foot| is_drawn_as_the_others(foot, cx))
            })
        };
        let none = Drawings::default();
        assert_eq!(same(none.clone()), [false; 3]);
        assert_eq!(same(none.with(Drawings::PLACE, signed)), [false; 3]);
        assert_eq!(same(none.with(Drawings::PLACE, small)), [true; 3]);
        let one_for_all = none.with(Drawings::PLACE, plain.clone());
        assert_eq!(same(one_for_all.clone()), [true; 3]);
        assert_eq!(
            same(one_for_all.with("place-themes", plain.clone())),
            [true, false, true]
        );
        // The tests' Windows is light.
        assert_eq!(same(none.with("place-dark", plain.clone())), [false; 3]);
        assert_eq!(same(none.with("place-light", plain)), [true; 3]);
    }
}
