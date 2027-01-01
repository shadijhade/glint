//! Draws models: at their best when they stand still, and fast while somebody turns them.

pub mod bands;
pub mod camera;
pub mod cloud_shader;
pub mod coats;
pub mod fewer;
pub mod hollows;
pub mod kinds;
pub mod light;
pub mod marks;
pub mod paint;
pub mod seen;
pub mod shader;
pub mod textures;

use crate::model::measure::{Bounds, reach_of};
use crate::model::normals::normals_for;
use crate::model::{Model, Up, three};
use camera::{Ball, Camera, View, camera_for, fit, project};
use cloud_shader::CloudShader;
use coats::Coat;
use fewer::fewer;
use glint_num::{nearest_f64, saturating_usize};
use glint_plugin::fault::Done;
use glint_plugin::js;
use glint_plugin::picture::Pixels;
use hollows::light_in;
use kinds::Kinds;
use marks::{Mark, draw_marks};
use paint::{Layers, paint};
use seen::{Choice, Seen, close_gaps, look, look_at_points};
use shader::{Scene, Shader};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

/// What is drawn of a model: its triangles, or fewer and larger ones that stand for them.
#[derive(Debug, Clone)]
pub struct Shape {
    /// Three numbers for each point.
    pub points: Arc<Vec<f32>>,
    /// Three points for each triangle.
    pub triangles: Arc<Vec<u32>>,
    /// Which triangle of the model each of the fewer ones was, for what its corners have.
    pub numbers: Option<Vec<u32>>,
}

/// What a picture of a model is to show.
#[derive(Debug, Clone)]
pub struct Wish {
    /// How it is turned.
    pub view: View,
    /// Which way is up in the model.
    pub up: Up,
    /// How wide the picture is, in pixels.
    pub width: usize,
    /// How high it is.
    pub height: usize,
    /// What the model wears.
    pub coat: Arc<Coat>,
    /// Whether the model fills the picture, whatever its shape is. Else it has room to turn in.
    pub is_fitted: bool,
    /// Whether the edges of the triangles are drawn too.
    pub has_edges: bool,
    /// What is marked on it.
    pub marks: Arc<Vec<Mark>>,
}

/// So many places are looked at for each pixel, across and down.
const SAMPLES: usize = 2;

/// A model with more triangles than this gets fewer while it is turned.
const FAST: usize = 120_000;

/// So many cells the grid has for that, along the longest side.
const CELLS: f64 = 150.0;

/// So many points of a cloud are drawn while it is turned.
const FEW_POINTS: usize = 400_000;

/// The coat that a shape wore last, and its triangles by what they let through in it.
type Worn = (Arc<Coat>, Arc<Kinds>);

/// A model that is ready to be drawn.
#[derive(Debug)]
pub struct Drawing {
    /// The model.
    pub model: Arc<Model>,
    /// The box around it.
    pub bounds: Bounds,
    /// What it turns in.
    pub ball: Ball,
    whole: Shape,
    normals: Arc<Vec<u32>>,
    fewer: OnceLock<Option<Shape>>,
    /// The triangles of the whole shape and of the other one by what they let through.
    kinds: [Mutex<Option<Worn>>; 2],
}

impl Drawing {
    /// Makes a model ready.
    pub fn of(model: Arc<Model>) -> Done<Self> {
        let bounds = Bounds::of(&model);
        let middle = bounds.middle();
        let radius = reach_of(&model.points, middle);
        Ok(Self {
            bounds,
            ball: Ball {
                middle,
                radius: if radius > 0.0 { radius } else { 1.0 },
            },
            whole: Shape {
                points: Arc::clone(&model.points),
                triangles: Arc::clone(&model.triangles),
                numbers: None,
            },
            normals: normals_for(&model)?,
            fewer: OnceLock::new(),
            kinds: Default::default(),
            model,
        })
    }

    /// The model at its best.
    pub fn draw(&self, wish: &Wish) -> Done<Pixels> {
        self.paint(&self.whole, 0, wish, 1)
    }

    /// The same in half the size and with fewer triangles.
    pub fn sketch(&self, wish: &Wish) -> Done<Pixels> {
        let small = Wish {
            width: wish.width.div_ceil(2),
            height: wish.height.div_ceil(2),
            ..wish.clone()
        };
        let step = (self.model.points.len() / 3).div_ceil(FEW_POINTS).max(1);
        let make = || fewer(&self.whole, self.bounds.longest(), CELLS).ok();
        let fewer = self
            .fewer
            .get_or_init(|| if self.model.count() > FAST { make() } else { None });
        match fewer {
            Some(fewer) => self.paint(fewer, 1, &small, step),
            None => self.paint(&self.whole, 0, &small, step),
        }
    }

