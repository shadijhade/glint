use super::brush::{Area, Words};
use super::*;
use crate::testing;
use glint_model::style::{
    Bar, BarEdge, BarShape, Color, Head, HeadCover, HeadSize, Palette, SheetShape, SidebarAt, TabsAt,
};
use gpui_kit::{Quad, TestAppContext};

/// Where a picture is in the window of a test.
const PLACE: (f32, f32) = (90., 60.);
const ACROSS: f32 = 420.;

/// A window with nothing but a picture in it.
struct Shows {
    look: Look,
    files: Files,
}

impl Render for Shows {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let picture = Miniature::new(&self.look).files(self.files);
        let (x, y) = PLACE;
        let held = div().absolute().left(px(x)).top(px(y));
        div()
            .size_full()
            .child(held.w(px(ACROSS)).h(px(ACROSS * SHAPE)).child(picture))
    }
}

/// `style` in the dark or in the light, with a folder that is called "Harbor".
fn look(style: &Style, dark: bool, cx: &mut App) -> Look {
    let settings = Settings {
        style: style.clone(),
        ..Settings::default()
    };
    Look::of_settings(&settings, "Harbor".into(), dark, cx)
}

/// What is painted for a picture of a window in `style`, with its files shown so: each fill, as much of it as is seen.
fn painted(style: &Style, dark: bool, files: Files, cx: &mut TestAppContext) -> Vec<(Bounds<Pixels>, Quad)> {
    let look = cx.update(|cx| look(style, dark, cx));
    let (mut visual, _) = testing::open_window(cx, |_, cx| cx.new(|_| Shows { look, files }));
    testing::frames(&mut visual);
    visual.update(|window, _| {
        let (scale, all) = (window.scale_factor(), window.viewport_size());
        let quads = window.painted_quads().into_iter().map(|quad| {
            let seen = quad.bounds.intersect(&quad.content_mask.bounds);
            (seen.map(|side| px(side.0 / scale)), quad)
        });
        // The window's own ground isn't a part of the picture.
        quads
            .filter(|(seen, _)| seen.size.width < all.width - px(20.))
            .collect()
    })
}

#[test]
fn a_picture_that_grows_has_letters_of_a_few_sizes_only() {
    let mut sizes = Vec::new();
    for wide in 100..1600_u16 {
        let asked = f32::from(wide) / WIDE;
        let times = in_steps(asked);
        assert!((times / asked - 1.).abs() < 0.012, "{asked}: {times}");
        assert!((in_steps(times) - times).abs() < 1e-5, "{times} is one already");
        sizes.push(times.to_bits());
    }
    sizes.dedup();
    assert!(sizes.len() < 140, "{}", sizes.len());
}

/// The box a picture is in.
fn place() -> Bounds<Pixels> {
    let (x, y) = PLACE;
    Bounds::new(point(px(x), px(y)), size(px(ACROSS), px(ACROSS * SHAPE)))
}

/// Every way the parts of a window can stand.
fn shapes() -> Vec<Style> {
    let mut all = Vec::new();
    for (sidebar, sheet) in SidebarAt::ALL
        .iter()
        .flat_map(|at| SheetShape::ALL.iter().map(move |sheet| (*at, *sheet)))
    {
        for (tabs, shape) in TabsAt::ALL
            .iter()
            .flat_map(|at| BarShape::ALL.iter().map(move |shape| (*at, *shape)))
        {
            all.extend(BarEdge::ALL.iter().map(|edge| Style {
                sidebar,
                sheet,
                tabs,
                bar: Bar {
                    shape,
                    edge: *edge,
                    ..Bar::default()
                },
                ..Style::default()
            }));
        }
    }
    all
}

/// What is done with a window.
type Does = Box<dyn FnOnce(&mut Window, &mut App)>;

/// A window that does something once, while it is drawn.
struct Draws(Option<Does>);

impl Render for Draws {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let does = self.0.take();
        let made = move |_: Bounds<Pixels>, window: &mut Window, cx: &mut App| does.map(|does| does(window, cx));
        canvas(made, |_, _, _, _| ()).size_full()
    }
}

