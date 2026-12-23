//! A mosaic in a window: where its panes are drawn, and what a press and a drag do.

use super::*;
use crate::testing;
use glint_model::mosaic::{Side, Spot};
use gpui_kit::test::TestWindowExt;
use gpui_kit::{Modifiers, TestAppContext, VisualTestContext, red};
use std::time::Duration;

/// A mosaic of empty panes as a window draws it: it keeps the mosaic, and does to it what it is told.
struct Board {
    hand: MosaicHand,
    mosaic: Mosaic<usize>,
    told: Vec<MosaicEvent>,
}

const PANES: [&str; 4] = ["pane-0", "pane-1", "pane-2", "pane-3"];
const GRIPS: [&str; 4] = ["grip-0", "grip-1", "grip-2", "grip-3"];

impl Render for Board {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let board = cx.entity().downgrade();
        let mut drawn = mosaic(&self.hand, &self.mosaic, move |event, _, cx| {
            board
                .update(cx, |board, cx| {
                    match &event {
                        MosaicEvent::SeamDragged { seam, to, room } => {
                            board.mosaic.drag_seam(seam, *to, room);
                        }
                        MosaicEvent::SeamEvened(seam) => {
                            board.mosaic.even_out_at(seam);
                        }
                        MosaicEvent::Rearranged(mosaic) => board.mosaic = mosaic.clone(),
                        MosaicEvent::SeamReleased => {}
                    }
                    board.told.push(event);
                    cx.notify();
                })
                .ok();
        });
        for pane in self.mosaic.panes() {
            let grip = div().id(GRIPS[pane]).w_full().h(px(40.));
            let grip = self.hand.grip(pane, format!("Pane {pane}"), grip).test_support();
            // Of a color: what has closed is painted once more only if there was anything of it.
            let shows = div().id(PANES[pane]).test_support().size_full().bg(red());
            drawn = drawn.pane(pane, shows.child(grip));
        }
        div().size_full().child(drawn)
    }
}

/// A window of 1000 by 700 that a mosaic of panes 0 to `panes` - 1 fills, side by side.
fn open(cx: &mut TestAppContext, panes: usize) -> (VisualTestContext, Entity<Board>) {
    cx.update(testing::init);
    let mut mosaic = Mosaic::of(0);
    for pane in 1..panes {
        assert!(mosaic.place(pane, &Spot::Edge(Side::End)));
    }
    testing::open_window(cx, |_, cx| {
        cx.new(|_| Board {
            hand: MosaicHand::default(),
            mosaic,
            told: Vec::new(),
        })
    })
}

/// Where pane `pane` is drawn: its left, top, width and height.
fn drawn(cx: &mut VisualTestContext, pane: usize) -> (f32, f32, f32, f32) {
    let bounds = testing::bounds_of(cx, PANES[pane]);
    let Rect { x, y, w, h } = rect_of(bounds);
    (x, y, w, h)
}

fn change(cx: &mut VisualTestContext, board: &Entity<Board>, change: impl FnOnce(&mut Mosaic<usize>)) {
    board.update(cx, |board, cx| {
        change(&mut board.mosaic);
        cx.notify();
    });
    cx.run_until_parked();
}

fn down(cx: &mut VisualTestContext, x: f32, y: f32) {
    cx.simulate_mouse_down(point(px(x), px(y)), MouseButton::Left, Modifiers::default());
}

fn to(cx: &mut VisualTestContext, x: f32, y: f32) {
    cx.simulate_mouse_move(point(px(x), px(y)), MouseButton::Left, Modifiers::default());
}

fn up(cx: &mut VisualTestContext, x: f32, y: f32) {
    cx.simulate_mouse_up(point(px(x), px(y)), MouseButton::Left, Modifiers::default());
}

#[gpui_kit::test]
fn the_panes_fill_the_room_with_a_line_between_them(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut cx, board) = open(cx, 2);
    assert_eq!(drawn(&mut cx, 0), (0., 0., 500., 700.));
    assert_eq!(drawn(&mut cx, 1), (501., 0., 499., 700.));
    assert_eq!(testing::role_of(&mut cx, "Resize the panes"), Some(Role::Splitter));

    change(&mut cx, &board, |mosaic| {
        assert!(mosaic.move_to(1, &Spot::Edge(Side::Top)));
    });
    assert_eq!(drawn(&mut cx, 1), (0., 0., 1000., 350.));
    assert_eq!(drawn(&mut cx, 0), (0., 351., 1000., 349.));

    // A pane with the whole room: the others are not there, to see or to press.
    change(&mut cx, &board, |mosaic| {
        assert!(mosaic.zoom(0));
    });
    assert_eq!(drawn(&mut cx, 0), (0., 0., 1000., 700.));
    assert!(!testing::has_id(&mut cx, PANES[1]));
    assert!(!testing::has_id(&mut cx, "mosaic-seam"));
    change(&mut cx, &board, |mosaic| {
        assert!(mosaic.zoom(0));
    });
    assert_eq!(drawn(&mut cx, 1), (0., 0., 1000., 350.));
}

