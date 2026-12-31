//! Glint's own pictures: a folder, a file's page, a place's emblem, and what is behind the window and on it.
//!
//! Each is an SVG rasterized once at the exact pixel size it covers and cached, so a frame costs a lookup. Sizes are
//! logical pixels; [`set_scale`] gives the device pixels per logical one.
//!
//! [`folder`], [`page()`], [`folder_with`] and [`page_with`] (those with a picture on them), [`emblem()`] (the rail, tabs,
//! This PC, the address bar and the preview pane) and [`kind`] (a folder or a page by file kind) are Glint's own drawings, or
//! those of another look the person chose ([`Icons`](glint_model::style::Icons)), or drawings of their own ([`Drawings`]).
//! [`of_type()`] is the icon that Windows has for a type of files, and [`of_folder()`] the one that a folder was given there.
//! [`Light`], [`scene()`], [`pattern()`], [`weather()`], [`stickers()`] and [`film()`] are what is behind the window, on it
//! and over it.

mod backdrop;
mod blend;
mod emblem;
mod film;
mod focus;
mod folder_icon;
mod frame;
mod light;
mod looks;
mod lying;
mod motif;
mod own;
mod page;
mod particles;
mod pattern;
mod scene;
mod small;
mod stickers;
mod strokes;
mod tiled;
mod weather;
mod windows_icon;

pub use backdrop::{backdrop, backdrop_color, backdrop_sample, post_effects};
pub(crate) use blend::fill_over_all;
pub use blend::{blend, blend_over_all};
pub use emblem::{Emblem, drive_letter, is_system_drive};
pub use film::film;
pub use folder_icon::{folder_icon, folder_icon_pictures};
pub use frame::{Frame, frame, frame_edges, has_frame};
pub use light::Light;
pub use looks::dressed;
pub use lying::folder_under;
pub use motif::{motif, motif_on_folders, name_of_sign, sign_named, signs, signs_like, sticker_names, turns, wide};
pub use own::{Pose, fitted};
pub use particles::emitters;
pub use pattern::pattern;
pub use scene::{Lettering, Part, banner, has_banner, has_head_drawing, poster, scene, scene_is_in_head, scene_swatch};
pub use small::{Clock, Small};
pub use stickers::{
    FilesAt, HeadAt, Lines, files_scrolled, hold_stickers, kept_clear, no_stickers_on_head, out_of_head, put_sticker,
    sides_of, sticker_box, sticker_room, stickers, stickers_on_head, stickers_under_files,
};
pub use strokes::{Assets, RIBBON, RIBBON_LINE, path_for};
pub use weather::{tints, weather};
pub use windows_icon::{WindowsIcon, of_every_folder, of_folder, of_program, of_type};
#[cfg(any(test, feature = "test-support"))]
pub use windows_icon::{read_every_folder_with, read_folders_with, read_types_with};

use crate::kit::IconName;
use crate::theme;
use glint_model::cut::Cut;
use glint_model::file_types::{Icon as KindIcon, Kind};
use glint_model::num::{nearest_f32, saturating_u8, saturating_u16};
use glint_model::paths::KnownId;
use glint_model::style::{Buttons, Drawing, Drawings, Motif};
use gpui_kit::component::{WindowSign, WindowSigns};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, CornerShape, DevicePixels, Div, Hsla, ObjectFit, Pixels, RenderImage, Rgba, Size, SvgRenderer, SvgSize, div,
    img, px, size,
};
use looks::Look;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::hash::Hash;
use std::rc::Rc;
use std::sync::{Arc, OnceLock};
use std::thread::LocalKey;

/// How many background renders of scenes, patterns, or own drawings may run at once.
pub(super) fn max_making() -> usize {
    static MAX: OnceLock<usize> = OnceLock::new();
    *MAX.get_or_init(|| {
        std::thread::available_parallelism()
            .map_or(4, std::num::NonZeroUsize::get)
            .clamp(4, 12)
    })
}

/// Schedules a single window refresh for the current turn, coalescing concurrent background completions.
pub(super) fn request_refresh(cx: &mut App) {
    thread_local! {
        static REFRESH_QUEUED: Cell<bool> = const { Cell::new(false) };
    }
    if REFRESH_QUEUED.with(|queued| queued.replace(true)) {
        return;
    }
    cx.defer(|cx| {
        REFRESH_QUEUED.with(|queued| queued.set(false));
        cx.refresh_windows();
    });
}

/// Which drawing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Shape {
    Folder,
    /// What of an open folder is behind what it holds.
    FolderBack,
    /// Its pocket, in front.
    FolderFront,
    /// The icon that one folder was given ([`folder_icon()`]), which is the same in every theme.
    FolderIcon,
    Page,
    /// A sculpted place or hardware emblem, themed and optionally lit as the active place.
    Emblem {
        emblem: Emblem,
        dark: bool,
        active: bool,
    },
    /// Glint's own mark, which is the same in every theme.
    Logo,
}

/// One picture: the drawing, how many device pixels square, its color, its glyph, and the look it is drawn in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Key {
    shape: Shape,
    device: u16,
    rgb: [u8; 3],
    mark: Option<IconName>,
    look: Look,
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

