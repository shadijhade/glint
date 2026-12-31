//! The colors on screen, and their way to others. When the theme turns from dark to light, or takes another accent or
//! another material, the colors go there over a moment, all of them together, instead of the whole window changing
//! between two frames. On the way everything is drawn as at any other time, in the colors of that moment: no view
//! knows of it.

use super::ground::{Ground, Rich};
use super::palette::Dress;
use super::region::Region;
use super::{Tokens, motion};
use glint_model::wallpaper::Percent;
use gpui_kit::{App, Global, Hsla, Rgba, Task, Window, ease_in_out, hsla};
use std::time::Instant;

/// All the colors the windows are drawn in.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Colors {
    pub(super) dress: Dress,
    /// What the window itself is filled with, under everything ([`super::window_ground`]).
    pub(super) fill: Ground,
    /// What the kit's own bars are filled with: the chrome color, or nothing while something shows through the chrome.
    pub(super) bars: Hsla,
    /// What a dialog dims the window with: enough to set the dialog off, not so much the files vanish.
    pub(super) dim: Hsla,
}

/// The colors on screen, and where they are going.
pub(super) struct Shown {
    colors: Colors,
    turn: Option<Turn>,
    /// Has them there in time when no window has a frame. The one before stops when others are to be shown.
    _in_time: Task<()>,
}

impl Global for Shown {}

impl Shown {
    /// `colors`, which go nowhere.
    pub(super) fn still(colors: Colors) -> Self {
        Self {
            colors,
            turn: None,
            _in_time: Task::ready(()),
        }
    }
}

struct Turn {
    from: Colors,
    to: Colors,
    since: Instant,
    /// How far they are, 0 to 1.
    come: f32,
}

/// The colors on screen.
pub(super) fn shown(cx: &App) -> &Colors {
    &cx.global::<Shown>().colors
}

/// The colors on screen once they are where they are going.
pub(super) fn coming(cx: &App) -> &Colors {
    let shown = cx.global::<Shown>();
    shown.turn.as_ref().map_or(&shown.colors, |turn| &turn.to)
}

/// While the colors are on their way: the ones they come from, the ones they go to, and how far they are, 0 to 1.
pub(super) fn turning(cx: &App) -> Option<(&Colors, &Colors, f32)> {
    let turn = cx.global::<Shown>().turn.as_ref()?;
    Some((&turn.from, &turn.to, turn.come))
}

/// Shows `to` from here on: at once, or `gently`, over a moment, where a window is open and more changes than how much
/// of a picture is covered. The caller dresses the kit in what is shown now ([`super::dress`]).
pub(super) fn show(to: Colors, gently: bool, cx: &mut App) {
    let gently = gently && !cx.reduce_motion() && !cx.windows().is_empty();
    let from = cx.try_global::<Shown>().map(|shown| &shown.colors);
    let Some(from) = from.filter(|from| gently && from.differs(&to)).cloned() else {
        cx.set_global(Shown::still(to));
        return;
    };
    let since = cx.background_executor().now();
    // The windows' frames take them there, and a hidden window has none.
    let in_time = cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(motion::SLOW).await;
            if cx.update(step) {
                break;
            }
        }
    });
    cx.set_global(Shown {
        colors: from.clone(),
        turn: Some(Turn {
            from,
            to,
            since,
            come: 0.,
        }),
        _in_time: in_time,
    });
    // The window this is done in, if any, can be reached only after it.
    cx.defer(move |cx| {
        for window in cx.windows() {
            window.update(cx, |_, window, _| step_with(window, since)).ok();
        }
    });
}

/// Takes the colors on at every frame of `window`, until the turn that began at `since` is over. A timer would not
/// keep step with the screen: on Windows one comes every 15 to 16 ms, however short it is.
fn step_with(window: &Window, since: Instant) {
    window.on_next_frame(move |window, cx| {
        let turn = cx.global::<Shown>().turn.as_ref();
        if turn.is_some_and(|turn| turn.since == since) && !step(cx) {
            step_with(window, since);
        }
    });
}

