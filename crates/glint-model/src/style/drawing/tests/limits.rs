//! How much there can be in a drawing: files that are too large, and small ones that would take forever to draw.

use super::*;

/// A shape that can be seen.
const SQUARE: &str = r##"<path d="M0 0h8v8z" fill="#123456"/>"##;

/// Whether `inside` can be a drawing. It isn't one only for what it takes to draw it.
fn fits(inside: &str) -> bool {
    match Drawing::read(&framed(inside)) {
        Ok(drawing) => {
            check(drawing.text());
            true
        }
        Err(DrawingError::TooBig) => false,
        Err(error) => panic!("{error:?} for {inside}"),
    }
}

/// `inside` in `count` elements that start with `open` and end with `close`.
fn nested(open: &str, inside: &str, close: &str, count: usize) -> String {
    [&open.repeat(count), inside, &close.repeat(count)].concat()
}

#[test]
fn a_file_can_have_so_many_bytes() {
    let space = |bytes: usize| {
        let svg = framed(SQUARE);
        let more = " ".repeat(bytes - svg.len());
        [svg, more].concat()
    };
    assert_eq!(read(&space(Drawing::MOST_BYTES)), read(&framed(SQUARE)));
    assert_eq!(
        Drawing::read(&space(Drawing::MOST_BYTES + 1)),
        Err(DrawingError::TooBig)
    );
}

#[test]
fn a_drawing_can_have_so_many_elements() {
    // The outermost is one of them, and so is one that doesn't show.
    let many = |count: usize| ["<g/>".repeat(count - 2), SQUARE.to_owned()].concat();
    assert!(fits(&many(6000)));
    assert!(!fits(&many(6001)));
    assert_eq!(refused(&"<a:b/>".repeat(6000)), DrawingError::TooBig);
}

#[test]
fn elements_can_be_so_deep_in_each_other() {
    // The outermost one and the shape are two of the forty.
    assert!(fits(&nested("<g>", SQUARE, "</g>", 38)));
    assert!(!fits(&nested("<g>", SQUARE, "</g>", 39)));
    // A file that is nothing but one element in another doesn't get far.
    assert!(!fits(&nested("<g>", SQUARE, "</g>", 8000)));
    assert_eq!(refused(&"<g>".repeat(20_000)), DrawingError::TooBig);
    assert_eq!(refused(&nested("<x:y>", "", "</x:y>", 5000)), DrawingError::TooBig);
}

