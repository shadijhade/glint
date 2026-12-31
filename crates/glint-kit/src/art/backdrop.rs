//! The picture behind a window that is worked out step by step ([`BackdropFx`]), and what is done to the picture of the
//! whole window once it is drawn ([`PostFx`]): the lines of an old screen, the dots of print, grain.
//!
//! Both are work of the graphics card. Where a window is drawn without one, and in a picture of a window, the backdrop
//! is a still picture that is made here once, and nothing is done to the window's picture. Neither is there while
//! Windows has its transparency effects off or a contrast theme on: they are for show.
//!
//! A backdrop is never plainer than what is written on the window allows: however its steps turn out, text on it is read
//! as well as it has to be ([`as_much`]).

use super::{Held, MadeCache, Named, keep, looks, small, stickers, weather};
use crate::theme::{self, Tokens};
use glint_model::num::{saturating_i16, saturating_u16};
use glint_model::style::{
    BackdropFx, BackdropSource, Color, DitherKind, Inputs, PostFx, PrintKind, Role, ShaderProgram, Source,
};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, BackdropInputs, BackdropProgram, Bounds, Corners, DispatchPhase, Hsla, MouseMoveEvent, Pixels,
    PostDither, PostEffects, PostPrint, RenderImage, Window, canvas, div, point,
};
use std::cell::{Cell, RefCell};
use std::hash::{BuildHasher, RandomState};
use std::sync::Arc;
use std::time::Duration;

/// How many dots a still picture of a backdrop has, across and down: nothing in one is sharp.
const DOTS: (u32, u32) = (320, 200);
/// The bytes of those to keep: sixteen of them.
const KEPT: usize = 4 << 20;
/// How many shapes there are between a window and one twice as wide for its height, as a fill of many colors has them.
const STEPS: f32 = 4.;
/// How long it is until a backdrop that moves is drawn again, and one whose grain does.
const PACE: Duration = Duration::from_millis(33);
const GRAIN_PACE: Duration = Duration::from_millis(66);
/// How well text has to read on a backdrop, and text that stands back (WCAG's contrast).
const READS: f64 = 4.5;
const READS_QUIETLY: f64 = 3.;
/// How far apart the dots of print are, in pixels: at their finest and at their coarsest. Words are read through both.
const CELLS: (f32, f32) = (2., 4.5);
/// How far one ink lies beside the other where a print is out of register, in pixels.
const BESIDE: f32 = 1.5;
/// How many programs are kept as the graphics card runs them: the window's, and those of the samples that a backdrop is
/// made with ([`backdrop_sample`]).
const PROGRAMS: usize = 48;

thread_local! {
    static STILLS: RefCell<MadeCache<Still>> = RefCell::new(MadeCache::within(KEPT));
    /// The programs of the backdrops that were drawn last, as the graphics card runs them. `None` for one it can't run.
    static RUN: RefCell<Vec<(ShaderProgram, Option<Arc<BackdropProgram>>)>> = const { RefCell::new(Vec::new()) };
    /// Whether windows are drawn without a graphics card, once one was asked.
    static BY_HAND: Cell<Option<bool>> = const { Cell::new(None) };
    /// What tells one program from another in [`Still`].
    static NAMES: RandomState = RandomState::new();
}

/// Starts a frame for the still pictures, as [`super::take_evicted`] does for the others.
pub(super) fn begin_frame(back: Option<u64>, evicted: &mut Vec<Arc<RenderImage>>) {
    STILLS.with(|stills| stills.borrow_mut().begin_frame(back, evicted));
}

/// A backdrop as it stands still over something of one shape.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Still {
    /// Which program it is: what its steps hash to.
    program: u64,
    colors: [Color; 5],
    /// How many times as large as they are written its shapes are, in hundredths.
    zoom: u16,
    /// How wide it is for its height, in [`STEPS`] from a square.
    shape: i16,
}