/// Takes the colors on to where they are by now, and says whether they are there.
fn step(cx: &mut App) -> bool {
    let now = cx.background_executor().now();
    let shown = cx.global_mut::<Shown>();
    let Some(turn) = &mut shown.turn else {
        return true;
    };
    let over = motion::SLOW.mul_f32(motion::slowed());
    let t = now.saturating_duration_since(turn.since).as_secs_f32() / over.as_secs_f32();
    turn.come = ease_in_out(t.min(1.));
    let colors = if t < 1. {
        turn.from.between(&turn.to, turn.come)
    } else {
        turn.to.clone()
    };
    if t >= 1. {
        shown.turn = None;
    }
    let turned = colors.dress.sheet.dark != shown.colors.dress.sheet.dark;
    shown.colors = colors.clone();
    if turned {
        super::dress(cx);
    } else {
        super::wear(cx, &colors, |_| ());
    }
    t >= 1.
}

impl Colors {
    /// `dress` and what goes with it. Behind the window can be a `picture`, or a material of Windows', of which `desktop` is
    /// seen through the window's color.
    pub(super) fn new(dress: Dress, desktop: Option<Percent>, picture: bool) -> Self {
        let window = dress.window;
        let is_covered = desktop.is_none() && !picture;
        Self {
            fill: desktop.map_or(window, |desktop| window.opacity(1. - desktop.share())),
            bars: dress.sheet.chrome.opacity(if is_covered { 1. } else { 0. }),
            dim: hsla(240. / 360., 0.2, 0.03, if dress.sheet.dark { 0.55 } else { 0.28 }),
            dress,
        }
    }

    /// Whether `to` are other colors, and not the same ones covering more or less of a picture or of Windows' material, which
    /// follows the hand that sets it.
    fn differs(&self, to: &Self) -> bool {
        let of = |colors: &Self| {
            let t = &colors.dress.sheet;
            let grounds = (t.background, t.popover, t.foreground, t.folder);
            let fill = colors.fill.map(|color| Hsla { a: 1., ..color });
            (t.dark, t.primary, fill, colors.fill.pictured(), colors.bars, grounds)
        };
        of(self) != of(to) || self.dress.parts != to.dress.parts
    }

    /// The ones at `t` (0 to 1) of the way to `to`.
    fn between(&self, to: &Self, t: f32) -> Self {
        let parts = Region::OWN.map(|region| {
            // A part that has its own colors at one end only comes out of those under it, or goes to them.
            let has_own = self.dress.has(region) || to.dress.has(region);
            has_own.then(|| tokens_between(self.dress.of(region), to.dress.of(region), t))
        });
        Self {
            dress: Dress {
                sheet: tokens_between(&self.dress.sheet, &to.dress.sheet, t),
                parts,
                window: grounds_between(self.dress.window, to.dress.window, t),
            },
            fill: grounds_between(self.fill, to.fill, t),
            bars: between(self.bars, to.bars, t),
            dim: between(self.dim, to.dim, t),
        }
    }
}

/// The tokens at `t` (0 to 1) of the way from `from` to `to`. What there is only one of for the dark and one for the light, a
/// picture say, changes half way.
fn tokens_between(from: &Tokens, to: &Tokens, t: f32) -> Tokens {
    macro_rules! tokens {
        ($($name:ident)+) => {
            Tokens {
                dark: if t < 0.5 { from.dark } else { to.dark },
                darkness: from.darkness + (to.darkness - from.darkness) * t,
                ground: grounds_between(from.ground, to.ground, t),
                drive_bar: chosen_between(from.drive_bar, to.drive_bar, t),
                code: if t < 0.5 { from.code.clone() } else { to.code.clone() },
                $($name: between(from.$name, to.$name, t),)+
            }
        };
    }
    tokens! {
        background foreground chrome sheet glass current card raised popover popover_foreground primary
        primary_foreground muted muted_foreground accent pressed selected selected_hover selected_inactive
        stroke glint_from glint_to destructive destructive_foreground border input ring field field_focus
        success warning folder folder_fill tk_keyword tk_string tk_number tk_function tk_tag tk_attr
        tk_key
    }
}

