//! The sidebar's foot: Settings, under the places, and under the preview pane where that is in the sidebar too. The menu of
//! Glint's mark has them as well, but nobody looks for them in a picture.

use super::draw::tooltip_of;
use super::{Sidebar, row_pad};
use crate::components::command_bar::keys_of;
use crate::components::hop;
use crate::components::slim::Along;
use crate::kit::prelude::*;
use crate::{actions, art, t, theme};

/// The button that opens Settings, for the foot of the rail that `sidebar` is in. It is a row like the ones over it: in the
/// theme's colors, as high and as round, with a picture that a theme can draw, and as far uncovered as they are.
pub fn settings_button(sidebar: &Entity<Sidebar>, cx: &App) -> Div {
    let t = theme::tokens(cx).clone();
    let (name, keys) = (t!("Settings"), keys_of(&actions::OpenSettings).unwrap_or_default());
    let open = |window: &mut Window, cx: &mut App| window.dispatch_action(Box::new(actions::OpenSettings), cx);
    let button = row_start()
        .id("sidebar-settings")
        .role(Role::Button)
        .aria_label(name.clone())
        .aria_description(keys.clone())
        .test_support()
        .tab_index(0)
        .w_full()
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
        .tooltip(tooltip_of(name.clone(), &keys))
        // The keyboard stays with the files, which have it again once Settings are closed.
        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
        .on_click(move |_, window, cx| {
            // A tooltip that is up, or on its way, would lie over what opens.
            window.dismiss_tooltips();
            open(window, cx);
        });
    let along = Along {
        start: 2.,
        icon: 4.5,
        gap: 2.,
        end: 2.,
    };
    let picture = art::emblem(art::Emblem::Settings, theme::rem_size(cx) * 1.125, t.primary, false, cx);
    let words = div()
        .flex_1()
        .min_w_0()
        .truncate()
        .child(name.clone())
        .into_any_element();
    let slim = sidebar.read(cx).slim().get();
    let button = along.lay(button, slim, picture, [words], cx);
    let button = hop::mark(button, || {
        hop::Mark::new(hop::Kind::Place, sidebar.entity_id().as_u64(), name, open)
    });
    // The sides are the ones that the places have.
    let foot = div().flex_none().w_full().px(space(2.)).pt(space(1.));
    match slim {
        Some(slim) => foot.child(slim.narrow(button, cx)),
        None => foot.child(button),
    }
}
