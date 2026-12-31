//! What a picture of the window is drawn with: fills, lines, words and signs, and what is made of elements.
//!
//! All of it is given where it is in a window that is read from the left to the right, in that window's own pixels.
//! Where the language is read from the right, the brush draws it the other way round.

use crate::kit::prelude::*;
use crate::kit::rtl_line;
use crate::theme::glass::{self, Pane};
use crate::theme::{self, Outfit, Region, Tokens, region};
use crate::{art, i18n};
use gpui_kit::{
    CornerShape, FontFeatures, GlassMaterial, Result, ShapedLine, TextRun, TransformationMatrix, TruncateFrom, quad,
};
use std::cell::RefCell;
use std::collections::HashMap;
use std::mem;
use std::sync::Arc;

type ShapedKey = (
    SharedString,
    SharedString,
    u32,
    u32,
    [u32; 4],
    Option<u32>,
    u32,
    bool,
    u32,
);

const MAX_SHAPED: usize = 1024;

thread_local! {
    static SHAPED: RefCell<HashMap<ShapedKey, Arc<ShapedLine>>> = RefCell::new(HashMap::new());
}

/// A box in the window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Area {
    pub(super) x: f32,
    pub(super) y: f32,
    pub(super) right: f32,
    pub(super) bottom: f32,
}

impl Area {
    pub(super) const fn new(x: f32, y: f32, right: f32, bottom: f32) -> Self {
        Self { x, y, right, bottom }
    }

    /// What is `wide` and `high` from its corner on.
    pub(super) fn at((x, y): (f32, f32), wide: f32, high: f32) -> Self {
        Self::new(x, y, x + wide, y + high)
    }

    /// What is `wide` and `high` round its middle.
    pub(super) fn round((x, y): (f32, f32), wide: f32, high: f32) -> Self {
        Self::at((x - wide / 2., y - high / 2.), wide, high)
    }

    pub(super) fn wide(self) -> f32 {
        (self.right - self.x).max(0.)
    }

    pub(super) fn high(self) -> f32 {
        (self.bottom - self.y).max(0.)
    }

    /// Where its middle is, from the top.
    pub(super) fn middle(self) -> f32 {
        f32::midpoint(self.y, self.bottom)
    }

    /// It with `by` less at each side, and at its top and its foot.
    pub(super) fn inside(self, by: f32) -> Self {
        Self::new(self.x + by, self.y + by, self.right - by, self.bottom - by)
    }
}

/// What of some words is at the point they are written at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum To {
    Start,
    Middle,
    End,
}

/// How words are written.
#[derive(Clone, Debug)]
pub(super) struct Words {
    color: Hsla,
    size: f32,
    weight: FontWeight,
    /// The family they are in, where that isn't the one most text has.
    font: Option<SharedString>,
    /// How wide they are at the most: what is longer ends in "…".
    room: Option<f32>,
    to: To,
    /// How far apart their letters are set, where that is another way than the font has it.
    spaced: Option<FontFeatures>,
}

impl Words {
    /// Words in `color`, as most in the window are.
    pub(super) const fn of(color: Hsla) -> Self {
        Self {
            color,
            size: 14.,
            weight: FontWeight::NORMAL,
            font: None,
            room: None,
            to: To::Start,
            spaced: None,
        }
    }

    /// With their letters as far apart as `spaced` says ([`theme::head_tracking`]).
    pub(super) fn spaced(self, spaced: Option<FontFeatures>) -> Self {
        Self { spaced, ..self }
    }

    /// In another `color`.
    pub(super) fn colored(self, color: Hsla) -> Self {
        Self { color, ..self }
    }

    pub(super) fn sized(self, size: f32) -> Self {
        Self { size, ..self }
    }

    #[cfg(test)]
    pub(super) const fn size(&self) -> f32 {
        self.size
    }

    pub(super) fn heavy(self, weight: FontWeight) -> Self {
        Self { weight, ..self }
    }

