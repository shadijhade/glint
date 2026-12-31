//! The colors that people know, each as a small window of the look that is on. A press puts them on it.

use super::studio::{Side, Studio};
use super::work::How;
use crate::does;
use crate::making::famous::{FAMOUS, Famous, in_famous};
use crate::making::theme::{Part, Theme, is_alike_in, with_style};
use crate::sdk::looks::{self, Shows};
use crate::sdk::page::{Block, Pick, ui};
use crate::t;
use std::rc::Rc;

/// The page of them.
struct OfFamous(Studio);

/// The look in the colors of one of them.
#[derive(Clone)]
struct Seen {
    colors: &'static Famous,
    look: Rc<Theme>,
}

/// The page of the colors that people know.
#[must_use]
pub fn of_famous(studio: &Studio) -> Rc<dyn Side> {
    Rc::new(OfFamous(studio.clone()))
}

impl Side for OfFamous {
    fn blocks(self: Rc<Self>) -> Vec<Block> {
        let work = self.0.work();
        let (theme, is_dark) = (work.theme(), work.is_dark());
        // Without the look's own drawings: so the colors can be told apart, and less is sent to Glint.
        let bare = with_style(&theme, [("drawings", None), ("stickers", None)]);
        let all = FAMOUS.iter().map(|colors| Seen {
            colors,
            look: Rc::new(in_famous(&bare, colors)),
        });
        vec![
            ui::text(t!(
                "Palettes that people know from other programs, for the light and the dark"
            )),
            ui::tiles(all.collect::<Vec<_>>())
                .id("famous")
                .size("medium")
                .pick(Pick::One)
                .picked(|one| is_alike_in(Part::Colors, &one.look, &theme))
                .title(|one| one.colors.name.to_owned())
                .picture(|one| looks::picture(&one.look, is_dark, Shows::default()))
                .on_change(does!([work] |picked: Vec<Seen>| {
                    let Some(Seen { colors, .. }) = picked.first() else { return Ok(()) };
                    let make = |theme: &Theme| in_famous(theme, colors);
                    work.change(colors.name, make, How::default()).await
                }))
                .into(),
        ]
    }
}

#[cfg(test)]
mod tests {
    use crate::making::famous::{FAMOUS, Famous};
    use crate::making::theme::{Part, is_same, plain, taken, with_style};
    use crate::pages::begun::begun;
    use crate::pages::studio::Tab;
    use crate::sdk::test::Look;
    use serde_json::json;

    /// The number of the palette with this name.
    fn known(name: &str) -> (usize, &'static Famous) {
        let mut all = FAMOUS.iter().enumerate();
        all.find(|(_, one)| one.name == name).expect("it is one of them")
    }

    #[test]
    fn a_press_has_the_look_in_the_colors_that_one_knows_and_nothing_else_of_it_changes() {
        let theme = with_style(
            &plain("Mine"),
            [("corners", Some(json!("round"))), ("scene", Some(json!("dunes")))],
        );
        let mut dark = theme.clone();
        dark.insert("mode".into(), json!("dark"));
        let look = Look {
            theme: dark,
            is_dark: true,
            ..Look::default()
        };
        let (window, page) = begun(look, Some(Tab::Colors));
        let (at, dracula) = known("Dracula");
        page.press("Known colors");
        page.list("famous").tick(at);
        assert_eq!(window.at("/style/dark/sheet"), json!(dracula.dark.get("sheet")));
        assert_eq!(window.at("/style/light/sheet"), json!(dracula.light.get("sheet")));
        let without = taken(&window.theme(), &plain(""), &[Part::Colors]);
        assert!(is_same(&without, &theme));
        assert_eq!(page.list("famous").ticked(), [at]);
    }

    #[test]
    fn ideas_for_words_that_name_one_are_in_its_colors() {
        let (window, page) = begun(Look::default(), None);
        let (_, nord) = known("Nord");
        page.fill("A word or a mood", "a rainy night in nord");
        page.list("ideas").tick(1);
        assert_eq!(window.at("/style/light/sheet"), json!(nord.light.get("sheet")));
    }
}