/// Runs `does` while a window is drawn, as all that lays something out in small has to be.
pub(super) fn while_drawing<R: 'static>(
    cx: &mut TestAppContext,
    does: impl FnOnce(&mut Window, &mut App) -> R + 'static,
) -> R {
    let made = Rc::<RefCell<Option<R>>>::default();
    let into = made.clone();
    let draws = Draws(Some(Box::new(move |window, cx| {
        into.replace(Some(does(window, cx)));
    })));
    let (mut visual, _) = testing::open_window(cx, |_, cx| cx.new(|_| draws));
    testing::frames(&mut visual);
    made.take().expect("it was drawn")
}

/// Whether all of `inner` is in `outer`.
fn holds(outer: Area, inner: Area) -> bool {
    inner.x >= outer.x && inner.right <= outer.right && inner.y >= outer.y && inner.bottom <= outer.bottom
}

/// Whether nothing of `one` is over `other`.
fn stands_beside(one: Area, other: Area) -> bool {
    one.right <= other.x || other.right <= one.x || one.bottom <= other.y || other.bottom <= one.y
}

#[gpui_kit::test]
fn the_parts_of_a_window_of_any_shape_stand_beside_each_other(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    cx.update(testing::init);
    // As narrow as the smallest pictures have it, too.
    let plans = while_drawing(cx, |window, cx| {
        let planned = |(style, wide): (Style, f32)| {
            let small = Small {
                place: place(),
                times: ACROSS / wide,
                clock: Clock::default(),
            };
            let look = look(&style, false, cx);
            within(&look, small, &mut Pictures::default(), window, cx, |window, cx| {
                let brush = Brush::new(&look.outfit, window, cx);
                let plan = |at| window::Plan::of(&style, at, &brush, px(8.));
                (plan(Some(style.bar_at())), plan(None), brush.all(), style)
            })
        };
        let of = |wide: f32| shapes().into_iter().map(move |style| (style, wide));
        of(WIDE).chain(of(440.)).map(planned).collect::<Vec<_>>()
    });
    for (plan, bare, all, style) in plans {
        let said = format!("{:?} {:?} {:?} {:?}", style.sidebar, style.sheet, style.tabs, style.bar);
        let rail = Area::at((plan.rail, plan.over), plan.rail_wide, all.high() - plan.over);
        assert!(holds(all, rail) && holds(all, plan.bar), "{said}");
        assert!(holds(all, plan.sheet) && holds(plan.sheet, plan.files), "{said}");
        for part in [plan.bar, plan.files] {
            assert!(stands_beside(rail, part) && part.y >= plan.title, "{said}");
        }
        assert!(stands_beside(plan.files, plan.bar), "{said}");
        assert!(plan.foot > plan.files.bottom && plan.foot < all.bottom, "{said}");
        // Most of the window is its files, whatever stands round them.
        let least = if all.wide() < 500. { 0.3 } else { 0.6 };
        assert!(plan.files.high() > all.high() * least, "{said}");
        assert!(plan.files.wide() > all.wide() * 0.6, "{said}");
        // Without its toolbar they have more of it.
        assert!(holds(all, bare.sheet) && holds(bare.sheet, bare.files), "{said}");
        assert!(bare.files.high() > plan.files.high(), "{said}");
        assert!(bare.foot > bare.files.bottom && bare.foot < all.bottom, "{said}");
    }
}

#[test]
fn the_address_has_room_beside_the_signs() {
    for wide in (440..1000_u16).step_by(20).map(f32::from) {
        let (signs, field) = window::beside_the_signs(wide * 0.33, wide - 109., 24.);
        assert!(signs >= 2 && field.wide() >= 120., "{wide}: {signs}");
        assert!(signs == 4 || wide < 600., "{wide}: {signs}");
    }
}

#[test]
fn two_tabs_and_the_sign_for_another_one_fit_in_their_row() {
    for wide in (250..1200_u16).step_by(10).map(f32::from) {
        let tab = window::tab_of(wide);
        assert!(tab > 100. && tab * 2. + 21. <= wide, "{wide}: {tab}");
    }
    assert!((window::tab_of(460.) - 200.).abs() < 0.01);
}

#[gpui_kit::test]
fn a_picture_keeps_to_its_place(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    cx.update(testing::init);
    let covers = HeadCover::ALL.iter().map(|cover| Style {
        head: Head {
            size: HeadSize::Large,
            cover: *cover,
            ..Head::default()
        },
        sheet: SheetShape::Islands,
        ..Style::default()
    });
    let place = place().dilate(px(0.5));
    for (style, files) in covers
        .zip(
            [Files::List, Files::Tiles, Files::Cover, Files::Stage { far: 20 }]
                .into_iter()
                .cycle(),
        )
        .chain([(Style::default(), Files::Behind), (Style::default(), Files::List)])
    {
        let painted = painted(&style, true, files, cx);
        assert!(!painted.is_empty(), "{files:?}");
        for (seen, quad) in painted {
            let is_seen = seen.size.width > px(0.) && seen.size.height > px(0.);
            assert!(
                !is_seen || place.intersect(&seen) == seen,
                "{files:?} {:?}: {quad:?}",
                style.head.cover
            );
        }
    }
}