    pub(super) fn in_font(self, font: SharedString) -> Self {
        Self {
            font: Some(font),
            ..self
        }
    }

    pub(super) fn within(self, room: f32) -> Self {
        Self {
            room: Some(room),
            ..self
        }
    }

    pub(super) fn to(self, to: To) -> Self {
        Self { to, ..self }
    }
}

/// Something that is drawn, in the order it was asked for.
pub(super) enum Stroke {
    Fill(PaintQuad),
    Shadow(Bounds<Pixels>, Pixels, Vec<BoxShadow>),
    Glass(Bounds<Pixels>, Corners<Pixels>, Box<GlassMaterial>),
    /// A line of text, in the middle of its box from the top to the foot.
    Words(Arc<ShapedLine>, Bounds<Pixels>),
    Sign(SharedString, Bounds<Pixels>, Hsla),
    Element(AnyElement),
    /// What is seen in a box alone.
    Inside(Bounds<Pixels>, Vec<Self>),
}

impl Stroke {
    pub(super) fn paint(self, window: &mut Window, cx: &mut App) {
        let drawn: Result<()> = match self {
            Self::Fill(quad) => {
                window.paint_quad(quad);
                Ok(())
            }
            Self::Shadow(of, round, shadows) => {
                window.paint_drop_shadows(of, round.into(), &shadows);
                Ok(())
            }
            Self::Glass(place, round, material) => {
                window.paint_glass(place, round, &material);
                Ok(())
            }
            Self::Words(line, place) => line.paint(place.origin, place.size.height, TextAlign::Left, None, window, cx),
            Self::Sign(path, place, color) => {
                window.paint_svg(place, path, None, TransformationMatrix::unit(), color, cx)
            }
            Self::Element(mut element) => {
                element.paint(window, cx);
                Ok(())
            }
            Self::Inside(bounds, strokes) => {
                window.with_content_mask(Some(ContentMask { bounds }), |window| {
                    for stroke in strokes {
                        stroke.paint(window, cx);
                    }
                });
                Ok(())
            }
        };
        if let Err(e) = drawn {
            glint_core::crash::note(format_args!("can't draw a picture of the window: {e:#}"));
        }
    }
}

/// Draws a window, stroke by stroke. It is used while a theme is on ([`Outfit::wear`]) in a window in small
/// ([`art::Small::draw`]).
pub(super) struct Brush<'a> {
    outfit: &'a Outfit,
    pub(super) window: &'a mut Window,
    pub(super) cx: &'a mut App,
    /// How wide and how high the window is.
    pub(super) wide: f32,
    pub(super) high: f32,
    /// Whether it is read from the right.
    pub(super) mirrored: bool,
    /// How many pixels of the screen one of its own is.
    pub(super) scale: f32,
    /// What the corners of what is drawn now are cut as.
    shape: CornerShape,
    strokes: Vec<Stroke>,
}

impl<'a> Brush<'a> {
    pub(super) fn new(outfit: &'a Outfit, window: &'a mut Window, cx: &'a mut App) -> Self {
        let room = window.viewport_size();
        let scale = window.scale_factor();
        let shape = theme::corner_shape(cx);
        Self {
            outfit,
            window,
            cx,
            wide: room.width.into(),
            high: room.height.into(),
            mirrored: i18n::is_rtl(),
            scale,
            shape,
            strokes: Vec::with_capacity(256),
        }
    }

    /// Draws what `draw` draws with its corners cut as the theme cuts those of `thing`.
    pub(super) fn cut<R>(&mut self, thing: theme::Cornered, draw: impl FnOnce(&mut Self) -> R) -> R {
        let shape = theme::corner_shape_of(thing, self.cx);
        self.shaped_as(shape, draw)
    }

    /// Draws what `draw` draws with its corners cut as `shape`, whatever the theme cuts them as.
    pub(super) fn shaped_as<R>(&mut self, shape: CornerShape, draw: impl FnOnce(&mut Self) -> R) -> R {
        let was = mem::replace(&mut self.shape, shape);
        let drawn = draw(self);
        self.shape = was;
        drawn
    }

