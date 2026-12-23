//! Pictures of what can be chosen, each as the theme has it now with that one thing in it.

use crate::kit::prelude::*;
use crate::theme::{self, Region};
use crate::{art, state};
use glint_model::file_types::kind_of_name;
use glint_model::style::{
    Backcloth, Corners as Round, Icons, Pattern, Scene, SheetShape, Style, Texture, Tones, Weather,
};
use glint_model::wallpaper::Percent;

/// What the options of a choice are pictures of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Sample {
    /// Corners, each a corner alone: small, with its name in its tooltip.
    Corners,
    /// Corners again, with the first option to be like the rest.
    CornersOrRest,
    /// The scenes.
    Scene,
    /// The patterns.
    Pattern,
    /// The kinds of weather, each a sign.
    Weather,
    /// What the files lie on.
    Sheet,
    /// How icons are drawn.
    Icons,
    /// The colors icons have.
    Tones,
}

impl Sample {
    /// How large a picture of it is, in units of [`space`].
    pub(super) const fn room(self) -> (f32, f32) {
        match self {
            Self::Corners | Self::CornersOrRest => (8., 7.),
            Self::Weather => (20.5, 9.),
            Self::Icons | Self::Tones | Self::Scene | Self::Pattern | Self::Sheet => (20.5, 13.),
        }
    }

    /// Whether the option's name is under the picture. A small one has it in its tooltip.
    pub(super) const fn is_named(self) -> bool {
        !matches!(self, Self::Corners | Self::CornersOrRest)
    }

    /// The picture of option `nth`, to fill a box of `room`.
    pub(super) fn draw(self, nth: usize, room: Size<Pixels>, cx: &mut App) -> AnyElement {
        match self {
            Self::Corners => corner(Round::ALL.get(nth).copied(), cx),
            Self::CornersOrRest => corner(nth.checked_sub(1).and_then(|nth| Round::ALL.get(nth).copied()), cx),
            Self::Scene => scene(Scene::ALL.get(nth).copied().unwrap_or_default(), room, cx),
            Self::Pattern => pattern(Pattern::ALL.get(nth).copied().unwrap_or_default(), cx),
            Self::Weather => sign(weather(Weather::ALL.get(nth).copied().unwrap_or_default()), cx),
            Self::Sheet => sheet(SheetShape::ALL.get(nth).copied().unwrap_or_default(), cx),
            Self::Icons => icons(cx, |style| {
                style.drawn.icons = Icons::ALL.get(nth).copied().unwrap_or_default();
            }),
            Self::Tones => icons(cx, |style| {
                style.drawn.tones = Tones::ALL.get(nth).copied().unwrap_or_default();
            }),
        }
    }
}

/// The window's own ground, which a scene and a pattern are on, as round as the box it fills.
fn window(cx: &App) -> Div {
    let ground = Region::Window.within(|| theme::tokens(cx).ground);
    div()
        .relative()
        .size_full()
        .overflow_hidden()
        .rounded(theme::size::RADIUS)
        .bg(ground)
}

/// Nothing, where that is what is chosen: a line across.
fn nothing(cx: &App) -> AnyElement {
    let quiet = Region::Window.within(|| theme::tokens(cx).muted_foreground);
    let line = div().w(space(4.)).h(px(1.5)).rounded_full().bg(quiet.opacity(0.7));
    window(cx)
        .flex()
        .items_center()
        .justify_center()
        .child(line)
        .into_any_element()
}

/// One corner, as round as `round` says; the same as the others, where that is None.
fn corner(round: Option<Round>, cx: &App) -> AnyElement {
    let t = theme::tokens(cx);
    let Some(round) = round else {
        return sign(IconName::Link2, cx);
    };
    div()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .size(space(3.5))
                .border_t_2()
                .border_l_2()
                .border_color(t.foreground)
                .rounded_tl(px(5.5 * round.times())),
        )
        .into_any_element()
}

