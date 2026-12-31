//! Colors of the look that go over into others: ready ones, and Glint's own tool to make one with.

use super::background::near::{HIGH, WIDE, as_svg, look_at, word};
use super::studio::{Side, Studio};
use super::work::How;
use crate::does;
use crate::making::blends::{BLENDS, Blend, PAINTS, Paint, known, whole_of};
use crate::making::check::ink_on;
use crate::making::poster::look::{painted, rect};
use crate::making::theme::{Seen, Theme};
use crate::sdk::looks;
use crate::sdk::now::app;
use crate::sdk::page::{Block, Pick, ui};
use crate::sdk::picture::Picture;
use crate::sdk::words::say;
use crate::t;
use std::cell::Cell;
use std::rc::Rc;

/// The page.
struct Blends {
    studio: Studio,
    paint: Cell<Paint>,
}

/// The page of the colors that go over into others.
#[must_use]
pub fn of_blends(studio: &Studio) -> Rc<dyn Side> {
    let [first, ..] = PAINTS;
    Rc::new(Blends {
        studio: studio.clone(),
        paint: Cell::new(first),
    })
}

/// What the page is called.
#[must_use]
pub fn title() -> String {
    // For translators: a page where a color of the window goes over into other colors.
    t!("Gradients")
}

/// What `paint` is in `theme`, on a plate: with some words on it, if there are any on it in the window.
fn plate(theme: &Theme, seen: &Seen, is_dark: bool, paint: Paint) -> String {
    let look = look_at(theme, seen);
    let fill = whole_of(theme, seen, is_dark, paint).text();
    let ground = rect(0.0, 0.0, WIDE, HIGH, 0.0, &painted(&look, &fill, 1.0));
    let words = if paint.is_vivid {
        String::new()
    } else {
        let ink = look.color(ink_on(seen, &fill));
        let lines = [(38.0, 92.0, 0.92), (60.0, 148.0, 0.6), (80.0, 118.0, 0.6)];
        lines.map(|(y, wide, much)| word(24.0, y, wide, ink, much)).concat()
    };
    let drawn = [ground, words].concat();
    // Glint turns colors round with the window, where one reads from the right.
    let drawn = if app().is_right_to_left {
        format!(r#"<g transform="translate({WIDE} 0) scale(-1 1)">{drawn}</g>"#)
    } else {
        drawn
    };
    as_svg(&look, &drawn)
}

impl Blends {
    /// The choice of the color.
    fn paints(self: &Rc<Self>) -> Block {
        let me = self;
        let all = PAINTS.map(|paint| (paint.of.to_owned(), say(paint.label)));
        ui::choice(t!("Which color"), self.paint.get().of, all.to_vec())
            .id("blend-of")
            .on_text(does!([me] |of: String| {
                if let Some(paint) = PAINTS.into_iter().find(|paint| paint.of == of) {
                    me.paint.set(paint);
                }
                Ok(())
            }))
            .into()
    }

    /// Those that are ready.
    fn ready(self: &Rc<Self>) -> Block {
        let (me, paint, work) = (self, self.paint.get(), self.studio.work());
        let (theme, seen, is_dark, sides) = (work.theme(), work.seen(), work.is_dark(), work.sides());
        let on = known(&theme, &sides, is_dark, paint).blend;
        ui::tiles(BLENDS.iter().collect::<Vec<&'static Blend>>())
            .id(format!("blend-ways {}", paint.of))
            .size("medium")
            .more("ratio", WIDE / HIGH)
            .pick(Pick::One)
            .picked(|blend| on == Some(*blend))
            .title(|blend| say(blend.label))
            .picture(|blend| {
                let made = blend.on(&theme, &sides, paint);
                Picture::of_bytes(plate(&made, &seen, is_dark, paint).into_bytes()).into()
            })
            .on_change(does!([me] |ticked: Vec<&'static Blend>| {
                let Some(blend) = ticked.first().copied() else { return Ok(()) };
                let (paint, work) = (me.paint.get(), me.studio.work());
                let sides = work.sides();
                work.change(say(blend.label), |theme| blend.on(theme, &sides, paint), How::default()).await
            }))
            .into()
    }
}

impl Side for Blends {
    fn blocks(self: Rc<Self>) -> Vec<Block> {
        vec![
            self.paints(),
            self.ready(),
            // For translators: a title over the tools that a gradient is made with by hand.
            ui::text(format!("### {}", t!("Make one yourself"))),
            looks::fill(self.paint.get().of),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::making::theme::plain;
    use crate::pages::begun::begun;
    use crate::pages::studio::Tab;
    use crate::sdk::test::{Look, Page, Window};
    use glint_model::style::Fill;

    fn opened() -> (Window, Page) {
        let (window, page) = begun(Look::of(plain("Mine")), Some(Tab::Colors));
        page.press("Gradients");
        (window, page)
    }

    #[test]
    fn a_color_goes_over_into_others_on_both_sides_and_is_one_again() {
        let (window, page) = opened();
        assert_eq!(page.list("blend-ways window").ticked(), [0]);
        page.list("blend-ways window").tick(6);
        for side in ["light", "dark"] {
            let fill = window.at(&format!("/style/{side}/window"));
            let fill = Fill::parse(fill.as_str().expect("a color")).expect("one that Glint reads");
            assert!(!fill.is_plain(), "{side}");
        }
        assert_eq!(page.list("blend-ways window").ticked(), [6]);
        page.list("blend-ways window").tick(0);
        let fill = window.at("/style/light/window");
        assert!(Fill::parse(fill.as_str().unwrap()).unwrap().is_plain());
        page.press("Undo");
        assert_eq!(page.list("blend-ways window").ticked(), [6]);
    }

    #[test]
    fn each_color_has_a_tool_of_its_own() {
        let (_window, page) = opened();
        for paint in PAINTS {
            page.fill("blend-of", paint.of);
            let blocks = page.blocks();
            let tool = blocks
                .iter()
                .find(|block| block["surface"].is_object())
                .expect("it is there");
            assert_eq!(tool["surface"]["of"], paint.of);
            assert_eq!(
                page.list(&format!("blend-ways {}", paint.of)).titles().len(),
                BLENDS.len()
            );
        }
    }
}
