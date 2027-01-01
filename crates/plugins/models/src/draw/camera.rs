//! From where a model is looked at, and where its points are in the picture then.

use crate::memory::filled;
use crate::model::{Up, Vector};
use glint_num::{nearest_f32, nearest_f64};
use glint_plugin::fault::Done;
use glint_plugin::math;

/// How a person has turned a model.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    /// How far around: 0 shows its front, and 90 its left.
    pub turn: f64,
    /// How far from above: 90 is right above it, and -90 below it.
    pub tilt: f64,
    /// How many times as large it is as when all of it is in the picture.
    pub zoom: f64,
    /// What is in the middle of the picture: so far right of the model's middle, in radiuses of it.
    pub across: f64,
    /// And so far up from there.
    pub up: f64,
}

/// What is to be in a picture: a ball around the `middle` with this `radius`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ball {
    /// Its middle.
    pub middle: Vector,
    /// Its radius.
    pub radius: f64,
}

/// Where a camera has each point: to the right, up, and towards the viewer, three factors and what is added.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
    /// To the right.
    pub right: [f64; 4],
    /// Up.
    pub up: [f64; 4],
    /// Towards the viewer.
    pub near: [f64; 4],
    /// Where the sky is as the viewer sees it: to the right, up, and towards them.
    pub sky: Vector,
    /// How far the camera is from the middle, in radiuses.
    pub distance: f64,
    /// How many samples of the picture a radius has at the distance 1.
    pub focus: f64,
    /// What is in the middle of the picture.
    pub middle: [f64; 2],
}

/// Far enough that things keep their shape, and near enough that one sees what is in front.
const DISTANCE: f64 = 5.0;

/// The camera for a picture that is `width` and `height` large.
#[must_use]
pub fn camera_for(view: &View, ball: &Ball, up: Up, width: usize, height: usize) -> Camera {
    let (width, height) = (nearest_f64(width), nearest_f64(height));
    let [turn, tilt] = [view.turn, view.tilt].map(|angle| angle * std::f64::consts::PI / 180.0);
    let (sine, cosine) = (math::sin(turn), math::cos(turn));
    let (above, level) = (math::sin(tilt), math::cos(tilt));
    // To the right, away from the viewer and up, as the model has them when nobody has turned it.
    let right = [cosine, -sine, 0.0];
    let top = [sine * above, cosine * above, level];
    let near = [-sine * level, -cosine * level, above];
    let Ball { middle, radius } = *ball;
    let row = |way: Vector| {
        let [x, y, z] = if up == Up::Z { way } else { [way[0], way[2], -way[1]] };
        let added = -(x * middle[0] + y * middle[1] + z * middle[2]) / radius;
        [x / radius, y / radius, z / radius, added]
    };
    // A ball of radius 1 at this distance fills the shorter side.
    let focus = (width.min(height) / 2.0) * (DISTANCE * DISTANCE - 1.0).sqrt() * view.zoom;
    Camera {
        right: row(right),
        up: row(top),
        near: row(near),
        sky: [0.0, level, above],
        distance: DISTANCE,
        focus,
        middle: [
            width / 2.0 - (view.across * focus) / DISTANCE,
            height / 2.0 + (view.up * focus) / DISTANCE,
        ],
    }
}

/// So much of a picture is filled by a model that is fitted into it.
const FILLED: f64 = 0.94;

/// Moves the `places` from [`project`] into the middle of the picture, as large as they can be, and the camera too.
#[must_use]
pub fn fit(places: &mut [f32], camera: &Camera, width: usize, height: usize) -> Camera {
    let (width, height) = (nearest_f64(width), nearest_f64(height));
    let (mut low, mut high) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    let (places, _) = places.as_chunks_mut::<3>();
    for place in &*places {
        for axis in 0..2 {
            low[axis] = low[axis].min(f64::from(place[axis]));
            high[axis] = high[axis].max(f64::from(place[axis]));
        }
    }
    let size = |axis: usize| {
        let size = high[axis] - low[axis];
        if size == 0.0 { 1.0 } else { size }
    };
    let scale = (width / size(0)).min(height / size(1)) * FILLED;
    let more = [
        width / 2.0 - low[0].midpoint(high[0]) * scale,
        height / 2.0 - low[1].midpoint(high[1]) * scale,
    ];
    for place in places {
        for axis in 0..2 {
            place[axis] = nearest_f32(f64::from(place[axis]) * scale + more[axis]);
        }
    }
    Camera {
        focus: camera.focus * scale,
        middle: [camera.middle[0] * scale + more[0], camera.middle[1] * scale + more[1]],
        ..*camera
    }
}

/// Where the points are in the picture: across, down, and one by how far from the camera, so that 0 is endlessly far.
pub fn project(points: &[f32], camera: &Camera) -> Done<Vec<f32>> {
    let Camera {
        right,
        up,
        near,
        distance,
        focus,
        middle,
        ..
    } = *camera;
    let mut places = filled(points.len(), 0.0_f32)?;
    for (place, point) in places.as_chunks_mut::<3>().0.iter_mut().zip(points.as_chunks::<3>().0) {
        let [x, y, z] = point.map(f64::from);
        let along = |way: &[f64; 4]| x * way[0] + y * way[1] + z * way[2] + way[3];
        let closeness = 1.0 / (distance - along(&near));
        *place = [
            middle[0] + focus * closeness * along(&right),
            middle[1] - focus * closeness * along(&up),
            closeness,
        ]
        .map(nearest_f32);
    }
    Ok(places)
}