fn sign(name: IconName, cx: &App) -> AnyElement {
    let t = theme::tokens(cx);
    div()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .child(icon(name).size(space(4.5)).text_color(t.foreground))
        .into_any_element()
}

const fn weather(weather: Weather) -> IconName {
    match weather {
        Weather::None => IconName::Minus,
        Weather::Snow => IconName::Snowflake,
        Weather::Rain => IconName::CloudRain,
        Weather::Petals => IconName::Flower2,
        Weather::Leaves => IconName::Leaf,
        Weather::Fireflies => IconName::Lightbulb,
        Weather::Bubbles => IconName::Bubbles,
        Weather::Embers => IconName::FlameKindling,
        Weather::Stars => IconName::Sparkles,
        Weather::Code => IconName::Binary,
    }
}

fn scene(scene: Scene, room: Size<Pixels>, cx: &mut App) -> AnyElement {
    if scene == Scene::None {
        return nothing(cx);
    }
    let t = Region::Window.within(|| theme::settled(cx).clone());
    let chosen = Backcloth {
        scene,
        strength: Percent::new(100),
    };
    let second = theme::second(cx);
    let picture = art::scene_swatch(chosen, &t, second, room, Corners::all(theme::size::RADIUS.now()), cx);
    window(cx).children(picture).into_any_element()
}

fn pattern(pattern: Pattern, cx: &App) -> AnyElement {
    if pattern == Pattern::None {
        return nothing(cx);
    }
    let texture = Texture {
        pattern,
        strength: Percent::new(100),
    };
    let round = Corners::all(theme::size::RADIUS.now());
    let drawn = Region::Window.within(|| {
        let t = theme::settled(cx);
        art::pattern(texture, theme::texture_color(cx), t, 1., round, cx)
    });
    window(cx).children(drawn).into_any_element()
}

/// The window in small: its parts, and what the files lie on.
fn sheet(shape: SheetShape, cx: &App) -> AnyElement {
    let t = theme::tokens(cx);
    let (sheet, stroke) = (t.background, t.foreground.opacity(0.22));
    let part = || div().bg(sheet).border_color(stroke);
    let rail = div().flex_none().w(space(4.5)).h_full();
    let picture = window(cx).flex().flex_row();
    match shape {
        SheetShape::Joined => picture.child(rail).child(
            part()
                .flex_1()
                .mt(space(2.))
                .border_t_1()
                .border_l_1()
                .rounded_tl(px(4.)),
        ),
        SheetShape::Card => picture.child(rail).child(
            part()
                .flex_1()
                .mt(space(2.))
                .mb(space(1.))
                .mr(space(1.))
                .border_1()
                .rounded(px(4.)),
        ),
        SheetShape::Islands => picture
            .gap(space(1.))
            .p(space(1.))
            .pt(space(2.))
            .child(part().flex_none().w(space(4.)).border_1().rounded(px(4.)))
            .child(part().flex_1().border_1().rounded(px(4.))),
        SheetShape::Open => picture.child(rail).child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .pt(space(3.))
                .gap(space(1.5))
                .children([9., 6., 8.].map(|wide| div().h(px(2.)).w(space(wide)).rounded_full().bg(stroke))),
        ),
    }
    .into_any_element()
}

/// A folder and a picture's page, drawn as the theme draws them but for what `change` chooses.
fn icons(cx: &App, change: impl FnOnce(&mut Style)) -> AnyElement {
    let t = theme::tokens(cx);
    let mut style = state::settings(cx).style.clone();
    change(&mut style);
    let high = theme::rem_size(cx) * 1.9;
    let (folder, picture) = art::dressed(&style, t, theme::second(cx), || {
        (
            art::folder(high, theme::folder_tone(cx), None, cx),
            art::kind(kind_of_name("a.png"), high, cx),
        )
    });
    row_start()
        .size_full()
        .items_center()
        .justify_center()
        .gap(space(1.5))
        .rounded(theme::size::RADIUS)
        .bg(t.background)
        .child(folder)
        .child(picture)
        .into_any_element()
}