    fn paint(&self, shape: &Shape, which: usize, wish: &Wish, step: usize) -> Done<Pixels> {
        let (width, height) = (wish.width * SAMPLES, wish.height * SAMPLES);
        if width == 0 || height == 0 {
            return Ok(Pixels {
                width: wish.width,
                height: wish.height,
                data: Arc::default(),
            });
        }
        let mut camera = camera_for(&wish.view, &self.ball, wish.up, width, height);
        let mut places = project(&shape.points, &camera)?;
        if wish.is_fitted {
            camera = fit(&mut places, &camera, width, height);
        }
        let mut seen = Seen::nothing(width, height)?;
        let mut data = if shape.triangles.is_empty() {
            self.paint_cloud(&mut seen, &places, &camera, wish.up, step)?
        } else {
            self.paint_surface(&mut seen, &places, &camera, (shape, which), wish)?
        };
        draw_marks(&mut data, wish, &camera, &seen, SAMPLES)?;
        Ok(Pixels {
            width: wish.width,
            height: wish.height,
            data: data.into(),
        })
    }

    /// Paints the triangles of a shape. What is `solid` of them is in there then.
    fn paint_surface(
        &self,
        solid: &mut Seen,
        places: &[f32],
        camera: &Camera,
        (shape, which): (&Shape, usize),
        wish: &Wish,
    ) -> Done<Vec<u8>> {
        let scene = Scene {
            shape,
            normals: &self.normals,
            coat: &wish.coat,
            camera,
            places,
            samples: nearest_f64(SAMPLES),
            has_edges: wish.has_edges,
        };
        let kinds = self.kinds_of(shape, which, &wish.coat)?;
        let triangles = &shape.triangles;
        look(solid, places, triangles, &Choice::All(kinds.solid.as_deref()));
        look(solid, places, triangles, &Choice::There(&kinds.cut, &scene));
        let light = light_in(solid, camera.focus, SAMPLES)?;
        let clear = if kinds.clear.is_empty() {
            None
        } else {
            // Only what is in front of the solid ones can be seen of these.
            let mut seen = Seen::nothing(solid.width, solid.height)?;
            seen.depths.copy_from_slice(&solid.depths);
            look(&mut seen, places, triangles, &Choice::There(&kinds.clear, &scene));
            Some(seen)
        };
        let layers = Layers {
            solid,
            clear: clear.as_ref(),
            light: &light,
        };
        paint(&layers, || Shader::of(&scene), SAMPLES)
    }

    fn paint_cloud(&self, seen: &mut Seen, places: &[f32], camera: &Camera, up: Up, step: usize) -> Done<Vec<u8>> {
        let axis = if up == Up::Y { 1 } else { 2 };
        // The points that are seen lie on about half of a ball. Each gets the room it has there, and a little more.
        let radius = camera.focus / camera.distance;
        let count = nearest_f64(places.len()) / 3.0;
        let room = (2.0 * std::f64::consts::PI * radius * radius * nearest_f64(step) / count).sqrt() * 1.3;
        let size = saturating_usize(js::round(room).clamp(2.0, 6.0 * nearest_f64(SAMPLES)));
        look_at_points(seen, places, size, step);
        close_gaps(seen, size)?;
        let shader = CloudShader::of(&self.model, axis, self.bounds.low[axis], self.bounds.high[axis]);
        let light = light_in(seen, camera.focus, SAMPLES)?;
        let layers = Layers {
            solid: seen,
            clear: None,
            light: &light,
        };
        paint(&layers, || shader.clone(), SAMPLES)
    }

    fn kinds_of(&self, shape: &Shape, which: usize, coat: &Arc<Coat>) -> Done<Arc<Kinds>> {
        let mut known = self.kinds[which].lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((own, kinds)) = &*known
            && Arc::ptr_eq(own, coat)
        {
            return Ok(Arc::clone(kinds));
        }
        let kinds = Arc::new(Kinds::of(shape, coat)?);
        *known = Some((Arc::clone(coat), Arc::clone(&kinds)));
        Ok(kinds)
    }
}

/// The corners of the triangle with this `number`, by where the numbers of their points stand in a list of threes.
#[must_use]
pub fn corners_of(triangles: &[u32], number: usize) -> [usize; 3] {
    three(triangles, number * 3).map(|point| point as usize * 3)
}
