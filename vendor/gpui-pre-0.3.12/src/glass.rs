//! Glint: glass, a surface that shows what was painted beneath it: bent where it curves down to its outline,
//! blurred, and lit from one side. The renderer works from a copy of what is painted so far.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{
    Bounds, ContentMask, CornerShape, Corners, DrawOrder, Hsla, Pixels, Point, Primitive,
    ScaledPixels, Window, point, px,
};

/// What the curved edge of a piece of glass is cut as.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[repr(u32)]
pub enum GlassProfile {
    /// A quarter of a circle.
    #[default]
    QuarterCircle = 0,
    /// A curve that stays flat longer and falls later.
    Squircle = 1,
    /// Cut off straight: a flat face that bends all behind it alike.
    Chamfer = 2,
    /// Two ridges, one inside the other.
    DoubleRidge = 3,
    /// Hollow, as a lens that makes things small: it bends the other way.
    Hollow = 4,
}

/// What the surface of a piece of glass is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[repr(u32)]
pub enum GlassFinish {
    /// Clear.
    #[default]
    Smooth = 0,
    /// A grain so fine that it glitters.
    Frosted = 1,
    /// Brushed one way, as metal is.
    Brushed = 2,
    /// The fibers of paper.
    Paper = 3,
    /// The weave of cloth.
    Linen = 4,
    /// Colors that go with the angle it is seen at, as oil on water.
    Iridescent = 5,
}

/// Where the light comes from that a piece of glass shines in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
pub enum GlassLight {
    /// From above, a little from the left.
    #[default]
    Fixed,
    /// From where the pointer is. The glass is lit anew only when it is painted.
    Pointer,
}

/// What a piece of glass is made of. The surface is flat in the middle and curves down near its outline, and
/// light that passes the curved part is bent towards the middle.
///
/// The way it is lit, its numbers and the shader that draws it come from
/// [rust-glass](https://github.com/MasterKPG/rust-glass).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct GlassMaterial {
    /// How far the curved edge bends what is behind it towards the middle.
    pub refraction: Pixels,
    /// How wide the curved edge is, from the outline inwards.
    pub depth: Pixels,
    /// How far a thin ring at the outline bends the other way, and shows what is beside the glass.
    pub outer_refraction: Pixels,
    /// How wide that ring is.
    pub outer_depth: Pixels,
    /// How much further red is bent than blue, as a part of the bend.
    pub dispersion: f32,
    /// How far what is behind the glass is blurred.
    pub blur: Pixels,
    /// What black behind the glass becomes, from 0 to 1.
    pub darkest: f32,
    /// What white behind the glass becomes, from 0 to 1.
    pub lightest: f32,
    /// How colorful what is behind the glass is, 1 being as it is.
    pub saturation: f32,
    /// How bright the edge is that catches the light.
    pub rim: f32,
    /// How wide that edge is.
    pub rim_width: Pixels,
    /// The part of it that is there all around, wherever the light comes from.
    pub rim_base: f32,
    /// How strong the thin dark line inside the outline is.
    pub dark_edge: f32,
    /// How much light from around the glass lies on its edge.
    pub spill: f32,
    /// How strong the glow is on the side away from the light.
    pub glow: f32,
    /// How strong the shade is on the side that faces the light.
    pub shade: f32,
    /// How opaque the shadow is that the glass throws.
    pub shadow: f32,
    /// How far that shadow is blurred.
    pub shadow_radius: Pixels,
    /// How far down it falls.
    pub shadow_y: Pixels,
    /// How much color it has from the light that passed the glass.
    pub shadow_tint: f32,
    /// The color of the glass itself, its alpha being how strong it is.
    pub tint: Hsla,
    /// Whether it is dark glass, from 0 to 1: how its outline is set off.
    pub darkness: f32,
    /// What its curved edge is cut as.
    #[serde(default)]
    pub profile: GlassProfile,
    /// What its surface is.
    #[serde(default)]
    pub finish: GlassFinish,
    /// How much of the light it gathers falls into its shadow, on the side away from the light: from 0 to 1.
    #[serde(default)]
    pub caustic: f32,
    /// Where its light comes from.
    #[serde(default)]
    pub light: GlassLight,
}

/// Where the light comes from: from above, a little from the left.
const LIGHT: Point<f32> = Point { x: -0.47, y: -0.883 };

impl GlassMaterial {
    /// How far around the glass something of it is seen, or has something to do with what is seen in it.
    fn reach(&self) -> Pixels {
        let shadow = if self.shadow > 0. {
            self.shadow_radius * 2. + self.shadow_y
        } else {
            px(0.)
        };
        let lens = self.outer_refraction + self.blur * 2.;
        let spill = if self.spill > 0. {
            self.depth * 0.8 + px(20.)
        } else {
            px(0.)
        };
        shadow.max(lens).max(spill)
    }
}

