//! A drawing that the studio has made: its sliders, and others of the same kind.

use super::background::calm::Calm;
use super::background::made::{Easel, Made};
use super::background::small::bare;
use super::studio::{Side, Studio};
use super::work::How;
use crate::does;
use crate::making::chance::new_seed;
use crate::making::drawn::maker::Use;
use crate::sdk::fault::Done;
use crate::sdk::looks::{self, Shows};
use crate::sdk::page::{Block, Pick, ui};
use crate::sdk::picture::Seen as Picture;
use crate::sdk::talk::Going;
use crate::sdk::words::say;
use crate::t;
use std::cell::RefCell;
use std::rc::Rc;

/// How many others there are at once.
const MANY: usize = 6;

/// Another drawing of the same kind.
#[derive(Clone)]
struct Other {
    seed: f64,
    picture: Picture,
}

/// The page of a drawing.
struct Drawn {
    studio: Studio,
    easel: Rc<Easel>,
    seeds: [f64; MANY],
    made: RefCell<Made>,
    others: RefCell<Vec<Other>>,
    calm: Calm,
}

/// The page of the drawing that was made as `first` says, and that is on.
#[must_use]
pub fn drawn(studio: &Studio, easel: &Rc<Easel>, first: Made) -> Rc<dyn Side> {
    Rc::new(Drawn {
        studio: studio.clone(),
        easel: Rc::clone(easel),
        seeds: [(); MANY].map(|()| new_seed()),
        made: RefCell::new(first),
        others: RefCell::default(),
        calm: Calm::new(studio.given()),
    })
}

impl Drawn {
    fn made(&self) -> Made {
        self.made.borrow().clone()
    }

    /// Has the others be drawn as the sliders say now.
    async fn draws(self: Rc<Self>) -> Done {
        let (work, made) = (self.studio.work(), self.made());
        let (theme, is_dark) = (work.theme(), work.is_dark());
        let others = self.seeds.map(|seed| {
            let other = Made { seed, ..made.clone() };
            let look = bare(&self.easel.put(&theme, &other), made.what);
            Other {
                seed,
                picture: looks::picture(&look, is_dark, Shows::Cover),
            }
        });
        *self.others.borrow_mut() = others.to_vec();
        self.easel.learns(work, made.what).await
    }

    async fn draws_calmly(self: Rc<Self>) -> Done {
        let draws = Rc::clone(&self).draws();
        self.calm.does(draws).await
    }

    async fn puts(&self, next: Made, how: How) -> Done {
        *self.made.borrow_mut() = next.clone();
        let make = |theme: &_| self.easel.put(theme, &next);
        self.studio.work().change(say(next.maker.label), make, how).await
    }

    async fn another(self: Rc<Self>, seed: f64) -> Done {
        let next = Made { seed, ..self.made() };
        let what = next.what;
        self.puts(next, How::default()).await?;
        self.easel.learns(self.studio.work(), what).await
    }

    async fn tunes(self: Rc<Self>, id: &'static str, value: f64) -> Done {
        let mut next = self.made();
        next.values.set(id, value);
        let how = How::joins(format!("drawing {}", next.maker.id));
        self.puts(next, how).await?;
        self.draws_calmly().await
    }
}

impl Side for Drawn {
    fn opens(self: Rc<Self>) -> Going<Done> {
        // After "Undo" there can be a drawing of another maker, and the page is called after this one.
        let (work, made) = (self.studio.work(), self.made());
        let on = self.easel.found(&work.theme(), made.what, work.is_dark());
        if let Some(on) = on.filter(|on| on.is_by(made.maker)) {
            *self.made.borrow_mut() = on;
        }
        Box::pin(self.draws_calmly())
    }

    #[expect(clippy::float_cmp, reason = "a seed is that one or another")]
    fn blocks(self: Rc<Self>) -> Vec<Block> {
        let (me, made) = (&self, self.made());
        let sliders = made.maker.sliders.iter().map(|slider| {
            let id = slider.id;
            ui::slider(say(slider.label), made.values.get(id).copied().unwrap_or(slider.usual))
                .id(id)
                .min(slider.least)
                .max(slider.most)
                .step(slider.step)
                .on_number(does!([me] |value: f64| { me.tunes(id, value).await }))
                .into()
        });
        let sliders: Vec<Block> = sliders.collect();
        let strength = || looks::rows(&[format!("{}-strength", made.what.name())]);
        vec![
            ui::button(t!("Another one"), does!([me] || { me.another(new_seed()).await }))
                .icon("dices")
                .main()
                .into(),
            sliders.into(),
            (made.what != Use::Head).then(strength).into(),
            ui::tiles(self.others.borrow().clone())
                .id("others")
                .size("medium")
                .pick(Pick::One)
                .picked(|one| one.seed == made.seed)
                .picture(|one| one.picture.clone())
                .on_change(does!([me] |ticked: Vec<Other>| {
                    match ticked.first() {
                        Some(other) => me.another(other.seed).await,
                        None => Ok(()),
                    }
                }))
                .into(),
        ]
    }
}

#[cfg(test)]
mod tests {
    use crate::making::theme::{Theme, is_same, with_style};
    use crate::pages::begun::begun;
    use crate::pages::studio::Tab;
    use crate::sdk::test::{Look, Page, Window};
    use serde_json::{Value as Json, json};

    /// The page of a drawing for the window, and the look before it.
    fn opened() -> (Window, Page, Theme) {
        let (window, page) = begun(Look::default(), Some(Tab::Background));
        let before = window.theme();
        page.list_of("makers-scene").tick(0);
        (window, page, before)
    }

    /// What the window has of the drawing.
    fn drawing(window: &Window) -> Json {
        window.at("/style/drawings/scene")
    }

    #[test]
    fn the_drawing_follows_its_sliders_and_a_drag_is_one_step() {
        let (window, page, _) = opened();
        let first = drawing(&window);
        let (id, value) = page.first_number();
        for step in [1.0, 2.0, 3.0] {
            page.fill(&id, value - step);
            window.pass(300.0);
        }
        assert_ne!(drawing(&window), first);
        page.press("Undo");
        assert_eq!(drawing(&window), first);
        assert_eq!(page.first_number(), (id, value));
    }

    #[test]
    fn its_page_is_still_called_after_it_once_the_drawing_before_it_is_back() {
        let (_window, page, _) = opened();
        page.press("Back");
        page.list_of("makers-scene").tick(1);
        let title = page.title();
        page.press("Undo");
        assert_eq!(page.title(), title);
    }

    #[test]
    fn another_drawing_keeps_what_the_sliders_say_and_one_of_the_others_can_be_had() {
        let (window, page, _) = opened();
        let (id, value) = page.first_number();
        page.fill(&id, value - 1.0);
        let first = drawing(&window);
        page.press("Another one");
        let second = drawing(&window);
        assert_ne!(second, first);
        assert_eq!(page.first_number(), (id, value - 1.0));
        assert_eq!(page.list("others").tiles().len(), 6);
        page.list("others").tick(3);
        assert_ne!(drawing(&window), second);
        assert_eq!(page.list("others").ticked(), [3]);
    }

    #[test]
    fn what_is_changed_elsewhere_stays_when_a_slider_is_moved_after_it() {
        let (window, page, before) = opened();
        window.wear(&with_style(&window.theme(), [("corners", Some(json!("round")))]), None);
        let (id, value) = page.first_number();
        page.fill(&id, value - 1.0);
        assert_eq!(window.at("/style/corners"), "round");
        assert!(!is_same(&window.theme(), &before));
    }
}
