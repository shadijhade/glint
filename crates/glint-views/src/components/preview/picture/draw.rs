//! Drawing a picture: fitted, zoomed and panned over its backdrop, with the color picker's lens.

use super::{
    Backdrop, CELL, CHECK, DARK_BACKDROP, LIGHT_BACKDROP, Load, Loupe, PictureView, RADIUS, Ready, fit, measuring,
    more, release_retired, retire,
};
use crate::components::preview::previewer::Previewer;
use crate::components::preview::states::big_icon;
use crate::kit::prelude::*;
use crate::{t, theme};
use gpui_kit::{
    Bounds, MouseButton, ObjectFit, RenderImage, ScrollEvent, anchored, canvas, deferred, fill, img, point, size,
};
use std::cell::RefCell;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// Whether a check tile's paint failure has been noted: the crash log is one file for the process, and the
/// backdrop is painted again every frame while the atlas refuses.
static CHECKS_FAILURE_NOTED: AtomicBool = AtomicBool::new(false);

impl PictureView {
    /// The picture at its zoom and pan, over its backdrop, in a frame that takes the mouse.
    fn frame(&self, ready: &Ready, t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let area = self.area.get();
        let (fit_width, fit_height) = fit(
            (
                glint_model::num::nearest_f32(ready.width),
                glint_model::num::nearest_f32(ready.height),
            ),
            (f32::from(area.width), f32::from(area.height)),
        );
        let (frame_w, frame_h) = (px(fit_width), px(fit_height));
        let zoom = self.zoom;
        let (img_w, img_h) = (frame_w * zoom, frame_h * zoom);
        let (left, top) = ((frame_w - img_w) / 2. + self.pan.x, (frame_h - img_h) / 2. + self.pan.y);
        let frame_cell = self.frame.clone();
        let cursor_crosshair = self.loupe_on;
        let frame_measure = canvas(move |bounds, _, _| frame_cell.set(bounds), |_, (), _, _| {})
            .absolute()
            .size_full();
        let picture = img(ready.image.clone())
            .object_fit(ObjectFit::Fill)
            .absolute()
            .left(left)
            .top(top)
            .w(img_w)
            .h(img_h);
        div()
            .id("preview-picture")
            .role(Role::Image)
            .aria_label(t!("Picture: {name}", name = self.entry.name.clone()))
            .test_support()
            .relative()
            .flex_none()
            .w(frame_w)
            .h(frame_h)
            .overflow_hidden()
            .rounded(theme::size::RADIUS_SM)
            .when(cursor_crosshair, Styled::cursor_crosshair)
            .when(!cursor_crosshair && zoom > 1., Styled::cursor_grab)
            .when(!cursor_crosshair && zoom <= 1., Styled::cursor_pointer)
            .on_scroll(cx.listener(|this, event: &ScrollEvent, _, cx| {
                this.wheel(event, cx);
                cx.stop_propagation();
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, window, cx| this.pointer_down(event, window, cx)),
            )
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                this.pointer_moved(event.position, event.dragging(), cx);
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, _| this.stop_dragging()))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _, _, _| this.stop_dragging()))
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                if !*hovered {
                    this.drag = None;
                    if this.loupe.take().is_some() {
                        cx.notify();
                    }
                }
            }))
            .child(backdrop_layer(self.backdrop, t.muted))
            .child(picture)
            .child(frame_measure)
    }
}

/// What is painted behind the picture: a flat color, or the checkerboard that shows through transparency.
fn backdrop_layer(backdrop: Backdrop, checks: Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| match backdrop {
            Backdrop::Dark => window.paint_quad(fill(bounds, rgb(DARK_BACKDROP))),
            Backdrop::Light => window.paint_quad(fill(bounds, rgb(LIGHT_BACKDROP))),
            Backdrop::Checks => {
                let tile_img = checker_tile(checks);
                let tile_px = px(256.);
                let cols = glint_model::num::saturating_i32((f32::from(bounds.size.width) / 256.).ceil());
                let rows = glint_model::num::saturating_i32((f32::from(bounds.size.height) / 256.).ceil());
                for row in 0..rows {
                    for col in 0..cols {
                        let tile_bounds = Bounds {
                            origin: point(
                                bounds.origin.x + tile_px * glint_model::num::nearest_f32(col),
                                bounds.origin.y + tile_px * glint_model::num::nearest_f32(row),
                            ),
                            size: size(tile_px, tile_px),
                        };
                        let clipped = tile_bounds.intersect(&bounds);
                        if let Err(error) =
                            window.paint_image(clipped, tile_bounds, Corners::default(), tile_img.clone(), 0, false)
                        {
                            if !CHECKS_FAILURE_NOTED.swap(true, Ordering::Relaxed) {
                                glint_core::crash::note(format_args!(
                                    "couldn't paint the checks behind a picture: {error}"
                                ));
                            }
                            return;
                        }
                    }
                }
            }
        },
    )
    .absolute()
    .size_full()
}

impl Previewer for PictureView {
    fn is_ready(&self, _: &App) -> bool {
        !matches!(self.load, Load::Loading)
    }
}

