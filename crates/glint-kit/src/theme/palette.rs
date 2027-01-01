//! The colors a person chose, as tokens: the window's, and those of its parts that have their own.

use super::ground::Ground;
use super::region::Region;
use super::{Tokens, code, from_rgb, text_on};
use glint_model::style::{
    BarFill, Color, Fill, GlassOn, Glow, HeadCover, Lines, Palette, SheetShape, Style, SyntaxColors, Tones, Usual,
    Written,
};
use gpui_kit::{Hsla, Rgba};

/// An opaque color of the tokens as the model has colors.
#[must_use]
pub fn as_color(of: Hsla) -> Color {
    let rgba = Rgba::from(of);
    Color([rgba.r, rgba.g, rgba.b].map(|part| glint_model::num::saturating_u8((part * 255.).round())))
}

/// A color of the model as one to draw with.
#[must_use]
pub fn of_color(of: Color) -> Hsla {
    from_rgb(of.0)
}

/// The colors a window is drawn in: the sheet's, which most of it has, and those of the parts that have their own.
#[derive(Clone, Debug, PartialEq)]
pub struct Dress {
    /// What the files are on and what floats.
    pub(super) sheet: Tokens,
    /// [`Region::OWN`]'s, each where it has its own.
    pub(super) parts: [Option<Tokens>; Region::OWN.len()],
    /// What the window itself is filled with.
    pub(super) window: Ground,
}

impl Dress {
    /// The colors of `region`.
    #[must_use]
    pub fn of(&self, region: Region) -> &Tokens {
        self.own(region).unwrap_or(&self.sheet)
    }

    /// The colors of `region`, or of the part that is under it, where that has others than the sheet.
    pub(super) fn own(&self, region: Region) -> Option<&Tokens> {
        let at = |region| Region::OWN.iter().position(|own| *own == region);
        let of = |region| at(region).and_then(|at| self.parts[at].as_ref());
        of(region).or_else(|| of(region.under()))
    }

    /// Whether `region` has a color of its own, which the part under it hasn't.
    #[must_use]
    pub fn has(&self, region: Region) -> bool {
        let at = Region::OWN.iter().position(|own| *own == region);
        at.is_some_and(|at| self.parts[at].is_some())
    }

    /// What the window itself is filled with.
    #[must_use]
    pub const fn window(&self) -> Ground {
        self.window
    }

    /// These with `t` for the sheet, and every part as it is there.
    pub(super) const fn plain(t: Tokens) -> Self {
        Self {
            window: Ground::plain(t.chrome),
            sheet: t,
            parts: [const { None }; Region::OWN.len()],
        }
    }

