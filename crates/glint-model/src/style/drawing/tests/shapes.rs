//! The shapes of a drawing and what is said of them: numbers, lengths, lines and transforms.

use super::*;

/// What is left of what `shape` says, which is an element without its brackets. It gets a color, so that nothing else
/// says one for it.
fn shape(shape: &str) -> String {
    let text = kept(&format!(r##"<{shape} fill="#123456"/>"##));
    let text = text.strip_prefix('<').unwrap();
    text.strip_suffix(r##" fill="#123456"/>"##).unwrap().to_owned()
}

/// Whether anything is left of `shape`, which is an element without its brackets.
fn is_left(shape: &str) -> bool {
    match Drawing::read(&framed(&format!("<{shape}/>"))) {
        Ok(_) => true,
        Err(DrawingError::Empty) => false,
        Err(error) => panic!("{error:?} for {shape}"),
    }
}

/// What is left of path data.
fn path(data: &str) -> Option<String> {
    let said = format!(r#"path d="{data}""#);
    is_left(&said).then(|| {
        let text = shape(&said);
        text.strip_prefix(r#"path d=""#)
            .unwrap()
            .strip_suffix('"')
            .unwrap()
            .to_owned()
    })
}

/// What is left of a transform.
fn transform(said: &str) -> String {
    let text = shape(&format!(r#"path d="M0 0h1v1z" transform="{said}""#));
    let text = text.strip_prefix(r#"path d="M0 0h1v1z""#).unwrap();
    let text = text
        .strip_prefix(r#" transform=""#)
        .and_then(|text| text.strip_suffix('"'));
    text.unwrap_or_default().to_owned()
}

#[test]
fn numbers_are_written_as_short_as_they_go() {
    for (said, written) in [
        ("010", "10"),
        ("1e1", "10"),
        ("+5", "5"),
        ("5.", "5"),
        (" 5 ", "5"),
        ("0.50", ".5"),
        ("12.34567891", "12.34568"),
        ("0.123456789", ".1234568"),
        ("2.0000000001", "2"),
        ("1000000", "1000000"),
        ("999999.99", "1000000"),
        ("2px", "2"),
        ("2PX", "2"),
        ("1in", "96"),
        ("1cm", "37.79528"),
        ("1mm", "3.779528"),
        ("3pt", "4"),
        ("1pc", "16"),
        ("1q", ".9448819"),
        ("50%", "50%"),
        ("0.5e2%", "50%"),
    ] {
        let text = shape(&format!(r#"rect width="{said}" height="4""#));
        assert_eq!(text, format!(r#"rect width="{written}" height="4""#), "{said}");
    }
}

/// A number as it is written by itself: the shortest text that reads back as it, without the zero before the point.
fn by_itself(number: f64) -> String {
    let text = rounded(number).to_string();
    match text.split_once("0.") {
        Some((sign @ ("" | "-"), fraction)) => format!("{sign}.{fraction}"),
        _ => text,
    }
}

#[test]
fn a_number_written_digit_by_digit_is_the_one_that_is_written_by_itself() {
    // Where the rounding goes over to another place, where the digits end, and where none are written.
    let edges = [
        0.,
        1.,
        0.5,
        0.05,
        1e-7,
        4e-8,
        0.999_999_96,
        9.999_999_9,
        99_999.995,
        123_456.789,
        9_999_999.5,
        1e7,
        1e9,
        123_456_789_012_345.,
        999_999_999_999_999.4,
        1e15,
        1e16,
        1e22,
        f64::MAX,
        f64::MIN_POSITIVE,
        f64::INFINITY,
        f64::NAN,
    ];
    let mut state = 0x9e37_79b9_7f4a_7c15_u64;
    let mut next = move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    // Numbers as drawings have them: some digits, the point anywhere.
    let mut drawn = Vec::new();
    for _ in 0..20_000 {
        let digits = f64::from(u32::try_from(next() % 1_000_000_000).unwrap());
        let places = i32::try_from(next() % 19).unwrap() - 12;
        drawn.push(digits * 10_f64.powi(places));
    }
    // And whatever a number can be.
    let any: Vec<f64> = (0..20_000).map(|_| f64::from_bits(next())).collect();
    for number in edges
        .into_iter()
        .chain(drawn)
        .chain(any)
        .flat_map(|number| [number, -number])
    {
        assert_eq!(numbers::written(number), by_itself(number), "{number:e}");
    }
    // One is written after what is there, and takes nothing of it away.
    let mut text = String::from("100");
    numbers::write(&mut text, 0.25);
    numbers::write(&mut text, -20.);
    assert_eq!(text, "100.25-20");
}

#[test]
fn what_is_no_number_is_not_there() {
    for said in [
        "",
        " ",
        "-",
        ".",
        "e5",
        "NaN",
        "nan",
        "inf",
        "-inf",
        "Infinity",
        "1e999",
        "1e7",
        "1000001",
        "20000in",
        "0",
        "-2",
        "1e-9",
        "1em",
        "2rem",
        "3ex",
        "4vw",
        "5e",
        "5 5",
        "5,5",
        "5;",
        "--5",
        "+-5",
        "0x10",
        "calc(5px)",
        "five",
        "\u{ff15}",
        "\u{967}",
        "5\u{a0}5",
        "5\u{200b}",
        "url(#a)",
        "@accent",
    ] {
        assert!(!is_left(&format!(r#"rect width="{said}" height="4""#)), "{said:?}");
        // Where a shape can do without it, only that is gone.
        let text = shape(&format!(r#"rect width="4" height="4" rx="{said}""#));
        let is_nothing = matches!(said, "0" | "1e-9");
        let round = if is_nothing { r#" rx="0""# } else { "" };
        assert_eq!(text, format!(r#"rect width="4" height="4"{round}"#), "{said:?}");
    }
}

#[test]
fn a_shape_says_what_it_takes_to_draw_it() {
    for (said, written) in [
        (
            r#"rect x="0" y="-1.5" width="2" height="3" rx="1""#,
            r#"rect y="-1.5" width="2" height="3" rx="1""#,
        ),
        (
            r#"rect x="1%" y="2%" width="50%" height="100%""#,
            r#"rect x="1%" y="2%" width="50%" height="100%""#,
        ),
        (r#"circle cx="5" cy="0" r="2""#, r#"circle cx="5" r="2""#),
        (
            r#"ellipse cx="1" cy="2" rx="3" ry="4""#,
            r#"ellipse cx="1" cy="2" rx="3" ry="4""#,
        ),
        // One radius is that of the other side too.
        (r#"ellipse rx="3" ry="auto""#, r#"ellipse rx="3""#),
        (r#"ellipse rx="3" ry="-4""#, r#"ellipse rx="3""#),
        (
            r#"polygon points="0,0 10,0,10 10""#,
            r#"polygon points="0 0 10 0 10 10""#,
        ),
        (
            r#"polyline points="0 0,1.50-2 3 .5""#,
            r#"polyline points="0 0 1.5 -2 3 .5""#,
        ),
        // What is past a mistake, and half a corner, aren't drawn.
        (r#"polygon points="0,0 5,0 x 5,5""#, r#"polygon points="0 0 5 0""#),
        (r#"polygon points="0,0 5,0 5""#, r#"polygon points="0 0 5 0""#),
    ] {
        assert_eq!(shape(said), written, "{said}");
    }
    for said in [
        "rect",
        r#"rect width="4""#,
        r#"rect width="4" height="0""#,
        r#"rect width="4" height="-4""#,
        "circle",
        r#"circle r="0""#,
        r#"circle r="-1""#,
        "ellipse",
        r#"ellipse rx="0" ry="0""#,
        r#"ellipse rx="4" ry="0""#,
        r#"ellipse rx="0%" ry="4""#,
        r#"ellipse rx="0""#,
        "path",
        r#"path d="""#,
        r#"path d="M1 1""#,
        "polygon",
        r#"polygon points="""#,
        r#"polygon points="4,4""#,
        r#"polyline points="4 4 5""#,
        // A line has no inside to be filled.
        r#"line x2="4" fill="red""#,
        "g",
        "use",
    ] {
        assert!(!is_left(said), "{said}");
    }
    let line = r##"<line x1="0" y1="1" x2="50%" y2="3pt" stroke="#123456"/>"##;
    assert_eq!(kept(line), r##"<line y1="1" x2="50%" y2="4" stroke="#123456"/>"##);
}

#[test]
fn path_data_is_written_anew() {
    for (said, written) in [
        ("M0 0L10 10", "M0 0 10 10"),
        ("m1,1 l2,2 l3,-3 z", "m1 1 2 2 3-3z"),
        ("M 10,-20.5 .5 .25", "M10-20.5.5.25"),
        ("M1 1H2V3h4v5Z", "M1 1H2V3h4v5Z"),
        ("M0 0C1 2 3 4 5 6S1 2 3 4", "M0 0C1 2 3 4 5 6S1 2 3 4"),
        ("M0 0q1 2 3 4t5 6T7 8", "M0 0q1 2 3 4t5 6T7 8"),
        ("M0 0c1,2,3,4,5,6,1,2,3,4,5,6", "M0 0c1 2 3 4 5 6 1 2 3 4 5 6"),
        // The two flags of an arc are one digit each, whatever follows them.
        ("M0 0a2 2 0 0 1 2 2", "M0 0a2 2 0 012 2"),
        ("M0 0a2 2 0 012-2 2 2 0 10.5.5", "M0 0a2 2 0 012-2 2 2 0 10.5.5"),
        ("M0 0A2,2,0,1,0,2,2", "M0 0A2 2 0 102 2"),
        // More than one line, each with its start.
        ("M0 0 1 1M5 5 6 6z m1 1 l1 1", "M0 0 1 1M5 5 6 6zm1 1 1 1"),
        ("M1e1 1E1L1.e1 .1e1", "M10 10 10 1"),
        // A mistake is where it ends.
        ("M1 1L2 2 nonsense L3 3", "M1 1 2 2"),
        ("M1 1L2 2 3", "M1 1 2 2"),
        ("M1 1L2 2L3 1e9", "M1 1 2 2"),
        ("M1 1L2 2z3 3", "M1 1 2 2z"),
        ("M1 1L2 2#L3 3", "M1 1 2 2"),
        ("M0 0h4a2 2 0 2 0 1 1", "M0 0h4"),
        ("M0 0h4é", "M0 0h4"),
    ] {
        assert_eq!(path(said).as_deref(), Some(written), "{said}");
        assert_eq!(path(written).as_deref(), Some(written), "{written}, again");
    }
    for said in [
        "",
        " ",
        "none",
        "L1 1 2 2",
        "5 5",
        "z",
        "M",
        "M1",
        "M NaN 0L1 1",
        "M1 1 M2 2",
        "url(#a)",
    ] {
        assert_eq!(path(said), None, "{said:?}");
    }
}

#[test]
fn lines_are_as_thick_and_as_round_as_they_say() {
    let line = |said: &str| {
        let text = kept(&format!(r##"<path d="M0 0h9" fill="none" stroke="#123456" {said}/>"##));
        let text = text.strip_prefix(r#"<path d="M0 0h9""#).unwrap();
        text.strip_suffix(r##" fill="none" stroke="#123456"/>"##)
            .unwrap()
            .trim()
            .to_owned()
    };
    for (said, written) in [
        (r#"stroke-width="1.50""#, r#"stroke-width="1.5""#),
        (r#"stroke-width="1px""#, ""),
        (r#"stroke-width="2%""#, r#"stroke-width="2%""#),
        (r#"stroke-width="-1""#, ""),
        (r#"stroke-linecap="Round""#, r#"stroke-linecap="round""#),
        (r#"stroke-linecap="butt""#, ""),
        (r#"stroke-linecap="pointed""#, ""),
        (r#"stroke-linejoin="bevel""#, r#"stroke-linejoin="bevel""#),
        (r#"stroke-linejoin="miter-clip""#, ""),
        (r#"stroke-miterlimit="10""#, r#"stroke-miterlimit="10""#),
        (r#"stroke-miterlimit="0""#, ""),
        (r#"stroke-dasharray="1.2, 0.6""#, r#"stroke-dasharray="1.2 .6""#),
        (r#"stroke-dasharray="4px 2px 1""#, r#"stroke-dasharray="4 2 1""#),
        (r#"stroke-dasharray="none""#, ""),
        (r#"stroke-dasharray="0 0""#, ""),
        (r#"stroke-dasharray="4 -2""#, ""),
        (r#"stroke-dasharray="5%""#, ""),
        (
            r#"stroke-dashoffset="-3" stroke-dasharray="2""#,
            r#"stroke-dasharray="2" stroke-dashoffset="-3""#,
        ),
    ] {
        assert_eq!(line(said), written, "{said}");
    }
    let many = |count: usize| format!(r#"stroke-dasharray="{}""#, vec!["1"; count].join(" "));
    assert_eq!(line(&many(32)), many(32));
    assert_eq!(line(&many(33)), "");
}

#[test]
fn what_is_so_without_a_word_is_only_said_where_something_says_otherwise() {
    let rects = |first: &str, second: &str| {
        let text = kept(&format!(
            r##"<path d="M0 0h1" fill="#123456" {first}/><path d="M0 0h2" fill="#123456" {second}/>"##
        ));
        (text.contains("evenodd"), text.contains("nonzero"))
    };
    assert_eq!(
        rects(r#"fill-rule="nonzero""#, r#"clip-rule="nonzero""#),
        (false, false)
    );
    assert_eq!(rects(r#"fill-rule="nonzero""#, r#"fill-rule="evenodd""#), (true, true));
    assert_eq!(rects(r#"fill-rule="odd""#, r#"fill-rule="evenodd""#), (true, false));
}

#[test]
fn how_much_shows_is_said_in_a_part_of_one() {
    let square = r#"rect width="4" height="4""#;
    for (said, written) in [
        ("1", ""),
        ("100%", ""),
        ("2", ""),
        ("NaN", ""),
        ("half", ""),
        (".5", r#" opacity=".5""#),
        ("50%", r#" opacity=".5""#),
    ] {
        assert_eq!(
            shape(&format!(r#"{square} opacity="{said}""#)),
            format!("{square}{written}"),
            "{said}"
        );
    }
    for said in ["0", "0%", "-1", "1e-9"] {
        assert!(!is_left(&format!(r#"{square} opacity="{said}""#)), "{said}");
    }
}

#[test]
fn transforms_are_written_anew() {
    for (said, written) in [
        ("translate(5)", "translate(5)"),
        ("translate(5,0)", "translate(5)"),
        ("translate(0 -5.50)", "translate(0 -5.5)"),
        ("scale(2,2)", "scale(2)"),
        ("scale(-1 1)", "scale(-1 1)"),
        ("rotate(45 0 0)", "rotate(45)"),
        ("rotate(-90, 12, 12)", "rotate(-90 12 12)"),
        ("skewX(10)skewY(.2)", "skewX(10) skewY(.2)"),
        ("matrix(1,0,0,1,3,4)", "translate(3 4)"),
        ("matrix(.5 0 0 .5 3 4)", "matrix(.5 0 0 .5 3 4)"),
        ("  translate ( 1 , 2 ) , scale( 3 ) ", "translate(1 2) scale(3)"),
        // As a style sheet writes them.
        ("translate(1in, 3pt)", "translate(96 4)"),
        ("translateX(2px) translateY(3px)", "translate(2) translate(0 3)"),
        ("scaleX(2) SCALEY(3)", "scale(2 1) scale(1 3)"),
        (
            "rotate(.25turn) rotate(100grad) rotate(3.14159265rad)",
            "rotate(90) rotate(90) rotate(180)",
        ),
        // What moves nothing.
        ("", ""),
        ("none", ""),
        ("translate(0)", ""),
        ("scale(1)", ""),
        ("rotate(0 5 5)", ""),
        ("matrix(1 0 0 1 0 0)", ""),
        ("translate(0 0) scale(1) rotate(0)", ""),
        // What is no transform.
        ("translate(5", ""),
        ("translate 5", ""),
        ("translate()", ""),
        ("translate(1 2 3)", ""),
        ("translate(5) nonsense", ""),
        ("translate(50%)", ""),
        ("translate3d(1,1,1)", ""),
        ("perspective(5)", ""),
        ("matrix(1 0 0 1 3)", ""),
        ("matrix(1 0 0 1 3 4 5)", ""),
        ("scale(NaN)", ""),
        ("scale(1e9)", ""),
        ("rotate(45) url(#a)", ""),
        ("translate(5);x:url(http://a.b/c)", ""),
    ] {
        assert_eq!(transform(said), written, "{said}");
    }
}

#[test]
fn a_transform_turns_round_the_point_a_style_says() {
    let turned = |style: &str| {
        let text = shape(&format!(
            r#"rect x="4" y="4" width="4" height="8" transform="rotate(90)" style="{style}""#
        ));
        text.strip_prefix(r#"rect x="4" y="4" width="4" height="8" transform=""#)
            .unwrap()
            .trim_end_matches('"')
            .to_owned()
    };
    for (style, written) in [
        ("", "rotate(90)"),
        ("transform-origin: 0 0", "matrix(0 1 -1 0 0 0)"),
        ("transform-origin: center", "matrix(0 1 -1 0 24 0)"),
        ("transform-origin: 50% 50%", "matrix(0 1 -1 0 24 0)"),
        ("transform-origin: 2px 3px", "matrix(0 1 -1 0 5 1)"),
        ("transform-origin: right", "matrix(0 1 -1 0 36 -12)"),
        ("transform-origin: bottom left", "matrix(0 1 -1 0 24 24)"),
        ("transform-origin: middle", "rotate(90)"),
        ("transform-box: fill-box", "matrix(0 1 -1 0 8 0)"),
        (
            "transform-box: fill-box; transform-origin: center",
            "matrix(0 1 -1 0 14 2)",
        ),
        (
            "transform-box: fill-box; transform-origin: 100% 1px",
            "matrix(0 1 -1 0 13 -3)",
        ),
        (
            "transform-box: view-box; transform-origin: center",
            "matrix(0 1 -1 0 24 0)",
        ),
    ] {
        assert_eq!(turned(style), written, "{style}");
    }
    // A group turns round the middle of all that is in it, where the inner transforms put that.
    let group = r##"<g transform="scale(-1 1)" style="transform-box:fill-box;transform-origin:center" fill="#123456"><rect width="2" height="2"/><rect width="2" height="2" transform="translate(8)"/></g>"##;
    assert!(
        kept(group).starts_with(r#"<g transform="translate(10) scale(-1 1)""#),
        "{}",
        kept(group)
    );
    // And what is drawn again round the middle of that.
    let again = r##"<defs><circle id="c" cx="5" cy="5" r="1"/></defs><use href="#c" x="4" transform="rotate(180)" style="transform-box:fill-box;transform-origin:center" fill="#123456"/>"##;
    assert!(
        kept(again).contains(r#" transform="translate(18 10) scale(-1)""#),
        "{}",
        kept(again)
    );
}

#[test]
fn curves_are_measured_where_they_go() {
    // Turned round the middle of its box, a shape says where that is: at half of what it is moved by.
    let middle = |data: &str| {
        let text = shape(&format!(
            r#"path d="{data}" transform="scale(-1)" style="transform-box:fill-box;transform-origin:center""#
        ));
        let (_, moved) = text.split_once("translate(").unwrap();
        let (moved, _) = moved.split_once(") scale(-1)").unwrap();
        let (x, y) = moved.split_once(' ').unwrap_or((moved, "0"));
        (x.parse::<f64>().unwrap() / 2., y.parse::<f64>().unwrap() / 2.)
    };
    for (data, (x, y)) in [
        ("M2 2h4v6", (4., 5.)),
        ("M2 2H6V8H2z", (4., 5.)),
        ("m2 2 4 0 0 6z m1 1 1 1", (4., 5.)),
        // Half a circle, by both ways round it.
        ("M0 0A5 5 0 0 1 10 0", (5., -2.5)),
        ("M0 0A5 5 0 0 0 10 0", (5., 2.5)),
        ("M0 0a5 5 0 1 1 10 0", (5., -2.5)),
        // One too small to reach grows, and one of no radius is a line.
        ("M0 0A1 1 0 0 1 10 0", (5., -2.5)),
        ("M0 0A0 5 0 0 1 10 0", (5., 0.)),
        ("M0 0C0 8 8 8 8 0", (4., 3.)),
        ("M0 0Q4 8 8 0", (4., 2.)),
        // One that goes on smoothly leaves as the last came in.
        ("M0 0Q4 8 8 0T16 0", (8., 0.)),
        ("M0 0C0 8 8 8 8 0S16 -8 16 0", (8., 0.)),
    ] {
        let found = middle(data);
        assert!((found.0 - x).hypot(found.1 - y) < 0.06, "{data}: {found:?}");
    }
}

#[test]
fn a_drawing_in_the_drawing_is_put_where_it_says() {
    let inner = |said: &str| {
        let text = kept(&format!(r##"<svg {said}><path d="M0 0h1v1z" fill="#123456"/></svg>"##));
        let text = text.strip_suffix(r##"<path d="M0 0h1v1z" fill="#123456"/></g>"##);
        text.map(|text| {
            text.strip_prefix(r#"<g transform=""#)
                .unwrap()
                .strip_suffix("\">")
                .unwrap()
                .to_owned()
        })
    };
    let some = |text: &str| Some(text.to_owned());
    assert_eq!(inner(""), None);
    assert_eq!(inner(r#"x="3" y="4""#), some("translate(3 4)"));
    assert_eq!(
        inner(r#"width="12" height="12" viewBox="0 0 24 24""#),
        some("scale(.5)")
    );
    assert_eq!(
        inner(r#"x="2" width="12" height="6" viewBox="0 0 24 24""#),
        some("translate(5) scale(.25)")
    );
    assert_eq!(
        inner(r#"width="50%" height="50%" viewBox="4 4 6 6""#),
        some("translate(-8 -8) scale(2)")
    );
    let fits = r#"width="12" height="6" viewBox="0 0 24 24" preserveAspectRatio="#;
    assert_eq!(inner(&format!(r#"{fits}"none""#)), some("scale(.5 .25)"));
    assert_eq!(inner(&format!(r#"{fits}"xMinYMin""#)), some("scale(.25)"));
    assert_eq!(
        inner(&format!(r#"{fits}"xMaxYMid meet""#)),
        some("translate(6) scale(.25)")
    );
    assert_eq!(
        inner(&format!(r#"{fits}"xMidYMax slice""#)),
        some("translate(0 -6) scale(.5)")
    );
    // A size below nothing is none, and one of nothing leaves no room.
    assert_eq!(inner(r#"width="-5" height="-5" x="1""#), some("translate(1)"));
    // Neither does one of a size that no number says.
    let beside = |said: &str| kept(&format!(r#"{DOT}<svg {said}><path d="M0 0h1v1z"/></svg>"#));
    assert_eq!(beside(r#"width="0""#), DOT);
    assert_eq!(beside(r#"height="0" viewBox="0 0 2 2""#), DOT);
    assert_eq!(beside(r#"viewBox="0 0 .000001 .000001""#), DOT);
}

#[test]
fn a_drawing_turned_as_a_whole_turns_round_its_middle() {
    let drawing = |said: &str| {
        cleaned(&format!(
            r##"{START} {said}><path d="M0 0h1v1z" fill="#123456"/></svg>"##
        ))
    };
    let turned =
        |matrix: &str| format!(r##"{START}><g transform="{matrix}"><path d="M0 0h1v1z" fill="#123456"/></g></svg>"##);
    assert_eq!(
        drawing(r#"transform="scale(-1 1)""#),
        turned("translate(24) scale(-1 1)")
    );
    assert_eq!(
        drawing(r#"transform="scale(-1 1)" transform-origin="0 0""#),
        turned("scale(-1 1)")
    );
    assert_eq!(drawing(r#"transform="translate(5 6)""#), turned("translate(5 6)"));
    let still = format!(r##"{START}><path d="M0 0h1v1z" fill="#123456"/></svg>"##);
    assert_eq!(drawing(r#"transform="rotate(0)""#), still);
    assert_eq!(drawing(r#"transform="nonsense""#), still);
}

#[test]
fn groups_that_say_nothing_are_not_there() {
    let square = r##"<rect width="4" height="4" fill="#123456"/>"##;
    for said in [
        format!("<g>{square}</g>"),
        format!(r#"<g id="Layer 1" class="x"><g><g/>{square}</g></g><g></g>"#),
        format!(r#"<g><title>x</title>{square}<g opacity=".5"/></g>"#),
        format!("<svg>{square}</svg>"),
        format!("<title>x</title><desc>y</desc><metadata><a><b/></a></metadata>{square}<defs/>"),
    ] {
        assert_eq!(kept(&said), square, "{said}");
    }
    let faded = format!(r#"<g opacity=".5">{square}</g>"#);
    assert_eq!(kept(&format!("<g>{faded}</g>")), faded);
}

#[test]
fn what_is_hidden_is_left_out_with_all_that_is_in_it() {
    let square = r##"<rect width="4" height="4" fill="#123456"/>"##;
    for hidden in [
        r#"display="none""#,
        r#"style="display:none""#,
        r#"style="display: none !important; display: inline""#,
        r#"visibility="hidden""#,
        r#"style="visibility: Collapse""#,
        r#"opacity="0""#,
    ] {
        let said = format!(r#"{square}<g {hidden}><path d="M0 0h9v9z"/><text>x</text></g>"#);
        if hidden.starts_with("opacity") {
            // It could be seen where it stands, so what isn't a shape in it still counts.
            assert_eq!(refused(&said), DrawingError::NotShapes);
        } else {
            assert_eq!(kept(&said), square, "{hidden}");
        }
        assert_eq!(
            kept(&format!(r#"{square}<path d="M0 0h9v9z" {hidden}/>"#)),
            square,
            "{hidden}"
        );
        let all = format!("{START} {hidden}>{square}</svg>");
        assert_eq!(Drawing::read(&all), Err(DrawingError::Empty), "{hidden}");
    }
    for shown in [
        r#"display="inline""#,
        r#"display="block""#,
        r#"visibility="visible""#,
        r#"style="display:""#,
    ] {
        assert_eq!(kept(&format!("<g {shown}>{square}</g>")), square, "{shown}");
    }
}

#[test]
fn a_shape_in_a_shape_is_not_drawn() {
    let square = r##"<rect width="4" height="4" fill="#123456"/>"##;
    let around = r##"<rect width="4" height="4" fill="#123456"><circle r="5"/><title>x</title></rect>"##;
    assert_eq!(kept(around), square);
    // A stop is of use in a gradient only, and a group in what cuts a shape isn't one.
    assert_eq!(kept(&format!(r#"{square}<stop stop-color="red"/>"#)), square);
}
