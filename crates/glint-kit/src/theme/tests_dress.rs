//! What a theme's colors make of each part of the window: whatever is chosen, what is written there is read.

use super::*;
use glint_model::style::{
    Backcloth, BarEdge, BarFill, BarShape, Depth, Drawing, Fill, HeadCover, Hues, Lines, Marks, Motif, Palette, Role,
    Scene, SheetShape, StickOn, Sticker, Stickers, Style, TabsAt, Tones,
};

/// Has Glint wear `style`, dark.
fn wear(cx: &mut App, style: Style) {
    let settings = Settings {
        theme: ThemeSetting::Dark,
        style,
        ..Settings::default()
    };
    set_looks(cx, Looks::from(&settings));
    apply(cx);
}

fn fill(text: &str) -> Fill {
    Fill::parse(text).expect("a color")
}

/// How well `text` is read on `ground`, at the end of it where it is read the least.
fn read_on(ground: Ground, text: Hsla) -> f64 {
    let ends = [ground.from, ground.middle(), ground.to];
    let least = ends.map(|end| as_color(end).contrast(as_color(text)));
    least.into_iter().fold(f64::INFINITY, f64::min)
}

/// Grounds of all kinds: black and white, grays, pale ones, full ones, and those that go from one to another.
const GROUNDS: [&str; 14] = [
    "#000000",
    "#ffffff",
    "#808080",
    "#1b1030",
    "#ffe9c7",
    "#ff0000",
    "#00ff00",
    "#0000ff",
    "#ffd400",
    "#00c2b2",
    "#e0218a",
    "#3a5f0b",
    "#1b1030 to #ff4d8d at 90",
    "#fdf6e3 to #eee8d5",
];

#[test]
fn what_is_written_on_any_part_of_any_color_is_read() {
    for dark in [true, false] {
        for ground in GROUNDS.map(fill) {
            let mut style = Style::default();
            *style.palette_mut(dark) = Palette {
                window: Some(ground),
                title: Some(ground),
                sidebar: Some(ground),
                sheet: Some(Fill::plain(ground.first())),
                head: Some(ground),
                toolbar: Some(ground),
                preview: Some(ground),
                panel: Some(Fill::plain(ground.first())),
                accent: Some(ground),
                selection: Some(ground),
                ..Palette::default()
            };
            let dress = dress_with(dark, &style);
            for region in std::iter::once(Region::Sheet).chain(Region::OWN) {
                let t = dress.of(region);
                let (text, quiet) = (read_on(t.ground, t.foreground), read_on(t.ground, t.muted_foreground));
                // What goes from dark to light has no color that is read at both of its ends as well as on one.
                let plain = t.ground.is_plain();
                let (most, least) = if plain { (4.5, 3.) } else { (2.2, 1.6) };
                assert!(text >= most - 0.02, "{region:?} {ground:?} dark {dark}: text {text:.2}");
                assert!(
                    quiet >= least - 0.02,
                    "{region:?} {ground:?} dark {dark}: quiet {quiet:.2}"
                );
            }
            let sheet = dress.of(Region::Sheet);
            let accent = read_on(Ground::plain(sheet.background), sheet.primary);
            assert!(accent >= 2.9, "{ground:?} dark {dark}: accent {accent:.2}");
            let floating = read_on(Ground::plain(sheet.popover), sheet.popover_foreground);
            assert!(floating >= 4.4, "{ground:?} dark {dark}: menus {floating:.2}");
        }
    }
}

