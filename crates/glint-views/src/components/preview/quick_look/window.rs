//! Quick Look in a window of its own, for whoever has it so (`settings.quick_look.own_window`). It can be past the main
//! window's edges and on another monitor, and is as large as the person makes it, whatever is in it: a window that took the
//! shape of each picture would jump about under the arrow keys.
//!
//! The main window owns it. It stays above that one, is minimized with it and goes with it. It opens where it was last, also
//! after a restart ([`FILE`]), and the first time over the middle of the main window. Win32 calls that send messages never
//! run inside a GPUI callback (docs/architecture/ui.md): they are posted with [`core_bridge::post_to_ui`].

use super::QuickLook;
use crate::components::operations::window::{options, over_the_middle};
use crate::frame::Frame;
use crate::kit::DialogView;
use crate::kit::prelude::*;
use crate::platform::launch::bring_forward;
use crate::platform::window_state::{self, Placement};
use crate::{core_bridge, interface_size, t};
use glint_core::fsx::{Unreported, unreported};
use glint_model::entries::FileEntry;
use glint_win::window::{Hwnd, Show};
use std::path::PathBuf;

/// How large it opens the first time, and the least it can be made, in logical pixels.
const SIZE: (f32, f32) = (1080., 760.);
const LEAST: (f32, f32) = (400., 280.);

/// Where its place is kept, in Glint's local data folder.
const FILE: &str = "quick-look.json";

struct Made {
    handle: AnyWindowHandle,
    view: WeakEntity<QuickLook>,
    /// Only a test's has none.
    hwnd: Option<Hwnd>,
}

/// The window, while it is open.
#[derive(Default)]
struct OwnWindow(Option<Made>);

impl Global for OwnWindow {}

/// Opens it on `entry`. Answers false where it can't be made.
pub(super) fn open(entry: &FileEntry, cx: &mut App) -> bool {
    let made = match make(entry, cx) {
        Ok(made) => made,
        Err(error) => {
            glint_core::crash::note(format_args!("couldn't make a window for Quick Look: {error:#}"));
            return false;
        }
    };
    if let Some(hwnd) = made.hwnd {
        Frame::of(cx).give(hwnd);
        let main = core_bridge::main_window(cx).and_then(|main| Some(Hwnd::from_raw(main.hwnd().ok()?.0 as isize)));
        let file = file(cx);
        let kept = cx.background_spawn(async move { window_state::load(&file?) });
        cx.spawn(async move |_| {
            let kept = kept.await;
            core_bridge::post_to_ui(move || place(hwnd, main, kept));
        })
        .detach();
    }
    cx.default_global::<OwnWindow>().0 = Some(made);
    true
}

/// Makes the window, hidden, with the keyboard in it.
///
/// # Errors
///
/// When GPUI can't open it.
fn make(entry: &FileEntry, cx: &mut App) -> Result<Made> {
    let [whole, least] = [SIZE, LEAST].map(|(width, height)| size(px(width), px(height)));
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, whole, cx))),
        window_min_size: Some(least),
        is_resizable: true,
        ..options(title(entry), cx)
    };
    let (handle, view) = open_window(options, cx, |window, cx| {
        interface_size::apply(window, cx);
        cx.new(|cx| QuickLook::new(entry, true, window, cx))
    })?;
    let look = view.read(cx).look.clone();
    DialogView::set(&view, cx);
    DialogView::set(&look, cx);
    let hwnd = handle.update(cx, |_, window, cx| {
        look.update(cx, |look, cx| look.focus(window, cx));
        // Alt+F4 and the taskbar's Close.
        window.on_window_should_close(cx, |_, cx| {
            super::ended(cx);
            false
        });
        core_bridge::hwnd_of(window)
    })?;
    Ok(Made {
        handle,
        view: view.downgrade(),
        hwnd,
    })
}

/// What the window is called for `entry`.
pub(super) fn title(entry: &FileEntry) -> SharedString {
    t!("Quick Look: {name}", name = entry.name.clone())
}

/// Where the window's place is kept. None before the core runs.
fn file(cx: &App) -> Option<PathBuf> {
    let core = cx.try_global::<core_bridge::Core>()?;
    window_state::data_dir(&core.app).map(|folder| folder.join(FILE))
}

/// Shows the window where it was last, or the first time over the middle of the main one, and brings it to the front.
fn place(hwnd: Hwnd, main: Option<Hwnd>, kept: Option<Placement>) {
    // It was closed meanwhile.
    if !hwnd.is_window() {
        return;
    }
    let main = main.filter(|main| main.is_visible() && !main.is_minimized());
    let shows = window_state::put(hwnd, kept).unwrap_or_else(|| {
        let over = main.and_then(|main| main.rect().ok());
        let over = over.or_else(|| hwnd.monitor_work_area().ok());
        if let Some(place) = over.and_then(|over| over_the_middle(hwnd, SIZE, over)) {
            unreported(hwnd.move_to(place), Unreported::Cosmetic);
        }
        Show::AsItWas
    });
    hwnd.show(shows);
    hwnd.set_owner(main);
    bring_forward(hwnd);
}

/// Whether it is open.
pub(super) fn is_open(cx: &App) -> bool {
    let window = cx.try_global::<OwnWindow>();
    let made = window.and_then(|window| window.0.as_ref());
    made.is_some_and(|made| made.view.upgrade().is_some())
}

/// Brings it to the front.
pub(super) fn show(cx: &App) {
    let made = cx.try_global::<OwnWindow>().and_then(|window| window.0.as_ref());
    if let Some(hwnd) = made.and_then(|made| made.hwnd) {
        core_bridge::post_to_ui(move || bring_forward(hwnd));
    }
}

/// Closes it, also from within itself. Its place is kept.
pub(super) fn close(cx: &mut App) {
    let made = cx.try_global::<OwnWindow>().is_some_and(|window| window.0.is_some());
    let Some(made) = made.then(|| cx.global_mut::<OwnWindow>().0.take()).flatten() else {
        return;
    };
    if let Some(place) = made.hwnd.and_then(window_state::place_to_keep)
        && let Some(file) = file(cx)
    {
        cx.background_spawn(async move { window_state::store(&file, &place) })
            .detach();
    }
    // A window can't be taken away while it is being drawn or hears a key.
    cx.defer(move |cx| {
        made.handle.update(cx, |_, window, _| window.remove_window()).ok();
    });
}

/// Whether `handle` is this window, so a "last window closed" check can leave it out.
pub(super) fn is_one(cx: &App, handle: AnyWindowHandle) -> bool {
    let window = cx.try_global::<OwnWindow>();
    let made = window.and_then(|window| window.0.as_ref());
    made.is_some_and(|made| made.handle == handle)
}

/// The view in it, and its window.
#[cfg(test)]
pub(crate) fn current(cx: &App) -> Option<(Entity<QuickLook>, AnyWindowHandle)> {
    let made = cx.try_global::<OwnWindow>()?.0.as_ref()?;
    Some((made.view.upgrade()?, made.handle))
}
