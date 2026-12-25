//! The scene behind the window ([`style::Scene`]): mountains, a reef, a cat on the roofs. It is an SVG in the window's own
//! colors, as strong as leaves what is written on it readable, and drawn off the UI thread at about the pixels it covers:
//! until it is ready the one before it stays.
//!
//! A theme can bring one of its own ([`Drawings::SCENE`]), and one for the head over the files ([`Drawings::HEAD`]): those are
//! drawn as they are, and then as faint, color by color, as what is written on them needs.
//!
//! Where the window is mirrored they look the other way ([`Mirrors`]).
//!
//! In a file, `@G1` to `@G6` are the ground toward the color of text, from barely there to plain, `@A1` to `@A4` toward the
//! accent, `@B1` to `@B4` toward the theme's second color, `@LIT` is a dot of light and `@GROUND` the ground.

use super::own::safely;
use super::page::{Finish, Page, Words, columns};
use super::{Held, MadeCache, Named, focus, keep, looks, rasterized};
use crate::theme::{self, Inks, Region, Tokens};
use glint_model::num::saturating_u16;
use glint_model::style::{self, Backcloth, Color, Drawings, HeadAlign, HeadCover, Mirrors};
use gpui_kit::prelude::*;
use gpui_kit::{
    Animation, AnimationExt as _, AnyElement, App, Bounds, Corners, Pixels, RenderImage, Size, SvgRenderer, Window,
    canvas, div, ease_in_out, point, px, size,
};
use std::cell::RefCell;
use std::collections::HashSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How large a scene is in its file.
const WIDE: u16 = 1600;
const HIGH: u16 = 1000;
/// A scene is drawn this many pixels wide, or twice as many, three times: a window that is made larger by a little is not
/// worth another picture.
const STEP: u16 = 160;
/// What is behind a head is made anew each time that gets this much wider: words are on a part of it.
const HEAD_STEP: u16 = 32;
/// And no wider than this, which is 16 MB.
const WIDEST: u16 = 2560;
/// The most pixels of what is behind a head, across.
const WIDEST_HEAD: u16 = 5120;
/// The bytes to keep: the window's, and those Settings shows to choose from.
const KEPT: usize = 24 << 20;
/// How many are drawn at a time. The others wait for the next frame.
const AT_ONCE: usize = 2;
/// How long one scene takes to give way to the next.
const FADE: Duration = Duration::from_millis(420);

/// How far each color of a file is from the ground to the one it goes toward.
const TOWARD_INK: [f64; 6] = [0.035, 0.065, 0.1, 0.145, 0.2, 0.27];
const TOWARD_TINT: [f64; 4] = [0.08, 0.17, 0.3, 0.48];
/// How well text has to read on all of it, and text that stands back (WCAG's contrast).
const READS: f64 = 4.5;
const READS_QUIETLY: f64 = 3.;

thread_local! {
    static SCENES: RefCell<MadeCache<Drawing>> = RefCell::new(MadeCache::within(KEPT));
    /// The ones being drawn.
    static MAKING: RefCell<HashSet<Drawing>> = RefCell::new(HashSet::new());
    /// What this process's window shows.
    static SHOWN: RefCell<Shown> = const { RefCell::new(Shown::NOTHING) };
}

/// Starts a frame for the scenes, as [`super::take_evicted`] does for the other pictures.
pub(super) fn begin_frame(back: Option<u64>, evicted: &mut Vec<Arc<RenderImage>>) {
    SCENES.with(|scenes| scenes.borrow_mut().begin_frame(back, evicted));
}

/// The SVG of `scene`. None for no scene.
const fn file(scene: style::Scene) -> Option<&'static str> {
    macro_rules! file {
        ($name:literal) => {
            Some(include_str!(concat!("scenes/", $name, ".svg")))
        };
    }
    match scene {
        style::Scene::None | style::Scene::Own => None,
        style::Scene::Peaks => file!("peaks"),
        style::Scene::Dunes => file!("dunes"),
        style::Scene::Forest => file!("forest"),
        style::Scene::Meadow => file!("meadow"),
        style::Scene::Sea => file!("sea"),
        style::Scene::Reef => file!("reef"),
        style::Scene::Clouds => file!("clouds"),
        style::Scene::Blossom => file!("blossom"),
        style::Scene::City => file!("city"),
        style::Scene::Rooftops => file!("rooftops"),
        style::Scene::Planets => file!("planets"),
        style::Scene::Sunset => file!("sunset"),
        style::Scene::Rays => file!("rays"),
        style::Scene::Shapes => file!("shapes"),
        style::Scene::Ribbons => file!("ribbons"),
        style::Scene::Circuit => file!("circuit"),
    }
}

/// A scene in its colors, at a size.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Drawing {
    scene: style::Scene,
    ground: Color,
    text: Color,
    quiet: Color,
    accent: Color,
    second: Color,
    /// How many device pixels it is across and down.
    device: (u16, u16),
    /// Whether it looks the other way than it was drawn.
    over: bool,
    /// What tells one of the person's own from the others.
    own: Option<Own>,
}