#[test]
fn the_color_of_the_drives_bars_is_as_chosen_and_told_from_what_is_empty_of_them() {
    let chosen = |dark: bool, palette: Palette| {
        let mut style = Style::default();
        *style.palette_mut(dark) = palette;
        dress_with(dark, &style)
    };
    for dark in [true, false] {
        let blue = Palette {
            drive_bar: Some(fill("#3b82f6").first()),
            ..Palette::default()
        };
        let dress = chosen(dark, blue);
        let bar = |region| dress.of(region).drive_bar.map(as_color);
        assert_eq!([Region::Rail, Region::Sheet].map(bar), [blue.drive_bar; 2]);
        let usual = Tokens {
            drive_bar: None,
            ..dress.of(Region::Sheet).clone()
        };
        assert_eq!(usual, Tokens::new(dark, None), "nothing else changes with it");
        // The same color as what it is on.
        for ground in GROUNDS.map(fill) {
            let same = Palette {
                window: Some(ground),
                sidebar: Some(ground),
                selection: Some(ground),
                drive_bar: Some(ground.first()),
                ..Palette::default()
            };
            let dress = chosen(dark, same);
            for region in [Region::Sheet, Region::Rail, Region::Mark] {
                let t = dress.of(region);
                // On the ground itself, and on a pane of glass, as in This PC.
                for pane in [t.glass.opacity(0.), t.glass] {
                    let empty = |end: Hsla| end.blend(pane).blend(t.pressed);
                    let empty = Ground {
                        from: empty(t.ground.from),
                        to: empty(t.ground.to),
                        ..t.ground
                    };
                    let told = read_on(empty, t.drive_bar.expect("it was chosen"));
                    let least = if t.ground.is_plain() { 1.48 } else { 1.2 };
                    assert!(told >= least, "{region:?} {ground:?} dark {dark}: {told:.2}");
                }
            }
        }
    }
}

#[test]
fn a_part_has_its_own_colors_or_those_of_what_it_is_on() {
    let mut style = Style::default();
    style.light.window = Some(fill("#101820"));
    style.light.preview = Some(fill("#203040"));
    let dress = dress_with(false, &style);
    assert!(!dress.of(Region::Sheet).dark, "the files are light");
    for on_the_window in [Region::Window, Region::Title, Region::Rail] {
        assert!(dress.of(on_the_window).dark, "{on_the_window:?}");
    }
    assert!(dress.of(Region::Preview).dark);
    assert!(!dress.of(Region::Bar).dark, "the toolbar floats, as a menu does");
    assert!(
        dress.has(Region::Window) && !dress.has(Region::Rail),
        "the sidebar has the window's"
    );
    // One of its own over the window's.
    style.light.sidebar = Some(fill("#fff4e0"));
    let dress = dress_with(false, &style);
    assert!(dress.has(Region::Rail) && !dress.of(Region::Rail).dark && dress.of(Region::Title).dark);
    // In the other mode nothing was chosen.
    let other = dress_with(true, &style);
    assert!(!other.has(Region::Window) && other.of(Region::Rail) == other.of(Region::Sheet));
}

#[test]
fn the_toolbar_and_the_header_are_filled_as_was_chosen_where_no_color_says_another() {
    let mut style = Style::default();
    let usual = dress_with(true, &style);
    assert!(!usual.has(Region::Bar) && !usual.has(Region::Cover));
    style.bar.fill = BarFill::Accent;
    style.head.cover = HeadCover::Block;
    let dress = dress_with(true, &style);
    let accent = dress.of(Region::Sheet).primary;
    assert_eq!(as_color(dress.of(Region::Bar).ground.from), as_color(accent));
    assert_eq!(as_color(dress.of(Region::Cover).ground.from), as_color(accent));
    let own = fill("#802040");
    style.dark.head = Some(own);
    for cover in [HeadCover::None, HeadCover::Block, HeadCover::Card, HeadCover::Scene] {
        style.head.cover = cover;
        let head = dress_with(true, &style).of(Region::Cover).ground.from;
        assert_eq!(as_color(head), own.first(), "{cover:?}");
    }
    style.head.cover = HeadCover::Wash;
    assert!(!dress_with(true, &style).has(Region::Cover));
    style.bar.fill = BarFill::Ink;
    let dress = dress_with(true, &style);
    let ink = dress.of(Region::Sheet).foreground;
    assert_eq!(as_color(dress.of(Region::Bar).ground.from), as_color(ink));
    assert!(!dress.of(Region::Bar).dark, "light, on what is written in white");
    style.dark.toolbar = Some(fill("#204060"));
    let dress = dress_with(true, &style);
    assert_eq!(as_color(dress.of(Region::Bar).ground.from).hex(), "#204060");
}

