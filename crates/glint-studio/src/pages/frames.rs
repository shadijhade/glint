//! Frames round the parts of the window: some that are ready, and a pad to draw one on.

use super::background::near_frame::{SHAPE, frame_near};
use super::by_hand::{Away, ByHand, title};
use super::studio::{Side, Studio};
use super::work::How;
use crate::does;
use crate::making::frames::{PARTS, Part, Ready, ready_for, ready_in, without};
use crate::making::theme::Theme;
use crate::sdk::page::{Block, Pick, ui};
use crate::sdk::picture::Picture;
use crate::sdk::words::say;
use crate::t;
use std::cell::Cell;
use std::rc::Rc;

/// What this page is called among the tabs of "Shapes and text".
pub const FRAMES: &str = "frames";

/// The page.
struct Frames {
    hand: Rc<ByHand>,
    part: Cell<Part>,
}

/// The page of the frames.
#[must_use]
pub fn frames(studio: &Studio) -> Rc<dyn Side> {
    let [first, ..] = PARTS;
    Rc::new(Frames {
        hand: Rc::new(ByHand::new(studio)),
        part: Cell::new(first),
    })
}

/// What having no frame is called.
fn no_frame() -> String {
    // For translators: a choice: nothing is drawn round this part of the window.
    t!("No frame")
}

impl Frames {
    /// The choice of what the frame goes round.
    fn parts(self: &Rc<Self>) -> Block {
        let me = self;
        let all = PARTS.map(|part| (part.drawing().to_owned(), say(part.label())));
        // For translators: a title over choices: the part of the window that has a frame, such as the toolbar.
        ui::choice(t!("What the frame goes round"), self.part.get().drawing(), all.to_vec())
            .id("frame-part")
            .on_text(does!([me] |value: String| {
                if let Some(part) = Part::of(&value) {
                    me.part.set(part);
                }
                Ok(())
            }))
            .into()
    }

    /// Those that are ready for the part, and none.
    fn ready(self: &Rc<Self>) -> Block {
        let (me, part, work) = (self, self.part.get(), self.hand.studio().work());
        let (theme, seen, name) = (work.theme(), work.seen(), self.hand.name(part.drawing()));
        let on = ready_in(&theme, part, &name);
        let is_bare = !self.hand.has_one(&[part.drawing()]);
        let none = self.hand.can_have_none(&[part.drawing()]).then_some(None);
        let all = none.into_iter().chain(ready_for(part).map(Some));
        ui::tiles(all.collect::<Vec<Option<&'static Ready>>>())
            .id(format!("frame-ways {name}"))
            .size("medium")
            .more("ratio", SHAPE)
            .pick(Pick::One)
            .picked(|ready| ready.map_or(is_bare, |ready| on == Some(ready)))
            .title(|ready| ready.map_or_else(no_frame, |ready| say(ready.label)))
            .picture(|ready| {
                let made = ready.map_or_else(|| without(&theme, part, &name), |ready| ready.on(&theme, part, &name));
                Picture::of_bytes(frame_near(&made, &seen, part).into_bytes()).into()
            })
            .on_change(does!([me] |ticked: Vec<Option<&'static Ready>>| {
                let Some(ready) = ticked.into_iter().next() else { return Ok(()) };
                let (part, work) = (me.part.get(), me.hand.studio().work());
                let name = me.hand.name(part.drawing());
                let label = ready.map_or_else(no_frame, |ready| say(ready.label));
                let make = |theme: &Theme| {
                    // One that is there may have brought corners along, which go with it.
                    let bare = without(theme, part, &name);
                    ready.map_or_else(|| bare.clone(), |ready| ready.on(&bare, part, &name))
                };
                work.change(label, make, How::default()).await
            }))
            .into()
    }
}

impl Side for Frames {
    fn blocks(self: Rc<Self>) -> Vec<Block> {
        let part = self.part.get();
        let away: Away = Rc::new(move |theme, name| without(theme, part, name));
        vec![
            self.parts(),
            self.hand.modes(),
            self.ready(),
            ui::text(format!("### {}", title())),
            self.hand.pad(part.drawing(), &away).into(),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::making::theme::{drawings_of, is_same, plain, style_of};
    use crate::pages::begun::begun;
    use crate::pages::studio::Tab;
    use crate::sdk::test::{Look, Page, Window};
    use serde_json::json;

    fn opened(theme: Theme) -> (Window, Page) {
        let (window, page) = begun(Look::of(theme), Some(Tab::Shapes));
        page.tab("Frames");
        (window, page)
    }

    #[test]
    fn a_frame_goes_round_a_part_with_a_press_and_goes_again_with_another() {
        let theme = plain("Mine");
        let (window, page) = opened(theme.clone());
        for part in PARTS {
            page.fill("frame-part", part.drawing());
            let list = format!("frame-ways {}", part.drawing());
            assert_eq!(page.list(&list).ticked(), [0], "there is none yet");
            assert_eq!(page.list(&list).titles().len(), ready_for(part).count() + 1);
            page.list(&list).tick(3);
            assert!(drawings_of(&window.theme()).contains_key(part.drawing()));
            assert_eq!(page.list(&list).ticked(), [3]);
            page.list(&list).tick(1);
            page.list(&list).tick(0);
            assert_eq!(drawings_of(&window.theme()).len(), 0);
        }
        let left: Vec<_> = style_of(&window.theme()).keys().cloned().collect();
        assert_eq!(left, ["tiles"], "tiles stay cards, and no corner is left behind");
    }

    #[test]
    fn a_frame_can_be_for_the_dark_alone() {
        let (window, page) = opened(plain("Mine"));
        page.fill("frame-part", "frame-selected");
        page.fill("by-hand-mode", "dark");
        page.list("frame-ways frame-selected-dark").tick(1);
        assert_eq!(window.at("/style/dark/marks"), json!("frame"));
        assert_eq!(window.at("/style/marks"), json!(null));
        assert_eq!(
            page.blocks()
                .iter()
                .filter(|block| block["surface"]["of"] == "frame-selected-dark")
                .count(),
            1
        );
        page.press("Take it away");
        assert!(is_same(&window.theme(), &plain("Mine")));
        assert!(!page.can("Take it away"));
    }
}
