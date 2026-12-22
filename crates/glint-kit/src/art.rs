//! Glint's own pictures: a folder, a file's page, a place's emblem, and the light behind the window.
//!
//! Each is an SVG rasterized once at the exact pixel size it covers and cached, so a frame costs a lookup. Sizes are
//! logical pixels; [`set_scale`] gives the device pixels per logical one.
//!
//! [`folder`], [`page`], [`page_with`] (a page with a picture on it), [`emblem()`] (the rail, tabs, This PC, the
//! address bar and the preview pane), [`kind`] (a folder or a page by file kind) and [`aurora`] (the light under
//! the window).

mod emblem;

pub use emblem::{Emblem, drive_letter, is_system_drive};

use crate::kit::IconName;
use crate::theme;
use glint_model::cut::Cut;
use glint_model::file_types::{Icon as KindIcon, Kind};
use glint_model::num::{nearest_f32, saturating_u8, saturating_u16};
use gpui_kit::prelude::*;
use gpui_kit::{App, DevicePixels, Div, Hsla, ObjectFit, Pixels, RenderImage, Rgba, Size, SvgSize, div, img, px, size};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::Arc;

/// Which drawing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Shape {
    Folder,
    /// What of an open folder is behind what it holds.
    FolderBack,
    /// Its pocket, in front.
    FolderFront,
    Page,
    /// A sculpted place or hardware emblem, themed and optionally lit as the active place.
    Emblem {
        emblem: Emblem,
        dark: bool,
        active: bool,
    },
}

/// One picture: the drawing, how many device pixels square, its color, its glyph.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Key {
    shape: Shape,
    device: u16,
    rgb: [u8; 3],
    mark: Option<IconName>,
}

/// What the cache holds for a key.
enum Held {
    /// Nothing yet.
    Nothing,
    /// A picture that couldn't be drawn, so it isn't tried every frame.
    Undrawable,
    Picture(Arc<RenderImage>),
}

/// A kept picture, and when it was last used.
struct Kept {
    /// Orders use across frames: the lowest goes first.
    tick: u64,
    /// The frame that last used it. What this frame or the one before used may still be drawn.
    frame: u64,
    /// The picture's BGRA bytes; nothing for one that couldn't be drawn.
    bytes: usize,
    image: Option<Arc<RenderImage>>,
}

struct MadeCache {
    entries: HashMap<Key, Kept>,
    /// The sum of the entries' bytes.
    bytes: usize,
    tick: u64,
    frame: u64,
}

impl MadeCache {
    fn new() -> Self {
        Self {
            entries: HashMap::new(),
            bytes: 0,
            tick: 0,
            frame: 0,
        }
    }

    fn get(&mut self, key: Key) -> Held {
        let Some(entry) = self.entries.get_mut(&key) else {
            return Held::Nothing;
        };
        self.tick += 1;
        entry.tick = self.tick;
        entry.frame = self.frame;
        entry.image.clone().map_or(Held::Undrawable, Held::Picture)
    }

    fn insert(&mut self, key: Key, image: Option<Arc<RenderImage>>, evicted: &mut Vec<Arc<RenderImage>>) {
        self.tick += 1;
        let bytes = if image.is_some() { picture_bytes(key.device) } else { 0 };
        let kept = Kept {
            tick: self.tick,
            frame: self.frame,
            bytes,
            image,
        };
        if let Some(old) = self.entries.insert(key, kept) {
            self.bytes -= old.bytes;
            if let Some(image) = old.image {
                evicted.push(image);
            }
        }
        self.bytes += bytes;
    }

    /// Starts a frame: lets go of the pictures neither it nor the one before it used, least recently used
    /// first, until the store is within its byte and entry budgets.
    fn begin_frame(&mut self, evicted: &mut Vec<Arc<RenderImage>>) {
        self.frame += 1;
        if self.bytes <= BYTES_KEPT && self.entries.len() <= MOST_KEPT {
            return;
        }
        // A picture used in the frame that just ended, or the one before, may still be on screen.
        let pinned = self.frame - 1;
        let mut order: Vec<(u64, Key)> = self
            .entries
            .iter()
            .filter(|(_, kept)| kept.frame < pinned)
            .map(|(&key, kept)| (kept.tick, key))
            .collect();
        order.sort_unstable_by_key(|&(tick, _)| tick);
        for (_, key) in order {
            if self.bytes <= BYTES_KEPT && self.entries.len() <= MOST_KEPT {
                break;
            }
            if let Some(kept) = self.entries.remove(&key) {
                self.bytes -= kept.bytes;
                if let Some(image) = kept.image {
                    evicted.push(image);
                }
            }
        }
    }
}

/// The BGRA bytes a square picture at `device` pixels takes.
fn picture_bytes(device: u16) -> usize {
    let side = usize::from(device);
    side.saturating_mul(side).saturating_mul(4)
}

thread_local! {
    /// Device pixels in a logical one, as the window last said.
    static SCALE: Cell<f32> = const { Cell::new(1.) };
    /// The pictures made so far (None: one that couldn't be drawn, so it isn't tried every frame).
    static MADE: RefCell<MadeCache> = RefCell::new(MadeCache::new());
    /// Evicted pictures waiting for a window frame to drop them from the GPU texture atlas.
    static EVICTED: RefCell<Vec<Arc<RenderImage>>> = const { RefCell::new(Vec::new()) };
    /// The icon set's glyphs as the inside of their SVGs.
    static GLYPHS: RefCell<HashMap<IconName, Option<Arc<str>>>> = RefCell::new(HashMap::new());
    /// The window's light, by color, theme and direction.
    static LIGHTS: RefCell<HashMap<(u16, bool, bool), Arc<RenderImage>>> = RefCell::new(HashMap::new());
}

/// Returns evicted `RenderImage`s so the window can release their GPU atlas tiles with
/// [`release_images`](crate::kit::release_images). The window calls it once a frame, before drawing: that call
/// starts the frame, which is when pictures nothing draws any more may go.
#[must_use]
pub fn take_evicted() -> Vec<Arc<RenderImage>> {
    EVICTED.with(|evicted| {
        let mut evicted = evicted.borrow_mut();
        MADE.with(|made| made.borrow_mut().begin_frame(&mut evicted));
        std::mem::take(&mut *evicted)
    })
}

/// More pictures than any session draws; past it the store starts over rather than grow without end.
const MOST_KEPT: usize = 2000;

