//! Where the window that answers a program's dialog stands, and what it belongs to.

use crate::interface_size::scale_at;
use glint_model::num::{nearest_f64, saturating_i32, saturating_u32};
use glint_win::window::{Hwnd, Point, Rect};

/// Its width and height until it was given others, as [`size`] says them.
const FIRST_SIZE: (u32, u32) = (980, 640);

/// The least width and height of a window to stand over. Some programs have their dialogs belong to a window of no size
/// that nobody sees.
const LEAST: i64 = 200;

/// Puts `window`, which isn't shown yet, over the program that asks with `dialog`: in `at_100`, the size that [`size`]
/// said of the one before, or in its first one.
///
/// The dialog owns it from then on. So it stays above the program, goes out of sight with it, and has no button of its
/// own in the taskbar.
pub fn place(window: Hwnd, dialog: Hwnd, at_100: Option<(u32, u32)>) {
    window.leave_taskbar();
    window.set_owner(Some(dialog));
    let Some((over, room)) = stands_over(dialog) else {
        return;
    };
    // To its display first, which gives it that display's scale. A window that Windows won't move stays where it opened.
    let corner = Point {
        x: room.left,
        y: room.top,
    };
    let _ = window.move_corner_to(corner);
    let scale = f64::from(scale_at(window.dpi()));
    let side = |at_100: u32| saturating_i32((f64::from(at_100) * scale).round());
    let (width, height) = at_100.unwrap_or(FIRST_SIZE);
    let _ = window.move_to(rect_over((side(width), side(height)), over, room));
}

/// The width and height of `window` at a scale of 100 %, its frame included: those it goes back to when it fills the
/// screen. `None` once it has gone.
#[must_use]
pub fn size(window: Hwnd) -> Option<(u32, u32)> {
    let normal = window.placement().ok()?.normal;
    let scale = f64::from(scale_at(window.dpi()));
    let side = |pixels: i64| saturating_u32((nearest_f64(pixels) / scale).round());
    Some((side(normal.width()), side(normal.height())))
}

/// What the window of `dialog` goes over, and the room its display has: the program's window, or the dialog itself where
/// that one isn't seen.
fn stands_over(dialog: Hwnd) -> Option<(Rect, Rect)> {
    let program = dialog
        .owner()
        .filter(|program| program.is_visible() && !program.is_minimized())
        .and_then(|program| Some((program, program.rect().ok()?)))
        .filter(|(_, rect)| rect.width() >= LEAST && rect.height() >= LEAST);
    let (window, rect) = match program {
        Some(program) => program,
        None => (dialog, dialog.rect().ok()?),
    };
    Some((rect, window.monitor_work_area().ok()?))
}

/// Where a window of `size` goes: centred over `over`, whole inside `room`, and no bigger than that.
fn rect_over((width, height): (i32, i32), over: Rect, room: Rect) -> Rect {
    let along = |length: i32, over: (i32, i32), room: (i32, i32)| {
        let over = (i64::from(over.0), i64::from(over.1));
        let room = (i64::from(room.0), i64::from(room.1));
        let length = i64::from(length).min(room.1 - room.0).max(1);
        let start = i64::midpoint(over.0, over.1) - length / 2;
        // The start edge counts for more, as the title is there.
        let start = start.min(room.1 - length).max(room.0);
        let pixels = |at: i64| i32::try_from(at).unwrap_or(i32::MAX);
        (pixels(start), pixels(start + length))
    };
    let (left, right) = along(width, (over.left, over.right), (room.left, room.right));
    let (top, bottom) = along(height, (over.top, over.bottom), (room.top, room.bottom));
    Rect {
        left,
        top,
        right,
        bottom,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(left: i32, top: i32, right: i32, bottom: i32) -> Rect {
        Rect {
            left,
            top,
            right,
            bottom,
        }
    }

    /// A display of 1920 by 1080 with a taskbar, and one to the left of it.
    const ROOM: (i32, i32) = (1920, 1040);

    #[test]
    fn it_is_centred_over_the_program_and_whole_on_its_display() {
        let room = rect(0, 0, ROOM.0, ROOM.1);
        let size = (900, 600);
        assert_eq!(
            rect_over(size, rect(400, 100, 1600, 900), room),
            rect(550, 200, 1450, 800)
        );
        // A program that fills the display has its edges a little outside.
        assert_eq!(
            rect_over(size, rect(-8, -8, 1928, 1048), room),
            rect(510, 220, 1410, 820)
        );
        // One near a corner, or mostly off the display.
        assert_eq!(
            rect_over(size, rect(1500, 800, 1900, 1030), room),
            rect(1020, 440, 1920, 1040)
        );
        assert_eq!(rect_over(size, rect(-700, -200, 100, 300), room), rect(0, 0, 900, 600));
        // On the display to the left.
        let left = rect(-1920, 0, 0, ROOM.1);
        assert_eq!(
            rect_over(size, rect(-1500, 100, -300, 900), left),
            rect(-1350, 200, -450, 800)
        );
    }

    #[test]
    fn it_is_no_bigger_than_the_display() {
        let room = rect(0, 0, 1280, 680);
        let over = rect(100, 100, 900, 600);
        assert_eq!(rect_over((1600, 900), over, room), room);
        assert_eq!(rect_over((1600, 400), over, room), rect(0, 150, 1280, 550));
        // Numbers that make no sense still make a window.
        let tiny = rect_over((0, -5), over, room);
        assert_eq!((tiny.width(), tiny.height()), (1, 1));
        assert_eq!(rect_over((900, 600), over, rect(50, 50, 10, 10)), rect(50, 50, 51, 51));
    }

    #[test]
    fn a_window_that_has_gone_has_no_size_and_is_put_nowhere() {
        let gone = Hwnd::from_raw(0);
        assert_eq!(size(gone), None);
        assert_eq!(stands_over(gone), None);
        place(gone, gone, None);
    }
}
