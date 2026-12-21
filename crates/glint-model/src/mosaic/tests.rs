use super::*;
use proptest::prelude::*;

/// A room of 1200 by 800 with nothing between the panes, where no pane gets under 100.
const ROOM: Room = Room {
    rect: Rect {
        x: 0.0,
        y: 0.0,
        w: 1200.0,
        h: 800.0,
    },
    gap: 0.0,
    least: 100.0,
    rtl: false,
};

/// The same room read right to left.
const RTL: Room = Room { rtl: true, ..ROOM };

/// The mosaic's splits as text: `[1|2]` for panes side by side, `[1/2]` for one above the other.
fn shape(mosaic: &Mosaic<u8>) -> String {
    fn write(node: &Node<u8>, out: &mut String) {
        match node {
            Node::Pane(pane) => out.push_str(&pane.to_string()),
            Node::Split(split) => {
                out.push('[');
                for (index, part) in split.parts.iter().enumerate() {
                    if index > 0 {
                        out.push(if split.axis == Axis::Row { '|' } else { '/' });
                    }
                    write(&part.node, out);
                }
                out.push(']');
            }
        }
    }
    let mut out = String::new();
    write(&mosaic.root, &mut out);
    out
}

/// Each pane with its width and height in [`ROOM`].
fn sizes(mosaic: &Mosaic<u8>) -> Vec<(u8, f32, f32)> {
    let laid = mosaic.laid(&ROOM);
    laid.panes.iter().map(|(pane, rect)| (*pane, rect.w, rect.h)).collect()
}

fn rect_of(mosaic: &Mosaic<u8>, pane: u8, room: &Room) -> Rect {
    mosaic.laid(room).rect_of(pane).expect("the pane is in the mosaic")
}

/// The mosaic of `panes` put one after another at `spots`, starting from pane 1.
fn built(spots: &[(u8, Spot<u8>)]) -> Mosaic<u8> {
    let mut mosaic = Mosaic::of(1);
    for (pane, spot) in spots {
        assert!(mosaic.place(*pane, spot), "{pane} at {spot:?} in {}", shape(&mosaic));
    }
    mosaic
}

/// Panes 1 to `count` side by side, each as wide as the others.
fn columns(count: u8) -> Mosaic<u8> {
    let mut mosaic = Mosaic::of(1);
    for pane in 2..=count {
        assert!(mosaic.place(pane, &Spot::Edge(Side::End)));
    }
    mosaic
}

/// `[1|[[2|3]/4]]`: a row inside a column inside a row.
fn nested() -> Mosaic<u8> {
    built(&[
        (2, Spot::Beside(1, Side::End)),
        (4, Spot::Beside(2, Side::Bottom)),
        (3, Spot::Beside(2, Side::End)),
    ])
}

/// The seam of `mosaic` in `room` that is number `index` among those along `axis`.
fn seam(mosaic: &Mosaic<u8>, room: &Room, axis: Axis, index: usize) -> SeamAt {
    let laid = mosaic.laid(room);
    let mut along = laid.seams.into_iter().filter(|seam| seam.axis == axis);
    along.nth(index).expect("there is such a seam")
}

/// Whether the tree is as small as it can be, with shares that add up.
fn sound<T: Copy + PartialEq>(node: &Node<T>, inside: Option<Axis>) -> bool {
    match node {
        Node::Pane(_) => true,
        Node::Split(split) => {
            let shares: f32 = split.parts.iter().map(|part| part.share).sum();
            split.parts.len() >= 2
                && Some(split.axis) != inside
                && (shares - 1.0).abs() < 1e-3
                && split
                    .parts
                    .iter()
                    .all(|part| part.share > 0.0 && sound(&part.node, Some(split.axis)))
        }
    }
}

#[test]
fn a_pane_beside_the_only_one_takes_half_the_room() {
    let beside = built(&[(2, Spot::Beside(1, Side::End))]);
    assert_eq!(shape(&beside), "[1|2]");
    assert_eq!(sizes(&beside), [(1, 600.0, 800.0), (2, 600.0, 800.0)]);
    let above = built(&[(2, Spot::Beside(1, Side::Top))]);
    assert_eq!(shape(&above), "[2/1]");
    assert_eq!(sizes(&above), [(2, 1200.0, 400.0), (1, 1200.0, 400.0)]);
}

#[test]
fn a_pane_beside_another_takes_half_of_that_ones_room() {
    let mosaic = built(&[(2, Spot::Edge(Side::End)), (3, Spot::Beside(2, Side::Start))]);
    assert_eq!(shape(&mosaic), "[1|3|2]");
    assert_eq!(
        sizes(&mosaic),
        [(1, 600.0, 800.0), (3, 300.0, 800.0), (2, 300.0, 800.0)]
    );
}

#[test]
fn a_pane_between_two_parts_is_one_more_part_of_their_split() {
    let mut mosaic = columns(2);
    let between = seam(&mosaic, &ROOM, Axis::Row, 0).seam;
    assert!(mosaic.place(3, &Spot::Between(between)));
    assert_eq!(shape(&mosaic), "[1|3|2]");
    assert_eq!(
        sizes(&mosaic),
        [(1, 400.0, 800.0), (3, 400.0, 800.0), (2, 400.0, 800.0)]
    );

    // The parts that were there keep how they stand to each other.
    let first = seam(&mosaic, &ROOM, Axis::Row, 0);
    assert!(mosaic.drag_seam(&first.seam, 600.0, &ROOM));
    assert_eq!(
        sizes(&mosaic),
        [(1, 600.0, 800.0), (3, 200.0, 800.0), (2, 400.0, 800.0)]
    );
    let second = seam(&mosaic, &ROOM, Axis::Row, 1).seam;
    assert!(mosaic.place(4, &Spot::Between(second)));
    assert_eq!(shape(&mosaic), "[1|3|4|2]");
    assert_eq!(
        sizes(&mosaic),
        [
            (1, 450.0, 800.0),
            (3, 150.0, 800.0),
            (4, 300.0, 800.0),
            (2, 300.0, 800.0)
        ]
    );

    // Between a pane and a part that holds several, further in.
    let mut mosaic = nested();
    let inner = seam(&mosaic, &ROOM, Axis::Column, 0).seam;
    assert!(mosaic.place(5, &Spot::Between(inner)));
    assert_eq!(shape(&mosaic), "[1|[[2|3]/5/4]]");
    assert_eq!(rect_of(&mosaic, 5, &ROOM), Rect::new(600.0, 267.0, 600.0, 266.0));
}