/// The most bytes of pictures to keep. The count alone bounds nothing, since one picture can be megabytes.
const BYTES_KEPT: usize = 64 << 20;

/// The window says how many device pixels a logical one is, so pictures are drawn at the size they are shown.
pub fn set_scale(scale: f32) {
    if scale.is_finite() && scale > 0. {
        SCALE.with(|kept| kept.set(scale));
    }
}

fn byte(v: f32) -> u8 {
    saturating_u8((v.clamp(0., 1.) * 255.).round())
}

fn rgb_of(color: Hsla) -> [u8; 3] {
    let c = Rgba::from(color);
    [byte(c.r), byte(c.g), byte(c.b)]
}

fn hex(color: Hsla) -> String {
    let [r, g, b] = rgb_of(color);
    format!("#{r:02x}{g:02x}{b:02x}")
}

/// `color`, lighter by `lighter` (of 1) and turned `turn` degrees round the wheel.
fn shade(color: Hsla, lighter: f32, turn: f32) -> Hsla {
    Hsla {
        h: (color.h + turn / 360.).rem_euclid(1.),
        s: color.s,
        l: (color.l + lighter).clamp(0., 1.),
        a: 1.,
    }
}

/// A fill white reads on, in `color`'s hue: grays stay gray, and the light hues (amber, yellow) are taken down.
fn fill_of(color: Hsla) -> Hsla {
    if color.s < 0.18 {
        return Hsla {
            h: color.h,
            s: color.s.min(0.14),
            l: 0.5,
            a: 1.,
        };
    }
    let mut l = color.l.clamp(0.46, 0.56);
    if (0.10..0.20).contains(&color.h) {
        l = l.min(0.47);
    }
    Hsla {
        h: color.h,
        s: color.s.clamp(0.62, 0.92),
        l,
        a: 1.,
    }
}

/// The inside of an icon's SVG (its paths), for drawing it inside another picture. None if the set hasn't it.
fn glyph(mark: IconName, cx: &App) -> Option<Arc<str>> {
    if let Some(kept) = GLYPHS.with(|glyphs| glyphs.borrow().get(&mark).cloned()) {
        return kept;
    }
    let read = cx.asset_source().load(&mark.path()).ok().flatten().and_then(|bytes| {
        let svg = std::str::from_utf8(&bytes).ok()?;
        let open = svg.find("<svg")?;
        let start = open + svg.cut(open..).find('>')? + 1;
        let end = svg.rfind("</svg>")?;
        (start <= end).then(|| Arc::<str>::from(svg.cut(start..end).trim()))
    });
    GLYPHS.with(|glyphs| glyphs.borrow_mut().insert(mark, read.clone()));
    read
}

/// A glyph placed at `(x, y)`, `across` units square (the pictures are 48 units square), in white.
fn placed(inside: &str, x: f32, y: f32, across: f32, width: f32, opacity: f32) -> String {
    format!(
        "<g transform=\"translate({x} {y}) scale({:.4})\" fill=\"none\" stroke=\"#fff\" stroke-width=\"{width}\" \
         stroke-linecap=\"round\" stroke-linejoin=\"round\" stroke-opacity=\"{opacity}\">{inside}</g>",
        across / 24.
    )
}

/// A two-color gradient named `id`, from the top (leaning `lean` of the way across) to the bottom.
fn gradient(id: &str, lean: f32, from: Hsla, to: Hsla) -> String {
    format!(
        "<linearGradient id=\"{id}\" x1=\"0\" y1=\"0\" x2=\"{lean}\" y2=\"1\"><stop offset=\"0\" stop-color=\"{}\"/>\
         <stop offset=\"1\" stop-color=\"{}\"/></linearGradient>",
        hex(from),
        hex(to)
    )
}

/// The back of a folder with its tab, in the gradient `b`.
const FOLDER_BACK: &str = "<path d=\"M4 12.5a4 4 0 0 1 4-4h9.1a4 4 0 0 1 3.1 1.5l2 2.5a2 2 0 0 0 1.6.8H40a4 4 0 0 1 4 4V36a4 4 0 \
     0 1-4 4H8a4 4 0 0 1-4-4Z\" fill=\"url(#b)\"/>";

/// The gradients of a folder: `b` for its back, `f` for its front.
fn folder_gradients(color: Hsla) -> String {
    let mut defs = gradient("b", 0., shade(color, -0.05, 4.), shade(color, -0.13, 8.));
    defs.push_str(&gradient("f", 0.35, shade(color, 0.17, -6.), shade(color, 0., 2.)));
    defs
}

fn folder_svg(px: u16, color: Hsla, mark: Option<&str>) -> String {
    let defs = folder_gradients(color);
    // A known folder's glyph, pressed into the front.
    let mark = mark
        .map(|inside| placed(inside, 16.5, 20.5, 15., 2.3, 0.92))
        .unwrap_or_default();
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{px}\" height=\"{px}\" viewBox=\"0 0 48 48\"><defs>{defs}</defs>\
         {FOLDER_BACK}\
         <rect x=\"4\" y=\"17\" width=\"40\" height=\"23.5\" rx=\"4.5\" fill=\"url(#f)\"/>\
         <path d=\"M8.5 17.7H39.5\" stroke=\"#fff\" stroke-opacity=\".55\" stroke-width=\"1.1\" stroke-linecap=\"round\"/>\
         {mark}</svg>"
    )
}

/// The back of an open folder, without the part behind its pocket: on a tile that is drawn faint it would show through.
fn folder_back_svg(px: u16, color: Hsla) -> String {
    let defs = folder_gradients(color);
    let from = POCKET + LAP;
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{px}\" height=\"{px}\" viewBox=\"0 0 48 48\"><defs>{defs}\
         <mask id=\"m\"><rect width=\"48\" height=\"48\" fill=\"#fff\"/>\
         <rect x=\"4\" y=\"{from}\" width=\"40\" height=\"24\" rx=\"4.5\" fill=\"#000\"/></mask></defs>\
         <g mask=\"url(#m)\">{FOLDER_BACK}</g></svg>"
    )
}