#[test]
fn a_selection_of_any_color_is_seen_and_what_is_on_it_is_read() {
    for dark in [true, false] {
        for selection in GROUNDS.map(fill) {
            let mut style = Style::default();
            style.palette_mut(dark).selection = Some(selection);
            let dress = dress_with(dark, &style);
            let t = dress.of(Region::Sheet);
            assert!(t.selected.a >= 0.119, "{selection:?}");
            let under = as_color(t.background).toward(as_color(t.selected), f64::from(t.selected.a));
            let text = under.contrast(as_color(t.foreground));
            assert!(text >= 4.4, "{selection:?} dark {dark}: {text:.2}");
        }
    }
}

#[test]
fn lines_are_as_plain_as_was_chosen_and_a_field_is_always_seen() {
    let with = |lines| {
        let style = Style {
            lines,
            ..Style::default()
        };
        dress_with(true, &style).of(Region::Sheet).clone()
    };
    let (soft, none, clear, bold) = (
        with(Lines::Soft),
        with(Lines::None),
        with(Lines::Clear),
        with(Lines::Bold),
    );
    assert_eq!(soft, Tokens::dark());
    assert!(none.stroke.a.abs() < f32::EPSILON && none.border.a.abs() < f32::EPSILON);
    assert_eq!(none.input, soft.input, "where to write is seen without lines too");
    assert_eq!(ruling(&soft), soft.stroke);
    assert!(
        ruling(&none).a > 0.05,
        "rows that are ruled have their lines in a window without any"
    );
    assert!(soft.stroke.a < clear.stroke.a && clear.stroke.a < bold.stroke.a);
    assert!(soft.border.l < clear.border.l && clear.border.l < bold.border.l);
    // A color of their own, but where there are none.
    let mut style = Style::default();
    style.dark.line = Some(fill("#ff8800"));
    assert_eq!(
        as_color(dress_with(true, &style).of(Region::Sheet).stroke).hex(),
        "#ff8800"
    );
    // Lines are thin, and there are many: of a blend they have the color half way.
    style.dark.line = Some(fill("srgb(#102030, #808080, #f0e0d0)"));
    assert_eq!(
        as_color(dress_with(true, &style).of(Region::Sheet).stroke).hex(),
        "#808080"
    );
    style.lines = Lines::None;
    assert!(dress_with(true, &style).of(Region::Sheet).stroke.a.abs() < f32::EPSILON);
}

#[test]
fn files_on_the_window_itself_have_its_color_and_no_sheet() {
    let mut style = Style {
        sheet: SheetShape::Open,
        ..Style::default()
    };
    style.dark.window = Some(fill("#10202c"));
    let dress = dress_with(true, &style);
    let t = dress.of(Region::Sheet);
    assert!(t.sheet.a.abs() < f32::EPSILON);
    assert_eq!(t.background, t.chrome);
    assert_eq!(as_color(t.chrome).hex(), "#10202c");
}

#[test]
fn folders_and_kinds_have_the_tones_chosen() {
    let folder = |tones, hues: Hues| {
        let mut style = Style::default();
        style.drawn.tones = tones;
        style.dark.hues = hues;
        dress_with(true, &style).of(Region::Sheet).clone()
    };
    let own = folder(Tones::Kinds, Hues::default());
    assert_eq!(own.folder, Tokens::dark().folder);
    let (pastel, muted, ink) = (
        folder(Tones::Pastel, Hues::default()),
        folder(Tones::Muted, Hues::default()),
        folder(Tones::Ink, Hues::default()),
    );
    assert!(pastel.folder.l > own.folder.l, "lighter");
    assert!(muted.folder.s < 0.3, "nearly gray");
    assert_eq!(ink.folder, ink.foreground);
    // Folders are amber: they have the hue that is chosen for amber.
    let hues = Hues {
        yellow: Some(fill("#c0ff33").first()),
        orange: Some(fill("#c0ff33").first()),
        ..Hues::default()
    };
    assert_eq!(as_color(folder(Tones::Kinds, hues).folder).hex(), "#c0ff33");
}