#[test]
fn a_pane_at_another_side_of_one_splits_only_that_ones_room() {
    let mosaic = built(&[(2, Spot::Beside(1, Side::End)), (3, Spot::Beside(2, Side::Bottom))]);
    assert_eq!(shape(&mosaic), "[1|[2/3]]");
    assert_eq!(
        sizes(&mosaic),
        [(1, 600.0, 800.0), (2, 600.0, 400.0), (3, 600.0, 400.0)]
    );
}

#[test]
fn a_pane_along_a_side_is_as_large_as_a_row_or_a_column_is_on_average() {
    let mut under = columns(2);
    assert!(under.place(3, &Spot::Edge(Side::Bottom)));
    assert_eq!(shape(&under), "[[1|2]/3]");
    assert_eq!(
        sizes(&under),
        [(1, 600.0, 400.0), (2, 600.0, 400.0), (3, 1200.0, 400.0)]
    );

    let mut after = columns(2);
    assert!(after.place(3, &Spot::Edge(Side::End)));
    assert_eq!(shape(&after), "[1|2|3]");
    assert_eq!(sizes(&after), [(1, 400.0, 800.0), (2, 400.0, 800.0), (3, 400.0, 800.0)]);

    // A column beside three columns that share a row with a fourth pane under them.
    let mut wide = columns(3);
    assert!(wide.place(4, &Spot::Edge(Side::Bottom)));
    assert!(wide.place(5, &Spot::Edge(Side::Start)));
    assert_eq!(shape(&wide), "[5|[[1|2|3]/4]]");
    assert_eq!(rect_of(&wide, 5, &ROOM), Rect::new(0.0, 0.0, 300.0, 800.0));
}

#[test]
fn a_pane_is_in_a_mosaic_once_and_only_beside_one_of_its_panes() {
    let mut mosaic = columns(2);
    let before = mosaic.clone();
    assert!(!mosaic.place(2, &Spot::Edge(Side::Top)));
    assert!(!mosaic.place(3, &Spot::Beside(9, Side::Top)));
    assert!(!mosaic.place(3, &Spot::Swap(1)));
    let elsewhere = seam(&nested(), &ROOM, Axis::Column, 0).seam;
    assert!(!mosaic.place(3, &Spot::Between(elsewhere)));
    let second = seam(&columns(3), &ROOM, Axis::Row, 1).seam;
    assert!(!mosaic.place(3, &Spot::Between(second)), "it has one seam");
    assert_eq!(mosaic, before);
    assert_eq!((mosaic.count(), mosaic.panes()), (2, vec![1, 2]));
    assert!(mosaic.has(2) && !mosaic.has(3));
}

#[test]
fn the_panes_left_share_out_the_room_of_one_taken_out() {
    let mut mosaic = columns(3);
    let first = seam(&mosaic, &ROOM, Axis::Row, 0);
    assert!(mosaic.drag_seam(&first.seam, 600.0, &ROOM));
    assert_eq!(
        sizes(&mosaic),
        [(1, 600.0, 800.0), (2, 200.0, 800.0), (3, 400.0, 800.0)]
    );
    assert!(mosaic.take_out(1));
    assert_eq!(shape(&mosaic), "[2|3]");
    assert_eq!(sizes(&mosaic), [(2, 400.0, 800.0), (3, 800.0, 800.0)]);
}

#[test]
fn a_split_left_with_one_part_gives_way_to_it() {
    let mut mosaic = nested();
    assert_eq!(shape(&mosaic), "[1|[[2|3]/4]]");
    // The row of 2 and 3 is all that is left of the column, and becomes part of the row it was in.
    assert!(mosaic.take_out(4));
    assert_eq!(shape(&mosaic), "[1|2|3]");
    assert_eq!(
        sizes(&mosaic),
        [(1, 600.0, 800.0), (2, 300.0, 800.0), (3, 300.0, 800.0)]
    );
    assert!(mosaic.take_out(1) && mosaic.take_out(3));
    assert_eq!(mosaic, Mosaic::of(2));
}

#[test]
fn the_only_pane_stays() {
    let mut mosaic = Mosaic::of(1);
    assert!(!mosaic.take_out(1) && !mosaic.take_out(2));
    assert_eq!(mosaic, Mosaic::of(1));
    assert!(sizes(&mosaic) == [(1, 1200.0, 800.0)] && mosaic.laid(&ROOM).seams.is_empty());
}

#[test]
fn two_panes_change_places() {
    let mut mosaic = built(&[(2, Spot::Beside(1, Side::End)), (3, Spot::Beside(2, Side::Bottom))]);
    assert!(mosaic.swap(1, 3));
    assert_eq!(shape(&mosaic), "[3|[2/1]]");
    assert!(!mosaic.swap(1, 1) && !mosaic.swap(1, 9));
    assert!(mosaic.rename(3, 7) && !mosaic.rename(3, 8) && !mosaic.rename(2, 1));
    assert_eq!(shape(&mosaic), "[7|[2/1]]");
}

#[test]
fn a_pane_moves_to_another_spot_or_stays_where_it_is() {
    let mut mosaic = columns(3);
    assert!(mosaic.move_to(1, &Spot::Beside(3, Side::End)));
    assert_eq!(shape(&mosaic), "[2|3|1]");
    assert_eq!(
        sizes(&mosaic),
        [(2, 600.0, 800.0), (3, 300.0, 800.0), (1, 300.0, 800.0)]
    );
    assert!(mosaic.move_to(1, &Spot::Edge(Side::Top)));
    assert_eq!(shape(&mosaic), "[1/[2|3]]");
    assert!(mosaic.move_to(1, &Spot::Swap(3)));
    assert_eq!(shape(&mosaic), "[3/[2|1]]");

    let before = mosaic.clone();
    assert!(!mosaic.move_to(1, &Spot::Beside(1, Side::Top)));
    assert!(!mosaic.move_to(1, &Spot::Beside(9, Side::Top)));
    assert!(!mosaic.move_to(9, &Spot::Edge(Side::Top)));
    assert_eq!(mosaic, before);
    assert!(!Mosaic::of(1).move_to(1, &Spot::Edge(Side::Top)));
}