/// The pocket of an open folder: lower than a closed one's, with the shade it throws on what stands in it.
fn folder_front_svg(px: u16, color: Hsla) -> String {
    let defs = folder_gradients(color);
    let shade = hex(shade(color, -0.4, 8.));
    let (height, line) = (POCKET_FOOT - POCKET, POCKET + 0.7);
    let shaded_from = POCKET - 3.;
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{px}\" height=\"{px}\" viewBox=\"0 0 48 48\"><defs>{defs}\
         <linearGradient id=\"s\" x1=\"0\" y1=\"0\" x2=\"0\" y2=\"1\"><stop offset=\"0\" stop-color=\"{shade}\" \
         stop-opacity=\"0\"/><stop offset=\"1\" stop-color=\"{shade}\" stop-opacity=\".42\"/></linearGradient></defs>\
         <rect x=\"4\" y=\"{shaded_from}\" width=\"40\" height=\"6\" fill=\"url(#s)\"/>\
         <rect x=\"4\" y=\"{POCKET}\" width=\"40\" height=\"{height}\" rx=\"4.5\" fill=\"url(#f)\"/>\
         <path d=\"M8.5 {line}H39.5\" stroke=\"#fff\" stroke-opacity=\".55\" stroke-width=\"1.1\" \
         stroke-linecap=\"round\"/></svg>"
    )
}

fn page_svg(px: u16, color: Hsla, mark: Option<&str>) -> String {
    let fill = fill_of(color);
    let defs = gradient("g", 0.6, shade(fill, 0.10, -8.), shade(fill, -0.05, 8.));
    let (x, y) = SIGN;
    let mark = mark
        .map(|inside| placed(inside, x - SIGN_ACROSS / 2., y - SIGN_ACROSS / 2., SIGN_ACROSS, 2.4, 1.))
        .unwrap_or_default();
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{px}\" height=\"{px}\" viewBox=\"0 0 48 48\"><defs>{defs}</defs>\
         <path d=\"M13 3h15.5a3 3 0 0 1 2.1.9l8.5 8.5a3 3 0 0 1 .9 2.1V40a5 5 0 0 1-5 5H13a5 5 0 0 1-5-5V8a5 5 0 0 1 \
         5-5Z\" fill=\"url(#g)\"/>\
         <path d=\"M29.5 3.3v7.2a4 4 0 0 0 4 4h6.2a3 3 0 0 0-.7-1.1l-8.4-8.4a3 3 0 0 0-1.1-.7Z\" fill=\"#fff\" \
         fill-opacity=\".42\"/>{mark}</svg>"
    )
}

/// The picture for `key`, made on first use.
fn picture(key: Key, color: Hsla, cx: &App) -> Option<Arc<RenderImage>> {
    match MADE.with(|made| made.borrow_mut().get(key)) {
        Held::Picture(kept) => return Some(kept),
        Held::Undrawable => return None,
        Held::Nothing => {}
    }
    let inside = key.mark.and_then(|mark| glyph(mark, cx));
    let svg = match key.shape {
        Shape::Folder => folder_svg(key.device, color, inside.as_deref()),
        Shape::FolderBack => folder_back_svg(key.device, color),
        Shape::FolderFront => folder_front_svg(key.device, color),
        Shape::Page => page_svg(key.device, color, inside.as_deref()),
        Shape::Emblem { emblem, dark, active } => emblem::svg(key.device, emblem, color, dark, active),
    };
    let renderer = cx.svg_renderer();
    let side = DevicePixels(i32::from(key.device));
    let drawn = renderer
        .parse_svg(svg.as_bytes())
        .and_then(|parsed| renderer.render_parsed(&parsed, SvgSize::ExactSize(size(side, side))))
        .ok();
    EVICTED.with(|evicted| {
        let mut evicted = evicted.borrow_mut();
        MADE.with(|made| made.borrow_mut().insert(key, drawn.clone(), &mut evicted));
    });
    drawn
}

/// The picture of `shape` for a square `across` wide on this screen; none if it couldn't be drawn.
fn drawn(shape: Shape, across: Pixels, color: Hsla, mark: Option<IconName>, cx: &App) -> Option<Arc<RenderImage>> {
    let scale = SCALE.with(Cell::get);
    // A picture is at least a few pixels and at most a large tile's worth.
    let device = saturating_u16((f32::from(across) * scale).round().clamp(8., 1024.));
    let key = Key {
        shape,
        device,
        rgb: rgb_of(color),
        mark,
    };
    picture(key, color, cx)
}

/// A square `across` wide holding the picture, or, if it couldn't be drawn, the icon set's `spare` in `color`.
fn shown(shape: Shape, across: Pixels, color: Hsla, mark: Option<IconName>, spare: IconName, cx: &App) -> Div {
    let square = div().flex_none().size(across);
    match drawn(shape, across, color, mark, cx) {
        Some(image) => square.child(img(image).size(across).object_fit(ObjectFit::Fill)),
        None => square.child(crate::kit::icon(spare).size(across).text_color(color)),
    }
}

/// A folder, `across` wide, in `color` (the theme's folder color, or a known folder's own), with `mark` pressed
/// into its front when it is big enough to read.
pub fn folder(across: Pixels, color: Hsla, mark: Option<IconName>, cx: &App) -> Div {
    let mark = mark.filter(|_| across >= px(28.));
    shown(Shape::Folder, across, color, mark, IconName::Folder, cx)
}

/// Where an open folder's pocket begins and ends, and where a closed one's begins, from the top. These and the numbers
/// below are in the picture's own units, 48 to a side.
const POCKET: f32 = 23.5;
const POCKET_FOOT: f32 = 40.5;
const CLOSED_POCKET: f32 = 17.;

/// Where a file's page ends.
const PAGE_FOOT: f32 = 45.;

/// Where the middle of the sign on a file's page is, and how wide the sign is.
const SIGN: (f32, f32) = (24., 29.);
const SIGN_ACROSS: f32 = 19.;

/// How much of a picture's square is empty under a folder, or under a file's page: 0 for nothing, 1 for all of it.
#[must_use]
pub fn under(folder: bool) -> f32 {
    1. - if folder { POCKET_FOOT } else { PAGE_FOOT } / 48.
}

/// How much of a picture's square is empty at either side of a folder, or of a file's page, as [`under`] says it.
#[must_use]
pub fn beside(folder: bool) -> f32 {
    if folder { 4. / 48. } else { 8. / 48. }
}

/// How far what is behind something reaches under it. No further, since one picture shows through another on a tile that
/// is drawn faint (a cut or a hidden item).
const LAP: f32 = 0.6;