    /// `t` dressed as `style` says.
    pub(super) fn new(t: Tokens, style: &Style) -> Self {
        let palette = style.palette(t.dark);
        let usual = Usual {
            window: as_color(t.chrome),
            sheet: as_color(t.background),
            panel: as_color(t.popover),
            text: as_color(t.foreground),
            accent: as_color(t.primary),
        };
        let open = style.sheet == SheetShape::Open;
        let colors = palette.colors(t.dark, &usual, open);
        // Glint's own is what it is on Glint's own grounds, and can be read on the ones chosen.
        let own = Fill::plain(if palette.has_grounds() {
            colors.on.accent
        } else {
            usual.accent
        });
        let accent = palette.accent.unwrap_or(own);
        let written = |ground: Fill| palette.written_on(ground, colors.on.accent);
        // A block of color, and a part of the window that things lie on.
        let block = |ground: Fill| on_its_own(ground, true, &written(ground), palette, style);
        let area = |ground: Fill| on_its_own(ground, false, &written(ground), palette, style);
        // Whether the window is dark round light files, or light round dark ones.
        let turned = colors.on_window != colors.on;
        let parts = [
            turned.then(|| on_its_own(colors.window, false, &colors.on_window, palette, style)),
            match (palette.toolbar, style.bar.fill) {
                (Some(own), _) => Some(block(own)),
                (None, BarFill::Panel) => None,
                (None, BarFill::Ink) => Some(block(colors.on.text.into())),
                (None, BarFill::Accent) => Some(block(accent)),
            },
            match (palette.head, style.head.cover) {
                // On a picture nothing is filled with it but the tab that goes on into the head.
                (Some(own), HeadCover::None | HeadCover::Block | HeadCover::Card | HeadCover::Scene) => {
                    Some(block(own))
                }
                (None, HeadCover::Block | HeadCover::Card) => Some(block(accent)),
                _ => None,
            },
            palette.title.map(area),
            palette.sidebar.map(area),
            palette.preview.map(block),
            Some(block(palette.selection.unwrap_or(accent))),
            palette.card.map(|card| Tokens {
                card: of_color(card.middle()),
                ..block(card)
            }),
        ];
        let mut t = t;
        if palette.accent.is_some() || palette.has_grounds() {
            tint(&mut t, colors.on.accent, palette.accent.is_some());
        }
        if palette.has_grounds() {
            let sheet = colors.sheet.middle();
            // What stands on the window itself, with no sheet between, has white to stand out with.
            let paper = if open && !t.dark {
                sheet.toward(Color::WHITE, 0.6)
            } else {
                sheet
            };
            lay(
                &mut t,
                colors.window.middle(),
                sheet,
                paper,
                colors.panel.middle(),
                &colors.on,
            );
        }
        sweep(&mut t, palette.accent);
        color_code(&mut t, palette, palette.has_grounds());
        color_folders(&mut t, palette, colors.on.folder, style.drawn.tones);
        // The sidebar is on the window, and has these colors too where it has none of its own.
        let rail = if turned { colors.sheet } else { colors.window };
        color_drive_bars(&mut t, palette, rail);
        if let Some(selection) = palette.selection {
            select(&mut t, selection.first());
        }
        let line = palette.line.map(Fill::middle);
        let mut sheet = thin(veil(ruled(t, style.lines, line), style), style);
        // A sheet of more colors than one has them where all of it is drawn, and is one color to everything else.
        sheet.ground = match palette.sheet {
            Some(many) if !many.is_plain() => colors.sheet.into(),
            _ => Ground::plain(sheet.background),
        };
        Self {
            // As it was, where nothing says another: a color that goes there and back is a hair off.
            window: palette
                .window
                .map_or_else(|| Ground::plain(sheet.chrome), |_| colors.window.into()),
            sheet,
            parts: parts.map(|part| part.map(|t| thin(t, style))),
        }
    }
}

/// `t` with cards that let the glass be seen which they lie on, where the `style` has some.
fn thin(mut t: Tokens, style: &Style) -> Tokens {
    /// How much of its color a card has then.
    const CARD: f32 = 0.55;
    if style.glass.on != GlassOn::None {
        t.card = t.card.opacity(CARD);
    }
    t
}

/// The colors of a part of the window that is filled with `fill`, whatever the mode is. What `stands_alone` (a toolbar, a
/// block of color) has all of it in that color, and the window itself has things that lie on it, a step in front.
fn on_its_own(fill: Fill, stands_alone: bool, on: &Written, palette: &Palette, style: &Style) -> Tokens {
    let (dark, ground) = (fill.is_dark(), fill.middle());
    let step = |share: f64| ground.toward(Color::WHITE, share);
    let mut t = Tokens::new(dark, None);
    tint(&mut t, on.accent, true);
    let paper = step(if dark { 0.045 } else { 0.6 });
    let (sheet, panel) = if stands_alone {
        (ground, ground)
    } else {
        (paper, step(if dark { 0.09 } else { 0.8 }))
    };
    lay(&mut t, ground, sheet, paper, panel, on);
    sweep(&mut t, palette.accent);
    color_code(&mut t, palette, true);
    color_folders(&mut t, palette, on.folder, style.drawn.tones);
    color_drive_bars(&mut t, palette, fill);
    if let Some(selection) = palette.selection.filter(|_| !stands_alone) {
        select(&mut t, selection.first());
    }
    t.ground = fill.into();
    ruled(t, style.lines, palette.line.map(Fill::middle))
}

/// What is selected in `selection`: as much of it as leaves what is written there readable.
fn select(t: &mut Tokens, selection: Color) {
    // However little that is, it is to be seen.
    const LEAST: f64 = 0.12;
    let sheet = as_color(t.background);
    let most = |text: Hsla, least| sheet.most_light(selection, as_color(text), least, 1.);
    let share = most(t.foreground, 4.5).min(most(t.muted_foreground, 3.)).max(LEAST);
    let share = glint_model::num::nearest_f32(share);
    t.selected = of_color(selection).opacity(share);
    t.selected_hover = of_color(selection.toward(as_color(t.foreground), 0.08)).opacity(share);
}