    /// All that was drawn.
    pub(super) fn strokes(self) -> Vec<Stroke> {
        self.strokes
    }

    /// The colors of the part of the window that is being drawn.
    pub(super) fn tokens(&self) -> Tokens {
        theme::tokens(self.cx).clone()
    }

    /// Whether the window is as narrow as only the smallest pictures have it.
    pub(super) fn is_narrow(&self) -> bool {
        self.wide < 620.
    }

    /// All of the window.
    pub(super) fn all(&self) -> Area {
        Area::new(0., 0., self.wide, self.high)
    }

    /// Where `area` is on the screen, in the window's own pixels.
    pub(super) fn place(&self, area: Area) -> Bounds<Pixels> {
        let left = if self.mirrored { self.wide - area.right } else { area.x };
        Bounds::new(point(px(left), px(area.y)), size(px(area.wide()), px(area.high())))
    }

    /// The corners `round` as they are on the screen.
    pub(super) fn turned(&self, round: Corners<Pixels>) -> Corners<Pixels> {
        if !self.mirrored {
            return round;
        }
        Corners {
            top_left: round.top_right,
            top_right: round.top_left,
            bottom_right: round.bottom_left,
            bottom_left: round.bottom_right,
        }
    }

    /// The sides `widths` as they are on the screen.
    pub(super) fn turned_edges(&self, widths: Edges<Pixels>) -> Edges<Pixels> {
        if !self.mirrored {
            return widths;
        }
        Edges {
            left: widths.right,
            right: widths.left,
            ..widths
        }
    }

    /// `color` for a line that is one pixel thick in the window. None is thinner than a pixel of the screen, so in small it is
    /// thicker than it would be, and as much fainter.
    pub(super) fn thin(&self, color: Hsla) -> Hsla {
        color.opacity(self.scale.clamp(0.6, 1.))
    }

    /// How thick such a line has to be to be seen.
    pub(super) fn hair(&self) -> f32 {
        (1. / self.scale).max(1.)
    }

    pub(super) fn fill(&mut self, area: Area, round: impl Into<Corners<Pixels>>, fill: impl Into<Background>) {
        self.edged(area, round, fill, Edges::default(), transparent_black());
    }

    /// [`Self::fill`], with a line of the color `line` round it.
    pub(super) fn lined(
        &mut self,
        area: Area,
        round: impl Into<Corners<Pixels>>,
        fill: impl Into<Background>,
        line: Hsla,
    ) {
        self.edged(area, round, fill, Edges::all(px(1.)), line);
    }

    /// [`Self::lined`], with a line at some of its sides.
    pub(super) fn edged(
        &mut self,
        area: Area,
        round: impl Into<Corners<Pixels>>,
        fill: impl Into<Background>,
        widths: Edges<Pixels>,
        line: Hsla,
    ) {
        self.quad(area, round.into(), fill.into(), (widths, line), BorderStyle::default());
    }

    /// The line round a part of the window, at the sides that `widths` says: drawn as the theme draws its lines, and as
    /// wide as those are.
    pub(super) fn ruled(&mut self, area: Area, round: impl Into<Corners<Pixels>>, widths: Edges<Pixels>, line: Hsla) {
        let wide = theme::line_width(self.cx);
        let widths = widths.map(|own| if *own > px(0.) { (*own).max(wide) } else { *own });
        let style = theme::line(self.cx);
        self.quad(area, round.into(), line.opacity(0.).into(), (widths, line), style);
    }

    fn quad(
        &mut self,
        area: Area,
        round: Corners<Pixels>,
        fill: Background,
        (widths, line): (Edges<Pixels>, Hsla),
        style: BorderStyle,
    ) {
        let place = self.place(area);
        let round = self.turned(round).clamp_radii_for_quad_size(place.size);
        let (widths, line) = (self.turned_edges(widths), self.thin(line));
        let quad = quad(place, round, fill, widths, line, style).corner_shape(self.shape);
        self.strokes.push(Stroke::Fill(quad));
    }

