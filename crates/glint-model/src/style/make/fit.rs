//! What goes together, whichever family it is from: the few rules for a whole theme, and not for one facet of it.

use super::super::{
    BarFill, BarShape, Depth, Fill, Film, GlowShape, HeadCover, HeadSize, Lines, Marks, Names, Rows, Scene, SheetShape,
    TabsAt, ThemeFile, Tones,
};
use super::oklch::Oklch;
use crate::wallpaper::Percent;

/// The most that can call for attention in one window.
const LOUDEST: usize = 7;

/// How plain a scene of large areas can be where files lie right on it, in percent.
const LOUD_UNDER_FILES: u8 = 50;
/// How plain one of a landscape can be there.
const CALM_UNDER_FILES: u8 = 75;
/// How strong the light can be behind clouds, in percent.
const LIGHT_BEHIND_CLOUDS: u8 = 45;
/// How much of a dark window can be seen through light files, in percent.
const DARK_THROUGH_LIGHT: u8 = 40;
/// How different two fills look at the least that mean two things.
const TOLD: f64 = 0.018;

/// Makes the scene of `theme` as quiet as files need that lie on it, and its light as quiet as clouds do: they fade
/// into the color of the window, which has to be that color there. Little of a dark window is seen through light files.
pub(super) fn quieted(theme: &mut ThemeFile) {
    if is_turned(theme) {
        let through = &mut theme.style.glow.through;
        *through = Percent::new(through.get().min(DARK_THROUGH_LIGHT));
    }
    if theme.style.sheet == SheetShape::Open {
        let most = most_under_files(theme);
        let strength = &mut theme.style.scene.strength;
        *strength = Percent::new(strength.get().min(most));
    }
    if [false, true].iter().any(|dark| has_clouds(theme, *dark)) {
        let glow = &mut theme.style.glow;
        glow.strength = Percent::new(glow.strength.get().min(LIGHT_BEHIND_CLOUDS));
        if glow.shape != GlowShape::Horizon {
            glow.shape = GlowShape::Corner;
        }
    }
}

/// Leaves the windows of `theme` one color that have clouds.
pub(super) fn evened(theme: &mut ThemeFile) {
    for dark in [false, true] {
        if has_clouds(theme, dark) {
            let window = &mut theme.style.palette_mut(dark).window;
            *window = window.map(|window| window.first().into());
        }
    }
}

/// Whether there are clouds behind the window in the `dark` or in the light.
fn has_clouds(theme: &ThemeFile, dark: bool) -> bool {
    theme.style.scene_in(dark).scene == Scene::Clouds
}

/// How plain the scenes of `theme` can be where files lie right on them, in percent.
fn most_under_files(theme: &ThemeFile) -> u8 {
    let is_loud = |dark: &bool| {
        matches!(
            theme.style.scene_in(*dark).scene,
            Scene::Rays | Scene::Shapes | Scene::Ribbons | Scene::Circuit
        )
    };
    if [false, true].iter().any(is_loud) {
        LOUD_UNDER_FILES
    } else {
        CALM_UNDER_FILES
    }
}

/// How many of the rules `theme` breaks: none, for one that a person could have made.
pub(super) fn broken(theme: &ThemeFile) -> usize {
    let style = &theme.style;
    let (head, bar, sheet) = (style.head, style.bar, style.sheet);
    let is_open = sheet == SheetShape::Open;
    let turned = is_turned(theme);
    let is_covered = matches!(head.cover, HeadCover::Block | HeadCover::Card);
    let scenes = [false, true].map(|dark| style.scene_in(dark).scene != Scene::None);
    let (has_a_scene, has_scenes) = (scenes.contains(&true), !scenes.contains(&false));
    let goes_on = |dark: bool| {
        let window = style.palette(dark).window;
        window.is_some_and(|window| !window.is_plain())
    };
    [
        // The tab that is shown is a part of a sheet that isn't there.
        is_open && style.tabs == TabsAt::Folder,
        // Dark text on the dark window.
        is_open && turned,
        // A block that hangs in the air.
        is_open && head.cover == HeadCover::Block,
        // A scene that there is none of.
        head.cover == HeadCover::Scene && !has_scenes,
        // A fill where there is nothing to fill.
        bar.shape == BarShape::Flat && bar.fill != BarFill::Panel,
        // Two large blocks of color in one window.
        is_covered && bar.fill != BarFill::Panel,
        // The same scene over itself, with an edge where one ends.
        is_open && head.cover == HeadCover::Scene,
        // Clouds that fade into a color which the window doesn't have there.
        [false, true]
            .iter()
            .any(|dark| has_clouds(theme, *dark) && goes_on(*dark)),
        // Files that lie on a loud picture.
        is_open && has_a_scene && style.scene.strength.get() > most_under_files(theme),
        // Light files with a dark window seen through them.
        turned && style.glow.through.get() > DARK_THROUGH_LIGHT,
        // What is selected looks like what the pointer is over.
        style.marks == Marks::Fill && [false, true].iter().any(|dark| is_like_hover(theme, *dark)),
        // A menu that nothing tells from what it lies on.
        style.lines == Lines::None && style.depth == Depth::None,
        // Lines between rows in a window that has none.
        style.rows == Rows::Ruled && style.lines == Lines::None,
        // Rows told apart twice.
        style.rows != Rows::Plain && theme.stripes,
        // Names in the colors of kinds that have none.
        matches!(style.drawn.tones, Tones::Ink) && style.drawn.names != Names::Plain,
        loudness(theme) > LOUDEST,
    ]
    .iter()
    .filter(|is_broken| **is_broken)
    .count()
}

/// Whether the window is dark round light files.
pub(super) fn is_turned(theme: &ThemeFile) -> bool {
    theme.style.light.window.is_some_and(Fill::is_dark)
}

/// Whether what is selected looks like what the pointer is over in the `dark` or in the light, where both are a fill
/// and nothing else: a breath of the accent, and one of the text.
fn is_like_hover(theme: &ThemeFile, dark: bool) -> bool {
    // As much of them as the kit has.
    let (of_text, of_accent) = if dark { (0.07, 0.17) } else { (0.055, 0.11) };
    let palette = theme.style.palette(dark);
    let under = if theme.style.sheet == SheetShape::Open {
        palette.window.map(Fill::middle)
    } else {
        palette.sheet.map(Fill::middle)
    };
    let marker = palette.selection.or(palette.accent);
    let (Some(under), Some(text), Some(marker)) = (under, palette.text, marker) else {
        return false;
    };
    let hover = Oklch::of(under.toward(text, of_text));
    hover.apart(Oklch::of(under.toward(marker.first(), of_accent))) < TOLD
}

/// How much of a theme calls for attention.
fn loudness(theme: &ThemeFile) -> usize {
    let style = &theme.style;
    let is_bold = style
        .light
        .window
        .is_some_and(|window| !window.is_dark() && Oklch::of(window.first()).chroma > 0.08);
    let cover = match style.head.cover {
        HeadCover::Block | HeadCover::Card => 2,
        HeadCover::Scene | HeadCover::Wash | HeadCover::None => 0,
    };
    let bar = match style.bar.fill {
        BarFill::Accent => 2,
        BarFill::Ink => 1,
        BarFill::Panel => 0,
    };
    let few = [
        is_bold,
        is_bold,
        style.marks == Marks::Solid,
        style.depth == Depth::Hard,
        style.lines == Lines::Bold,
        style.head.size == HeadSize::Huge,
        style.film == Film::Scan,
        style.rows == Rows::Cards,
        style.drawn.names == Names::Kinds,
    ];
    cover + bar + few.iter().filter(|is_so| **is_so).count()
}