#[test]
fn what_is_drawn_again_counts_each_time() {
    // Ten of ten of ten and so on, of a few lines each.
    let bomb = |levels: usize| {
        let level = |level: usize| {
            let used = format!(r##"<use href="#g{}"/>"##, level - 1).repeat(10);
            format!(r#"<g id="g{level}">{used}</g>"#)
        };
        let all: String = (1..=levels).map(level).collect();
        format!(r#"<path id="g0" d="M0 0h1v1z"/>{all}"#)
    };
    assert!(fits(&bomb(3)));
    assert!(!fits(&bomb(4)));
    assert!(!fits(&bomb(40)));
    assert!(!fits(&bomb(300)));
    // In gradients, clips and masks it is the same.
    let clips = |levels: usize| {
        let cut = |level: usize| format!(r#"<path d="M0 0h8v8z" clip-path="url(#c{level})"/>"#);
        let level = |level: usize| format!(r#"<clipPath id="c{level}">{}</clipPath>"#, cut(level - 1).repeat(12));
        let all: String = (1..=levels).map(level).collect();
        format!(
            r#"<clipPath id="c0"><path d="M0 0h1v1z"/></clipPath>{all}{}"#,
            cut(levels)
        )
    };
    assert!(fits(&clips(1)));
    assert!(!fits(&clips(4)));
    assert!(!fits(&clips(60)));
}

#[test]
fn long_chains_of_references_are_no_drawing() {
    let chain = |count: usize| {
        let links = (1..count).map(|at| format!(r##"<g id="g{at}"><use href="#g{}"/></g>"##, at + 1));
        let links: String = links.collect();
        format!(r##"<defs>{links}<path id="g{count}" d="M0 0h8v8z"/></defs><use href="#g1"/>"##)
    };
    assert!(fits(&chain(20)));
    assert!(!fits(&chain(40)));
    assert!(!fits(&chain(1200)));
    // Gradients that go on from each other are followed too.
    let gradients = |count: usize| {
        let links = (1..count).map(|at| format!(r##"<linearGradient id="g{at}" href="#g{}"/>"##, at + 1));
        let links: String = links.collect();
        let last = r##"<linearGradient id="gX"><stop stop-color="#ff0000"/></linearGradient>"##
            .replace('X', &count.to_string());
        format!(r#"{links}{last}<path d="M0 0h8v8z" fill="url(#g1)"/>"#)
    };
    assert!(fits(&gradients(1000)));
}

#[test]
fn a_gradient_can_have_so_many_colors() {
    let gradient = |count: usize| {
        let stops = r##"<stop stop-color="#ff0000"/>"##.repeat(count);
        format!(r#"<linearGradient id="g">{stops}</linearGradient><path d="M0 0h8v8z" fill="url(#g)"/>"#)
    };
    assert!(fits(&gradient(100)));
    assert!(!fits(&gradient(101)));
}

#[test]
fn a_sheet_can_have_so_many_rules() {
    let rules = |count: usize| format!("<style>{}</style>{SQUARE}", ".a{r:1}".repeat(count));
    assert!(fits(&rules(2000)));
    assert!(!fits(&rules(2001)));
    // What they say of all the elements together counts too.
    let said = |count: usize| {
        let says = "r:1;".repeat(100);
        format!("<style>g{{{says}}}</style>{}{SQUARE}", "<g/>".repeat(count))
    };
    assert!(fits(&said(1900)));
    assert!(!fits(&said(2100)));
}

#[test]
fn a_drawing_can_take_so_many_sheets_to_draw() {
    // One that shows through needs a sheet of its own, and all of those it is in are there at the time.
    let faded = |count: usize| {
        nested(
            r#"<g opacity=".5">"#,
            r##"<path d="M0 0h24v24z" fill="#123456"/>"##,
            "</g>",
            count,
        )
    };
    assert!(fits(&faded(32)));
    assert!(!fits(&faded(33)));
    let wide = |count: usize, side: u32| {
        nested(
            r#"<g opacity=".5">"#,
            &format!(r##"<path d="M0 0h{side}v{side}z" fill="#123456"/>"##),
            "</g>",
            count,
        )
    };
    // What is larger than the drawing needs a larger one, up to five times as wide and as high.
    assert!(fits(&wide(1, 1000)));
    assert!(!fits(&wide(2, 1000)));
    assert!(fits(&wide(8, 48)));
    assert!(!fits(&wide(9, 48)));
    // One after another they aren't needed at a time, but each takes long to fill.
    let row = |count: usize| r##"<path d="M0 0h24v24z" fill="#123456" opacity=".5"/>"##.repeat(count);
    assert!(fits(&row(1000)));
    let clip = r#"<clipPath id="c"><path d="M0 0h24v24z"/></clipPath>"#;
    let cut = r##"<path d="M0 0h1v1z" fill="#123456" clip-path="url(#c)"/>"##.repeat(900);
    assert!(fits(&format!("{clip}{cut}")));
}

#[test]
fn all_of_a_drawing_can_be_painted_over_so_many_times() {
    // Where nothing is seen through, each square still takes as long as the first.
    let squares = |count: usize, side: u32, paint: &str| {
        format!(r#"<path d="M0 0h{side}v{side}z" fill="{paint}"/>"#).repeat(count)
    };
    assert!(fits(&squares(1000, 24, "red")));
    assert!(!fits(&squares(1001, 24, "red")));
    // Small ones are little work, and what is past the edge of the drawing none.
    assert!(fits(&squares(1200, 12, "red")));
    assert!(fits(&squares(900, 200, "red")));
    // Each color of a gradient is looked at for each point.
    let gradient = |colors: usize, count: usize| {
        let stops = r##"<stop stop-color="#ff0000"/>"##.repeat(colors);
        let squares = squares(count, 24, "url(#g)");
        format!(r#"<linearGradient id="g">{stops}</linearGradient>{squares}"#)
    };
    assert!(fits(&gradient(4, 500)));
    assert!(!fits(&gradient(4, 501)));
    assert!(!fits(&gradient(100, 50)));
    // What is drawn again is painted again.
    let again = |uses: usize| {
        let used = r##"<use href="#a"/>"##.repeat(uses);
        format!(r#"<g id="a">{}</g>{used}"#, squares(100, 24, "red"))
    };
    assert!(fits(&again(9)));
    assert!(!fits(&again(10)));
}

#[test]
fn a_clip_of_a_clip_of_a_clip_takes_sheets_as_large_as_what_it_cuts() {
    let chain = |count: usize, side: u32| {
        let links = (0..count).map(|at| {
            format!(
                r#"<clipPath id="c{at}" clip-path="url(#c{})"><path d="M0 0h1v1z"/></clipPath>"#,
                at + 1
            )
        });
        let links: String = links.collect();
        format!(
            r##"{links}<clipPath id="c{count}"><path d="M0 0h1v1z"/></clipPath><path d="M0 0h{side}v{side}z" fill="#123456" clip-path="url(#c0)"/>"##
        )
    };
    assert!(fits(&chain(30, 24)));
    assert!(fits(&chain(0, 1000)));
    assert!(!fits(&chain(2, 1000)));
}

#[test]
fn a_line_can_have_so_many_dashes() {
    let dashed =
        |dash: &str, long: u32| format!(r##"<path d="M0 0h{long}" stroke="#123456" stroke-dasharray="{dash}"/>"##);
    assert!(fits(&dashed("1 1", 24)));
    assert!(fits(&dashed(".001", 24)));
    assert!(!fits(&dashed(".00001", 24)));
    assert!(!fits(&dashed(".0000001", 24)));
    assert!(!fits(&dashed("1 1", 900_000)));
    // Said by what it is in, it holds as well, and so it does for what is drawn again.
    let around = r##"<g stroke="#123456" stroke-dasharray=".00001"><path d="M0 0h24"/></g>"##;
    assert!(!fits(around));
    let again = r##"<defs><path id="p" d="M0 0h24"/></defs><g stroke="#123456" stroke-dasharray=".00001"><use href="#p"/></g>"##;
    assert!(!fits(again));
    let used = r##"<use href="#p"/>"##.repeat(100);
    let again =
        format!(r##"<defs><path id="p" d="M0 0h24" stroke-dasharray=".005"/></defs><g stroke="#123456">{used}</g>"##);
    assert!(!fits(&again));
    // A line that isn't drawn has no dashes to be cut into.
    assert!(fits(
        &dashed(".00001", 24)
            .replace("stroke=", "fill=")
            .replace("h24", "h24v24z")
    ));
}

#[test]
fn a_curve_can_be_so_large() {
    let curve = |said: &str| format!(r##"<path d="M0 0c0 9 9 9 9 0z" fill="#123456" {said}/>"##);
    assert!(fits(&curve("")));
    assert!(fits(&curve(r#"transform="scale(1000)""#)));
    assert!(!fits(&curve(r#"transform="scale(2000)""#)));
    assert!(!fits(&curve(r#"stroke="red" stroke-width="20000""#)));
    assert!(fits(&curve(r#"stroke-width="20000""#)));
    for large in [
        r##"<circle r="99999" fill="#123456"/>"##,
        r##"<ellipse rx="99999" ry="1" fill="#123456"/>"##,
        r##"<rect width="99999" height="99999" rx="1" fill="#123456"/>"##,
        r##"<path d="M0 0A99999 99999 0 0 1 99999 0" fill="#123456"/>"##,
        r##"<path d="M0 0q99999 9 99999 99" fill="#123456"/>"##,
    ] {
        assert!(!fits(large), "{large}");
    }
    // People put a square behind everything that is as large as it goes.
    for large in [
        r##"<rect x="-99999" y="-99999" width="199998" height="199998" fill="#123456"/>"##,
        r##"<path d="M-99999-99999h199998v199998h-199998z" fill="#123456"/>"##,
        r##"<g transform="scale(100000)"><rect width="1" height="1" fill="#123456"/></g>"##,
    ] {
        assert!(fits(large), "{large}");
    }
}

#[test]
fn a_part_can_be_made_so_large() {
    let grown = |times: usize, shape: &str| nested(r#"<g transform="scale(1000)">"#, shape, "</g>", times);
    let speck = r##"<path d="M0 0h.0000001v.0000001z" fill="#123456"/>"##;
    assert!(fits(&grown(3, speck)));
    assert!(!fits(&grown(4, speck)));
    // By what shows it in a box, too.
    let shown = |width: u32| {
        format!(
            r##"<symbol id="s" viewBox="0 0 .0000001 .0000001"><circle r=".0000001"/></symbol><use href="#s" width="{width}" height="{width}"/>"##
        )
    };
    assert!(fits(&shown(24)));
    assert!(!fits(&shown(240)));
    // And in parts of the box it cuts.
    let cut = |side: u32| {
        format!(
            r##"<clipPath id="c" clipPathUnits="objectBoundingBox"><circle r="1"/></clipPath><path d="M0 0h{side}v{side}z" fill="#123456" clip-path="url(#c)"/>"##
        )
    };
    assert!(fits(&cut(24)));
    assert!(!fits(&cut(99_999)));
}

#[test]
fn a_small_view_is_drawn_as_large_as_any() {
    let dashed = |side: &str| {
        format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {side} {side}"><path d="M0 0c0 9 9 9 9 0z" stroke="#123456" stroke-dasharray="1"/></svg>"##
        )
    };
    assert!(Drawing::read(&dashed("9")).is_ok());
    assert!(Drawing::read(&dashed(".1")).is_ok());
    assert_eq!(Drawing::read(&dashed(".001")), Err(DrawingError::TooBig));
    assert_eq!(Drawing::read(&dashed(".0000001")), Err(DrawingError::TooBig));
}

#[test]
fn the_largest_files_are_read_soon_enough() {
    // Each of these is as large as a file can be, and made to be the most work it can be for one step of the reading.
    let fill = |open: &str, one: &str, close: &str| {
        let room = Drawing::MOST_BYTES - START.len() - 7 - open.len() - close.len();
        framed(&[open, &one.repeat(room / one.len()), close].concat())
    };
    let start = std::time::Instant::now();
    for svg in [
        fill("", r#"<g a="1" b="2" c="3">"#, ""),
        fill("", r#"<rect width="1" height="1"/>"#, ""),
        fill("", r##"<use href="#a"/>"##, ""),
        fill("<style>", "a,", "{fill:red}</style>"),
        fill("<style>", ".a.b.c.d.e.f.g{r:1}", "</style>"),
        fill("<style>", "{", "</style>"),
        fill("<style>", "/*", "</style>"),
        fill("<style>", "/**/", "</style>"),
        fill("<style>", "@a;", "</style>"),
        fill(r#"<path d="M0 0"#, "1 1 ", r#""/>"#),
        fill(
            r#"<path stroke="red" stroke-dasharray="9" d="M0 0"#,
            "a1 1 0 011 1",
            r#""/>"#,
        ),
        fill(r#"<g transform=""#, "scale(1)", r#""/>"#),
        fill(r#"<g fill=""#, "var(", r#""/>"#),
        fill(r#"<g fill=""#, "&amp;", r#""/>"#),
        fill(r#"<g fill=""#, "&", r#""/>"#),
        fill(r#"<g style=""#, "a:b;", r#""/>"#),
        fill(r#"<g class=""#, "a ", r#""/>"#),
        fill("<!--", "-", "-->"),
        fill("<", "g", "/>"),
        // What a sheet says of a path is read again for each of them.
        fill(
            &format!("<style>path{{d:M0 0{}}}</style>", " 1 1".repeat(8000)),
            "<path/>",
            "",
        ),
        "\u{feff}".repeat(Drawing::MOST_BYTES / 3),
    ] {
        assert!(svg.len() <= Drawing::MOST_BYTES);
        let _ = Drawing::read(&svg);
    }
    // A build with no optimization on a busy machine takes some seconds. One that goes over everything again for every
    // element would take minutes.
    assert!(start.elapsed().as_secs() < 60, "{:?}", start.elapsed());
}