    /// `ground` over all of `area`: its color, and over that all the colors of one that has many.
    pub(super) fn ground(&mut self, area: Area, round: impl Into<Corners<Pixels>>, ground: theme::Ground) {
        let round = round.into();
        self.fill(area, round, ground.under_picture().paint());
        if let Some(picture) = ground.picture(self.turned(round)) {
            self.put(area, picture);
        }
    }

    /// The frame that the theme has for `frame`, round all of `area`. Says whether it has one.
    pub(super) fn frame(&mut self, area: Area, frame: art::Frame) -> bool {
        let Some(made) = art::frame(frame, self.cx) else {
            return false;
        };
        self.put(area, made);
        true
    }

    /// A line across, `wide` from its start on.
    pub(super) fn rule(&mut self, at: (f32, f32), wide: f32, color: Hsla) {
        let (area, color) = (Area::at(at, wide, self.hair()), self.thin(color));
        self.fill(area, px(0.), color);
    }

    /// A line down, `high` from its top on.
    pub(super) fn post(&mut self, at: (f32, f32), high: f32, color: Hsla) {
        let (area, color) = (Area::at(at, self.hair(), high), self.thin(color));
        self.fill(area, px(0.), color);
    }

    /// The shadow of something in `area` that is filled all over, and lies on what is under it.
    pub(super) fn shadow(&mut self, area: Area, round: Pixels) {
        let shadows = theme::elevation::raised(self.cx);
        if !shadows.is_empty() {
            self.strokes.push(Stroke::Shadow(self.place(area), round, shadows));
        }
    }

    /// The `pane` in `area`, whose own color is `own`, where the theme has it made of glass. Else it draws nothing, and says
    /// so.
    pub(super) fn glass(&mut self, area: Area, round: impl Into<Corners<Pixels>>, pane: Pane, own: Hsla) -> bool {
        let Some(material) = glass::glass(pane, own, self.cx) else {
            return false;
        };
        let place = self.place(area);
        let round = self.turned(round.into()).clamp_radii_for_quad_size(place.size);
        self.strokes.push(Stroke::Glass(place, round, Box::new(material)));
        true
    }

    /// The mark of an item that is selected, or of the tab and the place that are shown. The line that can be a part of
    /// it is
    /// `at` its edge.
    pub(super) fn mark(&mut self, area: Area, round: impl Into<Corners<Pixels>>, mark: &theme::Mark, at: LineAt) {
        let round = round.into();
        if mark.edge.a > 0. {
            self.lined(area, round, mark.fill.paint(), mark.edge);
        } else {
            self.fill(area, round, mark.fill.paint());
        }
        if let Some(line) = mark.line {
            self.edge_line(area, line, at);
        }
        let roundest = round.top_left.max(round.top_right).max(round.bottom_left);
        if let Some(trim) = mark.trim(roundest, self.cx) {
            self.put(area, trim);
        }
    }

    /// The line at the edge of what is marked ([`edge_line`]).
    pub(super) fn edge_line(&mut self, area: Area, color: Hsla, at: LineAt) {
        let Area { x, y, right, bottom } = area;
        let line = match at {
            LineAt::Start => Area::new(x, y + area.high() * 0.2, x + 3., bottom - area.high() * 0.2),
            LineAt::Foot => Area::new(x + 10., bottom - 3., right - 10., bottom),
            LineAt::Head => Area::new(x + 10., y, right - 10., y + 2.),
        };
        self.fill(line, theme::size::RADIUS_PILL.now(), color);
    }