/// How many panes that have closed are still painted.
fn closing(cx: &VisualTestContext, board: &Entity<Board>) -> usize {
    board.read_with(cx, |board, _| board.hand.0.borrow().closing.len())
}

/// Two lists drawn through each other read as a fault, however short: at every step the panes tile the room.
#[gpui_kit::test]
fn the_panes_take_the_room_of_one_that_closes_from_edge_to_edge(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut cx, board) = open(cx, 3);
    cx.update(|_, cx| cx.set_reduce_motion(false));
    assert_eq!((drawn(&mut cx, 0), drawn(&mut cx, 2).0), ((0., 0., 333., 700.), 667.));
    change(&mut cx, &board, |mosaic| {
        assert!(mosaic.take_out(1));
    });
    let (mut first, mut last) = (333., 667.);
    for _ in 0..200 {
        let (one, two) = (drawn(&mut cx, 0), drawn(&mut cx, 2));
        assert!(one.2 >= first && two.0 <= last && one.2 <= two.0, "{one:?} and {two:?}");
        (first, last) = (one.2, two.0);
        if closing(&cx, &board) == 0 {
            break;
        }
        cx.executor().advance_clock(Duration::from_millis(16));
    }
    assert_eq!((first, last), (500., 501.));
    assert_eq!(closing(&cx, &board), 0, "nothing of it is left");

    // One of two at the window's edge leaves all the room at once: what is seen of it on its way out is not drawn here.
    change(&mut cx, &board, |mosaic| {
        assert!(mosaic.take_out(2));
    });
    assert_eq!(drawn(&mut cx, 0).2, 1000.);
    assert_eq!(closing(&cx, &board), 0);
}

#[gpui_kit::test]
fn the_others_go_to_the_edges_as_a_pane_takes_the_whole_room(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut cx, board) = open(cx, 3);
    drawn(&mut cx, 0);
    cx.update(|_, cx| cx.set_reduce_motion(false));
    change(&mut cx, &board, |mosaic| {
        assert!(mosaic.zoom(1));
    });
    drawn(&mut cx, 1);
    cx.executor().advance_clock(Duration::from_millis(60));
    let (one, two, three) = (drawn(&mut cx, 0), drawn(&mut cx, 1), drawn(&mut cx, 2));
    assert!(two.2 > 340. && two.2 < 990., "on its way: {two:?}");
    // They keep their size, and go with the edges of the one that grows.
    assert_eq!((one.2, three.2), (333., 333.));
    assert!(
        (one.0 + one.2 - two.0).abs() <= 2. && (three.0 - two.0 - two.2).abs() <= 2.,
        "{one:?} {two:?} {three:?}"
    );
}

#[gpui_kit::test]
fn the_mosaic_is_mirrored_where_text_is_read_right_to_left(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut cx, _) = open(cx, 2);
    testing::set_rtl(true);
    let (first, second) = (drawn(&mut cx, 0), drawn(&mut cx, 1));
    testing::set_rtl(false);
    assert_eq!((first, second), ((500., 0., 500., 700.), (0., 0., 499., 700.)));
}

#[gpui_kit::test]
fn a_seam_follows_the_pointer_until_it_is_let_go_of(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut cx, board) = open(cx, 2);
    // A press a little beside the line takes hold of it too.
    down(&mut cx, 503., 300.);
    to(&mut cx, 300., 20.);
    assert_eq!(drawn(&mut cx, 0), (0., 0., 300., 700.));
    assert_eq!(drawn(&mut cx, 1), (301., 0., 699., 700.));
    // Further than a pane can give.
    to(&mut cx, 990., 900.);
    let least = LEAST * 16.;
    assert_eq!(drawn(&mut cx, 1).2, least);
    up(&mut cx, 990., 900.);
    to(&mut cx, 400., 300.);
    assert_eq!(drawn(&mut cx, 1).2, least, "let go of, it stays");
    let told = board.read_with(&cx, |board, _| board.told.clone());
    assert!(matches!(told.first(), Some(MosaicEvent::SeamDragged { to, .. }) if (*to - 300.).abs() < 0.5));
    assert_eq!(told.last(), Some(&MosaicEvent::SeamReleased));
    assert_eq!(
        told.iter().filter(|event| **event == MosaicEvent::SeamReleased).count(),
        1
    );

    // Pressed twice, the two have as much room as each other again.
    let line = drawn(&mut cx, 0).2;
    let seam = point(px(line), px(300.));
    testing::second_click_at(&mut cx, seam);
    assert_eq!(drawn(&mut cx, 1).2, least, "it was pressed once");
    for count in 1..=2 {
        testing::press_at(&mut cx, seam, count);
    }
    assert_eq!(drawn(&mut cx, 0), (0., 0., 500., 700.));
    let told = board.read_with(&cx, |board, _| board.told.clone());
    assert!(matches!(told.last(), Some(MosaicEvent::SeamEvened(_))), "{told:?}");
}