impl Named for Still {
    fn bytes(self) -> usize {
        // The picture's sides are small constants.
        (DOTS.0 * DOTS.1 * 4) as usize
    }
}

impl Still {
    /// `fx` in `colors` over something `wide` and `high`.
    fn of(fx: &BackdropFx, colors: [Color; 5], wide: f32, high: f32) -> Self {
        let shape = if wide > 0. && high > 0. {
            saturating_i16(((wide / high).log2() * STEPS).round().clamp(-24., 24.))
        } else {
            0
        };
        Self {
            program: NAMES.with(|names| names.hash_one(fx.program())),
            colors,
            zoom: saturating_u16((fx.zoom() * 100.).round()),
            shape,
        }
    }

    /// Its picture, made of the steps of `fx`. None where it can't be made, which is never.
    fn picture(self, fx: &BackdropFx) -> Option<Arc<RenderImage>> {
        match STILLS.with(|stills| stills.borrow_mut().get(self)) {
            Held::Picture(kept) => return Some(kept),
            Held::Undrawable => return None,
            Held::Nothing => {}
        }
        let aspect = 2_f32.powf(f32::from(self.shape) / STEPS);
        let with = Inputs {
            zoom: f32::from(self.zoom) / 100.,
            ..Inputs::still(aspect, self.colors.map(Inputs::parts))
        };
        let (wide, high) = DOTS;
        let dots = fx.program().picture(wide, high, &with);
        let made = image::RgbaImage::from_raw(wide, high, dots)
            .map(|dots| Arc::new(RenderImage::new(vec![image::Frame::new(dots)])));
        keep(&STILLS, self, made.clone());
        made
    }
}

/// The steps of `program` as the graphics card runs them. `None` where it can't.
fn run(program: &ShaderProgram) -> Option<Arc<BackdropProgram>> {
    RUN.with_borrow_mut(|all| {
        if let Some((_, known)) = all.iter().find(|(other, _)| other == program) {
            return known.clone();
        }
        let packed = program.packed();
        let made = BackdropProgram::new(&packed.steps, &packed.numbers);
        if all.len() >= PROGRAMS {
            all.remove(0);
        }
        all.push((program.clone(), made.clone()));
        made
    })
}

/// Whether `window` is drawn without a graphics card: asked once, of the first window that is drawn.
fn by_hand(window: &Window) -> bool {
    BY_HAND.get().unwrap_or_else(|| {
        let by_hand = window.gpu_specs().is_some_and(|card| card.is_software_emulated);
        BY_HAND.set(Some(by_hand));
        by_hand
    })
}

/// The window's color, its accent, its second color, its light and its folders, as a backdrop names them.
fn colors(cx: &App) -> [Color; 5] {
    let inks = looks::inks(cx);
    let (light, _) = theme::glow_colors(cx);
    [
        inks.of(Role::Window),
        inks.of(Role::Accent),
        inks.of(Role::Second),
        light,
        inks.of(Role::Folder),
    ]
}

/// The color that `source` is in the window's look. `None` where it is no color.
#[must_use]
pub fn backdrop_color(source: Source, cx: &App) -> Option<Color> {
    let [window, accent, second, glow, folder] = colors(cx);
    Some(match source {
        Source::Window => window,
        Source::Accent => accent,
        Source::Second => second,
        Source::Glow => glow,
        Source::Folder => folder,
        Source::Color(own) => own,
        _ => return None,
    })
}

/// How much of a backdrop there can be over the window, of `most`, for what is written there to be read whatever its
/// steps make of it: at its worst it is the color that text has least of.
fn as_much(t: &Tokens, most: f64) -> f64 {
    let ground = theme::as_color(t.chrome);
    let worst = if ground.is_dark() { Color::WHITE } else { Color::BLACK };
    let least = [(t.foreground, READS), (t.muted_foreground, READS_QUIETLY)]
        .map(|(text, reads)| ground.most_light(worst, theme::as_color(text), reads, most));
    least[0].min(least[1]).min(most)
}