/// A piece of glass as the renderer gets it. The shader reads it as it lies in memory.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
#[expect(missing_docs)]
pub struct Glass {
    pub order: DrawOrder,
    /// How much of it is there, from 0 to 1.
    pub presence: f32,
    /// All that is painted: the glass, its shadow and as far around it as it looks. So it is above all that is
    /// seen in it.
    pub bounds: Bounds<ScaledPixels>,
    pub content_mask: ContentMask<ScaledPixels>,
    pub element_bounds: Bounds<ScaledPixels>,
    pub corner_radii: Corners<ScaledPixels>,
    pub tint: Hsla,
    pub refraction: ScaledPixels,
    pub depth: ScaledPixels,
    pub outer_refraction: ScaledPixels,
    pub outer_depth: ScaledPixels,
    pub blur: ScaledPixels,
    pub rim_width: ScaledPixels,
    pub shadow_radius: ScaledPixels,
    pub shadow_y: ScaledPixels,
    /// How many pixels of the screen one of the layout has.
    pub unit: ScaledPixels,
    pub dispersion: f32,
    pub darkest: f32,
    pub lightest: f32,
    pub saturation: f32,
    pub rim: f32,
    pub rim_base: f32,
    pub dark_edge: f32,
    pub spill: f32,
    pub glow: f32,
    pub shade: f32,
    pub shadow: f32,
    pub shadow_tint: f32,
    pub darkness: f32,
    pub light: Point<f32>,
    pub shape: CornerShape,
    pub profile: GlassProfile,
    pub finish: GlassFinish,
    pub caustic: f32,
}

impl Glass {
    /// The lengths that grow with the glass when it is drawn larger.
    pub(crate) fn lengths_mut(&mut self) -> [&mut ScaledPixels; 9] {
        [
            &mut self.refraction,
            &mut self.depth,
            &mut self.outer_refraction,
            &mut self.outer_depth,
            &mut self.blur,
            &mut self.rim_width,
            &mut self.shadow_radius,
            &mut self.shadow_y,
            &mut self.unit,
        ]
    }

    /// The part of the window that the renderer has to know to draw it.
    pub fn looks_at(&self) -> Bounds<ScaledPixels> {
        let drawn = self.bounds.intersect(&self.content_mask.bounds);
        let blur = ScaledPixels(self.blur.0 * 4.);
        let bend = self.refraction.max(self.outer_refraction);
        drawn.dilate(bend + blur + ScaledPixels(self.unit.0 * 32.))
    }
}

impl From<Glass> for Primitive {
    fn from(glass: Glass) -> Self {
        Primitive::Glass(glass)
    }
}

impl Window {
    /// Paints a piece of glass over what is painted so far. What is painted afterwards lies on it.
    ///
    /// This method should only be called as part of the paint phase of element drawing.
    pub fn paint_glass(
        &mut self,
        bounds: Bounds<Pixels>,
        corner_radii: Corners<Pixels>,
        material: &GlassMaterial,
    ) {
        self.paint_glass_cut(bounds, corner_radii, CornerShape::Round, material);
    }

    /// The way to the light for a piece of glass at `bounds` that is lit from where the pointer is: towards the
    /// pointer, and the more as the light usually falls the nearer the pointer is to the middle of the piece.
    fn light_towards_pointer(&self, bounds: Bounds<Pixels>) -> Point<f32> {
        let to = self.mouse_position() - bounds.center();
        let (x, y) = (to.x.0, to.y.0);
        let far = x.hypot(y);
        let near = (bounds.size.width.min(bounds.size.height).0 / 2.).max(1.);
        let share = (far / near).min(1.);
        let x = LIGHT.x * (1. - share) + x / far.max(1.) * share;
        let y = LIGHT.y * (1. - share) + y / far.max(1.) * share;
        let long = x.hypot(y);
        if long < 1e-3 {
            LIGHT
        } else {
            point(x / long, y / long)
        }
    }

    /// [`Self::paint_glass`] for a piece whose corners are cut as `shape`.
    ///
    /// This method should only be called as part of the paint phase of element drawing.
    pub fn paint_glass_cut(
        &mut self,
        bounds: Bounds<Pixels>,
        corner_radii: Corners<Pixels>,
        shape: CornerShape,
        material: &GlassMaterial,
    ) {
        self.invalidator.debug_assert_paint();

        let scale = self.scale_factor();
        let element_bounds = self.snap_bounds(bounds);
        if element_bounds.is_empty() {
            return;
        }
        let light = match material.light {
            GlassLight::Fixed => LIGHT,
            GlassLight::Pointer => self.light_towards_pointer(bounds),
        };
        let glass = Glass {
            order: 0,
            presence: self.element_opacity(),
            bounds: element_bounds.dilate(material.reach().scale(scale)),
            content_mask: self.snapped_content_mask(),
            element_bounds,
            corner_radii: corner_radii.scale(scale),
            tint: material.tint,
            refraction: material.refraction.scale(scale),
            depth: material.depth.scale(scale),
            outer_refraction: material.outer_refraction.scale(scale),
            outer_depth: material.outer_depth.scale(scale),
            blur: material.blur.scale(scale),
            rim_width: material.rim_width.scale(scale),
            shadow_radius: material.shadow_radius.scale(scale),
            shadow_y: material.shadow_y.scale(scale),
            unit: ScaledPixels(scale),
            dispersion: material.dispersion,
            darkest: material.darkest,
            lightest: material.lightest,
            saturation: material.saturation,
            rim: material.rim,
            rim_base: material.rim_base,
            dark_edge: material.dark_edge,
            spill: material.spill,
            glow: material.glow,
            shade: material.shade,
            shadow: material.shadow,
            shadow_tint: material.shadow_tint,
            darkness: material.darkness,
            light,
            shape,
            profile: material.profile,
            finish: material.finish,
            caustic: material.caustic,
        };
        self.next_frame.scene.insert_primitive(glass);
    }
}