/// A scene of the person's own, or what they have behind a head.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Own {
    /// Which drawing it is.
    id: u64,
    /// How wide and high it is in its file.
    sides: (u16, u16),
    /// How much of its width is shown, from its end.
    shown: u16,
    /// Every color it can name.
    inks: Inks,
    /// Where words are on it.
    words: Words,
    /// How many device pixels wide all of that is which it is at the end of.
    whole: u16,
    /// Which versions there are of it, where the part with the most in it is shown and not its end.
    fullest: Option<focus::Versions>,
}

/// The person's own scene, where `scene` is that.
fn own_scene(scene: style::Scene, cx: &App) -> Option<style::Drawing> {
    (scene == style::Scene::Own)
        .then(|| looks::own(&[Drawings::SCENE], cx))
        .flatten()
}

/// Whether what covers a part of the window looks the other way than it was drawn, as the window does.
fn over(cx: &App) -> bool {
    crate::i18n::is_rtl() && looks::mirrors(cx) != Mirrors::Nothing
}

impl Named for Drawing {
    fn bytes(self) -> usize {
        let (wide, high) = self.device;
        usize::from(wide) * usize::from(high) * 4
    }
}

impl Drawing {
    /// `scene` on a window of the colors `t`, whose second color is `second`, at no size yet.
    fn new(scene: style::Scene, t: &Tokens, second: Color) -> Self {
        Self {
            scene,
            ground: theme::as_color(t.chrome),
            text: theme::as_color(t.foreground),
            quiet: theme::as_color(t.muted_foreground),
            accent: theme::as_color(t.primary),
            second,
            device: (0, 0),
            over: false,
            own: None,
        }
    }

    /// `file` in its place, with `words` where those are.
    fn with(self, file: &style::Drawing, words: Words, cx: &App) -> Self {
        let sides = file.sides();
        let own = Own {
            id: file.id(),
            sides,
            shown: sides.0,
            inks: looks::inks(cx),
            words,
            whole: 0,
            fullest: None,
        };
        Self { own: Some(own), ..self }
    }

    /// It with the part shown that has the most in it. These `versions` there are of it.
    fn at_its_fullest(self, versions: focus::Versions) -> Self {
        let own = self.own.map(|own| Own {
            fullest: Some(versions),
            ..own
        });
        Self { own, ..self }
    }

    /// [`Self::new`], with the drawing of the person's own that `scene` is, where it is one. On what has the colors `t`,
    /// with `words` where those are.
    fn asked(scene: style::Scene, t: &Tokens, second: Color, words: Words, cx: &App) -> (Self, Option<style::Drawing>) {
        let drawing = Self {
            over: over(cx),
            ..Self::new(scene, t, second)
        };
        let file = own_scene(scene, cx);
        let drawing = file.as_ref().map_or(drawing, |file| drawing.with(file, words, cx));
        (drawing, file)
    }

    /// It at the size that covers `room` on a screen with `scale` pixels to a logical one.
    fn over_all(self, room: Size<Pixels>, scale: f32) -> Self {
        let sides = self.own.map_or((WIDE, HIGH), |own| own.sides);
        let across = cover(sides, room).width / px(1.) * scale;
        let steps = saturating_u16((across / f32::from(STEP)).ceil().max(1.));
        let wide = steps.saturating_mul(STEP).min(WIDEST);
        let down = f32::from(wide) * f32::from(sides.1) / f32::from(sides.0.max(1));
        let own = self.own.map(|own| Own { whole: wide, ..own });
        Self {
            device: (wide, saturating_u16(down.round().clamp(1., f32::from(WIDEST)))),
            own,
            ..self
        }
    }

    /// It as high as `room` on such a screen, and as much of it from its end as there is room for.
    fn at_the_end(self, room: Size<Pixels>, scale: f32) -> Self {
        let Some(own) = self.own else { return self };
        let device = |side: Pixels| (f32::from(side) * scale).ceil().max(1.);
        let steps = saturating_u16((device(room.width) / f32::from(HEAD_STEP)).ceil());
        let whole = steps.saturating_mul(HEAD_STEP).clamp(HEAD_STEP, WIDEST_HEAD);
        let high = device(room.height).min(f32::from(WIDEST));
        // How many of its pixels are one of its units.
        let times = high / f32::from(own.sides.1.max(1));
        let wide = f32::from(whole).min((f32::from(own.sides.0) * times).round().max(1.));
        let shown = saturating_u16((wide / times).round()).clamp(1, own.sides.0.max(1));
        Self {
            device: (saturating_u16(wide), saturating_u16(high)),
            own: Some(Own { shown, whole, ..own }),
            ..self
        }
    }

    /// Whether it shows what `other` does, at another size.
    fn is_as(self, other: Self) -> bool {
        let sized = |own: Own| Own {
            shown: 0,
            whole: 0,
            words: match own.words {
                // The same words cover less of a larger box, and others go further.
                Words::InCorner { right, .. } => Words::InCorner {
                    right,
                    across: 0,
                    from: 0,
                    down: 0,
                },
                Words::AtLeft(_) => Words::AtLeft(0),
                Words::AtRight(_) => Words::AtRight(0),
                Words::InMiddle(_) => Words::InMiddle(0),
                Words::Everywhere => Words::Everywhere,
            },
            ..own
        };
        let without = |drawing: Self| Self {
            device: (0, 0),
            own: drawing.own.map(sized),
            ..drawing
        };
        without(self) == without(other)
    }