/// The glint between the two colors of an `accent` that goes from one to another.
fn sweep(t: &mut Tokens, accent: Option<Fill>) {
    let ends = accent.and_then(|accent| Some((accent.first(), accent.second()?)));
    if let Some((first, second)) = ends {
        (t.glint_from, t.glint_to) = (of_color(first), of_color(second));
    }
}

/// `t` with lines as plain as `lines` says, and in the color `chosen` for them.
fn ruled(mut t: Tokens, lines: Lines, chosen: Option<Color>) -> Tokens {
    if let Some(chosen) = chosen.filter(|_| lines != Lines::None) {
        let line = of_color(chosen);
        (t.stroke, t.border, t.input) = (line, line, line);
        return t;
    }
    // How much of the text's color a line has that is drawn on whatever is there, a divider, and a field's outline.
    let (stroke, border, input) = match lines {
        Lines::Soft => return t,
        Lines::None => (0., 0., None),
        Lines::Clear => (0.24, 0.26, Some(0.4)),
        Lines::Bold => (0.88, 0.86, Some(0.9)),
    };
    let ink = t.foreground;
    let of_text = |share: f64| of_color(as_color(t.background).toward(as_color(ink), share));
    (t.border, t.input) = (
        if border > 0. {
            of_text(border)
        } else {
            t.border.opacity(0.)
        },
        // Where to write is to be seen whatever the lines are.
        input.map_or(t.input, of_text),
    );
    t.stroke = ink.opacity(stroke);
    t
}

/// `t` with the sheet the files are on as `style` has it: how much of the window is seen through it, or none of its own.
fn veil(mut t: Tokens, style: &Style) -> Tokens {
    if style.sheet == SheetShape::Open {
        t.background = t.chrome;
        t.sheet = t.chrome.opacity(0.);
    } else if style.glow.through != Glow::USUAL {
        let cover = style.glow.cover(t.sheet.a);
        let veil = as_color(t.background).veil_over(as_color(t.chrome), f64::from(cover));
        t.sheet = of_color(veil).opacity(cover);
    }
    t
}

/// Puts `t` on the grounds chosen: the `window`, the `sheet` the files are on and the `panel` of what floats, with what is
/// written there. `paper` is what lies on them in the light: a card, a field.
fn lay(t: &mut Tokens, window: Color, sheet: Color, paper: Color, panel: Color, on: &Written) {
    let (dark, text) = (t.dark, on.text);
    let ink = of_color(text);
    let raise = |share: f64| of_color(sheet.toward(text, share));
    t.background = of_color(sheet);
    t.foreground = ink;
    t.chrome = of_color(window);
    // Nearly all of it, as the color was chosen; what is left lets the window's light run on under it.
    t.sheet = t.background.opacity(0.9);
    t.glass = if dark {
        ink.opacity(0.08)
    } else {
        of_color(paper).opacity(0.62)
    };
    t.popover = of_color(panel);
    t.popover_foreground = ink;
    t.card = if dark { raise(0.03) } else { of_color(paper) };
    t.raised = if dark {
        ink.opacity(0.16)
    } else {
        of_color(if panel == sheet { paper } else { panel })
    };
    t.muted = raise(if dark { 0.065 } else { 0.05 });
    t.muted_foreground = of_color(on.quiet);
    // Glint's own fills, in this text's color.
    for fill in [
        &mut t.current,
        &mut t.accent,
        &mut t.pressed,
        &mut t.selected_inactive,
        &mut t.stroke,
    ] {
        *fill = ink.opacity(fill.a);
    }
    t.border = raise(if dark { 0.09 } else { 0.11 });
    t.input = raise(if dark { 0.18 } else { 0.2 });
    t.field = if dark { raise(0.045) } else { of_color(paper) };
    t.field_focus = if dark { of_color(window) } else { of_color(paper) };
    // What has a meaning keeps its color, as far as it can be read here.
    for (sign, least) in [
        (&mut t.destructive, 4.5),
        (&mut t.success, 3.),
        (&mut t.warning, 3.),
        (&mut t.tk_keyword, 4.5),
        (&mut t.tk_string, 4.5),
        (&mut t.tk_number, 4.5),
        (&mut t.tk_function, 4.5),
        (&mut t.tk_tag, 4.5),
        (&mut t.tk_attr, 3.),
        (&mut t.tk_key, 4.5),
    ] {
        let own = as_color(*sign);
        let read = own.readable_on(sheet, least);
        if read != own {
            *sign = of_color(read);
        }
    }
}

