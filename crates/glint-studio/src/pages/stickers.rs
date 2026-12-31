//! The tab "Stickers": a pad for signs of one's own, what they can be for in the look, and Glint's own stickers.

use super::pad::brought::{pick_drawing, takes_drawings};
use super::pad::desk::{Desk, creature};
use super::pad::inks::ink_colors;
use super::pad::pictures::seen_alone;
use super::pad::several::Several;
use super::pad::uses::{
    Drawing, Sign, drawings_for_pad, icon_in, icons, is_from, is_pattern, is_sign, new_drawing, stuck, with_icon,
    with_pattern, with_sign,
};
use super::pad::{pad_settings, pad_to_draw};
use super::studio::{Side, Studio};
use crate::does;
use crate::making::pixels::begins::{BEGINS, Begin};
use crate::sdk::fault::Done;
use crate::sdk::looks;
use crate::sdk::page::{Block, Pick, ui};
use crate::sdk::picture::Seen as Picture;
use crate::sdk::talk::Going;
use crate::sdk::words::say;
use crate::t;
use std::cell::RefCell;
use std::rc::Rc;

/// A sign to begin with, as it looks in the colors that there are.
#[derive(Clone)]
struct Begun {
    begin: &'static Begin,
    picture: Picture,
}

/// The tab.
struct Stickers {
    studio: Studio,
    several: Rc<Several>,
    desk: RefCell<Option<Rc<Desk>>>,
    begins: RefCell<Vec<Begun>>,
    /// What stands below the pad.
    below: RefCell<Vec<Block>>,
}

/// The tab "Stickers".
#[must_use]
pub fn stickers(studio: &Studio) -> Rc<dyn Side> {
    Rc::new(Stickers {
        studio: studio.clone(),
        several: Several::new(studio),
        desk: RefCell::default(),
        begins: RefCell::default(),
        below: RefCell::default(),
    })
}

/// What a drawing can be for all over the window.
#[derive(Clone, Copy)]
enum For {
    Sign(Sign),
    Pattern,
}

/// A button that puts the drawing there, and takes it away again with the next press.
fn use_of(studio: &Studio, desk: &Rc<Desk>, label: String, icon: &str, what: For) -> Block {
    let theme = studio.work().theme();
    let is_there = {
        let board = desk.board();
        let name = &board.drawing().name;
        match what {
            For::Sign(sign) => is_sign(&theme, sign, name),
            For::Pattern => is_pattern(&theme, name),
        }
    };
    let press = does!(
        [desk, label] || {
            let drawing = desk.board().drawing().clone();
            let make = |theme: &_| {
                Ok(match what {
                    For::Sign(sign) => with_sign(theme, sign, &drawing, !is_there),
                    For::Pattern => with_pattern(theme, &drawing, !is_there),
                })
            };
            desk.dresses(label, make).await
        }
    );
    ui::button(label, press)
        .icon(if is_there { "check" } else { icon })
        .into()
}

impl Stickers {
    /// What the drawing can be for besides a sticker. A press puts it there, and the next one takes it away again.
    fn uses(&self, desk: &Rc<Desk>) -> Vec<Block> {
        let (studio, theme) = (&self.studio, self.studio.work().theme());
        let icon = icon_in(&theme, &desk.board().drawing().name).unwrap_or_default();
        let none = (String::new(), t!("Nothing"));
        let choices = icons().map(|icon| (icon.name.to_owned(), say(icon.label)));
        let puts = does!([desk] |icon: String| {
            let drawing = desk.board().drawing().clone();
            let icon = Some(icon.as_str()).filter(|icon| !icon.is_empty());
            let make = |theme: &_| Ok(with_icon(theme, &drawing, icon));
            desk.dresses(t!("Icon"), make).await
        });
        vec![
            ui::text(format!("### {}", t!("Use it for more"))),
            use_of(studio, desk, t!("On all folders"), "folder", For::Sign(Sign::Folders)),
            use_of(
                studio,
                desk,
                t!("In the title bar"),
                "panel-top",
                For::Sign(Sign::Emblem),
            ),
            use_of(studio, desk, t!("As a pattern"), "grid-3x3", For::Pattern),
            ui::choice(
                t!("As the icon of"),
                icon,
                std::iter::once(none).chain(choices).collect(),
            )
            .on_text(puts)
            .into(),
        ]
    }

