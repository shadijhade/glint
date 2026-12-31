//! The fonts of a look: the name of a folder, a few files and a line of code.

use crate::making::js;
use crate::making::poster::folders::folder;
use crate::making::poster::head::{cased, weight_of};
use crate::making::poster::icons::page;
use crate::making::poster::look::{filled, ink_of, look_of, painted, rect};
use crate::making::poster::signs::Sign;
use crate::making::poster::words::{At, REGULAR, Words, say as written};
use crate::making::theme::{Seen, Theme};
use crate::sdk::fault::Done;
use crate::sdk::looks;
use crate::sdk::now::app;
use crate::sdk::picture::{Picture, Seen as Pictured};
use glint_model::num::nearest_f64;

/// How wide it is.
const WIDE: f64 = 200.0;

/// How high it is: about as high as it is wide, as the place is that a tile has for it.
const HIGH: f64 = 204.0;

/// What is written in a look, large enough to tell its fonts. The words are those of the small windows.
pub async fn in_words(theme: Theme, is_dark: bool) -> Done<Pictured> {
    let seen = Seen::of_texts(&looks::colors(&theme, is_dark).await?);
    Ok(Picture::of_bytes(words_in(&theme, &seen).into_bytes()).into())
}

/// The drawing of it, with the colors that are `seen` that way.
pub(super) fn words_in(theme: &Theme, seen: &Seen) -> String {
    let look = look_of(theme, seen);
    let font = look.word("font");
    let ink = ink_of(&look, look.color("sheet"));
    // Names begin on the side that one reads from, and code on the left everywhere.
    let is_from_right = app().is_right_to_left;
    let at = if is_from_right { At::Right } else { At::Left };
    let begins = |x: f64| if is_from_right { WIDE - x } else { x };
    let heading = Words {
        color: &ink,
        font: look.word("headFont").or(font),
        weight: weight_of(&look),
        at,
        ..Words::sized(50.0)
    };
    let name = Words {
        color: &ink,
        font,
        // How heavy the names of files are.
        weight: match look.word("textWeight") {
            Some("semibold") => 600.0,
            Some("bold") => 700.0,
            _ => REGULAR,
        },
        at,
        ..Words::sized(17.0)
    };
    let code = Words {
        color: &ink,
        font: look.word("codeFont").or(Some("Consolas")),
        ..Words::sized(15.5)
    };
    let row = |nth: usize, picture: String, words: &str| {
        let words = written(words, begins(45.0), 92.0 + nearest_f64(nth) * 27.0, name);
        [picture, words].concat()
    };
    let number = |nth: usize, words: &str| {
        // Only one that isn't as the rest is shown for itself.
        let Some(font) = look.word("numberFont") else {
            return String::new();
        };
        let how = Words {
            font: Some(font),
            at: if is_from_right { At::Left } else { At::Right },
            ..Words { size: 15.0, ..name }
        };
        written(words, begins(188.0), 92.0 + nearest_f64(nth) * 27.0, how)
    };
    let left = begins(26.5) - 10.5;
    let icon = |y: f64, kind: &str, key: &str, mark: Sign| page(&look, left, y, 21.0, kind, key, mark);
    let paint = painted(&look, look.color("sheet"), 1.0);
    let drawn = [
        rect(0.5, 0.5, WIDE - 1.0, HIGH - 1.0, 7.0, &paint),
        written(&cased(&look, "Glint"), begins(16.0), 58.0, heading),
        row(0, folder(&look, left, 75.0, 21.0), "Harbor 2026"),
        row(1, icon(102.0, "image", "blue", Sign::Image), "Bay at dawn"),
        row(2, icon(129.0, "pdf", "red", Sign::Text), "Quarterly.pdf"),
        number(0, "3"),
        number(1, "4.6"),
        number(2, "85"),
        rect(12.0, 162.0, WIDE - 24.0, 29.0, 5.0, &filled(&ink, 0.07)),
        written("let sum = 0;", 21.0, 182.0, code),
    ];
    let [wide, high] = [WIDE, HIGH].map(js::text);
    format!(
        concat!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {} {}" width="{}" height="{}">"#,
            "<defs>{}</defs>{}</svg>"
        ),
        wide,
        high,
        wide,
        high,
        look.defs.all(),
        drawn.concat()
    )
}
