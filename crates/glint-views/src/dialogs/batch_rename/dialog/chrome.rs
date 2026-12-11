//! The dialog's frame: the mode switch, the header, the footer and the status line, and the line that says the
//! items' marks couldn't be read.

use super::BatchRenameDialog;
use crate::dialogs::batch_rename::engine::Simulation;
use crate::dialogs::batch_rename::model::{Applied, RenameMode, undo_batch};
use crate::explorer::UndoId;
use crate::kit::prelude::*;
use crate::{notices, t, theme};
use glint_model::format::{format_count, plural, plural_sentence};

impl BatchRenameDialog {
    /// The mode switch.
    fn mode_switch(mode: RenameMode, t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        row_start()
            .id("batch-rename-mode")
            .role(Role::RadioGroup)
            .aria_label(t!("Rename mode"))
            .test_support()
            .gap(space(1.))
            .p(space(0.5))
            .rounded(theme::size::RADIUS_SM)
            .bg(t.muted.opacity(0.5))
            .child(
                Button::new("batch-rename-mode-rules")
                    .ghost()
                    .xsmall()
                    .selected(mode == RenameMode::Rules)
                    .toggled(mode == RenameMode::Rules)
                    .label(t!("Rules"))
                    .on_click(cx.listener(|this, _, window, cx| this.switch_mode(RenameMode::Rules, window, cx))),
            )
            .child(
                Button::new("batch-rename-mode-example")
                    .ghost()
                    .xsmall()
                    .icon(IconName::Sparkles)
                    .selected(mode == RenameMode::ByExample)
                    .toggled(mode == RenameMode::ByExample)
                    .label(t!("By example"))
                    .on_click(cx.listener(|this, _, window, cx| this.switch_mode(RenameMode::ByExample, window, cx))),
            )
    }

    /// The mode switch, the last batch's Undo and Reset.
    pub(super) fn header(
        mode: RenameMode,
        last: Option<(Applied, UndoId)>,
        running: bool,
        t: &theme::Tokens,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let mode_switch = Self::mode_switch(mode, t, cx);
        row_start()
            .gap(space(3.))
            .items_center()
            .child(mode_switch)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(theme::size::XS)
                    .text_color(t.muted_foreground)
                    .child(t!("Every item is renamed, or none is, and Undo puts the names back")),
            )
            .children(last.map(|(applied, step)| {
                let what = applied.what();
                Button::new("batch-rename-undo-last")
                    .outline()
                    .small()
                    .icon(IconName::RotateCcw)
                    .label(t!("Undo last batch"))
                    .tooltip(notices::undo::command(&applied.undo_what()))
                    .accessibility_label(t!("Undo last batch: {what}", what = what))
                    .disabled(running)
                    .on_click(move |_, window, cx| {
                        window.close_dialog(cx);
                        undo_batch(step, cx);
                    })
            }))
            .child(
                Button::new("batch-rename-reset")
                    .ghost()
                    .small()
                    .label(t!("Reset"))
                    .disabled(running)
                    .on_click(cx.listener(|this, _, window, cx| this.reset(window, cx))),
            )
    }

    /// The line under the preview when the items' labels and tags couldn't be read, and why.
    pub(super) fn marks_failed(reason: &str, t: &theme::Tokens) -> impl IntoElement + use<> {
        let said = t!(
            "Couldn't read the items' labels and tags, so the names leave them out: {reason}",
            reason = reason
        );
        div()
            .id("batch-rename-marks-failed")
            .role(Role::Alert)
            .aria_label(said.clone())
            .test_support()
            .text_size(theme::size::XS)
            .text_color(t.destructive)
            .child(said)
    }

    /// The status line, Cancel and the Rename button, which renames `changed` items.
    pub(super) fn footer(
        status: AnyElement,
        changed: usize,
        running: bool,
        can_apply: bool,
        t: &theme::Tokens,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        row_start()
            .gap(space(3.))
            .items_center()
            .justify_between()
            .pt(space(2.5))
            .border_t_1()
            .border_color(t.border)
            .text_size(theme::size::XS)
            .child(div().flex_1().min_w_0().child(status))
            .child(
                align_row(2.)
                    .child(
                        Button::new("batch-rename-cancel")
                            .outline()
                            .small()
                            .label(t!("Cancel"))
                            .disabled(running)
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    )
                    .child(
                        Button::new("batch-rename-apply")
                            .primary()
                            .small()
                            .icon(IconName::Sparkles)
                            .label(t!("Rename {what}", what = plural(changed, "item")))
                            .loading(running)
                            .disabled(!can_apply)
                            .on_click(cx.listener(|this, _, window, cx| this.apply(window, cx))),
                    ),
            )
    }

    /// The line at the bottom left: what is wrong, what Rename waits for, or what will happen. `reading` is whether
    /// Rename waits for the files' details.
    pub(super) fn status_line(
        mode: RenameMode,
        sim: &Simulation,
        total: usize,
        reading: bool,
        t: &theme::Tokens,
    ) -> impl IntoElement + use<> {
        let line = align_row(1.5)
            .id("batch-rename-status")
            .role(Role::Status)
            .test_support();
        let wrong = if sim.conflict_count > 0 {
            Some(t!(
                "{what} detected — resolve before renaming",
                what = plural(sim.conflict_count, "conflict")
            ))
        } else if sim.regex_error.is_some() {
            Some(t!("The find pattern isn't valid — fix it before renaming"))
        } else {
            None
        };
        if let Some(text) = wrong {
            line.aria_label(text.clone())
                .font_weight(FontWeight::MEDIUM)
                .text_color(t.destructive)
                .child(icon(IconName::TriangleAlert).size_3p5().flex_none())
                .child(div().min_w_0().child(text))
        } else if reading {
            let text = t!("Reading the files' details…");
            line.aria_label(text.clone())
                .text_color(t.muted_foreground)
                .child(div().min_w_0().child(text))
        } else if sim.changed_count > 0 {
            let text = ready_line(sim.changed_count, total);
            line.aria_label(text.clone())
                .font_weight(FontWeight::MEDIUM)
                .text_color(t.success)
                .child(icon(IconName::CircleCheck).size_3p5().flex_none())
                .child(div().min_w_0().child(text))
        } else {
            let text = match mode {
                RenameMode::Rules => t!("Modify Find/Replace, Pattern, or Case above to preview changes"),
                RenameMode::ByExample => t!("Edit an example name above to infer the rename pattern automatically"),
            };
            line.aria_label(text.clone())
                .text_color(t.muted_foreground)
                .child(div().min_w_0().child(text))
        }
    }
}

/// The status line once every change can be made: how many of the items will be renamed.
pub(in super::super) fn ready_line(changed: usize, total: usize) -> SharedString {
    plural_sentence(
        total,
        "Ready to rename {changed} of {n} item: all of them, or none if one can't be",
        "Ready to rename {changed} of {n} items: all of them, or none if one can't be",
        &[("changed", &format_count(changed))],
    )
    .into()
}