#[gpui_kit::test]
fn a_pane_is_carried_to_another_place_by_its_grip(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut cx, board) = open(cx, 3);
    assert_eq!(drawn(&mut cx, 0), (0., 0., 333., 700.));
    let hand = board.read_with(&cx, |board, _| board.hand.clone());

    down(&mut cx, 100., 20.);
    to(&mut cx, 130., 30.);
    assert!(cx.update(|_, cx| cx.has_active_drag()));
    assert_eq!(hand.carried(), Some(0));
    // The others have its room meanwhile, and its old place is lit: let go of here, it is back there.
    assert!(!testing::has_id(&mut cx, PANES[0]));
    assert_eq!(drawn(&mut cx, 1), (0., 0., 500., 700.));
    assert_eq!(drawn(&mut cx, 2), (501., 0., 499., 700.));
    assert!(!testing::has_id(&mut cx, "mosaic-seam"), "no seam is dragged meanwhile");
    assert_eq!(
        rect_of(testing::bounds_of(&mut cx, "mosaic-landing")),
        Rect::new(8., 8., 317., 684.)
    );

    // Over the far half of the last pane: that half is lit, and is the pane's when it is let go of.
    to(&mut cx, 900., 400.);
    assert_eq!(
        rect_of(testing::bounds_of(&mut cx, "mosaic-landing")),
        Rect::new(759., 8., 233., 684.)
    );
    up(&mut cx, 900., 400.);
    assert_eq!(hand.carried(), None);
    assert!(!testing::has_id(&mut cx, "mosaic-landing"));
    assert_eq!(drawn(&mut cx, 0), (751., 0., 249., 700.));
    assert_eq!(board.read_with(&cx, |board, _| board.mosaic.panes()), [1, 2, 0]);
    let told = board.read_with(&cx, |board, _| board.told.clone());
    assert!(matches!(told.as_slice(), [MosaicEvent::Rearranged(_)]), "{told:?}");

    // Let go of where it came from, nothing is told.
    down(&mut cx, 900., 20.);
    to(&mut cx, 930., 30.);
    assert_eq!(hand.carried(), Some(0));
    up(&mut cx, 930., 30.);
    assert_eq!(drawn(&mut cx, 0), (751., 0., 249., 700.));
    assert_eq!(board.read_with(&cx, |board, _| board.told.len()), 1);
}

#[gpui_kit::test]
fn the_only_pane_is_not_carried(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut cx, board) = open(cx, 1);
    let hand = board.read_with(&cx, |board, _| board.hand.clone());
    down(&mut cx, 100., 20.);
    to(&mut cx, 500., 400.);
    assert_eq!(hand.carried(), None);
    assert_eq!(drawn(&mut cx, 0), (0., 0., 1000., 700.));
    up(&mut cx, 500., 400.);
    assert!(board.read_with(&cx, |board, _| board.told.is_empty()));
}

/// With motion on. The panes are where they belong at once in every other test, as they are where Windows asks for no
/// animations.
#[gpui_kit::test]
fn a_pane_that_comes_in_opens_while_the_others_make_room(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut cx, board) = open(cx, 1);
    cx.update(|_, cx| cx.set_reduce_motion(false));
    assert_eq!(
        drawn(&mut cx, 0),
        (0., 0., 1000., 700.),
        "the first frame has no way to go"
    );

    change(&mut cx, &board, |mosaic| {
        assert!(mosaic.place(1, &Spot::Edge(Side::End)));
    });
    let mut last = 1000.;
    let mut steps = 0;
    loop {
        cx.executor().advance_clock(Duration::from_millis(16));
        let (first, second) = (drawn(&mut cx, 0), drawn(&mut cx, 1));
        // The one that was there is laid out as wide as it is drawn. The one that comes has its full size from the
        // first frame, and its start edge is where the other one ends.
        assert!(first.2 <= last, "{} after {last}", first.2);
        // The line between them opens too: nothing at first, a pixel in the end.
        let line = second.0 - first.2;
        assert!((0. ..=GAP).contains(&line), "{first:?} and {second:?}");
        assert_eq!(second.2, 499., "it has its full width");
        last = first.2;
        steps += 1;
        if first.2 <= 500. {
            break;
        }
        assert!(steps < 200, "still at {last}");
    }
    assert!(steps > 5, "it took its time: {steps} frames");
    // And then it rests: once it is there, no frame asks for another.
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.update(Window::simulate_next_frame);
    cx.update(TestWindowExt::render_frame);
    assert_eq!(cx.update(Window::simulate_next_frame), 0);
    assert_eq!(
        (drawn(&mut cx, 0), drawn(&mut cx, 1)),
        ((0., 0., 500., 700.), (501., 0., 499., 700.))
    );
}