    /// The most of `color` there can be on the ground, up to `most`, for what is written there to be read.
    fn toward(self, color: Color, most: f64) -> Color {
        let share = |text, reads| self.ground.most_light(color, text, reads, most);
        let share = share(self.text, READS).min(share(self.quiet, READS_QUIETLY));
        self.ground.toward(color, share)
    }

    /// The scene in these colors.
    fn svg(self) -> Option<String> {
        let file = file(self.scene)?;
        let ink = self.text.toward(self.accent, 0.35);
        let light = if self.ground.is_dark() {
            Color::WHITE
        } else {
            self.accent
        };
        let mut svg = file.to_owned();
        let sets = [
            ("@G", ink, TOWARD_INK.as_slice()),
            ("@A", self.accent, TOWARD_TINT.as_slice()),
            ("@B", self.second, TOWARD_TINT.as_slice()),
        ];
        svg = svg
            .replace("@GROUND", &self.ground.hex())
            .replace("@LIT", &self.ground.toward(self.accent.toward(light, 0.5), 0.72).hex());
        for (name, color, shares) in sets {
            for (at, share) in (1..).zip(shares) {
                svg = svg.replace(&format!("{name}{at}"), &self.toward(color, *share).hex());
            }
        }
        Some(svg)
    }

    /// Its picture, which is drawn anywhere but on the UI thread. `file` is the person's own one.
    fn draw(self, file: Option<&style::Drawing>, renderer: &SvgRenderer) -> Option<Arc<RenderImage>> {
        let (Some(file), Some(own)) = (file, self.own) else {
            let picture = rasterized(&self.svg()?, self.device, renderer)?;
            let finish = Finish {
                under: None,
                from_end: false,
                over: self.over,
            };
            return finish.of(&picture);
        };
        let page = Page {
            ground: self.ground,
            text: self.text,
            quiet: self.quiet,
        };
        let svg = file.svg(None, self.accent, |role| own.inks.of(role));
        let high = f32::from(own.sides.1.max(1));
        let aside = own.fullest.map_or(0., |versions| {
            let wide = f32::from(own.shown) / high;
            let aside = focus::aside(versions, (&svg, own.sides, self.ground), wide, renderer);
            aside.min(f32::from(own.sides.0 - own.shown) / high)
        });
        // It is drawn from there to its end, and what is beyond the part that is shown is cut off then.
        let all = own.shown + saturating_u16((aside * high).round());
        let beyond = saturating_u16((aside * f32::from(self.device.1)).round());
        let from_end = all < own.sides.0;
        let svg = if from_end {
            from_its_end(&svg, own.sides, all)
        } else {
            svg
        };
        let picture = safely(&svg, (self.device.0.saturating_add(beyond), self.device.1), renderer)?;
        let finish = Finish {
            under: Some((page, own.words, own.whole)),
            from_end,
            over: self.over,
        };
        if beyond == 0 {
            return finish.of(&picture);
        }
        finish.of(&columns(&picture, self.device.0, from_end)?)
    }

    /// Its picture, once it is drawn: until then it is being drawn, and the window draws again when it is there. `file` is the
    /// person's own one.
    fn picture(self, file: Option<style::Drawing>, cx: &mut App) -> Option<Arc<RenderImage>> {
        match SCENES.with(|scenes| scenes.borrow_mut().get(self)) {
            Held::Picture(kept) => return Some(kept),
            Held::Undrawable => return None,
            Held::Nothing => {}
        }
        let begins = MAKING.with(|making| {
            let mut making = making.borrow_mut();
            making.len() < AT_ONCE && making.insert(self)
        });
        if begins {
            let renderer = cx.svg_renderer();
            let drawn = cx.background_spawn(async move { self.draw(file.as_ref(), &renderer) });
            cx.spawn(async move |cx| {
                let drawn = drawn.await;
                MAKING.with(|making| making.borrow_mut().remove(&self));
                keep(&SCENES, self, drawn);
                cx.update(App::refresh_windows);
            })
            .detach();
        }
        None
    }

    /// [`Self::picture`], or until it is drawn the last one there was of the same drawing.
    fn picture_soon(self, file: Option<style::Drawing>, cx: &mut App) -> Option<Arc<RenderImage>> {
        let last = || SCENES.with(|scenes| scenes.borrow_mut().last(|other| other.is_as(self)));
        self.picture(file, cx).or_else(|| last().map(|(_, picture)| picture))
    }
}

/// The last `shown` of `svg`, a drawing of `sides`, in units of its file. It begins with the drawing's end: a part that has an
/// edge, a mask or a strength of its own is drawn on a layer, and of one that is in another the renderer leaves out what is
/// farther than twice the picture's width from where it begins. In a long drawing that has to be what isn't shown.
pub(super) fn from_its_end(svg: &str, sides: (u16, u16), shown: u16) -> String {
    let (wide, high) = sides;
    // A drawing says how large it is by its box alone, so it is given sides in another. Those are whole numbers and so not quite
    // of its shape, which it has to fill all the same.
    let inner = svg.replacen(
        "<svg ",
        &format!("<svg width=\"{wide}\" height=\"{high}\" preserveAspectRatio=\"none\" "),
        1,
    );
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {shown} {high}\"><g transform=\"matrix(-1 0 0 1 {wide} 0)\">{inner}</g></svg>"
    )
}

