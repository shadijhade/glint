//! The body of the grid: the tiles in their rows, the pointer listeners over them and the marquee.

use super::photos;
use super::{
    Context, DispatchPhase, FileGrid, FileGridEvent, HitboxBehavior, InteractiveElement, IntoElement, Measured,
    MouseButton, MouseMoveEvent, MouseUpEvent, NameClick, ParentElement, PathBuf, PinchEvent, Pixels, Point, Rc, Role,
    ScrollEvent, ScrollableElement, SortKey, StatefulInteractiveElement, Styled, TestSupportExt, Thumb, Tiling, Window,
    autoscroll, canvas, div, empty, px, settle, theme, tile, uniform_list,
};
use crate::components::file_list::gone;
use crate::components::group_titles::{self, TitleMenu, TitleState};
use crate::i18n;
use crate::kit::prelude::*;

impl FileGrid {
    /// The tiles, and over them what a folder with none says, the marquee and the pointer taps.
    pub(super) fn body(
        &self,
        frame: &Rc<tile::Frame>,
        empty: Option<empty::Empty>,
        m: &Measured,
        by: SortKey,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let thumb = Thumb::of(&self.scroll, window, cx);
        let in_view = m.tiling.lines_in(self.scroll_top(), m.body_height);
        let (first, page) = (m.tiling.first_at(self.scroll_top()), m.tiling.items_in(in_view).len());
        let whereabouts = thumb.label(&frame.rows, first, page.max(1), by, cx);
        let scope = frame.place;
        let list = match &m.tiling {
            Tiling::Even { .. } => self.even_rows(frame, m).into_any_element(),
            Tiling::Wall(_) | Tiling::Parts(_) => {
                let scroll = self.scroll.0.borrow().base_handle.clone();
                let (grid, titled) = (cx.weak_entity(), frame.clone());
                let title = move |group: usize, _: &mut Window, cx: &mut App| {
                    grid.update(cx, |_, cx| Self::group_title(&titled, group, cx)).ok()?
                };
                photos::placed(frame.clone(), scroll, title).into_any_element()
            }
        };
        // How a folder's tiles arrive is the pane's stage's to say (`crate::stage`): into a folder, out of one. A
        // change of their size is the grid's own: only the tiles zoom, under a header that stays.
        let list = crate::stage::stage(&self.zooming, self.zoom_cue.clone(), list);

        div()
            .id("file-grid-body")
            .test_support()
            .relative()
            .flex_1()
            .min_h_0()
            .child(
                div()
                    .id("file-grid")
                    .role(Role::ListBox)
                    .aria_label(scope.name())
                    .aria_size_of_set(frame.rows.len())
                    .test_support()
                    .size_full()
                    .on_mouse_down(MouseButton::Left, cx.listener(FileGrid::background_down))
                    .on_mouse_down(MouseButton::Right, cx.listener(FileGrid::background_down))
                    .on_mouse_down(MouseButton::Middle, cx.listener(FileGrid::background_down))
                    .on_mouse_up(
                        MouseButton::Right,
                        cx.listener(|_, event: &MouseUpEvent, _, cx| {
                            cx.emit(FileGridEvent::BackgroundContextMenu {
                                position: event.position,
                                shift: event.modifiers.shift,
                            });
                        }),
                    )
                    .child(list),
            )
            .vertical_scrollbar(&thumb)
            .children(whereabouts)
            .child(self.type_ahead.clone())
            .children(empty.map(|empty| {
                let tab = self.explorer.read(cx).pane_tab_id(self.pane);
                div().absolute().inset_0().child(empty::view(&empty, tab, cx))
            }))
            .children(self.marquee_rect(theme::tokens(cx)))
            .children(self.title_menu.as_ref().map(TitleMenu::layer))
            .child(self.taps(m.width, m.body_height, cx))
            // The middle button's scrolling: its mark, and the window's pointer while it lasts.
            .children(
                self.autoscroll
                    .as_ref()
                    .map(|scroll| autoscroll::layer(scroll, cx.weak_entity(), cx)),
            )
    }

    /// The title of the group `group` of the rows of `frame`.
    fn group_title(frame: &tile::Frame, group: usize, cx: &mut Context<Self>) -> Option<AnyElement> {
        let header = frame.rows.headers().get(group)?;
        let marks = (&frame.selection, frame.focus_at);
        let state = TitleState::of(&frame.rows, header, marks, frame.inactive);
        let t = theme::tokens(cx).clone();
        Some(group_titles::title(header, group, state, space(3.), &t, cx))
    }

    /// The rows of tiles that are all alike, and under them the tiles that went.
    fn even_rows(&self, frame: &Rc<tile::Frame>, m: &Measured) -> impl IntoElement + use<> {
        let rows = uniform_list("file-grid-rows", m.tiling.rows(), {
            let frame = frame.clone();
            move |range, window, cx| tile::rows_in(&frame, range, window, cx)
        })
        .track_scroll(&self.scroll)
        .size_full()
        .map(|list| {
            if i18n::is_rtl() {
                list.pl(px(m.gutter))
            } else {
                list.pr(px(m.gutter))
            }
        });
        div().size_full().relative().child(self.gone(frame)).child(rows)
    }

