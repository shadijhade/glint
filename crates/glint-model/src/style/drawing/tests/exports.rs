//! What becomes of the files that people's programs write, to the letter. Each was looked at beside its original once.

use super::*;

/// The drawing with `inside` in it, that shows `view`. What the outermost element says besides is in `inside` too, with
/// its bracket.
fn shows(view: &str, inside: &str) -> String {
    format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="{view}"{inside}</svg>"#)
}

#[test]
fn figma() {
    let folder = "M4 12C4 9.79086 5.79086 8 8 8H18.3431C19.404 8 20.4214 8.42143 21.1716 9.17157L24 12H40C42.2091 12 44 13.7909 44 16V36C44 38.2091 42.2091 40 40 40H8C5.79086 40 4 38.2091 4 36V12Z";
    let inside = [
        r#" fill="none"><g clip-path="url(#c)">"#,
        &format!(r#"<path d="{folder}" fill="url(#b)"/>"#),
        r#"<mask id="a" x="4" y="8" width="40" height="32" maskUnits="userSpaceOnUse" mask-type="alpha">"#,
        &format!(r##"<path d="{folder}" fill="#d9d9d9"/></mask>"##),
        r##"<g mask="url(#a)"><ellipse cx="24" cy="42" rx="22" ry="12" fill="#ffffff" fill-opacity=".24"/>"##,
        r##"<circle cx="37" cy="19" r="6" fill="#ffb020"/></g>"##,
        r##"<path d="M12 20H24V22H12V20ZM12 26H20V28H12V26Z" opacity=".5" fill-rule="evenodd" clip-rule="evenodd" fill="#000000"/>"##,
        r#"</g><defs><linearGradient id="b" x1="24" y1="8" x2="24" y2="40" gradientUnits="userSpaceOnUse">"#,
        r##"<stop stop-color="#6e9bff"/><stop offset="1" stop-color="#3d63dd"/></linearGradient>"##,
        r#"<clipPath id="c"><rect width="48" height="48"/></clipPath></defs>"#,
    ];
    let drawing = read(samples::FIGMA);
    assert_eq!(**drawing.text(), shows("0 0 48 48", &inside.concat()));
    assert_eq!(drawing.sides(), (48, 48));
    let colors = ["#ffffff", "#ffb020", "#000000", "#6e9bff", "#3d63dd"];
    assert_eq!(drawing.colors(), colors.map(color));
}

#[test]
fn glass_of_figma() {
    let inside = [
        r#" fill="none"><path d="M6 16C6 12.6863 8.68629 10 12 10H24.5147C26.106 10 27.6321 10.6321 28.7574 11.7574L33 16H52C55.3137 16 58 18.6863 58 22V30H6V16Z" fill="url(#a)"/>"#,
        r##"<rect x="6" y="24" width="52" height="28" rx="6" fill="#7cb0ff" fill-opacity=".55"/>"##,
        r##"<rect x="6.5" y="24.5" width="51" height="27" rx="5.5" stroke="#ffffff" stroke-opacity=".6"/>"##,
        r#"<defs><linearGradient id="a" x1="32" y1="10" x2="32" y2="30" gradientUnits="userSpaceOnUse">"#,
        r##"<stop stop-color="#2f6bff"/><stop offset="1" stop-color="#1b3fa8"/></linearGradient></defs>"##,
    ];
    assert_eq!(cleaned(samples::FIGMA_GLASS), shows("0 0 64 64", &inside.concat()));
}

#[test]
fn figma_in_wide_colors() {
    let inside = [
        r##" fill="none"><rect x="2" y="2" width="20" height="20" rx="5" fill="#0d99ff"/>"##,
        r##"<path d="M7 12.5 10.5 16 17 8.5" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" stroke="#ffffff"/>"##,
        r##"<circle cx="19" cy="5" r="4" fill="#f24822" stroke="#1e1e1e"/>"##,
    ];
    assert_eq!(
        cleaned(samples::FIGMA_WIDE_COLORS),
        shows("0 0 24 24", &inside.concat())
    );
}

#[test]
fn illustrator() {
    let inside = [
        r#"><defs><linearGradient id="a" x1="32" y1="4" x2="32" y2="60" gradientUnits="userSpaceOnUse" gradientTransform="translate(0 64) scale(1 -1)">"#,
        r##"<stop stop-color="#f7931e"/><stop offset=".5" stop-color="#fbb03b"/><stop offset="1" stop-color="#fcee21"/></linearGradient></defs>"##,
        r#"<rect x="4" y="4" width="56" height="56" rx="12" ry="12" stroke-width="0" fill="url(#a)"/>"#,
        r##"<circle cx="32" cy="32" r="20" opacity=".6" stroke-width="0" fill="#ffffff"/>"##,
        r##"<polyline points="20 32 29 41 45 23" stroke-width="4" stroke-miterlimit="10" fill="none" stroke="#1d1d1b"/>"##,
    ];
    assert_eq!(cleaned(samples::ILLUSTRATOR), shows("0 0 64 64", &inside.concat()));
}

#[test]
fn illustrator_of_old() {
    let inside = [
        r##"><defs><circle id="a" cx="50" cy="40" r="36"/></defs><clipPath id="b"><use href="#a"/></clipPath>"##,
        r##"<rect x="10" width="80" height="80" fill="#29abe2" clip-path="url(#b)"/>"##,
        r##"<path d="M10 60c12-14 22-14 34-4s24 10 46-8v36H10V60z" fill="#39b54a" clip-path="url(#b)"/>"##,
        r##"<path d="M26 24h18c0-4.4-3.6-8-8-8S26 19.6 26 24z" stroke-width="3" stroke-linecap="round" stroke-miterlimit="10" fill="none" stroke="#ffffff" clip-path="url(#b)"/>"##,
        r##"<radialGradient id="c" cx="38" cy="26" r="40" gradientUnits="userSpaceOnUse"><stop stop-color="#ffffff"/>"##,
        r##"<stop offset="1" stop-color="#ffffff" stop-opacity="0"/></radialGradient>"##,
        r#"<circle cx="50" cy="40" r="36" opacity=".3" fill="url(#c)"/>"#,
    ];
    assert_eq!(cleaned(samples::ILLUSTRATOR_OLD), shows("0 0 100 80", &inside.concat()));
}

#[test]
fn inkscape() {
    let inside = [
        r##"><defs><linearGradient id="a"><stop stop-color="#5f2d8c"/><stop offset="1" stop-color="#ff8f5a"/></linearGradient>"##,
        r##"<linearGradient id="b" href="#a" x1="25" y1="0" x2="25" y2="30" gradientUnits="userSpaceOnUse" gradientTransform="matrix(1 0 0 1.1 0 -1.5)"/></defs>"##,
        r#"<g transform="translate(-10 -20)"><rect x="10" y="20" width="50" height="40" fill-rule="evenodd" stroke-width=".264583" fill="url(#b)" fill-opacity="1" stroke="none"/>"#,
        r##"<path d="m10 60 0-9c6-5 11-7 17-4 7 3.5 12 2 17-1.5 5-3.2 10-3 16 1.5v13z" stroke-width="1.05833" stroke-dasharray="none" fill="#26123b" fill-opacity="1" stroke="none"/>"##,
        r##"<circle cx="46" cy="30" r="4.5" stroke-width=".6" stroke-dasharray="1.2 .6" stroke-dashoffset=".3" fill="#fff4d6" fill-opacity=".92" stroke="#ffffff"/></g>"##,
    ];
    assert_eq!(cleaned(samples::INKSCAPE), shows("0 0 50 40", &inside.concat()));
}

#[test]
fn affinity() {
    let inside = [
        r#" fill-rule="evenodd" clip-rule="evenodd" stroke-linecap="round" stroke-linejoin="round" stroke-miterlimit="1.5">"#,
        r#"<g transform="translate(-320 -64)"><g transform="translate(320 64)"><clipPath id="a"><rect x="8" y="24" width="112" height="84"/></clipPath>"#,
        r#"<g clip-path="url(#a)"><path d="M8 36C8 29.4 13.4 24 20 24L46 24 58 36 108 36C114.6 36 120 41.4 120 48L120 120 8 120 8 36Z" fill="url(#b)"/>"#,
        r##"<g transform="matrix(.707107 .707107 -.707107 .707107 64 30)"><rect x="20" y="20" width="24" height="24" fill="#ffffff" fill-opacity=".85"/></g>"##,
        r##"<path d="M20 52 108 52" stroke-width="4" fill="none" stroke="#ffffff" stroke-opacity=".6"/></g></g></g>"##,
        r#"<defs><linearGradient id="b" x1="0" y1="0" x2="1" y2="0" gradientUnits="userSpaceOnUse" gradientTransform="matrix(0 88 -88 0 64 24)">"#,
        r##"<stop stop-color="#ffc94d"/><stop offset="1" stop-color="#f08c1e"/></linearGradient></defs>"##,
    ];
    assert_eq!(cleaned(samples::AFFINITY), shows("0 0 128 128", &inside.concat()));
}

#[test]
fn boxy() {
    let inside = [
        r##"><defs><linearGradient id="a" x1="100" y1="20" x2="100" y2="140" gradientUnits="userSpaceOnUse"><stop stop-color="#78c8ff"/><stop offset="1" stop-color="#1773cf"/></linearGradient></defs>"##,
        r##"<rect x="30" y="20" width="140" height="120" rx="16" ry="16" stroke-width="2" fill="url(#a)" stroke="#000000"/>"##,
        r##"<path d="M100 40 109 68 138 68 114 85 123 113 100 96 77 113 86 85 62 68 91 68Z" transform="matrix(.866025 .5 -.5 .866025 51.6475 -39.75091)" fill="#ffdd57" stroke="#000000"/>"##,
        r##"<ellipse cx="60" cy="44" rx="18" ry="8" transform="matrix(.939693 -.34202 .34202 .939693 -11.43046 23.17471)" fill="#ffffff" fill-opacity=".5" stroke="none"/>"##,
    ];
    assert_eq!(cleaned(samples::BOXY), shows("0 0 200 160", &inside.concat()));
}

#[test]
fn sketch() {
    let inside = [
        r#"><defs><path id="a" d="M10 4 4 4C2.9 4 2.01 4.9 2.01 6L2 18C2 19.1 2.9 20 4 20L20 20C21.1 20 22 19.1 22 18L22 8C22 6.9 21.1 6 20 6L12 6 10 4Z"/>"#,
        r##"<linearGradient id="b" x1="50%" y1="0%" x2="50%" y2="100%"><stop stop-color="#ffffff" stop-opacity=".5"/><stop offset="1" stop-color="#000000" stop-opacity=".5"/></linearGradient></defs>"##,
        r##"<g fill-rule="evenodd" fill="none" stroke="none"><mask id="c" fill="#ffffff"><use href="#a"/></mask>"##,
        r##"<use href="#a" fill-rule="nonzero" fill="#333333"/><g fill="#ff8a00" mask="url(#c)"><g transform="translate(0 1)"><rect width="24" height="24"/></g></g>"##,
        r#"<rect width="24" height="24" fill="url(#b)" mask="url(#c)"/></g>"#,
    ];
    assert_eq!(cleaned(samples::SKETCH), shows("0 0 24 24", &inside.concat()));
}

#[test]
fn corel() {
    let inside = [
        r##" fill-rule="evenodd" clip-rule="evenodd" shape-rendering="geometricPrecision"><path d="M5000 8800c-900-900-3700-2700-3700-5000 0-1200 900-2100 2000-2100 700 0 1400 400 1700 1100 300-700 1000-1100 1700-1100 1100 0 2000 900 2000 2100 0 2300-2800 4100-3700 5000z" fill="#ed3237"/>"##,
        r##"<polygon points="600 600 9400 600 9400 9400 600 9400" stroke-width="200" stroke-miterlimit="22.9256" fill="none" stroke="#2b2a29"/>"##,
    ];
    let drawing = read(samples::COREL);
    assert_eq!(**drawing.text(), shows("0 0 10000 10000", &inside.concat()));
    assert_eq!(drawing.sides(), (4096, 4096));
}

#[test]
fn icon_sets() {
    let lines = r#" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" fill="none" stroke="@color">"#;
    let lucide = [
        lines,
        r#"<path d="M11 20H4a2 2 0 01-2-2V5a2 2 0 012-2h3.9a2 2 0 011.69.9l.81 1.2a2 2 0 001.67.9H20a2 2 0 012 2v1.5"/>"#,
        r#"<path d="M13.9 17.45c-1.2-1.2-1.14-2.8-.2-3.73a2.43 2.43 0 013.44 0l.36.34.34-.34a2.43 2.43 0 013.45-.01c.95.95 1 2.53-.2 3.74L17.5 21Z"/>"#,
    ];
    assert_eq!(cleaned(samples::LUCIDE), shows("0 0 24 24", &lucide.concat()));
    let tabler = [
        lines,
        r#"<path d="M5 4h4l3 3h7a2 2 0 012 2v8a2 2 0 01-2 2h-14a2 2 0 01-2-2v-11a2 2 0 012-2"/>"#,
    ];
    assert_eq!(cleaned(samples::TABLER), shows("0 0 24 24", &tabler.concat()));
    // These are filled in one color: that of what they are for, or black where they say none.
    for (svg, start) in [
        (samples::BOOTSTRAP, r#"viewBox="0 0 16 16" fill="@color">"#),
        (samples::PHOSPHOR, r##"viewBox="0 0 256 256" fill="#000000">"##),
        (
            samples::MATERIAL_SYMBOLS,
            r##"viewBox="0 -960 960 960" fill="#000000">"##,
        ),
        (samples::FONT_AWESOME, r##"viewBox="0 0 512 512" fill="#000000">"##),
    ] {
        let text = cleaned(svg);
        assert!(
            text.starts_with(&format!(r#"<svg xmlns="http://www.w3.org/2000/svg" {start}<path d="M"#)),
            "{text}"
        );
    }
    assert!(cleaned(samples::BOOTSTRAP).contains("a2 2 0 011.992 2.181l-.637 7A2 2 0 0113.174 14H2.825"));
}

#[test]
fn others() {
    let plain = [
        r##"><g transform="rotate(-15 60 60)" stroke-width="2" fill="#2e7d6b" stroke="#0f3b33">"##,
        r#"<path id="a" d="m60 20c12 0 20 14 20 30s-8 26-20 26-20-10-20-26 8-30 20-30z"/>"#,
        r##"<use href="#a" transform="matrix(.7 0 0 .7 -18 34)"/>"##,
        r##"<use href="#a" transform="translate(36 34) scale(.7)" opacity=".6"/></g>"##,
    ];
    assert_eq!(cleaned(samples::INKSCAPE_PLAIN), shows("0 0 120 120", &plain.concat()));
    let python = [
        r##"><defs><circle id="a" r="2"/></defs><use href="#a" x="5" y="5" fill="#ff6347"/>"##,
        r##"<use href="#a" transform="translate(14 5) scale(1.5)" fill="#4682b4"/>"##,
    ];
    assert_eq!(cleaned(samples::PYTHON), shows("0 0 20 10", &python.concat()));
    let turned = [
        r#" fill="none"><g transform="matrix(-.7071068 .7071068 .7071068 .7071068 12 -4.970563)">"#,
        r##"<path d="M4 12H20M20 12 14 6M20 12 14 18" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" stroke="#1c274c"/></g>"##,
    ];
    assert_eq!(cleaned(samples::SVG_REPO), shows("0 0 24 24", &turned.concat()));
}

#[test]
fn drawings_in_the_colors_of_the_window() {
    let scene = [
        r#"><defs><linearGradient id="a" x2="0" y2="1"><stop stop-color="@accent-30"/><stop offset="1" stop-color="@window"/></linearGradient>"#,
        r#"<radialGradient id="b" cx=".72" cy=".3" r=".5"><stop stop-color="@yellow" stop-opacity=".8"/><stop offset="1" stop-color="@yellow" stop-opacity="0"/></radialGradient>"#,
        r##"<symbol id="c" viewBox="0 0 10 20"><path d="M5 0 10 14H0Z"/><path d="M4 14h2v6H4z" fill="#5b3a1e"/></symbol>"##,
        r##"<mask id="d" fill="#000000"><rect width="100%" height="100%" fill="#ffffff"/><circle cx="230" cy="54" r="12"/></mask>"##,
        r#"<clipPath id="e"><path d="M0 130Q80 100 160 128T320 120V180H0Z"/></clipPath></defs>"#,
        r#"<rect width="100%" height="100%" fill="url(#a)"/><rect width="100%" height="100%" fill="url(#b)" mask="url(#d)"/>"#,
        r#"<circle cx="230" cy="54" r="16" stroke-width="3" stroke-linecap="round" stroke-dasharray="2 5" fill="none" stroke="@yellow"/>"#,
        r#"<g clip-path="url(#e)"><rect width="320" height="180" fill="@green-40"/><path d="M0 150Q80 130 160 150T320 150V180H0Z" fill="@green-60"/></g>"#,
        r##"<g fill="@green"><use href="#c" x="40" y="92" width="20" height="40"/><use href="#c" x="64" y="100" width="15" height="30" opacity=".7"/>"##,
        r##"<use href="#c" x="270" y="84" width="24" height="48" fill="@teal"/></g>"##,
    ];
    let drawing = read(samples::SCENE);
    assert_eq!(**drawing.text(), shows("0 0 320 180", &scene.concat()));
    assert_eq!(drawing.colors(), [color("#5b3a1e")]);
    let tile = [
        r#"><g stroke-width="1.5" fill="none" stroke="@quiet-25"><path d="M0 20 20 0 40 20 20 40Z"/><circle cx="20" cy="20" r="6"/></g>"#,
        r#"<g transform="translate(14 14) scale(.5)"><path d="M12 4l2.4 5 5.6.8-4 4 1 5.6-5-2.7-5 2.7 1-5.6-4-4 5.6-.8z" fill="@accent-40"/></g>"#,
    ];
    assert_eq!(cleaned(samples::TILE), shows("0 0 40 40", &tile.concat()));
    let folder = [
        r#"><path d="M4 10a4 4 0 014-4h10l5 5h17a4 4 0 014 4v3H4z" fill="@dark"/><rect x="4" y="14" width="40" height="28" rx="4" fill="@color"/>"#,
        r#"<path d="M8 14h32a4 4 0 014 4v1a4 4 0 00-4-4H8a4 4 0 00-4 4v-1a4 4 0 014-4" fill="@light"/>"#,
        r##"<rect id="mark" x="16" y="20" width="16" height="16" fill="#ffffff" fill-opacity=".9"/>"##,
    ];
    assert_eq!(cleaned(samples::FOLDER), shows("0 0 48 48", &folder.concat()));
    let badge = [
        r##" stroke-linecap="round"><polygon points="30 2 38 20 58 22 43 36 47 56 30 46 13 56 17 36 2 22 22 20" stroke-width="2" stroke-linejoin="round" fill="#ffd700" stroke="#ff8c00"/>"##,
        r##"<ellipse cx="30" cy="31" rx="9" ry="7" fill="#ffffff" fill-opacity=".8"/><line x1="26" y1="31" x2="34" y2="31" stroke-width="2" stroke="#c2540a"/>"##,
        r##"<polyline points="28 28 26 31 28 34" fill="none" stroke="#c2520a" stroke-opacity=".8"/>"##,
    ];
    assert_eq!(cleaned(samples::BADGE), shows("0 0 60 60", &badge.concat()));
}
