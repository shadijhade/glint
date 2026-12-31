//! What is drawn on: the drawing in the colors of the look, and over it what helps to draw, such as the cells of a grid,
//! the lines of a symmetry and the dots that something is sized by. It is a picture, so it is the same way round in a
//! language that is read from the right.

use super::hands::Grip;
use super::{CONTEXT, DoAgain, Pad, TakeBack};
use crate::components::settings::widgets;
use crate::components::style::own;
use crate::components::style::paint::Paint as Part;
use crate::components::style::point::{DOT, dot, holds};
use crate::drops;
use crate::kit::prelude::*;
use crate::platform::dragdrop::{Answer, Under, are_promised};
use crate::plugins::page::surface::put_at;
use crate::theme::Ground;
use crate::{art, t, theme};
use glint_model::num::nearest_f32;
use glint_model::style::craft::pad::{Area, Board, Corner, Dye, Ends, Loop, Paint, Shape, Spot, Symmetry, Tool, Way};
use glint_model::style::{Color, Ink};
use gpui_kit::{ExternalPaths, FillOptions, FillRule, LineCap, LineJoin, Path, PathStyle, StrokeOptions, fill};
use std::cell::Cell;
use std::path::{Path as FilePath, PathBuf};
use std::rc::Rc;

/// How high the board is at most in the panel, in pixels.
const HIGHEST: f32 = 320.;
/// How far the board over the window stays from its edges.
const MARGIN: Pixels = px(48.);
/// How far over the chosen shape the dot is that it is turned by.
const TURN_AT: Pixels = px(24.);
/// The smallest cell of a grid that is drawn, in pixels.
const SMALLEST: f32 = 4.;

/// Where a drawing is on the screen.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Fits {
    on: Bounds<Pixels>,
    view: Area,
    /// How many pixels of the screen one of the window is.
    scale: f32,
}

impl Fits {
    /// How many pixels one unit of the drawing is.
    fn by(self) -> f32 {
        f32::from(self.on.size.width) / nearest_f32(self.view.wide)
    }

    fn seen(self, (x, y): Spot) -> Point<Pixels> {
        let by = self.by();
        let at = |at: f64, from: f64| px(nearest_f32(at - from) * by);
        self.on.origin + point(at(x, self.view.left), at(y, self.view.top))
    }

    /// [`Self::seen`] at the edge of a pixel of the screen, for what has sharp sides.
    fn sharp(self, spot: Spot) -> Point<Pixels> {
        let to_edge = |at: Pixels| px((f32::from(at) * self.scale).round() / self.scale);
        self.seen(spot).map(to_edge)
    }
}

/// One place of a shape as triangles.
struct Cut {
    fill: Option<Path<Pixels>>,
    line: Option<Path<Pixels>>,
}

impl Cut {
    fn of(place: &[Loop], shape: &Shape, fits: Fits) -> Self {
        let rule = if shape.has_holes {
            FillRule::EvenOdd
        } else {
            FillRule::NonZero
        };
        let fill = shape.fill.and_then(|_| {
            cut(
                place,
                PathStyle::Fill(FillOptions::default().with_fill_rule(rule)),
                shape,
                fits,
            )
        });
        let line = shape.line.and_then(|_| {
            let (cap, join) = match shape.ends {
                Ends::Round => (LineCap::Round, LineJoin::Round),
                Ends::Flat => (LineCap::Butt, LineJoin::Miter),
            };
            let thick = nearest_f32(shape.thick) * fits.by();
            let line = StrokeOptions::default().with_line_width(thick);
            cut(
                place,
                PathStyle::Stroke(line.with_line_cap(cap).with_line_join(join)),
                shape,
                fits,
            )
        });
        Self { fill, line }
    }
}

/// `place` of `shape` as triangles.
fn cut(place: &[Loop], style: PathStyle, shape: &Shape, fits: Fits) -> Option<Path<Pixels>> {
    let seen = |spot: Spot| {
        if shape.is_crisp {
            fits.sharp(spot)
        } else {
            fits.seen(spot)
        }
    };
    let mut path = PathBuilder::default().with_style(style);
    for one in place {
        path.move_to(seen(one.from));
        for way in &one.ways {
            match *way {
                Way::Straight(to) => path.line_to(seen(to)),
                Way::Bent(leaves, comes, to) => path.cubic_bezier_to(seen(to), seen(leaves), seen(comes)),
            }
        }
        if one.is_closed {
            path.close();
        }
    }
    path.build().ok()
}

