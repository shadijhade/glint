//! Settings → Windows: Glint in place of the windows that Windows shows for other programs. Those are their Open, Save As
//! and folder dialogs, with the programs that keep Windows' own, and the windows for their copies, moves and deletes.

use super::SettingsView;
use super::widgets::{self, setting_row};
use crate::kit::prelude::*;
use crate::{state, t, theme};
use glint_model::store::Settings;

impl SettingsView {
    /// The switch, then the programs left to Windows' dialogs, each with a button that gives it Glint again.
    pub(super) fn file_dialogs(s: &Settings, t: &theme::Tokens) -> AnyElement {
        let mut rows = vec![Self::flag(
            "file-dialogs",
            t!("Use Glint in Open and Save dialogs"),
            Some(t!(
                "Other programs' Open, Save As and folder dialogs show Glint in their place while Glint is running. To have it at any time, turn on Keep running in the tray and Start with Windows. Programs that run as administrator keep Windows' dialogs."
            )),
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

    /// The switch for the progress of other programs' operations and what Windows asks about them.
    pub(super) fn others_operations(s: &Settings, t: &theme::Tokens) -> AnyElement {
        let row = Self::flag(
            "others-progress",
            t!("Use Glint for other programs' copies and deletes"),
            Some(t!(
                "While Glint is running, its window shows how far copies, moves and deletes of other programs are, File Explorer's too, and asks what to do when a name is taken or a file is in use. Glint also asks before they delete files for good. For any other question, such as when an administrator has to agree, Windows' window comes instead. Programs that run as administrator keep Windows' windows."
            )),
            s.transfers.others_progress,
            |s, on| s.transfers.others_progress = on,
            t,
        );
        widgets::section("others-operations", t!("Copies and deletes"), None, vec![row], t)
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
            .child(widgets::path_line(program.to_owned().into()))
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
