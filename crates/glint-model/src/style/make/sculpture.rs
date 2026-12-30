//! What a family carves into its window beyond the facets: how a corner is cut, what a line is drawn as, what the tabs
//! are, and now and then a picture that is worked out behind it all.
//!
//! Most themes have none of it. One that has is of a family that would have: a blueprint has cut corners and ticks at
//! the corners of what is selected, and an arcade has the glass of its screen. It is thrown with dice of its own, so a
//! seed makes the facets it always made.

use super::super::{
    BackdropFx, BackdropPreset, BackdropSource, Bloom, Buttons, CardGap, CornerShape, Corners, Crt, CrumbStyle, Dither,
    DitherKind, Emitter, FadeCurve, Film, Finish, GlassOn, HeadEffect, HeadTracking, Ink, LineStyle, LineWidth, Lines,
    Marks, MeterStyle, Mote, Print, PrintKind, RailStyle, Role, Scene, SheetShape, SpawnEdge, Speck, Style, TabShape,
    ThemeFile, TreeGuides, Weather,
};
use super::TRIES;
use super::dice::Dice;
use super::families::Kin;
use crate::wallpaper::Percent;
use Carving as C;
use std::mem::discriminant;

/// How many of a hundred themes have something carved.
const CARVED: u8 = 40;
/// How many of those have a second thing.
const TWICE: u8 = 35;
/// How plain a picture is that is worked out, in percent: the window's color is still the window's.
const BEHIND: u8 = 30;

/// One thing a family does to its window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Carving {
    /// Corners cut another way.
    Corner(CornerShape),
    /// Lines drawn as something else, and so wide.
    Line(LineStyle, LineWidth),
    /// The cards of the window so far apart.
    Gap(CardGap),
    /// The sidebar as something else.
    Rail(RailStyle),
    /// Lines in the sidebar's tree.
    Guides(TreeGuides),
    /// Tabs cut another way.
    Tabs(TabShape),
    /// Other bars that fill up.
    Meter(MeterStyle),
    /// Something else between the parts of the address.
    Crumbs(CrumbStyle),
    /// The letters of the folder's name so far apart.
    Tracking(HeadTracking),
    /// Something done to that name.
    Effect(HeadEffect),
    /// What is selected marked another way.
    Marked(Marks),
    /// Other buttons for the window.
    Caption(Buttons),
    /// Glass of another finish, where there is glass.
    Finished(Finish),
    /// A picture that is worked out, where nothing else is painted behind the window.
    Behind(BackdropPreset),
    /// The glass of an old screen, where there is no film.
    Screen,
    /// The dots of print.
    Printed(PrintKind),
    /// A few colors in place of many.
    FewColors,
    /// Light round what is bright.
    Lit,
    /// Something that rises or twinkles, where nothing falls.
    Specks(Speck, SpawnEdge, FadeCurve),
}

