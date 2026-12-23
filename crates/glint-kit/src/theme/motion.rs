//! How things move: the durations and curves, and the switches for what the vendored GPUI adds for Glint.
//!
//! Rules of thumb: something the pointer causes directly (hover, press) answers within a frame and settles in
//! about a tenth of a second; something that appears (a menu, the palette, a dialog) arrives in under a fifth of a
//! second on a curve that starts fast (`enter`); something that leaves goes quicker than it came. Nothing waits
//! for an animation: every one starts from what is already on screen and can be interrupted.

use glint_model::style::Motion;
use gpui_kit::App;
use std::cell::Cell;
use std::time::Duration;

thread_local! {
    /// How the person has things move: the UI thread's, which alone moves them.
    static MOTION: Cell<Motion> = const { Cell::new(Motion::Usual) };
}

/// Moves things as `motion` says from here on.
pub(super) fn set(motion: Motion) {
    if MOTION.replace(motion) != motion {
        fade_hovers();
    }
}

/// How many times as long as Glint has it things take.
const fn times(motion: Motion) -> f32 {
    match motion {
        Motion::Quick => 0.5,
        Motion::Usual => 1.,
        Motion::Slow => 1.9,
        // There and a little further, and back.
        Motion::Springy => 1.7,
    }
}

/// Hover fills fading in: almost at once, so the fill never lags the pointer.
pub const HOVER_IN: Duration = Duration::from_millis(70);
/// Hover fills fading out: a short trail behind the pointer.
pub const HOVER_OUT: Duration = Duration::from_millis(160);
/// Small things changing state: a selection's fill, a toggle, a chevron.
pub const FAST: Duration = Duration::from_millis(110);
/// Things arriving: menus, the palette, panes, a folder's files.
pub const BASE: Duration = Duration::from_millis(170);
/// Big surfaces: dialogs, sheets sliding in.
pub const SLOW: Duration = Duration::from_millis(240);
/// Things leaving: a menu closing, a card going. Over before it is looked at.
pub const LEAVE: Duration = Duration::from_millis(90);
/// How far along a move already is in the first frame that shows it. That frame is the answer to what was
/// asked for, so it isn't spent on showing things as they were.
pub const HEAD_START: Duration = Duration::from_millis(16);
/// The step into a folder or out of one (`crate::stage`): over before it is noticed as a wait, and the folder
/// is usable from its first frame.
pub const DIVE: Duration = Duration::from_millis(190);
/// The list giving way to the grid and back (`crate::stage::Morph`): long enough for the eye to follow an
/// item from its row to its tile.
pub const MORPH: Duration = Duration::from_millis(340);

/// How much larger a picture is drawn while the pointer is on what it stands for (a tile's thumbnail, a
/// drive's icon): it comes toward the eye. Paint only (`paint_scale`): nothing is laid out again.
pub const LIFT: f32 = 1.04;
/// And while it is pressed: it gives under the finger.
pub const PRESS: f32 = 0.97;
/// How much smaller the window's content is drawn while a dialog, the palette or Quick Look is over it: it
/// stands back, and what is in front is plainly in front.
pub const RECEDE: f32 = 0.988;
/// How much smaller something that pops in (a menu, a dialog) starts.
pub const POP: f32 = 0.97;
/// How much of something that arrives is there in its first frame: enough to read, so no frame is spent on
/// nothing.
pub const DIM: f32 = 0.35;

/// The spring the window's content stands back and comes forward on: quick, and it doesn't swing.
pub const DEPTH_SPRING: gpui_kit::SpringConfig = gpui_kit::SpringConfig::new(420., 38., 1.);

/// The curve things arrive on: fast out of the gate, a long soft landing (`cubic-bezier(0.16, 1, 0.3, 1)`). Where the
/// person has things spring, they go past where they land, and so past 1, and back.
#[must_use]
pub fn enter(t: f32) -> f32 {
    match MOTION.get() {
        Motion::Springy => bezier(0.3, 1.7, 0.45, 1.0, t),
        Motion::Quick | Motion::Usual | Motion::Slow => bezier(0.16, 1.0, 0.3, 1.0, t),
    }
}

/// The curve things move between two places on (`cubic-bezier(0.2, 0, 0, 1)`), and past the second one where they spring.
#[must_use]
pub fn glide(t: f32) -> f32 {
    match MOTION.get() {
        Motion::Springy => bezier(0.3, 1.45, 0.4, 1.0, t),
        Motion::Quick | Motion::Usual | Motion::Slow => bezier(0.2, 0.0, 0.0, 1.0, t),
    }
}

