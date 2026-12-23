//! The paints of a drawing: colors in every way they are written, the names of the window's, and the style sheets that
//! say them.

use super::*;

/// What a square painted in `fill` says of it: its fill, and how much of it there is where that is said.
fn fill(fill: &str) -> String {
    let quote = if fill.contains('"') { '\'' } else { '"' };
    let text = kept(&format!(
        r#"{DOT}<rect width="4" height="4" fill={quote}{fill}{quote}/>"#
    ));
    let Some(text) = text.strip_prefix(DOT) else {
        // The paint isn't said, so the square has that of the drawing.
        assert_eq!(
            kept(r#"<rect width="4" height="4"/>"#),
            r##" fill="#000000"><rect width="4" height="4"/>"##
        );
        return "unsaid".to_owned();
    };
    if text.is_empty() {
        return "none".to_owned();
    }
    let said = text
        .strip_prefix(r#"<rect width="4" height="4" fill=""#)
        .unwrap()
        .strip_suffix("\"/>")
        .unwrap();
    said.replace(r#"" fill-opacity=""#, " ")
}

/// A theme's color for each role, all of them different.
fn window(role: Role) -> Color {
    let place = Role::ALL.iter().position(|known| *known == role).unwrap();
    Color([u8::try_from(place).unwrap() * 10, 100, 200])
}

#[test]
fn every_way_to_write_a_color_is_read() {
    for (said, written) in [
        ("#f80", "#ff8800"),
        ("#F80", "#ff8800"),
        ("#f80f", "#ff8800"),
        ("#f808", "#ff8800 .5333333"),
        ("#0d99ff", "#0d99ff"),
        ("#0D99FFFF", "#0d99ff"),
        ("#0D99FF80", "#0d99ff .5019608"),
        ("rgb(255,128,0)", "#ff8000"),
        ("rgb( 255 , 128 , 0 )", "#ff8000"),
        ("rgb(255 128 0)", "#ff8000"),
        ("RGB(255 128 0 / 1)", "#ff8000"),
        ("rgb(255 128 0 / 50%)", "#ff8000 .5"),
        ("rgb(100%, 50%, 0%)", "#ff8000"),
        ("rgb(300 -5 12.6)", "#ff000d"),
        ("rgba(255,128,0,.25)", "#ff8000 .25"),
        ("rgba(255,128,0,2)", "#ff8000"),
        ("hsl(24, 100%, 50%)", "#ff6600"),
        ("hsl(24deg 100% 50%)", "#ff6600"),
        ("hsl(.5turn 100% 25%)", "#008080"),
        ("hsl(-120 100% 50%)", "#0000ff"),
        ("hsl(480 100% 50%)", "#00ff00"),
        ("hsl(0 0% 50%)", "#808080"),
        ("hsl(0 0% 0%)", "#000000"),
        ("hsl(0 100% 100%)", "#ffffff"),
        ("hsla(210, 80%, 45%, 40%)", "#1773cf .4"),
        ("red", "#ff0000"),
        ("RebeccaPurple", "#663399"),
        ("  steelblue ", "#4682b4"),
        ("lightgoldenrodyellow", "#fafad2"),
        ("yellowgreen", "#9acd32"),
        ("aliceblue", "#f0f8ff"),
        ("#fff icc-color(sRGB, 1, 1, 1)", "#ffffff"),
        ("var(--ink, tomato)", "#ff6347"),
        ("var(--ink, var(--other, #abc))", "#aabbcc"),
        ("var(--ink, rgb(1 2 3 / 50%))", "#010203 .5"),
        ("none", "none"),
        ("None", "none"),
        ("transparent", "none"),
        ("#f800", "none"),
        ("rgba(1,2,3,0)", "none"),
    ] {
        assert_eq!(fill(said), written, "{said}");
    }
}

#[test]
fn what_is_no_color_is_not_said() {
    for said in [
        "",
        "#",
        "#f",
        "#ff",
        "#fffff",
        "#fffffff",
        "#fffffffff",
        "#ggg",
        "# fff",
        "#ff\u{e9}",
        "ff8800",
        "redd",
        "re d",
        "rgb()",
        "rgb(1,2)",
        "rgb(1,2,3,4,5)",
        "rgb(1 2 3 / )",
        "rgb(1 2 3 / 1em)",
        "rgb(1 2 3",
        "rgb 1 2 3",
        "rgb(a,b,c)",
        "rgb(NaN 0 0)",
        "rgb(1px 2px 3px)",
        "hsl(1em 5% 5%)",
        "lab(50% 40 59)",
        "color(display-p3 1 0 0)",
        "color-mix(in srgb, red, blue)",
        "device-cmyk(0 1 1 0)",
        "inherit",
        "initial",
        "context-fill",
        "ButtonFace",
        "var(--ink)",
        "var(--ink, )",
        "var(--ink, red",
        "expression(alert(1))",
        "javascript:alert(1)",
        "red;stroke:blue",
        "red url(#a)",
        "@",
        "@@accent",
        "@nothing",
        "@accent-",
        "@accent-0",
        "@accent-00",
        "@accent-100",
        "@accent-5.5",
        "@accent--5",
        "@accent- 5",
        "@accent -5",
        "@accent-1e1",
        "@accent-5%",
        "accent",
        "@accent/50",
        "@accent,red",
        "@surface",
        "@\u{430}ccent",
    ] {
        assert_eq!(fill(said), "unsaid", "{said:?}");
    }
}

#[test]
fn the_colors_of_the_window_have_names() {
    for role in Role::ALL {
        let name = format!("@{}", role.slot());
        assert_eq!(fill(&name), name);
        for much in [1, 9, 10, 42, 99] {
            assert_eq!(fill(&format!("{name}-{much}")), format!("{name}-{much}"));
        }
    }
    for (said, written) in [
        ("@color", "@color"),
        ("@light", "@light"),
        ("@dark-50", "@dark-50"),
        ("@Accent", "@accent"),
        ("@ACCENT-20", "@accent-20"),
        ("@accent-05", "@accent-5"),
        (" @accent ", "@accent"),
        ("currentColor", "@color"),
        ("currentcolor", "@color"),
        ("var(--accent, @accent)", "@accent"),
    ] {
        assert_eq!(fill(said), written, "{said}");
    }
}

#[test]
fn a_name_becomes_the_color_it_is_for() {
    let own = color("#4080c0");
    let shown = |name: &str| {
        let drawing = read(&framed(&format!(r#"<rect width="4" height="4" fill="{name}"/>"#)));
        let svg = drawing.svg(None, own, window);
        assert_eq!(svg.len(), drawing.text().len() + 7 - name.len());
        let (_, fill) = svg.split_once(r#" fill=""#).unwrap();
        color(fill.split_once('"').unwrap().0)
    };
    for role in Role::ALL.iter().copied() {
        assert_eq!(shown(&format!("@{}", role.slot())), window(role));
        let part = shown(&format!("@{}-20", role.slot()));
        assert_eq!(part, window(Role::Window).toward(window(role), 0.2));
    }
    assert_eq!(shown("@color"), own);
    assert_eq!(shown("@light"), own.toward(Color::WHITE, 0.35));
    assert_eq!(shown("@dark"), own.toward(Color::BLACK, 0.35));
    assert_eq!(
        shown("@dark-50"),
        window(Role::Window).toward(own.toward(Color::BLACK, 0.35), 0.5)
    );
    assert_eq!(shown("#010203"), color("#010203"));
}

#[test]
fn how_much_there_is_of_a_color_is_said_beside_it() {
    let square = |said: &str| {
        let text = kept(&format!(r#"<path d="M0 0h8v8z" {said}/>"#));
        text.strip_prefix(r#"<path d="M0 0h8v8z""#)
            .unwrap()
            .strip_suffix("/>")
            .unwrap()
            .trim()
            .to_owned()
    };
    for (said, written) in [
        (
            r##"fill="#ff000080" fill-opacity=".5""##,
            r##"fill="#ff0000" fill-opacity=".2509804""##,
        ),
        (
            r#"fill="rgba(255,0,0,.5)" fill-opacity="50%" opacity=".5""#,
            r##"opacity=".5" fill="#ff0000" fill-opacity=".25""##,
        ),
        (r#"fill="red" fill-opacity="1""#, r##"fill="#ff0000""##),
        (r#"fill="red" fill-opacity="2""#, r##"fill="#ff0000""##),
        (r#"fill="red" fill-opacity="nonsense""#, r##"fill="#ff0000""##),
        (
            r#"fill="none" stroke="rgb(0 0 255 / .5)" stroke-opacity=".5""#,
            r##"fill="none" stroke="#0000ff" stroke-opacity=".25""##,
        ),
        (
            r#"fill="@accent" fill-opacity=".3""#,
            r#"fill="@accent" fill-opacity=".3""#,
        ),
    ] {
        assert_eq!(square(said), written, "{said}");
    }
    // Where all of a fill is let through nothing of it is left to see.
    for said in [
        r#"fill="red" fill-opacity="0""#,
        r#"fill="red" fill-opacity="1e-9""#,
        r#"fill="none""#,
        r#"fill="transparent""#,
    ] {
        assert_eq!(kept(&format!(r#"{DOT}<path d="M0 0h8v8z" {said}/>"#)), DOT, "{said}");
    }
}

#[test]
fn what_is_in_a_group_takes_only_the_paint_from_it() {
    // Half of a color said for a group is half of that color, and no less of another.
    let said = r##"<g fill="#ff000080"><path d="M0 0h1v1z"/><path d="M0 0h2v2z" fill="blue"/><path d="M0 0h3v3z" fill-opacity=".5"/><path d="M0 0h4v4z" fill="#0f08" fill-opacity="1"/></g>"##;
    let written = r##"<g fill="#ff0000" fill-opacity=".5019608"><path d="M0 0h1v1z"/><path d="M0 0h2v2z" fill="#0000ff" fill-opacity="1"/><path d="M0 0h3v3z" fill-opacity=".2509804"/><path d="M0 0h4v4z" fill="#00ff00" fill-opacity=".5333333"/></g>"##;
    assert_eq!(kept(said), written);
}

#[test]
fn a_drawing_without_a_paint_says_that_it_is_black() {
    let shape = r#"<path d="M0 0h8v8z"/>"#;
    assert_eq!(kept(shape), format!(r##" fill="#000000">{shape}"##));
    assert_eq!(read(&framed(shape)).colors(), [Color::BLACK]);
    // Not where nothing takes it, and not where it was said.
    let line = r##"<path d="M1 1h1" fill="none" stroke="#123456"/>"##;
    assert_eq!(kept(line), line);
    let said = format!(r#"{START} fill="@accent">{shape}</svg>"#);
    assert_eq!(cleaned(&said), said);
    // A stop without a color is black as well.
    let stops = r#"<linearGradient id="a"><stop/><stop offset="1" stop-opacity="0"/></linearGradient><path d="M0 0h8v8z" fill="url(#a)"/>"#;
    let written = r##"<linearGradient id="a"><stop stop-color="#000000"/><stop offset="1" stop-color="#000000" stop-opacity="0"/></linearGradient><path d="M0 0h8v8z" fill="url(#a)"/>"##;
    assert_eq!(kept(stops), written);
}

#[test]
fn a_rule_counts_more_than_an_attribute_and_a_style_more_than_a_rule() {
    let painted = |rules: &str, said: &str| {
        let text = kept(&format!(r#"<style>{rules}</style><rect width="4" height="4" {said}/>"#));
        // What is said of the outermost element comes before.
        let (_, fill) = text.rsplit_once(r#"fill=""#).unwrap();
        fill.split_once('"').unwrap().0.to_owned()
    };
    let (red, green, blue) = ("#ff0000", "#008000", "#0000ff");
    for (rules, said, written) in [
        ("", r#"fill="red""#, red),
        ("rect{fill:green}", r#"fill="red""#, green),
        ("*{fill:green}", r#"fill="red""#, green),
        ("rect{fill:green}", r#"fill="red" style="fill:blue""#, blue),
        ("rect{fill:green !important}", r#"style="fill:blue""#, green),
        ("rect{fill:green!IMPORTANT}", r#"style="fill:blue ! important""#, blue),
        // The one that is more exact counts, wherever it stands, and of two alike the last.
        ("#x{fill:blue}.a{fill:green}rect{fill:red}", r#"id="x" class="a""#, blue),
        (".a{fill:blue}rect{fill:red}*{fill:green}", r#"class="a""#, blue),
        (".a.b{fill:blue}.a{fill:red}", r#"class="b a""#, blue),
        ("rect.a{fill:blue}.a{fill:red}", r#"class="a""#, blue),
        (".a{fill:red}.b{fill:blue}", r#"class="b a""#, blue),
        ("rect#x.a{fill:blue}", r#"id="x" class="a""#, blue),
        (".a{fill:red;fill:blue}", r#"class="a""#, blue),
        // One that doesn't read leaves the one before it.
        (".a{fill:blue;fill:color(display-p3 1 0 0)}", r#"class="a""#, blue),
        ("rect{fill:nonsense}", r#"fill="blue""#, blue),
        // Selectors one after another, and those that aren't simple.
        (".x, .a ,rect.z{fill:blue}", r#"class="a""#, blue),
        (
            "g rect, .a > .b, rect:hover, rect[id], rect::before, .a+.a, ~rect{fill:red}rect{fill:blue}",
            r#"class="a b" id="x""#,
            blue,
        ),
        (".A{fill:red}Rect{fill:red}", r#"class="a" fill="blue""#, blue),
        ("svg|rect{fill:red}", r#"fill="blue""#, blue),
        // What else a sheet has.
        ("/* .a{fill:red} */.a{fill:/* x */blue}", r#"class="a""#, blue),
        ("@import url(http://a.b/c.css);.a{fill:blue}", r#"class="a""#, blue),
        (
            "@charset 'x';@font-face{font-family:x;src:url(http://a.b/c)}.a{fill:blue}",
            r#"class="a""#,
            blue,
        ),
        ("@media screen{.a{fill:red}}.a{fill:blue}", r#"class="a""#, blue),
        (
            "@media screen{.a{fill:red}.b{fill:red}}",
            r#"class="a" fill="blue""#,
            blue,
        ),
        ("@keyframes x{from{fill:red}to{fill:red}}", r#"fill="blue""#, blue),
        (".a{font-family:'};{';fill:blue}", r#"class="a""#, blue),
        (".a{background:url(data:x;y,{});fill:blue}", r#"class="a""#, blue),
        ("<![CDATA[.a{fill:blue}]]>", r#"class="a""#, blue),
        (" <!-- .a{fill:red} --> .a{fill:blue}", r#"class="a""#, blue),
        (".a{fill:blue", r#"class="a""#, blue),
        ("}.a{fill:red}", r#"class="a" fill="blue""#, blue),
        (".a{}{}", r#"class="a" fill="blue""#, blue),
    ] {
        assert_eq!(painted(rules, said), written, "{rules} for {said}");
    }
}

#[test]
fn a_sheet_can_say_all_that_an_attribute_can() {
    let said = r##"<style type="text/css">
        .a { stroke : #0F0 ; stroke-width : 2px ; stroke-dasharray: 3px, 1px; opacity: 50%; fill: none; }
        circle { r: 6px; cx: 12px; cy: 12px; transform: translate(2px, 0) }
        .s { stop-color: rgb(1, 2, 3); stop-opacity: 0.5 }
        #cut { clip-path: url( "#c" ) }
        g { fill: url(#g); }
    </style>
    <linearGradient id="g"><stop class="s"/></linearGradient>
    <clipPath id="c"><rect width="4" height="4"/></clipPath>
    <circle class="a"/><g><path id="cut" d="M0 0h8v8z"/></g>"##;
    let written = r##"<linearGradient id="a"><stop stop-color="#010203" stop-opacity=".5"/></linearGradient><clipPath id="b"><rect width="4" height="4"/></clipPath><circle cx="12" cy="12" r="6" transform="translate(2)" opacity=".5" stroke-width="2" stroke-dasharray="3 1" fill="none" stroke="#00ff00"/><g fill="url(#a)"><path d="M0 0h8v8z" clip-path="url(#b)"/></g>"##;
    assert_eq!(kept(said), written);
}

#[test]
fn the_color_there_is_most_of_comes_first() {
    let drawing = read(&framed(
        r##"<g fill="#111111" stroke="#222222"><path d="M0 0h1v1z" fill="#333"/><path d="M0 0h2v2z" fill="#333333" stroke="#444"/></g><path d="M0 0h3v3z" fill="@accent" stroke="rgb(68 68 68 / 50%)"/><path d="M0 0h4v4z" fill="#333"/>"##,
    ));
    assert_eq!(
        drawing.colors(),
        ["#333333", "#444444", "#111111", "#222222"].map(color)
    );
    let icon = read(samples::LUCIDE);
    assert_eq!(icon.colors(), []);
}

#[test]
fn a_color_can_be_changed_for_another() {
    let said = r##"<linearGradient id="a"><stop stop-color="#112233" stop-opacity=".5"/></linearGradient><mask id="b"><path d="M0 0h1v1z" fill="#112233"/></mask><path d="M0 0h2v2z" fill="#112233" stroke="#445566"/><path d="M0 0h3v3z" fill="url(#a)" mask="url(#b)"/>"##;
    let drawing = read(&framed(said));
    let (from, other) = (color("#112233"), color("#445566"));
    let named = drawing.with(from, Ink::Of(Role::Accent));
    // What a mask is painted in says how much shows, and stays.
    let written = said
        .replace(r##"stop-color="#112233""##, r#"stop-color="@accent""#)
        .replace(r##"fill="#112233" stroke"##, r#"fill="@accent" stroke"#);
    assert_eq!(**named.text(), *framed(&written));
    assert_eq!(named.colors(), [other]);
    assert_eq!(read(named.text()), named);
    assert_ne!(named.id(), drawing.id());
    let same = drawing.with(from, Ink::Is(other));
    assert_eq!(same.colors(), [other]);
    // One that isn't there changes nothing, and neither does one for itself.
    assert_eq!(drawing.with(color("#000000"), Ink::Of(Role::Text)), drawing);
    assert_eq!(drawing.with(from, Ink::Is(from)), drawing);
    // Black that nobody said is one of them.
    let black = read(&framed(r#"<path d="M0 0h8v8z"/>"#)).with(Color::BLACK, Ink::Of(Role::Text));
    assert_eq!(
        **black.text(),
        format!(r#"{START} fill="@text"><path d="M0 0h8v8z"/></svg>"#)
    );
}

#[test]
fn every_sample_can_be_drawn_in_the_colors_of_a_window() {
    for (name, svg) in samples::ALL {
        let mut drawing = read(svg);
        for sign in [None, Some(r#"<path d="M4 4h16"/>"#)] {
            let shown = drawing.svg(sign, color("#d9a441"), window);
            assert!(!shown.contains('@') && !shown.contains("mark"), "{name}: {shown}");
            // It is an SVG that says the same with colors in the place of the names.
            assert_eq!(read(&shown).sides(), drawing.sides(), "{name}");
        }
        for from in drawing.colors() {
            drawing = drawing.with(from, Ink::Of(Role::Accent));
            assert!(!drawing.colors().contains(&from), "{name}");
        }
        assert_eq!(drawing.colors(), [], "{name}");
    }
}