impl Carving {
    /// Does this to `theme`, where it goes with what that has: `bare` is a window that nothing is to be painted behind
    /// and nothing is to move in. Whether it was done.
    fn put_on(self, theme: &mut ThemeFile, bare: bool) -> bool {
        let style = &mut theme.style;
        let goes = match self {
            Self::Corner(_) => style.corners != Corners::Square,
            Self::Line(..) => style.lines != Lines::None,
            Self::Finished(_) => style.glass.on != GlassOn::None,
            // Files that lie right on the window lie on nothing that moves.
            Self::Behind(_) => !bare && style.sheet != SheetShape::Open && !is_painted(style),
            Self::Screen | Self::Printed(_) | Self::FewColors | Self::Lit => {
                style.film == Film::None && style.post.is_none()
            }
            Self::Specks(..) => !bare && !has_weather(style) && style.emitters.is_empty(),
            _ => true,
        };
        if !goes {
            return false;
        }
        match self {
            Self::Corner(shape) => style.shape = shape,
            Self::Line(line, width) => (style.line_style, style.line_width) = (line, width),
            Self::Gap(gap) => style.card_gap = gap,
            Self::Rail(rail) => style.rail = rail,
            Self::Guides(guides) => style.guides = guides,
            Self::Tabs(tabs) => style.tab_shape = tabs,
            Self::Meter(meter) => style.meter = meter,
            Self::Crumbs(crumbs) => style.crumbs = crumbs,
            Self::Tracking(tracking) => style.head.tracking = tracking,
            Self::Effect(effect) => style.head.effect = effect,
            Self::Marked(marks) => style.marks = marks,
            Self::Caption(buttons) => style.buttons = buttons,
            Self::Finished(finish) => style.material.finish = Some(finish),
            Self::Behind(preset) => {
                style.backdrop = Some(BackdropFx {
                    strength: Percent::new(BEHIND),
                    speed: Percent::new(30),
                    ..BackdropFx::new(BackdropSource::Preset(preset))
                });
            }
            Self::Screen => {
                style.post.crt = Some(Crt {
                    scanlines: Percent::new(30),
                    mask: Percent::new(12),
                    curvature: Percent::NONE,
                    bloom: Percent::new(15),
                });
            }
            Self::Printed(kind) => {
                style.post.print = Some(Print {
                    kind,
                    frequency: Percent::new(60),
                    offset: kind == PrintKind::Risograph,
                    ..Print::default()
                });
            }
            Self::FewColors => {
                style.post.dither = Some(Dither {
                    kind: DitherKind::Bayer8,
                    levels: 6,
                });
            }
            Self::Lit => {
                style.post.bloom = Some(Bloom {
                    strength: Percent::new(30),
                    ..Bloom::default()
                });
            }
            Self::Specks(speck, from, life) => {
                let rises = from == SpawnEdge::Bottom;
                let specks = Emitter {
                    from,
                    life,
                    amount: Percent::new(10),
                    size: (2, 5),
                    velocity: (0, if rises { -16 } else { 0 }),
                    sway: (if rises { 10 } else { 0 }, Percent::new(40)),
                    inks: [Ink::Of(Role::Accent)].into_iter().collect(),
                    ..Emitter::new(Mote::Speck(speck))
                };
                style.emitters = [specks].into_iter().collect();
            }
        }
        true
    }
}

/// Whether something is painted behind the window of `style`, in the dark or in the light.
fn is_painted(style: &Style) -> bool {
    let has = |dark: &bool| style.scene_in(*dark).scene != Scene::None;
    style.backdrop.is_some() || [false, true].iter().any(has)
}

/// Whether something falls or rises there, in the dark or in the light.
fn has_weather(style: &Style) -> bool {
    [false, true]
        .iter()
        .any(|dark| style.sky_in(*dark).weather != Weather::None)
}

