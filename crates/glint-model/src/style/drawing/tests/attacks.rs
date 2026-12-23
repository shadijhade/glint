//! What a stranger could put in a drawing to get out of it: files and addresses, scripts, and text that isn't what it
//! seems.

use super::*;

/// A shape that can be seen.
const SQUARE: &str = r##"<path d="M0 0h8v8z" fill="#123456"/>"##;
/// Places outside of the drawing.
const ELSEWHERE: [&str; 24] = [
    "http://evil.example/x.svg",
    "https://evil.example/x.svg#a",
    "//evil.example/x",
    "file:///C:/Windows/win.ini",
    "file://evil.example/share/x.png",
    "\\\\evil.example\\share\\x.svg#a",
    "C:\\Windows\\win.ini",
    "../secret.svg#a",
    "secret.svg",
    "/etc/passwd",
    "javascript:alert(1)",
    "JavaScript:alert(1)//#a",
    " java&#10;script:alert(1)",
    "&#106;avascript:alert(1)",
    "vbscript:msgbox(1)",
    "data:image/svg+xml;base64,PHN2Zy8+",
    "data:text/html,&lt;script&gt;alert(1)&lt;/script&gt;",
    "data:image/png;base64,iVBORw0KGgo=#a",
    "blob:http://evil.example/1",
    "about:blank#a",
    "x-javascript:alert(1)",
    "ms-settings:display",
    "?a#a",
    "\u{202e}#a",
];

