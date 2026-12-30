//! The signs on buttons and in menus with thinner, thicker or sharper lines than they are drawn with, or as Windows has them,
//! as the person chose ([`Strokes`]).
//!
//! Every sign is a drawing of Lucide's: lines two units wide with round ends, all said once at the head of its file. GPUI
//! keeps what it drew of a file by the file's path, so lines of another width need another path: the file's own with what is
//! asked of its lines after a `?`, which [`Assets`] reads. The kit's resolver ([`path_for`]) asks for it where a sign is
//! drawn.

use crate::theme;
use glint_model::style::Strokes;
use gpui_kit::assets::AllAssets;
use gpui_kit::{App, AssetSource, SharedString};
use std::borrow::Cow;

mod windows;

/// How the lines are said in the files that are embedded: how wide they are, how they end and how they meet.
const DRAWN: [&str; 3] = [
    r#"stroke-width="2""#,
    r#"stroke-linecap="round""#,
    r#"stroke-linejoin="round""#,
];

/// The ribbon of a bookmark, two parts wide and three high: the sign of a label or a tag where somebody chose it over a dot.
pub const RIBBON: &str = "glint/ribbon.svg";
/// Its outline.
pub const RIBBON_LINE: &str = "glint/ribbon-line.svg";

/// The signs that Glint draws itself, by their paths.
const OWN: [(&str, &[u8]); 2] = [
    (RIBBON, include_bytes!("strokes/ribbon.svg")),
    (RIBBON_LINE, include_bytes!("strokes/ribbon-line.svg")),
];

/// Everything that is embedded, with a sign as its path asks for it.
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> gpui_kit::Result<Option<Cow<'static, [u8]>>> {
        if let Some((_, drawn)) = OWN.iter().find(|(own, _)| *own == path) {
            return Ok(Some(Cow::Borrowed(*drawn)));
        }
        let Some((file, lines)) = path.split_once('?') else {
            return AllAssets.load(path);
        };
        let drawn = AllAssets.load(file)?;
        let Some(&strokes) = Strokes::ALL.iter().find(|&&strokes| asked(strokes) == Some(lines)) else {
            return Ok(drawn);
        };
        let windows = (strokes == Strokes::Windows).then(|| windows::drawn(file)).flatten();
        Ok(match windows {
            Some(drawn) => Some(drawn.into_bytes().into()),
            None => drawn.map(|drawn| with_lines(drawn, strokes)),
        })
    }

    fn list(&self, path: &str) -> gpui_kit::Result<Vec<SharedString>> {
        AllAssets.list(path)
    }
}

/// The path of the sign at `path`, with the lines that were chosen. `None`: as it is.
pub fn path_for(path: &str, cx: &App) -> Option<SharedString> {
    let lines = asked(theme::strokes(cx))?;
    // Only a file of the embedded ones is read with something after it.
    (path.starts_with("icons/") && !path.contains('?')).then(|| format!("{path}?{lines}").into())
}

/// What a path says after its `?` for `strokes`. `None` for the lines that signs are drawn with.
fn asked(strokes: Strokes) -> Option<&'static str> {
    match strokes {
        Strokes::Regular => None,
        Strokes::Thin => Some("thin"),
        Strokes::Thick => Some("thick"),
        Strokes::Sharp => Some("sharp"),
        Strokes::Windows => Some("windows"),
    }
}

/// `drawn` with its lines as `strokes` says. A file whose head says them in another way stays as it is.
fn with_lines(drawn: Cow<'static, [u8]>, strokes: Strokes) -> Cow<'static, [u8]> {
    let [wide, end, meet] = DRAWN;
    let lines = match strokes {
        Strokes::Regular => return drawn,
        Strokes::Thin => [r#"stroke-width="1.25""#, end, meet],
        Strokes::Thick => [r#"stroke-width="2.75""#, end, meet],
        Strokes::Sharp => [wide, r#"stroke-linecap="square""#, r#"stroke-linejoin="miter""#],
        // One pixel at the usual size, as those of Windows have, beside which they stand.
        Strokes::Windows => [r#"stroke-width="1.5""#, end, meet],
    };
    let Ok(text) = std::str::from_utf8(&drawn) else {
        return drawn;
    };
    let said = DRAWN.into_iter().zip(lines);
    let text = said.fold(text.to_owned(), |text, (drawn, asked)| text.replacen(drawn, asked, 1));
    text.into_bytes().into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::assets::IconName;

    fn text(path: &str) -> Option<String> {
        let drawn = Assets.load(path).unwrap()?;
        Some(String::from_utf8(drawn.into_owned()).unwrap())
    }

    #[test]
    fn a_sign_is_embedded_as_it_is_and_with_each_kind_of_line() {
        for sign in [IconName::House, IconName::Search, IconName::Ellipsis] {
            let path = sign.path();
            let plain = text(&path).unwrap();
            assert!(
                DRAWN.iter().all(|said| plain.contains(said)),
                "{path} says its lines in another way"
            );
            for lines in Strokes::ALL.iter().copied().filter_map(asked) {
                let other = text(&format!("{path}?{lines}")).unwrap();
                assert_ne!(other, plain, "{path} with {lines} lines");
                assert!(
                    !DRAWN.iter().all(|said| other.contains(said)),
                    "{path} with {lines} lines"
                );
            }
        }
    }

    #[test]
    fn a_ribbon_and_its_outline_are_two_parts_wide_and_three_high() {
        for (path, how) in [(RIBBON, "fill"), (RIBBON_LINE, "stroke")] {
            let drawn = text(path).unwrap();
            assert!(drawn.contains(r#"viewBox="0 0 16 24""#), "{drawn}");
            assert!(drawn.contains(&format!(r#"{how}="currentColor""#)), "{drawn}");
        }
    }

    #[test]
    fn a_path_that_asks_for_no_lines_or_unknown_ones_loads_what_is_there() {
        let path = IconName::House.path();
        assert_eq!(text(&format!("{path}?curly")), text(&path));
        Assets.load("icons/no-such-sign.svg?thin").unwrap_err();
    }

    #[gpui_kit::test]
    fn a_sign_is_drawn_by_another_path_only_where_other_lines_were_chosen(cx: &mut gpui_kit::TestAppContext) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            let wear = |strokes, cx: &mut App| {
                let mut settings = glint_model::store::Settings::default();
                settings.style.drawn.strokes = strokes;
                theme::set_looks(cx, theme::Looks::from(&settings));
            };
            wear(Strokes::Regular, cx);
            assert_eq!(path_for("icons/house.svg", cx), None);
            wear(Strokes::Thin, cx);
            assert_eq!(path_for("icons/house.svg", cx).as_deref(), Some("icons/house.svg?thin"));
            // One that is no embedded sign, and one that says its lines already.
            assert_eq!(path_for("logo.svg", cx), None);
            assert_eq!(path_for("icons/house.svg?thick", cx), None);
        });
    }
}