#[test]
fn the_room_is_tiled_to_the_pixel() {
    let room = Room {
        rect: Rect::new(20.0, 10.0, 1000.0, 700.0),
        gap: 6.0,
        ..ROOM
    };
    let laid = columns(3).laid(&room);
    let across: Vec<(f32, f32)> = laid.panes.iter().map(|(_, rect)| (rect.x, rect.w)).collect();
    // 988 pixels for three panes: the lines between them are at whole pixels, and the last pane ends with the room.
    assert_eq!(across, [(20.0, 329.0), (355.0, 330.0), (691.0, 329.0)]);
    assert!(laid.panes.iter().all(|(_, rect)| (rect.y, rect.h) == (10.0, 700.0)));
    let seams: Vec<Rect> = laid.seams.iter().map(|seam| seam.rect).collect();
    assert_eq!(
        seams,
        [Rect::new(349.0, 10.0, 6.0, 700.0), Rect::new(685.0, 10.0, 6.0, 700.0)]
    );
    assert_eq!(laid.seams.first().map(SeamAt::middle), Some(352.0));
}

#[test]
fn a_mosaic_is_mirrored_where_text_is_read_right_to_left() {
    let mut mosaic = built(&[(2, Spot::Beside(1, Side::End)), (3, Spot::Beside(2, Side::Bottom))]);
    let row = seam(&mosaic, &ROOM, Axis::Row, 0);
    assert!(mosaic.drag_seam(&row.seam, 900.0, &ROOM));
    assert_eq!(rect_of(&mosaic, 1, &ROOM), Rect::new(0.0, 0.0, 900.0, 800.0));
    assert_eq!(rect_of(&mosaic, 1, &RTL), Rect::new(300.0, 0.0, 900.0, 800.0));
    assert_eq!(rect_of(&mosaic, 2, &RTL), Rect::new(0.0, 0.0, 300.0, 400.0));
    assert_eq!(rect_of(&mosaic, 3, &RTL), Rect::new(0.0, 400.0, 300.0, 400.0));

    // The line between the first pane and the others is where it is seen, and goes where it is dragged to.
    let row = seam(&mosaic, &RTL, Axis::Row, 0);
    assert_eq!((row.middle(), row.reach), (300.0, (100.0, 1100.0)));
    assert!(mosaic.drag_seam(&row.seam, 500.0, &RTL));
    assert_eq!(rect_of(&mosaic, 1, &RTL), Rect::new(500.0, 0.0, 700.0, 800.0));
    assert_eq!(toward(&mosaic.laid(&RTL).panes, 1, Side::End, true), Some(2));
    assert_eq!(toward(&mosaic.laid(&RTL).panes, 1, Side::Start, true), None);
}

#[test]
fn a_seam_goes_as_far_as_the_least_of_the_panes_at_its_sides() {
    let room = Room {
        gap: 8.0,
        least: 200.0,
        ..ROOM
    };
    let mut mosaic = columns(2);
    let line = seam(&mosaic, &room, Axis::Row, 0);
    assert_eq!((line.rect, line.middle()), (Rect::new(596.0, 0.0, 8.0, 800.0), 600.0));
    assert_eq!(line.reach, (204.0, 996.0));
    assert!(mosaic.drag_seam(&line.seam, 50.0, &room));
    assert_eq!(rect_of(&mosaic, 1, &room).w, 200.0);
    assert!(mosaic.drag_seam(&line.seam, 5000.0, &room));
    assert_eq!(rect_of(&mosaic, 2, &room).w, 200.0);

    // A part that holds two panes side by side keeps room for both of them.
    let mut mosaic = nested();
    let line = seam(&mosaic, &room, Axis::Row, 1);
    assert_eq!(line.seam.depth(), 0, "the row of the whole mosaic: {line:?}");
    assert!(mosaic.drag_seam(&line.seam, 5000.0, &room));
    assert_eq!(rect_of(&mosaic, 4, &room).w, 408.0);
    assert_eq!(
        (rect_of(&mosaic, 2, &room).w, rect_of(&mosaic, 3, &room).w),
        (200.0, 200.0)
    );
}

#[test]
fn a_seam_moves_only_the_two_parts_at_its_sides() {
    let mut mosaic = columns(3);
    let first = seam(&mosaic, &ROOM, Axis::Row, 0);
    assert!(mosaic.drag_seam(&first.seam, 200.0, &ROOM));
    assert_eq!(
        sizes(&mosaic),
        [(1, 200.0, 800.0), (2, 600.0, 800.0), (3, 400.0, 800.0)]
    );

    // A seam in a split further in, by its own room.
    let mut mosaic = nested();
    let inner = seam(&mosaic, &ROOM, Axis::Row, 0);
    assert_eq!(inner.rect, Rect::new(900.0, 0.0, 0.0, 400.0));
    assert!(mosaic.drag_seam(&inner.seam, 1000.0, &ROOM));
    assert_eq!(
        sizes(&mosaic),
        [
            (1, 600.0, 800.0),
            (2, 400.0, 400.0),
            (3, 200.0, 400.0),
            (4, 600.0, 400.0)
        ]
    );
}

#[test]
fn a_seam_that_is_not_the_mosaics_moves_nothing() {
    let other = seam(&nested(), &ROOM, Axis::Row, 0);
    let mut mosaic = columns(2);
    let before = mosaic.clone();
    assert!(!mosaic.drag_seam(&other.seam, 300.0, &ROOM));
    assert!(!mosaic.even_out_at(&other.seam));
    // No room at all between the panes' least sizes.
    let tight = Room { least: 700.0, ..ROOM };
    let own = seam(&mosaic, &ROOM, Axis::Row, 0);
    assert!(!mosaic.drag_seam(&own.seam, 300.0, &tight));
    assert!(!mosaic.drag_seam(&own.seam, f32::NAN, &ROOM));
    assert_eq!(mosaic, before);
    let line = seam(&mosaic, &tight, Axis::Row, 0);
    assert_eq!(line.reach, (600.0, 600.0), "it stays where it is");
}

