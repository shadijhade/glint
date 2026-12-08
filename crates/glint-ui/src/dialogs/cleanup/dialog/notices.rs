//! What stands in the results' place: loading, stopped, failed, and nothing found.

use super::CleanupDialog;
use super::frame::Snap;
use crate::dialogs::cleanup::model::Cleanup;
use crate::dialogs::cleanup::rules::Ready;
use crate::kit::prelude::*;
use crate::{t, theme};
use glint_model::format::{format_duration, plural};

impl CleanupDialog {
    /// The notice while the scan runs, with a button that stops it.
    pub(super) fn loading_notice(
        folder: &str,
        shown_folder: &SharedString,
        t: &theme::Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        Self::notice(
            "cleanup-loading",
            Role::Status,
            t!("Looking below “{folder}”…", folder = folder),
        )
        .text_color(t.muted_foreground)
        .child(Spinner::new())
        .child(t!("Looking below “{folder}”…", folder = shown_folder))
        .child(
            Button::new("cleanup-stop")
                .outline()
                .small()
                .icon(IconName::Square)
                .label(t!("Stop"))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.park_focus(window, cx);
                    this.model.read(cx).stop();
                })),
        )
        .into_any_element()
    }

    /// The notice for a scan that was stopped, with a button that starts it again.
    pub(super) fn stopped_notice(t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        Self::notice("cleanup-stopped", Role::Status, t!("Stopped before it finished"))
            .text_color(t.muted_foreground)
            .child(
                div()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(t.foreground)
                    .child(t!("Stopped before it finished")),
            )
            .child(
                Button::new("cleanup-look-again")
                    .outline()
                    .small()
                    .icon(IconName::RotateCw)
                    .label(t!("Look again"))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.park_focus(window, cx);
                        this.model.update(cx, Cleanup::refresh);
                    })),
            )
            .into_any_element()
    }

    /// The notice for a scan that failed.
    pub(super) fn failed_notice(
        folder: &str,
        shown_folder: &SharedString,
        reason: &str,
        t: &theme::Tokens,
    ) -> AnyElement {
        Self::notice(
            "cleanup-error",
            Role::Alert,
            t!(
                "Couldn't look below “{folder}”: {reason}",
                folder = folder,
                reason = reason
            ),
        )
        .child(icon(IconName::TriangleAlert).size_6().text_color(t.destructive))
        .child(
            div()
                .font_weight(FontWeight::MEDIUM)
                .text_color(t.foreground)
                .child(t!("Couldn't look below “{folder}”", folder = shown_folder)),
        )
        .child(
            div()
                .max_w(rems(28.))
                .text_size(theme::size::XS)
                .text_color(t.muted_foreground)
                .child(reason.to_string()),
        )
        .into_any_element()
    }

    /// The notice for a scan that found nothing, with how long it took and how many files were left out.
    pub(super) fn nothing_found_notice(ready: &Ready, snap: &Snap, t: &theme::Tokens) -> AnyElement {
        let what = snap.kind.nothing_found(snap.options);
        let time = format_duration(ready.scan.elapsed);
        let held = ready.scan.held;
        let detail = if held > 0 {
            t!(
                "Looked through in {time}; {files} a program has open {was} left out.",
                time = time,
                files = plural(held, "file"),
                was = if held == 1 { t!("was") } else { t!("were") }
            )
        } else {
            t!("Looked through in {time}.", time = time)
        };
        Self::notice("cleanup-nothing", Role::Status, what.clone())
            .text_color(t.muted_foreground)
            .child(icon(IconName::CircleCheck).size_8().text_color(t.success))
            .child(
                div()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(t.foreground)
                    .child(what),
            )
            .child(div().max_w(rems(24.)).text_size(theme::size::XS).child(detail))
            .into_any_element()
    }
}
