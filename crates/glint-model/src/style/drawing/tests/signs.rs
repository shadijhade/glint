//! The place in a picture of a file or a folder where the sign of its kind goes.

use super::*;

/// The lines of a sign.
const SIGN: &str = r#"<path d="M4 4h16"/><circle cx="12" cy="12" r="3"/>"#;
/// The color of the window's text in these tests, which a sign has where nothing else is said.
const TEXT: &str = "#eeeeee";
/// The color of the kind of file in them.
const OWN: &str = "#4080c0";

/// The drawing with `inside` in it, once `sign` is where it goes. Only what is in the drawing.
fn signed(inside: &str, sign: Option<&str>) -> String {
    let of = |role| color(if role == Role::Text { TEXT } else { "#101010" });
    let svg = read(&framed(inside)).svg(sign, color(OWN), of);
    svg.strip_prefix(START)
        .unwrap()
        .strip_prefix('>')
        .unwrap()
        .strip_suffix("</svg>")
        .unwrap()
        .to_owned()
}

/// What the group of a sign says that is put where the rectangle with `said` is, before what every one of them says.
fn group(said: &str) -> (String, String) {
    let square = r##"<rect width="24" height="24" fill="#123456"/>"##;
    let text = signed(&format!(r#"{square}<rect id="mark" {said}/>"#), Some(SIGN));
    let group = text.strip_prefix(square).unwrap().strip_prefix("<g ").unwrap();
    let (before, after) = group.split_once(r#"fill="none" stroke=""#).unwrap();
    let (stroke, after) = after.split_once('"').unwrap();
    assert_eq!(
        after,
        format!(r#" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">{SIGN}</g>"#)
    );
    (before.trim().to_owned(), stroke.to_owned())
}

#[test]
fn a_sign_goes_where_the_drawing_has_a_place_for_it() {
    let square = r#"width="8" height="8""#;
    for (said, place) in [
        (r#"width="24" height="24""#, ""),
        (r#"width="12" height="12""#, r#"transform="scale(.5)""#),
        (
            r#"x="4" y="6" width="12" height="12""#,
            r#"transform="translate(4 6) scale(.5)""#,
        ),
        // As large as it goes, and in the middle.
        (
            r#"x="4" y="6" width="18" height="12""#,
            r#"transform="translate(7 6) scale(.5)""#,
        ),
        (
            r#"x="4" y="6" width="6" height="12""#,
            r#"transform="translate(4 9) scale(.25)""#,
        ),
        // In parts of the whole, which is 24.
        (
            r#"x="25%" y="50%" width="50%" height="50%""#,
            r#"transform="translate(6 12) scale(.5)""#,
        ),
        (
            r#"x="4" width="12" height="12" transform="rotate(10)""#,
            r#"transform="rotate(10) translate(4) scale(.5)""#,
        ),
        (
            &format!(r#"{square} rx="3" stroke="red" clip-path="url(#a)""#),
            r#"transform="scale(.3333333)""#,
        ),
        (
            &format!(r#"{square} opacity=".5""#),
            r#"opacity=".5" transform="scale(.3333333)""#,
        ),
    ] {
        assert_eq!(group(said), (place.to_owned(), TEXT.to_owned()), "{said}");
    }
}

#[test]
fn a_sign_is_drawn_in_the_color_of_its_place() {
    let square = r#"width="24" height="24""#;
    for (fill, stroke) in [
        (r#"fill="red""#, "#ff0000"),
        (r#"fill="@color""#, OWN),
        (r#"fill="currentColor""#, OWN),
        (r#"style="fill:#abc""#, "#aabbcc"),
        ("", TEXT),
        // One that can't be seen says only where the sign goes.
        (r#"fill="none""#, TEXT),
        (r#"fill="transparent""#, TEXT),
        (r##"fill="#ff000000""##, TEXT),
        (r#"fill="red" fill-opacity="0""#, TEXT),
        (r#"fill="red" opacity="0""#, "#ff0000"),
        (r#"fill="url(#a) red""#, TEXT),
        (r#"fill="nonsense""#, TEXT),
    ] {
        assert_eq!(
            group(&format!("{square} {fill}")),
            (String::new(), stroke.to_owned()),
            "{fill}"
        );
    }
    let half = (r#"stroke-opacity=".5""#.to_owned(), "#ff0000".to_owned());
    assert_eq!(group(&format!(r#"{square} fill="red" fill-opacity=".5""#)), half);
    assert_eq!(group(&format!(r#"{square} fill="rgb(255 0 0 / 50%)""#)), half);
}

#[test]
fn the_place_is_found_by_its_name_in_any_case() {
    let mark = r#"<rect id="mark" width="4" height="4"/>"#;
    for said in [
        r#"id="mark""#,
        r#"id="Mark""#,
        r#"id=" MARK ""#,
        r#"id="&#109;ark""#,
        r#"id="rect12" inkscape:label="Mark""#,
    ] {
        assert_eq!(
            kept(&format!(r#"{DOT}<rect {said} width="4" height="4"/>"#)),
            format!("{DOT}{mark}"),
            "{said}"
        );
    }
    for said in [r#"id="mark1""#, r#"class="mark""#, r#"name="mark""#, r#"id="m.ark""#] {
        assert!(
            !kept(&format!(r#"{DOT}<rect {said} width="4" height="4"/>"#)).contains("mark"),
            "{said}"
        );
    }
    // Only a rectangle, and only the first one.
    let circle = kept(&format!(r##"{DOT}<circle id="mark" r="4" fill="#123456"/>"##));
    assert_eq!(circle, format!(r##"{DOT}<circle r="4" fill="#123456"/>"##));
    let other = r#"<rect id="Mark" x="9" width="4" height="4" fill="red"/>"#;
    assert_eq!(
        kept(&format!("{DOT}{mark}<g opacity=\".5\">{other}</g>")),
        format!("{DOT}{mark}")
    );
    // One that isn't drawn doesn't take the place of one that is.
    for apart in [
        "<defs>",
        r#"<g display="none">"#,
        r#"<symbol id="s">"#,
        r#"<g opacity="0">"#,
        "<mask>",
    ] {
        let (tag, _) = apart.split_once([' ', '>']).unwrap();
        let end = tag.replace('<', "</");
        assert_eq!(
            kept(&format!("{DOT}{apart}{other}{end}>{mark}")),
            format!("{DOT}{mark}"),
            "{apart}"
        );
    }
}

#[test]
fn a_place_without_a_sign_shows_nothing() {
    let square = r##"<rect width="24" height="24" fill="#123456"/>"##;
    let mark = r#"<rect id="mark" x="4" y="4" width="8" height="8" fill="@accent"/>"#;
    let after = r##"<path d="M1 1h1" fill="none" stroke="#654321"/>"##;
    assert_eq!(
        kept(&format!("{square}{mark}{after}")),
        format!("{square}{mark}{after}")
    );
    assert_eq!(
        signed(&format!("{square}{mark}{after}"), None),
        format!("{square}{after}")
    );
    // A sign is drawn between what is before it and what is after it.
    let text = signed(&format!("{square}{mark}{after}"), Some(SIGN));
    assert!(
        text.starts_with(&format!("{square}<g ")) && text.ends_with(&format!("</g>{after}")),
        "{text}"
    );
    // A drawing with no place for it is as it is.
    assert_eq!(
        signed(&format!("{square}{after}"), Some(SIGN)),
        format!("{square}{after}")
    );
    // It is nothing to see by itself.
    assert_eq!(refused(mark), DrawingError::Empty);
    assert_eq!(refused(&format!("<g>{mark}</g>")), DrawingError::Empty);
}

#[test]
fn a_place_that_cannot_be_is_none() {
    let place = r#"<rect id="mark" width="4" height="4"/>"#;
    for said in [
        r#"<rect id="mark"/>"#.to_owned(),
        r#"<rect id="mark" width="4" height="0"/>"#.to_owned(),
        r#"<rect id="mark" width="4" height="4" display="none"/>"#.to_owned(),
        format!("<defs>{place}</defs>"),
        format!(r#"<clipPath id="c">{place}</clipPath><path d="M0 0h8v8z" clip-path="url(#c)"/>"#),
        format!(r##"<use href="#mark"/><g display="none">{place}</g>"##),
    ] {
        let text = kept(&format!("{DOT}{said}"));
        assert!(!text.contains(r#"id="mark""#), "{text}");
    }
    // It can't be drawn again: it isn't a shape.
    assert_eq!(
        kept(&format!(r##"{DOT}{place}<use href="#mark" x="5"/>"##)),
        format!("{DOT}{place}")
    );
}

#[test]
fn what_the_drawing_says_of_its_lines_does_not_hold_for_a_sign() {
    let mark = r#"<rect id="mark" width="24" height="24" fill="red"/>"#;
    let lines = r##"<g stroke-dasharray="4" fill="none" stroke="#123456" stroke-opacity=".5"><path d="M0 0h9"/>"##;
    let text = signed(&format!("{lines}{mark}</g>"), Some(SIGN));
    let group = r##"<g stroke-opacity="1" stroke-dasharray="none" fill="none" stroke="#ff0000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">"##;
    assert!(text.ends_with(&format!("{group}{SIGN}</g></g>")), "{text}");
}

#[test]
fn a_place_in_a_mask_says_where_the_sign_is_cut_out() {
    // A sign can say how much shows too: black in a mask, it leaves a hole of its own shape.
    let said = r##"<mask id="a"><path d="M0 0h24v24H0z" fill="#ffffff"/><rect id="mark" x="6" y="6" width="12" height="12" fill="#000000"/></mask><path d="M0 0h24v24H0z" fill="@color" mask="url(#a)"/>"##;
    assert_eq!(kept(said), said);
    let text = signed(said, Some(SIGN));
    let group = r##"<g transform="translate(6 6) scale(.5)" fill="none" stroke="#000000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">"##;
    assert!(text.contains(&format!("{group}{SIGN}</g></mask>")), "{text}");
}

#[test]
fn the_sample_of_a_folder_takes_a_sign() {
    let folder = read(samples::FOLDER);
    assert!(
        folder
            .text()
            .contains(r##"<rect id="mark" x="16" y="20" width="16" height="16" fill="#ffffff" fill-opacity=".9"/>"##)
    );
    let shown = folder.svg(Some(SIGN), color(OWN), |_| Color::WHITE);
    let place = r##"<g stroke-opacity=".9" transform="translate(16 20) scale(.6666667)" fill="none" stroke="#ffffff""##;
    assert!(shown.contains(place), "{shown}");
}

#[test]
fn a_drawing_says_how_large_the_sign_on_it_is() {
    const SQUARE: &str = r#"<path d="M0 0h24v24H0z"/>"#;
    for (more, share) in [
        (r#"<rect id="mark" width="24" height="24"/>"#, 1.),
        (
            r#"<rect id="mark" x="6" y="6" width="12" height="12" fill="red"/>"#,
            0.5,
        ),
        // It is as large as fits.
        (r#"<rect id="mark" width="18" height="6"/>"#, 0.25),
        (r#"<rect id="mark" width="50%" height="50%"/>"#, 0.5),
        ("", 0.),
        (r#"<rect width="12" height="12"/>"#, 0.),
        // Another shape of that name is only a shape.
        (r#"<path id="mark" d="M0 0h12v12H0z"/>"#, 0.),
    ] {
        let drawing = read(&framed(&format!("{SQUARE}{more}")));
        assert!((drawing.sign_share() - share).abs() < 1e-9, "{more}");
    }
}

#[test]
fn a_drawing_says_what_color_the_sign_on_it_has() {
    const SQUARE: &str = r#"<path d="M0 0h24v24H0z"/>"#;
    let of = |role| color(if role == Role::Text { TEXT } else { "#101010" });
    let drawing = |more: &str| read(&framed(&format!("{SQUARE}{more}")));
    let has = |more: &str| drawing(more).sign_color(color(OWN), of).map(Color::hex);
    for (said, own) in [
        (r#"fill="white""#, "#ffffff"),
        (r##"fill="#fdf6e3""##, "#fdf6e3"),
        (r#"fill="@color""#, OWN),
        (r#"fill="@text""#, TEXT),
        // As a sign has it that is drawn: that of text where nothing else is said.
        ("", TEXT),
    ] {
        let mark = format!(r#"<rect id="mark" x="6" y="6" width="12" height="12" {said}/>"#);
        assert_eq!(has(&mark).as_deref(), Some(own), "{said}");
        let drawn = drawing(&mark).svg(Some(SIGN), color(OWN), of);
        assert!(drawn.contains(&format!(r#"stroke="{own}""#)), "{drawn}");
    }
    assert_eq!(has(""), None);
    assert_eq!(has(r#"<rect width="12" height="12" fill="white"/>"#), None);
}
