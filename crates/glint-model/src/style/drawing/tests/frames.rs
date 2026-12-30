//! A drawing that is a frame: it says where its middle is, and that is nothing to see.

use super::*;

/// A square with a line round it, for a frame to be.
const SQUARE: &str = r##"<rect width="24" height="24" fill="#102030" stroke="#405060"/>"##;

#[test]
fn a_rectangle_called_slice_says_where_the_middle_of_a_frame_is() {
    let frame = read(&framed(&format!(
        r#"{SQUARE}<rect id="slice" x="6" y="3" width="12" height="18"/>"#
    )));
    let slice = frame.slice().unwrap();
    assert_eq!(
        (slice.start, slice.top, slice.end, slice.bottom),
        (2500, 1250, 2500, 1250)
    );
    assert!(!slice.tiles);
    assert_eq!(slice.edges(96., 48.), [24., 6., 24., 6.]);
    assert!(
        frame
            .text()
            .contains(r#"<rect id="slice" x="6" y="3" width="12" height="18"/>"#)
    );
    check(frame.text());
    // It is nothing to see: what is drawn has it no more.
    let drawn = frame.svg(None, Color::WHITE, |_| Color::BLACK);
    assert!(!drawn.contains("slice") && drawn.contains("#102030"), "{drawn}");
    assert_eq!(read(frame.text()), frame, "from its own text");
    // One that says nothing of it is no frame.
    assert_eq!(read(&framed(SQUARE)).slice(), None);
}

#[test]
fn the_middle_is_told_in_the_drawings_own_measure() {
    let said = |slice: &str| read(&framed(&format!("{SQUARE}{slice}"))).slice();
    // In hundredths, from a layer's name, and repeated.
    let tiled = said(r#"<rect inkscape:label="Slice" x="25%" y="25%" width="50%" height="50%" data-repeat="TILE"/>"#);
    let tiled = tiled.unwrap();
    assert_eq!(
        (tiled.start, tiled.top, tiled.end, tiled.bottom, tiled.tiles),
        (2500, 2500, 2500, 2500, true)
    );
    let stretched = said(r#"<rect id="slice" width="12" height="12" data-repeat="stretch" fill="red" opacity="0"/>"#);
    assert_eq!(
        stretched.map(|slice| (slice.start, slice.end, slice.tiles)),
        Some((0, 5000, false))
    );
    // The first counts, and what is past the drawing's edge is at its edge.
    let two = said(r#"<rect id="slice" x="6" y="6" width="6" height="6"/><rect id="slice" width="1" height="1"/>"#);
    assert_eq!(two.map(|slice| slice.start), Some(2500));
    let wide = said(r#"<rect id="slice" x="-6" y="6" width="60" height="6"/>"#);
    assert_eq!(wide.map(|slice| (slice.start, slice.end)), Some((0, 0)));
    // Where the drawing begins somewhere else, so does the count.
    let moved =
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="10 10 20 20"><rect x="10" y="10" width="20" height="20"/>"#;
    let moved = read(&format!(
        r#"{moved}<rect id="slice" x="15" y="12" width="10" height="16"/></svg>"#
    ));
    let slice = moved.slice().unwrap();
    assert_eq!(
        (slice.start, slice.top, slice.end, slice.bottom),
        (2500, 1000, 2500, 1000)
    );
}

#[test]
fn what_would_move_the_middle_makes_no_frame() {
    let said = |slice: &str| read(&framed(&format!("{SQUARE}{slice}"))).slice();
    // In a group that is moved, hidden, or without a size.
    for none in [
        r#"<g transform="translate(4 4)"><rect id="slice" x="6" y="6" width="6" height="6"/></g>"#,
        r#"<g><rect id="slice" x="6" y="6" width="6" height="6"/></g>"#,
        r#"<rect id="slice" x="6" y="6" width="6" height="6" display="none"/>"#,
        r#"<rect id="slice" x="6" y="6"/>"#,
        r#"<circle id="slice" r="4"/>"#,
        r#"<rect id="slices" x="6" y="6" width="6" height="6" fill="none"/>"#,
    ] {
        assert_eq!(said(none), None, "{none}");
    }
    // A drawing that has nothing but one shows nothing.
    assert_eq!(
        refused(r#"<rect id="slice" width="6" height="6"/>"#),
        DrawingError::Empty
    );
    // What it says beside where it is, is left out.
    let kept = kept(&format!(
        r##"{SQUARE}<rect id="slice" x="6" width="6" height="6" transform="scale(2)" fill="#ff0000" rx="2"/>"##
    ));
    assert!(
        kept.ends_with(r#"<rect id="slice" x="6" width="6" height="6"/>"#),
        "{kept}"
    );
}
