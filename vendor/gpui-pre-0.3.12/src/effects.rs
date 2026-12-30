//! Glint: a picture that is worked out for every pixel of it, and what is done to the picture of the whole window once
//! it is drawn. Neither is there, nor costs a thing, until something paints it.

use std::sync::Arc;

use crate::{
    Bounds, ContentMask, DrawOrder, Pixels, Point, Primitive, ScaledPixels, Size, Window, point,
};

/// The steps a backdrop is made in, as the graphics card runs them: a machine with eight registers that neither loops
/// nor jumps, so it ends after as many steps as it has, on every pixel. What is in the first register after the last
/// step is the pixel's color.
///
/// The steps themselves are the renderer's own (`backdrop.hlsl`); a program only says which of them, in what order
/// and with what numbers.
#[derive(Debug, PartialEq)]
pub struct BackdropProgram {
    steps: Vec<u32>,
    numbers: Vec<[f32; 4]>,
}

impl BackdropProgram {
    /// The most steps one has, and the most numbers its steps name.
    pub const MOST: usize = 32;
    /// How many things a step can do.
    pub const CODES: u32 = 32;
    /// How many registers there are.
    pub const REGISTERS: u32 = 8;
    /// Where the names begin among the places a step takes a value from: where the pixel is, counted in two ways, the
    /// time, the scrolling, the pointer and the five colors.
    pub const NAMED: u32 = 8;
    /// How many names there are.
    pub const NAMES: u32 = 10;
    /// Where the numbers begin among those places.
    pub const NUMBERS: u32 = 32;

    /// The program of `steps`, each of them what it does, the register its outcome goes to and the places of its
    /// three values, with the `numbers` that they name. `None` where it is nothing the graphics card can run: no step
    /// or too many, a step, a register or a place that there is none of, or a number that is none.
    pub fn new(steps: &[[u32; 5]], numbers: &[[f32; 4]]) -> Option<Arc<Self>> {
        if steps.is_empty() || steps.len() > Self::MOST || numbers.len() > Self::MOST {
            return None;
        }
        if !numbers.iter().flatten().all(|number| number.is_finite()) {
            return None;
        }
        let is_place = |place: u32| {
            place < Self::NAMED + Self::NAMES
                || (place >= Self::NUMBERS && ((place - Self::NUMBERS) as usize) < numbers.len())
        };
        let mut packed = Vec::with_capacity(steps.len());
        for &[code, out, first, second, third] in steps {
            if code >= Self::CODES || out >= Self::REGISTERS {
                return None;
            }
            if ![first, second, third].into_iter().all(is_place) {
                return None;
            }
            packed.push(code | out << 6 | first << 9 | second << 15 | third << 21);
        }
        Some(Arc::new(Self {
            steps: packed,
            numbers: numbers.to_vec(),
        }))
    }

    /// Its steps, each in one number: what it does in the lowest six bits, then three for its register and six for
    /// each of its places.
    pub fn steps(&self) -> &[u32] {
        &self.steps
    }

    /// The numbers its steps name.
    pub fn numbers(&self) -> &[[f32; 4]] {
        &self.numbers
    }
}

/// What the steps of a backdrop are given, apart from where a pixel is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BackdropInputs {
    /// How many times as large as they are written its shapes are.
    pub zoom: f32,
    /// The seconds that have passed, as fast as it goes.
    pub time: f32,
    /// How far what lies on it is scrolled, across and down, in heights of the picture.
    pub scroll: Point<f32>,
    /// Where the pointer is in it: from 0 at its start and its top to 1.
    pub pointer: Point<f32>,
    /// The window's color, its accent, its second color, its light and its folders: red, green and blue, from 0 to 1.
    pub colors: [[f32; 3]; 5],
    /// How much of it is seen on what is under it, from 0 to 1.
    pub opacity: f32,
}

impl Default for BackdropInputs {
    fn default() -> Self {
        Self {
            zoom: 1.,
            time: 0.,
            scroll: point(0., 0.),
            pointer: point(0.5, 0.5),
            colors: [[0.; 3]; 5],
            opacity: 1.,
        }
    }
}

/// A backdrop as the renderer gets it.
#[derive(Clone, Debug)]
#[expect(missing_docs)]
pub struct Backdrop {
    pub order: DrawOrder,
    /// The whole picture: a pixel is counted from its start and its top, wherever the content mask cuts it.
    pub bounds: Bounds<ScaledPixels>,
    pub content_mask: ContentMask<ScaledPixels>,
    pub program: Arc<BackdropProgram>,
    pub inputs: BackdropInputs,
}

impl From<Backdrop> for Primitive {
    fn from(backdrop: Backdrop) -> Self {
        Primitive::Backdrop(backdrop)
    }
}

/// What a print is made of.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum PostPrint {
    /// Nothing is printed.
    #[default]
    None = 0,
    /// Dots that are larger where it is darker, each of the three colors in rows of its own.
    Halftone = 1,
    /// Two inks on paper: one for what is dark and one for what has color.
    TwoInks = 2,
}

/// How a few shades are strewn that stand for many.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum PostDither {
    /// All shades are kept.
    #[default]
    None = 0,
    /// In a pattern of four by four.
    Bayer4 = 1,
    /// In one of eight by eight.
    Bayer8 = 2,
    /// As evenly as sand, without a pattern.
    Noise = 3,
}

