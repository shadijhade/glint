//! The places in the sidebar as Glint draws them itself: gray things, each with one part in its own color.

use super::hues::jewel_of;
use crate::making::js;
use crate::making::poster::look::{Look, painted};

/// What they are painted with.
struct Paints<'colors> {
    /// The body of a thing, what is behind it, its edge, and small lines on it.
    body: &'colors str,
    back: &'colors str,
    rim: &'colors str,
    detail: &'colors str,
    /// What stands out most: a letter, or the hands of a clock.
    bright: &'colors str,
    /// The ground that shows through.
    hole: &'colors str,
    /// The one part in color.
    jewel: &'colors str,
}

/// How wide an edge is that nothing else is said of.
const USUAL: f64 = 1.25;

fn edge(color: &str, wide: f64) -> String {
    let wide = js::text(wide);
    format!(r#"stroke="{color}" stroke-width="{wide}" stroke-linecap="round" stroke-linejoin="round""#)
}

fn line(way: &str, color: &str, wide: f64) -> String {
    format!(r#"<path d="{way}" fill="none" {}/>"#, edge(color, wide))
}

/// A shape that is filled with one color.
fn shape(way: &str, color: &str) -> String {
    format!(r#"<path d="{way}" fill="{color}"/>"#)
}

/// The body of a thing with its edge, by the way round it.
fn body_of(paints: &Paints, way: &str) -> String {
    format!(r#"<path d="{way}" {} {}/>"#, paints.body, edge(paints.rim, USUAL))
}

/// A body that is a frame round something.
fn framed(paints: &Paints) -> String {
    format!(
        r#"<rect x="2.6" y="4" width="18.8" height="16" rx="2.8" {} {}/>"#,
        paints.body,
        edge(paints.rim, USUAL)
    )
}

fn recent(paints: &Paints) -> String {
    let Paints {
        body,
        rim,
        jewel,
        bright,
        ..
    } = *paints;
    [
        format!(r#"<circle cx="12" cy="12" r="8.8" {body} {}/>"#, edge(rim, USUAL)),
        format!(r#"<path d="M12 12V4.7A7.3 7.3 0 0 1 18.8 14.8Z" fill="{jewel}" fill-opacity=".26"/>"#),
        line("M12 5.4A6.6 6.6 0 0 1 18.1 14.5", jewel, 1.7),
        line("M12 7.4V12l3.1 1.8", bright, 1.6),
    ]
    .concat()
}

fn gallery(paints: &Paints) -> String {
    let Paints {
        body,
        back,
        rim,
        hole,
        jewel,
        ..
    } = *paints;
    let before = r#"<rect x="2.8" y="6.2" width="12.4" height="12.6" rx="2.5" transform="rotate(-7 2.8 6.2)""#;
    let front = r#"<rect x="7.6" y="4.4" width="13.2" height="14" rx="2.8""#;
    [
        format!(r#"{before} fill="{back}" {}/>"#, edge(rim, 1.15)),
        format!(r#"{front} fill="{hole}"/>"#),
        format!("{front} {body} {}/>", edge(rim, USUAL)),
        shape("M14.2 7.6 17.5 11.4 14.2 15.2 10.9 11.4Z", jewel),
    ]
    .concat()
}

fn home(paints: &Paints) -> String {
    [
        body_of(paints, "M3.4 10.6 12 3.4l8.6 7.2v8.2a2 2 0 0 1-2 2H5.4a2 2 0 0 1-2-2Z"),
        shape("M9.5 20.8v-5.6a2.5 2.5 0 0 1 5 0v5.6Z", paints.jewel),
    ]
    .concat()
}

fn desktop(paints: &Paints) -> String {
    let Paints { body, rim, jewel, .. } = *paints;
    [
        line("M9 20h6M12 16.6V20", rim, 1.55),
        format!(
            r#"<rect x="2.4" y="3.8" width="19.2" height="12.8" rx="2.6" {body} {}/>"#,
            edge(rim, USUAL)
        ),
        format!(r#"<rect x="6.4" y="12.6" width="11.2" height="2.1" rx="1.05" fill="{jewel}"/>"#),
    ]
    .concat()
}

fn documents(paints: &Paints) -> String {
    let sheet = "M5.4 3h8.3L19 8.3v11.1a2 2 0 0 1-2 2H7.4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2Z";
    [
        body_of(paints, sheet),
        shape("M13.6 3v4.2a1.2 1.2 0 0 0 1.2 1.2H19Z", paints.jewel),
        line("M8.5 13h7M8.5 16.4h4.5", paints.detail, 1.45),
    ]
    .concat()
}

fn downloads(paints: &Paints) -> String {
    let tray = "M3.4 14.4v3.4a2.7 2.7 0 0 0 2.7 2.7h11.8a2.7 2.7 0 0 0 2.7-2.7v-3.4h-3v2.5a1 1 0 0 1-1 1H7.4\
                a1 1 0 0 1-1-1v-2.5Z";
    [
        body_of(paints, tray),
        line("M12 3.6v9.8m0 0-3.8-3.7m3.8 3.7 3.8-3.7", paints.jewel, 2.2),
    ]
    .concat()
}

fn pictures(paints: &Paints) -> String {
    let Paints {
        back, detail, jewel, ..
    } = *paints;
    [
        framed(paints),
        format!(
            r#"<path d="M4 18.6 9.4 12.6l3.4 3.4 2.7-2.7 4.5 5.3Z" fill="{back}" {}/>"#,
            edge(detail, 1.05)
        ),
        format!(r#"<circle cx="15.6" cy="8.6" r="2.1" fill="{jewel}"/>"#),
    ]
    .concat()
}

fn music(paints: &Paints) -> String {
    let stem = "M9.6 16.2V6.2a1.2 1.2 0 0 1 .95-1.17l8.2-1.7a1 1 0 0 1 1.25.97V14.4M9.6 8.8 20 6.6";
    let jewel = paints.jewel;
    [
        line(stem, paints.detail, 1.9),
        format!(r#"<ellipse cx="7.4" cy="17.2" rx="3" ry="2.35" fill="{jewel}"/>"#),
        format!(r#"<ellipse cx="17.8" cy="15.2" rx="3" ry="2.35" fill="{jewel}"/>"#),
    ]
    .concat()
}

fn videos(paints: &Paints) -> String {
    let jewel = paints.jewel;
    [
        framed(paints),
        line("M6.2 6.8h1.8M11.1 6.8h1.8M16 6.8h1.8", paints.detail, 1.35),
        format!(
            r#"<path d="M10.1 10.1 15.7 13.1 10.1 16.1Z" fill="{jewel}" {}/>"#,
            edge(jewel, 0.8)
        ),
    ]
    .concat()
}

fn drive(paints: &Paints) -> String {
    let body = r#"<rect x="2.6" y="2.6" width="18.8" height="18.8" rx="3.4""#;
    [
        format!("{body} {}/>", paints.body),
        shape(
            "M2.6 15h18.8v3a3.4 3.4 0 0 1-3.4 3.4H6a3.4 3.4 0 0 1-3.4-3.4Z",
            paints.back,
        ),
        format!(r#"{body} fill="none" {}/>"#, edge(paints.rim, USUAL)),
        line("M6 5.6v7h2c1.7 0 2.7-1.4 2.7-3.5S9.7 5.6 8 5.6Z", paints.bright, 1.55),
        line("M5.6 18.2h6.8M14.6 7.4h3.6", paints.detail, 1.3),
    ]
    .concat()
}

fn bin(paints: &Paints) -> String {
    let rim = paints.rim;
    [
        line("M9 6.6V5a1.4 1.4 0 0 1 1.4-1.4h3.2A1.4 1.4 0 0 1 15 5v1.6", rim, 1.45),
        body_of(paints, "M5.2 7.6h13.6l-1.3 11.4a2 2 0 0 1-2 1.8H8.5a2 2 0 0 1-2-1.8Z"),
        line("M3.8 7.6h16.4", rim, 1.6),
        line("M9.8 11.2v6M14.2 11.2v6", paints.hole, 1.55),
    ]
    .concat()
}

/// The way round a wheel with eight teeth.
const WHEEL: &str = concat!(
    "M10.23 4.92 10.57 2.41 13.43 2.41 13.77 4.92A7.3 7.3 0 0 1 15.76 5.74L17.77 4.2 19.8 6.23 18.26 8.24",
    "A7.3 7.3 0 0 1 19.08 10.23L21.59 10.57 21.59 13.43 19.08 13.77A7.3 7.3 0 0 1 18.26 15.76L19.8 17.77 ",
    "17.77 19.8 15.76 18.26A7.3 7.3 0 0 1 13.77 19.08L13.43 21.59 10.57 21.59 10.23 19.08A7.3 7.3 0 0 1 8",
    ".24 18.26L6.23 19.8 4.2 17.77 5.74 15.76A7.3 7.3 0 0 1 4.92 13.77L2.41 13.43 2.41 10.57 4.92 10.23A7",
    ".3 7.3 0 0 1 5.74 8.24L4.2 6.23 6.23 4.2 8.24 5.74Z",
);

fn settings(paints: &Paints) -> String {
    let jewel = paints.jewel;
    [
        body_of(paints, WHEEL),
        format!(r#"<circle cx="12" cy="12" r="2.9" fill="{jewel}"/>"#),
    ]
    .concat()
}

/// The place on a ground of 24 by 24, in its color and in the grays that go with the dark or the light.
#[must_use]
pub fn emblem_of(look: &Look, place: &str, color: &str, is_dark: bool) -> String {
    let [top, foot, back, rim, detail, hole, bright] = if is_dark {
        [
            "#464351", "#2e2c36", "#24222b", "#686478", "#9692a6", "#17151c", "#eceaf3",
        ]
    } else {
        [
            "#dbdde8", "#c0c4d4", "#a9aec2", "#777c91", "#52566a", "#f3f3f6", "#20212b",
        ]
    };
    let paints = Paints {
        body: &painted(look, &format!("{top} to {foot}"), 1.0),
        back,
        rim,
        detail,
        bright,
        hole,
        jewel: &jewel_of(color, is_dark),
    };
    let draw = match place {
        "recent" => recent,
        "gallery" => gallery,
        "home" => home,
        "desktop" => desktop,
        "downloads" => downloads,
        "pictures" => pictures,
        "music" => music,
        "videos" => videos,
        "drive" => drive,
        "bin" => bin,
        "settings" => settings,
        _ => documents,
    };
    draw(&paints)
}
