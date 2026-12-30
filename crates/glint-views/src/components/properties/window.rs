//! The windows themselves, one for each item or selection that someone asked for: opened over the main window, each a little
//! further on than the last. Win32 calls that send messages never run inside a GPUI callback (docs/architecture/ui.md): they
//! are posted with [`core_bridge::post_to_ui`].

use super::{Basics, Known, Properties, rows};
use crate::components::operations::window::{options, over_the_middle};
use crate::frame::Frame;
use crate::kit::prelude::*;
use crate::platform::launch::bring_forward;
use crate::{core_bridge, interface_size, t};
use glint_core::fsx::{Unreported, unreported};
use glint_model::num::{nearest_f32, saturating_i32};
use glint_win::window::{Hwnd, Rect};
use std::path::PathBuf;

/// How large a window opens, and the least it can be made, in logical pixels.
const SIZE: (f32, f32) = (472., 624.);
const LEAST: (f32, f32) = (368., 320.);

/// How much further on than the last each window opens, in logical pixels, and how many go so before one opens where the
/// first did.
const STEP: f32 = 28.;
const STEPS: usize = 8;

struct Made {
    paths: Vec<PathBuf>,
    handle: AnyWindowHandle,
    view: WeakEntity<Properties>,
    /// Only a test's has none.
    hwnd: Option<Hwnd>,
}

/// The windows that are open. One that was closed is taken out when the next one opens.
#[derive(Default)]
struct Windows(Vec<Made>);

impl Global for Windows {}

/// Shows `basics` and what more is known of the items: in a window of their own, or in the one that has them already.
pub fn show(basics: Basics, cx: &mut App) {
    let paths = basics.paths();
    let open = &mut cx.default_global::<Windows>().0;
    open.retain(|made| made.view.upgrade().is_some());
    let nth = open.len() % STEPS;
    let there = open.iter().find(|made| made.paths == paths);
    if let Some((view, hwnd)) = there.and_then(|made| Some((made.view.upgrade()?, made.hwnd))) {
        view.update(cx, |view, cx| view.take(basics, true, cx));
        core_bridge::post_to_ui(move || hwnd.into_iter().for_each(bring_forward));
        return;
    }
    let made = match make(basics, paths, cx) {
        Ok(made) => made,
        Err(error) => {
            glint_core::crash::note(format_args!("couldn't make a window for properties: {error:#}"));
            return;
        }
    };
    if let Some(hwnd) = made.hwnd {
        Frame::of(cx).give(hwnd);
        let main = core_bridge::main_window(cx).and_then(|main| Some(Hwnd::from_raw(main.hwnd().ok()?.0 as isize)));
        core_bridge::post_to_ui(move || place(hwnd, main, nth));
    }
    cx.default_global::<Windows>().0.push(made);
}

/// Opens the window for `basics`, hidden, with the keyboard in it.
///
/// # Errors
///
/// When GPUI can't open it.
fn make(basics: Basics, paths: Vec<PathBuf>, cx: &mut App) -> Result<Made> {
    let known = Known {
        basics,
        ..Known::default()
    };
    // For translators: the title of a window with a file's properties, on the taskbar.
    let title = t!("Properties: {name}", name = rows::name(&known));
    let [whole, least] = [SIZE, LEAST].map(|(width, height)| size(px(width), px(height)));
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, whole, cx))),
        window_min_size: Some(least),
        is_resizable: true,
        ..options(title, cx)
    };
    let (handle, view) = open_window(options, cx, |window, cx| {
        interface_size::apply(window, cx);
        cx.new(|cx| Properties::new(known, window, cx))
    })?;
    let hwnd = handle.update(cx, |_, window, cx| {
        view.read(cx).focus.clone().focus(window, cx);
        core_bridge::hwnd_of(window)
    })?;
    let view = view.downgrade();
    Ok(Made {
        paths,
        handle,
        view,
        hwnd,
    })
}

/// Shows the window `nth` steps on from the middle of the main one, and brings it to the front.
fn place(hwnd: Hwnd, main: Option<Hwnd>, nth: usize) {
    let seen = main.filter(|main| main.is_visible() && !main.is_minimized());
    let over = seen
        .and_then(|main| main.rect().ok())
        .or_else(|| hwnd.monitor_work_area().ok());
    if let Some(over) = over {
        let steps = saturating_i32(STEP * interface_size::scale_at(hwnd.dpi()) * nearest_f32(nth));
        let on = |at: i32| at.saturating_add(steps);
        let over = Rect {
            left: on(over.left),
            top: on(over.top),
            right: on(over.right),
            bottom: on(over.bottom),
        };
        if let Some(place) = over_the_middle(hwnd, SIZE, over) {
            unreported(hwnd.move_to(place), Unreported::Cosmetic);
        }
    }
    bring_forward(hwnd);
}

/// What is in the window that opened last.
#[cfg(test)]
pub(super) fn last_view(cx: &App) -> Entity<Properties> {
    let made = cx.global::<Windows>().0.last();
    made.and_then(|made| made.view.upgrade()).expect("a window is open")
}

/// Whether `handle` is one of these windows, so a "last window closed" check can leave it out.
#[must_use]
pub fn is_one(cx: &App, handle: AnyWindowHandle) -> bool {
    let windows = cx.try_global::<Windows>();
    windows.is_some_and(|windows| windows.0.iter().any(|made| made.handle == handle))
}