/// How large a scene of the `sides` is drawn to cover all of `room`.
fn cover(sides: (u16, u16), room: Size<Pixels>) -> Size<Pixels> {
    let (wide, high) = (f32::from(sides.0.max(1)), f32::from(sides.1.max(1)));
    let times = (room.width / px(wide)).max(room.height / px(high));
    size(px(wide * times), px(high * times))
}

/// `picture` over all of the box this is put in, whose corners are `round`: as much of it is gone at one side as at the
/// other, and of what is gone above and below it the part `above` is above.
fn covering(picture: Arc<RenderImage>, above: f32, round: Corners<Pixels>) -> impl IntoElement {
    let paint = move |bounds: Bounds<Pixels>, (): (), window: &mut Window, _: &mut App| {
        let all = around(bounds, &picture, above);
        paint_in(bounds, all, round, picture, window);
    };
    canvas(|_, _, _| (), paint).size_full()
}

/// Where `picture` is when it covers `bounds` as [`covering`] says.
fn around(bounds: Bounds<Pixels>, picture: &RenderImage, above: f32) -> Bounds<Pixels> {
    let sides = picture.size(0);
    let all = cover(
        (saturating_u16(sides.width.0), saturating_u16(sides.height.0)),
        bounds.size,
    );
    let gone = all.height - bounds.size.height;
    Bounds::new(
        point(bounds.center().x - all.width / 2., bounds.top() - gone * above),
        all,
    )
}

/// Where `picture` is when it is as high as `bounds` and at their end. `ready`: it was made for them, on a screen with `scale`
/// pixels to a logical one.
fn ending(bounds: Bounds<Pixels>, picture: &RenderImage, ready: bool, scale: f32) -> Bounds<Pixels> {
    let sides = picture.size(0).map(|side| f32::from(saturating_u16(side.0)));
    let all = if ready {
        size(px(sides.width / scale), px(sides.height / scale))
    } else {
        size(
            bounds.size.height * (sides.width / sides.height.max(1.)),
            bounds.size.height,
        )
    };
    let left = if crate::i18n::is_rtl() {
        bounds.left()
    } else {
        bounds.right() - all.width
    };
    Bounds::new(point(left, bounds.top()), all)
}

/// Draws `picture` at `all`, as much of it as is in `bounds`, whose corners are `round`.
fn paint_in(
    bounds: Bounds<Pixels>,
    all: Bounds<Pixels>,
    round: Corners<Pixels>,
    picture: Arc<RenderImage>,
    window: &mut Window,
) {
    if let Err(e) = window.paint_image(bounds, all, round, picture, 0, false) {
        glint_core::crash::note(format_args!("can't draw the scene: {e:#}"));
    }
}

/// What the window shows of scenes.
struct Shown {
    now: Option<(Drawing, Arc<RenderImage>)>,
    /// The one before it, on its way out since then.
    before: Option<(Drawing, Arc<RenderImage>)>,
    since: Option<Instant>,
    /// How often one took another's place.
    turn: usize,
}

impl Shown {
    const NOTHING: Self = Self {
        now: None,
        before: None,
        since: None,
        turn: 0,
    };

    /// Takes in that `drawing` is to be shown, and is `ready` or not yet.
    fn follow(&mut self, drawing: Drawing, ready: Option<Arc<RenderImage>>) {
        if self.since.is_some_and(|since| since.elapsed() >= FADE) {
            (self.before, self.since) = (None, None);
        }
        // What is still drawn is still kept: one that is let go in between would be sent to the GPU again, and stay there.
        SCENES.with(|scenes| {
            let mut scenes = scenes.borrow_mut();
            for (drawing, _) in self.now.iter().chain(&self.before) {
                scenes.get(*drawing);
            }
        });
        let Some(ready) = ready else { return };
        match &mut self.now {
            Some((shown, picture)) if shown.is_as(drawing) => (*shown, *picture) = (drawing, ready),
            now => {
                self.before = now.replace((drawing, ready));
                self.since = Some(Instant::now());
                self.turn += 1;
            }
        }
    }
}

/// Whether the theme has a drawing for the head over the files alone.
#[must_use]
pub fn has_head_drawing(cx: &App) -> bool {
    looks::own(&[Drawings::HEAD], cx).is_some()
}

/// Whether the head over the files has the scene behind it, which then isn't behind the window: that is so where the theme has
/// no drawing for the head alone.
#[must_use]
pub fn scene_is_in_head(cx: &App) -> bool {
    theme::head_cover(cx) == HeadCover::Scene && !has_head_drawing(cx)
}

/// Whether there is a picture for the head over the files, where that has one behind it ([`banner`]).
#[must_use]
pub fn has_banner(cx: &App) -> bool {
    !theme::scene(cx).is_none() || has_head_drawing(cx)
}

