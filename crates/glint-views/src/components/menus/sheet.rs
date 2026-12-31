//! The window that the right-click menus have while they may go past Glint's (Settings → Right-click menu).
//!
//! It is one clear window over the work area of the monitor that a menu opens on. A menu is drawn in it as it is in Glint's
//! window, so what a menu goes by (its flyouts, how high it may be, which way it opens) goes by the monitor. Nothing of the
//! window is there but what is drawn ([`popup::keep_only`]): beside the menu, the mouse goes to what is under it.
//!
//! It is always on top and never the active window. Glint's window keeps the keyboard, on an element of its own
//! (`MenuView::keys`) that hands the keys to the menu, and a press there closes the menu.
//!
//! Making it takes longer than a menu may, so it is made ahead of time, hidden, and is there until the option is turned off
//! or Glint closes. Win32 calls that send messages never run inside a GPUI callback (docs/architecture/ui.md): the tasks
//! here make them.

use super::{MenuView, layer};
use crate::kit::prelude::*;
use crate::theme::elevation;
use crate::{core_bridge, interface_size, state, theme};
use glint_core::fsx::{Unreported, unreported};
use glint_model::num::{nearest_f32, saturating_i32};
use glint_win::popup;
use glint_win::window::{self as screen, Hwnd, Rect, Show};
use gpui_kit::BoxShadow;
use std::time::Duration;

/// How long after the first folder is shown it is made.
const MADE_AFTER: Duration = Duration::from_secs(2);
/// What there is of the window before anything is drawn in it: Windows has nothing drawn of which nothing is there.
const CORNER: Rect = Rect {
    left: 0,
    top: 0,
    right: 1,
    bottom: 1,
};

/// The window, once it has been made.
#[derive(Clone)]
struct Made {
    handle: AnyWindowHandle,
    sheet: Entity<Sheet>,
}

impl Global for Made {}

/// Where a window's pixels are on the screen.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Seat {
    /// The corner that they are counted from.
    corner: screen::Point,
    /// How many of the screen's one of them takes.
    scale: f32,
}

impl Seat {
    fn of(window: &Window) -> Self {
        let scale = window.scale_factor();
        let corner = core_bridge::hwnd_of(window).map(|hwnd| hwnd.client_to_screen(screen::Point::default()));
        // A test's window isn't one of Windows'.
        let corner = corner.and_then(Result::ok).unwrap_or_else(|| {
            let at = window.bounds().origin * scale;
            screen::Point {
                x: saturating_i32(f32::from(at.x)),
                y: saturating_i32(f32::from(at.y)),
            }
        });
        Self { corner, scale }
    }

    /// Where `at` in the window is on the screen.
    fn on_screen(self, at: Point<Pixels>) -> screen::Point {
        let along =
            |corner: i32, at: Pixels| corner.saturating_add(saturating_i32((f32::from(at) * self.scale).round()));
        screen::Point {
            x: along(self.corner.x, at.x),
            y: along(self.corner.y, at.y),
        }
    }
}

/// How the pixels of the window that a menu is drawn in become those of the window it belongs to, which can be on a monitor
/// with another scale.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Apart {
    times: f32,
    by: Point<Pixels>,
}

impl Apart {
    fn between(here: Seat, owner: Seat) -> Self {
        let by = |here: i32, there: i32| px(nearest_f32(here.saturating_sub(there)) / owner.scale);
        Self {
            times: here.scale / owner.scale,
            by: point(by(here.corner.x, owner.corner.x), by(here.corner.y, owner.corner.y)),
        }
    }

    /// Where `at` in the menu's window is in the window it belongs to.
    pub(super) fn in_owner(self, at: Point<Pixels>) -> Point<Pixels> {
        at * self.times + self.by
    }

    /// Where `at` in the window it belongs to is in the menu's.
    pub(super) fn in_sheet(self, at: Point<Pixels>) -> Point<Pixels> {
        (at - self.by) / self.times
    }
}

/// How far `shadows` reach beside what they are of. A blurred one is gone two and a half times the blur away.
fn reach(shadows: &[BoxShadow]) -> Edges<Pixels> {
    // A hair more, for what is drawn between two of the screen's pixels.
    let least = px(2.);
    let start = Edges::all(least);
    shadows.iter().fold(start, |reach, shadow| {
        let round = shadow.blur_radius * 2.5 + shadow.spread_radius + least;
        Edges {
            top: reach.top.max(round - shadow.offset.y),
            right: reach.right.max(round + shadow.offset.x),
            bottom: reach.bottom.max(round + shadow.offset.y),
            left: reach.left.max(round - shadow.offset.x),
        }
    })
}

