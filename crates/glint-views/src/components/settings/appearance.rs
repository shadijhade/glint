//! Settings → Appearance: the theme, chosen by its picture, the window's colors and material, and the size of it all.

use super::SettingsView;
use super::widgets::{self, named, setting_row, stacked_row};
use crate::components::segments::{self, Segment};
use crate::kit::prelude::*;
use crate::{state, t, theme};
use glint_model::store::{Accent, Backdrop, InterfaceSize, Settings, Theme};

/// How big the picture of a theme is.
const PICTURE: (Rems, Rems) = (rems(9.), rems(5.5));

impl SettingsView {
    /// The theme and its colors.
    pub(super) fn appearance(s: &Settings, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let mica_missing = s.backdrop == Backdrop::Mica && !theme::backdrop_on(cx);
        let rows = vec![
            stacked_row(t!("Theme"), None, themes("theme", s.theme, cx), t),
            setting_row(
                t!("Accent color"),
                Some(t!("Glint's pink, or the color chosen in Windows")),
                vec![segments::segmented(
                    "settings-choice-accent",
                    t!("Accent color"),
                    &s.accent,
                    vec![
                        Segment::new(Accent::Glint, t!("Glint")).colored(Some(theme::glint_accent(cx))),
                        Segment::new(Accent::Windows, t!("Windows")).colored(theme::windows_accent(cx)),
                    ],
                    |value, _, cx| state::update(cx, |settings| settings.accent = value),
                    cx,
                )],
                t,
            ),
            Self::choice(
                named(
                    "backdrop",
                    t!("Backdrop"),
                    Some(if mica_missing {
                        t!("Mica needs Windows 11: the window stays solid here")
                    } else {
                        t!("Windows 11's Mica behind the title bar and the sidebar, as in File Explorer")
                    }),
                ),
                &s.backdrop,
                vec![(Backdrop::Mica, t!("Mica")), (Backdrop::Solid, t!("Solid"))],
                |s, v| s.backdrop = v,
                t,
                cx,
            ),
            Self::choice(
                named(
                    "interface-size",
                    t!("Interface size"),
                    Some(t!(
                        "Text, icons and the space around them, on top of the scale set in Windows"
                    )),
                ),
                &s.interface_size,
                InterfaceSize::OFFERED
                    .into_iter()
                    .map(|size| (size, t!("{n}%", n = size.percent())))
                    .collect(),
                |s, v| s.interface_size = v,
                t,
                cx,
            ),
        ];
        widgets::section("appearance", t!("Appearance"), None, rows, t)
    }

    /// What a touchpad does back.
    pub(super) fn touchpad(s: &Settings, t: &theme::Tokens) -> AnyElement {
        let rows = vec![Self::flag(
            "haptics",
            t!("Touchpad haptics"),
            Some(t!(
                "Subtle tactile feedback on haptic touchpads for zoom detents, boundary bumps, and checksum matches"
            )),
            s.app.haptics,
            |s, v| s.app.haptics = v,
            t,
        )];
        widgets::section("touchpad", t!("Touchpad"), None, rows, t)
    }
}

