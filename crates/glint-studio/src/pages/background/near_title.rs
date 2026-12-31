//! The title bar from close by: the field with the address, and the buttons of the window.

use super::near::{HIGH, PLAIN, WIDE, edge_of, folder_at, line_of, word};
use crate::making::js;
use crate::making::poster::buttons::buttons_at;
use crate::making::poster::carved::{between_folders, under_a_folder};
use crate::making::poster::cut::{Line, boxed, way_round};
use crate::making::poster::look::{Look, Room, disc, filled, ink_of, painted, path, rect, round_of};
use crate::making::poster::signs::{Sign, sign};
use glint_model::num::nearest_f64;

/// How high the title bar is.
pub const TITLE: f64 = 28.0;

/// The color in the first corner of a title bar.
#[must_use]
pub fn title_corner(look: &Look) -> String {
    look.color("title").to_owned()
}

/// The title bar, and what is seen below it of the files.
#[must_use]
pub fn title_near(look: &Look) -> String {
    close_to(look, 1.6, WIDE / 1.6)
}

/// The field with the address, and what is seen below it. The buttons of the window are beyond the picture.
#[must_use]
pub fn address_near(look: &Look) -> String {
    close_to(look, 2.4, WIDE)
}

/// The start of the title bar, so many `times` as large as on a window that ends at `end`.
fn close_to(look: &Look, times: f64, end: f64) -> String {
    let (wide, high) = (WIDE / times, HIGH / times);
    let corners = [round_of(look, "Sheet", 10.0, 20.0), 0.0, 0.0, 0.0];
    let sheet = Room {
        x: 7.0,
        y: TITLE,
        wide,
        high,
    };
    let paint = format!("{} {}", painted(look, look.color("sheet"), 1.0), line_of(look));
    let drawn = [
        rect(0.0, 0.0, wide, high, 0.0, &painted(look, look.color("window"), 1.0)),
        rect(0.0, 0.0, wide, TITLE, 0.0, &painted(look, look.color("title"), 1.0)),
        title_of(look, 7.0, 82.0, end),
        path(&way_round(look, "Sheet", sheet, corners), &paint),
        folder_at(look, 17.0, TITLE + 11.0, 30.0),
        rect(
            55.0,
            TITLE + 17.0,
            44.0,
            9.0,
            4.5,
            &filled(&ink_of(look, look.color("sheet")), 1.0),
        ),
        word(55.0, TITLE + 34.0, 60.0, look.color("quiet"), 0.6),
    ];
    format!(r#"<g transform="scale({})">{}</g>"#, js::text(times), drawn.concat())
}

/// The field with the address, which begins at `x`, and the buttons of the window, which ends at `end`.
#[must_use]
pub fn title_of(look: &Look, x: f64, wide: f64, end: f64) -> String {
    let address = address_of(look, look.color("title"), x, 5.0, wide);
    [address, buttons_of(look, end)].concat()
}

/// The field with the address, from (x, y) on and on this ground.
#[must_use]
pub fn address_of(look: &Look, ground: &str, x: f64, y: f64, wide: f64) -> String {
    let ink = ink_of(look, ground);
    let high = 18.0;
    let address = look.chosen("address");
    let field = match address {
        "line" => path(
            &format!("M{} {}h{}", js::text(x), js::text(y + high), js::text(wide)),
            &format!(r#"stroke="{ink}" stroke-width="1.5" stroke-opacity="0.5""#),
        ),
        "plain" => String::new(),
        _ => {
            let round = if address == "pill" {
                high / 2.0
            } else {
                round_of(look, "Controls", 6.0, 9.0)
            };
            let room = Room { x, y, wide, high };
            let (edge, line) = edge_of(look, "Controls", room, [round; 4]);
            let paint = format!("{} {line}", filled(&ink, 0.08));
            [boxed(look, "Controls", room, round, &paint), edge].concat()
        }
    };
    let under = |x: f64, wide: f64| {
        let room = Room {
            x,
            y: y + 4.0,
            wide,
            high: 10.0,
        };
        under_a_folder(look, room, &filled(&ink, 0.14))
    };
    [
        field,
        between_folders(look, x + 37.0, y + 9.0, &ink, String::new()),
        under(x + 9.0, 24.0),
        word(x + 9.0, y + 9.0, 24.0, &ink, 0.4),
        under(x + 41.0, 34.0),
        word(x + 41.0, y + 9.0, 34.0, &ink, PLAIN),
    ]
    .concat()
}

/// The buttons of a window that ends at `end`.
#[must_use]
pub fn buttons_of(look: &Look, end: f64) -> String {
    let ink = ink_of(look, look.color("title"));
    let all = [(Sign::Least, "yellow"), (Sign::Most, "green"), (Sign::Close, "red")];
    let has_dots = look.chosen("buttons") == "dots";
    let line = Line {
        color: &ink,
        much: 0.9,
        wide: 1.8,
    };
    if let Some(own) = buttons_at(look, [45.0, 28.0, 11.0].map(|off| end - off), TITLE / 2.0, 9.5, line) {
        return own;
    }
    let drawn = all.into_iter().enumerate().map(|(at, (name, color))| {
        let at = nearest_f64(at);
        if has_dots {
            disc(
                end - 43.0 + at * 15.0,
                TITLE / 2.0,
                4.5,
                &filled(look.color(color), 1.0),
            )
        } else {
            sign(name, end - 45.0 + at * 17.0, TITLE / 2.0, 11.0, &ink, 0.9, 2.4)
        }
    });
    drawn.collect()
}