#[test]
fn nothing_from_elsewhere_is_referred_to() {
    let gradient = r##"<linearGradient id="a"><stop stop-color="#ff0000"/></linearGradient>"##;
    for place in ELSEWHERE {
        for attribute in [
            "href",
            "xlink:href",
            "XLINK:HREF",
            "HREF",
            "src",
            "xml:base",
            "action",
            "x:href",
        ] {
            for element in ["use", "linearGradient", "g", "path", "clipPath", "symbol", "rect"] {
                let said = format!(r#"<{element} {attribute}="{place}"/>{SQUARE}"#);
                assert_eq!(kept(&said), SQUARE, "{said}");
            }
        }
        for attribute in [
            "fill",
            "stroke",
            "clip-path",
            "mask",
            "filter",
            "marker-end",
            "cursor",
            "background",
        ] {
            for url in [
                "url(X)",
                "url( X )",
                "url('X')",
                "url(&quot;X&quot;)",
                "URL(X)",
                "url(X) none",
                "src(X)",
            ] {
                let url = url.replace('X', place);
                let square = SQUARE.replace(
                    r##"fill="#123456""##,
                    &format!(r#"{attribute}="{url}" stroke-width="2""#),
                );
                let text = kept(&format!("{gradient}{SQUARE}{square}"));
                assert!(
                    !text.contains("url(") && !text.contains("evil"),
                    "{attribute} {url}: {text}"
                );
                let style = SQUARE.replace(r##"fill="#123456""##, &format!(r#"style="{attribute}:{url}""#));
                let text = kept(&format!("{gradient}{SQUARE}{style}"));
                assert!(
                    !text.contains("url(") && !text.contains("evil"),
                    "{attribute} {url}: {text}"
                );
            }
        }
    }
}

#[test]
fn a_sheet_brings_nothing_in() {
    for place in ELSEWHERE {
        for sheet in [
            "@import 'X';",
            "@import url(X);",
            "@import url(&quot;X&quot;) screen;",
            "@font-face{font-family:x;src:url(X)}",
            "@namespace x url(X);",
            "@media all{@import url(X);path{fill:url(X)}}",
            "path{background-image:url(X);cursor:url(X),auto;content:url(X)}",
            "path{filter:url(X);clip-path:url(X);mask:url(X);marker:url(X)}",
            "path{-moz-binding:url(X);behavior:url(X)}",
            "path{fill:expression(alert(1));width:expression(alert(1))}",
        ] {
            let sheet = sheet.replace('X', place);
            // As it is, and kept from being read as tags.
            for sheet in [sheet.clone(), format!("<![CDATA[{sheet}]]>")] {
                assert_eq!(kept(&format!("<style>{sheet}</style>{SQUARE}")), SQUARE, "{sheet}");
            }
        }
        for said in [
            r#"<?xml-stylesheet type="text/css" href="X"?>"#,
            r#"<link xmlns="http://www.w3.org/1999/xhtml" rel="stylesheet" href="X"/>"#,
        ] {
            let said = said.replace('X', place);
            match Drawing::read(&format!("{said}{}", framed(SQUARE))) {
                Ok(drawing) => assert_eq!(**drawing.text(), framed(SQUARE)),
                Err(error) => assert_eq!(error, DrawingError::NotSvg),
            }
        }
    }
}

#[test]
fn a_color_spelled_in_another_way_is_not_read_as_an_address() {
    // A style sheet can write any letter as its number: `\75` is a `u`.
    for fill in [
        "\\75rl(http://evil.example/x)",
        "\\75 rl(http://evil.example/x)",
        "u\\72l(http://evil.example/x)",
        "url\\28 http://evil.example/x)",
        "url(\\68ttp://evil.example/x)",
        "url(\\#a)",
        "u/**/rl(http://evil.example/x)",
        "url/**/(http://evil.example/x)",
        "url(/**/http://evil.example/x)",
        "\u{ff55}rl(http://evil.example/x)",
        "var(--x, url(http://evil.example/x))",
        "url(#a) url(http://evil.example/x)",
        "url(#none, http://evil.example/x)",
        "url(#none http://evil.example/x)",
        "image-set(url(http://evil.example/x) 1x)",
    ] {
        let gradient = r##"<linearGradient id="a"><stop stop-color="#ff0000"/></linearGradient>"##;
        let text = kept(&format!(
            r#"{SQUARE}{gradient}<path d="M0 0h2v2z" style="fill:{fill}"/>"#
        ));
        assert!(!text.contains("evil") && !text.contains('\\'), "{fill}: {text}");
        let text = kept(&format!(
            r#"<style>.x{{fill:{fill}}}</style>{SQUARE}{gradient}<path class="x" d="M0 0h2v2z"/>"#
        ));
        assert!(!text.contains("evil") && !text.contains('\\'), "{fill}: {text}");
    }
    // The name of what is said too.
    let named = r#"<path d="M0 0h2v2z" style="\66ill:url(http://evil.example/x);f\69ll:red" fill="none"/>"#;
    assert_eq!(kept(&format!("{SQUARE}{named}")), SQUARE);
}

#[test]
fn what_is_no_shape_is_refused() {
    for element in [
        "script",
        "SCRIPT",
        "Script",
        "image",
        "img",
        "a",
        "text",
        "tspan",
        "textPath",
        "tref",
        "altGlyph",
        "foreignObject",
        "foreignobject",
        "iframe",
        "embed",
        "object",
        "audio",
        "video",
        "canvas",
        "source",
        "animate",
        "animateColor",
        "animateMotion",
        "animateTransform",
        "set",
        "discard",
        "mpath",
        "switch",
        "solidcolor",
        "hatch",
        "mesh",
        "meshgradient",
        "handler",
        "listener",
        "div",
        "html",
        "body",
        "math",
        "style2",
        "linkedGradient",
        "Path",
        "RECT",
        "unknown",
        "g.",
        "filter2",
        "link",
        "base",
        "meta",
        "input",
        "form",
        "svgx",
    ] {
        for said in [
            format!("<{element}/>"),
            format!("<{element}></{element}>"),
            format!(r#"<g><{element} href="x">x</{element}></g>"#),
            format!("<defs><{element}/></defs>"),
        ] {
            assert_eq!(refused(&format!("{SQUARE}{said}")), DrawingError::NotShapes, "{said}");
        }
    }
    // One that isn't SVG's shows nothing, whatever it is called.
    for element in [
        "x:script",
        "sodipodi:namedview",
        "inkscape:image",
        "html:iframe",
        "svg:script",
        "a:a",
    ] {
        let said =
            format!(r#"{SQUARE}<{element} href="http://evil.example/"><path d="M0 0h9v9z"/>alert(1)</{element}>"#);
        assert_eq!(kept(&said), SQUARE, "{said}");
    }
}

#[test]
fn a_page_goes_only_where_it_does_nothing_but_blur() {
    let page = |inside: &str| format!(r#"{DOT}<foreignObject width="9" height="9">{inside}</foreignObject>{DOT}"#);
    let blur = r#"<div xmlns="http://www.w3.org/1999/xhtml" style="backdrop-filter:blur(2px)"> </div>"#;
    assert_eq!(kept(&page(blur)), DOT.repeat(2));
    let more = "-webkit-backdrop-filter:blur(2px);backdrop-filter:blur(2px);clip-path:url(#a);height:100%;width:100%";
    assert_eq!(kept(&page(&format!(r#"<div style="{more}"/>"#))), DOT.repeat(2));
    for inside in [
        "",
        "words",
        "<div/>",
        &format!("words{blur}"),
        &format!("{blur}<![CDATA[words]]>"),
        r#"<div style="backdrop-filter:blur(2px);background:red"></div>"#,
        r#"<div style="backdrop-filter:blur(2px);border:1px solid"></div>"#,
        r#"<div style="background:conic-gradient(red, blue)"></div>"#,
        r#"<p style="backdrop-filter:blur(2px)"></p>"#,
        r#"<div style="backdrop-filter:blur(2px)">words</div>"#,
        r#"<div style="backdrop-filter:blur(2px)"><img src="file:///c:/x.png"/></div>"#,
        r#"<div style="backdrop-filter:blur(2px)"></div><script>alert(1)</script>"#,
        r#"<div style="backdrop-filter:blur(2px)"></div><div style="backdrop-filter:blur(2px)"></div>"#,
        r#"<g><div style="backdrop-filter:blur(2px)"></div></g>"#,
    ] {
        assert_eq!(refused(&page(inside)), DrawingError::NotShapes, "{inside}");
    }
    // Without the page around it that is nothing of a drawing.
    assert_eq!(refused(&format!("{DOT}{blur}")), DrawingError::NotShapes);
}

#[test]
fn a_prefix_does_not_hide_what_something_is() {
    let svg = |inside: &str| {
        format!(
            r#"<s:svg xmlns:s="http://www.w3.org/2000/svg" xmlns:t="http://www.w3.org/2000/svg" viewBox="0 0 24 24">{inside}</s:svg>"#
        )
    };
    let shape = r##"<s:path d="M0 0h8v8z" fill="#123456"/>"##;
    assert_eq!(cleaned(&svg(shape)), framed(SQUARE));
    assert_eq!(cleaned(&svg(&shape.replace("s:", "t:"))), framed(SQUARE));
    for element in [
        "s:script",
        "t:image",
        "s:a",
        "t:foreignObject",
        "script",
        "image",
        "s:s:script",
    ] {
        let said = svg(&format!(r#"{shape}<{element} href="http://evil.example/"/>"#));
        assert_eq!(Drawing::read(&said), Err(DrawingError::NotShapes), "{element}");
    }
    // One with a name that isn't its prefix is another element.
    let other = svg(&format!("{shape}<x:script/><x:s:script/><:script/>"));
    assert_eq!(cleaned(&other), framed(SQUARE));
}

#[test]
fn nothing_is_said_that_a_drawing_has_no_use_for() {
    for said in [
        r#"onload="alert(1)""#,
        r#"ONLOAD="alert(1)""#,
        r#"onclick='alert("1")'"#,
        r#"on:click="x""#,
        r#"onbegin="x" onmouseover="x" onfocus="x" tabindex="0" autofocus="""#,
        r#"class="x" data-name="x" data-x="&lt;script&gt;" role="img" aria-label="x""#,
        r#"id="x" name="x" lang="en" xml:lang="en" xml:space="preserve" xml:base="http://evil.example/""#,
        r#"filter="url(#a)" marker-start="url(#a)" cursor="url(#a)""#,
        r#"style="font-family:x;behavior:url(#a);-x:y;color:red;content:'x'""#,
        r#"xmlns:x="http://evil.example/" x:href="http://evil.example/" x:fill="red""#,
        r#"requiredExtensions="x" systemLanguage="x" externalResourcesRequired="true""#,
        r#"vector-effect="non-scaling-stroke" paint-order="stroke" mix-blend-mode="multiply""#,
        r#"width="8" height="8" x="1" rx="2" points="0 0 1 1" cx="4" r="5" viewBox="0 0 1 1""#,
        "fill-opacity=\"1\u{0}\"",
    ] {
        if said.contains('\0') {
            assert_eq!(
                refused(&SQUARE.replace("/>", &format!(" {said}/>"))),
                DrawingError::NotSvg
            );
            continue;
        }
        assert_eq!(kept(&SQUARE.replace("/>", &format!(" {said}/>"))), SQUARE, "{said}");
        // On what is round everything too.
        let said = said
            .replace(r#" viewBox="0 0 1 1""#, "")
            .replace(r#"width="8" height="8""#, "");
        let all = format!("{START} {said}>{SQUARE}</svg>");
        assert_eq!(cleaned(&all), framed(SQUARE), "{said}");
    }
}

#[test]
fn a_value_cannot_end_where_it_does_not() {
    // Characters by their number, which would end the value or the tag where they are written.
    let breaks = [
        "&quot;&gt;&lt;script&gt;alert(1)&lt;/script&gt;",
        "&#34;/&#62;&#60;image href=&#34;http://evil.example/&#34;/&#62;",
        "&#x22; onload=&#x22;alert(1)",
        "red&quot; onclick=&quot;alert(1)",
        "#a&quot;&gt;&lt;x",
        "&#60;!--",
        "]]&gt;",
        "&amp;quot;&amp;gt;",
        "&#x202e;&#xfeff;",
    ];
    for value in breaks {
        for attribute in [
            "d",
            "fill",
            "transform",
            "id",
            "clip-path",
            "style",
            "class",
            "points",
            "opacity",
            "stroke-linecap",
        ] {
            let said = format!(r#"{SQUARE}<path {attribute}="{value}" d="M0 0h9" stroke="@accent" fill="none"/>"#);
            let text = kept(&said);
            let shape = text.strip_prefix(SQUARE).unwrap();
            assert!(
                shape.is_empty()
                    || shape == r#"<path d="M0 0h9" fill="none" stroke="@accent"/>"#
                    || attribute == "fill",
                "{attribute}={value}: {text}"
            );
        }
        let named = format!(
            r##"<linearGradient id="{value}"><stop stop-color="#ff0000"/></linearGradient><path d="M0 0h8v8z" fill="url('#{value}')"/>"##
        );
        // A name can be anything, and is another in the drawing.
        let written = r##"<linearGradient id="a"><stop stop-color="#ff0000"/></linearGradient><path d="M0 0h8v8z" fill="url(#a)"/>"##;
        assert_eq!(kept(&named), written, "{value}");
    }
}

#[test]
fn a_file_that_makes_words_of_its_own_is_none() {
    let billion =
        r#"<!DOCTYPE lolz [<!ENTITY lol "lol"><!ENTITY lol2 "&lol;&lol;&lol;&lol;&lol;&lol;&lol;&lol;&lol;&lol;">]>"#;
    for before in [
        billion,
        r#"<!DOCTYPE svg [<!ENTITY x SYSTEM "file:///C:/Windows/win.ini">]>"#,
        r#"<!DOCTYPE svg [<!ENTITY % x SYSTEM "http://evil.example/x.dtd"> %x;]>"#,
        r#"<!DOCTYPE svg PUBLIC "x" "y" [ ]>"#,
        "<!doctype svg []>",
        "<!DOCTYPE svg [",
        "<!DOCTYPE svg",
        r#"<!ENTITY x "y">"#,
        "<!ELEMENT svg ANY>",
        "<!ATTLIST svg x CDATA #IMPLIED>",
        "<!NOTATION x>",
        "<![INCLUDE[",
        "<!>",
        "<!-- <!ENTITY",
        "<?xml",
    ] {
        assert_eq!(
            Drawing::read(&format!("{before}{}", framed(SQUARE))),
            Err(DrawingError::NotSvg),
            "{before}"
        );
    }
    // A type that a file only names is passed over, wherever it says it is from.
    for before in [
        "<!DOCTYPE svg>",
        "<!doctype SVG >",
        r#"<!DOCTYPE svg SYSTEM "http://evil.example/x.dtd">"#,
        r#"<?xml version="1.0"?><!-- x --><!DOCTYPE svg PUBLIC "-//W3C//DTD SVG 1.1//EN" "http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd">"#,
    ] {
        assert_eq!(
            cleaned(&format!("{before}{}", framed(SQUARE))),
            framed(SQUARE),
            "{before}"
        );
    }
    // In the drawing there is no place for one.
    assert_eq!(refused(&format!("<!DOCTYPE svg>{SQUARE}")), DrawingError::NotSvg);
    assert_eq!(
        Drawing::read(&format!("{}<!DOCTYPE svg>", framed(SQUARE))),
        Err(DrawingError::NotSvg)
    );
    // A word that nobody made is no color and no number.
    for word in [
        "&lol;",
        "&nbsp;",
        "&#0;",
        "&#xd800;",
        "&#x110000;",
        "&#99999999999;",
        "&#;",
        "&#x;",
        "&;",
        "&",
        "&amp",
    ] {
        let text = kept(&SQUARE.replace("/>", &format!(r#" stroke="{word}" stroke-width="{word}"/>"#)));
        assert_eq!(text, SQUARE, "{word}");
    }
}

#[test]
fn text_that_is_no_drawing_is_told_so() {
    let whole = framed(SQUARE);
    for svg in [
        "",
        " ",
        "a cat",
        "{\"svg\": true}",
        "<",
        "<>",
        "<svg",
        "<svg>",
        "<svg/>",
        "</svg>",
        "<html><body/></html>",
        "<svg viewBox='0 0 24 24'",
        "<svg viewBox='0 0 24 24>",
        "<svg viewBox=0 0 24 24></svg>",
        "<svg viewBox></svg>",
        "<svg viewBox=\"0 0 24 24\" <g/></svg>",
        "< svg viewBox='0 0 24 24'/>",
        "<svg viewBox='0 0 24 24'></ svg>",
        "<svg viewBox='0 0 24 24'></svg",
        "<svg viewBox='0 0 24 24'></SVG>",
        "<svg viewBox='0 0 24 24'><g></svg></g>",
        "<svg viewBox='0 0 24 24'><g></svg>",
        "<svg viewBox='0 0 24 24'></g></svg>",
        "<svg viewBox='0 0 24 24'><![CDATA[</svg>",
        "<svg viewBox='0 0 24 24'><!--</svg>",
        "<svg viewBox='0 0 24 24'><?x</svg>",
        "<svg viewBox='0 0 24 24'/><svg viewBox='0 0 24 24'/>",
        "<svg viewBox='<g>'/>",
        "<g viewBox='0 0 24 24'><path d='M0 0h1v1z'/></g>",
        "<x:svg viewBox='0 0 24 24'/>",
        "<SVG viewBox='0 0 24 24'/>",
        "\u{feff}\u{feff}<svg viewBox='0 0 24 24'",
        "\u{fffd}\u{fffd}\u{0}",
    ] {
        assert_eq!(Drawing::read(svg), Err(DrawingError::NotSvg), "{svg:?}");
    }
    // Cut off anywhere it is none either.
    for (end, _) in whole.char_indices() {
        let (start, _) = whole.split_at(end);
        assert_eq!(Drawing::read(start), Err(DrawingError::NotSvg), "{start}");
    }
}

#[test]
fn characters_that_no_file_has_are_refused_and_others_do_no_harm() {
    let whole = framed(SQUARE);
    for c in ['\0', '\u{1}', '\u{8}', '\u{b}', '\u{1b}', '\u{7f}'] {
        for (end, _) in whole.char_indices().step_by(7) {
            let (before, after) = whole.split_at(end);
            assert_eq!(
                Drawing::read(&format!("{before}{c}{after}")),
                Err(DrawingError::NotSvg),
                "{c:?} at {end}"
            );
        }
    }
    // What a broken file is full of once it is made into text, and what can't be seen.
    for c in [
        '\u{fffd}',
        '\u{feff}',
        '\u{202e}',
        '\u{200b}',
        '\u{e000}',
        '\u{10ffff}',
        'é',
        '\u{85}',
        '\u{a0}',
        '\u{2028}',
    ] {
        for (end, _) in whole.char_indices() {
            let (before, after) = whole.split_at(end);
            if let Ok(drawing) = Drawing::read(&format!("{before}{c}{after}")) {
                check(drawing.text());
                assert!(drawing.text().is_ascii());
            }
        }
    }
    // One at the start of the file says how its bytes go, and is no part of it.
    assert_eq!(cleaned(&format!("\u{feff}{whole}")), whole);
    // A line can end in any way, and so can a tag.
    assert_eq!(cleaned(&whole.replace(' ', "\r\n\t")), whole);
}

#[test]
fn what_is_said_twice_does_not_get_past() {
    // Some programs go by the first and some by the last, so only one of them is written.
    let said = r##"<path d="M0 0h8v8z" fill="url(http://evil.example/x)" fill="#123456"/>"##;
    assert_eq!(kept(said), SQUARE);
    let said = r##"<path d="M0 0h8v8z" fill="#123456" fill="url(http://evil.example/x)"/>"##;
    assert_eq!(refused(said), DrawingError::Empty);
    for (first, last) in [("href", "href"), ("xlink:href", "href"), ("href", "xlink:href")] {
        let used = format!(
            r##"{SQUARE}<defs><path id="p" d="M0 0h1"/></defs><use {first}="#p" {last}="http://evil.example/x"/>"##
        );
        let is_new = last == "xlink:href";
        assert_eq!(kept(&used) == SQUARE, !is_new, "{used}");
    }
}

#[test]
fn words_between_the_tags_are_not_written() {
    let said = format!("alert(1)<g>x{SQUARE}<![CDATA[<script>alert(1)</script>]]>&lt;script&gt;</g>]]>");
    assert_eq!(kept(&said), SQUARE);
    let around = format!("alert(1){}alert(1)<!-- x --><?x?>", framed(SQUARE));
    assert_eq!(cleaned(&around), framed(SQUARE));
}

#[test]
fn numbers_past_all_measure_are_not_there() {
    for number in [
        "1e400",
        "-1e400",
        "9".repeat(400).as_str(),
        "1e-400",
        "NaN",
        "-NaN",
        "Infinity",
        "-inf",
        "1e308",
        "1e6000000000000000000000",
        "1000001",
        "-1000001",
    ] {
        let is_small = number == "1e-400";
        for said in [
            format!(r#"<rect width="{number}" height="4"/>"#),
            format!(r#"<circle r="{number}"/>"#),
            format!(r#"<path d="M0 0H{number}V5z"/>"#),
            format!(r#"<polygon points="{number} 0 5 5 0 5"/>"#),
        ] {
            let text = kept(&format!("{SQUARE}{said}"));
            assert!(
                !text.contains(number) && !text.contains("NaN") && !text.contains("inf"),
                "{said}: {text}"
            );
            assert_eq!(
                text == SQUARE,
                !is_small || said.contains("r=") || said.contains("width="),
                "{said}: {text}"
            );
        }
        let moved = kept(&SQUARE.replace("/>", &format!(r#" transform="translate({number})"/>"#)));
        assert_eq!(moved, SQUARE, "{number}");
    }
}
