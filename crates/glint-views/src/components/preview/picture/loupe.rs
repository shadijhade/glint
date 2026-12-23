//! The colors lens: a magnifier by the pointer that shows the pixels around it, and names the color of the one under it.

use crate::kit::prelude::*;
use crate::theme::{self, Region};
use glint_model::num::{nearest_f32, saturating_i64};
use gpui_kit::{RenderImage, anchored, canvas, deferred, fill, size};

/// How many pixels the lens shows each way from the one under the pointer, and how large it draws each.
const RADIUS: i64 = 11;
const CELL: f32 = 4.;
/// The room the lens needs above the pointer; where there is less, it is below it.
const ABOVE: Pixels = px(140.);

/// What the lens shows.
pub(super) struct Loupe {
    /// The pointer, in the window.
    at: Point<Pixels>,
    /// The color under it, `0xRRGGBB`.
    color: u32,
    /// The pixels around it, row by row, and None past the picture's edge.
    cells: Vec<Option<u32>>,
}

impl Loupe {
    /// The lens over what is at `at` of `image`, which is drawn at `placed`. None when that isn't the picture.
    pub(super) fn over(image: &RenderImage, placed: Bounds<Pixels>, at: Point<Pixels>) -> Option<Self> {
        if !placed.contains(&at) {
            return None;
        }
        let (pixels, _) = image.as_bytes(0)?.as_chunks::<4>();
        let held = image.size(0).map(|side| i64::from(side.0));
        let pixel = |x: i64, y: i64| {
            if !(0..held.width).contains(&x) {
                return None;
            }
            let [blue, green, red, _] = *pixels.get(usize::try_from(y * held.width + x).ok()?)?;
            Some(u32::from_be_bytes([0, red, green, blue]))
        };
        let under = |from: Pixels, side: Pixels, held: i64| {
            let pixel = saturating_i64((from / side * nearest_f32(held)).floor());
            pixel.min(held - 1)
        };
        let x = under(at.x - placed.origin.x, placed.size.width, held.width);
        let y = under(at.y - placed.origin.y, placed.size.height, held.height);
        let around = -RADIUS..=RADIUS;
        Some(Self {
            at,
            color: pixel(x, y)?,
            cells: around
                .clone()
                .flat_map(|down| around.clone().map(move |across| (across, down)))
                .map(|(across, down)| pixel(x + across, y + down))
                .collect(),
        })
    }

    /// The color under the pointer as it is written in code, `#RRGGBB`.
    pub(super) fn name(&self) -> SharedString {
        format!("#{:06X}", self.color).into()
    }

    /// The lens by the pointer, over everything else.
    pub(super) fn draw(self, cx: &App) -> impl IntoElement + use<> {
        let t = Region::Sheet.within(|| theme::tokens(cx));
        let name = self.name();
        let below = self.at.y < ABOVE;
        let swatch = div()
            .size_2p5()
            .rounded_full()
            .border_1()
            .border_color(t.stroke)
            .bg(rgb(self.color));
        let card = col()
            .id("preview-loupe")
            .role(Role::Status)
            .aria_label(name.clone())
            .test_support()
            .items_center()
            .gap(space(1.5))
            .p(space(1.5))
            .when(below, |card| card.mt(px(18.)))
            .when(!below, |card| card.mb(px(14.)))
            .rounded(theme::size::RADIUS)
            .border_1()
            .border_color(t.stroke)
            .bg(t.popover)
            .text_color(t.popover_foreground)
            .shadow(theme::elevation::floating(cx))
            .child(lens(self.cells).bg(t.muted))
            .child(
                row()
                    .gap(space(1.5))
                    .text_size(theme::size::XS)
                    .font_family(theme::mono_font(cx))
                    .child(swatch)
                    .child(name),
            );
        deferred(
            anchored()
                .position(self.at)
                .anchor(if below { Anchor::TopLeft } else { Anchor::BottomLeft })
                .snap_to_window()
                .child(card),
        )
        .with_priority(1)
    }
}