/// The three themes, each a picture of Glint's window in it with its name under it.
pub(super) fn themes(slot: &str, chosen: Theme, cx: &App) -> AnyElement {
    let t = theme::tokens(cx);
    let (light, dark) = (theme::tokens_in(false, cx), theme::tokens_in(true, cx));
    let options = [
        (Theme::Light, t!("Light")),
        (Theme::Dark, t!("Dark")),
        (Theme::System, t!("System")),
    ];
    let (primary, ring) = (t.primary, t.ring);
    row_start()
        .id(widgets::id(&["settings-choice", slot]))
        .role(Role::RadioGroup)
        .aria_label(t!("Theme"))
        .test_support()
        .flex_wrap()
        .gap(space(4.))
        .children(options.into_iter().enumerate().map(|(i, (option, label))| {
            let is_chosen = option == chosen;
            let picture = match option {
                Theme::Light => little_window(&light),
                Theme::Dark => little_window(&dark),
                // One half of it in each.
                Theme::System => little_window(&light).child(
                    div()
                        .absolute()
                        .top_0()
                        .right_0()
                        .h_full()
                        .w(relative(0.5))
                        .overflow_hidden()
                        .child(little_window(&dark).absolute().top_0().right_0()),
                ),
            };
            let (outline, hover) = if is_chosen {
                (primary, primary)
            } else {
                (transparent_black(), t.stroke)
            };
            col()
                .id(widgets::id(&["settings-choice", slot, &i.to_string()]))
                .role(Role::RadioButton)
                .aria_label(label.clone())
                .aria_toggled(if is_chosen { Toggled::True } else { Toggled::False })
                .test_support()
                .tab_index(0)
                .flex_none()
                .items_center()
                .gap(space(1.5))
                // The keyboard's ring is round the picture and its name, clear of the outline of the one chosen, and
                // takes no room.
                .p(px(3.))
                .m(px(-4.))
                .rounded(theme::size::RADIUS_LG + px(8.))
                .border_1()
                .border_color(transparent_black())
                .cursor_pointer()
                .child(
                    div()
                        .p(px(2.))
                        .rounded(theme::size::RADIUS_LG + px(4.))
                        .border_2()
                        .border_color(outline)
                        .hover(move |style| style.border_color(hover))
                        .child(picture),
                )
                .child(
                    div()
                        .text_size(theme::size::XS)
                        .text_color(if is_chosen { t.foreground } else { t.muted_foreground })
                        .when(is_chosen, |name| name.font_weight(FontWeight::MEDIUM))
                        .child(label),
                )
                .focus_visible(move |style| style.border_color(ring))
                .on_click(move |_, _, cx| state::update(cx, |settings| settings.theme = option))
        }))
        .into_any_element()
}

/// Glint's window in small, in the colors `look`: the rail with a tab in front, and a folder's files.
fn little_window(look: &theme::Tokens) -> Div {
    let line = |wide: f32, color: Hsla| div().flex_none().h(px(3.)).w(rems(wide)).rounded_full().bg(color);
    let quiet = look.foreground.opacity(0.22);
    let folder = theme::Tailwind::Amber500.hsla();
    let rail = col()
        .flex_none()
        .w(rems(2.5))
        .h_full()
        .p(rems(0.375))
        .gap(rems(0.3125))
        .child(div().size(px(7.)).rounded(px(2.)).bg(folder))
        .child(
            row_start()
                .h(px(9.))
                .px(px(3.))
                .rounded(px(2.))
                .bg(look.current)
                .child(line(1., look.foreground.opacity(0.5))),
        )
        .children([1.25, 0.875, 1.125].map(|wide| line(wide, quiet)));
    let files = [(1.75, true), (2.75, false), (2.125, false), (3., false)];
    let sheet = col()
        .flex_1()
        .min_w_0()
        .mt(rems(0.6875))
        .p(rems(0.375))
        .gap(rems(0.1875))
        .bg(look.background)
        .border_color(look.stroke)
        .border_t_1()
        .children(files.map(|(wide, chosen)| {
            row_start()
                .h(px(11.))
                .px(px(3.))
                .gap(px(4.))
                .rounded(px(3.))
                .when(chosen, |file| file.bg(look.selected))
                .child(div().flex_none().size(px(5.)).rounded(px(1.5)).bg(folder))
                .child(line(wide, if chosen { look.primary } else { quiet }))
        }));
    let corner = theme::size::RADIUS_LG;
    let sheet = if crate::i18n::is_rtl() {
        sheet.border_r_1().rounded_tr(px(5.)).rounded_bl(corner)
    } else {
        sheet.border_l_1().rounded_tl(px(5.)).rounded_br(corner)
    };
    row_start()
        .relative()
        .items_start()
        .flex_none()
        .w(PICTURE.0)
        .h(PICTURE.1)
        .rounded(corner)
        .bg(look.chrome)
        .child(rail)
        .child(sheet.h(PICTURE.1 - rems(0.6875)))
        .child(
            div()
                .absolute()
                .inset_0()
                .rounded(corner)
                .border_1()
                .border_color(look.stroke),
        )
}