/// How many times as long as Glint has it the stage's flights, what arrives and what leaves take: as the person chose, and
/// longer where a debug build is asked to slow them for a look.
#[must_use]
pub fn slowed() -> f32 {
    times(MOTION.get()) * for_a_look()
}

/// How many times as long everything takes in a debug build that is asked for it (`GLINT_SLOW_MOTION=8`).
fn for_a_look() -> f32 {
    // Read once: the environment is set when the process starts.
    static BY: std::sync::OnceLock<f32> = std::sync::OnceLock::new();
    *BY.get_or_init(|| {
        std::env::var("GLINT_SLOW_MOTION")
            .ok()
            .filter(|_| cfg!(debug_assertions))
            .and_then(|by| by.parse::<f32>().ok())
            .filter(|by| by.is_finite() && *by >= 1.)
            .unwrap_or(1.)
    })
}

/// How much of something that leaves is still there at `t` (0 to 1) of its way out: most of it goes at once,
/// the last of it gently. What takes its place comes as `1. - going(t)`, so the two are never both in full.
#[must_use]
pub fn going(t: f32) -> f32 {
    let left = 1. - t.clamp(0., 1.);
    left * left
}

/// A CSS cubic-bezier timing curve at `t` (0 to 1): solved for the curve's parameter with a few Newton steps.
fn bezier(x1: f32, y1: f32, x2: f32, y2: f32, t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    let at = |a: f32, b: f32, u: f32| {
        let inv = 1. - u;
        3. * inv * inv * u * a + 3. * inv * u * u * b + u * u * u
    };
    let slope = |a: f32, b: f32, u: f32| {
        let inv = 1. - u;
        3. * inv * inv * a + 6. * inv * u * (b - a) + 3. * u * u * (1. - b)
    };
    let mut u = t;
    for _ in 0..6 {
        let dx = at(x1, x2, u) - t;
        let d = slope(x1, x2, u);
        if dx.abs() < 1e-4 || d.abs() < 1e-5 {
            break;
        }
        u = (u - dx / d).clamp(0., 1.);
    }
    at(y1, y2, u)
}

/// Whether Windows' "Animation effects" setting (Settings → Accessibility → Visual effects) is on. On when
/// Windows can't say.
#[must_use]
pub fn windows_animations_on() -> bool {
    glint_win::desktop::animation_effects().unwrap_or(true)
}

/// Follows Windows' "Animation effects" switch: with it off, nothing in Glint animates (GPUI's reduced
/// motion: fades, glides and transitions all land at once). Run at start and whenever Windows' appearance
/// changes. Tests keep motion off themselves, so they are left alone.
pub fn sync_with_windows(cx: &mut App) {
    if cfg!(any(test, feature = "test-support")) {
        return;
    }
    cx.set_reduce_motion(!windows_animations_on());
}

/// Turns on what the vendored GPUI adds for Glint: hover styles that fade in and out. (The wheel's glide
/// needs no switch: it follows reduced motion by itself.)
pub fn init(cx: &mut App) {
    fade_hovers();
    sync_with_windows(cx);
}

/// Has what is under the pointer light up and go out in the time that is chosen.
fn fade_hovers() {
    let over = |usual: Duration| usual.mul_f32(times(MOTION.get()));
    gpui_kit::set_hover_fade(Some((over(HOVER_IN), over(HOVER_OUT))));
}

#[cfg(test)]
mod tests {
    use super::*;
    use glint_model::num::nearest_f32;

    #[test]
    fn what_springs_goes_past_where_it_lands_and_ends_there() {
        set(Motion::Springy);
        for curve in [enter, glide] {
            assert!(curve(0.).abs() < 1e-3 && (curve(1.) - 1.).abs() < 1e-3);
            let furthest = (0..=40).map(|step| curve(nearest_f32(step) / 40.)).fold(0., f32::max);
            assert!((1.02..1.25).contains(&furthest), "{furthest}");
        }
        assert!(slowed() > 1.);
        set(Motion::Usual);
        assert!((slowed() - 1.).abs() < 1e-6);
    }

    #[test]
    fn the_curves_start_at_nothing_end_at_everything_and_front_load() {
        for curve in [enter, glide] {
            assert!(curve(0.).abs() < 1e-3 && (curve(1.) - 1.).abs() < 1e-3);
            // Never backwards.
            let mut last = 0.;
            for step in 1..=20 {
                let now = curve(nearest_f32(step) / 20.);
                assert!(now + 1e-3 >= last, "{now} after {last}");
                last = now;
            }
        }
        // Arriving: most of the way there in the first third of the time.
        assert!(enter(0.33) > 0.8, "{}", enter(0.33));
        // CSS's values for the same curves.
        assert!((enter(0.5) - 0.9718).abs() < 0.005, "{}", enter(0.5));
        assert!((glide(0.5) - 0.8778).abs() < 0.005, "{}", glide(0.5));
    }