    /// The layer under the tiles that draws the ones that went.
    fn gone(&self, frame: &tile::Frame) -> impl IntoElement + use<> {
        let (gone, along) = frame.settle.as_ref().map_or((Vec::new(), (1., 0.)), |(settle, along)| {
            (settle.gone().to_vec(), (*along, settle.down(*along)))
        });
        let rtl = i18n::is_rtl();
        gone::layer(&self.settle.painted, &self.scroll, gone, move |gone, place| {
            settle::going(gone, along, place, rtl)
        })
    }

    /// The middle button went down at `at`, on a tile of `opens` (the folder or archive its click opens in a new
    /// tab) or of nothing to open, or on the empty part: the body scrolls with it.
    pub(super) fn middle_down(
        &mut self,
        opens: Option<PathBuf>,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let handle = self.scroll.0.borrow().base_handle.clone();
        autoscroll::press(self, at, opens, handle, window, cx);
    }

    /// The marquee being dragged, as a rectangle over the body (clipped to it): from where it started in the
    /// content, so it stays with the tiles as the body scrolls, to the pointer.
    fn marquee_rect(&self, tokens: &theme::Tokens) -> Option<impl IntoElement> {
        let marquee = self.marquee.as_ref().filter(|marquee| marquee.shown)?;
        let body = self.body.get();
        let (width, height) = (f32::from(body.size.width), f32::from(body.size.height));
        let end = self.content_point(marquee.pointer);
        let (left, right) = (marquee.start.x.min(end.x), marquee.start.x.max(end.x));
        let top = marquee.start.y.min(end.y) - self.scroll_top();
        let bottom = marquee.start.y.max(end.y) - self.scroll_top();
        // Kept to the body, so it neither draws over the header nor grows past the window.
        let (left, right) = (left.clamp(0.0, width), right.clamp(0.0, width));
        let (top, bottom) = (top.clamp(0.0, height), bottom.clamp(0.0, height));
        // An accent outline over a faint accent fill.
        let mark = div()
            .id("file-grid-marquee")
            .test_support()
            .absolute()
            .left(px(left))
            .top(px(top))
            .w(px(right - left))
            .h(px(bottom - top))
            .rounded(theme::size::RADIUS_SM)
            .border_1()
            .border_color(tokens.primary.opacity(0.8))
            .bg(tokens.primary.opacity(0.15));
        Some(div().absolute().inset_0().overflow_hidden().child(mark))
    }

    /// An invisible element over the body that measures it and listens to the window's pointer: the width and
    /// height for the layout, the Ctrl+wheel (which must be taken before the list scrolls with it) and the pinch
    /// where nothing drawn in front of the grid takes them, and the button going up anywhere after a press.
    fn taps(&self, drawn_width: f32, drawn_height: f32, cx: &mut Context<Self>) -> impl IntoElement {
        let view = cx.entity().downgrade();
        let body = self.body.clone();
        let busy = self.busy.clone();
        let name_click = self.name_click.clone();
        canvas(
            // Where the zoom is the grid's: not under what is drawn in front of it (Quick Look, a menu).
            |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |bounds, hitbox, window, cx| {
                let was = body.replace(bounds);
                let size_changed = (f32::from(bounds.size.width) - drawn_width).abs() > 0.5
                    || (f32::from(bounds.size.height) - drawn_height).abs() > 0.5;
                if size_changed || was.origin != bounds.origin {
                    // The grid was laid out for another size: draw it again for this one.
                    let view = view.clone();
                    window.defer(cx, move |_, cx| {
                        view.update(cx, |_, cx| cx.notify()).ok();
                    });
                }
                NameClick::hear_presses(&name_click, window);
                let moved = view.clone();
                let moving = busy.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase == DispatchPhase::Bubble && moving.get() {
                        moved.update(cx, |this, cx| this.pointer_moved(event, cx)).ok();
                    }
                });
                let released = view.clone();
                let pressing = busy.clone();
                window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                    if phase == DispatchPhase::Capture && pressing.get() {
                        released
                            .update(cx, |this, cx| this.pointer_released(event, window, cx))
                            .ok();
                    }
                });
                let (wheeled, grid) = (view.clone(), hitbox.id);
                window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
                    // Only an active listener can stop the list scrolling too: the capture phase comes first.
                    if phase == DispatchPhase::Capture && event.modifiers.control && grid.should_handle_scroll(window) {
                        wheeled.update(cx, |this, cx| this.ctrl_wheel(event, cx)).ok();
                        cx.stop_propagation();
                    }
                });
                let pinched = view;
                // Tested as the wheel is: hover would say no while the keyboard was used last.
                window.on_mouse_event(move |event: &PinchEvent, phase, window, cx| {
                    if phase == DispatchPhase::Capture && grid.should_handle_scroll(window) {
                        pinched.update(cx, |this, cx| this.pinched(event, cx)).ok();
                        cx.stop_propagation();
                    }
                });
            },
        )
        .absolute()
        .inset_0()
    }
}