/// What each family carves: what is most like it first, and what is loud last.
const CARVINGS: &[(Kin, &[Carving])] = &[
    (
        Kin::Paper,
        &[
            C::Tracking(HeadTracking::Editorial),
            C::Guides(TreeGuides::Dotted),
            C::Line(LineStyle::Double, LineWidth::Hairline),
            C::Tabs(TabShape::Editorial),
            C::Rail(RailStyle::Ruled),
            C::Meter(MeterStyle::Thin),
            C::Gap(CardGap::Wide),
        ],
    ),
    (
        Kin::Newsroom,
        &[
            C::Line(LineStyle::Double, LineWidth::Medium),
            C::Tabs(TabShape::Editorial),
            C::Crumbs(CrumbStyle::Slashes),
            C::Tracking(HeadTracking::Tight),
            C::Rail(RailStyle::Ruled),
            C::Gap(CardGap::Compact),
            C::Printed(PrintKind::Halftone),
        ],
    ),
    (
        Kin::Blueprint,
        &[
            C::Marked(Marks::Brackets),
            C::Corner(CornerShape::Chamfer),
            C::Line(LineStyle::Dashed, LineWidth::Hairline),
            C::Guides(TreeGuides::Hairline),
            C::Tabs(TabShape::Angled),
            C::Crumbs(CrumbStyle::Slashes),
            C::Caption(Buttons::Geometric),
            C::Effect(HeadEffect::Outline),
            C::Rail(RailStyle::Ruled),
            C::Behind(BackdropPreset::Isolines),
        ],
    ),
    (
        Kin::Brutal,
        &[
            C::Corner(CornerShape::Step),
            C::Line(LineStyle::Solid, LineWidth::Bold),
            C::Caption(Buttons::Geometric),
            C::Meter(MeterStyle::Segmented),
            C::Tracking(HeadTracking::Tight),
            C::Effect(HeadEffect::Shadow),
            C::Corner(CornerShape::Notch),
            C::Printed(PrintKind::Risograph),
        ],
    ),
    (
        Kin::Concrete,
        &[
            C::Corner(CornerShape::Chamfer),
            C::Line(LineStyle::BevelSunken, LineWidth::Thick),
            C::Meter(MeterStyle::Striped),
            C::Line(LineStyle::Solid, LineWidth::Thick),
        ],
    ),
    (
        Kin::Mono,
        &[
            C::Tracking(HeadTracking::Wide),
            C::Guides(TreeGuides::Hairline),
            C::Crumbs(CrumbStyle::Slashes),
            C::Tabs(TabShape::Editorial),
            C::Meter(MeterStyle::Thin),
            C::Rail(RailStyle::Ruled),
            C::Finished(Finish::PaperFiber),
            C::Finished(Finish::Linen),
            C::Caption(Buttons::Geometric),
            C::FewColors,
        ],
    ),
    (
        Kin::Glass,
        &[
            C::Corner(CornerShape::Squircle),
            C::Marked(Marks::Glow),
            C::Finished(Finish::FrostedCrystal),
            C::Finished(Finish::BrushedMetal),
            C::Rail(RailStyle::Floating),
            C::Gap(CardGap::Airy),
            C::Tabs(TabShape::Pills),
            C::Crumbs(CrumbStyle::Pills),
            C::Behind(BackdropPreset::FluidMesh),
        ],
    ),
    (
        Kin::Dusk,
        &[
            C::Effect(HeadEffect::Gradient),
            C::Marked(Marks::Glow),
            C::Tracking(HeadTracking::Wide),
            C::Finished(Finish::Iridescent),
            C::Corner(CornerShape::Squircle),
            C::Behind(BackdropPreset::SilkWaves),
            C::Behind(BackdropPreset::Nebula),
        ],
    ),
    (
        Kin::Aurora,
        &[
            C::Marked(Marks::Glow),
            C::Effect(HeadEffect::Gradient),
            C::Finished(Finish::FrostedCrystal),
            C::Line(LineStyle::Glow, LineWidth::Hairline),
            C::Behind(BackdropPreset::Aurora),
            C::Lit,
        ],
    ),
    (
        Kin::Space,
        &[
            C::Marked(Marks::Brackets),
            C::Corner(CornerShape::Chamfer),
            C::Tracking(HeadTracking::Wide),
            C::Tabs(TabShape::Angled),
            C::Corner(CornerShape::Notch),
            C::Specks(Speck::Spark, SpawnEdge::Anywhere, FadeCurve::Twinkle),
            C::Behind(BackdropPreset::Nebula),
            C::Lit,
        ],
    ),
    (
        Kin::Arcade,
        &[
            C::Corner(CornerShape::Step),
            C::Effect(HeadEffect::Glow),
            C::Marked(Marks::Glow),
            C::Meter(MeterStyle::Segmented),
            C::Line(LineStyle::Glow, LineWidth::Medium),
            C::Tabs(TabShape::Angled),
            C::Caption(Buttons::Geometric),
            C::Behind(BackdropPreset::SynthGrid),
            C::Screen,
            C::Lit,
        ],
    ),
    (
        Kin::Terminal,
        &[
            C::Marked(Marks::Brackets),
            C::Crumbs(CrumbStyle::Slashes),
            C::Guides(TreeGuides::Hairline),
            C::Meter(MeterStyle::Segmented),
            C::Corner(CornerShape::Chamfer),
            C::Effect(HeadEffect::Glow),
            C::Gap(CardGap::Compact),
            C::Line(LineStyle::Glow, LineWidth::Hairline),
            C::Screen,
        ],
    ),
    (
        Kin::Fog,
        &[
            C::Gap(CardGap::Airy),
            C::Rail(RailStyle::Floating),
            C::Corner(CornerShape::Squircle),
            C::Tracking(HeadTracking::Editorial),
            C::Meter(MeterStyle::Thin),
            C::Behind(BackdropPreset::Isolines),
        ],
    ),
    (
        Kin::Desert,
        &[
            C::Corner(CornerShape::Squircle),
            C::Guides(TreeGuides::Dotted),
            C::Line(LineStyle::Dotted, LineWidth::Medium),
            C::Behind(BackdropPreset::Isolines),
            C::Behind(BackdropPreset::SilkWaves),
        ],
    ),
    (
        Kin::Deep,
        &[
            C::Marked(Marks::Glow),
            C::Corner(CornerShape::Squircle),
            C::Rail(RailStyle::Floating),
            C::Effect(HeadEffect::Glow),
            C::Finished(Finish::Iridescent),
            C::Behind(BackdropPreset::Caustics),
            C::Specks(Speck::Ring, SpawnEdge::Bottom, FadeCurve::FadeOut),
        ],
    ),
    (
        Kin::Botanical,
        &[
            C::Guides(TreeGuides::Curved),
            C::Corner(CornerShape::Squircle),
            C::Line(LineStyle::Dotted, LineWidth::Hairline),
            C::Tabs(TabShape::Ribbons),
        ],
    ),
    (
        Kin::Autumn,
        &[
            C::Guides(TreeGuides::Curved),
            C::Tabs(TabShape::Ribbons),
            C::Effect(HeadEffect::Shadow),
            C::Line(LineStyle::Ridge, LineWidth::Medium),
            C::Specks(Speck::Spark, SpawnEdge::Bottom, FadeCurve::EmberRise),
        ],
    ),
    (
        Kin::Sakura,
        &[
            C::Corner(CornerShape::Squircle),
            C::Tabs(TabShape::Pills),
            C::Guides(TreeGuides::Curved),
            C::Crumbs(CrumbStyle::Pills),
            C::Behind(BackdropPreset::SilkWaves),
        ],
    ),
    (
        Kin::Candy,
        &[
            C::Corner(CornerShape::Squircle),
            C::Tabs(TabShape::Pills),
            C::Crumbs(CrumbStyle::Pills),
            C::Meter(MeterStyle::Striped),
            C::Gap(CardGap::Airy),
            C::Rail(RailStyle::Floating),
            C::Effect(HeadEffect::Gradient),
            C::Behind(BackdropPreset::FluidMesh),
            C::Printed(PrintKind::Risograph),
        ],
    ),
    (
        Kin::Porcelain,
        &[
            C::Line(LineStyle::Double, LineWidth::Hairline),
            C::Tracking(HeadTracking::Editorial),
            C::Meter(MeterStyle::Thin),
            C::Corner(CornerShape::Squircle),
            C::Line(LineStyle::Ridge, LineWidth::Medium),
            C::Behind(BackdropPreset::SilkWaves),
        ],
    ),
    (
        Kin::Vinyl,
        &[
            C::Effect(HeadEffect::Shadow),
            C::Tabs(TabShape::Ribbons),
            C::Crumbs(CrumbStyle::Ribbons),
            C::Line(LineStyle::BevelRaised, LineWidth::Medium),
            C::Tracking(HeadTracking::Wide),
            C::Line(LineStyle::Ridge, LineWidth::Medium),
        ],
    ),
    (
        Kin::Riviera,
        &[
            C::Corner(CornerShape::Squircle),
            C::Tracking(HeadTracking::Wide),
            C::Gap(CardGap::Wide),
            C::Effect(HeadEffect::Shadow),
            C::Behind(BackdropPreset::Caustics),
        ],
    ),
    (
        Kin::Desk,
        &[
            C::Tabs(TabShape::Ribbons),
            C::Crumbs(CrumbStyle::Ribbons),
            C::Line(LineStyle::Dashed, LineWidth::Hairline),
            C::Meter(MeterStyle::Striped),
            C::Guides(TreeGuides::Dotted),
            C::Effect(HeadEffect::Outline),
            C::Printed(PrintKind::Risograph),
        ],
    ),
    (
        Kin::Old,
        &[
            C::Corner(CornerShape::Step),
            C::Line(LineStyle::BevelRaised, LineWidth::Medium),
            C::Caption(Buttons::Geometric),
            C::Meter(MeterStyle::Segmented),
            C::Guides(TreeGuides::Dotted),
            C::Gap(CardGap::Compact),
            C::Line(LineStyle::BevelSunken, LineWidth::Medium),
            C::Effect(HeadEffect::Outline),
            C::FewColors,
            C::Screen,
        ],
    ),
];

