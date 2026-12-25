//! Settings → Clean up: what the Clean up dialog asks before, whether it gets the other kinds ready, the size
//! Big files starts at, and the folders and names it never looks in.
//!
//! The dialog keeps these in `Settings::cleanup` (`crates/glint-model/src/store/settings.rs`): it reads them when it
//! opens, and writes the ignored paths and the Big files size as they change there.

use super::SettingsView;
use super::widgets::{self, named, setting_row};
use crate::kit::prelude::*;
use crate::{state, t, theme};
use glint_model::format::{format_count, format_size};
use glint_model::store::Settings;

/// The name of the button that empties the list of folders to keep.
pub(super) const REMOVE_ALL: &str = "cleanup-keep-remove-all";

/// Big files' sizes to pick from: the same five the Clean up dialog offers (100 MB to 10 GB). The dialog's list is
/// private to it (`dialogs/cleanup/rules.rs`), so it is kept here too: change both together.
const SIZES: [u64; 5] = [
    100 * 1024 * 1024,
    500 * 1024 * 1024,
    1024 * 1024 * 1024,
    4096 * 1024 * 1024,
    10240 * 1024 * 1024,
];

/// The size the dialog uses when none is set (1 GB, its middle choice): shown as chosen until one is picked.
const DEFAULT_SIZE: u64 = SIZES[2];

impl SettingsView {
    /// The Clean up page: two switches, the Big files size, and the ignored paths.
    pub(super) fn cleanup(&self, s: &Settings, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let keep = &s.cleanup.keep;
        let remove_all = self.remove_all(REMOVE_ALL, keep.is_empty(), |s| &mut s.cleanup.keep, cx);
        let mut rows = vec![
            Self::flag(
                "cleanup-confirm",
                t!("Ask before moving to the Recycle Bin"),
                Some(t!(
                    "Clean up asks, with how many and how much, before what is chosen goes to the Recycle Bin"
                )),
                s.cleanup.confirm_before_recycle,
                |s, on| s.cleanup.confirm_before_recycle = on,
                t,
            ),
            Self::flag(
                "cleanup-prefetch",
                t!("Look at the other kinds ahead"),
                Some(t!(
                    "Gets what the other kinds found ready in the background, so switching between them is quick"
                )),
                s.cleanup.prefetch,
                |s, on| s.cleanup.prefetch = on,
                t,
            ),
            Self::choice(
                named(
                    "cleanup-big-at-least",
                    t!("At least"),
                    Some(t!("Big files: the smallest size listed")),
                ),
                &Some(s.cleanup.big_at_least.unwrap_or(DEFAULT_SIZE)),
                SIZES
                    .iter()
                    .map(|&size| (Some(size), SharedString::from(format_size(size))))
                    .collect(),
                |s, size| {
                    if let Some(size) = size {
                        s.cleanup.big_at_least = Some(size);
                    }
                },
                t,
                cx,
            ),
        ];
        rows.extend(keep_rows(keep, remove_all, t));
        widgets::section("cleanup", t!("Clean up"), None, rows, t)
    }
}

/// The folders and names Clean up leaves out: how many there are, or a line saying nothing is when there are none, with the
/// button that takes all of them out or puts them back at its end, and one row each with a cross.
fn keep_rows(keep: &[String], remove_all: Option<AnyElement>, t: &theme::Tokens) -> Vec<AnyElement> {
    let words = if keep.is_empty() {
        let empty = t!("Nothing is ignored: Clean up looks at everything below the folder.");
        div()
            .id("settings-cleanup-nothing-ignored")
            .role(Role::Status)
            .aria_label(empty.clone())
            .test_support()
            .px(space(4.))
            .py(space(3.))
            .text_size(theme::size::XS)
            .text_start()
            .text_color(t.muted_foreground)
            .child(empty)
            .into_any_element()
    } else {
        setting_row(
            t!("Ignored ({n})", n = format_count(keep.len())),
            Some(t!("Clean up never looks in these, nor in what is below them")),
            Vec::new(),
            t,
        )
    };
    // The button isn't in what changes with it, so the keyboard stays on it.
    let head = row_start()
        .id("settings-cleanup-ignored")
        .child(div().flex_1().min_w_0().child(words))
        .children(remove_all.map(|button| div().flex_none().pe(4.).child(button)));
    let rows = keep.iter().enumerate().map(|(i, kept)| kept_row(i, kept, t));
    std::iter::once(head.into_any_element()).chain(rows).collect()
}

/// One ignored folder or name, with the cross that stops ignoring it.
fn kept_row(i: usize, kept: &str, t: &theme::Tokens) -> AnyElement {
    let shown = SharedString::from(kept.to_owned());
    let spoken = kept.to_owned();
    let removed = kept.to_owned();
    row_start()
        .id(widgets::id(&["settings-cleanup-keep", &i.to_string()]))
        .role(Role::ListItem)
        .aria_label(shown.clone())
        .test_support()
        .gap(space(2.))
        .px(space(4.))
        .py(space(1.5))
        .text_size(theme::size::SM)
        .child(
            icon(IconName::EyeOff)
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
                .child(isolate(shown.clone())),
        )
        .child(
            Button::new(widgets::id(&["settings-cleanup-keep-remove", &i.to_string()]))
                .ghost()
                .small()
                .icon(IconName::X)
                .tooltip(t!("Show it again"))
                .accessibility_label(t!("Stop ignoring {path}", path = spoken))
                .on_click(move |_, _, cx| {
                    let removed = removed.clone();
                    state::update(cx, |s| s.cleanup.keep.retain(|kept| kept != &removed));
                }),
        )
        .into_any_element()
}
