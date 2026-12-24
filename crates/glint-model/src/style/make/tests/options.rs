use super::super::super::{
    Address, BarAlign, BarEdge, BarWords, Buttons, Corners, Depth, Film, GlassKind, GlassOn, GlowShape, HeadAlign,
    HeadCase, HeadWeight, Icons, Lines, Motif, Motion, Moves, Names, Rounds, Rows, SidebarAt, Strokes, TabsAt, Tiles,
    Tones,
};
use super::*;
use crate::store::TextWeight;
use std::fmt::Debug;

/// What something is called, and how it is seen in a `T`.
type Seen<T, Is = bool> = (&'static str, fn(&T) -> Is);

/// Fails unless each of `all` is what `of` says of some theme, and what `never` names of none.
fn reaches<T: PartialEq + Debug>(all: &[T], never: &[T], of: impl Fn(&ThemeFile) -> T) {
    for one in all {
        let is_there = SURPRISES.iter().any(|theme| of(theme) == *one);
        assert_eq!(is_there, !never.contains(one), "{one:?}");
    }
}

/// Fails unless some theme is as `is_so` says, and no more than `most` of a hundred are.
fn comes_up(what: &str, most: usize, is_so: impl Fn(&ThemeFile) -> bool) {
    assert!(SURPRISES.iter().any(&is_so), "{what} never comes up");
    let often = percent(&SURPRISES, is_so);
    assert!(often <= most, "{what} comes up in {often} of a hundred");
}

#[test]
fn every_shape_comes_up() {
    reaches(Corners::ALL, &[], |theme| theme.style.corners);
    reaches(Density::ALL, &[], |theme| theme.style.density);
    reaches(Lines::ALL, &[], |theme| theme.style.lines);
    reaches(Depth::ALL, &[], |theme| theme.style.depth);
    reaches(GlassOn::ALL, &[], |theme| theme.style.glass.on);
    reaches(GlassKind::ALL, &[], |theme| theme.style.glass.kind);
    reaches(SheetShape::ALL, &[], |theme| theme.style.sheet);
    reaches(Marks::ALL, &[], |theme| theme.style.marks);
    reaches(Motion::ALL, &[], |theme| theme.style.motion);
    let parts: [Seen<Rounds, Option<Corners>>; 6] = [
        ("rows", |round| round.rows),
        ("tabs", |round| round.tabs),
        ("controls", |round| round.controls),
        ("panels", |round| round.panels),
        ("sheet", |round| round.sheet),
        ("bar", |round| round.bar),
    ];
    for (what, of) in parts {
        comes_up(what, 60, |theme| of(&theme.style.round).is_some());
    }
}

#[test]
fn every_background_comes_up_by_day_and_by_night() {
    reaches(GlowFrom::ALL, &[], |theme| theme.style.glow.from);
    reaches(GlowShape::ALL, &[], |theme| theme.style.glow.shape);
    reaches(Film::ALL, &[], |theme| theme.style.film);
    // A drawing of its own is what a person gives a theme.
    reaches(Scene::ALL, &[Scene::Own], |theme| {
        theme.style.scene_in(is_dark(theme)).scene
    });
    reaches(Pattern::ALL, &[Pattern::Own], |theme| {
        theme.style.texture_in(is_dark(theme)).pattern
    });
    reaches(Weather::ALL, &[], |theme| theme.style.sky_in(is_dark(theme)).weather);
}

#[test]
fn every_way_to_show_files_comes_up() {
    reaches(Icons::ALL, &[], |theme| theme.style.drawn.icons);
    reaches(Tones::ALL, &[], |theme| theme.style.drawn.tones);
    reaches(Names::ALL, &[], |theme| theme.style.drawn.names);
    reaches(Strokes::ALL, &[], |theme| theme.style.drawn.strokes);
    reaches(Rows::ALL, &[], |theme| theme.style.rows);
    reaches(Tiles::ALL, &[], |theme| theme.style.tiles);
    reaches(&[false, true], &[], |theme| theme.stripes);
}

#[test]
fn every_header_and_toolbar_comes_up() {
    reaches(HeadSize::ALL, &[HeadSize::Hidden], |theme| theme.style.head.size);
    reaches(HeadAlign::ALL, &[], |theme| theme.style.head.align);
    reaches(HeadCase::ALL, &[], |theme| theme.style.head.case);
    reaches(HeadWeight::ALL, &[], |theme| theme.style.head.weight);
    reaches(HeadCover::ALL, &[], |theme| theme.style.head.cover);
    reaches(&[false, true], &[], |theme| theme.style.head.picture);
    reaches(&[false, true], &[], |theme| theme.style.head.chips);
    reaches(&[false, true], &[], |theme| theme.style.head.band);
    reaches(Address::ALL, &[], |theme| theme.style.address);
    reaches(Buttons::ALL, &[], |theme| theme.style.buttons);
    reaches(TabsAt::ALL, &[], |theme| theme.style.tabs);
    reaches(&[false, true], &[], |theme| theme.style.emblem.is_some());
    reaches(SidebarAt::ALL, &[], |theme| theme.style.sidebar);
    reaches(BarEdge::ALL, &[], |theme| theme.style.bar.edge);
    reaches(BarAlign::ALL, &[], |theme| theme.style.bar.align);
    reaches(BarWords::ALL, &[], |theme| theme.style.bar.words);
    reaches(BarShape::ALL, &[], |theme| theme.style.bar.shape);
    reaches(BarFill::ALL, &[], |theme| theme.style.bar.fill);
}

#[test]
fn everything_beside_the_facets_comes_up() {
    let modes = [Theme::Dark, Theme::Light].map(Some);
    reaches(&modes, &[], |theme| theme.mode);
    reaches(&[Backdrop::Mica, Backdrop::Solid].map(Some), &[], |theme| {
        theme.backdrop
    });
    let weights = [TextWeight::Regular, TextWeight::Semibold, TextWeight::Bold];
    reaches(&weights, &[], |theme| theme.text_weight);
    for &on in StickOn::ALL {
        comes_up(on.slot(), 25, |theme| {
            theme.style.stickers.iter().any(|one| one.on == on)
        });
    }
    for &moves in Moves::ALL {
        comes_up(moves.slot(), 25, |theme| {
            theme.style.stickers.iter().any(|one| one.moves == moves)
        });
    }
    let motifs: [Seen<Motif>; 3] = [
        ("a sign", |draw| matches!(draw, Motif::Sign(_))),
        ("an emoji", |draw| matches!(draw, Motif::Emoji(_))),
        ("words", |draw| matches!(draw, Motif::Words(_))),
    ];
    for (what, is_it) in motifs {
        comes_up(what, 25, |theme| {
            theme.style.stickers.iter().any(|one| is_it(&one.draw))
        });
    }
}

#[test]
fn every_part_of_a_window_has_a_color_of_its_own_now_and_then() {
    let parts: [Seen<Palette>; 9] = [
        ("title", |own| own.title.is_some()),
        ("sidebar", |own| own.sidebar.is_some()),
        ("head", |own| own.head.is_some()),
        ("toolbar", |own| own.toolbar.is_some()),
        ("preview", |own| own.preview.is_some()),
        ("selection", |own| own.selection.is_some()),
        ("line", |own| own.line.is_some()),
        ("pattern color", |own| own.pattern_color.is_some()),
        ("weather", |own| own.weather.is_some()),
    ];
    for (what, is_so) in parts {
        comes_up(what, 60, |theme| is_so(theme.style.palette(is_dark(theme))));
    }
    comes_up("a dark window round light files", 6, fit::is_turned);
    comes_up("a window in two colors", 60, |theme| {
        let window = theme.style.palette(is_dark(theme)).window;
        window.is_some_and(|window| window.second.is_some())
    });
    comes_up("an accent in two colors", 40, |theme| {
        let accent = theme.style.palette(is_dark(theme)).accent;
        accent.is_some_and(|accent| accent.second.is_some())
    });
}

#[test]
fn what_is_loud_is_rare() {
    comes_up("film", 11, |theme| theme.style.film != Film::None);
    comes_up("weather", 17, |theme| {
        theme.style.sky_in(is_dark(theme)).weather != Weather::None
    });
    comes_up("bold lines", 12, |theme| theme.style.lines == Lines::Bold);
    comes_up("hard shadows", 12, |theme| theme.style.depth == Depth::Hard);
    comes_up("glass", 20, |theme| theme.style.glass.on != GlassOn::None);
    comes_up("rows in cards", 8, |theme| theme.style.rows == Rows::Cards);
    comes_up("names in color", 5, |theme| theme.style.drawn.names == Names::Kinds);
    comes_up("stripes", 5, |theme| theme.stripes);
    comes_up("a head of color", 20, |theme| {
        matches!(theme.style.head.cover, HeadCover::Block | HeadCover::Card)
    });
    comes_up("a toolbar of color", 25, |theme| {
        theme.style.bar.fill == BarFill::Accent
    });
    comes_up("the sidebar at the end", 8, |theme| {
        theme.style.sidebar == SidebarAt::End
    });
    comes_up("the desktop seen through it", 5, |theme| {
        theme.backdrop == Some(Backdrop::Mica)
    });
}