/// The scene the person chose, over all of the window. None while there is none, and where it is over the files instead.
pub fn scene(window: &Window, cx: &mut App) -> Option<AnyElement> {
    let chosen = theme::scene(cx);
    if chosen.is_none() || scene_is_in_head(cx) {
        SHOWN.with(|shown| *shown.borrow_mut() = Shown::NOTHING);
        return None;
    }
    let t = Region::Window.within(|| theme::settled(cx)).clone();
    let (room, scale) = (window.viewport_size(), window.scale_factor());
    let (drawing, file) =
        Region::Window.within(|| Drawing::asked(chosen.scene, &t, theme::second(cx), Words::Everywhere, cx));
    let drawing = drawing.over_all(room, scale);
    let ready = drawing.picture(file, cx);
    let (now, before, turn) = SHOWN.with(|shown| {
        let mut shown = shown.borrow_mut();
        shown.follow(drawing, ready);
        let picture = |shown: &Option<(Drawing, Arc<RenderImage>)>| Some(shown.as_ref()?.1.clone());
        let turning = shown.since.is_some() && !cx.reduce_motion();
        let before = picture(&shown.before).filter(|_| turning);
        Some((picture(&shown.now)?, before, turning.then_some(shown.turn)))
    })?;
    let layer = || div().absolute().inset_0();
    let fade = || Animation::new(FADE).with_easing(ease_in_out);
    // A window that is lower than the scene has its foot.
    let whole = |picture| covering(picture, 1., Corners::default());
    let coming = layer().child(whole(now));
    let coming = match turn {
        Some(turn) => coming
            .with_animation(("scene-coming", turn), fade(), Styled::opacity)
            .into_any_element(),
        None => coming.into_any_element(),
    };
    let going = before.map(|before| {
        let going = layer().child(whole(before));
        going.with_animation(("scene-going", turn.unwrap_or_default()), fade(), |old, delta| {
            old.opacity(1. - delta)
        })
    });
    let both = layer().opacity(chosen.strength.share()).children(going).child(coming);
    Some(both.into_any_element())
}

/// `chosen` in small, over all of the box of `room` it is put in, whose corners are `round`, for a window of the colors `t`
/// whose second color is `second`. None while there is none, or until it is drawn.
pub fn scene_swatch(
    chosen: Backcloth,
    t: &Tokens,
    second: Color,
    room: Size<Pixels>,
    round: Corners<Pixels>,
    cx: &mut App,
) -> Option<AnyElement> {
    if chosen.is_none() {
        return None;
    }
    let scale = super::SCALE.with(std::cell::Cell::get);
    let (drawing, file) = Drawing::asked(chosen.scene, t, second, Words::Everywhere, cx);
    let picture = drawing.over_all(room, scale).picture_soon(file, cx)?;
    let layer = div().absolute().inset_0().opacity(chosen.strength.share());
    Some(layer.child(covering(picture, 1., round)).into_any_element())
}

/// How far down a scene the part of it is that says most, from 0 to 1: what a band across it shows.
const fn heart(scene: style::Scene) -> f32 {
    match scene {
        style::Scene::Planets | style::Scene::Clouds => 0.35,
        style::Scene::Sunset
        | style::Scene::Rays
        | style::Scene::Shapes
        | style::Scene::Circuit
        | style::Scene::Own => 0.5,
        style::Scene::None
        | style::Scene::Peaks
        | style::Scene::Dunes
        | style::Scene::Forest
        | style::Scene::Meadow
        | style::Scene::Sea
        | style::Scene::Reef
        | style::Scene::Blossom
        | style::Scene::City
        | style::Scene::Rooftops
        | style::Scene::Ribbons => 0.68,
    }
}

/// Where there are words on what is behind a head ([`banner`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lettering(Option<(HeadAlign, u16)>);

impl Lettering {
    /// All over it.
    pub const EVERYWHERE: Self = Self(None);

    /// Where words are that stand as `align` says and go over such a `share` of its width (0 to 1): from its start on, or from
    /// its middle to each side.
    #[must_use]
    pub fn over(align: HeadAlign, share: f32) -> Self {
        /// How many steps there are from none of it to all: each of them is another picture.
        const STEPS: f32 = 16.;
        /// How much of it they count for at the most. Beyond that it is as it was drawn, whatever is written there.
        const FROM_START: f32 = 0.6;
        const FROM_MIDDLE: f32 = 0.3;
        let most = match align {
            HeadAlign::Start => FROM_START,
            HeadAlign::Center => FROM_MIDDLE,
        };
        let far = ((share.max(0.) * STEPS).ceil() / STEPS).min(most);
        Self(Some((align, saturating_u16((far * 1000.).round()))))
    }

    /// The same for its picture, which may be set over afterwards.
    fn words(self, cx: &App) -> Words {
        match self.0 {
            None => Words::Everywhere,
            Some((HeadAlign::Center, far)) => Words::InMiddle(far),
            Some((HeadAlign::Start, far)) if crate::i18n::is_rtl() && !over(cx) => Words::AtRight(far),
            Some((HeadAlign::Start, far)) => Words::AtLeft(far),
        }
    }
}

/// What is behind the head over the files where its cover is the scene, over all of the box this is put in, whose corners are
/// `round`: the theme's own drawing for it, as high as the box and kept at its end, or else a band of the scene. Where `words`
/// says there are some it is as faint as they need, and nowhere else. On what has the colors `t`, whose second color is
/// `second`. `None` where there is neither.
pub fn banner(
    chosen: Backcloth,
    words: Lettering,
    t: &Tokens,
    second: Color,
    round: Corners<Pixels>,
    cx: &App,
) -> Option<AnyElement> {
    behind_words((chosen, Share::Band), words.words(cx), t, second, round, cx)
}

