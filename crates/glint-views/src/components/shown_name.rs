//! A file's name as the lists have it: without its extension, where Settings say so. What shows one file alone has the whole
//! name: the preview, the tooltips and the box that renames it.

use crate::state::{self, UiState};
use glint_model::entries::FileEntry;
use glint_model::shown_name::without_extension;
use gpui_kit::{App, Global};
use std::collections::HashSet;

/// What finds the extensions that Windows has a type for.
type Reader = fn() -> HashSet<String>;

/// The extensions that Windows has a type for. None of them until they were read.
#[derive(Default)]
struct OfWindows(HashSet<String>);

impl Global for OfWindows {}

/// Has the names go by what Windows knows of file types too, which is read once extensions are hidden. Called once, at
/// start-up, after the settings are there.
pub fn init(cx: &mut App) {
    init_with(glint_win::shell::associations::extensions, cx);
}

pub(crate) fn init_with(read: Reader, cx: &mut App) {
    let look = move |cx: &mut App| {
        if cx.has_global::<OfWindows>() || !state::settings(cx).naming.hides_extensions {
            return;
        }
        cx.set_global(OfWindows::default());
        let found = cx.background_executor().spawn(async move { read() });
        cx.spawn(async move |cx| {
            let found = found.await;
            cx.update(|cx| {
                cx.set_global(OfWindows(found));
                cx.refresh_windows();
            });
        })
        .detach();
    };
    look(cx);
    cx.observe_global::<UiState>(look).detach();
}

/// The name of `entry` as a list has it.
pub(crate) fn shown_name<'a>(entry: &'a FileEntry, cx: &App) -> &'a str {
    if !state::settings(cx).naming.hides_extensions {
        return &entry.name;
    }
    let of_windows = cx.try_global::<OfWindows>();
    without_extension(entry, |extension| {
        of_windows.is_some_and(|known| known.0.contains(extension))
    })
}