    /// The wheel's glide (vendored GPUI, `wheel_glide.rs`), stepped as a 60 Hz screen steps it: what is left of
    /// `distance` after each frame.
    fn wheel_steps(distance: f32, scale: f32) -> Vec<f32> {
        use gpui_kit::{px, wheel_glide_advance};
        let frame = Duration::from_micros(16_667);
        let (mut left, mut elapsed, mut lefts) = (px(distance), None, Vec::new());
        while left != px(0.) {
            let by = wheel_glide_advance(left, elapsed, scale);
            // Every step moves toward the target and never past it; the last one takes what is left, however
            // little (what steps on the pixel grid leave behind in floating point).
            let last = f32::from(left - by) == 0.;
            assert!(
                (last || f32::from(by) * distance > 0.) && f32::from(by).abs() <= f32::from(left).abs() + 1e-3,
                "{by:?} of {left:?}"
            );
            left -= by;
            lefts.push(f32::from(left));
            elapsed = Some(frame);
            assert!(lefts.len() < 100, "the glide never ends: {lefts:?}");
        }
        lefts
    }

    #[test]
    fn a_wheel_notch_glides_there_on_whole_pixels_within_a_quarter_of_a_second() {
        for distance in [100., -100.] {
            let lefts = wheel_steps(distance, 1.);
            // On whole pixels all the way, so hairlines and text stay sharp while they move.
            assert!(lefts.iter().all(|left| left.fract() == 0.), "{lefts:?}");
            // Answered in the event's own frame: a fifth of the notch or more at once.
            assert!(lefts[0].abs() <= 80., "{lefts:?}");
            // Most of it within a tenth of a second, all of it within a quarter.
            assert!(lefts[5].abs() <= 20., "{lefts:?}");
            assert!(lefts.len() <= 15, "{} frames: {lefts:?}", lefts.len());
        }
        // At 125% a device pixel is 0.8 px: steps land on multiples of it, and it still ends.
        let lefts = wheel_steps(100., 1.25);
        assert!(
            lefts
                .iter()
                .all(|left| ((left * 1.25).round() - left * 1.25).abs() < 1e-3),
            "{lefts:?}"
        );
        // Three notches at once (a fast spin) take no longer to start, and end.
        assert!(wheel_steps(300., 1.)[0] <= 240.);
    }

    #[test]
    fn a_wheel_notch_over_short_rows_ends_on_a_rows_edge() {
        use gpui_kit::{px, wheel_end, wheel_rest};
        let row = px(32.);
        // Three lines are 100 px, three rows and an eighth: it goes three, down and up.
        assert_eq!(wheel_rest(px(0.), px(-100.), row), px(-96.));
        assert_eq!(wheel_rest(px(-96.), px(-100.), row), px(-192.));
        assert_eq!(wheel_rest(px(-192.), px(100.), row), px(-96.));
        // From within a row, where a touchpad or the scroll bar left the list.
        assert_eq!(wheel_rest(px(-110.), px(-100.), row), px(-192.));
        assert_eq!(wheel_rest(px(-110.), px(100.), row), px(0.));
        // A line a notch (a setting of Windows), over rows higher than a line: a row all the same.
        assert_eq!(wheel_rest(px(-44.), px(-33.3), px(44.)), px(-88.));
        // Sideways: up and down it stays.
        assert_eq!(wheel_rest(px(-110.), px(0.), row), px(-110.));
        // A million rows down, where an f32 can't tell every pixel apart.
        assert_eq!(wheel_rest(px(-32_000_000.), px(-100.), row), px(-32_000_096.));
        // 500 px show fifteen rows and 20 px of another: with that much room under the last row, the first one in
        // view is whole.
        assert_eq!(wheel_end(px(3200.), px(500.), row), px(20.));
        // Fifteen rows in view, give or take what a layout loses, or all of them: no room.
        assert_eq!(wheel_end(px(3200.), px(480.), row), px(0.));
        assert_eq!(wheel_end(px(3200.), px(479.9), row), px(0.));
        assert_eq!(wheel_end(px(320.), px(500.), row), px(0.));
    }

    #[test]
    fn leaving_is_quicker_than_arriving() {
        assert!(HOVER_IN < HOVER_OUT && LEAVE < FAST && FAST < BASE && BASE < SLOW);
        // What leaves is whole at first, gone at the end, and more than half gone a third of the way.
        assert!((going(0.) - 1.).abs() < 1e-6 && going(1.).abs() < 1e-6);
        assert!(going(0.33) < 0.5, "{}", going(0.33));
    }
}
