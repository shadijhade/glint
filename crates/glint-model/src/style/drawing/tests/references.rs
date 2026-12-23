//! What refers to what in a drawing: gradients, what is drawn again, what cuts something, and masks.

use super::*;

/// A gradient called `id` with two colors.
fn gradient(id: &str) -> String {
    format!(
        r##"<linearGradient id="{id}"><stop stop-color="#ff0000"/><stop offset="1" stop-color="#0000ff"/></linearGradient>"##
    )
}

/// A square that says `more`.
fn square(more: &str) -> String {
    format!(r#"<rect width="4" height="4" {more}/>"#).replace(" />", "/>")
}

#[test]
fn names_are_given_anew_as_they_come() {
    let said = format!(
        "<defs>{}{}{}</defs>{}{}",
        gradient("Verlauf &quot;1&quot;"),
        gradient("never used"),
        gradient("paint0_linear_1:2"),
        square(r#"fill="url(#paint0_linear_1:2)" id="x""#),
        square(r#"fill="url('#Verlauf &quot;1&quot;')""#),
    );
    let written = format!(
        "<defs>{}{}</defs>{}{}",
        gradient("a"),
        gradient("b"),
        square(r#"fill="url(#b)""#),
        square(r#"fill="url(#a)""#),
    );
    assert_eq!(kept(&said), written);
    // After `z` comes `aa`.
    let many: String = (0..30).map(|at| gradient(&format!("g{at}"))).collect();
    let used: String = (0..30).map(|at| square(&format!(r#"fill="url(#g{at})""#))).collect();
    let text = kept(&format!("{many}{used}"));
    for (place, name) in [(0, "a"), (25, "z"), (26, "aa"), (29, "ad")] {
        let url = format!("url(#{name})");
        assert_eq!(
            text.split("fill=\"").nth(place + 1).unwrap().split('"').next(),
            Some(&*url)
        );
    }
}

#[test]
fn what_others_are_cut_to_is_drawn_elsewhere_as_it_is() {
    let square = square(r##"fill="#123456" clip-path="url(#a)""##);
    let cut = |path: &str| format!(r#"<clipPath id="a"><path {path}/></clipPath>{square}"#);
    let looks = r##"fill="#ff0000" stroke="none" opacity=".5""##;
    // How it looks is of no use where it only cuts, and is all there is to see of it where it is drawn.
    let only_cuts = cut(&format!(r#"id="p" d="M0 0h8v8z" {looks} clip-rule="evenodd""#));
    assert_eq!(kept(&only_cuts), cut(r#"d="M0 0h8v8z" clip-rule="evenodd""#));
    let used = r##"<use href="#b"/>"##;
    let drawn = cut(r##"id="b" d="M0 0h8v8z" opacity=".5" clip-rule="evenodd" fill="#ff0000" stroke="none""##);
    assert_eq!(kept(&format!("{drawn}{used}")), format!("{drawn}{used}"));
    // It cuts to its whole outline even where nothing of it is seen.
    for look in [r#"opacity="0""#, r#"mask="url(#m)""#] {
        let path = format!(r#"id="b" d="M0 0h8v8z" {look}"#);
        let all = format!(r#"<mask id="m"/>{}{used}"#, cut(&path));
        assert_eq!(kept(&all), cut(r#"d="M0 0h8v8z""#), "{look}");
    }
}

#[test]
fn of_two_with_one_name_the_first_counts() {
    let other = r##"<linearGradient id="a"><stop stop-color="#00ff00"/></linearGradient>"##;
    let used = square(r#"fill="url(#a) red""#);
    let painted = square(r#"fill="url(#a)""#);
    assert_eq!(
        kept(&format!("{}{other}{used}", gradient("a"))),
        format!("{}{painted}", gradient("a"))
    );
    // Even one that nothing is left of: this is where it is looked for, and it is no gradient.
    for first in [
        r#"<title id="a">x</title>"#,
        r#"<metadata><x:y id="a"/></metadata>"#,
        r#"<g id="a"/>"#,
        r#"<rect id="a" width="0" height="4"/>"#,
        r#"<path id="a" d="M0 0h1v1z" display="none"/>"#,
    ] {
        assert_eq!(
            kept(&format!("{first}{}{used}", gradient("a"))),
            square(r##"fill="#ff0000""##),
            "{first}"
        );
    }
}

#[test]
fn a_gradient_is_found_before_it_and_after_it() {
    for url in [
        "url(#G)",
        "url( #G )",
        "url('#G')",
        "url( &quot;#G&quot; )",
        "URL(#G)",
        "url(#G) red",
        " url(#G) none ",
    ] {
        let said = format!("{}{}", square(&format!(r#"fill="{url}""#)), gradient("G"));
        assert_eq!(
            kept(&said),
            format!("{}{}", square(r#"fill="url(#a)""#), gradient("a")),
            "{url}"
        );
    }
}

#[test]
fn what_refers_to_nothing_is_painted_in_what_is_said_to_go_there() {
    let empty = r#"<linearGradient id="empty"/>"#;
    for (fill, written) in [
        ("url(#none)", None),
        ("url(#none) none", None),
        ("url(#none) nonsense", None),
        ("url(#none) red", Some("#ff0000")),
        ("url(#none)red", Some("#ff0000")),
        ("url(#none) @accent", Some("@accent")),
        ("url(#none) currentColor", Some("@color")),
        // One that is there and has no color paints nothing.
        ("url(#empty) red", None),
        ("url(#square) red", Some("#ff0000")),
        ("url(other.svg#g) red", Some("#ff0000")),
        ("url() red", Some("#ff0000")),
    ] {
        let other = r#"<defs><rect id="square" width="1" height="1"/></defs>"#;
        let said = format!("{DOT}{empty}{other}{}", square(&format!(r#"fill="{fill}""#)));
        let left = written.map(|color| square(&format!(r#"fill="{color}""#)));
        assert_eq!(kept(&said), format!("{DOT}{}", left.unwrap_or_default()), "{fill}");
    }
}

#[test]
fn a_gradient_can_go_on_from_another() {
    for href in ["href", "xlink:href", "ns1:href"] {
        let said = format!(
            r##"<defs>{}<radialGradient id="r" {href}="#g" cx="5" cy="5" r="4" gradientUnits="userSpaceOnUse"/></defs>{}"##,
            gradient("g"),
            square(r#"fill="url(#r)""#),
        );
        let written = format!(
            r##"<defs>{}<radialGradient id="b" href="#a" cx="5" cy="5" r="4" gradientUnits="userSpaceOnUse"/></defs>{}"##,
            gradient("a"),
            square(r#"fill="url(#b)""#),
        );
        assert_eq!(kept(&said), written, "{href}");
    }
    // Where both are said the new way counts.
    let said = format!(
        r##"{}{}<linearGradient id="r" xlink:href="#g" href="#h" x2="0"/>{}"##,
        gradient("g"),
        r##"<linearGradient id="h"><stop stop-color="#00ff00"/></linearGradient>"##,
        square(r#"fill="url(#r)""#),
    );
    assert!(!kept(&said).contains("#ff0000"));
    // One that goes on from no gradient has no color.
    let none = r##"<defs><rect id="r" width="1" height="1"/><linearGradient id="g" href="#r"/></defs>"##;
    assert_eq!(
        refused(&format!("{none}{}", square(r#"fill="url(#g)""#))),
        DrawingError::Empty
    );
}

#[test]
fn a_gradient_says_where_it_goes() {
    let said = r##"<radialGradient id="a" cx=".5" cy="50%" r="60%" fx="-1" fy="2" fr="0" gradientUnits="UserSpaceOnUse" gradientTransform="translate(1,0)rotate(90)" spreadMethod="Repeat" x1="5" on="x"><stop offset="-1" stop-color="red"/><stop offset="150%" stop-color="#00f8" stop-opacity=".5"/></radialGradient>"##;
    let written = r##"<radialGradient id="a" cx=".5" cy="50%" r="60%" fx="-1" fy="2" fr="0" gradientUnits="userSpaceOnUse" gradientTransform="translate(1) rotate(90)" spreadMethod="repeat"><stop stop-color="#ff0000"/><stop offset="1" stop-color="#0000ff" stop-opacity=".2666667"/></radialGradient>"##;
    let used = square(r#"fill="url(#a)""#);
    assert_eq!(kept(&format!("{said}{used}")), format!("{written}{used}"));
}

#[test]
fn what_is_drawn_again_is_kept_apart() {
    let said = r##"<symbol id="s" viewBox="0,0,8,8" preserveAspectRatio="xMinYMin slice" x="5" overflow="visible"><path d="M0 0h8v8z"/></symbol><use xlink:href="#s" x="2" y="0" width="16" height="16" fill="red"/>"##;
    let written = r##"<symbol id="a" viewBox="0 0 8 8" preserveAspectRatio="xMinYMin slice"><path d="M0 0h8v8z"/></symbol><use href="#a" x="2" width="16" height="16" fill="#ff0000"/>"##;
    assert_eq!(kept(said), written);
    // What is only there to be drawn again stays where it isn't drawn, and nothing else beside it.
    let said = r##"<defs><g id="unused"><path d="M9 9h9"/></g><g><path id="p" d="M0 0h8v8z"/><path d="M9 9h1"/></g></defs><use href="#p" fill="red"/>"##;
    assert_eq!(
        kept(said),
        r##"<defs><path id="a" d="M0 0h8v8z"/></defs><use href="#a" fill="#ff0000"/>"##
    );
    // It doesn't matter whether that is hidden, but a shape that is hidden itself is so everywhere.
    let hidden = r##"<g display="none"><path id="p" d="M0 0h8v8z"/><text>x</text></g><use href="#p" fill="red"/>"##;
    assert_eq!(
        kept(hidden),
        r##"<defs><path id="a" d="M0 0h8v8z"/></defs><use href="#a" fill="#ff0000"/>"##
    );
    let hidden = r##"<defs><path id="p" d="M0 0h8v8z" display="none"/></defs><use href="#p"/>"##;
    assert_eq!(refused(hidden), DrawingError::Empty);
}

#[test]
fn a_layer_that_is_hidden_can_hold_what_others_are_painted_in() {
    // Illustrator writes a gradient into the first layer that has it, and lets the others go on from there.
    let said = format!(
        r##"<g style="display:none"><g>{}<rect width="9" height="9" fill="url(#one)"/><text>x</text></g></g><linearGradient id="two" xlink:href="#one" x2="0"/>{}"##,
        gradient("one"),
        square(r#"fill="url(#two)""#),
    );
    let written = format!(
        r##"<defs>{}</defs><linearGradient id="b" href="#a" x2="0"/>{}"##,
        gradient("a"),
        square(r#"fill="url(#b)""#),
    );
    assert_eq!(kept(&said), written);
}

#[test]
fn a_symbol_can_say_how_large_it_is_itself() {
    let drawn = |symbol: &str, used: &str| {
        let shape = r##"<path d="M0 0h8v8z" fill="#123456"/>"##;
        format!(r##"{DOT}<symbol id="a" viewBox="0 0 8 8"{symbol}>{shape}</symbol><use href="#a"{used}/>"##)
    };
    for (symbol, used, written) in [
        ("", "", ""),
        (r#" width="6" height="25%""#, "", r#" width="6" height="25%""#),
        // It counts only where nothing else is said.
        (
            r#" width="6" height="6""#,
            r#" x="1" width="9""#,
            r#" x="1" width="9" height="6""#,
        ),
        (
            r#" width="0" height="0""#,
            r#" width="9" height="9""#,
            r#" width="9" height="9""#,
        ),
        (r#" width="-6""#, r#" width="-9""#, ""),
    ] {
        assert_eq!(kept(&drawn(symbol, used)), drawn("", written), "{symbol} and {used}");
    }
    for (symbol, used) in [
        ("", r#" width="0""#),
        (r#" height="0""#, r#" width="9""#),
        (r#" width="0%""#, ""),
    ] {
        assert_eq!(kept(&drawn(symbol, used)), DOT, "{symbol} and {used}");
    }
    // Nothing but a symbol goes by a size.
    let shape = r##"<path id="a" d="M0 0h8v8z" fill="#123456"/>"##;
    let said = format!(r##"{shape}<use href="#a" x="9" width="0" height="100%"/>"##);
    assert_eq!(kept(&said), format!(r##"{shape}<use href="#a" x="9"/>"##));
}

#[test]
fn a_clip_can_hold_what_others_refer_to() {
    let said = |inside: &str| {
        format!(
            r#"<clipPath id="c">{}<clipPath id="d">{inside}</clipPath><circle r="4"/></clipPath>{}{}"#,
            gradient("g"),
            square(r#"fill="url(#g)" clip-path="url(#c)""#),
            square(r#"fill="@accent" clip-path="url(#d)""#),
        )
    };
    let written = format!(
        r#"<clipPath id="a">{}<clipPath id="c"><path d="M0 0h8v8z"/></clipPath><circle r="4"/></clipPath>{}{}"#,
        gradient("b"),
        square(r#"fill="url(#b)" clip-path="url(#a)""#),
        square(r#"fill="@accent" clip-path="url(#c)""#),
    );
    assert_eq!(kept(&said(r#"<path d="M0 0h8v8z"/>"#)), written);
    assert!(!kept(&said("")).contains("@accent"));
}

#[test]
fn a_use_of_nothing_is_gone() {
    for used in [
        "<use/>",
        r#"<use href=""/>"#,
        r##"<use href="#"/>"##,
        r##"<use href="#none"/>"##,
        r#"<use href="none"/>"#,
        r#"<use href="other.svg#dot"/>"#,
        r##"<use href="#g"/>"##,
        r##"<use href="#c"/>"##,
        r##"<use href="#empty"/>"##,
    ] {
        let others = r#"<defs><linearGradient id="g"/><clipPath id="c"/><g id="empty"/></defs>"#;
        assert_eq!(kept(&format!("{DOT}{others}<g>{used}</g>")), DOT, "{used}");
    }
}

#[test]
fn what_cuts_a_shape_says_its_outline_only() {
    let said = r#"<clipPath id="c" clipPathUnits="userSpaceOnUse" transform="scale(2)"><rect width="4" height="4" fill="red" stroke="blue" stroke-width="3" opacity="0"/><path d="M0 0h4v4z" clip-rule="evenodd" fill-rule="evenodd" display="none"/><g><circle r="4"/></g><text>x</text></clipPath>"#;
    let used = |name: &str| format!(r##"<circle r="5" fill="#123456" clip-path="url(#{name})"/>"##);
    let written = r#"<clipPath id="a" transform="scale(2)"><rect width="4" height="4"/></clipPath>"#;
    // What isn't a shape can't cut, but it isn't a shape there either.
    assert_eq!(refused(&[said, &used("c")].concat()), DrawingError::NotShapes);
    let said = said.replace("<text>x</text>", "");
    assert_eq!(kept(&[&*said, &used("c")].concat()), [written, &used("a")].concat());
}

#[test]
fn a_shape_cut_to_nothing_is_gone() {
    let cut = r#"<circle r="5" clip-path="url(#c)"/><circle r="5" mask="url(#m)"/>"#;
    for apart in [
        r#"<clipPath id="c"/><mask id="m"/>"#,
        r#"<clipPath id="c"><rect width="0" height="4"/></clipPath><mask id="m"><rect width="4" height="4" fill="none"/></mask>"#,
        r#"<clipPath id="c"><g><rect width="4" height="4"/></g></clipPath><mask id="m" height="0"><rect width="4" height="4" fill="white"/></mask>"#,
    ] {
        assert_eq!(kept(&format!("{DOT}{apart}{cut}")), DOT, "{apart}");
    }
    // Without one it isn't cut at all.
    let whole = r##"<circle r="5" fill="#123456"/>"##;
    for apart in ["", r#"<g id="c"/><g id="m"/>"#] {
        let cut = whole.replace("/>", r#" clip-path="url(#c)" mask="url(#m)"/>"#);
        assert_eq!(kept(&format!("{apart}{cut}")), whole, "{apart}");
    }
    for none in ["none", "url(other.svg#c)", "circle(5px)", ""] {
        assert_eq!(
            kept(&whole.replace("/>", &format!(r#" clip-path="{none}"/>"#))),
            whole,
            "{none}"
        );
    }
}

#[test]
fn a_mask_says_what_it_takes_from_what_is_in_it() {
    let said = r#"<mask id="m" style="mask-type:alpha" maskUnits="userSpaceOnUse" maskContentUnits="userSpaceOnUse" x="0" y="1" width="8" height="50%"><path d="M0 0h8v8z" fill="white"/><circle r="3"/></mask><rect width="8" height="8" mask="url(#m)" fill="@accent"/>"#;
    let written = r##"<mask id="a" x="0" y="1" width="8" height="50%" maskUnits="userSpaceOnUse" mask-type="alpha" fill="#000000"><path d="M0 0h8v8z" fill="#ffffff"/><circle r="3"/></mask><rect width="8" height="8" fill="@accent" mask="url(#a)"/>"##;
    assert_eq!(kept(said), written);
    // Its colors aren't seen, so they are none of the drawing's.
    assert_eq!(read(&framed(said)).colors(), []);
    let usual = said
        .replace("alpha", "luminance")
        .replace(r#"maskUnits="userSpaceOnUse""#, r#"maskUnits="objectBoundingBox""#);
    let text = kept(&usual);
    assert!(!text.contains("mask-type") && !text.contains("Units"), "{text}");
}

#[test]
fn a_mask_that_comes_to_nothing_says_nothing_of_where_it_is() {
    let masked = |place: &str, shape: &str| {
        let text = kept(&format!(
            r##"<mask id="m" {place}><path d="M0 0h8v8z" fill="#ffffff"/></mask><g mask="url(#m)">{shape}</g>"##
        ));
        text.contains("width=\".5\"")
    };
    let place = r#"x="0" y="0" width=".5" height=".5""#;
    let square = r##"<path d="M4 4h8v8z" fill="#123456"/>"##;
    assert!(masked(place, square));
    // A box that is far away for how thin it is.
    let thin = r##"<path d="M4 900000h8v.0001h-8z" fill="#123456"/>"##;
    assert!(!masked(place, thin));
    // One of nothing at all: a line that goes straight across.
    let flat = r##"<path d="M4 4h8" stroke="#123456"/>"##;
    assert!(!masked(place, flat));
    // In the units of the drawing it doesn't go by that box.
    assert!(masked(&format!(r#"{place} maskUnits="userSpaceOnUse""#), flat));
}

#[test]
fn a_circle_of_references_is_cut() {
    for circle in [
        r##"<g id="a"><use href="#a"/></g>"##,
        r##"<g id="a"><use href="#b"/></g><g id="b"><use href="#a"/></g>"##,
        r##"<symbol id="a"><use href="#b"/></symbol><symbol id="b"><use href="#c"/></symbol><symbol id="c"><use href="#a"/></symbol><use href="#a"/>"##,
        r##"<use id="a" href="#a"/>"##,
        r##"<use id="a" href="#b"/><use id="b" href="#a"/>"##,
    ] {
        assert_eq!(kept(&format!("{DOT}{circle}")), DOT, "{circle}");
    }
    // What is left once it is cut is what there is to see without it.
    let own = r##"<g id="a"><path d="M0 0h8v8z" fill="#ff0000"/><use href="#a" x="5"/></g>"##;
    assert_eq!(kept(own), r##"<path d="M0 0h8v8z" fill="#ff0000"/>"##);
}

#[test]
fn gradients_clips_and_masks_in_a_circle_are_cut() {
    let stop = r##"<stop stop-color="#ff0000"/>"##;
    let used = square(r#"fill="url(#a)""#);
    for circle in [
        format!(r##"<linearGradient id="a" href="#a">{stop}</linearGradient>"##),
        format!(
            r##"<linearGradient id="a" href="#b">{stop}</linearGradient><linearGradient id="b" href="#a">{stop}</linearGradient>"##
        ),
    ] {
        let text = kept(&format!("{circle}{used}"));
        let hrefs = text.matches("href=").count();
        assert!(hrefs < circle.matches("href=").count(), "{text}");
    }
    // Two that only go on from each other have no color.
    let bare = r##"<linearGradient id="a" href="#b"/><linearGradient id="b" href="#a"/>"##;
    assert_eq!(kept(&format!("{DOT}{bare}{used}")), DOT);
    for (kind, said) in [("clipPath", "clip-path"), ("mask", "mask")] {
        for circle in [
            format!(r##"<{kind} id="a" {said}="url(#a)"><path d="M0 0h8v8z" fill="#ffffff"/></{kind}>"##),
            format!(r##"<{kind} id="a"><path d="M0 0h8v8z" fill="#ffffff" {said}="url(#a)"/></{kind}>"##),
            format!(
                r##"<{kind} id="a"><path d="M0 0h8v8z" fill="#ffffff" {said}="url(#b)"/></{kind}><{kind} id="b"><path d="M0 0h8v8z" fill="#ffffff" {said}="url(#a)"/></{kind}>"##
            ),
        ] {
            let text = kept(&format!(
                r##"{circle}<path d="M0 0h8v8z" fill="#123456" {said}="url(#a)"/>"##
            ));
            // Each of them still is there once, and refers to no other that leads back to it.
            assert_eq!(
                text.matches(&format!("<{kind}")).count(),
                circle.matches(&format!("<{kind}")).count(),
                "{text}"
            );
            assert_eq!(text.matches("url(#").count(), circle.matches("url(#").count(), "{text}");
        }
    }
}

#[test]
fn a_shape_is_not_in_itself_by_way_of_what_paints_it() {
    // A mask that draws only what it is the mask of shows nothing of it, and a clip that uses only what it cuts
    // neither.
    for said in [
        r##"<path id="p" d="M0 0h8v8z" fill="#ffffff" mask="url(#m)"/><mask id="m"><use href="#p"/></mask>"##,
        r##"<path id="p" d="M0 0h8v8z" fill="#ffffff" clip-path="url(#c)"/><clipPath id="c"><use href="#p"/></clipPath>"##,
    ] {
        assert_eq!(kept(&format!("{DOT}{said}")), DOT, "{said}");
    }
    // What is in the mask that it has is without it.
    let said = r##"<mask id="m"><g id="g" mask="url(#m)"><use href="#g"/><path d="M0 0h8v8z" fill="#ffffff"/></g></mask><use href="#g"/>"##;
    let written = r##"<defs><g id="a"><path d="M0 0h8v8z" fill="#ffffff"/></g></defs><use href="#a"/>"##;
    assert_eq!(kept(said), written);
}

#[test]
fn a_pattern_counts_where_something_is_painted_in_it() {
    let pattern = r#"<pattern id="p" width="4" height="4"><circle r="1"/></pattern>"#;
    for painted in [
        square(r#"fill="url(#p)""#),
        square(r#"fill="url(#p) red""#),
        r#"<path d="M0 0h4" stroke="url(#p)"/>"#.to_owned(),
        r#"<g fill="url(#p)"><rect width="4" height="4"/></g>"#.to_owned(),
        r##"<defs><rect id="r" width="4" height="4" fill="url(#p)"/></defs><use href="#r"/>"##.to_owned(),
    ] {
        assert_eq!(
            refused(&format!("{pattern}{painted}")),
            DrawingError::NotShapes,
            "{painted}"
        );
    }
    // One that is only kept is no harm, and neither is a shape that isn't drawn.
    assert_eq!(kept(&format!("{pattern}{DOT}")), DOT);
    let hidden =
        r#"<rect width="0" height="4" fill="url(#p)"/><defs><rect width="4" height="4" fill="url(#p)"/></defs>"#;
    assert_eq!(kept(&format!("{pattern}{DOT}{hidden}")), DOT);
}