#[test]
fn evening_out_gives_every_pane_as_much_room_as_the_splits_allow() {
    let mut mosaic = nested();
    for (axis, index, to) in [(Axis::Row, 1, 250.0), (Axis::Row, 0, 500.0), (Axis::Column, 0, 650.0)] {
        let line = seam(&mosaic, &ROOM, axis, index);
        assert!(mosaic.drag_seam(&line.seam, to, &ROOM));
    }
    let dragged = mosaic.clone();
    mosaic.even_out();
    // Three columns where there are most, so the lone pane at the start is a third of the width.
    assert_eq!(
        sizes(&mosaic),
        [
            (1, 400.0, 800.0),
            (2, 400.0, 400.0),
            (3, 400.0, 400.0),
            (4, 800.0, 400.0)
        ]
    );

    // At a seam, only for the parts of the split it is in.
    let mut mosaic = dragged;
    let inner = seam(&mosaic, &ROOM, Axis::Row, 0);
    assert!(mosaic.even_out_at(&inner.seam));
    let sizes = sizes(&mosaic);
    assert_eq!(sizes.first(), Some(&(1, 250.0, 800.0)));
    assert_eq!(sizes.get(1).map(|pane| pane.1), sizes.get(2).map(|pane| pane.1));
    assert_eq!(sizes.get(3), Some(&(4, 950.0, 150.0)));
}

#[test]
fn the_next_pane_at_a_side_is_the_one_that_shares_most_of_it() {
    let mut mosaic = built(&[(2, Spot::Beside(1, Side::End)), (3, Spot::Beside(2, Side::Bottom))]);
    let next = |mosaic: &Mosaic<u8>, from, side| toward(&mosaic.laid(&ROOM).panes, from, side, false);
    assert_eq!(
        next(&mosaic, 1, Side::End),
        Some(2),
        "the first of two that share as much"
    );
    assert_eq!(next(&mosaic, 2, Side::Bottom), Some(3));
    assert_eq!(next(&mosaic, 3, Side::Start), Some(1));
    assert_eq!(next(&mosaic, 3, Side::Top), Some(2));
    assert_eq!(next(&mosaic, 1, Side::Start), None);
    assert_eq!(next(&mosaic, 1, Side::Top), None);
    assert_eq!(next(&mosaic, 9, Side::End), None);

    let column = seam(&mosaic, &ROOM, Axis::Column, 0);
    assert!(mosaic.drag_seam(&column.seam, 200.0, &ROOM));
    assert_eq!(next(&mosaic, 1, Side::End), Some(3), "the one with more of the edge");
    // Not a pane further on that way.
    let far = columns(3);
    assert_eq!(next(&far, 1, Side::End), Some(2));
}

#[test]
fn a_pane_held_over_a_mosaic_goes_to_the_side_it_is_nearest() {
    let laid = columns(2).laid(&ROOM);
    let line = laid.seams.first().expect("a seam between the two").seam.clone();
    let under = |x, y| spot_under(&laid, &ROOM, x, y);
    assert_eq!(under(10.0, 400.0), Some(Spot::Edge(Side::Start)));
    assert_eq!(under(600.0, 790.0), Some(Spot::Edge(Side::Bottom)));
    assert_eq!(under(100.0, 400.0), Some(Spot::Beside(1, Side::Start)));
    assert_eq!(under(310.0, 400.0), Some(Spot::Beside(1, Side::End)));
    assert_eq!(under(300.0, 100.0), Some(Spot::Beside(1, Side::Top)));
    assert_eq!(under(300.0, 700.0), Some(Spot::Beside(1, Side::Bottom)));
    assert_eq!(under(700.0, 400.0), Some(Spot::Beside(2, Side::Start)));
    // At the seam, and just off it.
    assert_eq!(under(605.0, 400.0), Some(Spot::Between(line.clone())));
    assert_eq!(under(590.0, 400.0), Some(Spot::Between(line.clone())));
    assert_eq!(under(580.0, 400.0), Some(Spot::Beside(1, Side::End)));
    assert_eq!(under(-1.0, 400.0), None);
    assert_eq!(under(600.0, 800.0), None);

    // A seam is as wide as the gap it is in, and a little more.
    let room = Room { gap: 8.0, ..ROOM };
    let laid = columns(2).laid(&room);
    assert_eq!(spot_under(&laid, &room, 585.0, 400.0), Some(Spot::Between(line)));
    assert_eq!(spot_under(&laid, &room, 583.0, 400.0), Some(Spot::Beside(1, Side::End)));

    // A seam further in is one only as far as it goes.
    let laid = nested().laid(&ROOM);
    let inner = spot_under(&laid, &ROOM, 905.0, 200.0);
    assert!(
        matches!(&inner, Some(Spot::Between(seam)) if seam.depth() == 2),
        "{inner:?}"
    );
    assert_eq!(spot_under(&laid, &ROOM, 905.0, 500.0), Some(Spot::Beside(4, Side::Top)));

    // The only pane has no whole side that isn't its own.
    let alone = Mosaic::of(1).laid(&ROOM);
    assert_eq!(
        spot_under(&alone, &ROOM, 10.0, 400.0),
        Some(Spot::Beside(1, Side::Start))
    );
    assert_eq!(
        spot_under(&alone, &ROOM, 700.0, 400.0),
        Some(Spot::Beside(1, Side::End))
    );

    // Read right to left, the left is the end.
    let laid = columns(2).laid(&RTL);
    assert_eq!(spot_under(&laid, &RTL, 10.0, 400.0), Some(Spot::Edge(Side::End)));
    assert_eq!(spot_under(&laid, &RTL, 100.0, 400.0), Some(Spot::Beside(2, Side::End)));
}