/// What has to be there of a window at `scale` for `parts` of it to be seen, with what they `reach` round them.
fn cut_out(parts: &[Bounds<Pixels>], reach: &Edges<Pixels>, scale: f32) -> Vec<Rect> {
    let edge = |at: Pixels| f32::from(at) * scale;
    let cut = |part: &Bounds<Pixels>| Rect {
        left: saturating_i32(edge(part.left() - reach.left).floor()),
        top: saturating_i32(edge(part.top() - reach.top).floor()),
        right: saturating_i32(edge(part.right() + reach.right).ceil()),
        bottom: saturating_i32(edge(part.bottom() + reach.bottom).ceil()),
    };
    parts.iter().map(cut).collect()
}

/// Which of `areas` the point `at` is in, or the nearest one.
fn nearest(areas: &[Rect], at: screen::Point) -> Option<Rect> {
    let beyond = |at: i32, from: i32, to: i32| {
        let (at, from, to) = (i64::from(at), i64::from(from), i64::from(to));
        (from - at).max(at - (to - 1)).max(0)
    };
    let away = |area: &Rect| {
        let (x, y) = (beyond(at.x, area.left, area.right), beyond(at.y, area.top, area.bottom));
        x.saturating_mul(x).saturating_add(y.saturating_mul(y))
    };
    areas.iter().min_by_key(|area| away(area)).copied()
}

/// Has `hwnd` be over the monitor that `at` is on, and shows it with nothing in it yet.
fn place(hwnd: Hwnd, at: screen::Point) {
    unreported(popup::keep_only(hwnd, &[CORNER]), Unreported::Cosmetic);
    lay_over(hwnd, at);
    hwnd.show(Show::Behind);
}

/// Has `hwnd` be as large as the work area of the monitor that `at` is on, and there.
fn lay_over(hwnd: Hwnd, at: screen::Point) {
    let Some(area) = nearest(&screen::monitors(), at) else {
        return;
    };
    // Twice where the monitor has another scale: the window takes another size as it hears of that.
    for _ in 0..2 {
        if hwnd.rect().ok() != Some(area) {
            unreported(hwnd.move_to(area), Unreported::Cosmetic);
        }
    }
}

/// The menu that the window has.
struct Shown {
    menu: Entity<MenuView>,
    /// The point it was asked for, in the window it belongs to.
    at: Point<Pixels>,
    /// Where that window was then. The menu closes when it moves.
    owner: Seat,
    /// Whether this window is on the right monitor, so that the menu can be drawn.
    placed: bool,
}

/// What is drawn in the window.
struct Sheet {
    /// None in a test.
    hwnd: Option<Hwnd>,
    shown: Option<Shown>,
    /// Counts what it was asked for: a task that comes after something else was asked for does nothing.
    turn: u64,
    /// What there is of the window, as it was last asked for.
    parts: Vec<Rect>,
}

impl Sheet {
    /// Begins to show `menu` at `at`, a point of its `owner`.
    fn take(&mut self, menu: Entity<MenuView>, at: Point<Pixels>, owner: Seat, cx: &mut Context<Self>) {
        self.turn += 1;
        self.parts.clear();
        self.shown = Some(Shown {
            menu,
            at,
            owner,
            placed: false,
        });
        let (turn, hwnd) = (self.turn, self.hwnd);
        cx.spawn(async move |sheet, cx| {
            if let Some(hwnd) = hwnd.filter(|_| Self::is_at(&sheet, turn, cx)) {
                place(hwnd, owner.on_screen(at));
            }
            sheet
                .update(cx, |sheet, cx| {
                    if let Some(shown) = sheet.shown.as_mut().filter(|_| sheet.turn == turn) {
                        shown.placed = true;
                        cx.notify();
                    }
                })
                .ok();
        })
        .detach();
    }

    /// Lets go of `menu`, if it is the one shown, and hides the window.
    fn put_away(&mut self, menu: &Entity<MenuView>, cx: &mut Context<Self>) {
        if self.shown.take_if(|shown| shown.menu == *menu).is_none() {
            return;
        }
        self.turn += 1;
        cx.notify();
        let (turn, hwnd) = (self.turn, self.hwnd);
        cx.spawn(async move |sheet, cx| {
            // Another menu may be there by now.
            if let Some(hwnd) = hwnd.filter(|_| Self::is_at(&sheet, turn, cx)) {
                hwnd.show(Show::Hidden);
            }
        })
        .detach();
    }

    fn is_at(sheet: &WeakEntity<Self>, turn: u64, cx: &AsyncApp) -> bool {
        sheet.read_with(cx, |sheet, _| sheet.turn == turn).unwrap_or(false)
    }