/// Whether the theme's backdrop goes with the files, so that it is drawn again where those are scrolled.
pub(super) fn goes_with_files(cx: &App) -> bool {
    let reads = |fx: &BackdropFx| fx.program().reads(Source::Scroll);
    theme::backdrop_fx(cx).is_some_and(reads) && theme::glass::effects_are_on() && !cx.reduce_motion()
}

/// The backdrop of the theme over all of the box this is put in, whose corners are `round`, on the window's color and
/// under everything else. `None` where the theme has none, and while such things are not shown.
#[must_use]
pub fn backdrop(round: Corners<Pixels>, cx: &App) -> Option<AnyElement> {
    let fx = looks::backdrop(cx)?;
    if !theme::glass::effects_are_on() {
        return None;
    }
    let much = as_much(theme::settled(cx), f64::from(fx.strength.share()));
    if much <= 0. {
        return None;
    }
    #[expect(clippy::cast_possible_truncation, reason = "a share of 0 to 1")]
    let layer = div().absolute().inset_0().opacity(much as f32);
    Some(layer.child(painted(fx, round, true, cx)).into_any_element())
}

/// What `program` makes in the window's colors, over all of the box this is put in, whose corners are `round`: a small
/// picture of what a backdrop is or can be, all of it and not as plain as one is behind text. It moves as the window's
/// own does, and its shapes are as large.
#[must_use]
pub fn backdrop_sample(program: &ShaderProgram, round: Corners<Pixels>, cx: &App) -> AnyElement {
    let what = BackdropSource::Custom(program.clone());
    let fx = match looks::backdrop(cx) {
        Some(worn) => BackdropFx { what, ..worn },
        None => BackdropFx::new(what),
    };
    painted(fx, round, theme::glass::effects_are_on(), cx)
}

/// `fx` over all of the box this is put in, whose corners are `round`. It `can_move` where that is wanted.
fn painted(fx: BackdropFx, round: Corners<Pixels>, can_move: bool, cx: &App) -> AnyElement {
    let colors = colors(cx);
    // A picture of a window is a still one, and so is one where nothing is to move.
    let still = small::clock().is_some();
    let moves = !still && can_move && fx.moves() && !cx.reduce_motion();
    let (with_time, with_pointer) = (
        moves && fx.program().reads(Source::Time),
        moves && fx.program().reads(Source::Pointer),
    );
    let with_files = moves && fx.program().reads(Source::Scroll);
    let program = if still { None } else { run(fx.program()) };
    let paint = move |bounds: Bounds<Pixels>, (): (), window: &mut Window, cx: &mut App| {
        let (wide, high) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
        if !(wide > 0. && high > 0.) {
            return;
        }
        let Some(program) = program.as_ref().filter(|_| !by_hand(window)) else {
            let Some(picture) = Still::of(&fx, colors, wide, high).picture(&fx) else {
                return;
            };
            if let Err(e) = window.paint_image(bounds, bounds, round, picture, 0, false) {
                glint_core::crash::note(format_args!("can't draw a backdrop: {e:#}"));
            }
            return;
        };
        let time = if with_time {
            weather::goes_on(PACE, window, cx) * fx.pace()
        } else {
            0.
        };
        let scroll = if with_files {
            let (across, down) = stickers::scrolled(window);
            point(across / high, down / high)
        } else {
            point(0., 0.)
        };
        let pointer = if with_pointer {
            let at = window.mouse_position() - bounds.origin;
            window.on_mouse_event(|_: &MouseMoveEvent, phase, window, _| {
                if phase == DispatchPhase::Bubble {
                    window.refresh();
                }
            });
            point(
                (f32::from(at.x) / wide).clamp(0., 1.),
                (f32::from(at.y) / high).clamp(0., 1.),
            )
        } else {
            point(0.5, 0.5)
        };
        let inputs = BackdropInputs {
            zoom: fx.zoom(),
            time,
            scroll,
            pointer,
            colors: colors.map(Inputs::parts),
            opacity: 1.,
        };
        window.paint_backdrop(bounds, program, inputs);
    };
    canvas(|_, _, _| (), paint).size_full().into_any_element()
}