#[gpui_kit::test]
fn a_page_of_glints_own_has_the_accent_and_a_light_sign_is_seen_on_it(cx: &mut gpui_kit::TestAppContext) {
    const PALE: &str = "#ffc36b";
    let _guard = crate::testing::lock();
    cx.update(|cx| {
        gpui_kit::init(cx);
        // With a theme's drawing of places, where one is asked for, and the sign on it in that color.
        let mut tone = |accent: &str, tones, sign: Option<&str>| {
            let mut style = Style::default();
            style.dark.accent = Some(fill(accent));
            style.drawn.tones = tones;
            let drawing = sign.map(|sign| {
                let svg = format!(
                    r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M0 0h24v24H0z" fill="@color"/><rect id="mark" width="12" height="12" fill="{sign}"/></svg>"#
                );
                Drawing::read(&svg).expect("it reads")
            });
            style.drawings = style.drawings.with(Drawings::PLACE, drawing);
            wear(cx, style);
            (page_tone(cx), tokens(cx).clone())
        };
        for sign in [None, Some("#201040"), Some("@dark"), Some("@color")] {
            let (own, t) = tone(PALE, Tones::Kinds, sign);
            assert_eq!(own, t.primary, "{sign:?}");
        }
        let (own, t) = tone("#c0407a", Tones::Kinds, Some("white"));
        assert_eq!(own, t.primary, "a deep one stays what it is");
        for sign in ["white", "#fdf6e3"] {
            let (deep, t) = tone(PALE, Tones::Kinds, Some(sign));
            let white = |color| as_color(color).contrast(Color::WHITE);
            assert!(white(t.primary) < 2., "it is pale");
            assert!(white(deep) >= 3. && white(deep) < 3.8, "{}", white(deep));
            assert!((deep.h - t.primary.h).abs() < 0.02, "and of the same hue");
        }
        // As every other picture where all are to have one color.
        for (tones, of) in [
            (Tones::Two, (|t| t.primary) as fn(&Tokens) -> Hsla),
            (Tones::One, |t| t.folder),
            (Tones::Ink, |t| t.foreground),
        ] {
            let (one, t) = tone(PALE, tones, Some("white"));
            assert_eq!(one, of(&t), "{tones:?}");
        }
    });
}

#[test]
fn a_part_that_is_being_made_is_told_from_the_others() {
    assert_eq!(Region::now(), Region::Sheet);
    let inside = Region::Rail.within(|| {
        let bar = Region::Bar.within(Region::now);
        (Region::now(), bar)
    });
    assert_eq!(inside, (Region::Rail, Region::Bar));
    assert_eq!(Region::now(), Region::Sheet, "and it ends");
    for region in Region::OWN {
        assert_eq!(region.within(Region::now), region);
    }
}

#[gpui_kit::test]
fn a_view_asks_for_the_colors_and_has_its_parts(cx: &mut gpui_kit::TestAppContext) {
    let _guard = crate::testing::lock();
    cx.update(|cx| {
        gpui_kit::init(cx);
        let mut settings = Settings {
            theme: ThemeSetting::Dark,
            ..Settings::default()
        };
        settings.style.dark.sidebar = Some(fill("#fff4e0"));
        settings.style.dark.toolbar = Some(fill("#ff4d8d"));
        settings.style.marks = Marks::Solid;
        settings.style.dark.accent = Some(fill("#38d9a9 to #228be6 at 90"));
        set_looks(cx, Looks::from(&settings));
        apply(cx);
        assert!(tokens(cx).dark);
        let rail = Region::Rail.within(|| tokens(cx).clone());
        assert!(!rail.dark);
        assert_ne!(tokens(cx).foreground, rail.foreground);
        // What is marked is filled with the whole accent, and has a color that is read on it.
        let mark = here_mark(cx);
        assert_eq!(
            (as_color(mark.fill.from).hex(), as_color(mark.fill.to).hex()),
            ("#38d9a9".into(), "#228be6".into())
        );
        let text = mark.text.expect("a color of its own");
        assert_eq!(text, Region::Mark.within(|| tokens(cx).foreground));
        // A drawing has the names' colors as they are where it is.
        let paper = Region::Rail.within(|| inks(cx).of(Role::Text));
        assert!(paper.is_dark() && !inks(cx).of(Role::Text).is_dark());
        assert_eq!(second(cx).hex(), "#228be6");
    });
}

