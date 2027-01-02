//! Tests of what the scenery of a look is made with by hand, on a page of a plugin that may change looks: the picture
//! behind the window, what drifts over it, the day, and the kinds of places.

use super::*;
use crate::components::settings::widgets;
use crate::testing::has_id;
use crate::theme::Tried;
use glint_model::style::craft::blocks::{Block, BlockKind, Chain, Start};
use glint_model::style::craft::{day, specks};
use glint_model::style::{BackdropFx, BackdropPreset, BackdropSource, Drawing, PlaceKind, Source, Style};
use glint_model::wallpaper::Percent;
use gpui_kit::{Modifiers, MouseButton, Pixels, Point, ScrollDelta, ScrollEvent};

/// A page with this one, which hears when the look is another.
pub(super) fn page(kind: &str) -> String {
    format!(r#"[{{"id": "made", "surface": {{"kind": "{kind}"}}}}, {{"id": "changed", "changed": "look"}}]"#)
}

pub(super) fn style(w: &mut World) -> Style {
    w.visual.update(|_, cx| state::settings(cx).style.clone())
}

pub(super) fn change(w: &mut World, change: impl FnOnce(&mut Style)) {
    w.visual.update(|_, cx| state::update(cx, |s| change(&mut s.style)));
    w.settles();
}

/// The code is done with all that it heard.
pub(super) fn rests(w: &mut World, code: &Code) {
    w.settles();
    while code.is_waited_for() {
        code.ends(Ok(()), &mut w.visual);
        w.settles();
    }
}

/// Scrolls the page until all of what is found by `id` is seen.
fn brings(w: &mut World, id: &ElementId) {
    let page = testing::by_id(&mut w.visual, "plugin-page").bounds();
    for _ in 0..4 {
        let bounds = testing::by_id(&mut w.visual, id.clone()).bounds();
        let far = if bounds.top() < page.top() {
            page.top() - bounds.top() + px(20.)
        } else if bounds.bottom() > page.bottom() {
            page.bottom() - bounds.bottom() - px(20.)
        } else {
            return;
        };
        w.visual.simulate_event(ScrollEvent {
            // At the edge, where nothing has a wheel of its own.
            position: point(page.left() + px(3.), page.center().y),
            delta: ScrollDelta::Pixels(point(px(0.), far)),
            ..ScrollEvent::default()
        });
        testing::frames(&mut w.visual);
    }
    panic!("{id:?} is never seen");
}

/// A press on what is found by `id`.
pub(super) fn click(w: &mut World, code: &Code, id: impl Into<ElementId>) {
    let id = id.into();
    brings(w, &id);
    testing::click(&mut w.visual, id);
    rests(w, code);
}

/// A press on the button that is called so in the code.
pub(super) fn button(w: &mut World, code: &Code, slot: &str) {
    click(w, code, widgets::id(&["settings-button", slot]));
}

pub(super) fn key(w: &mut World, code: &Code, key: &str) {
    press(&mut w.visual, key);
    rests(w, code);
}

/// The middle of what is found by `id`, which is seen then.
pub(super) fn middle(w: &mut World, id: impl Into<ElementId>) -> Point<Pixels> {
    let id = id.into();
    brings(w, &id);
    testing::by_id(&mut w.visual, id).bounds().center()
}

/// The pointer takes what is at `from` to `to`, and lets go there.
pub(super) fn drag(w: &mut World, code: &Code, from: Point<Pixels>, to: Point<Pixels>) {
    let (left, none) = (MouseButton::Left, Modifiers::default());
    w.visual.simulate_mouse_down(from, left, none);
    testing::frames(&mut w.visual);
    w.visual.simulate_mouse_move(to, left, none);
    testing::frames(&mut w.visual);
    w.visual.simulate_mouse_up(to, left, none);
    rests(w, code);
}

/// The blocks of the picture behind the window.
fn chain(w: &mut World) -> Option<Chain> {
    match style(w).backdrop?.what {
        BackdropSource::Custom(program) => Chain::of(&program),
        BackdropSource::Preset(_) => None,
    }
}

fn kinds(w: &mut World) -> Vec<BlockKind> {
    let chain = chain(w).expect("it is made of blocks");
    chain.blocks().iter().map(Block::kind).collect()
}

#[gpui_kit::test]
fn the_picture_behind_the_window_is_made_of_blocks_on_a_page(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    let code = w.opens();
    // One that Glint has the steps for isn't made of any: what is begun here takes its place, as strong as it was.
    change(&mut w, |style| {
        style.backdrop = Some(BackdropFx {
            strength: Percent::new(33),
            ..BackdropFx::new(BackdropSource::Preset(BackdropPreset::Aurora))
        });
    });
    code.shows(&page("blocks"), &mut w.visual);
    w.settles();
    assert!(!has_id(&mut w.visual, ("block", 0_usize)));
    click(&mut w, &code, ("block-start", 4_usize));
    assert_eq!(chain(&mut w), Some(Start::Hills.chain()));
    assert_eq!(style(&mut w).backdrop.map(|fx| fx.strength), Some(Percent::new(33)));
    let kept = w.visual.update(|_, cx| cx.global::<Kept>().before.is_some());
    assert!(kept, "the look before it can be brought back");
    // Clouds have two dials: the first one is moved with the keyboard.
    click(&mut w, &code, ("block", 1_usize));
    let clouds = testing::by_id(&mut w.visual, ("block", 1_usize));
    assert_eq!(clouds.label(), Some("Clouds"));
    let dial = middle(&mut w, ("block-dial", 0_usize));
    testing::press_at(&mut w.visual, dial, 1);
    rests(&mut w, &code);
    key(&mut w, &code, "home");
    key(&mut w, &code, "right");
    assert_eq!(chain(&mut w).map(|chain| chain.blocks()[1].dial(0)), Some(2));
    // One more goes after the one that is changed, and is the one that is changed then.
    button(&mut w, &code, "block-add");
    button(&mut w, &code, "block-add-steps");
    let all = [
        BlockKind::Drift,
        BlockKind::Clouds,
        BlockKind::Steps,
        BlockKind::Contours,
        BlockKind::Paint,
    ];
    assert_eq!(kinds(&mut w), all);
    button(&mut w, &code, "block-up");
    assert_eq!(
        kinds(&mut w)[..3],
        [BlockKind::Drift, BlockKind::Steps, BlockKind::Clouds]
    );
    button(&mut w, &code, "block-remove");
    assert_eq!(
        kinds(&mut w),
        [
            BlockKind::Drift,
            BlockKind::Clouds,
            BlockKind::Contours,
            BlockKind::Paint
        ]
    );
    // With the keyboard on a block, an arrow with Alt moves it and Delete takes it away.
    click(&mut w, &code, ("block", 0_usize));
    key(&mut w, &code, "alt-down");
    assert_eq!(kinds(&mut w)[..2], [BlockKind::Clouds, BlockKind::Drift]);
    // Another color is laid on.
    click(&mut w, &code, ("block", 3_usize));
    click(&mut w, &code, ("block-ink", 1_usize));
    assert_eq!(
        chain(&mut w).and_then(|chain| chain.blocks()[3].ink(0)),
        Some(Source::Second)
    );
    // One is dragged to the place of another.
    let (from, to) = (middle(&mut w, ("block", 2_usize)), middle(&mut w, ("block", 0_usize)));
    drag(&mut w, &code, from, to);
    assert_eq!(kinds(&mut w)[0], BlockKind::Contours);
}

#[gpui_kit::test]
fn what_drifts_over_the_window_goes_where_the_arrow_says(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    let code = w.opens();
    code.shows(&page("specks"), &mut w.visual);
    w.settles();
    button(&mut w, &code, "specks-add-snow");
    let snow = specks::Start::Snow.emitter();
    assert_eq!(style(&mut w).emitters.to_vec(), std::slice::from_ref(&snow));
    // The end of the arrow is dragged to the left of the middle: they go that way, and as fast as it is far.
    let tip = middle(&mut w, "specks-tip");
    let (across, down) = specks::tip(snow.velocity);
    let half = f64::from(testing::by_id(&mut w.visual, "specks-round").bounds().size.width / px(2.));
    let part = |part: f64| px(glint_model::num::nearest_f32(part * half));
    let round = tip - point(part(across), part(down));
    drag(&mut w, &code, tip, round - point(part(0.5), px(0.)));
    let (across, down) = style(&mut w).emitters[0].velocity;
    assert!((-520..=-480).contains(&across) && down.abs() <= 10, "{across} {down}");
    key(&mut w, &code, "shift-right");
    assert_eq!(style(&mut w).emitters[0].velocity.0, across + 50);
    // They have up to four colors: one more is chosen, and the one there was isn't any more.
    let inks = |w: &mut World| style(w).emitters[0].inks.iter().count();
    assert_eq!(inks(&mut w), 1);
    click(&mut w, &code, ("specks-ink", 0_usize));
    assert_eq!(inks(&mut w), 2);
    click(&mut w, &code, ("specks-ink", 0_usize));
    assert_eq!(inks(&mut w), 1);
    button(&mut w, &code, "specks-halo");
    click(&mut w, &code, ("specks-shape", 1_usize));
    let changed = style(&mut w).emitters[0].clone();
    assert!(changed.halo && changed.draw.text() == "ring", "{changed:?}");
    // Another kind is another one's: what is changed next is that.
    button(&mut w, &code, "specks-add-embers");
    button(&mut w, &code, "specks-tumble");
    let all = style(&mut w).emitters;
    assert_eq!((all.len(), all[0].tumble, all[1].tumble), (2, false, true));
    button(&mut w, &code, "specks-remove");
    assert_eq!(style(&mut w).emitters.to_vec(), [changed]);
}

#[gpui_kit::test]
fn a_look_goes_with_the_day_on_a_page_and_the_window_is_seen_at_any_time_of_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    let code = w.opens();
    code.shows(&page("day"), &mut w.visual);
    w.settles();
    button(&mut w, &code, "day-begin");
    let minutes = |w: &mut World| {
        let cycle = style(w).cycle.expect("it goes with the day");
        cycle.stops().iter().map(|stop| stop.minute).collect::<Vec<_>>()
    };
    assert_eq!(minutes(&mut w), [390, 720, 1050, 1200, 1380]);
    let seen = |w: &mut World| w.visual.update(|_, cx| theme::tried(cx).minute);
    assert_eq!(
        seen(&mut w),
        Some(390),
        "the window is seen at the time that is changed"
    );
    // The first time is dragged past the second.
    let ends = [0_usize, 4].map(|nth| middle(&mut w, ("day-stop", nth)));
    let hour = (ends[1].x - ends[0].x) * (60. / (1380. - 390.));
    drag(&mut w, &code, ends[0], ends[0] + point(hour * 7., px(0.)));
    assert_eq!(
        (minutes(&mut w), seen(&mut w)),
        (vec![720, 810, 1050, 1200, 1380], Some(810))
    );
    key(&mut w, &code, "left");
    assert_eq!(minutes(&mut w)[1], 805);
    // A press beside them takes the mark there, and one more time is where that is.
    testing::press_at(&mut w.visual, ends[0], 1);
    w.settles();
    let there = seen(&mut w).expect("it is seen at that time");
    assert!(there.abs_diff(390) <= 4, "{there}");
    button(&mut w, &code, "day-add");
    assert_eq!(minutes(&mut w)[0], there);
    assert!(!day::has_room(&style(&mut w).cycle.expect("a day")));
    button(&mut w, &code, "day-remove");
    assert_eq!(minutes(&mut w), [720, 805, 1050, 1200, 1380]);
    // A day goes by, and stops.
    button(&mut w, &code, "day-play");
    let before = seen(&mut w);
    w.visual.executor().advance_clock(Duration::from_secs(2));
    w.settles();
    let after = seen(&mut w);
    assert_ne!(before, after);
    button(&mut w, &code, "day-play");
    // The window is what it is now once the page is another.
    code.shows(r#"["That was the day."]"#, &mut w.visual);
    w.settles();
    assert_eq!(w.visual.update(|_, cx| theme::tried(cx)), Tried::default());
}

#[gpui_kit::test]
fn a_look_is_another_in_a_kind_of_place_that_is_chosen_on_a_page(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    let code = w.opens();
    code.shows(&page("places"), &mut w.visual);
    w.settles();
    let place = PlaceKind::ALL
        .iter()
        .position(|kind| *kind == PlaceKind::Music)
        .expect("it is one");
    click(&mut w, &code, ("place-kind", place));
    let accent = |w: &mut World| w.visual.update(|_, cx| theme::as_color(theme::tokens(cx).primary));
    let everywhere = accent(&mut w);
    button(&mut w, &code, "place-begin");
    let mood = |w: &mut World| style(w).moods.of(PlaceKind::Music).cloned();
    let begun = mood(&mut w).expect("it has a look of its own");
    assert!(begun.accent.is_some() && begun.scene.is_none());
    assert_ne!(accent(&mut w), everywhere, "the window is seen as it is there");
    click(&mut w, &code, ("place-scene", 2_usize));
    assert!(mood(&mut w).is_some_and(|mood| mood.scene.is_some()));
    click(&mut w, &code, ("place-scene", 0_usize));
    assert!(mood(&mut w).is_some_and(|mood| mood.scene.is_none()));
    click(&mut w, &code, ("place-drift", 1_usize));
    assert!(
        mood(&mut w)
            .and_then(|mood| mood.emitters)
            .is_some_and(|specks| specks.is_empty())
    );
    // A drawing that is made for each mode apart can be behind the header, by the one name that it has for both.
    change(&mut w, |style| {
        let lamp = r#"<svg viewBox="0 0 4 4"><circle cx="2" cy="2" r="1"/></svg>"#;
        let lamp = Drawing::read(lamp).expect("a drawing");
        for name in ["lamp-dark", "lamp-light"] {
            style.drawings = style.drawings.with(name, Some(lamp.clone()));
        }
    });
    click(&mut w, &code, ("place-drawing", 1_usize));
    let lamp = testing::by_id(&mut w.visual, ("place-drawing", 1_usize));
    assert_eq!(lamp.label(), Some("lamp"));
    assert!(!has_id(&mut w.visual, ("place-drawing", 2_usize)));
    let behind = mood(&mut w).and_then(|mood| mood.head_drawing);
    assert_eq!(behind.as_deref(), Some("lamp"));
    // Its accent is the look's again, and then nothing is said for such places.
    button(&mut w, &code, "place-forget");
    assert_eq!(accent(&mut w), everywhere);
    button(&mut w, &code, "place-remove");
    assert_eq!(mood(&mut w), None);
    code.shows(r#"["Elsewhere."]"#, &mut w.visual);
    w.settles();
    assert_eq!(w.visual.update(|_, cx| theme::tried(cx)), Tried::default());
}