/// The red, green and blue of `color`, each 0 to 1, and all of it.
fn parts(color: Hsla) -> [f32; 4] {
    let [red, green, blue] = Inputs::parts(theme::as_color(color));
    [red, green, blue, 1.]
}

/// What `post` has done to a window with the colors `t`, without the time and the screen it is done on.
fn effects_of(post: &PostFx, t: &Tokens, ink: impl Fn(glint_model::style::Ink) -> Hsla) -> PostEffects {
    let mut effects = PostEffects::default();
    if let Some(crt) = post.crt {
        effects.scanlines = crt.scanlines.share();
        effects.mask = crt.mask.share();
        effects.curvature = crt.curvature.share();
        effects.glow = crt.bloom.share();
    }
    if let Some(print) = post.print {
        effects.print = match print.kind {
            PrintKind::Halftone => PostPrint::Halftone,
            PrintKind::Risograph => PostPrint::TwoInks,
        };
        effects.print_angle = f32::from(print.angle).to_radians();
        // The more of them there are, the nearer they are.
        effects.print_cell = CELLS.1 - (CELLS.1 - CELLS.0) * print.frequency.share();
        effects.print_offset = if print.offset { BESIDE } else { 0. };
        effects.print_paper = parts(t.chrome);
        effects.print_dark_ink = parts(t.foreground);
        effects.print_color_ink = parts(t.primary);
    }
    if let Some(dither) = post.dither {
        effects.dither = match dither.kind {
            DitherKind::Bayer4 => PostDither::Bayer4,
            DitherKind::Bayer8 => PostDither::Bayer8,
            DitherKind::BlueNoise => PostDither::Noise,
        };
        effects.dither_levels = u32::from(dither.levels.max(2));
    }
    if let Some(bloom) = post.bloom {
        effects.bloom = bloom.strength.share();
        effects.bloom_threshold = bloom.threshold.share();
    }
    if let Some(grain) = post.grain {
        effects.grain = grain.strength.share();
        // The grain of film is light in the dark and dark in the light, where a theme doesn't say.
        effects.grain_tint = parts(grain.tint.map_or(t.foreground, &ink));
    }
    if let Some(vignette) = post.vignette {
        effects.vignette = vignette.strength.share();
        effects.vignette_tint = parts(vignette.tint.map_or_else(gpui_kit::black, &ink));
    }
    effects
}

/// Has done to the picture of the whole window what the theme says, once all of it is drawn. It is put into a window
/// once, anywhere. `None` where nothing is done: in a theme that says nothing, and while such things are not shown.
#[must_use]
pub fn post_effects(cx: &App) -> Option<AnyElement> {
    let post = theme::post_fx(cx);
    if post.is_none() || !theme::glass::effects_are_on() || small::clock().is_some() {
        return None;
    }
    let effects = effects_of(post, theme::tokens(cx), |ink| theme::ink(ink, cx));
    // Grain is another with each moment, while things move at all.
    let grainy = effects.grain > 0.;
    let paint = move |_: Bounds<Pixels>, (): (), window: &mut Window, cx: &mut App| {
        if by_hand(window) {
            return;
        }
        let time = if grainy {
            weather::goes_on(GRAIN_PACE, window, cx)
        } else {
            0.
        };
        window.paint_post_effects(PostEffects {
            time,
            unit: window.scale_factor(),
            ..effects
        });
    };
    Some(canvas(|_, _, _| (), paint).absolute().size_0().into_any_element())
}