    /// The drawings of the look, with the one on the pad ticked. Another one that is pressed is on it again.
    fn others(&self, desk: &Rc<Desk>) -> Vec<Block> {
        let (colors, all) = (
            ink_colors(self.studio.work()),
            drawings_for_pad(&self.studio.work().theme()),
        );
        if all.is_empty() {
            return Vec::new();
        }
        let name = desk.board().drawing().name.clone();
        vec![
            ui::text(format!("### {}", t!("Drawn for this look"))),
            ui::tiles(all)
                .id("drawn")
                .size("small")
                .pick(Pick::One)
                // Glint would keep the tick where it was, on another drawing, which the next press then puts on the pad.
                .picked(|one| one.name == name)
                .title(|_| t!("Go on with this one"))
                .picture(|one| seen_alone(&one.pad, &colors))
                .on_change(does!([desk] |ticked: Vec<Drawing>| {
                    let is_other = |one: &Drawing| one.name != desk.board().drawing().name;
                    match ticked.into_iter().next().filter(is_other) {
                        Some(one) => desk.begins(one).await,
                        None => Ok(()),
                    }
                }))
                .into(),
        ]
    }

    /// The signs that are ready.
    fn ready(&self, desk: &Rc<Desk>) -> Vec<Block> {
        let is_begun = |one: &Begun| is_from(desk.board().drawing(), one.begin.id);
        let begun = self.begins.borrow().iter().find(|one| is_begun(one)).cloned();
        vec![
            ui::text(format!("### {}", t!("Something to begin with"))),
            ui::tiles(self.begins.borrow().clone())
                .id("begins")
                .size("small")
                .pick(Pick::One)
                .picked(is_begun)
                .title(|one| say(one.begin.label))
                .picture(|one| one.picture.clone())
                // The one that is there already is taken anew.
                .on_change(does!([desk, begun] |ticked: Vec<Begun>| {
                    match ticked.into_iter().next().or(begun) {
                        Some(Begun { begin, .. }) => desk.begins(new_drawing(begin.id, begin.pad.clone())).await,
                        None => Ok(()),
                    }
                }))
                .into(),
        ]
    }

    async fn opened(self: Rc<Self>) -> Done {
        let work = self.studio.work();
        if self.desk.borrow().is_none() {
            let desk = Desk::begin(work).await?;
            self.desk.borrow_mut().get_or_insert(desk);
        }
        if let Some(desk) = self.desk.borrow().as_ref() {
            desk.catch_up();
        }
        let colors = ink_colors(work);
        let begins = BEGINS.iter().map(|begin| Begun {
            begin,
            picture: seen_alone(&begin.pad, &colors),
        });
        *self.begins.borrow_mut() = begins.collect();
        Ok(())
    }
}

impl Side for Stickers {
    fn opens(self: Rc<Self>) -> Going<Done> {
        Box::pin(self.opened())
    }

    fn blocks(self: Rc<Self>) -> Vec<Block> {
        let Some(desk) = self.desk.borrow().clone() else {
            return Vec::new();
        };
        let work = self.studio.work();
        // It stays as it is while a line goes on, so that nothing holds up the hand.
        if !desk.is_drawing() {
            *self.below.borrow_mut() = vec![
                self.uses(&desk).into(),
                self.ready(&desk).into(),
                self.several.blocks(&desk).into(),
                self.others(&desk).into(),
            ];
        }
        let another = does!([desk, work] || { desk.begins(creature(&work)).await });
        let sticks = does!(
            [desk] || {
                let drawing = desk.board().drawing().clone();
                desk.dresses(t!("Sticker"), |theme| stuck(theme, &drawing)).await
            }
        );
        vec![
            pad_to_draw(work, &desk).into(),
            ui::button(t!("Another creature"), another).icon("dices").into(),
            ui::button(
                t!("A picture…"),
                does!([desk, work] || { pick_drawing(&work, &desk).await }),
            )
            .icon("image")
            .small()
            .into(),
            ui::button(t!("Stick it on"), sticks).icon("sticker").main().into(),
            pad_settings(&desk).into(),
            self.below.borrow().clone().into(),
            looks::section("stickers"),
            takes_drawings(work, &desk).into(),
        ]
    }
}

