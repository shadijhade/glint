//! Files held over a view of files. Near its top or bottom they scroll it, faster toward the edge, and a folder that they
//! rest on opens, so that a drag gets to a folder that isn't on screen.
//!
//! The view keeps a [`HeldFiles`] and says at each move where they are ([`scroll`]). After each step the files are held
//! over other rows, so the view hears of them once more ([`drops::again`]): it lights and names the folder that is under
//! them now, and says again where they are, which is what the next step comes of. So the scrolling ends by itself where
//! the content does, and once the files are over something else, dropped or gone.
//!
//! What they rest on where nothing scrolls opens after the time that a tab under them takes ([`wait`]), unless somebody has
//! turned that off. A drop goes into the folder that has opened, and not into what came up in it under the pointer
//! ([`drops::opened_here`]). One that is still being read as the files move off it, are dropped or are gone doesn't open
//! any more ([`drops::stay`]).

use crate::components::{autoscroll, dragged_mark};
use crate::explorer::{NavOptions, explorer, same_item};
use crate::frames::{Frames, each_frame};
use crate::kit::prelude::*;
use crate::{drops, i18n, state};
use glint_model::location::Location;
use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

/// How long files are held over a folder, or over a tab that isn't showing, before it opens (450 ms).
pub(crate) const SPRING_DELAY: Duration = Duration::from_millis(450);

/// How far from the top or bottom, in rem, held files scroll a view. A quarter of its height at most.
const EDGE: f32 = 2.5;
/// How fast a view scrolls under files at its very edge, in rem a second.
const FASTEST: f32 = 100.;

/// What a view does with the files held over it.
#[derive(Default)]
pub(crate) struct HeldFiles {
    scroll: Option<Scrolling>,
    wait: Option<Wait>,
}

impl HeldFiles {
    /// The folder under them, while they wait for it to open.
    pub(crate) fn waits_for(&self) -> Option<&Path> {
        let wait = self.wait.as_ref().filter(|wait| !wait.failed.get());
        wait.map(|wait| wait.folder.as_path())
    }
}

/// The step that the view scrolls by at the next frame.
struct Scrolling {
    handle: ScrollHandle,
    /// Pixels a second, up below zero.
    speed: f32,
    frames: Frames,
}

/// The wait for a folder to open.
struct Wait {
    folder: PathBuf,
    /// The drag that it is of ([`drops::serial`]).
    drag: usize,
    /// The folder couldn't be opened, which isn't tried again while the files stay.
    failed: Rc<Cell<bool>>,
    _timer: Task<()>,
}

/// A view that files are held over.
pub(crate) trait HoldsFiles: Sized + 'static {
    /// What it does with them.
    fn held(&mut self) -> &mut HeldFiles;
}

/// How fast a view `height` high scrolls under files held `y` below its top, all in rem (up below zero).
pub(crate) fn edge_speed(y: f32, height: f32) -> f32 {
    if height <= 0. {
        return 0.;
    }
    let edge = EDGE.min(height / 4.);
    let into = |gap: f32| ((edge - gap) / edge).clamp(0., 1.);
    (into(height - y).powi(2) - into(y).powi(2)) * FASTEST
}

/// Files are held at `at` (window pixels) over the view, whose lines are in `area` and scrolled by `handle`. True while
/// that scrolls it.
pub(crate) fn scroll<V: HoldsFiles>(
    view: &mut V,
    at: Point<Pixels>,
    area: Bounds<Pixels>,
    handle: ScrollHandle,
    window: &Window,
    cx: &Context<V>,
) -> bool {
    let rem = window.rem_size();
    let speed = edge_speed((at.y - area.origin.y) / rem, area.size.height / rem) * f32::from(rem);
    let going = view.held().scroll.take();
    if autoscroll::scrolled(&handle, speed).is_none() {
        return false;
    }
    let frames = going.map_or_else(|| each_frame(step::<V>, window, cx), |going| going.frames);
    view.held().scroll = Some(Scrolling { handle, speed, frames });
    true
}

/// One step of the scrolling, by the time since it was said that there is one.
fn step<V: HoldsFiles>(view: &mut V, since: Duration, window: &mut Window, cx: &mut Context<V>) {
    let Some(going) = view.held().scroll.take().filter(|_| cx.has_active_drag()) else {
        return;
    };
    if autoscroll::scroll_by(&going.handle, going.speed * since.as_secs_f32()) {
        cx.notify();
    }
    // The views hear of what is held outside of any update.
    window.defer(cx, |window, cx| {
        if dragged_mark::is_dragged(cx) {
            dragged_mark::again(window, cx);
        } else {
            drops::again(window, cx);
        }
    });
}

/// The files `held` are over `folder` in the view of `pane`, or over none that takes them: when they stay there, it opens
/// ([`wait_anyway`]). Settings can have the folders stay shut
/// ([#202](https://github.com/shadijhade/glint/issues/202)).
pub(crate) fn wait<V: HoldsFiles>(
    view: &mut V,
    held: &[PathBuf],
    folder: Option<&Path>,
    pane: usize,
    window: &Window,
    cx: &mut Context<V>,
) {
    let folder = folder.filter(|_| state::settings(cx).drag.opens_folders);
    wait_anyway(view, held, folder, pane, window, cx);
}