/// The shapes of a board as triangles, which are made once for where they are drawn.
#[derive(Default)]
pub(super) struct Cuts {
    fits: Option<Fits>,
    all: Vec<(Shape, Vec<Cut>)>,
}

impl Cuts {
    /// Those of `shape`, which is the `nth` one.
    fn of(&mut self, nth: usize, shape: &Shape) -> &[Cut] {
        let Some(fits) = self.fits else {
            return &[];
        };
        if self.all.get(nth).is_none_or(|(of, _)| of != shape) {
            let made = shape.places.iter().map(|place| Cut::of(place, shape, fits));
            let made = (shape.clone(), made.collect());
            self.all.truncate(nth);
            self.all.push(made);
        }
        self.all.get(nth).map_or(&[], |(_, cuts)| cuts)
    }

    /// They are drawn there now.
    fn go_to(&mut self, fits: Fits) {
        if self.fits != Some(fits) {
            self.fits = Some(fits);
            self.all.clear();
        }
    }
}

/// How far a place is on `view`, as a share of its sides.
fn share(view: Area, (x, y): Spot) -> (f32, f32) {
    (
        nearest_f32((x - view.left) / view.wide),
        nearest_f32((y - view.top) / view.high),
    )
}

/// A box over `area` of the drawing.
fn over(view: Area, area: Area) -> Div {
    let ((left, top), (right, foot)) = (share(view, (area.left, area.top)), share(view, area.far()));
    div()
        .absolute()
        .left(relative(left))
        .top(relative(top))
        .w(relative(right - left))
        .h(relative(foot - top))
}

/// A line over the board, from side to side or from the top to the foot, at this share of the way.
fn across(view: Area, at: f32, is_down: bool, color: Hsla, dot: f64) -> Div {
    let line = div().absolute().bg(color);
    let share = |long: f64| relative(at * nearest_f32(dot / long));
    if is_down {
        line.top_0().bottom_0().w(px(1.)).left(share(view.wide))
    } else {
        line.left_0().right_0().h(px(1.)).top(share(view.high))
    }
}

/// The first of `files` that can be a drawing. One that another program has yet to make can't be read.
fn drawing_of(files: &[PathBuf]) -> Option<PathBuf> {
    let is_svg = |file: &&PathBuf| {
        let ending = FilePath::new(file).extension();
        ending.is_some_and(|ending| ending.eq_ignore_ascii_case("svg"))
    };
    files.iter().find(is_svg).filter(|_| !are_promised(files)).cloned()
}

impl Pad {
    /// The color that a drawing has of its own, for the kind of folder or file that it is drawn for.
    fn own(cx: &App) -> Color {
        theme::as_color(theme::tokens(cx).primary)
    }

    /// The color of `dye` in the window.
    pub(super) fn color_of(dye: Dye, cx: &App) -> Hsla {
        let role = |role| theme::as_color(theme::ink(Ink::Of(role), cx));
        theme::of_color(dye.color(Self::own(cx), role))
    }

    /// The board in the panel, as wide as there is room.
    pub(super) fn small(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let view = self.now().view;
        let ratio = nearest_f32(view.wide / view.high);
        self.board(window, cx)
            .w_full()
            .max_w(px(HIGHEST * ratio))
            .aspect_ratio(ratio)
            .into_any_element()
    }

    /// The board, as large as fits into `room`.
    fn large(&self, room: Size<Pixels>, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let view = self.now().view;
        let ratio = nearest_f32(view.wide / view.high);
        let wide = room.width.min(room.height * ratio).max(px(1.));
        self.board(window, cx)
            .flex_none()
            .w(wide)
            .h(wide / ratio)
            .into_any_element()
    }