#[cfg(test)]
mod tests {
    use crate::making::theme::{Theme, drawings_of, is_same, plain, style_of, with_style};
    use crate::pages::begun::begun;
    use crate::pages::pad::arranged::WAYS;
    use crate::pages::studio::Tab;
    use crate::sdk::test::{File, Look, Window};
    use glint_model::num::saturating_usize;
    use serde_json::{Map, Value as Json, json};

    const LINE: [(f64, f64); 2] = [(0.01, 0.01), (0.94, 0.99)];

    /// What the look has under the name that its sticker with this number shows.
    fn stuck_on(window: &Window, number: usize) -> String {
        let draw = window.at(&format!("/style/stickers/{number}/draw"));
        let name = draw.as_str().unwrap().strip_prefix("own:").unwrap().to_owned();
        window
            .at(&format!("/style/drawings/{name}"))
            .as_str()
            .unwrap()
            .to_owned()
    }

    fn count(window: &Window) -> usize {
        window.at("/style/stickers").as_array().map_or(0, Vec::len)
    }

    /// The number of the first way that puts stickers there.
    fn way_on(ground: &str) -> usize {
        WAYS.iter().position(|way| way.on == ground).unwrap()
    }

    #[test]
    fn a_drawing_that_is_stuck_on_follows_the_pad_until_another_one_is_begun() {
        let (window, page) = begun(Look::default(), Some(Tab::Stickers));
        page.press("Stick it on");
        let (before, pictures) = (stuck_on(&window, 0), page.pictures());
        page.draw(&LINE);
        let drawn = stuck_on(&window, 0);
        assert_ne!(drawn, before);
        page.press("Undo");
        assert_eq!(stuck_on(&window, 0), before);
        assert_eq!(page.pictures(), pictures, "the pad has gone back with the look");
        page.press("Redo");
        page.press("Another creature");
        page.draw(&LINE);
        assert_eq!(stuck_on(&window, 0), drawn);
        page.list("drawn").tick(0);
        page.draw(&LINE.map(|(across, down)| (across, 1.0 - down)));
        assert_ne!(stuck_on(&window, 0), drawn, "it is on the pad again");
    }

    #[test]
    fn it_follows_in_the_form_that_glint_gives_it_too_and_an_option_that_was_changed_there_stays() {
        let (window, page) = begun(Look::default(), Some(Tab::Stickers));
        page.press("Stick it on");
        let theme = window.theme();
        let rewritten = drawings_of(&theme).iter().map(|(name, svg)| {
            let svg = svg.as_str().unwrap().replace('\'', "\"");
            (name.clone(), json!(svg))
        });
        let changed = [
            ("drawings", Some(Json::Object(rewritten.collect::<Map<_, _>>()))),
            ("pattern", Some(json!("waves"))),
        ];
        window.wear(&with_style(&theme, changed), None);
        let before = stuck_on(&window, 0);
        page.draw(&LINE);
        assert_ne!(stuck_on(&window, 0), before);
        assert_eq!(window.at("/style/pattern"), "waves");
    }