    /// Has as much of the window be there, which is at `scale`, as the menu was just drawn in.
    fn cut(&mut self, scale: f32, cx: &mut Context<Self>) {
        let Some(shown) = &self.shown else { return };
        let drawn = shown.menu.read(cx).drawn();
        let parts = cut_out(&drawn, &reach(&elevation::floating_alone(cx)), scale);
        if parts.is_empty() || parts == self.parts {
            return;
        }
        self.parts.clone_from(&parts);
        let (turn, hwnd) = (self.turn, self.hwnd);
        cx.spawn(async move |sheet, cx| {
            if let Some(hwnd) = hwnd.filter(|_| Self::is_at(&sheet, turn, cx)) {
                unreported(popup::keep_only(hwnd, &parts), Unreported::Cosmetic);
            }
        })
        .detach();
    }
}

impl Render for Sheet {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rem = theme::rem_size(cx);
        if window.rem_size() != rem {
            window.set_rem_size(rem);
        }
        let menu = self.shown.as_ref().filter(|shown| shown.placed).map(|shown| {
            let apart = Apart::between(Seat::of(window), shown.owner);
            let at = apart.in_sheet(shown.at);
            shown.menu.update(cx, |menu, _| menu.stands_apart(apart, at));
            layer(at, shown.menu.clone())
        });
        if menu.is_some() {
            // Once it is drawn, and with it what hangs from it.
            let sheet = cx.weak_entity();
            window.defer(cx, move |window, cx| {
                sheet.update(cx, |sheet, cx| sheet.cut(window.scale_factor(), cx)).ok();
            });
        }
        div()
            .size_full()
            .text_color(theme::tokens(cx).foreground)
            .text_size(theme::size::SM)
            .text_start()
            .children(menu)
    }
}

/// Whether the option is on.
fn is_wanted(cx: &App) -> bool {
    state::settings(cx).right_click.past_window
}

/// Makes the window a moment after the call if the option is on, and as soon as it is turned on; closes it when that is
/// turned off. Call once, from start-up.
pub fn warm(cx: &mut App) {
    cx.spawn(async move |cx| {
        cx.background_executor().timer(MADE_AFTER).await;
        let follow = |cx: &mut App| if is_wanted(cx) { prepare(cx) } else { close(cx) };
        cx.update(|cx| {
            follow(cx);
            cx.observe_global::<state::UiState>(follow).detach();
        });
    })
    .detach();
}

/// Makes the window, hidden, if it isn't there.
pub(super) fn prepare(cx: &mut App) {
    if cx.has_global::<Made>() {
        return;
    }
    match make(cx) {
        Ok(made) => cx.set_global(made),
        // The menus open in Glint's window then.
        Err(error) => glint_core::crash::note(format_args!("couldn't make the menus' window: {error:#}")),
    }
}

/// Opens the window, hidden.
///
/// # Errors
///
/// When it can't be opened.
fn make(cx: &mut App) -> Result<Made> {
    let options = WindowOptions {
        window_bounds: cx
            .primary_display()
            .map(|display| WindowBounds::Windowed(display.bounds())),
        titlebar: None,
        focus: false,
        show: false,
        kind: WindowKind::PopUp,
        is_resizable: false,
        is_minimizable: false,
        is_movable: false,
        window_background: WindowBackgroundAppearance::Transparent,
        ..Default::default()
    };
    let sheet = cx.new(|_| Sheet {
        hwnd: None,
        shown: None,
        turn: 0,
        parts: Vec::new(),
    });
    let handle = cx.open_window(options, |window, cx| {
        interface_size::apply(window, cx);
        sheet.update(cx, |sheet, _| sheet.hwnd = core_bridge::hwnd_of(window));
        // The kit's own ground would be all over the monitor.
        cx.new(|cx| base::Root::new(sheet.clone(), window, cx).bg(transparent_black()))
    })?;
    if let Some(hwnd) = sheet.read(cx).hwnd {
        cx.spawn(async move |cx| {
            if popup::keep_passive(hwnd).is_ok() {
                // As large as it will be, so that its first menu doesn't wait for that.
                lay_over(hwnd, screen::Point::default());
            } else {
                // It would take the front from Glint's window.
                glint_core::crash::note(format_args!("the menus' window can't be a passive one"));
                cx.update(close);
            }
        })
        .detach();
    }
    Ok(Made {
        handle: handle.into(),
        sheet,
    })
}

