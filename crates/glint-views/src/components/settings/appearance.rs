//! Settings → Appearance: the theme, chosen by its picture, the window's colors and material, and the size of it all. And
//! what of Settings → Layout is no part of a theme.

use super::widgets::{self, named, setting_row, stacked_row};
use super::{SettingsView, language, picture};
use crate::components::keyed::keyed;
use crate::components::segments::{self, Segment};
use crate::components::style::{keep, knobs::Section};
use crate::kit::prelude::*;
use crate::theme;
use crate::{actions, state, t};
use glint_model::store::{Accent, Backdrop, HiddenSettings, InterfaceSize, Settings, StatusCounts, StatusDates, Theme};

impl SettingsView {
    /// The theme and its colors, how large all of it is, and the language it speaks.
    pub(super) fn appearance(&self, s: &Settings, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let mica_missing = s.backdrop == Backdrop::Mica && !theme::backdrop_on(cx);
        let rows = vec![
            stacked_row(t!("Theme"), None, themes("theme", s.theme, cx), t),
            Self::flag(
                "mode-switch",
                t!("Theme switch in the title bar"),
                Some(t!(
                    "One press goes from light to dark and back, handy while you make a theme"
                )),
                s.title_bar.mode_switch,
                |s, v| s.title_bar.mode_switch = v,
                t,
            ),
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
                        t!("Mica needs Windows 11 22H2: the window stays solid here")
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
            setting_row(
                language::label(),
                None,
                vec![self.language.draw("settings-language")],
                t,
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

    /// What of the window can be hidden, whatever the theme.
    pub(super) fn hidden_parts(s: &Settings, t: &theme::Tokens) -> AnyElement {
        let rows = vec![
            Self::flag(
                "one-row",
                t!("Address and toolbar in one row"),
                Some(t!(
                    "The toolbar is beside the address, with icons only, and the rows are lower. In a window too narrow for both it is in its own place"
                )),
                s.title_bar.one_row,
                |s, v| s.title_bar.one_row = v,
                t,
            ),
            Self::flag(
                "hide-head",
                t!("Hide the folder header"),
                Some(t!(
                    "The folder's name and facts over its files, whatever the theme. The address bar has the name too"
                )),
                s.hides.head,
                |s, v| s.hides.head = v,
                t,
            ),
            Self::flag(
                "hide-column-heads",
                t!("Hide the column headers"),
                Some(t!(
                    "Over the list, and Sort by over the grid. The folder's right-click menu and the command palette sort it too"
                )),
                s.hides.column_heads,
                |s, v| s.hides.column_heads = v,
                t,
            ),
            Self::flag(
                "hide-toolbar",
                t!("Hide the toolbar"),
                Some(keyed(
                    "Its commands are in the right-click menus and the command palette ({0}) too. The basket still shows once something is in it",
                    &[&actions::CommandPalette],
                )),
                s.hides.toolbar,
                |s, v| s.hides.toolbar = v,
                t,
            ),
            Self::flag(
                "hide-times",
                t!("Hide the loading times"),
                Some(t!(
                    "How long folders, thumbnails and searches took, at the end of the status bar. The folder's details, which open with a click there, still show them"
                )),
                s.status.hide_times,
                |s, v| s.status.hide_times = v,
                t,
            ),
            Self::flag(
                "hide-status-buttons",
                t!("Hide the buttons in the status bar"),
                // For translators: X-Ray is the word on that button.
                Some(t!("X-Ray for one selected file. The right-click menu has it too")),
                s.status.hide_buttons,
                |s, v| s.status.hide_buttons = v,
                t,
            ),
        ];
        widgets::section("hidden-parts", t!("More room for the files"), None, rows, t)
    }

    /// What the bar under the files says.
    pub(super) fn status_bar(s: &Settings, t: &theme::Tokens, cx: &App) -> AnyElement {
        let rows = vec![
            setting_row(
                t!("Dates of the selected item"),
                Some(t!(
                    "When it was created and modified, after its size. They are left out where there is no room for them"
                )),
                Self::status_dates(s.status.dates),
                t,
            ),
            Self::choice(
                named(
                    "status-counts",
                    // For translators: how the bar under the files says how many there are: in words, or as "12 / 56 / 1".
                    t!("Item counts"),
                    Some(t!(
                        "As numbers they are the selected, all and the hidden items. Point at them for the words"
                    )),
                ),
                &s.status.counts,
                vec![
                    (StatusCounts::Words, t!("In words")),
                    (StatusCounts::Numbers, "12 / 56 / 1".into()),
                ],
                |s, v| s.status.counts = v,
                t,
                cx,
            ),
            Self::flag(
                "status-views",
                t!("List and grid buttons"),
                Some(t!(
                    "At the end of the status bar, where they stay while the toolbar is hidden"
                )),
                s.status.view_buttons,
                |s, v| s.status.view_buttons = v,
                t,
            ),
            Self::choice(
                named(
                    "notices",
                    // For translators: where Glint says what it did or what went wrong, such as "Moved 3 items", with Undo.
                    t!("Where notices appear"),
                    Some(t!(
                        "In the status bar they cover no files. Where it has no room for one, it is over the files as well"
                    )),
                ),
                &s.status.notices,
                vec![(false, t!("Over the files")), (true, t!("In the status bar"))],
                |s, v| s.status.notices = v,
                t,
                cx,
            ),
        ];
        widgets::section("status-bar", t!("Status bar"), None, rows, t)
    }

    /// The dates that the bar can say, each on or off.
    fn status_dates(dates: StatusDates) -> Vec<AnyElement> {
        let date = |slot: &str, name: SharedString, is_said: bool, says: fn(&mut StatusDates) -> &mut bool| {
            let sign = if is_said { IconName::Check } else { IconName::Plus };
            widgets::button(slot, name, Some(sign))
                .selected(is_said)
                .toggled(is_said)
                .on_click(move |_, _, cx| state::update(cx, |s| *says(&mut s.status.dates) = !is_said))
                .into_any_element()
        };
        vec![
            date("status-created", t!("Date created"), dates.created, |dates| {
                &mut dates.created
            }),
            date("status-modified", t!("Date modified"), dates.modified, |dates| {
                &mut dates.modified
            }),
        ]
    }
}

/// The switch that hides what the section `slot` is about, while it is on: there is nothing to choose about it then.
pub(super) fn hidden_by(slot: &str, hides: HiddenSettings) -> Option<SharedString> {
    match slot {
        "folder-header" if hides.head => Some(t!("Hide the folder header")),
        "toolbar" if hides.toolbar => Some(t!("Hide the toolbar")),
        _ => None,
    }
}

/// The same for the setting called `name`, which has no row while what it is about is hidden.
pub(super) fn hiding(name: &str, hides: HiddenSettings) -> Option<SharedString> {
    let has_it = |section: &&&Section| section.knobs.iter().any(|knob| knob.name() == name);
    hidden_by(Section::ALL.iter().find(has_it)?.slot, hides)
}

/// The three themes, each a picture of Glint's window in it with its name under it.
pub(crate) fn themes(slot: &str, chosen: Theme, cx: &mut App) -> AnyElement {
    let t = theme::tokens(cx).clone();
    let (light, dark) = (theme::dress_in(false, cx), theme::dress_in(true, cx));
    let style = state::settings(cx).style.clone();
    let mut small = |dress: &theme::Dress| picture::window(dress, &style, 1., cx);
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
        .children(options.into_iter().enumerate().map(move |(i, (option, label))| {
            let is_chosen = option == chosen;
            let picture = match option {
                Theme::Light => small(&light),
                Theme::Dark => small(&dark),
                // One half of it in each.
                Theme::System => small(&light).child(
                    div()
                        .absolute()
                        .top_0()
                        .right_0()
                        .h_full()
                        .w(relative(0.5))
                        .overflow_hidden()
                        .child(small(&dark).absolute().top_0().right_0()),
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
                .on_click(move |_, _, cx| keep::choose_mode(option, cx))
        }))
        .into_any_element()
}