#[gpui_kit::test]
fn a_flat_toolbar_has_the_colors_of_what_it_is_on(cx: &mut gpui_kit::TestAppContext) {
    let _guard = crate::testing::lock();
    cx.update(|cx| {
        gpui_kit::init(cx);
        let on = |tabs, edge, toolbar: Option<Fill>, cx: &mut App| {
            let mut style = Style {
                sheet: SheetShape::Islands,
                tabs,
                ..Style::default()
            };
            style.bar.shape = BarShape::Flat;
            style.bar.edge = edge;
            style.dark.toolbar = toolbar;
            wear(cx, style.clone());
            Region::of_bar(&style, cx)
        };
        // Between islands it is on the window itself. In a window with its tabs in the title bar it is on a card with the address.
        for tabs in [TabsAt::Sidebar, TabsAt::Top, TabsAt::Folder] {
            assert_eq!(on(tabs, BarEdge::Top, None, cx), Region::Window, "{tabs:?}");
        }
        assert_eq!(on(TabsAt::Title, BarEdge::Bottom, None, cx), Region::Window);
        assert_eq!(on(TabsAt::Title, BarEdge::Top, None, cx), Region::Sheet);
        // A color of its own goes with it.
        assert_eq!(on(TabsAt::Title, BarEdge::Top, Some(fill("#102030")), cx), Region::Bar);
    });
}

#[gpui_kit::test]
fn the_open_tab_can_have_another_mark_than_the_rest(cx: &mut gpui_kit::TestAppContext) {
    let _guard = crate::testing::lock();
    cx.update(|cx| {
        gpui_kit::init(cx);
        let mut put = |tabs| {
            let mut settings = Settings::default();
            settings.style.marks = Marks::Line;
            settings.style.tab_marks = tabs;
            set_looks(cx, Looks::from(&settings));
            apply(cx);
            assert!(here_mark(cx).line.is_some() && !marks_are_solid(cx));
            (tab_mark(cx), here_mark(cx), tabs_are_plain(cx), tabs_are_solid(cx))
        };
        let (tab, place, ..) = put(None);
        assert_eq!(tab, place);
        let (tab, _, is_plain, is_solid) = put(Some(Marks::Solid));
        assert!(tab.line.is_none() && tab.text.is_some() && is_solid && !is_plain);
        let (tab, _, is_plain, is_solid) = put(Some(Marks::Fill));
        assert!(tab.line.is_none() && tab.text.is_none() && is_plain && !is_solid);
    });
}