/// What is done to the picture of the whole window once it is drawn. Nothing, to begin with: each part of it is not
/// there at 0 or `None`. Nothing of it moves what is in the window by more than two pixels of the layout.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct PostEffects {
    /// How plain the lines of an old screen are across it, from 0 to 1.
    pub scanlines: f32,
    /// How plain the three colors of each of its dots are, from 0 to 1.
    pub mask: f32,
    /// How far its corners are darkened, as glass that bulges, from 0 to 1.
    pub curvature: f32,
    /// How much light there is round what is bright on such a screen, from 0 to 1.
    pub glow: f32,
    /// What it is printed as.
    pub print: PostPrint,
    /// The way the rows of a print's dots go, in radians.
    pub print_angle: f32,
    /// How far apart those dots are, in pixels of the layout.
    pub print_cell: f32,
    /// How far one ink lies beside the other, in pixels of the layout.
    pub print_offset: f32,
    /// The paper and the two inks of [`PostPrint::TwoInks`]: red, green and blue, from 0 to 1.
    pub print_paper: [f32; 4],
    #[expect(missing_docs)]
    pub print_dark_ink: [f32; 4],
    #[expect(missing_docs)]
    pub print_color_ink: [f32; 4],
    /// How its shades are made few.
    pub dither: PostDither,
    /// How many shades there are of each of red, green and blue: two at the least.
    pub dither_levels: u32,
    /// How much light there is round what is bright, from 0 to 1.
    pub bloom: f32,
    /// How bright something has to be to have it, from 0 to 1.
    pub bloom_threshold: f32,
    /// How strong the grain of film is on it, from 0 to 1.
    pub grain: f32,
    /// How dark its corners are, from 0 to 1.
    pub vignette: f32,
    /// The seconds that have passed: the grain is another with each. It stands still where this does.
    pub time: f32,
    /// How many pixels of the screen one of the layout has. The window says it.
    pub unit: f32,
    /// The color of the grain: red, green and blue, from 0 to 1.
    pub grain_tint: [f32; 4],
    /// The color the corners go to.
    pub vignette_tint: [f32; 4],
}

impl PostEffects {
    /// Whether nothing is done.
    pub fn is_none(&self) -> bool {
        let strengths = [
            self.scanlines,
            self.mask,
            self.curvature,
            self.glow,
            self.bloom,
            self.grain,
            self.vignette,
        ];
        strengths.iter().all(|strength| *strength <= 0.)
            && self.print == PostPrint::None
            && self.dither == PostDither::None
    }

    /// Whether it needs what is drawn in smaller copies too: for the light round what is bright.
    pub fn blurs(&self) -> bool {
        self.glow > 0. || self.bloom > 0.
    }
}

/// The effects on a window's picture as the renderer gets them.
#[derive(Clone, Copy, Debug, PartialEq)]
#[expect(missing_docs)]
pub struct PostPass {
    /// The whole window.
    pub bounds: Bounds<ScaledPixels>,
    pub content_mask: ContentMask<ScaledPixels>,
    pub effects: PostEffects,
}

impl From<PostPass> for Primitive {
    fn from(pass: PostPass) -> Self {
        Primitive::PostEffects(pass)
    }
}

impl Window {
    /// Paints a picture that is worked out for every pixel of `bounds`, over what is painted so far.
    ///
    /// Where the window is drawn without a graphics card ([`crate::GpuSpecs::is_software_emulated`]) nothing is
    /// drawn: the steps of one picture take longer there than a frame has. Paint a still picture instead.
    ///
    /// This method should only be called as part of the paint phase of element drawing.
    pub fn paint_backdrop(
        &mut self,
        bounds: Bounds<Pixels>,
        program: &Arc<BackdropProgram>,
        inputs: BackdropInputs,
    ) {
        self.invalidator.debug_assert_paint();

        let bounds = self.snap_bounds(bounds);
        let opacity = inputs.opacity * self.element_opacity();
        if bounds.is_empty() || opacity <= 0. {
            return;
        }
        let backdrop = Backdrop {
            order: 0,
            bounds,
            content_mask: self.snapped_content_mask(),
            program: program.clone(),
            inputs: BackdropInputs { opacity, ..inputs },
        };
        self.next_frame.scene.insert_primitive(backdrop);
    }

    /// Has `effects` done to the picture of the whole window, once all of this frame is drawn. The last that is
    /// painted in a frame is the one that is done. Nothing is done where the window is drawn without a graphics
    /// card.
    ///
    /// This method should only be called as part of the paint phase of element drawing.
    pub fn paint_post_effects(&mut self, effects: PostEffects) {
        self.invalidator.debug_assert_paint();

        if effects.is_none() {
            return;
        }
        let scale = self.scale_factor();
        let bounds = Bounds {
            origin: point(ScaledPixels(0.), ScaledPixels(0.)),
            size: self.viewport_size().scale(scale),
        };
        let size: Size<ScaledPixels> = bounds.size;
        if size.width.0 <= 0. || size.height.0 <= 0. {
            return;
        }
        self.next_frame.scene.insert_primitive(PostPass {
            bounds,
            content_mask: ContentMask { bounds },
            effects: PostEffects {
                unit: scale,
                ..effects
            },
        });
    }
}
