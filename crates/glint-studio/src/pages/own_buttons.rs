//! The window's own three buttons with the signs of a look: some that are ready, and a pad to draw each on.

use super::background::near_buttons::{SIGNS, signs_near};
use super::by_hand::{Away, ByHand, title};
use super::studio::{Side, Studio};
use super::work::How;
use crate::does;
use crate::english;
use crate::making::buttons::{BUTTONS, SETS, Set, without};
use crate::making::shown::without_shown;
use crate::making::theme::{Theme, style_of};
use crate::sdk::page::{Block, Pick, ui};
use crate::sdk::picture::Picture;
use crate::sdk::words::say;
use crate::t;
use glint_model::style::Buttons;
use serde_json::Value as Json;
use std::cell::Cell;
use std::rc::Rc;

/// What this page is called among the tabs of "Header and bars".
pub const OWN_BUTTONS: &str = "own-buttons";

/// What each of the buttons does, in English and in the order of [`BUTTONS`].
pub const LABELS: [&str; 3] = [
    // For translators: a button of the window, at the end of its title bar.
    english!("Minimize"),
    // For translators: a button of the window, at the end of its title bar.
    english!("Maximize"),
    english!("Close"),
];

/// The page.
struct OwnButtons {
    hand: Rc<ByHand>,
    /// Which of them is drawn on the pad.
    drawn: Cell<&'static str>,
}

/// The page of the window's buttons.
#[must_use]
pub fn own_buttons(studio: &Studio) -> Rc<dyn Side> {
    let [.., close] = BUTTONS;
    Rc::new(OwnButtons {
        hand: Rc::new(ByHand::new(studio)),
        drawn: Cell::new(close),
    })
}

/// What the style of `theme` says for `key`, or nothing.
fn of_style<'theme>(theme: &'theme Theme, key: &str) -> &'theme str {
    style_of(theme).get(key).and_then(Json::as_str).unwrap_or_default()
}

/// What a set is called. Without one they are as Windows has them.
fn label_of(set: Option<&'static Set>) -> String {
    say(set.map_or(Buttons::Windows.name(), |set| set.label))
}

impl OwnButtons {
    fn ready(self: &Rc<Self>) -> Block {
        let (me, work, side) = (self, self.hand.studio().work(), self.hand.mode());
        let (theme, seen) = (work.theme(), work.seen());
        let is_bare = !self.hand.has_one(&BUTTONS) && matches!(of_style(&theme, "buttons"), "" | "windows");
        let none = self.hand.can_have_none(&BUTTONS).then_some(None);
        let all = none.into_iter().chain(SETS.iter().map(Some));
        ui::tiles(all.collect::<Vec<Option<&'static Set>>>())
            .id(format!("button-ways {}", self.hand.name("")))
            .size("medium")
            .more("ratio", SIGNS)
            .pick(Pick::One)
            .picked(|one| one.map_or(is_bare, |one| one.is_on(&theme, side)))
            .title(|one| label_of(*one))
            .picture(|one| {
                let shown = one.map_or_else(|| without(&theme, side), |one| one.on(&theme, side));
                Picture::of_bytes(signs_near(&shown, &seen).into_bytes()).into()
            })
            .on_change(does!([me] |ticked: Vec<Option<&'static Set>>| {
                let Some(set) = ticked.into_iter().next() else { return Ok(()) };
                let mode = me.hand.mode();
                let make = |theme: &Theme| set.map_or_else(|| without(theme, mode), |set| set.on(theme, mode));
                me.hand.studio().work().change(label_of(set), make, How::default()).await
            }))
            .into()
    }

    fn which(self: &Rc<Self>) -> Block {
        let me = self;
        let all = BUTTONS
            .iter()
            .zip(LABELS)
            .map(|(name, label)| ((*name).to_owned(), say(label)));
        // For translators: a title over choices: which button of the window is drawn: the one to minimize it, to
        // maximize it or to close it.
        ui::choice(t!("Which button"), self.drawn.get(), all.collect())
            .id("button-drawn")
            .on_text(does!([me] |value: String| {
                if let Some(name) = BUTTONS.into_iter().find(|name| *name == value) {
                    me.drawn.set(name);
                }
                Ok(())
            }))
            .into()
    }
}

impl Side for OwnButtons {
    fn blocks(self: Rc<Self>) -> Vec<Block> {
        let away: Away = Rc::new(without_shown);
        vec![
            self.hand.modes(),
            self.ready(),
            ui::text(format!("### {}", title())),
            self.which(),
            self.hand.pad(self.drawn.get(), &away).into(),
        ]
    }
}

#[cfg(test)]
mod tests {
    use crate::making::theme::{drawings_of, is_same, plain};
    use crate::pages::begun::begun;
    use crate::pages::studio::Tab;
    use crate::sdk::test::Look;
    use serde_json::json;

    #[test]
    fn the_windows_buttons_get_signs_with_a_press_and_windows_own_with_another() {
        let theme = plain("Mine");
        let (window, page) = begun(Look::of(theme.clone()), Some(Tab::Bars));
        page.tab("Window buttons");
        let list = "button-ways ";
        assert_eq!(page.list(list).ticked(), [0]);
        assert_eq!(page.list(list).titles()[0], "Like Windows");
        page.list(list).tick(4);
        assert_eq!(window.at("/style/buttons"), json!("own"));
        assert_eq!(drawings_of(&window.theme()).len(), 3);
        assert_eq!(page.list(list).ticked(), [4]);
        // One of the three is another one then, so it is none of those that are ready.
        page.press("Take it away");
        assert_eq!(drawings_of(&window.theme()).len(), 2);
        assert_eq!(page.list(list).ticked(), [0; 0]);
        page.fill("button-drawn", "btn-min");
        assert!(page.can("Take it away"));
        page.list(list).tick(0);
        assert!(is_same(&window.theme(), &theme));
    }
}
