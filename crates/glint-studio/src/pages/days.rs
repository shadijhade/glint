//! A look that has other colors in the morning than at night: days that are ready, the sky of a whole day, and Glint's own
//! tool for its times.

use super::hour::hour;
use super::studio::{Side, Studio};
use super::work::How;
use crate::does;
use crate::making::days::{DAYS, Ready, SHAPE, day_drawn};
use crate::sdk::looks;
use crate::sdk::now::app;
use crate::sdk::page::{Block, Pick, ui};
use crate::sdk::picture::Picture;
use crate::sdk::words::say;
use crate::t;
use std::rc::Rc;

/// The page of the times of day.
struct Days(Studio);

/// The page of the times of day.
#[must_use]
pub fn days(studio: &Studio) -> Rc<dyn Side> {
    Rc::new(Days(studio.clone()))
}

impl Side for Days {
    fn blocks(self: Rc<Self>) -> Vec<Block> {
        let (me, work) = (&self, self.0.work());
        let (theme, seen, is_dark, sides) = (work.theme(), work.seen(), work.is_dark(), work.sides());
        let is_from_right = app().is_right_to_left;
        let ready = ui::tiles(DAYS.iter().collect::<Vec<&'static Ready>>())
            .id("day-ways")
            .size("medium")
            .more("ratio", SHAPE)
            .pick(Pick::One)
            .picked(|day| day.is_on(&theme, &sides))
            .title(|day| say(day.label))
            .picture(|day| {
                let made = day.on(&theme, &sides);
                Picture::of_bytes(day_drawn(&made, is_dark, &seen, is_from_right).into_bytes()).into()
            })
            .on_change(does!([work] |picked: Vec<&'static Ready>| {
                let Some(day) = picked.first().copied() else { return Ok(()) };
                let sides = work.sides();
                work.change(say(day.label), |theme| day.on(theme, &sides), How::default()).await
            }));
        // For translators: a button to a page where the window becomes the sky of an hour, or of a whole day.
        let sky = t!("The sky of an hour…");
        let goes = does!([me] || { me.0.over(t!("An hour of the day"), hour(&me.0)).await });
        vec![
            ready.into(),
            ui::button(sky, goes).icon("sunset").into(),
            ui::text(format!("### {}", t!("Its times of day"))),
            looks::day(),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::making::theme::plain;
    use crate::making::times::times_of;
    use crate::pages::begun::begun;
    use crate::pages::studio::Tab;
    use crate::sdk::test::Look;
    use serde_json::json;

    #[test]
    fn a_look_goes_with_the_day_with_a_press_and_is_the_same_all_day_with_another() {
        let (window, page) = begun(Look::of(plain("Mine")), Some(Tab::Living));
        page.tab("Time of day");
        assert_eq!(page.list("day-ways").ticked(), [0]);
        for day in 1..DAYS.len() {
            page.list("day-ways").tick(day);
            assert!(times_of(&window.theme()).len() >= 4, "{day}");
            assert_eq!(page.list("day-ways").ticked(), [day]);
        }
        page.list("day-ways").tick(0);
        assert_eq!(window.at("/style/cycle"), json!(null));
    }

    #[test]
    fn the_sky_of_a_whole_day_is_found_here_too() {
        let (window, page) = begun(Look::default(), Some(Tab::Living));
        page.tab("Time of day");
        page.press("The sky of an hour…");
        page.press("All day long");
        let theme = window.theme();
        assert_eq!(times_of(&theme).len(), 6);
        assert_eq!(theme.get("mode"), None);
        assert!(page.says("The window goes with the day now, by the clock of this PC."));
        page.move_to(0, 0.5, 0.5);
        assert_eq!(times_of(&window.theme()), [0; 0]);
        page.press("Undo");
        assert_eq!(times_of(&window.theme()).len(), 6);
    }
}