#[test]
fn the_other_panes_have_the_room_of_one_that_is_carried() {
    let mut mosaic = columns(3);
    let first = seam(&mosaic, &ROOM, Axis::Row, 0);
    assert!(mosaic.drag_seam(&first.seam, 600.0, &ROOM));
    assert!(mosaic.zoom(2));
    let mut carry = Carry::of(&mosaic, 1).expect("one of three panes");
    assert_eq!((carry.pane(), carry.spot(), carry.from().zoomed()), (1, None, None));
    assert_eq!(sizes(carry.rest()), [(2, 400.0, 800.0), (3, 800.0, 800.0)]);
    let home = Some(Rect::new(0.0, 0.0, 600.0, 800.0));
    assert_eq!((carry.would(), carry.landing(&ROOM)), (carry.from(), home));

    // Until the pointer leaves its old place, the pane is still there: over what is the end of the next pane now too.
    for x in [10.0, 100.0, 300.0, 590.0] {
        assert!(!carry.over(x, 400.0, &ROOM), "nothing new at {x}");
        assert_eq!(
            (carry.spot(), carry.would(), carry.landing(&ROOM)),
            (None, carry.from(), home)
        );
    }
    // Once it has, that place is like any other. Back between the panes it was between, the pane has its old share.
    assert!(carry.over(700.0, 60.0, &ROOM));
    assert_eq!(shape(carry.would()), "[2|[1/3]]");
    for x in [10.0, 100.0] {
        carry.over(x, 400.0, &ROOM);
        assert_eq!(
            (carry.spot(), carry.would(), carry.landing(&ROOM)),
            (None, carry.from(), home)
        );
    }

    // The half of a pane that it is held over.
    assert!(carry.over(300.0, 400.0, &ROOM));
    assert_eq!(carry.spot(), Some(&Spot::Beside(2, Side::End)));
    assert_eq!(shape(carry.would()), "[2|1|3]");
    assert_eq!(carry.landing(&ROOM), Some(Rect::new(200.0, 0.0, 200.0, 800.0)));
    assert!(!carry.over(310.0, 420.0, &ROOM), "the same spot");
    assert!(carry.over(900.0, 700.0, &ROOM));
    assert_eq!(shape(carry.would()), "[2|[3/1]]");
    assert_eq!(carry.landing(&ROOM), Some(Rect::new(400.0, 400.0, 800.0, 400.0)));

    // Between two panes, and along a whole side.
    assert!(carry.over(400.0, 400.0, &ROOM));
    assert_eq!(shape(carry.would()), "[2|1|3]");
    assert_eq!(carry.landing(&ROOM), Some(Rect::new(267.0, 0.0, 400.0, 800.0)));
    assert!(carry.over(1190.0, 400.0, &ROOM));
    assert_eq!(carry.spot(), Some(&Spot::Edge(Side::End)));
    assert_eq!(carry.landing(&ROOM), Some(Rect::new(800.0, 0.0, 400.0, 800.0)));
    assert!(carry.over(600.0, 10.0, &ROOM));
    assert_eq!(shape(carry.would()), "[1/[2|3]]");
    assert_eq!(carry.landing(&ROOM), Some(Rect::new(0.0, 0.0, 1200.0, 400.0)));

    // Let go of outside the mosaic, it is back where it was.
    assert!(carry.over(-20.0, 400.0, &ROOM));
    assert_eq!(
        (carry.spot(), carry.would(), carry.landing(&ROOM)),
        (None, carry.from(), home)
    );

    assert_eq!(Carry::of(&Mosaic::of(1), 1), None);
    assert_eq!(Carry::of(&mosaic, 9), None);
}

#[test]
fn something_new_is_held_over_a_mosaic_whose_panes_stay() {
    let mut mosaic = columns(2);
    assert!(mosaic.zoom(2));
    let mut carry = Carry::new_to(&mosaic, 7);
    assert_eq!((carry.pane(), carry.spot(), carry.landing(&ROOM)), (7, None, None));
    assert_eq!(sizes(carry.rest()), [(1, 600.0, 800.0), (2, 600.0, 800.0)]);
    assert!(carry.over(500.0, 780.0, &ROOM));
    assert_eq!(shape(carry.would()), "[[1|2]/7]", "along the side of the window");
    assert!(carry.over(300.0, 700.0, &ROOM));
    assert_eq!(shape(carry.would()), "[[1/7]|2]");
    assert_eq!(carry.landing(&ROOM), Some(Rect::new(0.0, 400.0, 600.0, 400.0)));
    assert_eq!(shape(carry.rest()), "[1|2]", "nothing moves until it lands");
    // It has no place to go back to: over none of them it lands nowhere.
    assert!(carry.over(-5.0, 10.0, &ROOM));
    assert_eq!((carry.spot(), carry.landing(&ROOM)), (None, None));
    // The spot can come from elsewhere, as from a small picture of the mosaic.
    assert!(carry.put(Some(Spot::Edge(Side::Start))));
    assert!(!carry.put(Some(Spot::Edge(Side::Start))));
    assert_eq!(shape(carry.would()), "[7|1|2]");
    assert!(carry.put(Some(Spot::Beside(9, Side::Top))), "there is no such pane");
    assert_eq!((carry.spot(), carry.landing(&ROOM)), (None, None));
}