/// Which part of its drawing for a head a theme's poster shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// Its end, as a head does.
    End,
    /// The one with the most in it.
    Fullest,
}

/// The theme's art over all of the box this is put in, whose corners are `round`: this `part` of its drawing for a head, as
/// high as the box, or else the scene. At the side where text begins there are `words` over such a part of it (0 to 1 each
/// way, from that side and from the top), and there alone it is as faint as they need. On what has the colors `t`, whose
/// second color is `second`. `None` where the theme has neither.
pub fn poster(
    part: Part,
    words: Bounds<f32>,
    t: &Tokens,
    second: Color,
    round: Corners<Pixels>,
    cx: &App,
) -> Option<AnyElement> {
    let count = |share: f32| saturating_u16((share.clamp(0., 1.) * 1000.).round());
    let words = Words::InCorner {
        right: crate::i18n::is_rtl() && !over(cx),
        across: count(words.right()),
        from: count(words.top()),
        down: count(words.bottom()),
    };
    behind_words((theme::scene(cx), Share::Whole(part)), words, t, second, round, cx)
}

/// How much of a scene there is in a box.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Share {
    /// A band of it, through what it is a picture of, and on what the files are on.
    Band,
    /// All of it, on the window itself, or this part of the drawing for a head.
    Whole(Part),
}

/// The theme's own drawing for a head, or else so much of the `chosen` scene, over all of the box this is put in
/// ([`banner`], [`poster`]).
fn behind_words(
    (chosen, share): (Backcloth, Share),
    words: Words,
    t: &Tokens,
    second: Color,
    round: Corners<Pixels>,
    cx: &App,
) -> Option<AnyElement> {
    let on_sheet = Tokens {
        chrome: t.background,
        ..t.clone()
    };
    let own = looks::own(&[Drawings::HEAD], cx);
    let of_head = own.is_some();
    let (drawing, file) = match own {
        Some(file) => {
            let drawing = Drawing {
                over: over(cx),
                ..Drawing::new(style::Scene::Own, &on_sheet, second)
            };
            let drawing = drawing.with(&file, words, cx);
            let drawing = if share == Share::Whole(Part::Fullest) {
                drawing.at_its_fullest(looks::versions(Drawings::HEAD, cx))
            } else {
                drawing
            };
            (drawing, Some(file))
        }
        None if chosen.is_none() => return None,
        None => {
            let on = if share == Share::Band { &on_sheet } else { t };
            Drawing::asked(chosen.scene, on, second, words, cx)
        }
    };
    let strength = if of_head { 1. } else { chosen.strength.share() };
    let paint = move |bounds: Bounds<Pixels>, (): (), window: &mut Window, cx: &mut App| {
        let scale = window.scale_factor();
        let (room, at) = match share {
            Share::Band => (size(bounds.size.width, px(1.)), heart(drawing.scene)),
            Share::Whole(_) => (bounds.size, 1.),
        };
        let drawing = if of_head {
            drawing.at_the_end(bounds.size, scale)
        } else {
            drawing.over_all(room, scale)
        };
        let Some(picture) = drawing.picture_soon(file, cx) else {
            return;
        };
        let all = if of_head {
            let made = picture.size(0).map(|side| saturating_u16(side.0));
            ending(bounds, &picture, (made.width, made.height) == drawing.device, scale)
        } else {
            around(bounds, &picture, at)
        };
        paint_in(bounds, all, round, picture, window);
    };
    let layer = div().absolute().inset_0().opacity(strength);
    Some(layer.child(canvas(|_, _, _| (), paint).size_full()).into_any_element())
}

#[cfg(test)]
mod tests {
    use super::*;
    use glint_model::num::nearest_f32;

    fn drawing(scene: style::Scene, t: &Tokens, room: Size<Pixels>) -> Drawing {
        Drawing::new(scene, t, theme::as_color(t.folder)).over_all(room, 1.)
    }

    #[gpui_kit::test]
    fn every_scene_draws_and_leaves_text_readable(cx: &mut gpui_kit::TestAppContext) {
        let _guard = crate::testing::lock();
        cx.update(|cx| {
            for (scene, dark) in style::Scene::ALL
                .iter()
                .flat_map(|scene| [(*scene, true), (*scene, false)])
            {
                let t = Tokens::new(dark, None);
                let made = drawing(scene, &t, size(px(400.), px(250.)));
                assert_eq!(made.device, (480, 300));
                let Some(svg) = made.svg() else {
                    assert!(matches!(scene, style::Scene::None | style::Scene::Own));
                    continue;
                };
                assert!(!svg.contains('@'), "{scene:?} has a name left");
                let picture = rasterized(&svg, made.device, &cx.svg_renderer()).expect("it draws");
                let pixels = picture.as_bytes(0).expect("one frame").as_chunks::<4>().0;
                // Dots of light are few and small; all else leaves text readable.
                let unreadable = pixels.iter().filter(|[b, g, r, a]| {
                    let there = made.ground.toward(Color([*r, *g, *b]), f64::from(*a) / 255.);
                    made.text.contrast(there) < READS - 0.1
                });
                let share = nearest_f32(unreadable.count()) / nearest_f32(pixels.len());
                assert!(share < 0.01, "{scene:?} dark={dark}: {share} is too plain for text");
                assert!(pixels.iter().any(|pixel| pixel[3] > 0), "{scene:?} draws something");
            }
        });
    }