/// Where a print stands in a folder: how far from either side, how far from the top, and how wide it is.
#[derive(Clone, Copy)]
struct Stand {
    x: f32,
    y: f32,
    w: f32,
}

/// The print in front, when it is the only one.
const IN_FRONT: Stand = Stand { x: 7.5, y: 5.2, w: 33. };
/// How much lower it stands with another one behind it.
const LOWER: f32 = 1.4;
/// The print behind.
const BEHIND: Stand = Stand {
    x: 10.5,
    y: 3.4,
    w: 27.,
};
/// How wide the white edge of a print is, and how round its corners are.
const PRINT_EDGE: f32 = 1.;
const PRINT_CORNER: f32 = 1.8;
/// How much further down a print is before it has come out of the pocket.
const PRINT_RISES: f32 = 11.;

/// A picture that stands in a folder's pocket, as a print.
pub struct Print {
    /// The picture.
    pub image: Arc<RenderImage>,
    /// How far it has come out of the pocket: 0 for not at all, 1 for all the way.
    pub out: f32,
    /// Where the part of it that is seen over the pocket is: 0 for its top, 1 for its foot.
    pub down: f32,
}

impl Print {
    /// How far below its place it still is.
    fn sunk(&self) -> f32 {
        PRINT_RISES * (1. - theme::motion::enter(self.out))
    }

    /// The print on its white paper, standing at `stand` once it is all the way out and drawn down to `foot`, where
    /// what is in front of it begins.
    fn card(&self, stand: Stand, foot: f32, unit: Pixels, cx: &App) -> Div {
        let Stand { x, y, w } = stand;
        // What is seen of the picture inside the paper's edge, once it is out.
        let (room, seen) = (w - 2. * PRINT_EDGE, POCKET - y - PRINT_EDGE);
        let pixels = self.image.size(0);
        let (wide, high) = (nearest_f32(pixels.width.0.max(1)), nearest_f32(pixels.height.0.max(1)));
        let scale = (room / wide).max(seen / high);
        let (wide, high) = (wide * scale, high * scale);
        let picture = img(self.image.clone())
            .absolute()
            .left(unit * ((room - wide) / 2.))
            .top(unit * ((seen - high) * self.down))
            .w(unit * wide)
            .h(unit * high);
        let top = y + self.sunk();
        div()
            .absolute()
            .left(unit * x)
            .top(unit * top)
            .w(unit * w)
            .h(unit * (foot - top).max(0.))
            .rounded_t(unit * PRINT_CORNER)
            .bg(gpui_kit::white())
            .shadow(theme::elevation::raised(cx))
            .child(
                div()
                    .absolute()
                    .left(unit * PRINT_EDGE)
                    .right(unit * PRINT_EDGE)
                    .top(unit * PRINT_EDGE)
                    .bottom_0()
                    .overflow_hidden()
                    .child(picture),
            )
    }
}

/// A folder `across` wide, in `color`, open, with one print standing in its pocket or two. The pocket opens as the
/// print in `front` comes out.
pub fn folder_holding(across: Pixels, color: Hsla, front: &Print, behind: Option<&Print>, cx: &App) -> Div {
    let layers = (
        drawn(Shape::FolderBack, across, color, None, cx),
        drawn(Shape::FolderFront, across, color, None, cx),
    );
    let (Some(back), Some(pocket)) = layers else {
        return folder(across, color, None, cx);
    };
    let unit = across / 48.;
    let layer = |image: Arc<RenderImage>| img(image).absolute().left_0().w(across).object_fit(ObjectFit::Fill);
    // The pocket sinks from where a closed folder has it: until then its picture is stretched, up from its foot.
    let opens_at = CLOSED_POCKET + (POCKET - CLOSED_POCKET) * theme::motion::enter(front.out);
    let stretch = (POCKET_FOOT - opens_at) / (POCKET_FOOT - POCKET);
    let stand = Stand {
        // It makes room as the other one comes out behind it.
        y: IN_FRONT.y + LOWER * behind.map_or(0., |print| theme::motion::enter(print.out)),
        ..IN_FRONT
    };
    div()
        .relative()
        .flex_none()
        .size(across)
        .child(layer(back).top_0().h(across))
        .children(behind.map(|print| {
            // In the shade of the one in front.
            let shade = div().absolute().inset_0().bg(gpui_kit::black().opacity(0.14));
            let foot = stand.y + front.sunk() + PRINT_CORNER + LAP;
            print
                .card(BEHIND, foot.min(opens_at + LAP), unit, cx)
                .child(shade.rounded_t(unit * PRINT_CORNER))
        }))
        .child(front.card(stand, opens_at + LAP, unit, cx))
        .child(
            layer(pocket)
                .top(unit * (POCKET_FOOT * (1. - stretch)))
                .h(across * stretch),
        )
}

/// A file: a page in `color` with the corner turned down and `mark` on it.
pub fn page(across: Pixels, color: Hsla, mark: Option<IconName>, cx: &App) -> Div {
    shown(Shape::Page, across, color, mark, IconName::File, cx)
}

/// A file's page with `image` on it, drawn at `size`, in the place of a sign.
pub fn page_with(across: Pixels, color: Hsla, image: Arc<RenderImage>, size: Size<Pixels>, cx: &App) -> Div {
    let unit = across / 48.;
    let (x, y) = SIGN;
    page(across, color, None, cx).relative().child(
        img(image)
            .absolute()
            .left(unit * x - size.width / 2.)
            .top(unit * y - size.height / 2.)
            .w(size.width)
            .h(size.height),
    )
}

/// A place or hardware emblem, `across` wide, in `color` (a jewel highlight at rest; waking into a tinted metallic
/// body when `active`).
pub fn emblem(emblem: Emblem, across: Pixels, color: Hsla, active: bool, cx: &App) -> Div {
    let dark = theme::tokens(cx).dark;
    shown(
        Shape::Emblem { emblem, dark, active },
        across,
        color,
        None,
        emblem.fallback_icon(),
        cx,
    )
}

