//! SVGs in the pictures of plugins. glint-core makes those pictures, and has nobody to draw an SVG: the window has.

use crate::components::preview::picture::drawing;
use crate::kit::prelude::*;
use glint_core::plugins::{Drawing, read_svgs_by};
use glint_core::thumbs::Pixels as Drawn;
use glint_model::num::{saturating_i32, saturating_u32};
use glint_model::plugins::picture;
use gpui_kit::{DevicePixels, ParsedSvg, SvgRenderer, SvgSize};
use std::fmt;

/// The most bytes that a packed SVG (`.svgz`) can have in it.
const MOST_UNPACKED: u64 = 64 << 20;

/// An SVG that was read.
struct Svg {
    parsed: ParsedSvg,
    renderer: SvgRenderer,
}

/// From now on glint-core draws SVGs as the window does.
pub(crate) fn reads_svgs(cx: &App) {
    let renderer = cx.svg_renderer();
    read_svgs_by(move |bytes| {
        let parsed = drawing(bytes, MOST_UNPACKED, &renderer)?;
        let renderer = renderer.clone();
        Some(Box::new(Svg { parsed, renderer }))
    });
}

impl fmt::Debug for Svg {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Svg").field(&self.parsed.size()).finish()
    }
}

impl Drawing for Svg {
    fn size(&self) -> (f32, f32) {
        let size = self.parsed.size();
        (size.width, size.height)
    }

    fn at(&self, size: picture::Size) -> Option<Drawn> {
        let of = |side: u32| DevicePixels(saturating_i32(side));
        let size = gpui_kit::size(of(size.width), of(size.height));
        let image = self
            .renderer
            .render_parsed(&self.parsed, SvgSize::ExactSize(size))
            .ok()?;
        let has = image.size(0);
        Some(Drawn {
            width: saturating_u32(has.width.0),
            height: saturating_u32(has.height.0),
            bgra: image.as_bytes(0)?.to_vec(),
        })
    }
}