    #[test]
    fn each_use_puts_the_drawing_there_and_takes_it_away_again() {
        let (window, page) = begun(Look::default(), Some(Tab::Stickers));
        let seen = || style_of(&window.theme()).clone();
        let before = seen();
        for (label, option) in [
            ("On all folders", "folderSign"),
            ("In the title bar", "emblem"),
            ("As a pattern", "pattern"),
        ] {
            page.press(label);
            assert!(seen().contains_key(option), "{label}");
            page.press(label);
            assert_eq!(seen(), before, "{label}");
        }
        page.fill("As the icon of", "file-image");
        let icon = window.at("/style/drawings/file-image");
        page.draw(&LINE);
        assert_ne!(
            window.at("/style/drawings/file-image"),
            icon,
            "it follows the pad as well"
        );
        page.fill("As the icon of", "");
        assert_eq!(seen(), before);
    }

    #[test]
    fn several_are_put_on_with_one_press_and_taken_away_with_the_next() {
        let own = [("stickers", Some(json!([{ "draw": "heart", "on": "head" }])))];
        let (window, page) = begun(Look::of(with_style(&plain(""), own)), Some(Tab::Stickers));
        for signs in ["Pictures that go together", "Your drawing"] {
            page.tab(signs);
            for way in 0..3 {
                page.list("ways").tick(way);
                assert!(count(&window) > 3, "beside the one in the head, which stays");
                assert_eq!(page.list("ways").ticked(), [way]);
            }
            page.list("ways").untick(2);
            assert_eq!(count(&window), 1);
        }
    }

    #[test]
    fn nothing_is_written_over_the_one_in_the_sidebar() {
        let (window, page) = begun(Look::default(), Some(Tab::Stickers));
        page.list("ways").tick(way_on("sidebar"));
        let sticker = window.at("/style/stickers/0");
        assert_eq!(
            json!([sticker["on"], sticker["at"], sticker["keepsClear"]]),
            json!(["sidebar", "bottom", true])
        );
    }

    #[test]
    fn a_small_head_becomes_a_usual_one_for_the_stickers_in_it() {
        let small = with_style(&plain(""), [("head", Some(json!("small")))]);
        let (window, page) = begun(Look::of(small), Some(Tab::Stickers));
        page.list("ways").tick(way_on("head"));
        assert_eq!(window.at("/style/head"), Json::Null);
        assert!(count(&window) > 0);
    }

    #[test]
    fn the_person_hears_of_it_when_no_more_stickers_or_drawings_have_room() {
        let look = |key: &str, value: Json| -> Theme { with_style(&plain(""), [(key, Some(value))]) };
        let many = json!(vec![json!({ "draw": "heart", "on": "panel" }); 62]);
        let (window, page) = begun(Look::of(look("stickers", many)), Some(Tab::Stickers));
        page.list("ways").tick(way_on("files"));
        assert_eq!(count(&window), 64);
        assert_eq!(page.notices(), ["There is room for 64 stickers"]);
        let drawings = (0..192).map(|at| (format!("drawing-{at}"), json!("<svg/>")));
        let theme = look("drawings", Json::Object(drawings.collect()));
        let (window, page) = begun(Look::of(theme.clone()), Some(Tab::Stickers));
        page.press("Stick it on");
        assert!(is_same(&window.theme(), &theme));
        assert_eq!(page.notices(), ["There is no room for more drawings"]);
    }

    #[test]
    fn a_picture_is_on_the_pad_in_cells_and_a_drawing_is_stuck_on_as_it_is() {
        let (cat, fox) = (r"C:\Pictures\cat.png", r"C:\Pictures\Fox.svg");
        let (window, page) = begun(Look::default(), Some(Tab::Stickers));
        {
            let mut files = window.around.files.borrow_mut();
            let white = |wide: u32, high: u32| vec![255; saturating_usize(f64::from(wide * high * 4))];
            files.add(cat, File::picture(64, 32, white));
            let svg = r##"<svg viewBox="0 0 10 10"><circle cx="5" cy="5" r="4" fill="#d9480f"/></svg>"##;
            files.add(fox, svg);
        }
        page.drop(&[cat]);
        page.press("Stick it on");
        assert!(stuck_on(&window, 0).contains("#ffffff"));
        page.drop(&[fox]);
        assert_eq!(count(&window), 2);
        assert!(stuck_on(&window, 1).contains("circle"));
    }
}