#[test]
fn the_panes_are_laid_out_all_at_once() {
    use Arrangement::{Columns, Grid, MainAndStack, Rows, Spiral};
    let arranged = |how, main| {
        let mut mosaic = columns(5);
        mosaic.arrange(how, main);
        assert_eq!(mosaic.arrangement(), Some(how));
        mosaic
    };
    assert_eq!(shape(&arranged(Columns, None)), "[1|2|3|4|5]");
    assert_eq!(shape(&arranged(Rows, None)), "[1/2/3/4/5]");
    assert_eq!(shape(&arranged(Grid, None)), "[[1|2|3]/[4|5]]");
    assert_eq!(shape(&arranged(Spiral, None)), "[1|[2/[3|[4/5]]]]");
    let of_count = |how: Arrangement, panes| shape(&how.mosaic(panes).map(|pane| u8::try_from(pane).unwrap_or(9)));
    assert_eq!(of_count(Spiral, 3), "[0|[1/2]]");
    assert_eq!(of_count(Grid, 0), "0", "one pane at least");
    assert_eq!(shape(&arranged(Columns, Some(3))), "[3|1|2|4|5]");
    let main = arranged(MainAndStack, Some(4));
    assert_eq!(shape(&main), "[4|[1/2/3/5]]");
    assert_eq!(rect_of(&main, 4, &ROOM), Rect::new(0.0, 0.0, 720.0, 800.0));
    assert_eq!(rect_of(&main, 5, &ROOM), Rect::new(720.0, 600.0, 480.0, 200.0));
    let spiral = arranged(Spiral, None);
    assert_eq!(rect_of(&spiral, 3, &ROOM), Rect::new(600.0, 400.0, 300.0, 400.0));

    let mut pair = columns(2);
    pair.arrange(MainAndStack, None);
    assert_eq!(sizes(&pair), [(1, 600.0, 800.0), (2, 600.0, 800.0)]);
    assert_eq!(pair.arrangement(), Some(Columns), "the first that it is");
    assert_eq!(nested().arrangement(), None);

    assert_eq!(Arrangement::for_count(0), [Columns]);
    assert_eq!(Arrangement::for_count(1), [Columns]);
    assert_eq!(Arrangement::for_count(2), [Columns, Rows]);
    assert_eq!(Arrangement::for_count(3), [Columns, Rows, Grid, MainAndStack]);
    assert_eq!(Arrangement::for_count(4), Arrangement::ALL);
    assert_eq!(Arrangement::for_count(9), [Columns, Rows, Grid, MainAndStack, Spiral]);
}