#[cfg(test)]
mod tests {
    use super::*;
    use glint_model::style::{BackdropPreset, Bloom, Crt, Dither, Print, Wash};
    use glint_model::wallpaper::Percent;

    fn preset(preset: BackdropPreset) -> BackdropFx {
        BackdropFx::new(BackdropSource::Preset(preset))
    }

    #[test]
    fn every_backdrop_of_glints_runs_on_the_graphics_card_and_stands_still_as_a_picture() {
        let colors = [
            Color::BLACK,
            Color::WHITE,
            Color([200, 40, 90]),
            Color([255, 200, 80]),
            Color([90, 140, 255]),
        ];
        for &which in BackdropPreset::ALL {
            let fx = preset(which);
            assert!(run(fx.program()).is_some(), "{which:?}");
            let still = Still::of(&fx, colors, 1200., 800.);
            let picture = still.picture(&fx).expect("it is made");
            assert_eq!(picture.size(0).width.0, 320);
            let again = Still::of(&fx, colors, 1210., 800.).picture(&fx).expect("it is kept");
            assert!(Arc::ptr_eq(&picture, &again), "{which:?}: one picture for a shape");
            let other = Still::of(&fx, colors, 800., 1200.);
            assert_ne!(still, other, "another for another shape");
        }
        // The same steps are one program, however often they are asked for.
        let (first, second) = (preset(BackdropPreset::ALL[0]), preset(BackdropPreset::ALL[0]));
        let both = (run(first.program()), run(second.program()));
        assert!(matches!(both, (Some(one), Some(other)) if Arc::ptr_eq(&one, &other)));
    }

    #[test]
    fn text_is_read_on_a_backdrop_whatever_its_steps_make_of_it() {
        for t in [Tokens::light(), Tokens::dark()] {
            let much = as_much(&t, 1.);
            assert!(much > 0.05 && much < 1., "{much} at {} dark", t.darkness);
            assert!(as_much(&t, 0.1) <= 0.1, "never more than was asked for");
            let ground = theme::as_color(t.chrome);
            for worst in [Color::WHITE, Color::BLACK] {
                let under = ground.toward(worst, much);
                let reads = theme::as_color(t.foreground).contrast(under);
                let quietly = theme::as_color(t.muted_foreground).contrast(under);
                assert!(
                    reads >= READS && quietly >= READS_QUIETLY,
                    "{reads:.1} and {quietly:.1}"
                );
            }
        }
    }

    #[test]
    fn what_is_done_to_the_windows_picture_is_what_the_theme_says_and_no_more() {
        let t = Tokens::dark();
        let ink = |_| gpui_kit::red();
        assert!(effects_of(&PostFx::default(), &t, ink).is_none());
        let half = Percent::new(50);
        let all = PostFx {
            crt: Some(Crt {
                scanlines: half,
                ..Crt::default()
            }),
            print: Some(Print {
                frequency: Percent::ALL,
                offset: true,
                ..Print::default()
            }),
            dither: Some(Dither {
                levels: 1,
                ..Dither::default()
            }),
            bloom: Some(Bloom::default()),
            grain: Some(Wash {
                strength: half,
                tint: None,
            }),
            vignette: Some(Wash {
                strength: half,
                tint: None,
            }),
        };
        let effects = effects_of(&all, &t, ink);
        assert!(!effects.is_none());
        assert!((effects.scanlines - 0.5).abs() < 1e-6 && (effects.grain - 0.5).abs() < 1e-6);
        assert!((effects.print_cell - CELLS.0).abs() < 1e-6, "as fine as print is");
        assert!((effects.print_offset - BESIDE).abs() < 1e-6);
        assert_eq!(effects.dither_levels, 2, "two shades at the least");
        assert_eq!(effects.grain_tint, parts(t.foreground));
        assert_eq!(effects.vignette_tint, [0., 0., 0., 1.]);
        assert_eq!(effects.print_paper, parts(t.chrome));
    }
}