/// What a kind of file carries on its page: the kind's own sign, without the page the icon set draws round it.
#[must_use]
pub fn kind_mark(icon: KindIcon) -> Option<IconName> {
    Some(match icon {
        KindIcon::AppWindow => IconName::AppWindow,
        KindIcon::BookOpen => IconName::BookOpen,
        KindIcon::Database => IconName::Database,
        KindIcon::Disc => IconName::Disc,
        KindIcon::File | KindIcon::Folder => return None,
        KindIcon::FileArchive => IconName::Package,
        KindIcon::FileAudio => IconName::Music,
        KindIcon::FileCode => IconName::CodeXml,
        KindIcon::FileCog => IconName::Settings,
        KindIcon::FileImage => IconName::Image,
        KindIcon::FileJson => IconName::Braces,
        KindIcon::FileLock => IconName::KeyRound,
        KindIcon::FileSpreadsheet => IconName::Sheet,
        KindIcon::FileText => IconName::TextAlignStart,
        KindIcon::FileType => IconName::Type,
        KindIcon::FileVideo => IconName::Play,
        KindIcon::Link => IconName::Link,
        KindIcon::Presentation => IconName::Presentation,
        KindIcon::SquareTerminal => IconName::Terminal,
    })
}

/// A known folder's picture (Documents, Pictures…): the folder in the place's own color, its sign on it.
pub fn known_folder(id: glint_model::paths::KnownId, across: Pixels, cx: &App) -> Div {
    let tone = theme::place_tone(theme::Place::Known(id), cx);
    folder(across, tone, Some(crate::kit::known_icon(id)), cx)
}

/// A kind of file's picture: the folder, or the kind's page.
pub fn kind(kind: &Kind, across: Pixels, cx: &App) -> Div {
    let tone = theme::kind_tone(kind, cx);
    if kind.icon == KindIcon::Folder {
        folder(across, tone.color, None, cx)
    } else {
        page(across, tone.color, kind_mark(kind.icon), cx)
    }
}

/// The light's picture is this many pixels; the window stretches it over itself (it is all soft slopes).
const LIGHT_W_PX: u32 = 144;
const LIGHT_H_PX: u32 = 90;
const LIGHT_W: usize = LIGHT_W_PX as usize;
const LIGHT_H: usize = LIGHT_H_PX as usize;

/// How strong the light is where it is strongest: at the top of the window, at its start edge.
const LIGHT_IN_THE_DARK: f32 = 0.16;
const LIGHT_IN_THE_LIGHT: f32 = 0.16;
/// How much of that the far end of the top edge still has.
const LIGHT_AT_THE_END: f32 = 0.28;
/// How far down the window the light has fallen to about a third (of the window's height), and how far along the
/// top it has (of its width).
const LIGHT_FALLS_IN: f32 = 0.33;
const LIGHT_REACHES: f32 = 0.44;

/// How much of the light is left at (`x`, `y`), each 0..1: from the start edge to the end, and from the top down.
/// It is a wash, not a lamp: fullest along the top, more of it over the rail, and gone well before the foot of the
/// window, so it ends inside the window on every side but the one it comes from.
fn lit(x: f32, y: f32) -> f32 {
    let down = (-(y / LIGHT_FALLS_IN).powi(2)).exp();
    let along = LIGHT_AT_THE_END + (1. - LIGHT_AT_THE_END) * (-(x / LIGHT_REACHES).powi(2)).exp();
    down * along
}