/// Code in the colors that `palette` has for it, and what has a meaning in the hues it has chosen. Whether the ground these
/// are on `is_chosen` is for the kit's own colors of code.
fn color_code(t: &mut Tokens, palette: &Palette, is_chosen: bool) {
    let sheet = as_color(t.background);
    let (hues, colors) = (&palette.hues, SyntaxColors::of(palette).readable_on(&[sheet]));
    t.code = code::written(t, &colors, is_chosen);
    for (token, color) in [
        (&mut t.tk_keyword, colors.keyword),
        (&mut t.tk_string, colors.string),
        (&mut t.tk_number, colors.number),
        (&mut t.tk_function, colors.function),
        (&mut t.tk_tag, colors.tag),
        (&mut t.tk_attr, colors.attr),
        // The keys are as functions are where none says how they are.
        (&mut t.tk_key, palette.syntax.and(colors.attr).or(colors.function)),
    ] {
        if let Some(color) = color {
            *token = of_color(color);
        }
    }
    for (token, hue, least) in [
        (&mut t.destructive, hues.red, 4.5),
        (&mut t.success, hues.green, 3.),
        (&mut t.warning, hues.yellow.or(hues.orange), 3.),
    ] {
        if let Some(hue) = hue {
            *token = of_color(hue.readable_on(sheet, least));
        }
    }
    if !hues.is_empty() {
        t.destructive_foreground = text_on(as_color(t.destructive).0);
    }
}

/// The bars that show how full a drive is in the color the `palette` has for them, or in the nearest to it that is told
/// from a bar's empty part ([`crate::kit::capacity_bar`]). That lies on the `ground` in the sidebar, and on a pane of glass
/// in This PC.
fn color_drive_bars(t: &mut Tokens, palette: &Palette, ground: Fill) {
    /// How well the two are told apart, at the least (WCAG's contrast).
    const LEAST: f64 = 1.5;
    let Some(chosen) = palette.drive_bar else {
        return;
    };
    let (first, second) = ground.ends();
    let empty = [of_color(first), of_color(second), t.background]
        .map(|ground| [ground, ground.blend(t.glass)].map(|under| as_color(under.blend(t.pressed))));
    t.drive_bar = Some(of_color(chosen.readable_on_each(empty.as_flattened(), LEAST)));
}

/// Folders in the color `chosen` for them, or in the hue chosen for what is amber, as `tones` has pictures.
fn color_folders(t: &mut Tokens, palette: &Palette, chosen: Option<Color>, tones: Tones) {
    let color = match tones {
        Tones::Ink => t.foreground,
        _ => match chosen.or_else(|| palette.hues.of(as_color(t.folder))) {
            Some(color) => of_color(color),
            None => soften(t.folder, tones, t.dark),
        },
    };
    if color != t.folder {
        t.folder = color;
        t.folder_fill = of_color(as_color(color).toward(Color::WHITE, 0.15)).opacity(t.folder_fill.a);
    }
}

/// `color` as `tones` has the colors that things are told apart by, on a ground that is `dark` or light.
pub(super) fn soften(color: Hsla, tones: Tones, dark: bool) -> Hsla {
    match tones {
        // A gray has nothing to be softened.
        Tones::Pastel if color.s > 0.18 => Hsla {
            s: 0.62,
            l: if dark { 0.76 } else { 0.68 },
            ..color
        },
        Tones::Muted if color.s > 0.18 => Hsla {
            s: 0.22,
            l: if dark { 0.62 } else { 0.52 },
            ..color
        },
        _ => color,
    }
}

/// The accent and what is tinted with it. The glint goes from it to a shade of it, where it was `chosen`.
fn tint(t: &mut Tokens, accent: Color, chosen: bool) {
    if accent == as_color(t.primary) {
        return;
    }
    t.primary = of_color(accent);
    t.ring = t.primary;
    t.primary_foreground = text_on(accent.0);
    t.selected = t.primary.opacity(t.selected.a);
    t.selected_hover = t.primary.opacity(t.selected_hover.a);
    if chosen {
        t.glint_from = of_color(accent.toward(Color::WHITE, 0.35));
        t.glint_to = of_color(accent.toward(Color::BLACK, 0.15));
    }
}
