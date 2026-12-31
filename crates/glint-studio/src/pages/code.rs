//! The colors of code in a look, and those of its map of a disk: some that are ready, and each for itself. Glint's own
//! options have none of them.

use super::studio::{Side, Studio};
use super::work::How;
use crate::does;
use crate::making::code::schemes::{Scheme, schemes};
use crate::making::code::small::{SHAPE, little_code, little_map, much_code};
use crate::making::code::{parts, said, tone_of, with_color, with_tone, worn};
use crate::making::modes::of;
use crate::making::theme::Theme;
use crate::sdk::page::{Block, Pick, ui};
use crate::sdk::picture::{Picture, Seen};
use crate::sdk::words::say;
use crate::t;
use glint_model::style::{Color, TreemapTone};
use std::rc::Rc;

/// The page of them.
struct OfCode(Studio);

/// The page of the colors of code and of the map of a disk.
#[must_use]
pub fn of_code(studio: &Studio) -> Rc<dyn Side> {
    Rc::new(OfCode(studio.clone()))
}

/// What the page is called.
#[must_use]
pub fn title() -> String {
    // For translators: a page with the colors of program code and with those of the map that "Disk usage" draws.
    t!("Code and disk usage")
}

/// A drawing as what a page shows.
fn seen_as(svg: String) -> Seen {
    Picture::of_bytes(svg.into_bytes()).into()
}

impl OfCode {
    /// Code as it is in the look, and as it can be.
    fn ready(&self) -> Vec<Block> {
        let work = self.0.work();
        let (theme, is_dark, sides, seen) = (work.theme(), work.is_dark(), work.sides(), work.seen());
        let much = much_code(&theme, &seen, &worn(&theme, is_dark, &seen));
        vec![
            ui::text(format!("### {}", t!("Colors of code"))),
            ui::picture(seen_as(much), t!("Code in the colors of this look"))
                .id("code")
                .into(),
            ui::tiles(schemes())
                .id("code-ways")
                .size("medium")
                .more("ratio", SHAPE)
                .pick(Pick::One)
                .picked(|scheme| scheme.is_on(&theme, &sides))
                .title(Scheme::label)
                .picture(|scheme| {
                    let made = scheme.on(&theme, &sides);
                    seen_as(little_code(&theme, &seen, &worn(&made, is_dark, &seen)))
                })
                .on_change(does!([work] |picked: Vec<Scheme>| {
                    let Some(scheme) = picked.first() else { return Ok(()) };
                    let sides = work.sides();
                    work.change(scheme.label(), |theme| scheme.on(theme, &sides), How::default()).await
                }))
                .into(),
        ]
    }

    /// Each color of code on the side that is seen.
    fn each(&self) -> Vec<Block> {
        let work = self.0.work();
        let (theme, is_dark, seen) = (work.theme(), work.is_dark(), work.seen());
        let colors = said(&theme, is_dark).or(worn(&theme, is_dark, &seen));
        let fields = parts(&colors).map(|(key, name, color)| {
            // What has no color is written as the text is.
            let color = color.map_or_else(|| of(&seen, "text").to_owned(), Color::hex);
            ui::color(say(name), color)
                .id(format!("code-{key}"))
                .on_text(does!([work] |color: String| {
                    let make = |theme: &Theme| with_color(theme, work.is_dark(), key, &color);
                    let how = How::joins(format!("code-{key}"));
                    work.change(t!("Colors of code"), make, how).await
                }))
                .into()
        });
        fields.collect()
    }

    /// The map of a disk in each of its colors.
    fn map(&self) -> Vec<Block> {
        let work = self.0.work();
        let (theme, is_dark, seen) = (work.theme(), work.is_dark(), work.seen());
        let tone = tone_of(&theme, is_dark);
        vec![
            ui::text(format!("### {}", t!("Disk usage"))),
            ui::tiles(TreemapTone::ALL.to_vec())
                .id("map-ways")
                .size("medium")
                .more("ratio", SHAPE)
                .pick(Pick::One)
                .picked(|one| *one == tone)
                .title(|one| say(one.name()))
                .picture(|one| seen_as(little_map(&theme, &seen, *one)))
                .on_change(does!([work] |picked: Vec<TreemapTone>| {
                    let Some(tone) = picked.first().copied() else { return Ok(()) };
                    work.change(say(tone.name()), |theme| with_tone(theme, tone), How::default()).await
                }))
                .into(),
        ]
    }
}