    /// `text` as `words` says, on the line whose middle is at `y`. Gives how wide it is.
    pub(super) fn say(&mut self, text: impl Into<SharedString>, (x, y): (f32, f32), words: &Words) -> f32 {
        let line = self.shaped(text.into(), words);
        let wide = f32::from(line.width);
        let from = match words.to {
            To::Start => x,
            To::Middle => x - wide / 2.,
            To::End => x - wide,
        };
        let place = self.place(Area::at((from, y - words.size), wide, words.size * 2.));
        self.strokes.push(Stroke::Words(line, place));
        wide
    }

    /// How wide `text` is, written as `words` says.
    pub(super) fn measured(&self, text: impl Into<SharedString>, words: &Words) -> f32 {
        self.shaped(text.into(), words).width.into()
    }

    pub(super) fn shaped(&self, text: SharedString, words: &Words) -> Arc<ShapedLine> {
        let family = words.font.clone().unwrap_or_else(|| theme::ui_font(self.cx));
        let weight = self.outfit.weight(words.weight, self.cx);
        let key: ShapedKey = (
            text.clone(),
            family.clone(),
            weight.0.to_bits(),
            words.size.to_bits(),
            [words.color.h, words.color.s, words.color.l, words.color.a].map(f32::to_bits),
            words.room.map(f32::to_bits),
            self.scale.to_bits(),
            self.mirrored,
            words.spaced.as_ref().map_or(0., FontFeatures::tracking_em).to_bits(),
        );
        if let Some(cached) = SHAPED.with_borrow(|cache| cache.get(&key).cloned()) {
            return cached;
        }
        let font = Font {
            weight,
            features: words.spaced.clone().unwrap_or_default(),
            ..font(family)
        };
        let size = px(words.size);
        let run = |text: &SharedString| TextRun {
            len: text.len(),
            font: font.clone(),
            color: words.color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let written = self.window.text_system();
        // What is shaped here has to say which side it is read from. An element finds that out by itself.
        let shaped = |text: SharedString| {
            let line = rtl_line(text);
            let run = run(&line);
            written.shape_line(line, size, &[run], None)
        };
        let line = shaped(text.clone());
        let line = if let Some(room) = words.room.filter(|room| line.width > px(*room)) {
            let runs = [run(&text)];
            let (cut, _) = written.line_wrapper(font.clone(), size).truncate_line(
                text,
                px(room.max(0.)),
                "…",
                &runs,
                TruncateFrom::End,
            );
            shaped(cut)
        } else {
            line
        };
        let line = Arc::new(line);
        SHAPED.with_borrow_mut(|cache| {
            if cache.len() >= MAX_SHAPED {
                cache.clear();
            }
            cache.insert(key, Arc::clone(&line));
        });
        line
    }

    /// `sign`, `across` wide round the point `at`, as the theme draws its lines.
    pub(super) fn sign(&mut self, sign: IconName, at: (f32, f32), across: f32, color: Hsla) {
        let own = sign.path();
        let path = art::path_for(&own, self.cx).unwrap_or(own);
        let place = self.place(Area::round(at, across, across));
        self.strokes.push(Stroke::Sign(path, place, color));
    }

    /// What is made of elements, over all of `area`. It is drawn on the part of the window that is being drawn.
    pub(super) fn put(&mut self, area: Area, element: impl IntoElement) {
        let place = self.place(area);
        let held = div().relative().w(place.size.width).h(place.size.height).child(element);
        let mut element = region::on(Region::now(), || held).into_any_element();
        let room = place.size.map(AvailableSpace::Definite);
        element.prepaint_as_root(place.origin, room, self.window, self.cx);
        self.strokes.push(Stroke::Element(element));
    }

    /// Lets no more be seen of what `draw` draws than is in `area`.
    pub(super) fn inside(&mut self, area: Area, draw: impl FnOnce(&mut Self)) {
        let place = self.place(area);
        let before = mem::take(&mut self.strokes);
        draw(self);
        let within = mem::replace(&mut self.strokes, before);
        self.strokes.push(Stroke::Inside(place, within));
    }
}