    fn board(&self, window: &Window, cx: &mut Context<Self>) -> impl Styled + IntoElement + use<> {
        let t = theme::tokens(cx).clone();
        let has_keys = self.keyboard.is_focused(window) && window.last_input_was_keyboard();
        let name = match self.chosen {
            Some(nth) => t!(
                // For translators: what is chosen on a drawing, for a screen reader: "Shape 3 of 12".
                "Shape {n} of {count}",
                n = glint_model::format::format_count(nth + 1),
                count = glint_model::format::format_count(self.now().shapes.len())
            ),
            None => t!("Your drawing"),
        };
        let cursor = if self.tool == Tool::Select {
            CursorStyle::Arrow
        } else {
            CursorStyle::Crosshair
        };
        let paper = div()
            .absolute()
            .inset_0()
            .overflow_hidden()
            .rounded(theme::size::RADIUS_SM)
            .ground(Ground::from(Part::Window.now(cx)), theme::size::RADIUS_SM.now())
            .children(self.painted(cx))
            .children(self.helps(has_keys, &t));
        let edge = div()
            .absolute()
            .inset_0()
            .rounded(theme::size::RADIUS_SM)
            .border_1()
            .border_color(t.border);
        let area = self.area.clone();
        let id = cx.entity_id();
        let notes = canvas(
            move |bounds, window, _| {
                if area.replace(bounds).size != bounds.size {
                    // What goes by how large it is was drawn for another size.
                    window.on_next_frame(move |_, cx| cx.notify(id));
                }
            },
            |_, (), _, _| {},
        );
        let board = div()
            .id("pad-board")
            .role(Role::Canvas)
            .aria_label(name)
            .test_support()
            .key_context(CONTEXT)
            .track_focus(&self.keyboard)
            .relative()
            .cursor(cursor)
            .on_mouse_down(MouseButton::Left, cx.listener(Self::press))
            .on_key_down(cx.listener(Self::key))
            .on_action(cx.listener(|this, _: &TakeBack, _, cx| this.goes_back(true, cx)))
            .on_action(cx.listener(|this, _: &DoAgain, _, cx| this.goes_back(false, cx)))
            .child(notes.absolute().inset_0())
            .child(holds(self.held.is_some(), Self::dragged, Self::lets_go_of, cx))
            .child(paper)
            .child(edge)
            .children(self.handles(cx))
            .children(focus_ring(&self.keyboard, window, cx));
        Self::takes_files(board, &t, cx)
    }

    /// `board`, which takes an SVG file that is dropped on it.
    fn takes_files<E: InteractiveElement>(board: E, t: &theme::Tokens, cx: &mut Context<Self>) -> E {
        let tinted = t.primary.opacity(0.1);
        board
            .drag_over::<ExternalPaths>(move |style, files, _, _| match drawing_of(files.paths()) {
                Some(_) => style.bg(tinted),
                None => style,
            })
            .on_drag_move(cx.listener(|_, event: &DragMoveEvent<ExternalPaths>, _, cx| {
                if drops::are_over(event) {
                    let answer = drawing_of(drops::dragged(event)).map_or(Answer::Refuse, |_| {
                        // For translators: what is said beside the pointer while a picture file is held over a drawing pad.
                        let words = t!("Draw on this").to_string();
                        Answer::Accept(Under {
                            copy: words.clone(),
                            moves: words,
                            ..Under::default()
                        })
                    });
                    drops::answer(cx, answer);
                }
            }))
            .on_drop(cx.listener(|_, files: &ExternalPaths, window, cx| {
                if let Some(file) = drawing_of(files.paths()) {
                    let this = cx.weak_entity();
                    own::open(file, window, cx, move |drawing, _, cx| {
                        this.update(cx, |this, cx| this.takes_in(drawing, cx)).ok();
                    });
                }
            }))
    }

    /// The drawing as it is now.
    fn painted(&self, cx: &App) -> Vec<AnyElement> {
        let board = self.seen();
        let mut all = Vec::new();
        if let Some(under) = &board.under {
            // It is drawn in the middle of a square.
            let area = self.area.get().size;
            let side = area.width.max(area.height);
            let drawn = art::fitted(under, side, theme::tokens(cx).primary, None, cx);
            all.extend(drawn.map(|drawn| {
                drawn
                    .absolute()
                    .left((area.width - side) / 2.)
                    .top((area.height - side) / 2.)
                    .into_any_element()
            }));
        }
        let ink = |paint: Paint| Self::color_of(paint.dye, cx).opacity(f32::from(paint.much.get()) / 100.);
        let inks = board
            .shapes
            .iter()
            .map(|shape| (shape.fill.map(ink), shape.line.map(ink)));
        let inks: Rc<[_]> = inks.collect();
        let count = board.shapes.len();
        let behind = board.mark.map_or(count, |mark| mark.over.min(count));
        all.push(self.shapes(&board, &inks, 0..behind));
        if let Some(mark) = board.mark {
            let color = mark.paint.map_or_else(|| theme::tokens(cx).foreground, ink);
            let sign = icon(IconName::Star).size_full().text_color(color);
            all.push(over(board.view, mark.area).child(sign).into_any_element());
            all.push(self.shapes(&board, &inks, behind..count));
        }
        all
    }

