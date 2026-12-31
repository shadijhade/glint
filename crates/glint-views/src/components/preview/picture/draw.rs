//! Drawing a picture: fitted, zoomed and moved about in its space, over what shows through it.

use super::loupe::Loupe;
use super::moves::Drag;
use super::tools::ENDS;
use super::{Backdrop, Load, PictureView, Ready, release_retired, retire};
use crate::components::menus::OpenMenu;
use crate::components::preview::on_page::following;
use crate::components::preview::room::Room;
use crate::components::preview::toolbar::percent_of;
use crate::components::preview::trouble::{Told, cant_show};
use crate::kit::prelude::*;
use crate::{t, theme};
use glint_model::num::{nearest_f32, saturating_i32, saturating_u8, saturating_u32};
use gpui_kit::{
    CursorStyle, MouseButton, MouseMoveEvent, ObjectFit, PinchEvent, RenderImage, ScrollEvent, canvas, fill, img, size,
};
use std::cell::RefCell;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// The size of a cell of the checks behind a see-through picture.
const CHECK: f32 = 8.;
/// Near black and white: what shows through a picture when the checks are off. (Not theme tokens: the
/// backdrop is a choice about the picture, not about the app.)
const DARK_BACKDROP: u32 = 0x09_09_0b;
const LIGHT_BACKDROP: u32 = 0xff_ff_ff;

/// Whether a check tile's paint failure has been noted: the crash log is one file for the process, and the
/// backdrop is painted again every frame while the atlas refuses.
static CHECKS_FAILURE_NOTED: AtomicBool = AtomicBool::new(false);

impl PictureView {
    /// The colors lens at `at` in the window. None off the picture, and until as many of its pixels are here as can be:
    /// it shows no averages of those that were left out.
    pub(super) fn loupe(&self, at: Point<Pixels>) -> Option<Loupe> {
        let Load::Ready(ready) = &self.load else { return None };
        let held = ready.held();
        if !held.is_enough_for(self.useful(ready.own, ready.viewport)) {
            return None;
        }
        let picture = if self.playback.is_some() && !ready.fitted.sharpest {
            &ready.sharper.as_ref()?.picture
        } else {
            self.shown_frame(ready)
        };
        Loupe::over(picture.get()?, self.placed()?, at)
    }

    /// What is in the picture's space, made for the room that this very frame has for it: while the pane is resized, the
    /// picture goes with its edge.
    fn in_space(cx: &Context<Self>) -> impl IntoElement + use<> {
        let view = cx.entity();
        fitted(move |bounds, window, cx| {
            let id = view.entity_id();
            view.update(cx, |view, cx| {
                let before = (view.space.replace(bounds), view.zoom, view.pan);
                view.follow_space(window);
                if before != (bounds, view.zoom, view.pan) {
                    // What is around it, such as how far it is zoomed, is told by the frame after this one. (GPUI drops
                    // a redraw asked for during a draw.)
                    window.on_next_frame(move |_, cx| cx.notify(id));
                }
                view.over_text = view.is_over_text(window.mouse_position());
                match &view.load {
                    Load::Ready(ready) => view.stage(ready, window, cx).into_any_element(),
                    _ => view.waiting.clone().into_any_element(),
                }
            })
        })
        .absolute()
        .size_full()
    }

    /// The picture's space with the picture in it. All of it takes the mouse, and the keyboard.
    fn stage(&self, ready: &Ready, window: &Window, cx: &Context<Self>) -> impl IntoElement + use<> {
        let t = theme::tokens(cx);
        let times = ready.viewport.times(self.zoom);
        let placed = ready.viewport.placed(times, self.pan);
        let can_move = ready.viewport.can_pan(times);
        let own = ready.own.size.map(f32::round);
        let held = match self.drag {
            Some(Drag::Text) => Some(CursorStyle::IBeam),
            Some(Drag::Picture(_)) => can_move.then_some(CursorStyle::ClosedHand),
            None => None,
        };
        let layer = |picture: &Picture| {
            let image = picture.get()?.clone();
            Some(
                img(image)
                    .object_fit(ObjectFit::Fill)
                    .absolute()
                    .left(placed.left())
                    .top(placed.top())
                    .w(placed.size.width)
                    .h(placed.size.height),
            )
        };
        // The smaller one stays under the sharper, which an old GPU has no room for: that draws nothing.
        let under = ready.sharper.as_ref().filter(|_| !ready.see_through);
        let under = under.and_then(|_| layer(&ready.fitted.picture));
        let behind = ready.see_through.then(|| {
            let seen = placed.intersect(&Bounds::new(Point::default(), self.space.get().size));
            backdrop_layer(self.backdrop, t.muted)
                .left(seen.left())
                .top(seen.top())
                .w(seen.size.width)
                .h(seen.size.height)
        });
        div()
            .id("preview-picture")
            .role(Role::Image)
            .aria_label(t!("Picture: {name}", name = self.entry.name.clone()))
            .aria_description(t!(
                "Zoom {n}%, {w} × {h}",
                n = percent_of(times),
                w = own.width,
                h = own.height
            ))
            .test_support()
            .track_focus(&self.focus)
            .relative()
            .size_full()
            .overflow_hidden()
            .map(|stage| match () {
                () if self.colors => stage.cursor_crosshair(),
                () if self.over_text => stage.cursor_text(),
                () if can_move => stage.cursor_grab(),
                () => stage,
            })
            .on_scroll(cx.listener(|this, event: &ScrollEvent, _, cx| this.on_wheel(event, cx)))
            .on_pinch(cx.listener(|this, event: &PinchEvent, _, cx| this.on_pinch(event, cx)))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_pointer_down))
            // The keyboard stays where it is.
            .on_mouse_down(MouseButton::Right, |_, window, _| window.prevent_default())
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| this.on_pointer_over(event, cx)))
            .on_hover(cx.listener(|this, over: &bool, _, cx| this.on_hover(*over, cx)))
            .children(behind)
            .children(under)
            .children(layer(self.shown_frame(ready)))
            .children(self.text_layer(placed, window, t))
            .child(following(held, Self::on_pointer_move, Self::let_go, cx))
            .children(focus_ring(&self.focus, window, cx))
    }
}