    #[test]
    fn a_scene_covers_the_window_from_its_foot_up() {
        let near = |a: Size<Pixels>, wide: f32, high: f32| {
            assert!(
                (a.width - px(wide)).abs() < px(0.01) && (a.height - px(high)).abs() < px(0.01),
                "{a:?}"
            );
        };
        let cover = |wide: f32, high: f32| cover((WIDE, HIGH), size(px(wide), px(high)));
        near(cover(1600., 1000.), 1600., 1000.);
        near(cover(1600., 500.), 1600., 1000.);
        near(cover(500., 1000.), 1600., 1000.);
    }

    #[test]
    fn a_window_a_little_larger_has_the_picture_it_had() {
        let t = Tokens::dark();
        let of = |wide: f32| drawing(style::Scene::Peaks, &t, size(px(wide), px(700.)));
        assert_eq!(of(1300.), of(1400.));
        assert_ne!(of(1400.), of(1500.));
        assert!(of(1400.).is_as(of(1500.)));
        assert!(!of(1400.).is_as(drawing(style::Scene::Sea, &t, size(px(1400.), px(700.)))));
        assert_eq!(of(9000.).device.0, WIDEST);
    }

    #[gpui_kit::test]
    fn a_poster_has_the_drawing_for_a_head_or_the_scene_of_the_theme_that_is_worn(cx: &mut gpui_kit::TestAppContext) {
        let _guard = crate::testing::lock();
        cx.update(crate::testing::init);
        cx.update(|cx| {
            let has_poster = |style: style::Style, cx: &mut App| {
                let settings = glint_model::store::Settings {
                    style,
                    ..Default::default()
                };
                let outfit = theme::Outfit::new(&settings, true, cx);
                outfit.wear(cx, |cx| {
                    let (t, words) = (theme::tokens(cx).clone(), Bounds::new(point(0., 0.), size(0.6, 0.3)));
                    poster(Part::Fullest, words, &t, theme::second(cx), Corners::default(), cx).is_some()
                })
            };
            assert!(!has_poster(style::Style::default(), cx));
            let scene = Backcloth {
                scene: style::Scene::Sea,
                ..Backcloth::default()
            };
            let with_scene = style::Style {
                scene,
                ..Default::default()
            };
            assert!(has_poster(with_scene, cx));
            let svg = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 9 9\"><path fill=\"#2040ff\" d=\"M0 0h9v9H0z\"/></svg>";
            let drawing = style::Drawing::read(svg).expect("it reads");
            let with_drawing = style::Style {
                drawings: Drawings::default().with(Drawings::HEAD, Some(drawing)),
                ..Default::default()
            };
            assert!(has_poster(with_drawing, cx));
        });
    }

    #[gpui_kit::test]
    fn what_is_behind_a_head_is_as_high_as_it_and_ends_where_it_ends(cx: &mut gpui_kit::TestAppContext) {
        let _guard = crate::testing::lock();
        cx.update(crate::testing::init);
        cx.update(|cx| {
            // A red end on a blue strip that is ten times as wide as it is high.
            let svg = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 1000 100\"><path fill=\"#2040ff\" d=\"M0 0h1000v100H0z\"/><path fill=\"#ff2020\" d=\"M900 0h100v100H900z\"/></svg>";
            let file = style::Drawing::read(svg).expect("it reads");
            let t = Tokens::dark();
            let made = |wide: f32, words: Words, over: bool| {
                let drawing = Drawing {
                    over,
                    ..Drawing::new(style::Scene::Own, &t, Color::WHITE)
                };
                let drawing = drawing.with(&file, words, cx).at_the_end(size(px(wide), px(50.)), 1.);
                let picture = drawing.draw(Some(&file), &cx.svg_renderer()).expect("it draws");
                (drawing, picture.as_bytes(0).expect("one frame").as_chunks::<4>().0.to_vec())
            };
            // Where there is less room than it is wide, its start is left out.
            let (narrow, pixels) = made(310., Words::AtLeft(600), false);
            assert_eq!((narrow.device, narrow.own.map(|own| own.shown)), ((320, 50), Some(640)));
            let row = &pixels[320 * 25..320 * 26];
            assert!(row[319][2] > 240 && row[319][0] < 60, "the end is red as it was drawn: {:?}", row[319]);
            assert!(row[265][0] > 240, "and blue before it: {:?}", row[265]);
            assert!(row[4][0] < 235, "but fainter under the words: {:?}", row[4]);
            // Set over, all of that is at the other side.
            let (_, pixels) = made(310., Words::AtLeft(600), true);
            assert!(pixels[320 * 25][2] > 240);
            // Where there is more, it is whole and at the end.
            let (wide, pixels) = made(800., Words::AtLeft(600), false);
            assert_eq!((wide.device, wide.own.map(|own| own.whole)), ((500, 50), Some(800)));
            assert!(pixels[499][2] > 240 && pixels[2][0] < 235);
            assert!(narrow.is_as(wide));
            // A shorter name is the same picture, which is as it was drawn from nearer on.
            let (short, pixels) = made(800., Words::AtLeft(400), false);
            assert!(short.is_as(narrow));
            assert!(pixels[130][0] > 240, "blue after the words: {:?}", pixels[130]);
            // On a poster that grows its name covers less of it, but isn't at another side.
            let poster = |wide: f32, across: u16, right: bool| {
                let words = Words::InCorner {
                    right,
                    across,
                    from: 0,
                    down: 300,
                };
                made(wide, words, false).0
            };
            assert!(poster(310., 600, false).is_as(poster(390., 480, false)));
            assert!(!poster(310., 600, false).is_as(poster(310., 600, true)));
        });
    }

