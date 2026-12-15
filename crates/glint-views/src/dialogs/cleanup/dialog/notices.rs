//! What stands in the results' place: loading, stopped, failed, and nothing found.

use super::CleanupDialog;
use super::frame::Snap;
use crate::dialogs::cleanup::model::Cleanup;
use crate::dialogs::cleanup::rules::Ready;
use crate::kit::prelude::*;
use crate::{t, theme};
use glint_model::format::{format_duration, plural_sentence};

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

    /// The notice for a scan that failed, with a button that tries again.
    pub(super) fn failed_notice(
        folder: &str,
        shown_folder: &SharedString,
        reason: &str,
        t: &theme::Tokens,
        cx: &mut Context<Self>,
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
        .child(
            Button::new("cleanup-retry")
                .outline()
                .small()
                .icon(IconName::RotateCw)
                .label(t!("Retry"))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.park_focus(window, cx);
                    this.model.update(cx, Cleanup::refresh);
                })),
        )
        .into_any_element()
    }

    /// The notice for a scan that found nothing, with how long it took and how many files were left out.
    pub(super) fn nothing_found_notice(ready: &Ready, snap: &Snap, t: &theme::Tokens) -> AnyElement {
        let what = snap.kind.nothing_found(snap.options);
        let time = format_duration(ready.scan.elapsed);
        let detail = looked_through(&time, ready.scan.held);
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

/// What a scan that found nothing says about its time and the files a program held open.
fn looked_through(time: &str, held: usize) -> SharedString {
    if held == 0 {
        return t!("Looked through in {time}.", time = time);
    }
    // One whole sentence per count form, the verb inside it: a translator words the clause around the count.
    plural_sentence(
        held,
        "Looked through in {time}; {n} file a program has open was left out.",
        "Looked through in {time}; {n} files a program has open were left out.",
        &[("time", time)],
    )
    .into()
}

#[cfg(test)]
mod tests {
    use super::looked_through;
    use glint_model::i18n::{Language, speaking};

    /// A sentence stays whole in the catalog: the pseudo-language brackets each text looked up, so a verb or a
    /// clause picked in code shows as a bracket inside the sentence's own.
    #[test]
    fn the_files_left_out_are_one_translated_sentence() {
        let one = speaking(Language::Pseudo, || looked_through("1.2 s", 1));
        let many = speaking(Language::Pseudo, || looked_through("1.2 s", 3));
        assert_eq!(one.matches('[').count(), 1, "{one}");
        // One whole sentence, the count inside it: no noun or verb looked up on its own.
        assert_eq!(many.matches('[').count(), 1, "{many}");
        assert!(!many.contains("[was") && !many.contains("[were"), "{many}");
    }
}
