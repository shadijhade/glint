//! What stands in the results' place: loading, stopped, failed, and nothing found.

use super::CleanupDialog;
use super::ROW;
use super::frame::Snap;
use crate::dialogs::cleanup::model::Cleanup;
use crate::dialogs::cleanup::rules::{Kind, Ready};
use crate::kit::prelude::*;
use crate::{i18n, t, theme};
use glint_core::cleanup::{Phase, Progress};
use glint_model::format::{format_duration, format_size, plural, plural_sentence};

impl CleanupDialog {
    /// The notice while the scan runs: the phase in words, what it has found so far, how long it has run, a bar
    /// (indeterminate, as no total is known), and a button that stops it. Until it has said anything, rows still
    /// to come are drawn under it. Once Stop is pressed it says it is stopping, with Stop out of use, until the
    /// cancelled answer comes.
    pub(super) fn loading_notice(
        folder: &str,
        shown_folder: &SharedString,
        progress: Option<Progress>,
        elapsed_ms: Option<f64>,
        stopping: bool,
        t: &theme::Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let phase = if stopping {
            t!("Stopping…")
        } else {
            phase_words(progress.map(|update| update.phase), shown_folder)
        };
        let label = if stopping {
            t!("Stopping…")
        } else {
            phase_words(progress.map(|update| update.phase), folder)
        };
        // Nothing said yet: the results are drawn as rows still coming.
        let waiting = progress.is_none() && !stopping;
        let mut facts: Vec<AnyElement> = Vec::new();
        if !stopping {
            if let Some(counts) = counts_words(progress) {
                facts.push(
                    div()
                        .id("cleanup-progress-facts")
                        .aria_label(counts.clone())
                        .test_support()
                        .child(crate::kit::rtl_line(counts))
                        .into_any_element(),
                );
            }
            if let Some(time) = elapsed_ms.map(format_duration) {
                let time = SharedString::from(time);
                facts.push(
                    div()
                        .id("cleanup-progress-time")
                        .aria_label(time.clone())
                        .test_support()
                        .child(crate::kit::ltr_unit(time))
                        .into_any_element(),
                );
            }
        }
        let bar = (!stopping).then(|| {
            div()
                .id("cleanup-progress")
                .role(Role::ProgressIndicator)
                // Named for what it is, not for the phase: the notice above says the phase.
                .aria_label(t!("Loading…"))
                .test_support()
                .w(rems(20.))
                .rounded_full()
                .overflow_hidden()
                .child(loading_sweep("cleanup-progress-sweep", cx))
                .into_any_element()
        });
        Self::notice("cleanup-loading", Role::Status, label)
            .text_color(t.muted_foreground)
            .when(waiting, |notice| notice.h_full().py(space(3.)))
            .child(Spinner::new())
            .child(
                div()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(t.foreground)
                    .child(phase),
            )
            .children(bar)
            .when(!facts.is_empty(), |notice| {
                notice.child(
                    row_start()
                        .gap(space(1.))
                        .children(crate::kit::set_apart(facts, i18n::Separator::Dot)),
                )
            })
            .child(
                Button::new("cleanup-stop")
                    .outline()
                    .small()
                    .icon(IconName::Square)
                    .label(t!("Stop"))
                    .loading(stopping)
                    .disabled(stopping)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.park_focus(window, cx);
                        this.model.update(cx, Cleanup::stop);
                    })),
            )
            .when(waiting, |notice| notice.child(skeleton_rows(t)))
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

    /// The notice for a search that matches nothing, with a button that clears it.
    pub(super) fn nothing_matches_notice(snap: &Snap, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        Self::notice("cleanup-no-matches", Role::Status, t!("Nothing matches"))
            .text_color(t.muted_foreground)
            .child(icon(IconName::SearchX).size_8())
            .child(
                div()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(t.foreground)
                    .child(t!("Nothing matches")),
            )
            .child(
                div()
                    .max_w(rems(24.))
                    .text_size(theme::size::XS)
                    .child(t!("No file or folder has “{query}” in its path.", query = snap.query)),
            )
            .child(
                Button::new("cleanup-clear-search")
                    .outline()
                    .small()
                    .icon(IconName::X)
                    .label(t!("Clear search"))
                    .on_click(cx.listener(|this, _, window, cx| this.clear_query(window, cx))),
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

/// What the notice says a recycle did: what went, `for_good` where there is no Recycle Bin, and what it freed, and, when
/// Windows' own question was cancelled partway, how many stayed (still listed, still chosen).
pub(super) fn recycled_message(kind: Kind, count: usize, size: u64, stayed: usize, for_good: bool) -> SharedString {
    let what = kind.count(count);
    let recycled = match (size, for_good) {
        (0, true) => t!("Deleted {what} for good", what = what),
        (0, false) => t!("Recycled {what}", what = what),
        (_, true) => t!(
            "Deleted {what} for good · {size}",
            what = what,
            size = format_size(size)
        ),
        (_, false) => t!("Recycled {what} · {size}", what = what, size = format_size(size)),
    };
    if stayed == 0 {
        return recycled;
    }
    let stayed = plural_sentence(stayed, "{n} stayed; still chosen", "{n} stayed; still chosen", &[]);
    i18n::join(&[recycled.to_string(), stayed], i18n::Separator::Dot).into()
}

/// The rows standing in for the results before the scan has anything to show: quiet lines shaped like the list's
/// (a mark, a path), so the dialog reads as filling rather than empty. They take what room is left and are cut
/// there, never pushing the notice out.
fn skeleton_rows(t: &theme::Tokens) -> impl IntoElement {
    // Each row's path is a different share of the width, as paths are of different lengths.
    const SHARES: [f32; 4] = [0.5, 0.3, 0.42, 0.24];
    col()
        .id("cleanup-skeleton")
        .test_support()
        .flex_1()
        .min_h_0()
        .overflow_hidden()
        .w_full()
        .gap(space(1.))
        .children(SHARES.iter().enumerate().map(|(ix, share)| {
            row_start()
                .id(("cleanup-skeleton-row", ix))
                .h(ROW)
                .px(space(3.))
                .gap(space(2.))
                .items_center()
                .border_b_1()
                .border_color(t.border)
                .child(
                    div()
                        .flex_none()
                        .size(rems(0.875))
                        .rounded(theme::size::RADIUS_SM)
                        .bg(t.muted),
                )
                .child(
                    div()
                        .h(rems(0.625))
                        .w(relative(*share))
                        .rounded(theme::size::RADIUS_SM)
                        .bg(t.muted),
                )
        }))
}

/// What a scan at `phase` is doing, in the interface's words: looking for what is below `folder`, measuring what
/// it found, or finishing.
fn phase_words(phase: Option<Phase>, folder: &str) -> SharedString {
    match phase {
        Some(Phase::Sizing) => t!("Measuring sizes…"),
        Some(Phase::Done) => t!("Finishing…"),
        None | Some(Phase::Searching) => t!("Looking below “{folder}”…", folder = folder),
    }
}

/// What a running scan has found so far, as one line: "2 folders · 3 files · 1.2 GB" (None until it has found
/// anything). A kind reports what it looks for: files for big files, folders for junk.
fn counts_words(progress: Option<Progress>) -> Option<SharedString> {
    let progress = progress?;
    let mut parts: Vec<String> = Vec::new();
    if progress.folders > 0 {
        parts.push(plural(progress.folders, "folder"));
    }
    if progress.files > 0 {
        parts.push(plural(progress.files, "file"));
    }
    if progress.bytes > 0 {
        parts.push(format_size(progress.bytes));
    }
    (!parts.is_empty()).then(|| i18n::join(&parts, i18n::Separator::Dot).into())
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
    use super::{counts_words, looked_through, phase_words, recycled_message};
    use crate::dialogs::cleanup::rules::Kind;
    use crate::kit::prelude::*;
    use crate::testing;
    use glint_core::cleanup::{Phase, Progress};
    use glint_model::format::{format_size, plural_sentence};
    use glint_model::i18n::{Language, speaking};

    /// What a scan says as it goes: the phase in words, and what it found so far.
    #[test]
    fn a_running_scan_is_worded_by_its_phase_and_counts() {
        let _guard = testing::lock();
        let folder = SharedString::from("Repos");
        assert_eq!(phase_words(Some(Phase::Searching), &folder), "Looking below “Repos”…");
        assert_eq!(phase_words(Some(Phase::Sizing), &folder), "Measuring sizes…");
        assert_eq!(phase_words(Some(Phase::Done), &folder), "Finishing…");
        // Nothing said yet: it is still looking.
        assert_eq!(phase_words(None, &folder), "Looking below “Repos”…");
        // Only what there is of each: a kind reports files or folders.
        let both = Progress {
            phase: Phase::Sizing,
            files: 3,
            folders: 2,
            bytes: 5 * 1024 * 1024,
        };
        assert_eq!(
            counts_words(Some(both)).as_deref(),
            Some(format!("2 folders · 3 files · {}", format_size(5 * 1024 * 1024)).as_str())
        );
        let folders_only = Progress {
            files: 0,
            bytes: 0,
            ..both
        };
        assert_eq!(counts_words(Some(folders_only)).as_deref(), Some("2 folders"));
        let nothing = Progress {
            files: 0,
            folders: 0,
            bytes: 0,
            ..both
        };
        assert_eq!(counts_words(Some(nothing)), None);
        assert_eq!(counts_words(None), None);
    }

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

    /// The recycle notice says what went and what it freed, and adds what stayed only when something did.
    #[test]
    fn a_recycle_notice_says_what_stayed_only_when_something_did() {
        let _guard = testing::lock();
        let size = 2 * 1024 * 1024 * 1024;
        let all = recycled_message(Kind::Junk, 3, size, 0, false);
        assert_eq!(all, format!("Recycled 3 folders · {}", format_size(size)));
        let some = recycled_message(Kind::Junk, 2, size, 1, false);
        assert_eq!(
            some,
            format!(
                "Recycled 2 folders · {} · {}",
                format_size(size),
                plural_sentence(1, "{n} stayed; still chosen", "{n} stayed; still chosen", &[])
            )
        );
        // Nothing took up no space: no size is said.
        assert_eq!(
            recycled_message(Kind::Empty, 2, 0, 0, false),
            "Recycled 2 empty folders"
        );
        assert_eq!(
            recycled_message(Kind::Empty, 2, 0, 0, true),
            "Deleted 2 empty folders for good"
        );
    }
}