/// The same whatever Settings say, for a folder that nobody comes upon by accident. After [`SPRING_DELAY`] it opens in the
/// pane's tab, unless it is one of the files. It is read ahead meanwhile, unless they only pass over it.
pub(crate) fn wait_anyway<V: HoldsFiles>(
    view: &mut V,
    held: &[PathBuf],
    folder: Option<&Path>,
    pane: usize,
    window: &Window,
    cx: &mut Context<V>,
) {
    let drag = drops::serial(cx);
    let waits = view.held().wait.as_ref();
    if waits.map(|wait| (wait.folder.as_path(), wait.drag)) == folder.map(|folder| (folder, drag)) {
        return;
    }
    // Asked at each move over it: a look at the length spares most of the comparing.
    let is =
        |path: &PathBuf, folder: &Path| path.as_os_str().len() == folder.as_os_str().len() && same_item(path, folder);
    let folder = folder.filter(|folder| !held.iter().any(|path| is(path, folder)));
    if folder.is_none() && view.held().wait.is_none() {
        return;
    }
    left(view, cx);
    view.held().wait = folder.map(|folder| {
        explorer(cx).update(cx, |explorer, cx| explorer.hover_folder(folder, cx));
        Wait {
            folder: folder.to_path_buf(),
            drag,
            failed: Rc::default(),
            _timer: cx.spawn_in(window, async move |this, cx| {
                cx.background_executor().timer(SPRING_DELAY).await;
                this.update_in(cx, |view, window, cx| open(view, pane, window, cx)).ok();
            }),
        }
    });
    cx.notify();
}

/// The files are no longer over the folder that waits for them in the view, if one does: it isn't read ahead, nor opened.
fn left<V: HoldsFiles>(view: &mut V, cx: &mut Context<V>) {
    if view.held().wait.take().is_some() {
        explorer(cx).update(cx, |explorer, _| explorer.leave_folder());
        drops::stay(cx);
    }
}

/// The files aren't over the view any more: nothing scrolls or opens in it.
pub(crate) fn gone<V: HoldsFiles>(view: &mut V, cx: &mut Context<V>) {
    view.held().scroll = None;
    left(view, cx);
}

/// The wait is over: its folder opens, unless the files are gone.
fn open<V: HoldsFiles>(view: &mut V, pane: usize, window: &Window, cx: &mut Context<V>) {
    if !cx.has_active_drag() {
        view.held().wait = None;
        return;
    }
    let Some(wait) = view.held().wait.as_ref() else {
        return;
    };
    let (folder, failed) = (Location::from_path(&wait.folder), wait.failed.clone());
    let (task, opening) = explorer(cx).update(cx, |explorer, cx| {
        let tab = explorer.pane_tab_id(pane);
        let task = explorer.navigate_task(folder.clone(), NavOptions::in_tab(tab), cx);
        (task, explorer.opening(tab))
    });
    if let Some(opening) = opening {
        drops::opens(folder, opening, cx);
    }
    // The wait goes on while it is read, so that it opens once.
    cx.spawn_in(window, async move |this, cx| {
        if task.await {
            this.update(cx, |view, _| view.held().wait = None).ok();
            cx.update(|window, cx| drops::opened(pane, window, cx)).ok();
        } else {
            failed.set(true);
            this.update(cx, |_, cx| cx.notify()).ok();
        }
    })
    .detach();
}

/// The bar that fills along the bottom of what files are held over while they wait for it to open.
pub(crate) fn spring_bar(id: impl Into<ElementId>, color: Hsla) -> impl IntoElement {
    div()
        .absolute()
        .bottom(space(0.5))
        .map(|bar| {
            if i18n::is_rtl() {
                bar.right(space(1.5))
            } else {
                bar.left(space(1.5))
            }
        })
        .h(space(0.5))
        .rounded_full()
        .bg(color)
        .with_animation(id, Animation::new(SPRING_DELAY), |bar, delta| {
            bar.w(relative(delta * 0.9))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn held_files_scroll_near_the_edges_only_and_faster_toward_them() {
        let speeds = |ys: [f32; 4]| ys.map(|y| edge_speed(y, 30.));
        assert_eq!(speeds([EDGE, 10., 20., 30. - EDGE]), [0.; 4]);
        let [slow, faster, fastest, beyond] = speeds([28., 29., 30., 40.]);
        assert!(
            0. < slow && slow < faster && faster < fastest,
            "{slow} {faster} {fastest}"
        );
        assert_eq!([fastest, beyond], [FASTEST; 2]);
        // As fast up as down.
        assert_eq!(
            speeds([2., 1., 0., -10.]),
            [slow, faster, fastest, beyond].map(|speed| -speed)
        );
        // A low view has room between its edges too.
        assert_eq!(edge_speed(2., 4.), 0.);
        assert_eq!(edge_speed(0., 0.), 0.);
    }
}
