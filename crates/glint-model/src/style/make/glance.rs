//! What is seen of a facet at a glance: a die that changes none of it seems to have done nothing.

use super::super::ThemeFile;
use super::Facet;
use super::oklch::Oklch;
use crate::store::Theme;

/// How far the window and the accent go together at the least, to be other colors at a glance.
const SEEN: f64 = 0.1;

/// Whether `facet` of `theme` looks different from that of `before`, in every mode that it is seen in.
pub(super) fn is_another(theme: &ThemeFile, before: &ThemeFile, facet: Facet) -> bool {
    match facet {
        Facet::Colors => modes(theme).iter().all(|dark| is_recolored(theme, before, *dark)),
        Facet::Background => modes(theme).iter().all(|dark| {
            let behind = |theme: &ThemeFile| {
                let style = &theme.style;
                let (scene, texture, sky) = (style.scene_in(*dark), style.texture_in(*dark), style.sky_in(*dark));
                (scene.scene, texture.pattern, sky.weather)
            };
            behind(theme) != behind(before)
        }),
        Facet::Shapes => {
            let shapes = |theme: &ThemeFile| {
                let style = &theme.style;
                (style.lines, style.depth, style.glass.on, style.sheet, style.marks)
            };
            // One step rounder isn't seen by itself.
            let rounder = theme.style.corners.times() - before.style.corners.times();
            shapes(theme) != shapes(before) || rounder.abs() > 0.8
        }
        Facet::Files => {
            let files = |theme: &ThemeFile| {
                let (drawn, rows) = (theme.style.drawn, theme.style.rows);
                (drawn.icons, drawn.tones, drawn.strokes, rows)
            };
            files(theme) != files(before)
        }
        Facet::Header => {
            let header = |theme: &ThemeFile| {
                let (head, tabs) = (theme.style.head, theme.style.tabs);
                (head.size, head.align, head.cover, tabs)
            };
            theme.head_font != before.head_font || header(theme) != header(before)
        }
        Facet::Bar => {
            let toolbar = |theme: &ThemeFile| {
                let bar = theme.style.bar;
                (bar.edge, bar.shape, bar.fill, bar.words)
            };
            toolbar(theme) != toolbar(before)
        }
    }
}

/// Whether the modes that `theme` is seen in are dark: the one it is made for, or else both of them.
const fn modes(theme: &ThemeFile) -> &'static [bool] {
    match theme.mode {
        Some(Theme::Light) => &[false],
        Some(Theme::Dark) => &[true],
        Some(Theme::System) | None => &[false, true],
    }
}

/// Whether the window or the accent of `theme` has gone far from what they are in `before`, in the `dark` or in the
/// light. One that had no color of its own has, wherever it is now.
fn is_recolored(theme: &ThemeFile, before: &ThemeFile, dark: bool) -> bool {
    let of = |theme: &ThemeFile| {
        let palette = theme.style.palette(dark);
        Some((Oklch::of(palette.window?.middle()), Oklch::of(palette.accent?.first())))
    };
    let (Some(now), Some(then)) = (of(theme), of(before)) else {
        return true;
    };
    now.0.apart(then.0) + now.1.apart(then.1) >= SEEN
}