#[gpui_kit::test]
fn what_is_selected_is_marked_as_was_chosen(cx: &mut gpui_kit::TestAppContext) {
    let _guard = crate::testing::lock();
    cx.update(|cx| {
        gpui_kit::init(cx);
        let mark = |marks, cx: &mut App| {
            let mut settings = Settings::default();
            settings.style.marks = marks;
            set_looks(cx, Looks::from(&settings));
            apply(cx);
            (selected_mark(false, cx), selected_mark(true, cx), tokens(cx).clone())
        };
        let (fill, away, t) = mark(Marks::Fill, cx);
        assert_eq!(
            (fill.fill, fill.line, fill.text),
            (Ground::plain(t.selected), None, None)
        );
        assert_eq!(away.fill, Ground::plain(t.selected_inactive));
        let (outline, away, t) = mark(Marks::Outline, cx);
        assert!(outline.fill.opacity(1.).from.a.abs() < f32::EPSILON);
        assert_eq!(outline.edge, t.primary);
        assert_ne!(away.edge, t.primary, "the pane the keyboard isn't in");
        let (line, _, t) = mark(Marks::Line, cx);
        assert_eq!(line.line, Some(t.primary));
        assert!(line.fill.from.a < t.selected.a);
        let (solid, away, t) = mark(Marks::Solid, cx);
        assert!(solid.text.is_some() && away.text.is_none());
        assert_eq!(as_color(solid.fill.from), as_color(t.primary));
        assert!(
            [fill, outline, line, solid]
                .iter()
                .all(|mark| mark.trim.is_none() && mark.trim(px(6.), cx).is_none())
        );
        // Ticks stand where an outline would, a light is under the fill, and both are in the color of what marks.
        let (ticks, away, t) = mark(Marks::Brackets, cx);
        assert_eq!(ticks.trim, Some(Trim::Brackets(t.primary)));
        assert!(ticks.edge.a.abs() < f32::EPSILON && ticks.fill.from.a.abs() < f32::EPSILON);
        assert!(matches!(away.trim, Some(Trim::Brackets(color)) if color != t.primary));
        assert!(ticks.trim(px(6.), cx).is_some());
        let (glow, _, t) = mark(Marks::Glow, cx);
        assert_eq!(
            (glow.trim, glow.fill),
            (Some(Trim::Glow(t.primary)), Ground::plain(t.selected))
        );
        assert!(glow.trim(px(6.), cx).is_some());
        // A theme without a frame of its own marks with an outline, and one that has it with that.
        let (frame, _, t) = mark(Marks::Frame, cx);
        assert_eq!((frame.trim, frame.edge), (None, t.primary));
        let svg = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 30 30\"><path d=\"M0 0h30v30H0z\"/></svg>";
        let mut settings = Settings::default();
        settings.style.marks = Marks::Frame;
        settings.style.drawings = Drawings::default().with(Drawings::FRAME_SELECTED, Drawing::read(svg).ok());
        set_looks(cx, Looks::from(&settings));
        apply(cx);
        let (frame, shown) = (selected_mark(false, cx), here_mark(cx));
        assert_eq!((frame.trim, shown.trim), (Some(Trim::Frame), Some(Trim::Frame)));
        assert!(frame.edge.a.abs() < f32::EPSILON && frame.trim(px(6.), cx).is_some());
    });
}

#[gpui_kit::test]
fn a_field_with_the_keyboard_has_a_line_at_its_foot_where_lines_mark(cx: &mut gpui_kit::TestAppContext) {
    let _guard = crate::testing::lock();
    cx.update(|cx| {
        gpui_kit::init(cx);
        for marks in Marks::ALL {
            let style = Style {
                marks: *marks,
                ..Style::default()
            };
            wear(cx, style.clone());
            let of_line = *marks == Marks::Line;
            assert_eq!(fields_have_a_foot(cx), of_line, "{marks:?}");
            assert_eq!(Theme::global(cx).field_foot, of_line, "the kit's own fields");
            let settings = Settings {
                style,
                ..Settings::default()
            };
            let outfit = Outfit::new(&settings, true, cx);
            let shown = outfit.wear(cx, |cx| Theme::global(cx).field_foot);
            assert_eq!(shown, of_line, "in a picture of the theme");
        }
    });
}