#[test]
fn a_mosaic_is_saved_and_read_back() {
    let mosaic = built(&[(2, Spot::Beside(1, Side::End)), (3, Spot::Beside(2, Side::Bottom))]);
    let numbered = mosaic.map(|pane| usize::from(pane - 1));
    let saved = numbered.saved();
    let json = serde_json::to_string(&saved).expect("it is plain data");
    assert_eq!(
        json,
        r#"{"row":[[0.5,{"pane":0}],[0.5,{"column":[[0.5,{"pane":1}],[0.5,{"pane":2}]]}]]}"#
    );
    let read: Saved = serde_json::from_str(&json).expect("what was written");
    assert_eq!(Mosaic::from_saved(&read, 3), Some(numbered));

    let reads = |json: &str, panes| {
        let saved: Saved = serde_json::from_str(json).expect("a saved mosaic");
        Mosaic::from_saved(&saved, panes).map(|mosaic| shape(&mosaic.map(|pane| u8::try_from(pane + 1).unwrap_or(0))))
    };
    assert_eq!(reads(r#"{"pane":0}"#, 1).as_deref(), Some("1"));
    assert_eq!(reads(r#"{"row":[[1,{"pane":0}]]}"#, 1).as_deref(), Some("1"));
    // Splits the same way inside each other are one split, and shares that are none are even ones.
    let odd = r#"{"row":[[0,{"pane":1}],[-3,{"row":[[2,{"pane":0}],[2,{"pane":2}]]}]]}"#;
    assert_eq!(reads(odd, 3).as_deref(), Some("[2|1|3]"));
    let saved: Saved = serde_json::from_str(odd).expect("a saved mosaic");
    let read = Mosaic::from_saved(&saved, 3).expect("a mosaic");
    assert!(sound(&read.root, None));
    // A pane too many, one missing, one twice, a split of nothing.
    assert_eq!(reads(r#"{"pane":1}"#, 1), None);
    assert_eq!(reads(r#"{"pane":0}"#, 2), None);
    assert_eq!(reads(r#"{"row":[[1,{"pane":0}],[1,{"pane":0}]]}"#, 2), None);
    assert_eq!(reads(r#"{"column":[]}"#, 0), None);
    // Splits inside each other, one part each: thirty of them are read, and more than any window has room for aren't.
    let mut deep = String::from(r#"{"pane":0}"#);
    for depth in 1..=17 {
        deep = format!(r#"{{"row":[[1,{{"column":[[1,{deep}]]}}]]}}"#);
        assert_eq!(reads(&deep, 1).is_some(), depth <= 16, "{} splits", depth * 2);
    }
}

#[test]
fn a_pane_has_the_whole_room_until_the_mosaic_changes() {
    let mut mosaic = columns(2);
    assert!(mosaic.zoom(1));
    assert_eq!(mosaic.zoomed(), Some(1));
    assert_eq!(
        sizes(&mosaic),
        [(1, 600.0, 800.0), (2, 600.0, 800.0)],
        "the others wait"
    );
    assert!(mosaic.rename(1, 5));
    assert_eq!(mosaic.zoomed(), Some(5));
    assert!(mosaic.zoom(5));
    assert_eq!(mosaic.zoomed(), None);

    let changes: [fn(&mut Mosaic<u8>) -> bool; 5] = [
        |mosaic| mosaic.place(3, &Spot::Edge(Side::Top)),
        |mosaic| mosaic.take_out(2),
        |mosaic| mosaic.swap(5, 2),
        |mosaic| mosaic.move_to(2, &Spot::Beside(5, Side::Top)),
        |mosaic| {
            mosaic.arrange(Arrangement::Rows, None);
            true
        },
    ];
    for change in changes {
        let mut mosaic = mosaic.clone();
        assert!(mosaic.zoom(2) && change(&mut mosaic));
        assert_eq!(mosaic.zoomed(), None);
    }
    assert!(!mosaic.zoom(9) && !Mosaic::of(1).zoom(1));
}

#[test]
fn a_pane_opens_from_the_line_between_the_panes_it_comes_between() {
    let beside = columns(2);
    assert_eq!(beside.opens_from(2, &ROOM), Some(Rect::new(1200.0, 0.0, 0.0, 800.0)));
    assert_eq!(beside.opens_from(1, &ROOM), Some(Rect::new(0.0, 0.0, 0.0, 800.0)));
    assert_eq!(beside.opens_from(2, &RTL), Some(Rect::new(0.0, 0.0, 0.0, 800.0)));
    // Where the two others met while they had the room to themselves.
    let mut between = columns(2);
    let line = seam(&between, &ROOM, Axis::Row, 0).seam;
    assert!(between.place(3, &Spot::Between(line)));
    assert_eq!(between.opens_from(3, &ROOM), Some(Rect::new(600.0, 0.0, 0.0, 800.0)));
    // Under a pane, from that pane's foot.
    let under = built(&[(2, Spot::Edge(Side::End)), (3, Spot::Beside(2, Side::Bottom))]);
    assert_eq!(under.opens_from(3, &ROOM), Some(Rect::new(600.0, 800.0, 600.0, 0.0)));
    assert_eq!(under.opens_from(2, &ROOM), Some(Rect::new(600.0, 0.0, 600.0, 0.0)));
    assert_eq!(
        under,
        built(&[(2, Spot::Edge(Side::End)), (3, Spot::Beside(2, Side::Bottom))]),
        "nothing changed"
    );
    assert_eq!(Mosaic::of(1).opens_from(1, &ROOM), None);
    assert_eq!(under.opens_from(9, &ROOM), None);
}

#[test]
fn a_pane_alone_has_all_the_room_and_the_others_are_at_the_edges_they_are_beyond() {
    // [1|[2/3]|4]
    let mut mosaic = columns(3);
    assert!(mosaic.rename(3, 4) && mosaic.place(3, &Spot::Beside(2, Side::Bottom)));
    let alone = mosaic.alone(3).expect("one of several");
    assert!(alone.same_shape(&mosaic));
    let rects: Vec<Rect> = [3, 1, 2, 4].map(|pane| rect_of(&alone, pane, &ROOM)).to_vec();
    assert_eq!(
        rects,
        [
            Rect::new(0.0, 0.0, 1200.0, 800.0),
            Rect::new(0.0, 0.0, 0.0, 800.0),
            Rect::new(0.0, 0.0, 1200.0, 0.0),
            Rect::new(1200.0, 0.0, 0.0, 800.0),
        ]
    );
    assert_eq!((mosaic.alone(9), Mosaic::of(1).alone(1)), (None, None));
}

#[test]
fn a_pane_is_given_a_share_of_its_split() {
    let mut mosaic = columns(3);
    assert!(mosaic.share_of(1).is_some_and(|share| (share - 1.0 / 3.0).abs() < 1e-5));
    assert!(mosaic.set_share_of(1, 0.5));
    assert_eq!(
        sizes(&mosaic),
        [(1, 600.0, 800.0), (2, 300.0, 800.0), (3, 300.0, 800.0)]
    );
    // No more than all but a twentieth, and no less than a twentieth.
    assert!(mosaic.set_share_of(3, 7.0) && mosaic.set_share_of(2, -1.0));
    let sizes = sizes(&mosaic);
    assert_eq!(sizes.get(1), Some(&(2, 60.0, 800.0)));
    assert!(mosaic.share_of(2).is_some_and(|share| (share - 0.05).abs() < 1e-5));

    // A pane further in has its share of the split it is a part of.
    let mut mosaic = nested();
    assert!(mosaic.set_share_of(4, 0.25));
    assert_eq!(rect_of(&mosaic, 4, &ROOM), Rect::new(600.0, 600.0, 600.0, 200.0));
    let before = mosaic.clone();
    assert!(!mosaic.set_share_of(9, 0.5) && !mosaic.set_share_of(1, f32::NAN));
    assert!(!Mosaic::of(1).set_share_of(1, 0.5));
    assert_eq!((mosaic.share_of(9), Mosaic::of(1).share_of(1)), (None, None));
    assert_eq!(mosaic, before);
}

#[test]
fn a_mosaic_is_put_in_the_place_of_a_pane_and_taken_out_again() {
    let mut mosaic = columns(2);
    let mut inside = Mosaic::of(2);
    assert!(inside.place(5, &Spot::Edge(Side::Bottom)) && inside.place(6, &Spot::Edge(Side::End)));
    assert!(inside.zoom(5));
    assert!(mosaic.graft(2, &inside));
    // Rows side by side in a row are one row.
    assert_eq!(shape(&mosaic), "[1|[2/5]|6]");
    assert_eq!(
        (rect_of(&mosaic, 1, &ROOM).w, rect_of(&mosaic, 6, &ROOM).w),
        (600.0, 300.0)
    );
    assert_eq!(mosaic.zoomed(), Some(5));

    let back = mosaic.only(|pane| pane != 1).expect("three of the four");
    assert_eq!((shape(&back).as_str(), back.zoomed()), ("[[2/5]|6]", Some(5)));
    assert!(back.same_shape(&inside));
    let one = mosaic.only(|pane| pane == 1).expect("one of the four");
    assert_eq!((one, mosaic.only(|_| false)), (Mosaic::of(1), None));

    let before = mosaic.clone();
    assert!(!mosaic.graft(9, &Mosaic::of(7)), "no such pane");
    assert!(!mosaic.graft(1, &Mosaic::of(6)), "there already");
    assert_eq!(mosaic, before);
}

#[test]
fn a_pane_lies_along_a_whole_side_or_none() {
    let row = columns(3);
    assert_eq!(
        (row.along(1), row.along(2), row.along(3)),
        (Some(Side::Start), None, Some(Side::End))
    );
    let stacked = built(&[(2, Spot::Edge(Side::Bottom))]);
    assert_eq!(
        (stacked.along(1), stacked.along(2)),
        (Some(Side::Top), Some(Side::Bottom))
    );
    // A pane further in shares its side with another.
    let nested = nested();
    assert_eq!(
        (nested.along(1), nested.along(4), nested.along(2)),
        (Some(Side::Start), None, None)
    );
    assert_eq!((Mosaic::of(1).along(1), row.along(9)), (None, None));
}

#[test]
fn more_panes_than_there_is_room_for_stay_in_the_room() {
    let room = Room { gap: 4.0, ..ROOM };
    // Each has half of what the ones before it left: the last of forty have nothing, and neither have the gaps there.
    let laid = Arrangement::Spiral.mosaic(40).laid(&room);
    assert_eq!((laid.panes.len(), laid.seams.len()), (40, 39));
    for (pane, rect) in laid.panes {
        assert!(
            rect.w >= 0.0 && rect.h >= 0.0 && rect.right() <= 1200.0 && rect.bottom() <= 800.0,
            "{pane} is at {rect:?}"
        );
    }
}

#[test]
fn a_pane_is_at_the_start_or_the_end_of_another_or_over_it() {
    // [1|[2/3]]
    let mut mosaic = columns(2);
    assert!(mosaic.place(3, &Spot::Beside(2, Side::Bottom)));
    assert_eq!(
        (mosaic.across_from(1, 3), mosaic.across_from(3, 1)),
        (Some(Side::End), Some(Side::Start))
    );
    assert_eq!((mosaic.across_from(2, 3), mosaic.across_from(2, 9)), (None, None));
}

#[test]
fn a_rectangle_knows_its_edges() {
    let rect = Rect::new(10.0, 20.0, 100.0, 50.0);
    assert_eq!((rect.right(), rect.bottom()), (110.0, 70.0));
    assert!(rect.has(10.0, 20.0) && !rect.has(110.0, 20.0) && !rect.has(10.0, 70.0));
    assert_eq!(
        (rect.away(50.0, 30.0), rect.away(0.0, 30.0), rect.away(113.0, 74.0)),
        (0.0, 10.0, 5.0)
    );
    assert_eq!(
        rect.toward(Rect::new(30.0, 0.0, 200.0, 50.0), 0.5),
        Rect::new(20.0, 10.0, 150.0, 50.0)
    );
    assert_eq!((Axis::Row.across(), Axis::Column.across()), (Axis::Column, Axis::Row));
    for side in Side::ALL {
        assert_eq!(side.opposite().opposite(), side);
        assert_eq!(side.opposite().axis(), side.axis());
        assert_eq!(side.mirrored() == side, side.axis() == Axis::Column);
    }
}

/// One thing done to a mosaic, by numbers that are fitted to what it has.
#[derive(Debug, Clone, Copy)]
struct Step {
    what: u8,
    pane: usize,
    other: usize,
    side: usize,
    to: f32,
}

fn any_steps() -> impl Strategy<Value = Vec<Step>> {
    let step =
        (0..11u8, 0..64usize, 0..64usize, 0..4usize, -50.0..1300.0f32).prop_map(|(what, pane, other, side, to)| Step {
            what,
            pane,
            other,
            side,
            to,
        });
    proptest::collection::vec(step, 1..40)
}

/// Does `step` to `mosaic`. `next` is the number of the next new pane.
fn take(step: Step, mosaic: &mut Mosaic<u8>, next: &mut u8, room: &Room) {
    let panes = mosaic.panes();
    let pick = |number: usize| panes.get(number % panes.len()).copied().unwrap_or(1);
    let side = Side::ALL.get(step.side).copied().unwrap_or(Side::End);
    let (pane, other) = (pick(step.pane), pick(step.other));
    let seams = mosaic.laid(room).seams;
    let line = seams.get(step.other % seams.len().max(1));
    match step.what {
        0..=2 if *next < 40 => {
            let spot = match (step.what, line) {
                (0, _) | (_, None) => Spot::Beside(pane, side),
                (1, _) => Spot::Edge(side),
                (_, Some(line)) => Spot::Between(line.seam.clone()),
            };
            assert!(mosaic.place(*next, &spot), "{spot:?} in {}", shape(mosaic));
            *next += 1;
        }
        3 => {
            mosaic.take_out(pane);
        }
        4 => {
            mosaic.swap(pane, other);
        }
        5 => {
            mosaic.move_to(pane, &Spot::Beside(other, side));
        }
        6 => {
            mosaic.move_to(pane, &Spot::Edge(side));
        }
        7 => {
            if let Some(line) = line {
                mosaic.drag_seam(&line.seam, step.to, room);
            }
        }
        8 => {
            let how = Arrangement::ALL
                .get(step.other % 5)
                .copied()
                .unwrap_or(Arrangement::Grid);
            mosaic.arrange(how, Some(pane));
        }
        9 => {
            if let Some(mut carry) = Carry::of(mosaic, pane) {
                carry.over(step.to, nearest_f32(step.other) * 12.0, room);
                *mosaic = carry.would().clone();
            }
        }
        _ => mosaic.even_out(),
    }
}

proptest! {
    /// Whatever is done to it, a mosaic stays a tree as small as it can be, of panes that are each there once, and
    /// they tile the room: none outside it, none over another, and nothing left over where there are no gaps.
    #[test]
    fn a_mosaic_stays_sound_and_tiles_its_room(steps in any_steps(), gap in 0..3u8, rtl in any::<bool>()) {
        let room = Room { gap: f32::from(gap) * 4.0, least: 40.0, rtl, ..ROOM };
        let (mut mosaic, mut next) = (Mosaic::of(1), 2);
        for step in steps {
            take(step, &mut mosaic, &mut next, &room);
            prop_assert!(sound(&mosaic.root, None), "{step:?} left {}", shape(&mosaic));
            let panes = mosaic.panes();
            prop_assert_eq!(panes.len(), mosaic.count());
            prop_assert!(panes.iter().enumerate().all(|(at, pane)| !panes[..at].contains(pane)));

            let laid = mosaic.laid(&room);
            prop_assert_eq!(laid.panes.len(), panes.len());
            prop_assert_eq!(laid.seams.len(), panes.len() - 1);
            for (at, (_, rect)) in laid.panes.iter().enumerate() {
                prop_assert!(rect.x >= 0.0 && rect.y >= 0.0 && rect.right() <= 1200.0 && rect.bottom() <= 800.0);
                prop_assert!(rect.w >= 0.0 && rect.h >= 0.0);
                for (_, other) in &laid.panes[..at] {
                    let apart = rect.x >= other.right() || other.x >= rect.right() || rect.y >= other.bottom() || other.y >= rect.bottom();
                    prop_assert!(apart, "{rect:?} over {other:?} in {}", shape(&mosaic));
                }
            }
            if gap == 0 {
                let covered: f32 = laid.panes.iter().map(|(_, rect)| rect.w * rect.h).sum();
                prop_assert!((covered - 1200.0 * 800.0).abs() < 1.0, "{covered} of {}", shape(&mosaic));
            }

            let numbered = mosaic.map(|pane| panes.iter().position(|here| *here == pane).unwrap_or(0));
            let read = Mosaic::from_saved(&numbered.saved(), panes.len());
            prop_assert!(read.is_some_and(|read| read.same_shape(&numbered)));
        }
    }
}