/// The fill at `t` (0 to 1) of the way from `a` to `b`. One color has no way it goes, and takes the other's.
fn grounds_between(a: Ground, b: Ground, t: f32) -> Ground {
    let angle = match (a.is_plain(), b.is_plain()) {
        (true, _) => b.angle,
        (_, true) => a.angle,
        _ if t < 0.5 => a.angle,
        _ => b.angle,
    };
    Ground {
        from: between(a.from, b.from, t),
        to: between(a.to, b.to, t),
        angle,
        rich: Rich::between(a.rich, b.rich, t),
    }
}

/// A color that a theme can be without, at `t` (0 to 1) of the way from `a` to `b`. One that only one of them has comes or
/// goes half way, as what is drawn in its place depends on where it is.
fn chosen_between(a: Option<Hsla>, b: Option<Hsla>, t: f32) -> Option<Hsla> {
    match (a, b) {
        (Some(a), Some(b)) => Some(between(a, b, t)),
        _ if t < 0.5 => a,
        _ => b,
    }
}

/// The color at `t` (0 to 1) of the way from `a` to `b`, in as much of each as it is opaque: on its way to a color,
/// nothing is that color all along.
fn between(a: Hsla, b: Hsla, t: f32) -> Hsla {
    let (from, to) = (Rgba::from(a), Rgba::from(b));
    let (of_a, of_b) = (from.a * (1. - t), to.a * t);
    let alpha = of_a + of_b;
    if alpha <= 0. {
        return if t < 0.5 { a } else { b };
    }
    let part = |a: f32, b: f32| (a * of_a + b * of_b) / alpha;
    Rgba {
        r: part(from.r, to.r),
        g: part(from.g, to.g),
        b: part(from.b, to.b),
        a: alpha,
    }
    .into()
}

#[cfg(test)]
mod tests {
    use super::super::{
        Accent, Looks, ThemeSetting, WindowsAccent, apply, set_looks, set_windows_accent, settled, tokens, window_fill,
    };
    use super::*;
    use crate::testing;
    use glint_model::store::{Backdrop, Settings};
    use glint_model::style::Glow;
    use gpui_kit::component::Theme;
    use gpui_kit::{Context, IntoElement, Render, TestAppContext, VisualTestContext, div};
    use std::time::Duration;

    struct Empty;