impl Kept {
    /// Whether anyone but the store has the picture.
    fn is_held(&self) -> bool {
        self.image.as_ref().is_some_and(|image| Arc::strong_count(image) > 1)
    }
}

/// What a picture is kept by.
trait Named: Copy + Eq + Hash {
    /// The BGRA bytes the picture takes.
    fn bytes(self) -> usize;
}

impl Named for Key {
    fn bytes(self) -> usize {
        let side = usize::from(self.device);
        side.saturating_mul(side).saturating_mul(4)
    }
}

/// The pictures of one sort that were made, as many as fit in `budget` bytes.
struct MadeCache<K = Key> {
    entries: HashMap<K, Kept>,
    budget: usize,
    /// The sum of the entries' bytes.
    bytes: usize,
    tick: u64,
    frame: u64,
}

impl MadeCache {
    fn new() -> Self {
        Self::within(BYTES_KEPT)
    }
}

impl<K: Named> MadeCache<K> {
    fn within(budget: usize) -> Self {
        Self {
            entries: HashMap::new(),
            budget,
            bytes: 0,
            tick: 0,
            frame: 0,
        }
    }

    /// Whether it holds no more than it may.
    fn fits(&self) -> bool {
        self.bytes <= self.budget && self.entries.len() <= MOST_KEPT
    }

    fn get(&mut self, key: K) -> Held {
        let Some(entry) = self.entries.get_mut(&key) else {
            return Held::Nothing;
        };
        self.tick += 1;
        entry.tick = self.tick;
        entry.frame = self.frame;
        let Some(image) = &entry.image else {
            return Held::Undrawable;
        };
        noted(image);
        Held::Picture(image.clone())
    }

    /// The picture that was used last of those whose names `are` what is looked for.
    fn last(&mut self, are: impl Fn(K) -> bool) -> Option<(K, Arc<RenderImage>)> {
        let among = self
            .entries
            .iter()
            .filter(|(key, kept)| kept.image.is_some() && are(**key));
        let key = among.max_by_key(|(_, kept)| kept.tick).map(|(&key, _)| key)?;
        match self.get(key) {
            Held::Picture(picture) => Some((key, picture)),
            Held::Nothing | Held::Undrawable => None,
        }
    }

