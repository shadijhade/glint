//! The dialog's frame: the mode switch, the header, the footer and the status line, and the line that says the
//! items' marks couldn't be read.

use super::BatchRenameDialog;
use crate::components::segments::{Segment, segmented};
use crate::dialogs::batch_rename::engine::{Lines, Row, Simulation};
use crate::dialogs::batch_rename::model::{Applied, RenameMode, undo_batch};
use crate::dialogs::cancel_button;
use crate::explorer::UndoId;
use crate::kit::label_and_value;
use crate::kit::prelude::*;
use crate::{notices, t, theme};
use glint_model::format::{format_count, plural, plural_sentence};
use gpui_kit::accesskit::Live;

impl BatchRenameDialog {
    /// The mode switch, the last batch's Undo and Reset.
    pub(super) fn header(
        mode: RenameMode,
        last: Option<(Applied, UndoId)>,
        running: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let this = cx.weak_entity();
        let modes = segmented(
            "batch-rename-mode",
            t!("Rename mode"),
            &mode,
            vec![
                Segment::new(RenameMode::Rules, t!("Rules")),
                Segment::new(RenameMode::ByExample, t!("By example")),
                // For translators: a way to rename many files at once: their names are the lines of a text, which is edited or
                // pasted over.
                Segment::new(RenameMode::AsText, t!("As text")),
            ],
            move |mode, window, cx| {
                this.update(cx, |this, cx| this.switch_mode(mode, window, cx)).ok();
            },
            cx,
        );
        row_start()
            .gap(space(2.))
            .items_center()
            .child(modes)
            .child(div().flex_1())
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
            .tells(Role::Alert, said.clone())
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
                    .child(cancel_button("batch-rename-cancel").disabled(running))
                    .child(
                        Button::new("batch-rename-apply")
                            .primary()
                            .label(if changed == 0 {
                                t!("Rename")
                            } else {
                                t!("Rename {what}", what = plural(changed, "item"))
                            })
                            .loading(running)
                            .disabled(!can_apply)
                            .on_click(cx.listener(|this, _, window, cx| this.apply(window, cx))),
                    ),
            )
    }

    /// Beside the line that counts the conflicts: goes from one to the next.
    pub(super) fn next_conflict_button(cx: &mut Context<Self>) -> Button {
        let what = t!("Show the next conflict");
        Button::new("batch-rename-next-conflict")
            .ghost()
            .xsmall()
            .label(t!("Show"))
            .tooltip(what.clone())
            .accessibility_label(what)
            .on_click(cx.listener(|this, _, _, cx| this.next_conflict(cx)))
    }

    /// The line at the bottom left: what is wrong, what Rename waits for, or what will happen. `lines` is how the lines of
    /// the text go with the `total` items, as text. `reading` is whether Rename waits for the files' details. `shown` is the
    /// row whose conflict was shown last, which a screen reader is told.
    pub(super) fn status_line(
        mode: RenameMode,
        sim: &Simulation,
        total: usize,
        lines: Option<Lines>,
        reading: bool,
        shown: Option<&Row>,
        t: &theme::Tokens,
    ) -> impl IntoElement + use<> {
        let line = align_row(1.5)
            .id("batch-rename-status")
            .role(Role::Status)
            .test_support()
            .min_w_0();
        let wrong = if let Some(lines) = lines.filter(|lines| !lines.fit(total)) {
            // First, as most names are beside the wrong item then.
            Some(misfit_line(lines, total))
        } else if sim.conflict_count > 0 {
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
            let said = shown.map_or_else(|| text.clone(), |row| label_and_value(&text, &Self::row_words(row)));
            line.aria_label(said)
                .when(shown.is_some(), |line| line.aria_live(Live::Polite))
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
                RenameMode::Rules => t!("Change Find, Name or Case above to see the new names"),
                RenameMode::ByExample => t!("Edit an example name above to infer the rename pattern automatically"),
                RenameMode::AsText => t!("Edit the names above, or paste a list over them"),
            };
            line.aria_label(text.clone())
                .text_color(t.muted_foreground)
                .child(div().min_w_0().child(text))
        }
    }
}

/// The status line while the `lines` of the text don't go with the `total` items.
fn misfit_line(lines: Lines, total: usize) -> SharedString {
    match lines {
        Lines::Table(_) => t!("None of the old names is among these items"),
        Lines::InOrder(names) if names < total => plural_sentence(
            total - names,
            "{n} name is missing: each item needs a line of its own",
            "{n} names are missing: each item needs a line of its own",
            &[],
        )
        .into(),
        Lines::InOrder(names) => plural_sentence(
            names - total,
            "{n} name too many: there is one line for each item",
            "{n} names too many: there is one line for each item",
            &[],
        )
        .into(),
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