    impl Render for Empty {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
        }
    }

    #[test]
    fn a_window_lets_through_as_much_of_windows_material_as_its_theme_says() {
        let filled = |tokens: Tokens, desktop: Option<Percent>| {
            let colors = Colors::new(Dress::plain(tokens), desktop, false);
            colors.fill.middle()
        };
        for tokens in [Tokens::light(), Tokens::dark()] {
            for (desktop, left) in [(Glow::DESKTOP, 82.), (Percent::new(0), 100.), (Percent::new(100), 0.)] {
                assert_eq!((filled(tokens.clone(), Some(desktop)).a * 100.).round(), left);
            }
            let chrome = tokens.chrome;
            assert_eq!(filled(tokens, None), chrome, "there is no material to see");
        }
    }

    #[test]
    fn how_much_of_windows_material_is_seen_is_no_other_color() {
        let seen = |desktop: Option<u8>| Colors::new(Dress::plain(Tokens::dark()), desktop.map(Percent::new), false);
        assert!(!seen(Some(18)).differs(&seen(Some(80))), "it follows the slider");
        assert!(!seen(Some(80)).differs(&seen(Some(100))));
        assert!(seen(None).differs(&seen(Some(80))), "the material comes in a moment");
    }

    /// The light looks with `change` made to them.
    fn looks(change: impl FnOnce(&mut Looks)) -> Looks {
        let mut looks = Looks {
            theme: ThemeSetting::Light,
            backdrop: Backdrop::Solid,
            ..Looks::from(&Settings::default())
        };
        change(&mut looks);
        looks
    }

    fn put(looks: Looks, cx: &mut App) {
        set_looks(cx, looks);
        apply(cx);
    }

    /// Lets `on` pass without a frame.
    fn pass(on: Duration, cx: &mut VisualTestContext) {
        cx.executor().advance_clock(on);
        cx.run_until_parked();
    }

    /// The lightness of what the window is filled with, in the frame that comes once `on` more has passed.
    fn after(on: Duration, cx: &mut VisualTestContext) -> f32 {
        pass(on, cx);
        cx.update(|window, cx| {
            window.simulate_next_frame(cx);
            window_fill(cx).l
        })
    }

    #[gpui_kit::test]
    fn the_colors_go_to_the_new_ones_over_a_moment_and_end_as_they_are(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        cx.update(testing::init);
        let (mut visual, _) = testing::open_window(cx, |_, cx| gpui_kit::AppContext::new(cx, |_| Empty));
        let (light, dark) = (Tokens::light(), Tokens::dark());
        visual.update(|_, cx| {
            put(looks(|_| {}), cx);
            cx.set_reduce_motion(false);
            put(looks(|looks| looks.theme = ThemeSetting::Dark), cx);
            assert_eq!(tokens(cx), &light, "from the ones on screen");
            assert_eq!(settled(cx), &dark);
        });
        let first = after(motion::SLOW / 4, &mut visual);
        assert!(first < light.chrome.l && first > dark.chrome.l, "{first}");
        visual.update(|_, cx| assert!(!tokens(cx).dark && !Theme::global(cx).mode.is_dark()));
        let second = after(motion::SLOW / 2, &mut visual);
        assert!(second < first && second > dark.chrome.l, "{second}");
        visual.update(|_, cx| assert!(tokens(cx).dark && Theme::global(cx).mode.is_dark()));
        after(motion::SLOW, &mut visual);
        visual.update(|_, cx| {
            assert_eq!((tokens(cx), settled(cx)), (&dark, &dark));
            assert_eq!(
                (window_fill(cx), Theme::global(cx).background),
                (dark.chrome, dark.background)
            );
            assert!(cx.global::<Shown>().turn.is_none());
            // Back again, and on from where they are when the theme is applied once more on the way.
            put(looks(|_| {}), cx);
        });
        let back = after(motion::SLOW / 2, &mut visual);
        visual.update(|_, cx| {
            apply(cx);
            assert!((window_fill(cx).l - back).abs() < 1e-6);
        });
        after(motion::SLOW, &mut visual);
        visual.update(|_, cx| assert_eq!(tokens(cx), &light));
    }

    #[gpui_kit::test]
    fn every_frame_takes_the_colors_on_and_a_window_without_frames_has_them_in_time(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        cx.update(testing::init);
        let (mut visual, _) = testing::open_window(cx, |_, cx| gpui_kit::AppContext::new(cx, |_| Empty));
        let frame = |visual: &mut VisualTestContext| {
            visual.update(|window, cx| (window.simulate_next_frame(cx), tokens(cx).darkness))
        };
        let wear = |visual: &mut VisualTestContext, theme: ThemeSetting| {
            visual.update(|_, cx| put(looks(|looks| looks.theme = theme), cx));
        };
        wear(&mut visual, ThemeSetting::Light);
        visual.update(|_, cx| cx.set_reduce_motion(false));
        frame(&mut visual);
        wear(&mut visual, ThemeSetting::Dark);
        let mut before = 0.;
        for _ in 0..10 {
            pass(motion::SLOW / 12, &mut visual);
            let (asked, darkness) = frame(&mut visual);
            assert_eq!(asked, 1, "a frame asks for the next one");
            assert!(darkness > before && darkness < 1., "{before} and then {darkness}");
            before = darkness;
        }
        // Another turn begins on the way: the frames are asked for by that one alone.
        pass(motion::SLOW / 100, &mut visual);
        wear(&mut visual, ThemeSetting::Light);
        assert_eq!(frame(&mut visual).0, 2);
        assert_eq!(frame(&mut visual).0, 1);
        // No frame comes, and it is over: nothing asks for one any more.
        pass(motion::SLOW, &mut visual);
        visual.update(|_, cx| assert_eq!(tokens(cx), &Tokens::light()));
        assert_eq!(frame(&mut visual), (1, 0.));
        assert_eq!(frame(&mut visual).0, 0);
    }

    #[gpui_kit::test]
    fn what_a_hand_sets_and_what_nobody_sees_is_shown_at_once(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        cx.update(testing::init);
        let dark = || looks(|looks| looks.theme = ThemeSetting::Dark);
        cx.update(|cx| {
            cx.set_reduce_motion(false);
            put(looks(|_| {}), cx);
            put(dark(), cx);
            assert_eq!(tokens(cx), &Tokens::dark(), "no window is open");
            cx.set_reduce_motion(true);
        });
        let (mut visual, _) = testing::open_window(cx, |_, cx| gpui_kit::AppContext::new(cx, |_| Empty));
        visual.update(|_, cx| {
            put(looks(|_| {}), cx);
            assert_eq!(tokens(cx), &Tokens::light(), "motion is reduced");
            // How much of the picture behind the window is covered, while the slider is dragged.
            put(looks(|looks| looks.picture = Some(Percent::new(60))), cx);
            cx.set_reduce_motion(false);
            put(looks(|looks| looks.picture = Some(Percent::new(70))), cx);
            assert!((tokens(cx).sheet.a - 0.7).abs() < 1e-6);
        });
    }

    #[gpui_kit::test]
    fn a_window_opens_in_the_accent_of_windows_and_turns_to_the_next_one(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        cx.update(testing::init);
        let (mut visual, _) = testing::open_window(cx, |_, cx| gpui_kit::AppContext::new(cx, |_| Empty));
        let accent = |of: u8| WindowsAccent {
            accent: [0, of, 200],
            light: [[60, of, 220], [100, of, 240], [150, of, 250]],
            dark: [[0, of, 150], [0, of, 100], [0, of, 60]],
        };
        visual.update(|_, cx| {
            put(looks(|looks| looks.accent = Accent::Windows), cx);
            cx.set_reduce_motion(false);
            set_windows_accent(cx, accent(120));
            let first = Tokens::new(false, Some(&accent(120)));
            assert_eq!(tokens(cx), &first);
            set_windows_accent(cx, accent(60));
            assert_eq!(
                (tokens(cx), settled(cx)),
                (&first, &Tokens::new(false, Some(&accent(60))))
            );
        });
    }

    #[test]
    fn a_color_that_comes_out_of_nothing_is_itself_all_the_way() {
        let (nothing, gray) = (hsla(0., 0., 0., 0.), hsla(0.5, 0.2, 0.9, 1.));
        let half = between(nothing, gray, 0.5);
        assert!(
            (half.l - gray.l).abs() < 1e-3 && (half.a - 0.5).abs() < 1e-6,
            "{half:?}"
        );
        let (black, white) = (hsla(0., 0., 0., 1.), hsla(0., 0., 1., 1.));
        assert!((between(black, white, 0.25).l - 0.25).abs() < 1e-3);
        // One that a theme has none of comes half way.
        let coming = [0.4, 0.6].map(|t| chosen_between(None, Some(white), t));
        assert_eq!(coming, [None, Some(white)]);
        assert_eq!(
            chosen_between(Some(black), Some(white), 0.25),
            Some(between(black, white, 0.25))
        );
    }
}