#[gpui_kit::test]
fn what_a_theme_has_under_the_files_is_seen_through_a_card(cx: &mut gpui_kit::TestAppContext) {
    let _guard = crate::testing::lock();
    cx.update(|cx| {
        gpui_kit::init(cx);
        let mut card = |style: Style, region: Region| {
            wear(cx, style);
            region.within(|| (has_something_under(cx), crate::kit::joined::body_fill(cx).a))
        };
        let (none, whole) = card(Style::default(), Region::Preview);
        assert!(!none);
        let peaks = Style {
            scene: Backcloth {
                scene: Scene::Peaks,
                ..Backcloth::default()
            },
            ..Style::default()
        };
        let stuck = |on| Style {
            stickers: Stickers::from_iter([Sticker {
                on,
                ..Sticker::new(Motif::Emoji("🦀".into()))
            }]),
            ..Style::default()
        };
        let mut paper = Style::default();
        paper.dark.preview = Some(fill("#203040 to #604080"));
        for style in [peaks, stuck(StickOn::Files), paper.clone()] {
            let (under, seen_through) = card(style, Region::Preview);
            assert!(under && seen_through < whole, "{seen_through} of {whole}");
        }
        // What is behind the whole window, or over it, isn't under the files. Nor is a color of another part.
        for style in [stuck(StickOn::Window), stuck(StickOn::Top)] {
            assert_eq!(card(style, Region::Preview), (false, whole));
        }
        assert_eq!(card(paper, Region::Rail), (false, whole));
    });
}

#[gpui_kit::test]
fn what_floats_has_the_shadow_that_was_chosen(cx: &mut gpui_kit::TestAppContext) {
    let _guard = crate::testing::lock();
    cx.update(|cx| {
        gpui_kit::init(cx);
        let mut shadows = |depth| {
            wear(
                cx,
                Style {
                    depth,
                    ..Style::default()
                },
            );
            (elevation::raised(cx), elevation::floating(cx))
        };
        assert_eq!(shadows(Depth::None), (Vec::new(), Vec::new()));
        let reach = |of: &[gpui_kit::BoxShadow]| of.iter().map(|one| f32::from(one.blur_radius)).fold(0., f32::max);
        let (soft, deep, hard) = (shadows(Depth::Soft), shadows(Depth::Deep), shadows(Depth::Hard));
        assert!(reach(&soft.0) < reach(&soft.1), "a menu is higher than a card");
        assert!(reach(&deep.0) > reach(&soft.0) && reach(&deep.1) > reach(&soft.1));
        assert!(reach(&hard.0) < 0.5 && reach(&hard.1) < 0.5 && hard.0.len() == 1);
    });
}

/// Where the window is seen through what floats, the shadow is beside it and nowhere under it.
#[gpui_kit::test]
fn a_shadow_that_is_beside_a_thing_alone_is_as_deep_as_one_round_it(cx: &mut gpui_kit::TestAppContext) {
    let _guard = crate::testing::lock();
    cx.update(|cx| {
        gpui_kit::init(cx);
        let mut cast = |depth, left| {
            wear(
                cx,
                Style {
                    depth,
                    ..Style::default()
                },
            );
            elevation::cast(left, cx)
        };
        let reach = |of: &[(Pixels, gpui_kit::Background)]| of.iter().map(|one| f32::from(one.0)).fold(0., f32::max);
        for left in [true, false] {
            assert_eq!(cast(Depth::None, left), []);
            let (soft, deep) = (cast(Depth::Soft, left), cast(Depth::Deep, left));
            assert!(reach(&soft) > 0. && reach(&deep) > reach(&soft));
        }
        // A print's shadow falls to the right, and is as sharp as the print.
        assert_eq!(cast(Depth::Hard, true), []);
        let hard = cast(Depth::Hard, false);
        let ink = tokens(cx).foreground;
        assert_eq!(hard, [(px(4.), ink.into())]);
    });
}

#[test]
fn a_part_that_is_filled_with_many_colors_has_their_picture() {
    let many = fill("conic(#1b1030, #402060, #1b1030)");
    let style = Style {
        dark: Palette {
            window: Some(many),
            sidebar: Some(many),
            ..Palette::default()
        },
        ..Style::default()
    };
    let dress = dress_with(true, &style);
    assert!(dress.window().is_rich() && dress.of(Region::Rail).ground.is_rich());
    assert!(!dress.sheet.ground.is_rich(), "the sheet the files are on is one color");
    assert!(
        !dress_with(false, &style).window().is_rich(),
        "and the other mode is as it was"
    );
}