/// The light behind the window for a place whose color has `hue` (0..1): a wash of that one color from the top of
/// the window, fullest over the rail, see-through everywhere else. `rtl` mirrors it, so it stays over the rail.
#[must_use]
pub fn aurora(hue: f32, dark: bool, rtl: bool) -> Arc<RenderImage> {
    // Hues a few degrees apart share a picture.
    let step = saturating_u16((hue.rem_euclid(1.) * 120.).round()) % 120;
    if let Some(kept) = LIGHTS.with(|lights| lights.borrow().get(&(step, dark, rtl)).cloned()) {
        return kept;
    }
    let color = Rgba::from(Hsla {
        h: f32::from(step) / 120.,
        s: 0.78,
        l: if dark { 0.60 } else { 0.62 },
        a: 1.,
    });
    let strong = if dark { LIGHT_IN_THE_DARK } else { LIGHT_IN_THE_LIGHT };
    // One color all over (straight alpha: where the light is gone the color is still its own, so the stretch
    // never mixes in a darker one); only how much of it there is changes.
    let (blue, green, red) = (byte(color.b), byte(color.g), byte(color.r));
    let mut bgra = Vec::with_capacity(LIGHT_W * LIGHT_H * 4);
    for row in 0..LIGHT_H {
        let y = (nearest_f32(row) + 0.5) / nearest_f32(LIGHT_H);
        for col in 0..LIGHT_W {
            let across = (nearest_f32(col) + 0.5) / nearest_f32(LIGHT_W);
            let x = if rtl { 1. - across } else { across };
            bgra.extend_from_slice(&[blue, green, red, byte(strong * lit(x, y))]);
        }
    }
    let image = image::RgbaImage::from_raw(LIGHT_W_PX, LIGHT_H_PX, bgra).map_or_else(
        || {
            // The buffer is exactly width x height x 4 bytes, so this isn't reached; an empty picture if it were.
            Arc::new(RenderImage::new(vec![image::Frame::new(image::RgbaImage::new(1, 1))]))
        },
        |buffer| Arc::new(RenderImage::new(vec![image::Frame::new(buffer)])),
    );
    LIGHTS.with(|lights| lights.borrow_mut().insert((step, dark, rtl), image.clone()));
    image
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::hsla;

    fn key(device: u16, n: u32) -> Key {
        let [r, g, b, _] = n.to_le_bytes();
        Key {
            shape: Shape::Folder,
            device,
            rgb: [r, g, b],
            mark: None,
        }
    }

    fn drawn() -> Arc<RenderImage> {
        Arc::new(RenderImage::new(vec![image::Frame::new(image::RgbaImage::new(1, 1))]))
    }

    #[test]
    fn a_frame_lets_go_of_pictures_over_the_budget() {
        MADE.with(|cache| *cache.borrow_mut() = MadeCache::new());
        EVICTED.with(|evicted| evicted.borrow_mut().clear());
        for i in 0..100 {
            EVICTED.with(|evicted| {
                MADE.with(|cache| {
                    cache
                        .borrow_mut()
                        .insert(key(1024, i), Some(drawn()), &mut evicted.borrow_mut());
                });
            });
            // Each picture is drawn in a frame of its own, so the ones two frames back may go.
            let _released = take_evicted();
        }
        let kept = MADE.with(|cache| cache.borrow().entries.len());
        assert!(kept <= 16, "{kept} pictures kept");
    }

    #[test]
    fn the_pictures_kept_fit_their_byte_budget() {
        let mut cache = MadeCache::new();
        let mut evicted = Vec::new();
        // A hundred 1 MiB pictures across ten frames: the two frames that may still be drawn fit, the rest go.
        for round in 0u32..10 {
            for i in 0..10u32 {
                cache.insert(key(512, round * 10 + i), Some(drawn()), &mut evicted);
            }
            cache.begin_frame(&mut evicted);
            assert!(cache.bytes <= BYTES_KEPT, "round {round}: {} bytes", cache.bytes);
            let kept: usize = cache.entries.values().map(|kept| kept.bytes).sum();
            assert_eq!(kept, cache.bytes, "round {round}");
        }
        assert_ne!(evicted.len(), 0);
    }

    #[test]
    fn a_picture_a_frame_may_still_draw_is_kept() {
        let mut cache = MadeCache::new();
        let mut evicted = Vec::new();
        // 80 MiB drawn in one frame is over budget, but all of it may be on screen.
        for i in 0..20u32 {
            cache.insert(key(1024, i), Some(drawn()), &mut evicted);
        }
        cache.begin_frame(&mut evicted);
        assert_eq!(cache.entries.len(), 20);
        assert_eq!(evicted.len(), 0);
        // The frame after still keeps them: they were drawn in the frame before it.
        cache.begin_frame(&mut evicted);
        assert!(cache.bytes <= BYTES_KEPT);
        assert_ne!(evicted.len(), 0);
    }

    #[test]
    fn nothing_goes_while_the_pictures_fit() {
        let mut cache = MadeCache::new();
        let mut evicted = Vec::new();
        // Exactly the budget: sixteen pictures of 4 MiB.
        for i in 0..16u32 {
            cache.insert(key(1024, i), Some(drawn()), &mut evicted);
        }
        for _ in 0..3 {
            cache.begin_frame(&mut evicted);
        }
        assert_eq!(evicted.len(), 0);
        assert_eq!(cache.entries.len(), 16);
        // One more is over, and only the excess goes.
        let newest = key(1024, 16);
        cache.insert(newest, Some(drawn()), &mut evicted);
        cache.begin_frame(&mut evicted);
        assert_eq!(evicted.len(), 1);
        assert_eq!(cache.bytes, BYTES_KEPT);
        assert_eq!(cache.entries.len(), 16);
        assert!(matches!(cache.get(newest), Held::Picture(_)));
    }

    /// Prints what the cache keeps for many big pictures, before the byte budget and after it:
    /// `cargo test --release -p glint-kit --locked -- --ignored --nocapture bench_art_budget`.
    #[test]
    #[ignore = "prints the art cache's retained size for the commit's numbers"]
    fn bench_art_budget() {
        let mut cache = MadeCache::new();
        let mut evicted = Vec::new();
        // The old cache had no byte budget: fill it the same way, with no frame boundary between the pictures.
        // Each picture counts as 1024 px square of BGRA, the size the budget is charged.
        for i in 0..500u32 {
            cache.insert(key(1024, i), Some(drawn()), &mut evicted);
        }
        let (entries_before, bytes_before) = (cache.entries.len(), cache.bytes);
        // The new cache lets go at a frame boundary, of what neither the frame nor the one before it used.
        cache.begin_frame(&mut evicted);
        cache.begin_frame(&mut evicted);
        println!(
            "art cache: {entries_before} entries, {bytes_before} bytes -> {} entries, {} bytes",
            cache.entries.len(),
            cache.bytes
        );
    }

    #[test]
    fn more_pictures_than_any_session_draws_start_over() {
        let mut cache = MadeCache::new();
        let mut evicted = Vec::new();
        let most = u32::try_from(MOST_KEPT).expect("a count");
        for i in 0..=most {
            cache.insert(key(8, i), Some(drawn()), &mut evicted);
        }
        cache.begin_frame(&mut evicted);
        cache.begin_frame(&mut evicted);
        assert_eq!(cache.entries.len(), MOST_KEPT);
    }

    #[test]
    fn a_fill_is_one_white_reads_on() {
        // Amber-400 is too light for white; it is taken down. Slate stays gray. Blue stays blue.
        let amber = fill_of(hsla(43. / 360., 0.96, 0.56, 1.));
        assert!(amber.l <= 0.47 && amber.s > 0.6, "{amber:?}");
        let gray = fill_of(hsla(240. / 360., 0.05, 0.64, 1.));
        assert!(gray.s <= 0.14 && (gray.l - 0.5).abs() < 0.01, "{gray:?}");
        let blue = fill_of(hsla(217. / 360., 0.91, 0.60, 1.));
        assert!((blue.h - 217. / 360.).abs() < 0.001 && blue.l <= 0.56, "{blue:?}");
    }

    #[test]
    fn the_drawings_are_svg_with_their_colors_and_glyph() {
        let amber = hsla(38. / 360., 0.92, 0.5, 1.);
        let plain = folder_svg(20, amber, None);
        assert!(plain.starts_with("<svg") && plain.ends_with("</svg>") && plain.contains("width=\"20\""));
        assert!(!plain.contains("<g transform"));
        let marked = folder_svg(64, amber, Some("<path d=\"M1 1\"/>"));
        assert!(marked.contains("<g transform") && marked.contains("M1 1"));
        let page = page_svg(20, amber, Some("<circle/>"));
        assert!(page.contains("url(#g)") && page.contains("<circle/>"), "{page}");
        let lit = emblem::svg(24, Emblem::Downloads, amber, true, true);
        let rest = emblem::svg(24, Emblem::Downloads, amber, true, false);
        assert!(lit.starts_with("<svg") && lit.ends_with("</svg>") && lit != rest);
    }

    #[test]
    fn the_light_is_a_wash_from_the_top_that_ends_inside_the_window() {
        for (dark, rtl) in [(true, false), (false, false), (true, true)] {
            let image = aurora(0.9, dark, rtl);
            let bytes = image.as_bytes(0).expect("one frame");
            let alpha = |col: usize, row: usize| bytes[(row * LIGHT_W + col) * 4 + 3];
            let (start, end) = if rtl { (LIGHT_W - 1, 0) } else { (0, LIGHT_W - 1) };
            // Fullest at the top of the start edge (over the rail), and quiet even there.
            let most = alpha(start, 0);
            assert!((30..=64).contains(&most), "{dark} {rtl}: {most}");
            assert!(
                (0..LIGHT_H).all(|row| (0..LIGHT_W).all(|col| alpha(col, row) <= most)),
                "{dark} {rtl}"
            );
            // Less of it along the top, but the whole bar has some.
            assert!(alpha(end, 0) > 0 && alpha(end, 0) < most / 2, "{dark} {rtl}");
            // It falls away going down, and the foot of the window has none: nothing of it ends at the frame
            // there, or at the sides below the middle.
            assert!(alpha(start, LIGHT_H / 4) < most && alpha(start, LIGHT_H / 2) < most / 4);
            assert!((0..LIGHT_W).all(|col| alpha(col, LIGHT_H - 1) == 0), "{dark} {rtl}");
            // One color all over, the place's own: what changes is how much of it there is.
            let color = |col: usize, row: usize| {
                let at = (row * LIGHT_W + col) * 4;
                [bytes[at], bytes[at + 1], bytes[at + 2]]
            };
            assert_eq!(color(start, 0), color(LIGHT_W / 2, LIGHT_H - 1));
        }
        // The same place asks for the same picture.
        assert!(Arc::ptr_eq(&aurora(0.9, true, false), &aurora(0.9, true, false)));
    }

    #[gpui_kit::test]
    fn a_picture_is_drawn_once_at_the_pixels_it_covers(cx: &mut gpui_kit::TestAppContext) {
        let _guard = crate::testing::lock();
        cx.update(|cx| {
            let amber = hsla(38. / 360., 0.92, 0.5, 1.);
            for shape in [
                Shape::Folder,
                Shape::Page,
                Shape::Emblem {
                    emblem: Emblem::ThisPc,
                    dark: true,
                    active: true,
                },
            ] {
                let key = Key {
                    shape,
                    device: 30,
                    rgb: rgb_of(amber),
                    mark: None,
                };
                let first = picture(key, amber, cx).expect("it draws");
                let size = first.size(0);
                assert_eq!((size.width.0, size.height.0), (30, 30), "{shape:?}");
                // The corners are clear and the middle is filled.
                let bytes = first.as_bytes(0).expect("one frame");
                let alpha = |col: usize, row: usize| bytes[(row * 30 + col) * 4 + 3];
                assert_eq!(alpha(0, 0), 0, "{shape:?}: the corner is see-through");
                assert_eq!(alpha(15, 15), 255, "{shape:?}: the middle is solid");
                if let Shape::Folder | Shape::Page = shape {
                    let empty = nearest_f32((0..30).rev().take_while(|row| alpha(15, *row) == 0).count());
                    let under = under(shape == Shape::Folder) * 30.;
                    assert!((empty - under).abs() < 1., "{shape:?}: {empty} rows, not {under}");
                }
                let again = picture(key, amber, cx).expect("kept");
                assert!(Arc::ptr_eq(&first, &again), "{shape:?}: made once");
            }
        });
    }

    /// Writes the lights for a few places as pictures to look at: `GLINT_ART_DUMP=<folder> cargo test -p glint-kit
    /// --lib dump_the_lights -- --ignored`. Each is a binary PPM, the light over the chrome it is drawn on.
    #[test]
    #[ignore = "writes pictures for a person to look at"]
    fn dump_the_lights() {
        let Ok(folder) = std::env::var("GLINT_ART_DUMP") else {
            return;
        };
        for (name, hue) in [
            ("pink", 330.),
            ("blue", 217.),
            ("emerald", 160.),
            ("amber", 38.),
            ("violet", 258.),
        ] {
            for dark in [true, false] {
                let image = aurora(hue / 360., dark, false);
                let bytes = image.as_bytes(0).expect("one frame");
                let under: [f32; 3] = if dark { [18., 18., 20.] } else { [243., 243., 245.] };
                let mut out = format!("P6\n{LIGHT_W} {LIGHT_H}\n255\n").into_bytes();
                for pixel in bytes.as_chunks::<4>().0 {
                    let alpha = f32::from(pixel[3]) / 255.;
                    for channel in [2, 1, 0] {
                        let mixed = f32::from(pixel[channel]) * alpha + under[2 - channel] * (1. - alpha);
                        out.push(saturating_u8(mixed.round()));
                    }
                }
                let file = format!("{folder}/light-{name}-{}.ppm", if dark { "dark" } else { "light" });
                std::fs::write(file, out).expect("the folder exists");
            }
        }
    }

    #[test]
    fn every_kind_but_the_folder_and_the_plain_file_has_a_mark() {
        assert_eq!(kind_mark(KindIcon::Folder), None);
        assert_eq!(kind_mark(KindIcon::File), None);
        assert_eq!(kind_mark(KindIcon::FileImage), Some(IconName::Image));
        assert_eq!(kind_mark(KindIcon::FileVideo), Some(IconName::Play));
    }

    #[gpui_kit::test]
    fn every_emblem_renders_cleanly_in_both_themes(cx: &mut gpui_kit::TestAppContext) {
        let _guard = crate::testing::lock();
        let all = [
            Emblem::ThisPc,
            Emblem::Workspaces,
            Emblem::Search,
            Emblem::Recent,
            Emblem::Gallery,
            Emblem::Home,
            Emblem::Desktop,
            Emblem::Documents,
            Emblem::Downloads,
            Emblem::Pictures,
            Emblem::Music,
            Emblem::Videos,
            Emblem::Drive {
                letter: Some('C'),
                system: true,
                nearly_full: false,
            },
            Emblem::Drive {
                letter: Some('D'),
                system: false,
                nearly_full: false,
            },
            Emblem::Drive {
                letter: Some('E'),
                system: false,
                nearly_full: true,
            },
            Emblem::Drive {
                letter: None,
                system: false,
                nearly_full: false,
            },
            Emblem::Removable { nearly_full: false },
            Emblem::Removable { nearly_full: true },
            Emblem::Network,
            Emblem::Disc,
            Emblem::Wsl,
            Emblem::Cloud,
            Emblem::RecycleBin,
        ];
        cx.update(|cx| {
            let tone = hsla(330. / 360., 0.81, 0.60, 1.);
            for emblem in all {
                for dark in [true, false] {
                    for active in [false, true] {
                        let key = Key {
                            shape: Shape::Emblem { emblem, dark, active },
                            device: 24,
                            rgb: rgb_of(tone),
                            mark: None,
                        };
                        let image = picture(key, tone, cx).expect("emblem parses and renders");
                        let size = image.size(0);
                        assert_eq!((size.width.0, size.height.0), (24, 24), "{emblem:?}");
                        let bytes = image.as_bytes(0).expect("one frame");
                        assert!(
                            bytes.as_chunks::<4>().0.iter().any(|px| px[3] > 200),
                            "{emblem:?} dark={dark} active={active} drew visible pixels"
                        );
                    }
                }
            }
            // Every ASCII drive letter A–Z parses and renders cleanly too.
            for ch in 'A'..='Z' {
                let key = Key {
                    shape: Shape::Emblem {
                        emblem: Emblem::Drive {
                            letter: Some(ch),
                            system: ch == 'C',
                            nearly_full: false,
                        },
                        dark: true,
                        active: false,
                    },
                    device: 22,
                    rgb: rgb_of(tone),
                    mark: None,
                };
                assert!(picture(key, tone, cx).is_some(), "drive letter {ch}");
            }
        });
    }

    fn blit_bgra(sheet: &mut image::RgbaImage, bytes: &[u8], side: u32, ox: u32, oy: u32) {
        for py in 0..side {
            for px_i in 0..side {
                let at = usize::try_from((py * side + px_i) * 4).expect("idx");
                let (blue, green, red, alpha) = (bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]);
                let share = f32::from(alpha) / 255.;
                let under = sheet.get_pixel(ox + px_i, oy + py).0;
                let mix = |src: u8, dst: u8| saturating_u8((f32::from(src) + f32::from(dst) * (1. - share)).round());
                sheet.put_pixel(
                    ox + px_i,
                    oy + py,
                    image::Rgba([mix(red, under[0]), mix(green, under[1]), mix(blue, under[2]), 255]),
                );
            }
        }
    }

    fn emblem_samples(cx: &App) -> Vec<(Emblem, Hsla)> {
        use glint_model::paths::KnownId as K;
        use theme::Place;
        let pink = hsla(330. / 360., 0.81, 0.60, 1.);
        let red = hsla(0., 0.72, 0.60, 1.);
        let drive_tone = theme::place_tone(Place::Drive, cx);
        vec![
            (Emblem::ThisPc, pink),
            (Emblem::Workspaces, pink),
            (Emblem::Search, pink),
            (Emblem::Recent, theme::place_tone(Place::Recent, cx)),
            (Emblem::Gallery, theme::place_tone(Place::Gallery, cx)),
            (Emblem::Home, theme::place_tone(Place::Known(K::Home), cx)),
            (Emblem::Desktop, theme::place_tone(Place::Known(K::Desktop), cx)),
            (Emblem::Documents, theme::place_tone(Place::Known(K::Documents), cx)),
            (Emblem::Downloads, theme::place_tone(Place::Known(K::Downloads), cx)),
            (Emblem::Pictures, theme::place_tone(Place::Known(K::Pictures), cx)),
            (Emblem::Music, theme::place_tone(Place::Known(K::Music), cx)),
            (Emblem::Videos, theme::place_tone(Place::Known(K::Videos), cx)),
            (
                Emblem::Drive {
                    letter: Some('C'),
                    system: true,
                    nearly_full: false,
                },
                drive_tone,
            ),
            (
                Emblem::Drive {
                    letter: Some('D'),
                    system: false,
                    nearly_full: false,
                },
                drive_tone,
            ),
            (
                Emblem::Drive {
                    letter: Some('E'),
                    system: false,
                    nearly_full: true,
                },
                red,
            ),
            (Emblem::Removable { nearly_full: false }, drive_tone),
            (Emblem::Network, drive_tone),
            (Emblem::Disc, drive_tone),
            (Emblem::Wsl, theme::place_tone(Place::Wsl, cx)),
            (Emblem::Cloud, drive_tone),
            (Emblem::RecycleBin, theme::place_tone(Place::RecycleBin, cx)),
        ]
    }

    /// Writes a PNG contact sheet of every emblem (resting and active, dark and light, at 18px, 23px and 44px)
    /// into `GLINT_ART_DUMP`: `GLINT_ART_DUMP=<folder> cargo test -p glint-kit --lib dump_emblems -- --ignored`.
    #[gpui_kit::test]
    #[ignore = "writes a contact sheet of every emblem for visual review"]
    fn dump_emblems(cx: &mut gpui_kit::TestAppContext) {
        let Ok(folder) = std::env::var("GLINT_ART_DUMP") else {
            return;
        };
        let _guard = crate::testing::lock();
        cx.update(|cx| {
            let items = emblem_samples(cx);
            let cols = u32::try_from(items.len()).expect("cols");
            let (cell, rows, pad) = (64u32, 6u32, 16u32);
            let (panel_w, panel_h) = (cols * cell + pad * 2, rows * cell + pad * 2);
            let mut sheet = image::RgbaImage::new(panel_w, panel_h * 2);
            let specs: [(u16, bool); 6] = [
                (18, false),
                (18, true),
                (23, false),
                (23, true),
                (44, false),
                (44, true),
            ];
            for (panel_ix, dark) in [true, false].into_iter().enumerate() {
                let bg: [u8; 4] = if dark { [19, 18, 22, 255] } else { [243, 243, 246, 255] };
                let y0 = u32::try_from(panel_ix).expect("panel") * panel_h;
                for row in y0..(y0 + panel_h) {
                    for col in 0..panel_w {
                        sheet.put_pixel(col, row, image::Rgba(bg));
                    }
                }
                for (row_ix, (dev, active)) in specs.into_iter().enumerate() {
                    let side = u32::from(dev);
                    for (col_ix, &(emblem, tone)) in items.iter().enumerate() {
                        let key = Key {
                            shape: Shape::Emblem { emblem, dark, active },
                            device: dev,
                            rgb: rgb_of(tone),
                            mark: None,
                        };
                        let rendered = picture(key, tone, cx).expect("emblem renders");
                        let bytes = rendered.as_bytes(0).expect("frame");
                        let ox = pad + u32::try_from(col_ix).expect("col") * cell + (cell - side) / 2;
                        let oy = y0 + pad + u32::try_from(row_ix).expect("row") * cell + (cell - side) / 2;
                        blit_bgra(&mut sheet, bytes, side, ox, oy);
                    }
                }
            }
            sheet
                .save(format!("{folder}/emblems.png"))
                .expect("writes contact sheet");
        });
    }
}