/// The pixels, enlarged. The one in the middle has a white line around it and that a black one: one of them shows on any
/// color.
fn lens(cells: Vec<Option<u32>>) -> Div {
    let across = 2 * RADIUS + 1;
    let cell_at = |bounds: Bounds<Pixels>, column: i64, row: i64| Bounds {
        origin: bounds.origin + point(px(nearest_f32(column) * CELL), px(nearest_f32(row) * CELL)),
        size: size(px(CELL), px(CELL)),
    };
    let painted = canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            for (at, color) in (0..).zip(&cells) {
                if let Some(color) = color {
                    window.paint_quad(fill(cell_at(bounds, at % across, at / across), rgb(*color)));
                }
            }
            let middle = cell_at(bounds, RADIUS, RADIUS);
            window.paint_quad(outline(middle.dilate(px(1.)), black(), BorderStyle::Solid));
            window.paint_quad(outline(middle, white(), BorderStyle::Solid));
        },
    );
    div().child(painted.size(px(nearest_f32(across) * CELL)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Frame, Rgba, RgbaImage};

    /// A picture whose pixel at `x`, `y` is `0x00XXYY`, drawn at `placed`, under the lens at `at`.
    fn over(held: (u32, u32), placed: Bounds<Pixels>, at: (f32, f32)) -> Option<Loupe> {
        let byte = |n: u32| u8::try_from(n).expect("a small picture");
        // Blue, green, red: GPUI's order.
        let pixels = RgbaImage::from_fn(held.0, held.1, |x, y| Rgba([byte(y), byte(x), 0, 255]));
        let image = RenderImage::new([Frame::new(pixels)]);
        Loupe::over(&image, placed, point(px(at.0), px(at.1)))
    }

    fn bounds(x: f32, y: f32, width: f32, height: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(x), px(y)), size(px(width), px(height)))
    }

    #[test]
    fn the_lens_names_the_pixel_under_the_pointer_at_any_zoom() {
        let name = |placed, at| over((40, 20), placed, at).map(|lens| lens.name().to_string());
        // At its own size, moved to 100, 50.
        let own = bounds(100., 50., 40., 20.);
        assert_eq!(name(own, (100., 50.)).as_deref(), Some("#000000"));
        assert_eq!(name(own, (110.9, 53.)).as_deref(), Some("#000A03"));
        assert_eq!(name(own, (139.9, 69.9)).as_deref(), Some("#002713"));
        // Eight times as large, and half as large: every other pixel.
        assert_eq!(
            name(bounds(-60., 0., 320., 160.), (20., 8.)).as_deref(),
            Some("#000A01")
        );
        assert_eq!(name(bounds(0., 0., 20., 10.), (3., 2.)).as_deref(), Some("#000604"));
    }

    #[test]
    fn there_is_no_lens_off_the_picture() {
        let own = bounds(100., 50., 40., 20.);
        for at in [(99.9, 60.), (140.1, 60.), (110., 49.), (110., 70.1)] {
            assert!(over((40, 20), own, at).is_none(), "{at:?}");
        }
    }

    #[test]
    fn the_lens_shows_the_pixels_around_and_nothing_past_the_edge() {
        let lens = over((40, 20), bounds(0., 0., 40., 20.), (1.5, 0.5)).expect("it is on the picture");
        assert_eq!(lens.cells.len(), 23 * 23);
        let cell = |across: usize, down: usize| lens.cells[down * 23 + across];
        assert_eq!(cell(11, 11), Some(0x0100), "the one under the pointer is in the middle");
        assert_eq!(cell(10, 11), Some(0));
        assert_eq!(cell(22, 22), Some(0x0C0B));
        assert_eq!(cell(9, 11), None, "left of the picture");
        assert_eq!(cell(11, 10), None, "above it");
    }
}