    /// Some of the shapes.
    fn shapes(
        &self,
        board: &Rc<Board>,
        inks: &Rc<[(Option<Hsla>, Option<Hsla>)]>,
        which: std::ops::Range<usize>,
    ) -> AnyElement {
        let (board, inks, cuts) = (board.clone(), inks.clone(), self.cuts.clone());
        canvas(
            |_, _, _| {},
            move |on, (), window, _| {
                let mut cuts = cuts.borrow_mut();
                cuts.go_to(Fits {
                    on,
                    view: board.view,
                    scale: window.scale_factor(),
                });
                for nth in which {
                    let Some((shape, (fill, line))) = board.shapes.get(nth).zip(inks.get(nth).copied()) else {
                        continue;
                    };
                    for cut in cuts.of(nth, shape) {
                        for (path, color) in [(&cut.fill, fill), (&cut.line, line)] {
                            if let Some((path, color)) = path.clone().zip(color) {
                                window.paint_path(path, color);
                            }
                        }
                    }
                }
            },
        )
        .absolute()
        .inset_0()
        .into_any_element()
    }

    /// Whether the cells of the grid are seen.
    fn has_grid(&self) -> bool {
        match self.tool {
            Tool::Pixels => true,
            Tool::Fill | Tool::Rubber => glint_model::style::craft::pad::count_in(&self.now()).is_some(),
            _ => false,
        }
    }

    /// What is seen over the drawing while it is drawn on: cells, lines, and the cell that the keyboard is on where that is
    /// what the board `has`.
    fn helps(&self, has_keys: bool, t: &theme::Tokens) -> Vec<AnyElement> {
        let (board, dot) = (self.now(), self.dot());
        let (view, grid) = (board.view, self.hand.grid(&board));
        let mut all = Vec::new();
        let cell = nearest_f32(grid.area((0, 0)).wide / dot);
        if self.has_grid() && cell >= SMALLEST {
            all.push(cells(grid.sides(), cell, t.foreground.opacity(0.14)));
        }
        if self.tool.makes() && self.hand.symmetry != Symmetry::Off {
            let lines = self.hand.symmetry.lines(view, self.hand.times);
            all.push(lines_of(view, lines, t.primary.opacity(0.45)));
        }
        let line = t.primary.opacity(0.8);
        let snapped = [(self.snap.across, true), (self.snap.down, false)];
        let snapped = snapped.into_iter().filter_map(|(at, is_down)| Some((at?, is_down)));
        all.extend(snapped.map(|(at, is_down)| across(view, at, is_down, line, dot).into_any_element()));
        if has_keys && self.has_cell() {
            let cell = over(view, grid.area(self.cell)).id("pad-cell").test_support();
            all.push(cell.border_2().border_color(t.ring).into_any_element());
        }
        all
    }

    /// The dots that what is chosen is sized and turned by, and the corners of a path.
    fn handles(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let t = theme::tokens(cx).clone();
        let board = self.seen();
        let mut all: Vec<AnyElement> = self
            .corners
            .iter()
            .enumerate()
            .map(|(nth, corner)| corner_dot(&board, nth, corner, &t))
            .collect();
        let shape = self.chosen.and_then(|nth| board.shapes.get(nth));
        let is_shape = shape.is_some();
        let Some(area) = shape.map_or_else(|| self.boxed(), Shape::area) else {
            return all;
        };
        let round = over(board.view, area)
            .border_1()
            .border_dashed()
            .border_color(t.primary);
        if self.tool != Tool::Select {
            all.push(round.opacity(0.6).into_any_element());
            return all;
        }
        let corners = [(false, false), (true, false), (false, true), (true, true)];
        let sizes = corners.into_iter().enumerate().map(|(nth, (right, foot))| {
            let cursor = if right == foot {
                CursorStyle::ResizeUpLeftDownRight
            } else {
                CursorStyle::ResizeUpRightDownLeft
            };
            let at = (if right { 1. } else { 0. }, if foot { 1. } else { 0. });
            let grabs = Self::grabs(Grip::Corner(right, foot), cx);
            let dot = dot(("pad-size", nth), t!("Size"), cursor, cx).on_mouse_down(MouseButton::Left, grabs);
            put_at(dot, px(DOT), at, Point::default()).test_support()
        });
        let sizes: Vec<_> = sizes.collect();
        let turns = is_shape.then(|| {
            let dot = dot("pad-turn", t!("Turn"), CursorStyle::ClosedHand, cx)
                .on_mouse_down(MouseButton::Left, Self::grabs(Grip::Turn, cx));
            put_at(dot, px(DOT), (0.5, 0.), point(px(0.), -TURN_AT)).test_support()
        });
        all.push(round.children(sizes).children(turns).into_any_element());
        all
    }
}

