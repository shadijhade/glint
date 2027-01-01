//! How far some work is, and where the person can stop it.

use glint_plugin::fault::Done;

/// Says how much is done of all there is, and ends the work there when nobody wants it any more.
pub type Pause<'a> = &'a dyn Fn(f64, f64) -> Done;

/// After so many points, corners or triangles there is a pause where they are gone through. A multiple of three.
pub const EVERY: usize = 3 << 18;

/// The `pause` for a step that goes from one part of some work to another: from 0.5 to 1 for the second half.
pub fn within(pause: Pause<'_>, from: f64, to: f64) -> impl Fn(f64, f64) -> Done {
    move |done, of| pause(from + (to - from) * (done / of), 1.0)
}