    fn insert(&mut self, key: K, image: Option<Arc<RenderImage>>, evicted: &mut Vec<Arc<RenderImage>>) {
        self.tick += 1;
        if let Some(image) = &image {
            noted(image);
        }
        let bytes = if image.is_some() { key.bytes() } else { 0 };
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
    /// first, until the store is within its byte and entry budgets. One that somebody holds ([`holding`]) stays.
    ///
    /// With `back`, those go too that were last used in a frame after the one that many before this, however few the
    /// store holds: what drew them is gone ([`let_go_since`]).
    fn begin_frame(&mut self, back: Option<u64>, evicted: &mut Vec<Arc<RenderImage>>) {
        self.frame += 1;
        // A picture used in the frame that just ended, or the one before, may still be on screen.
        let pinned = self.frame - 1;
        if let Some(back) = back {
            let since = self.frame.saturating_sub(back);
            let bytes = &mut self.bytes;
            self.entries.retain(|_, kept| {
                let goes = since < kept.frame && kept.frame < pinned && !kept.is_held();
                if goes {
                    *bytes -= kept.bytes;
                    evicted.extend(kept.image.take());
                }
                !goes
            });
        }
        if self.fits() {
            return;
        }
        let mut order: Vec<(u64, K)> = self
            .entries
            .iter()
            .filter(|(_, kept)| kept.frame < pinned && !kept.is_held())
            .map(|(&key, kept)| (kept.tick, key))
            .collect();
        order.sort_unstable_by_key(|&(tick, _)| tick);
        for (_, key) in order {
            if self.fits() {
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

thread_local! {
    /// Device pixels in a logical one, as the window last said.
    static SCALE: Cell<f32> = const { Cell::new(1.) };
    /// The pictures made so far (None: one that couldn't be drawn, so it isn't tried every frame).
    static MADE: RefCell<MadeCache> = RefCell::new(MadeCache::new());
    /// Evicted pictures waiting for a window frame to drop them from the GPU texture atlas.
    static EVICTED: RefCell<Vec<Arc<RenderImage>>> = const { RefCell::new(Vec::new()) };
    /// The icon set's glyphs as the inside of their SVGs.
    static GLYPHS: RefCell<HashMap<IconName, Option<Arc<str>>>> = RefCell::new(HashMap::new());
    /// The pictures that were asked for since somebody began to hold them. `None` while nobody does.
    static NOTED: RefCell<Option<Pictures>> = const { RefCell::new(None) };
    /// How many frames were started ([`take_evicted`]).
    static FRAMES: Cell<u64> = const { Cell::new(0) };
    /// The frame since which the pictures were drawn that wait to be let go of, and the frame in which that was asked
    /// ([`let_go_since`]).
    static LETS_GO: Cell<Option<(u64, u64)>> = const { Cell::new(None) };
}

/// A frame of the window, for [`let_go_since`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Moment(u64);

/// The frame that was drawn last.
#[must_use]
pub fn now() -> Moment {
    Moment(FRAMES.get())
}

/// Has the stores let go of the pictures that were drawn since `moment` and aren't any more, however few they hold. For
/// something that drew many pictures and is gone, such as the gallery of themes: they would stay until as many others
/// were drawn. They go once two frames were drawn without them, since none can be on the screen then. Until then
/// [`lets_go`] says that they wait.
pub fn let_go_since(moment: Moment) {
    let since = LETS_GO.get().map_or(moment.0, |(since, _)| since.min(moment.0));
    LETS_GO.set(Some((since, FRAMES.get())));
}

/// Whether pictures wait for a frame to be let go of ([`let_go_since`]). A window that draws nothing by itself asks
/// for one then.
#[must_use]
pub fn lets_go() -> bool {
    LETS_GO.get().is_some()
}

/// Pictures that are drawn. The stores let go of none of them while this is there.
#[derive(Clone, Default)]
pub struct Pictures(Vec<Arc<RenderImage>>);

/// Notes that `image` was asked for.
fn noted(image: &Arc<RenderImage>) {
    NOTED.with_borrow_mut(|noted| {
        if let Some(Pictures(noted)) = noted
            && !noted.iter().any(|known| Arc::ptr_eq(known, image))
        {
            noted.push(image.clone());
        }
    });
}

/// Runs `draw`, and adds the pictures it asks for to `held`. For what is drawn once and then shown again as it was, frame
/// after frame, without asking for them: a view that is cached. The stores can't know that its pictures are on the screen.
pub fn holding<R>(held: &mut Pictures, draw: impl FnOnce() -> R) -> R {
    let outer = NOTED.replace(Some(std::mem::take(held)));
    let drawn = draw();
    let noted = NOTED.replace(outer).unwrap_or_default();
    noted.0.iter().for_each(self::noted);
    *held = noted;
    drawn
}

/// Returns evicted `RenderImage`s so the window can release their GPU atlas tiles with
/// [`release_images`](crate::kit::release_images). The window calls it once a frame, before drawing: that call
/// starts the frame, which is when pictures nothing draws any more may go.
#[must_use]
pub fn take_evicted() -> Vec<Arc<RenderImage>> {
    let frame = FRAMES.get() + 1;
    FRAMES.set(frame);
    // What waits to be let go of may be on the screen until two frames were drawn since.
    let due = LETS_GO.get().filter(|&(_, asked)| frame >= asked + 2);
    if due.is_some() {
        LETS_GO.set(None);
    }
    let back = due.map(|(since, _)| frame - since);
    EVICTED.with(|evicted| {
        let mut evicted = evicted.borrow_mut();
        MADE.with(|made| made.borrow_mut().begin_frame(back, &mut evicted));
        light::begin_frame(back, &mut evicted);
        blend::begin_frame(back, &mut evicted);
        backdrop::begin_frame(back, &mut evicted);
        pattern::begin_frame(back, &mut evicted);
        film::begin_frame(back, &mut evicted);
        scene::begin_frame(back, &mut evicted);
        own::begin_frame(back, &mut evicted);
        windows_icon::begin_frame(back, &mut evicted);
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

/// Glint's own mark.
const LOGO: &str = include_str!("../../glint/installer/logo.svg");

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
    // A known folder's glyph, pressed into the front.
    let mark = mark
        .map(|inside| placed(inside, 16.5, 20.5, 15., 2.3, 0.92))
        .unwrap_or_default();
    closed_folder(px, "0 0 48 48", color, &mark)
}

/// A closed folder in `color` with `mark` on its front, in a picture `px` pixels wide: the part of its 48 units that is `seen`.
fn closed_folder(px: u16, seen: &str, color: Hsla, mark: &str) -> String {
    let defs = folder_gradients(color);
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{px}\" height=\"{px}\" viewBox=\"{seen}\"><defs>{defs}</defs>\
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
    let svg = looks::svg(&key, cx).unwrap_or_else(|| {
        let inside = key.mark.and_then(|mark| glyph(mark, cx));
        match key.shape {
            Shape::Logo => LOGO.to_owned(),
            Shape::Folder => folder_svg(key.device, color, inside.as_deref()),
            Shape::FolderBack => folder_back_svg(key.device, color),
            Shape::FolderFront => folder_front_svg(key.device, color),
            Shape::FolderIcon => folder_icon::svg(key.device, color, inside.as_deref()),
            Shape::Page => page_svg(key.device, color, inside.as_deref()),
            Shape::Emblem { emblem, dark, active } => emblem::svg(key.device, emblem, color, dark, active),
        }
    });
    let drawn = rasterized(&svg, (key.device, key.device), &cx.svg_renderer());
    keep(&MADE, key, drawn.clone());
    drawn
}

/// The picture of `svg` at exactly `sides` device pixels, across and down. None if it can't be drawn.
fn rasterized(svg: &str, sides: (u16, u16), renderer: &SvgRenderer) -> Option<Arc<RenderImage>> {
    let sides = size(DevicePixels(i32::from(sides.0)), DevicePixels(i32::from(sides.1)));
    let parsed = renderer.parse_svg(svg.as_bytes()).ok()?;
    renderer.render_parsed(&parsed, SvgSize::ExactSize(sides)).ok()
}

/// A picture `wide` across and `high` down of the pixels `at` gives for each column and row: blue, green, red, and how
/// opaque.
fn dotted(wide: u32, high: u32, mut at: impl FnMut(u32, u32) -> [u8; 4]) -> Arc<RenderImage> {
    let buffer = image::RgbaImage::from_fn(wide, high, |col, row| image::Rgba(at(col, row)));
    Arc::new(RenderImage::new(vec![image::Frame::new(buffer)]))
}

/// Keeps `made` in the store of its sort, or that it can't be made. What it takes the place of leaves the GPU with the next
/// frame.
fn keep<K: Named>(store: &'static LocalKey<RefCell<MadeCache<K>>>, key: K, made: Option<Arc<RenderImage>>) {
    EVICTED.with(|evicted| {
        let mut evicted = evicted.borrow_mut();
        store.with(|store| store.borrow_mut().insert(key, made, &mut evicted));
    });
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
        look: Look::now(cx),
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

/// Glint's own mark, `across` wide.
pub fn logo(across: Pixels, cx: &App) -> Div {
    shown(Shape::Logo, across, gpui_kit::black(), None, IconName::Folder, cx)
}

/// A folder, `across` wide, in `color` (the theme's folder color, or a known folder's own), with `mark` pressed
/// into its front when it is big enough to read. One with none has the sign that was chosen for folders.
pub fn folder(across: Pixels, color: Hsla, mark: Option<IconName>, cx: &App) -> Div {
    folder_named(&[Drawings::FOLDER], across, color, mark, cx)
}

/// [`folder`], in the theme's own drawing for the first of `names` it has one for.
fn folder_named(names: &[&str], across: Pixels, color: Hsla, mark: Option<IconName>, cx: &App) -> Div {
    let mark = mark.filter(|_| across >= px(28.));
    let own = looks::own(names, cx).and_then(|drawing| fitted(&drawing, across, color, mark, cx));
    if let Some(own) = own {
        return own;
    }
    let plain = |mark| shown(Shape::Folder, across, color, mark, IconName::Folder, cx);
    if mark.is_some() || across < px(28.) {
        return plain(mark);
    }
    match looks::sign(cx) {
        None => plain(None),
        Some(Motif::Sign(name)) => plain(sign_named(&name)),
        Some(sign) => match motif(&sign, across / 3., Pose::UPRIGHT, gpui_kit::white(), cx) {
            Some((sign, room)) => on_its_front(plain(None), across, sign, room),
            None => plain(None),
        },
    }
}

/// `folder`, which is `across` wide, with `sign` in the middle of its front, as large as `room` says.
fn on_its_front(folder: Div, across: Pixels, sign: impl IntoElement, room: Size<Pixels>) -> Div {
    let unit = across / 48.;
    let place = div()
        .absolute()
        .left(unit * 24. - room.width / 2.)
        .top(unit * 28.6 - room.height / 2.);
    folder.relative().child(place.child(sign))
}

/// A folder, `across` wide, in `color`, with `image` on it, drawn at `size`, in the place of a sign.
pub fn folder_with(across: Pixels, color: Hsla, image: Arc<RenderImage>, size: Size<Pixels>, cx: &App) -> Div {
    let own = looks::own(&[Drawings::FOLDER], cx).and_then(|drawing| fitted(&drawing, across, color, None, cx));
    let folder = own.unwrap_or_else(|| shown(Shape::Folder, across, color, None, IconName::Folder, cx));
    on_its_front(folder, across, img(image).w(size.width).h(size.height), size)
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

/// The room round the theme's own drawing of a folder, or of a file, where it has one.
fn own_margins(folder: bool, cx: &App) -> Option<own::Margins> {
    let name = if folder { Drawings::FOLDER } else { Drawings::FILE };
    looks::own(&[name], cx).map(|drawing| own::margins(&drawing, cx))
}

/// How much of a picture's square is empty under a folder, or under a file's page: 0 for nothing, 1 for all of it.
#[must_use]
pub fn under(folder: bool, cx: &App) -> f32 {
    own_margins(folder, cx).map_or_else(|| under_glints(folder), |own| own.foot)
}

/// [`under`] for Glint's own folder and page.
const fn under_glints(folder: bool) -> f32 {
    1. - if folder { POCKET_FOOT } else { PAGE_FOOT } / 48.
}

/// How much of its picture's square is empty at either side of Glint's own folder.
const BESIDE_FOLDER: f32 = 4. / 48.;

/// How much of a picture's square is empty at either side of a folder, or of a file's page, as [`under`] says it.
#[must_use]
pub fn beside(folder: bool, cx: &App) -> f32 {
    let side = if folder { BESIDE_FOLDER } else { 8. / 48. };
    own_margins(folder, cx).map_or(side, |own| own.side)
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
    /// what is in front of it begins. It is seen down to `seen_to`.
    fn card(&self, stand: Stand, foot: f32, seen_to: f32, unit: Pixels, cx: &App) -> Div {
        let Stand { x, y, w } = stand;
        // What is seen of the picture inside the paper's edge, once it is out.
        let (room, seen) = (w - 2. * PRINT_EDGE, seen_to - y - PRINT_EDGE);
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
            .rounded_t(unit * print_corner(cx))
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

/// How round the corners of a print are, beside the drawings that are on.
fn print_corner(cx: &App) -> f32 {
    if Look::now(cx).is_sharp() { 0. } else { PRINT_CORNER }
}

/// Whether the theme has a drawing of its own for folders.
pub fn has_own_folder(cx: &App) -> bool {
    looks::own(&[Drawings::FOLDER], cx).is_some()
}

/// Whether a folder can be shown open with prints in it ([`folder_holding`]): Glint's own can, and a theme's own where
/// it has both halves of an open one, for the folder of `place` or for every folder.
pub fn folder_opens(place: Option<KnownId>, cx: &App) -> bool {
    !has_own_folder(cx) || has_own_pocket(place, cx)
}

/// Whether the theme has drawings of both halves of an open folder, for the folder of `place` or for every folder: then
/// the prints of that folder stand in a pocket of the theme's own.
#[must_use]
pub fn has_own_pocket(place: Option<KnownId>, cx: &App) -> bool {
    let has = |front| looks::own_pocket(place, front, cx).is_some();
    has(false) && has(true)
}

/// Whether any folder can be shown open with prints in it: every one ([`folder_opens`]), or that of a place alone.
#[must_use]
pub fn some_folder_opens(cx: &App) -> bool {
    const PLACES: [KnownId; 7] = [
        KnownId::Home,
        KnownId::Desktop,
        KnownId::Documents,
        KnownId::Downloads,
        KnownId::Pictures,
        KnownId::Music,
        KnownId::Videos,
    ];
    folder_opens(None, cx) || PLACES.iter().any(|place| has_own_pocket(Some(*place), cx))
}

/// The prints of an open folder `across` wide between its `back` and its `pocket`, which begins `opens_at` from the top,
/// `lower` than Glint's own does once it is open.
fn prints_between(
    across: Pixels,
    (back, pocket): (Div, Div),
    (opens_at, lower): (f32, f32),
    (front, behind): (&Print, Option<&Print>),
    cx: &App,
) -> Div {
    let unit = across / 48.;
    let stand = Stand {
        // It makes room as the other one comes out behind it.
        y: IN_FRONT.y + lower + LOWER * behind.map_or(0., |print| theme::motion::enter(print.out)),
        ..IN_FRONT
    };
    let stand_behind = Stand {
        y: BEHIND.y + lower,
        ..BEHIND
    };
    div()
        .relative()
        .flex_none()
        .size(across)
        .child(back)
        .children(behind.map(|print| {
            // In the shade of the one in front.
            let shade = div().absolute().inset_0().bg(gpui_kit::black().opacity(0.14));
            let foot = stand.y + front.sunk() + PRINT_CORNER + LAP;
            print
                .card(stand_behind, foot.min(opens_at + LAP), POCKET + lower, unit, cx)
                .child(shade.rounded_t(unit * print_corner(cx)))
        }))
        .child(front.card(stand, opens_at + LAP, POCKET + lower, unit, cx))
        .child(pocket)
}

/// [`folder_holding`] between the two halves of an open folder that the theme has drawings of, for the folder of `place`
/// or for every folder. `None` where it hasn't both.
fn in_own_pocket(
    place: Option<KnownId>,
    across: Pixels,
    color: Hsla,
    prints: (&Print, Option<&Print>),
    cx: &App,
) -> Option<Div> {
    let (back, pocket) = (
        looks::own_pocket(place, false, cx)?,
        looks::own_pocket(place, true, cx)?,
    );
    // Where the half in front begins is where the pocket does. It stays as it was drawn while a print comes out.
    let opens_at = own::margins(&pocket, cx).top * 48.;
    let lower = (opens_at - POCKET).clamp(-POCKET / 2., POCKET / 2.);
    let half = |drawing: &Drawing| Some(fitted(drawing, across, color, None, cx)?.absolute().top_0().left_0());
    Some(prints_between(
        across,
        (half(&back)?, half(&pocket)?),
        (opens_at, lower),
        prints,
        cx,
    ))
}

/// A folder `across` wide, in `color`, open, with one print standing in its pocket or two. The pocket opens as the
/// print in `front` comes out. A theme's own drawing of a folder is shown as it is, where the theme has not the two
/// halves of an open one too ([`folder_opens`]): where its pocket is isn't known. `place`: whose folder it is, where
/// it is that of a place.
pub fn folder_holding(
    place: Option<KnownId>,
    across: Pixels,
    color: Hsla,
    front: &Print,
    behind: Option<&Print>,
    cx: &App,
) -> Div {
    if let Some(own) = in_own_pocket(place, across, color, (front, behind), cx) {
        return own;
    }
    if has_own_folder(cx) {
        return folder(across, color, None, cx);
    }
    let unit = across / 48.;
    let layers = (
        drawn(Shape::FolderBack, across, color, None, cx),
        drawn(Shape::FolderFront, across, color, None, cx),
    );
    let (Some(back), Some(pocket)) = layers else {
        return folder(across, color, None, cx);
    };
    let layer = |image: Arc<RenderImage>| img(image).absolute().left_0().w(across).object_fit(ObjectFit::Fill);
    // The pocket sinks from where a closed folder has it: until then its picture is stretched, up from its foot.
    let opens_at = CLOSED_POCKET + (POCKET - CLOSED_POCKET) * theme::motion::enter(front.out);
    let stretch = (POCKET_FOOT - opens_at) / (POCKET_FOOT - POCKET);
    let back = div().child(layer(back).top_0().h(across));
    let pocket = div().child(
        layer(pocket)
            .top(unit * (POCKET_FOOT * (1. - stretch)))
            .h(across * stretch),
    );
    prints_between(across, (back, pocket), (opens_at, 0.), (front, behind), cx)
}

/// A file: a page in `color` with the corner turned down and `mark` on it.
pub fn page(across: Pixels, color: Hsla, mark: Option<IconName>, cx: &App) -> Div {
    page_named(&[Drawings::FILE], across, color, mark, cx)
}

/// [`page()`], in the theme's own drawing for the first of `names` it has one for.
fn page_named(names: &[&str], across: Pixels, color: Hsla, mark: Option<IconName>, cx: &App) -> Div {
    let own = looks::own(names, cx).and_then(|drawing| fitted(&drawing, across, color, mark, cx));
    own.unwrap_or_else(|| shown(Shape::Page, across, color, mark, IconName::File, cx))
}

/// A file's page with `image` on it, drawn at `size`, in the place of a sign.
pub fn page_with(across: Pixels, color: Hsla, image: Arc<RenderImage>, size: Size<Pixels>, cx: &App) -> Div {
    let unit = across / 48.;
    let (x, y) = Look::now(cx).sign();
    page_named(&["file-app", Drawings::FILE], across, color, None, cx)
        .relative()
        .child(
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
    let own = looks::own(&[emblem.drawing(), Drawings::PLACE], cx);
    let sign = Some(emblem.fallback_icon());
    if let Some(own) = own.and_then(|drawing| fitted(&drawing, across, color, sign, cx)) {
        return own;
    }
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

/// A place that there is no emblem for, such as a plugin's page, `across` wide: `sign` as the theme draws places, else the
/// sign alone, in `color` while it is `active`.
pub fn place(sign: IconName, across: Pixels, color: Hsla, active: bool, cx: &App) -> Div {
    let own = looks::own(&[Drawings::PLACE], cx);
    if let Some(own) = own.and_then(|drawing| fitted(&drawing, across, color, Some(sign), cx)) {
        return own;
    }
    let color = if active {
        color
    } else {
        theme::tokens(cx).muted_foreground
    };
    let sign = crate::kit::icon(sign).size(across * 0.85).text_color(color);
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(across)
        .child(sign)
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
pub fn known_folder(id: KnownId, across: Pixels, cx: &App) -> Div {
    let tone = theme::place_tone(theme::Place::Known(id), cx);
    let names = [Drawings::of_place(id), Drawings::FOLDER];
    folder_named(&names, across, tone, Some(crate::kit::known_icon(id)), cx)
}

/// One of the window's own buttons, in the order a theme's drawings for them have ([`Drawings::buttons`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowButton {
    /// The one that makes the window small.
    Minimize,
    /// The one that makes it as large as the screen, and as it was again.
    Maximize,
    /// The one that closes it.
    Close,
}

/// The theme's own drawing for `button`, `across` wide, with `color` for its own. `None` where it has none: then the
/// button is what Windows or Glint draws.
#[must_use]
pub fn window_button(button: WindowButton, across: Pixels, color: Hsla, cx: &App) -> Option<Div> {
    let name = Drawings::buttons()[button as usize];
    looks::own(&[name], cx).and_then(|drawing| fitted(&drawing, across, color, None, cx))
}

/// Who draws the signs of the window's own buttons where the theme has them another way than Windows: a line, a
/// square and a diamond, or the theme's own drawings. `None` where they are Windows' own, or dots.
#[must_use]
pub fn window_signs(cx: &App) -> Option<WindowSigns> {
    /// How wide a sign is.
    const ACROSS: Pixels = px(10.);
    let buttons = theme::buttons(cx);
    if !matches!(buttons, Buttons::Geometric | Buttons::Own) {
        return None;
    }
    Some(Rc::new(move |sign, _, cx| {
        let color = theme::tokens(cx).foreground;
        if buttons == Buttons::Own {
            let button = match sign {
                WindowSign::Minimize => WindowButton::Minimize,
                WindowSign::Maximize | WindowSign::Restore => WindowButton::Maximize,
                WindowSign::Close => WindowButton::Close,
            };
            // Windows' own for one that the theme has not.
            return window_button(button, ACROSS * 1.4, color, cx).map(IntoElement::into_any_element);
        }
        let line = px(1.5);
        let shape = div().flex_none().border_color(color);
        let shape = match sign {
            WindowSign::Minimize => shape.w(ACROSS).h(line).bg(color),
            WindowSign::Maximize => shape.size(ACROSS).border(line),
            // The square it was, behind the one it is.
            WindowSign::Restore => shape.size(ACROSS).border(line).rounded(px(3.)),
            // A square that stands on a corner.
            WindowSign::Close => shape
                .size(ACROSS)
                .border(line)
                .rounded(ACROSS / 2.)
                .corner_shape(CornerShape::Chamfer),
        };
        Some(shape.into_any_element())
    }))
}

/// A kind of file's picture: the folder, or the kind's page.
pub fn kind(kind: &Kind, across: Pixels, cx: &App) -> Div {
    kind_ending(kind, "", across, cx)
}

/// Whether the theme has a drawing for the files whose names end in `ending` alone ([`kind_ending`]). Asked by what
/// would else not keep the ending.
#[must_use]
pub fn has_own_ending(ending: &str, cx: &App) -> bool {
    looks::has_own_ending(ending, cx)
}

/// [`kind()`] for a file whose name ends in `ending`, with its dot or without: a theme can have a drawing for those
/// alone (`ext-rs`), which comes before the one for their kind and the one for every file.
pub fn kind_ending(kind: &Kind, ending: &str, across: Pixels, cx: &App) -> Div {
    let tone = theme::kind_tone(kind, cx);
    if kind.icon == KindIcon::Folder {
        return folder(across, tone.color, None, cx);
    }
    let mark = kind_mark(kind.icon);
    let own = looks::own_file(ending, kind.icon, cx);
    let own = own.and_then(|drawing| fitted(&drawing, across, tone.color, mark, cx));
    own.unwrap_or_else(|| shown(Shape::Page, across, tone.color, mark, IconName::File, cx))
}

#[cfg(test)]
mod tests {
    use super::*;
    use glint_model::store::Settings;
    use glint_model::style::Style;
    use gpui_kit::hsla;

    #[gpui_kit::test]
    fn the_windows_buttons_are_drawn_here_only_as_shapes_or_as_the_themes_own(cx: &mut gpui_kit::TestAppContext) {
        let _guard = crate::testing::lock();
        cx.update(crate::testing::init);
        let (mut window, _) = crate::testing::open_window(cx, |_, cx| cx.new(|_| crate::testing::Host));
        for &buttons in Buttons::ALL {
            window.update(|_, cx| {
                let settings = Settings {
                    style: Style {
                        buttons,
                        ..Style::default()
                    },
                    ..Settings::default()
                };
                theme::set_looks(cx, theme::Looks::from(&settings));
                theme::apply(cx);
            });
            window.run_until_parked();
            window.update(|window, cx| {
                let signs = window_signs(cx);
                let drawn = matches!(buttons, Buttons::Geometric | Buttons::Own);
                assert_eq!(signs.is_some(), drawn, "{buttons:?}: Windows' own, or dots");
                let Some(signs) = signs else { return };
                let all = [
                    WindowSign::Minimize,
                    WindowSign::Maximize,
                    WindowSign::Restore,
                    WindowSign::Close,
                ];
                for sign in all {
                    // A theme that says its own and has none drawn leaves Windows' own there.
                    let has = signs(sign, window, cx).is_some();
                    assert_eq!(has, buttons == Buttons::Geometric, "{buttons:?}");
                }
            });
        }
        window.update(|_, cx| {
            theme::set_looks(cx, theme::Looks::from(&Settings::default()));
            theme::apply(cx);
        });
    }

    fn key(device: u16, n: u32) -> Key {
        let [r, g, b, _] = n.to_le_bytes();
        Key {
            shape: Shape::Folder,
            device,
            rgb: [r, g, b],
            mark: None,
            look: Look::default(),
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
            cache.begin_frame(None, &mut evicted);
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
        cache.begin_frame(None, &mut evicted);
        assert_eq!(cache.entries.len(), 20);
        assert_eq!(evicted.len(), 0);
        // The frame after still keeps them: they were drawn in the frame before it.
        cache.begin_frame(None, &mut evicted);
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
            cache.begin_frame(None, &mut evicted);
        }
        assert_eq!(evicted.len(), 0);
        assert_eq!(cache.entries.len(), 16);
        // One more is over, and only the excess goes.
        let newest = key(1024, 16);
        cache.insert(newest, Some(drawn()), &mut evicted);
        cache.begin_frame(None, &mut evicted);
        assert_eq!(evicted.len(), 1);
        assert_eq!(cache.bytes, BYTES_KEPT);
        assert_eq!(cache.entries.len(), 16);
        assert!(matches!(cache.get(newest), Held::Picture(_)));
    }

    #[test]
    fn a_picture_that_somebody_holds_stays_until_they_let_go() {
        let mut cache = MadeCache::new();
        let (mut evicted, mut held) = (Vec::new(), Pictures::default());
        // 80 MiB, which is over budget, in something that is drawn once and shown again as it was.
        holding(&mut held, || {
            for i in 0..20u32 {
                cache.insert(key(1024, i), Some(drawn()), &mut evicted);
            }
        });
        for _ in 0..3 {
            cache.begin_frame(None, &mut evicted);
        }
        assert_eq!((cache.entries.len(), evicted.len()), (20, 0));
        drop(held);
        cache.begin_frame(None, &mut evicted);
        assert!(cache.bytes <= BYTES_KEPT);
        assert_ne!(evicted.len(), 0);
    }

    #[test]
    fn what_was_drawn_since_a_moment_goes_once_two_frames_were_drawn_without_it() {
        let mut cache = MadeCache::new();
        let (mut evicted, mut held) = (Vec::new(), Pictures::default());
        // What the window had before, which was not drawn since.
        cache.insert(key(8, 0), Some(drawn()), &mut evicted);
        cache.begin_frame(None, &mut evicted);
        // Three frames of something else: its pictures, one that somebody holds, and one that is drawn to the end.
        for _ in 0..3 {
            cache.begin_frame(None, &mut evicted);
            cache.insert(key(8, 1), Some(drawn()), &mut evicted);
            cache.insert(key(8, 2), None, &mut evicted);
            holding(&mut held, || cache.insert(key(8, 3), Some(drawn()), &mut evicted));
            cache.insert(key(8, 4), Some(drawn()), &mut evicted);
        }
        // It is gone, and the window draws two frames without it.
        cache.begin_frame(None, &mut evicted);
        cache.get(key(8, 4));
        assert_eq!(
            (cache.entries.len(), evicted.len()),
            (5, 6),
            "nothing went but what was drawn anew"
        );
        evicted.clear();
        // The frame it began in is five back from this one.
        cache.begin_frame(Some(5), &mut evicted);
        let left = |cache: &MadeCache| [0, 1, 2, 3, 4].map(|nth| cache.entries.contains_key(&key(8, nth)));
        assert_eq!(left(&cache), [true, false, false, true, true]);
        assert_eq!(evicted.len(), 1, "one that couldn't be drawn has no picture");
        let kept: usize = cache.entries.values().map(|kept| kept.bytes).sum();
        assert_eq!(kept, cache.bytes);
        drop(held);
    }

    #[test]
    fn pictures_wait_two_frames_to_be_let_go_of() {
        let before = now();
        let _released = take_evicted();
        assert!(!lets_go());
        let since = now();
        let _released = take_evicted();
        let key = key(8, 0);
        let draw = || MADE.with(|made| made.borrow_mut().insert(key, Some(drawn()), &mut Vec::new()));
        let has = || MADE.with(|made| made.borrow().entries.contains_key(&key));
        draw();
        let_go_since(since);
        // The earliest that anybody asked for counts.
        let_go_since(since);
        assert!(lets_go() && has());
        assert_eq!(take_evicted().len(), 0);
        assert!(lets_go() && has(), "it may be on the screen yet");
        assert_eq!(take_evicted().len(), 1);
        assert!(!lets_go() && !has());
        // What was drawn before that moment stays.
        draw();
        let after = now();
        let _released = [take_evicted(), take_evicted()];
        let_go_since(after);
        let _released = [take_evicted(), take_evicted()];
        assert!(!lets_go() && has());
        let_go_since(before);
        let _released = [take_evicted(), take_evicted()];
        assert!(!has());
    }

    #[test]
    fn who_holds_pictures_inside_of_what_another_holds_has_them_for_both() {
        let mut cache = MadeCache::new();
        let mut evicted = Vec::new();
        let (mut outer, mut inner) = (Pictures::default(), Pictures::default());
        cache.insert(key(8, 0), Some(drawn()), &mut evicted);
        holding(&mut outer, || {
            cache.get(key(8, 0));
            holding(&mut inner, || {
                cache.get(key(8, 0));
                cache.insert(key(8, 1), Some(drawn()), &mut evicted);
            });
            cache.insert(key(8, 2), Some(drawn()), &mut evicted);
        });
        assert_eq!((outer.0.len(), inner.0.len()), (3, 2), "each once");
        // What is drawn after that is nobody's, and what is drawn again is held already.
        cache.insert(key(8, 3), Some(drawn()), &mut evicted);
        holding(&mut inner, || cache.get(key(8, 1)));
        assert_eq!((outer.0.len(), inner.0.len()), (3, 2));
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
        cache.begin_frame(None, &mut evicted);
        cache.begin_frame(None, &mut evicted);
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
        cache.begin_frame(None, &mut evicted);
        cache.begin_frame(None, &mut evicted);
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
                    look: Look::default(),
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
                    let under = under_glints(shape == Shape::Folder) * 30.;
                    assert!((empty - under).abs() < 1., "{shape:?}: {empty} rows, not {under}");
                }
                let again = picture(key, amber, cx).expect("kept");
                assert!(Arc::ptr_eq(&first, &again), "{shape:?}: made once");
            }
        });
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
            Emblem::Phone { nearly_full: false },
            Emblem::Phone { nearly_full: true },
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
                            look: Look::default(),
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
                    look: Look::default(),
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
            (Emblem::Phone { nearly_full: false }, drive_tone),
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
                            look: Look::default(),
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