#[gpui_kit::test]
fn a_window_has_the_colors_for_the_mode_it_is_shown_in(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    cx.update(testing::init);
    let bars = Color([59, 130, 246]);
    let of = |color: [u8; 3]| Palette {
        window: Some(Color(color).into()),
        drive_bar: Some(bars),
        ..Palette::default()
    };
    let style = Style {
        light: of([250, 240, 200]),
        dark: of([10, 20, 60]),
        ..Style::default()
    };
    for (dark, color) in [(false, 0x00fa_f0c8), (true, 0x000a_143c)] {
        let ground = Background::from(rgb(color));
        let is_there = |(seen, quad): &(Bounds<Pixels>, Quad)| *seen == place() && quad.background == ground;
        let drawn = painted(&style, dark, Files::List, cx);
        assert!(drawn.iter().any(is_there), "{dark}");
        let bar = Background::from(theme::of_color(bars));
        assert!(
            drawn.iter().any(|(_, quad)| quad.background == bar),
            "a drive's bar, {dark}"
        );
    }
}

#[gpui_kit::test]
fn a_window_is_the_other_way_round_in_arabic(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    cx.update(testing::init);
    let style = Style {
        sheet: SheetShape::Joined,
        ..Style::default()
    };
    // Where the largest of its parts is: the sheet with the files.
    let mut sheet = || {
        let painted = painted(&style, false, Files::List, cx);
        let parts = painted
            .into_iter()
            .map(|(seen, _)| seen)
            .filter(|seen| *seen != place());
        let area = |seen: &Bounds<Pixels>| f32::from(seen.size.width) * f32::from(seen.size.height);
        parts
            .max_by(|one, other| area(one).total_cmp(&area(other)))
            .expect("it has parts")
    };
    let read_from_the_left = sheet();
    testing::set_rtl(true);
    let read_from_the_right = sheet();
    testing::set_rtl(false);
    let (all, off) = (place(), read_from_the_left.left() - place().left());
    assert!(
        off > px(100.) && read_from_the_left.right() == all.right(),
        "{read_from_the_left:?}"
    );
    assert_eq!(read_from_the_right.left(), all.left());
    assert_eq!(read_from_the_right.right(), all.right() - off);
}

#[gpui_kit::test]
fn a_line_that_begins_with_a_number_is_read_from_the_side_its_words_are(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    cx.update(testing::init);
    let said = while_drawing(cx, |window, cx| {
        let small = Small {
            place: place(),
            times: 1.,
            clock: Clock::default(),
        };
        let look = look(&Style::default(), false, cx);
        within(&look, small, &mut Pictures::default(), window, cx, |window, cx| {
            let brush = Brush::new(&look.outfit, window, cx);
            let words = Words::of(black());
            let cut = words.clone().within(60.);
            [
                brush.shaped("3 مجلدات · 19 ملفًا".into(), &words).text.clone(),
                brush.shaped("3 folders · 19 files".into(), &words).text.clone(),
                brush.shaped("3 مجلدات · 19 ملفًا".into(), &cut).text.clone(),
            ]
        })
    });
    let [arabic, english, cut] = said;
    assert_eq!(arabic, "\u{202B}3 مجلدات · 19 ملفًا\u{202C}");
    assert_eq!(english, "3 folders · 19 files");
    assert!(cut.starts_with("\u{202B}3 ") && cut.ends_with("…\u{202C}"), "{cut:?}");
}

#[test]
fn a_name_on_a_stage_has_most_of_the_room() {
    let mut before = None;
    for wide in (200..2400_u16).step_by(20).map(f32::from) {
        assert!(shelf(wide) <= wide * 0.46, "{wide}");
        let pages = pages_on_shelf(wide);
        assert!(pages >= before, "a wider stage has room for as many: {wide}");
        before = pages;
    }
    assert_eq!((pages_on_shelf(300.), before), (None, Some(3)));
}