impl Render for PictureView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        release_retired(window);
        let t = theme::tokens(cx).clone();
        let ready = match &self.load {
            Load::Loading => return self.waiting.clone().into_any_element(),
            Load::Failed(note) => return big_icon(&self.entry, Some(note.clone()), None, cx).into_any_element(),
            Load::Ready(ready) => ready.clone(),
        };
        let measuring = measuring(self.area.clone(), cx.entity_id());
        let frame = self.frame(&ready, &t, cx);

        let loupe = self
            .loupe
            .clone()
            .filter(|_| self.loupe_on)
            .map(|loupe| deferred(loupe_view(&loupe, &t)).with_priority(1));

        let tools = self.tools(&ready, &t, cx);
        let menu = self.menu.as_ref().map(more::element);
        col()
            .id("preview-picture-pane")
            .size_full()
            .items_center()
            .justify_center()
            .gap(space(2.))
            .p(space(4.))
            .child(
                div().relative().flex_1().min_h_0().w_full().child(measuring).child(
                    div()
                        .absolute()
                        .size_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(frame),
                ),
            )
            .child(tools)
            .children(loupe)
            .children(menu)
            .into_any_element()
    }
}

/// The magnifier by the pointer: the pixels around it, and the color's name.
fn loupe_view(loupe: &Loupe, t: &theme::Tokens) -> impl IntoElement {
    let side = glint_model::num::nearest_f32(2 * RADIUS + 1) * CELL;
    let cells = loupe.cells.clone();
    let lens = canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let n = usize::try_from(2 * RADIUS + 1).unwrap_or(1);
            for (i, color) in cells.iter().enumerate() {
                let (x, y) = (
                    glint_model::num::nearest_f32(i % n),
                    glint_model::num::nearest_f32(i / n),
                );
                let cell = Bounds {
                    origin: point(bounds.origin.x + px(x * CELL), bounds.origin.y + px(y * CELL)),
                    size: size(px(CELL), px(CELL)),
                };
                window.paint_quad(fill(cell, rgb(*color)));
            }
            // The pixel under the pointer, outlined.
            let middle = Bounds {
                origin: point(
                    bounds.origin.x + px(glint_model::num::nearest_f32(RADIUS) * CELL),
                    bounds.origin.y + px(glint_model::num::nearest_f32(RADIUS) * CELL),
                ),
                size: size(px(CELL), px(CELL)),
            };
            window.paint_quad(outline(middle, white(), BorderStyle::Solid));
        },
    )
    .size(px(side));
    // Below the pointer near the top of the window, above it elsewhere.
    let below = loupe.at.y < px(140.);
    anchored()
        .position(loupe.at)
        .anchor(if below { Anchor::TopLeft } else { Anchor::BottomLeft })
        .snap_to_window()
        .child(
            col()
                .id("preview-loupe")
                .role(Role::Status)
                .aria_label(loupe.hex.clone())
                .test_support()
                .items_center()
                .gap(space(1.))
                .mt(if below { px(18.) } else { px(0.) })
                .mb(if below { px(0.) } else { px(14.) })
                .child(
                    div()
                        .rounded(theme::size::RADIUS)
                        .border_2()
                        .border_color(t.background)
                        .shadow_lg()
                        .overflow_hidden()
                        .bg(rgb(DARK_BACKDROP))
                        .child(lens),
                )
                .child(
                    row()
                        .gap(space(1.5))
                        .rounded_full()
                        .border_1()
                        .border_color(t.border)
                        .bg(t.popover)
                        .text_color(t.popover_foreground)
                        .px(space(2.))
                        .py(space(0.5))
                        .text_size(theme::size::XXS)
                        .font_weight(FontWeight::MEDIUM)
                        .font_family("Cascadia Mono")
                        .child(
                            div()
                                .size_2p5()
                                .rounded_full()
                                .border_1()
                                .border_color(t.border)
                                .bg(rgb(loupe.color)),
                        )
                        .child(loupe.hex.clone()),
                ),
        )
}

/// Cached 256×256 BGRA checkerboard tile so transparent image backdrops paint in a handful of textured quads
/// instead of thousands of per-cell `paint_quad` calls.
fn checker_tile(checks: Hsla) -> Arc<RenderImage> {
    const TILE: u32 = 256;
    let cell_px = glint_model::num::saturating_u32(CHECK);
    let c = Rgba::from(checks);
    // Straight-alpha BGRA matching GPUI's RenderImage pixel format.
    let on = [
        glint_model::num::saturating_u8((c.b.clamp(0., 1.) * 255.).round()),
        glint_model::num::saturating_u8((c.g.clamp(0., 1.) * 255.).round()),
        glint_model::num::saturating_u8((c.r.clamp(0., 1.) * 255.).round()),
        glint_model::num::saturating_u8((c.a.clamp(0., 1.) * 255.).round()),
    ];
    thread_local! {
        /// The last tile and the color it was made for, kept on the drawing thread so a frame takes no lock.
        static TILE_CACHE: RefCell<Option<([u8; 4], Arc<RenderImage>)>> = const { RefCell::new(None) };
    }
    TILE_CACHE.with(|slot| {
        let mut slot = slot.borrow_mut();
        if let Some((key, img)) = slot.as_ref()
            && *key == on
        {
            return img.clone();
        }
        let tile = image::RgbaImage::from_fn(TILE, TILE, |x, y| {
            if (y / cell_px + x / cell_px).is_multiple_of(2) {
                image::Rgba(on)
            } else {
                image::Rgba([0; 4])
            }
        });
        let image = Arc::new(RenderImage::new(vec![image::Frame::new(tile)]));
        if let Some((_, old)) = slot.replace((on, image.clone())) {
            retire(old);
        }
        image
    })
}