/// What the family `kin` carves.
fn carvings(kin: Kin) -> &'static [Carving] {
    let own = CARVINGS.iter().find(|(of, _)| *of == kin);
    own.map_or(&[], |(_, carvings)| *carvings)
}

/// Carves `theme`, which is of the family `kin`, now and then: one thing of that family's, or two of them. `bare`:
/// nothing is to be painted behind its window, and nothing is to move in it.
pub(super) fn carve(theme: &mut ThemeFile, kin: Kin, bare: bool, dice: &mut Dice) {
    if !dice.chance(CARVED) {
        return;
    }
    let most = if dice.chance(TWICE) { 2 } else { 1 };
    let mut done: Vec<Carving> = Vec::new();
    for _ in 0..TRIES {
        if done.len() == most {
            break;
        }
        let Some(own) = dice.early(carvings(kin)).copied() else {
            break;
        };
        // Never two of a kind: the second would be all there is of the first.
        let is_another = done.iter().all(|other| discriminant(other) != discriminant(&own));
        if is_another && own.put_on(theme, bare) {
            done.push(own);
        }
    }
}

/// Whether something of `style` is carved: any of what [`carve`] does.
#[cfg(test)]
pub(super) fn is_carved(style: &Style) -> bool {
    let usual = Style::default();
    let (head, own) = (style.head, usual.head);
    style.shape != usual.shape
        || (style.line_style, style.line_width) != (usual.line_style, usual.line_width)
        || (style.card_gap, style.rail, style.guides) != (usual.card_gap, usual.rail, usual.guides)
        || (style.tab_shape, style.meter, style.crumbs) != (usual.tab_shape, usual.meter, usual.crumbs)
        || (head.tracking, head.effect) != (own.tracking, own.effect)
        || matches!(style.marks, Marks::Brackets | Marks::Glow)
        || style.buttons == Buttons::Geometric
        || !style.material.is_empty()
        || style.backdrop.is_some()
        || !style.post.is_none()
        || !style.emitters.is_empty()
}

#[cfg(test)]
mod tests {
    use super::super::families::FAMILIES;
    use super::*;

    #[test]
    fn every_family_carves_a_few_things_each_once() {
        assert_eq!(CARVINGS.len(), FAMILIES.len());
        for family in FAMILIES {
            let own = carvings(family.kin);
            assert!(own.len() >= 4, "{:?}", family.kin);
            for (at, one) in own.iter().enumerate() {
                assert!(!own[..at].contains(one), "{:?}: {one:?}", family.kin);
            }
        }
    }
}