/// What is painted behind the picture: a flat color, or the checkerboard that shows through transparency.
fn backdrop_layer(backdrop: Backdrop, checks: Hsla) -> impl IntoElement + Styled {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| match backdrop {
            Backdrop::Dark => window.paint_quad(fill(bounds, rgb(DARK_BACKDROP))),
            Backdrop::Light => window.paint_quad(fill(bounds, rgb(LIGHT_BACKDROP))),
            Backdrop::Checks => {
                let tile_img = checker_tile(checks);
                let tile_px = px(256.);
                let cols = saturating_i32((f32::from(bounds.size.width) / 256.).ceil());
                let rows = saturating_i32((f32::from(bounds.size.height) / 256.).ceil());
                for row in 0..rows {
                    for col in 0..cols {
                        let tile_bounds = Bounds {
                            origin: point(
                                bounds.origin.x + tile_px * nearest_f32(col),
                                bounds.origin.y + tile_px * nearest_f32(row),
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
}

impl Render for PictureView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        release_retired(window);
        self.measure(window);
        self.keep_sharp(window, cx);
        self.sync_playback(window, cx);
        let (tools, copy) = match &self.load {
            Load::Failed(trouble) => {
                let told = Told::new(trouble).or_again(cx.listener(|this, _, window, cx| this.again(window, cx)));
                let offer = trouble.lacks().and_then(|_| self.stet_offer(cx));
                return cant_show(&self.entry, told, cx).children(offer).into_any_element();
            }
            Load::Loading => (None, None),
            Load::Ready(ready) => {
                let copy = self.copy_button(ready, window, cx);
                let (tools, in_row) = self.tools(ready, window, cx);
                self.in_row = in_row;
                (Some(tools), copy)
            }
        };
        let copy = copy.map(|copy| self.room.over_the_corner(copy, window, cx));
        let loupe = self.pointer.and_then(|at| self.loupe(at));
        let little = self.room.is_little(cx);
        // Quick Look's box has the picture's shape: the picture goes to its edges, and the tools are alone in their row.
        let to_the_edge = self.room.is_quick_looks();
        // As tall while the picture is read as with the tools in it, for the space to be measured once.
        let tools = if little {
            let over = tools.map(|tools| div().h(space(6.)).child(tools));
            over.map(|tools| self.room.over_the_foot(tools, window, cx).into_any_element())
        } else {
            let row = div().flex_none().w_full().h(space(6.)).children(tools);
            let row = row.when(to_the_edge, |row| row.px(space(ENDS)).mb(space(1.5)));
            Some(row.into_any_element())
        };
        let (gap, padding) = match () {
            () if to_the_edge => (1.5, 0.),
            () if little => (2., 1.5),
            () => (2., 4.),
        };
        Room::around(col())
            .id("preview-picture-pane")
            .size_full()
            .gap(space(gap))
            .p(space(padding))
            .on_key_down(cx.listener(Self::on_key_down))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .child(Self::in_space(cx))
                    .children(copy),
            )
            .children(tools)
            .children(loupe.map(|loupe| loupe.draw(cx)))
            .children(self.menu.as_ref().map(OpenMenu::layer))
            .into_any_element()
    }
}

/// Cached 256×256 BGRA checkerboard tile so transparent image backdrops paint in a handful of textured quads
/// instead of thousands of per-cell `paint_quad` calls.
fn checker_tile(checks: Hsla) -> Arc<RenderImage> {
    const TILE: u32 = 256;
    let cell_px = saturating_u32(CHECK);
    let c = Rgba::from(checks);
    // Straight-alpha BGRA matching GPUI's RenderImage pixel format.
    let on = [
        saturating_u8((c.b.clamp(0., 1.) * 255.).round()),
        saturating_u8((c.g.clamp(0., 1.) * 255.).round()),
        saturating_u8((c.r.clamp(0., 1.) * 255.).round()),
        saturating_u8((c.a.clamp(0., 1.) * 255.).round()),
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
