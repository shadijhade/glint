//! Settings → Windows → Open and Save dialogs: Glint in place of other programs' Open, Save As and folder dialogs, and the
//! programs that keep Windows' own.

use super::SettingsView;
use super::widgets::{self, setting_row};
use crate::kit::prelude::*;
use crate::{state, t, theme};
use glint_model::store::Settings;

/// When Glint stands in for the dialogs, and what keeps it there. Nothing starts a portable copy with Windows.
pub(super) fn when_it_stands_in() -> SharedString {
    if glint_core::portable::is_portable() {
        t!(
            "Other programs' Open, Save As and folder dialogs show Glint in their place while Glint is running. To keep that when its window is closed, turn on Keep running in the tray. Programs that run as administrator keep Windows' dialogs."
        )
    } else {
        t!(
            "Other programs' Open, Save As and folder dialogs show Glint in their place while Glint is running. To have it at any time, turn on Keep running in the tray and Start with Windows. Programs that run as administrator keep Windows' dialogs."
        )
    }
}

impl SettingsView {
    /// The switch, then the programs left to Windows' dialogs, each with a button that gives it Glint again.
    pub(super) fn file_dialogs(s: &Settings, t: &theme::Tokens) -> AnyElement {
        let mut rows = vec![Self::flag(
            "file-dialogs",
            t!("Use Glint in Open and Save dialogs"),
            Some(when_it_stands_in()),
            s.file_dialogs.on,
            |s, on| s.file_dialogs.on = on,
            t,
        )];
        let left = &s.file_dialogs.left_to_windows;
        if !left.is_empty() {
            rows.push(
                setting_row(
                    t!("Programs that keep Windows' dialogs"),
                    Some(t!("Added with Always use Windows' dialog, in the dialog's More menu")),
                    Vec::new(),
                    t,
                )
                .into_any_element(),
            );
            rows.extend(
                left.iter()
                    .enumerate()
                    .map(|(i, program)| Self::left_program(i, program, t)),
            );
        }
        widgets::section("file-dialogs", t!("Open and Save dialogs"), None, rows, t)
    }

    /// A program that keeps Windows' dialogs, the `i`th one.
    fn left_program(i: usize, program: &str, t: &theme::Tokens) -> AnyElement {
        let given_back = program.to_owned();
        row_start()
            .id(widgets::id(&["settings-left-to-windows", &i.to_string()]))
            .role(Role::ListItem)
            .aria_label(SharedString::from(program.to_owned()))
            .test_support()
            .gap(space(2.))
            .px(space(4.))
            .py(space(1.5))
            .text_size(theme::size::SM)
            .child(
                icon(IconName::AppWindow)
                    .size_4()
                    .flex_none()
                    .text_color(t.muted_foreground),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_start()
                    .child(isolate(program.to_owned())),
            )
            .child(
                Button::new(widgets::id(&["settings-left-to-windows-remove", &i.to_string()]))
                    .ghost()
                    .small()
                    .icon(IconName::X)
                    .tooltip(t!("Use Glint's dialog again"))
                    .accessibility_label(t!("Use Glint's dialog in {program} again", program = program))
                    .on_click(move |_, _, cx| {
                        let given_back = given_back.clone();
                        state::update(cx, |s| {
                            s.file_dialogs.left_to_windows.retain(|left| *left != given_back);
                        });
                    }),
            )
            .into_any_element()
    }
}