impl Side for OfCode {
    fn blocks(self: Rc<Self>) -> Vec<Block> {
        vec![self.ready().into(), self.each().into(), self.map().into()]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::making::options::before;
    use crate::making::theme::{Part, is_same, plain, taken, with_style};
    use crate::pages::begun::begun;
    use crate::pages::studio::Tab;
    use crate::sdk::test::Look;
    use glint_model::style::SyntaxColors;
    use serde_json::json;

    /// The page of a look that is seen in the dark.
    fn opened() -> (crate::sdk::test::Window, crate::sdk::test::Page) {
        let theme = with_style(&plain("Mine"), [("corners", Some(json!("round")))]);
        let look = Look {
            theme,
            is_dark: true,
            ..Look::default()
        };
        let (window, page) = begun(look, Some(Tab::Colors));
        page.press("Code and disk usage");
        (window, page)
    }

    fn named(name: &str) -> usize {
        let mut all = schemes().into_iter();
        all.position(|one| one.id() == name).expect("it is one of them")
    }

    #[test]
    fn a_press_has_code_in_the_colors_of_a_scheme_by_day_and_by_night() {
        let (window, page) = opened();
        let before = window.theme();
        assert_eq!(page.list("code-ways").ticked(), [0], "it has none of its own");
        page.list("code-ways").tick(named("Dracula"));
        assert_eq!(window.at("/style/dark/syntax/keyword"), json!("#ff79c6"));
        let said_of = |theme: &Theme| [false, true].map(|is_dark| said(theme, is_dark));
        assert!(said_of(&window.theme()).iter().all(|colors| !colors.is_empty()));
        assert_eq!(page.list("code-ways").ticked(), [named("Dracula")]);
        assert_eq!(page.held("code-keyword"), json!("#ff79c6"));
        let without = taken(&window.theme(), &before, &[Part::Colors]);
        assert!(is_same(&without, &before), "nothing else changes");
        page.list("code-ways").tick(0);
        assert_eq!(said_of(&window.theme()), [SyntaxColors::default(); 2]);
    }

    #[test]
    fn each_color_of_code_is_chosen_for_itself_on_the_side_that_is_seen() {
        let (window, page) = opened();
        assert_eq!(page.held("code-string"), json!("#a3e09f"), "what is worn");
        for color in ["#ff0000", "#ffaa00", "#ffcc00"] {
            page.fill("code-string", color);
        }
        assert_eq!(window.at("/style/dark/syntax"), json!({ "string": "#ffcc00" }));
        assert_eq!(window.at("/style/light"), json!(null));
        assert_eq!(page.held("code-string"), json!("#ffcc00"));
        page.press("Undo");
        assert_eq!(window.at("/style/dark"), json!(null), "a drag is one step");
    }

    #[test]
    fn the_map_of_a_disk_has_other_colors_with_a_press() {
        let (window, page) = opened();
        assert_eq!(page.list("map-ways").ticked(), [0]);
        let titles = page.list("map-ways").titles();
        let neon = titles.iter().position(|title| title == "Neon").expect("it is there");
        page.list("map-ways").tick(neon);
        for side in ["light", "dark"] {
            assert_eq!(window.at(&format!("/style/{side}/treemap")), json!("neon"));
        }
        assert_eq!(page.list("map-ways").ticked(), [neon]);
    }

    #[test]
    fn a_word_leads_to_the_page() {
        let (_window, page) = begun(Look::default(), Some(Tab::Colors));
        page.press("Find anything");
        page.fill("What it is about", "keywords");
        page.press("Code and disk usage");
        assert_eq!(page.list("code-ways").titles().len(), schemes().len());
    }

    #[test]
    fn the_studio_as_it_was_before_has_none_of_it() {
        let _before = before::go_back();
        let (_window, page) = begun(Look::default(), Some(Tab::Colors));
        assert!(page.has("Known colors") && !page.has("Code and disk usage"));
    }
}