/// The lines between so many cells, each `side` pixels long.
fn cells((wide, high): (u16, u16), side: f32, color: Hsla) -> AnyElement {
    canvas(
        |_, _, _| {},
        move |on, (), window, _| {
            for nth in 1..wide {
                let at = on.origin + point(px(f32::from(nth) * side), px(0.));
                window.paint_quad(fill(Bounds::new(at, size(px(1.), on.size.height)), color));
            }
            for nth in 1..high {
                let at = on.origin + point(px(0.), px(f32::from(nth) * side));
                window.paint_quad(fill(Bounds::new(at, size(on.size.width, px(1.))), color));
            }
        },
    )
    .absolute()
    .inset_0()
    .into_any_element()
}

/// The `lines` of a symmetry.
fn lines_of(view: Area, lines: Vec<(Spot, Spot)>, color: Hsla) -> AnyElement {
    canvas(
        |_, _, _| {},
        move |on, (), window, _| {
            let fits = Fits { on, view, scale: 1. };
            let mut path = PathBuilder::stroke(px(1.));
            for (from, to) in lines {
                path.move_to(fits.seen(from));
                path.line_to(fits.seen(to));
            }
            if let Ok(path) = path.build() {
                window.paint_path(path, color);
            }
        },
    )
    .absolute()
    .inset_0()
    .into_any_element()
}

/// The corner `nth` of a path that is being set. The first one is larger: a press on it closes the path.
fn corner_dot(board: &Board, nth: usize, corner: &Corner, t: &theme::Tokens) -> AnyElement {
    let side = px(if nth == 0 { 11. } else { 7. });
    let dot = div()
        .id(("pad-corner", nth))
        .test_support()
        .absolute()
        .size(side)
        .rounded_full()
        .bg(t.background)
        .border_2()
        .border_color(t.primary);
    put_at(dot, side, share(board.view, corner.at), Point::default()).into_any_element()
}

/// The board over the window, as large as fits there.
pub(in crate::plugins::page) struct Large {
    pad: Entity<Pad>,
    /// How large what it lies over was in the last frame.
    room: Rc<Cell<Size<Pixels>>>,
    _heard: Subscription,
}

impl Large {
    pub(in crate::plugins::page) fn new(pad: Entity<Pad>, window: &Window, cx: &mut Context<Self>) -> Self {
        Self {
            room: Rc::new(Cell::new(window.viewport_size())),
            _heard: cx.observe(&pad, |_, _, cx| cx.notify()),
            pad,
        }
    }
}

impl Render for Large {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let ground = theme::tokens(cx).background.opacity(0.94);
        let (room, id) = (self.room.clone(), cx.entity_id());
        let fits = self.room.get().map(|side| side - MARGIN * 2.);
        let board = self.pad.update(cx, |pad, cx| pad.large(fits, window, cx));
        let pad = self.pad.downgrade();
        let done = widgets::primary_button("pad-done", t!("Done"), None).on_click(move |_, window, cx| {
            pad.update(cx, |pad, cx| pad.enlarges(false, window, cx)).ok();
        });
        let notes = canvas(
            move |bounds, window, _| {
                if room.replace(bounds.size) != bounds.size {
                    window.on_next_frame(move |_, cx| cx.notify(id));
                }
            },
            |_, (), _, _| {},
        );
        div()
            .id("pad-large")
            .test_support()
            .absolute()
            .inset_0()
            .occlude()
            .bg(ground)
            .flex()
            .items_center()
            .justify_center()
            .child(notes.absolute().inset_0())
            .child(board)
            .child(div().absolute().top(space(2.)).right(space(2.)).child(done))
    }
}