    #[gpui_kit::test]
    fn a_poster_is_of_the_part_with_the_most_in_it_and_has_nothing_of_what_is_beyond(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        let _guard = crate::testing::lock();
        cx.update(crate::testing::init);
        cx.update(|cx| {
            // A red wall with windows before the end of a blue strip, whose very end is green.
            let pane = |nth: u16| format!("<path fill=\"#fff\" d=\"M{} 20h6v60h-6z\"/>", 804 + nth * 14);
            let windows = [0, 1, 2, 3, 4, 5].map(pane).concat();
            let svg = |wide: u16| {
                format!(
                    "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"{} 0 {wide} 100\"><path fill=\"#2040ff\" d=\"M0 0h1000v100H0z\"/><path fill=\"#ff2020\" d=\"M800 0h80v100h-80z\"/>{windows}<path fill=\"#20ff20\" d=\"M980 0h20v100h-20z\"/></svg>",
                    1000 - wide
                )
            };
            let t = Tokens::dark();
            // It is in the middle, or where the drawing begins, if there is nothing before that.
            for (nth, wide, begins) in [(1, 1000, 8), (2, 200, 0)] {
                let file = style::Drawing::read(&svg(wide)).expect("it reads");
                for over in [false, true] {
                    let drawing = Drawing {
                        over,
                        ..Drawing::new(style::Scene::Own, &t, Color::WHITE)
                    };
                    let drawing = drawing
                        .with(&file, Words::AtLeft(0), cx)
                        .at_its_fullest([None, Some(nth)])
                        .at_the_end(size(px(80.), px(100.)), 1.);
                    let across = usize::from(drawing.device.0);
                    assert_eq!(drawing.device, (96, 100));
                    let picture = drawing.draw(Some(&file), &cx.svg_renderer()).expect("it draws");
                    let row = &picture.as_bytes(0).expect("one frame").as_chunks::<4>().0[..across];
                    assert_eq!(picture.size(0).width.0, 96);
                    let is_wall = |at: usize| {
                        let [b, _, r, _] = row[if over { across - 1 - at } else { at }];
                        r > 200 && b < 90
                    };
                    let walls = [begins + 12, begins + 75, begins + 85].map(is_wall);
                    assert_eq!(walls, [true, true, false], "over={over}, of {wide}");
                    assert!(row.iter().all(|[_, g, r, _]| *g < 200 || *r > 200), "the end isn't there");
                }
            }
        });
    }

    /// What was behind a mask in a part with an edge ended in the middle of a head that showed a quarter of the drawing.
    #[gpui_kit::test]
    fn the_end_of_a_long_drawing_is_whole_however_little_of_it_is_shown(cx: &mut gpui_kit::TestAppContext) {
        let _guard = crate::testing::lock();
        cx.update(crate::testing::init);
        cx.update(|cx| {
            // Red over blue in an edge, in another, in a third, and all of that longer than the drawing. Its end is green.
            let all = "d=\"M-700 0h7400v100H-700z\"";
            let within = |inner: &str| format!("<g clip-path=\"url(#e)\">{inner}</g>");
            let red = within(&within(&within(&format!("<path fill=\"#ff2020\" {all}/>"))));
            let svg = format!(
                "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 6000 100\"><clipPath id=\"e\"><path {all}/></clipPath>\
                 <path fill=\"#2040ff\" {all}/>{red}<path fill=\"#20ff20\" d=\"M5900 0h100v100H5900z\"/></svg>"
            );
            let file = style::Drawing::read(&svg).expect("it reads");
            let t = Tokens::dark();
            for wide in [320., 1280., 6000.] {
                let drawing = Drawing::new(style::Scene::Own, &t, Color::WHITE)
                    .with(&file, Words::AtLeft(0), cx)
                    .at_the_end(size(px(wide), px(50.)), 1.);
                let across = usize::from(drawing.device.0);
                let picture = drawing.draw(Some(&file), &cx.svg_renderer()).expect("it draws");
                let row = &picture.as_bytes(0).expect("one frame").as_chunks::<4>().0[..across];
                let blue = row.iter().position(|[b, _, r, _]| b > r);
                assert_eq!(blue, None, "in a head {wide} wide");
                let green = row.iter().position(|[_, g, r, _]| g > r).expect("its end is there");
                assert!(across - green < 104, "{green} of {across}");
            }
        });
    }
}