/// Shows `menu`, which belongs to `window`, at its point `at`, past the window's edges. False when the menus' window isn't
/// there yet: the menu is to be in `window` then, and the next one won't.
pub(super) fn show(menu: &Entity<MenuView>, at: Point<Pixels>, window: &Window, cx: &mut App) -> bool {
    let Some(made) = cx.try_global::<Made>().cloned() else {
        cx.defer(prepare);
        return false;
    };
    let owner = Seat::of(window);
    made.sheet
        .update(cx, |sheet, cx| sheet.take(menu.clone(), at, owner, cx));
    true
}

/// Takes `menu` out of the menus' window, if it is there.
pub(super) fn put_away(menu: &Entity<MenuView>, cx: &mut App) {
    if let Some(made) = cx.try_global::<Made>().cloned() {
        made.sheet.update(cx, |sheet, cx| sheet.put_away(menu, cx));
    }
}

/// Closes the window for good. Hidden, it would keep Glint running.
pub fn close(cx: &mut App) {
    if cx.has_global::<Made>() {
        let made = cx.remove_global::<Made>();
        // It fails only for one that has gone.
        made.handle.update(cx, |_, window, _| window.remove_window()).ok();
    }
}

/// Whether `handle` is the menus' window, which no check for the last window counts.
pub fn is_one(cx: &App, handle: AnyWindowHandle) -> bool {
    cx.try_global::<Made>().is_some_and(|made| made.handle == handle)
}

#[cfg(test)]
pub(super) mod fake {
    //! The menus' window as a test sees it.

    use super::*;

    /// The window, once it has been made.
    pub(in crate::components::menus) fn window(cx: &App) -> Option<AnyWindowHandle> {
        cx.try_global::<Made>().map(|made| made.handle)
    }

    /// Whether a menu is in it.
    pub(in crate::components::menus) fn is_taken(cx: &App) -> bool {
        cx.try_global::<Made>()
            .is_some_and(|made| made.sheet.read(cx).shown.is_some())
    }

    /// How many parts of it are there.
    pub(in crate::components::menus) fn parts(cx: &App) -> usize {
        cx.try_global::<Made>()
            .map_or(0, |made| made.sheet.read(cx).parts.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(left: i32, top: i32, right: i32, bottom: i32) -> Rect {
        Rect {
            left,
            top,
            right,
            bottom,
        }
    }

    fn seat(x: i32, y: i32, scale: f32) -> Seat {
        Seat {
            corner: screen::Point { x, y },
            scale,
        }
    }

    #[test]
    fn a_point_goes_to_the_other_window_and_back_whatever_their_scales() {
        let owner = seat(300, 200, 1.5);
        let at = point(px(40.), px(20.));
        assert_eq!(owner.on_screen(at), screen::Point { x: 360, y: 230 });
        // The same monitor: its work area begins at the corner of the screen.
        let same = Apart::between(seat(0, 0, 1.5), owner);
        assert_eq!(same.in_sheet(at), point(px(240.), px(230. / 1.5)));
        // One at the left, at 100 %.
        let other = Apart::between(seat(-1920, 0, 1.), owner);
        assert!((other.in_sheet(at) - point(px(2280.), px(230.))).magnitude() < 0.001);
        let back = other.in_owner(other.in_sheet(at));
        assert!((back - at).magnitude() < 0.001, "{back:?}");
    }

    #[test]
    fn the_window_is_there_under_each_part_and_its_shadow() {
        let shadow = |y: f32, blur: f32, spread: f32| BoxShadow {
            color: transparent_black(),
            offset: point(px(0.), px(y)),
            blur_radius: px(blur),
            spread_radius: px(spread),
            inset: false,
        };
        assert_eq!(reach(&[]), Edges::all(px(2.)));
        let round = reach(&[shadow(2., 4., 0.), shadow(12., 10., -5.)]);
        assert_eq!((round.top, round.bottom), (px(10.), px(34.)));
        assert_eq!((round.left, round.right), (px(22.), px(22.)));
        let part = Bounds::new(point(px(100.), px(50.)), size(px(200.), px(300.)));
        assert_eq!(cut_out(&[part], &round, 1.5), [area(117, 60, 483, 576)]);
    }

    #[test]
    fn a_menu_opens_on_the_monitor_its_point_is_on() {
        let areas = [area(0, 0, 1920, 1040), area(-1280, 0, 0, 984)];
        let at = |x, y| nearest(&areas, screen::Point { x, y });
        assert_eq!(at(1919, 500), Some(areas[0]));
        assert_eq!(at(-1, 500), Some(areas[1]));
        // On the taskbar, which no work area has.
        assert_eq!(at(700, 1060), Some(areas[0]));
        assert_eq!(at(-700, 1000), Some(areas[1]));
        assert_eq!(nearest(&[], screen::Point::default()), None);
    }
}
