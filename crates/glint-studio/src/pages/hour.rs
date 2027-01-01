//! The window becomes the sky of an hour, while the person drags the sun through a day and the moon through its night.

use super::added::added;
use super::of_theme::{Choice, windows_for};
use super::studio::{Side, Studio};
use super::work::{How, Known, name_of as title_of};
use crate::making::chance::{dice_of, new_seed};
use crate::making::hour::{Moment, Sky, day_in, name_of, sky_at, theme_at};
use crate::making::js;
use crate::making::math;
use crate::making::theme::{Theme, is_same, side_of, style_of};
use crate::making::times::times_of;
use crate::sdk::fault::{Done, Stop};
use crate::sdk::now::{self, app};
use crate::sdk::page::{Block, Handle, ui};
use crate::sdk::picture::Picture;
use crate::sdk::run;
use crate::sdk::talk::Going;
use crate::sdk::words::say;
use crate::{does, english, t};
use glint_model::format::{format_minute_of_day, in_order};
use glint_model::i18n;
use glint_model::num::{nearest_f64, saturating_usize};
use serde_json::{Map, Value as Json};
use std::cell::{Cell, RefCell};
use std::f64::consts::PI;
use std::rc::Rc;

/// How large the day is drawn, and how far down in it the horizon is.
const WIDE: f64 = 640.0;
const HIGH: f64 = 400.0;
const HORIZON: f64 = 290.0;

/// In how many pieces its sky is drawn, from midnight to midnight.
const PIECES: usize = 160;

/// How high the sun is at noon on the longest day, as a part of the sky.
const HIGHEST: f64 = 0.88;

/// The hours that show a place best by day and by night.
const NOON: f64 = 13.0;
const NIGHT: f64 = 23.5;

/// How many milliseconds a day takes that goes by, and how many there are from one of its moments to the next.
const LASTS: f64 = 24_000.0;
const STEP: f64 = 30.0;

/// The months, as the slider is called.
const MONTHS: [&str; 12] = [
    english!("January"),
    english!("February"),
    english!("March"),
    english!("April"),
    english!("May"),
    english!("June"),
    english!("July"),
    english!("August"),
    english!("September"),
    english!("October"),
    english!("November"),
    english!("December"),
];

/// A day in the middle of a month, and when the sun rises and sets on it.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Day {
    month: usize,
    rises: f64,
    sets: f64,
}

/// When it gets light or dark in a month, which it does once between two hours.
fn turns_in(month: usize, from: f64, to: f64) -> f64 {
    let is_dark = |hour: f64| sky_at(Moment { hour, month }).is_dark;
    let first = is_dark(from);
    let (mut before, mut after) = (from, to);
    while after - before > 0.02 {
        let middle = f64::midpoint(before, after);
        if is_dark(middle) == first {
            before = middle;
        } else {
            after = middle;
        }
    }
    after
}

impl Day {
    fn of(month: usize) -> Self {
        Self {
            month,
            rises: turns_in(month, 0.0, NOON),
            sets: turns_in(month, NOON, 24.0),
        }
    }

    /// How high the sun is, or the moon while it is dark, as a part of the sky over the horizon.
    fn height_at(&self, hour: f64) -> f64 {
        let Self { rises, sets, .. } = *self;
        let is_up = hour >= rises && hour <= sets;
        let long = if is_up { sets - rises } else { 24.0 - (sets - rises) };
        let since = if is_up {
            hour - rises
        } else {
            (hour - sets + 24.0) % 24.0
        };
        math::sin((PI * since) / long) * HIGHEST * (long / 16.0).sqrt()
    }

    /// How far down the sun or the moon is in the picture then.
    fn down_at(&self, hour: f64) -> f64 {
        (HORIZON * (1.0 - self.height_at(hour))) / HIGH
    }

    /// The moments of it that one would call somebody to the window for.
    fn best(&self) -> [Moment; 6] {
        let Self { month, rises, sets } = *self;
        [
            rises + 0.4,
            f64::midpoint(rises, sets) + 0.6,
            sets - 0.7,
            sets + 0.3,
            sets + 1.1,
            NIGHT,
        ]
        .map(|hour| Moment { hour, month })
    }

    /// The times that the light of it is told by, if one looks only at these and goes from one to the next: the end of the
    /// night, the sunrise, the day from its morning to its afternoon, the sunset, and the night again.
    fn through(&self) -> [f64; 6] {
        let Self { rises, sets, .. } = *self;
        [
            rises - 0.9,
            rises + 0.4,
            rises + 2.5,
            sets - 1.5,
            sets + 0.3,
            sets + 1.6,
        ]
    }

    /// The sky of the whole day over some hills, with its stars and the way of the sun and the moon.
    fn drawn(&self) -> String {
        let Self { month, rises, sets } = *self;
        let wide = WIDE / nearest_f64(PIECES);
        let n = js::text;
        let skies = (0..PIECES).map(|nth| {
            let hour = ((nearest_f64(nth) + 0.5) * 24.0) / nearest_f64(PIECES);
            let Sky { from, to, .. } = sky_at(Moment { hour, month });
            // Each goes on a little under the next one, so that no line is seen between them.
            let (at, on, back) = (n(nearest_f64(nth) * wide), n(wide + 2.0), n(-wide - 2.0));
            format!(
                "<linearGradient id=\"s{nth}\" x2=\"0\" y2=\"1\"><stop stop-color=\"{from}\"/>\
                 <stop offset=\".73\" stop-color=\"{to}\"/></linearGradient>\
                 <path d=\"M{at} 0h{on}v{HIGH}h{back}z\" fill=\"url(#s{nth})\"/>"
            )
        });
        let skies: String = skies.collect();
        let mut throws = dice_of("stars");
        let stars = (0..130).map(|_| {
            let (x, y) = (throws.between(0.0, WIDE), throws.between(0.0, HORIZON * 0.85));
            let round = throws.between(0.6, 1.8);
            let hour = (x / WIDE) * 24.0;
            if hour > rises && hour < sets {
                return String::new();
            }
            let [x, y, round] = [x, y, round].map(|size| js::fixed(size, 1));
            format!("<circle cx=\"{x}\" cy=\"{y}\" r=\"{round}\"/>")
        });
        let stars: String = stars.collect();
        let way = (0..193).map(|nth| {
            let hour = nearest_f64(nth) / 8.0;
            let [x, y] = [(hour / 24.0) * WIDE, self.down_at(hour) * HIGH].map(|place| js::fixed(place, 1));
            format!("{x} {y}")
        });
        let way = way.collect::<Vec<_>>().join("L");
        let hills = [
            (
                format!("M0 {}q80-34 160-10t170-14 150 6 160-16v{HIGH}H0z", HORIZON + 4.0),
                0.3,
            ),
            (
                format!("M0 {}q100-34 200-6t210-10 230-6v{HIGH}H0z", HORIZON + 46.0),
                0.42,
            ),
        ];
        let hills = hills.map(|(hill, much)| format!("<path d=\"{hill}\" fill=\"#0b1026\" opacity=\"{much}\"/>"));
        let turned = if app().is_right_to_left {
            format!("transform=\"translate({WIDE}) scale(-1 1)\"")
        } else {
            String::new()
        };
        format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{WIDE}\" height=\"{HIGH}\"><g {turned}>{skies}\
             <g fill=\"#fff\" opacity=\".8\">{stars}</g>\
             <path d=\"M{way}\" fill=\"none\" stroke=\"#fff\" stroke-opacity=\".55\" stroke-width=\"2.4\" \
             stroke-dasharray=\".1 8\" stroke-linecap=\"round\"/>{}</g></svg>",
            hills.concat()
        )
    }
}

/// How far the hour is from the left of the picture, where a day goes on as one reads.
fn across_at(hour: f64) -> f64 {
    if app().is_right_to_left {
        1.0 - hour / 24.0
    } else {
        hour / 24.0
    }
}

/// The look of a moment. Its other side is the same place by night, or at noon where it is dark.
fn look_at(moment: Moment, seed: f64) -> Theme {
    let is_night = |theme: &Theme| theme.get("mode").and_then(Json::as_str) == Some("dark");
    let mut here = theme_at(moment, seed);
    let is_dark = is_night(&here);
    let hour = if is_dark { NOON } else { NIGHT };
    let there = theme_at(Moment { hour, ..moment }, seed);
    let side_with = |theme: &Theme| -> Map<String, Json> {
        let style = style_of(theme);
        let mut side = side_of(theme, is_night(theme)).clone();
        if let Some(scene) = style.get("scene") {
            side.insert("scene".into(), scene.clone());
        }
        if let Some(weather) = style.get("weather") {
            side.insert("weather".into(), weather.clone());
        }
        side
    };
    let (own, other) = (side_with(&here), side_with(&there));
    let (light, dark) = if is_dark { (other, own) } else { (own, other) };
    let mut style = style_of(&here).clone();
    style.shift_remove("scene");
    style.shift_remove("weather");
    style.insert("light".into(), Json::Object(light));
    style.insert("dark".into(), Json::Object(dark));
    let name = say(title_of(&here));
    here.insert("name".into(), Json::from(name));
    here.insert("style".into(), Json::Object(style));
    here
}

/// A seed with another place at that moment than `seed` has, or with another look at least where a month has one place.
fn elsewhere(moment: Moment, seed: f64) -> f64 {
    let here = theme_at(moment, seed);
    let others: Vec<(f64, Theme)> = (0..30)
        .map(|_| {
            let other = new_seed();
            (other, theme_at(moment, other))
        })
        .collect();
    let scene = |theme: &Theme| style_of(theme).get("scene").cloned();
    let is_elsewhere = |(_, there): &&(f64, Theme)| scene(there) != scene(&here);
    let is_other = |(_, there): &&(f64, Theme)| !is_same(there, &here);
    let found = others
        .iter()
        .find(is_elsewhere)
        .or_else(|| others.iter().find(is_other));
    found.map_or(seed, |(other, _)| *other)
}

/// The countries where it is summer in January.
const SOUTH: [&str; 23] = [
    "AO", "AR", "AU", "BO", "BR", "BW", "CL", "LS", "MG", "MU", "MW", "MZ", "NA", "NC", "NZ", "PE", "PY", "RE", "SZ",
    "UY", "ZA", "ZM", "ZW",
];

/// The month of the north that is like this one is here, and the other way round.
fn turned(month: usize) -> usize {
    let app = app();
    let is_south = app
        .region
        .rsplit_once('-')
        .is_some_and(|(_, country)| SOUTH.contains(&country));
    if is_south { (month + 6) % 12 } else { month }
}

/// The moment that it is.
fn moment_now() -> Moment {
    let Some((month, hour, minute)) = run::local() else {
        return Moment { hour: NOON, month: 5 };
    };
    Moment {
        hour: f64::from(hour) + f64::from(minute) / 60.0,
        month: turned(month),
    }
}

/// A look with the moment that it is of.
#[derive(Clone)]
struct Best {
    moment: Moment,
    choice: Choice,
}

impl AsRef<Choice> for Best {
    fn as_ref(&self) -> &Choice {
        &self.choice
    }
}

/// The page.
struct Hour {
    studio: Studio,
    /// The moment and the place of each look that the window had from here. So "Undo" brings them back too.
    known: Known<(Moment, f64)>,
    moment: Cell<Moment>,
    seed: Cell<f64>,
    day: Cell<Day>,
    picture: RefCell<Picture>,
    best: RefCell<Vec<Best>>,
    is_new: Cell<bool>,
}

/// A day whose hours the window can have. It begins with this hour of this day.
#[must_use]
pub fn hour(studio: &Studio) -> Rc<dyn Side> {
    let moment = moment_now();
    let day = Day::of(moment.month);
    Rc::new(Hour {
        studio: studio.clone(),
        known: Known::default(),
        moment: Cell::new(moment),
        seed: Cell::new(new_seed()),
        picture: RefCell::new(Picture::of_bytes(day.drawn().into_bytes())),
        day: Cell::new(day),
        best: RefCell::default(),
        is_new: Cell::new(true),
    })
}

impl Hour {
    /// Has the window look as this moment does. With `joins` it goes on, as while the sun is dragged.
    async fn wears(&self, moment: Moment, joins: Option<&str>) -> Done {
        self.moment.set(moment);
        let (work, theme) = (self.studio.work(), look_at(moment, self.seed.get()));
        let title = title_of(&theme).to_owned();
        let how = joins.map_or_else(How::default, How::joins);
        work.change(title, |_| theme, how).await?;
        self.known.set(work, (moment, self.seed.get()));
        Ok(())
    }

    /// Has the window look as each moment of this day does while it is that.
    async fn wears_the_day(&self) -> Done {
        let (work, day) = (self.studio.work(), self.day.get());
        let mut theme = day_in(day.month, &day.through(), self.seed.get());
        let title = title_of(&theme).to_owned();
        theme.insert("name".to_owned(), Json::from(say(&title)));
        work.change(title, |_| theme, How::default()).await?;
        self.known.set(work, (self.moment.get(), self.seed.get()));
        Ok(())
    }

    /// Draws the day that the moment is in, and what there is to see on it.
    fn looks(&self) {
        let day = Day::of(self.moment.get().month);
        self.day.set(day);
        *self.picture.borrow_mut() = Picture::of_bytes(day.drawn().into_bytes());
        let best = day.best().map(|moment| {
            let theme = look_at(moment, self.seed.get());
            let is_dark = theme.get("mode").and_then(Json::as_str) == Some("dark");
            let title = title_of(&theme).to_owned();
            Best {
                moment,
                choice: Choice::new(theme, is_dark, title),
            }
        });
        *self.best.borrow_mut() = best.to_vec();
    }

    async fn goes_by(&self) -> Done {
        let signal = now::signal();
        let mut before = run::now();
        while !signal.as_ref().is_some_and(Stop::is_stopped) {
            let at = run::now();
            let moment = self.moment.get();
            let hour = (moment.hour + ((at - before) * 24.0) / LASTS) % 24.0;
            self.wears(Moment { hour, ..moment }, Some("hour")).await?;
            before = at;
            self.studio.given().renew()?;
            run::sleep(STEP).await;
        }
        Ok(())
    }

    async fn begins(&self) -> Done {
        if let Some(before) = self.known.get(self.studio.work()) {
            let (moment, seed) = *before;
            self.moment.set(moment);
            self.seed.set(seed);
        }
        if self.is_new.get() {
            self.wears(self.moment.get(), None).await?;
        }
        self.is_new.set(false);
        self.looks();
        Ok(())
    }

    fn day(self: &Rc<Self>, clock: String) -> Block {
        let (me, moment) = (self, self.moment.get());
        let handle = Handle {
            across: across_at(moment.hour),
            down: self.day.get().down_at(moment.hour),
            label: Some(clock),
            color: Some(sky_at(moment).sun),
            step: Some(1.0 / 96.0),
        };
        let drags = does!([me] |_handle: usize, across: f64, _down: f64| {
            let across = if app().is_right_to_left { 1.0 - across } else { across };
            let hour = js::smaller(23.99, 24.0 * across);
            me.wears(Moment { hour, ..me.moment.get() }, Some("hour")).await
        });
        ui::picture(self.picture.borrow().clone(), t!("The sky of a whole day"))
            .id("day")
            .handles(vec![handle], drags)
            .into()
    }

    fn month(self: &Rc<Self>) -> Block {
        let (me, month) = (self, turned(self.moment.get().month));
        let name = MONTHS.get(month).copied().unwrap_or_default();
        ui::slider(say(name), nearest_f64(month + 1))
            .id("month")
            .min(1.0)
            .max(12.0)
            .on_number(does!([me] |month: f64| {
                let month = turned(saturating_usize(month - 1.0).min(11));
                me.wears(Moment { month, ..me.moment.get() }, Some("month")).await?;
                me.looks();
                Ok(())
            }))
            .into()
    }
}

impl Side for Hour {
    fn opens(self: Rc<Self>) -> Going<Done> {
        Box::pin(async move { self.begins().await })
    }

    fn blocks(self: Rc<Self>) -> Vec<Block> {
        let (me, moment) = (&self, self.moment.get());
        let minute = saturating_usize(js::round(moment.hour * 60.0));
        let clock = format_minute_of_day(u16::try_from(minute).unwrap_or_default());
        let clock = in_order(clock, i18n::current());
        let says = t!("{name}, {time}", name = say(name_of(moment)), time = clock);
        let goes_now = does!(
            [me] || {
                me.wears(moment_now(), None).await?;
                me.looks();
                Ok(())
            }
        );
        let goes_elsewhere = does!(
            [me] || {
                let moment = me.moment.get();
                me.seed.set(elsewhere(moment, me.seed.get()));
                me.wears(moment, None).await?;
                me.looks();
                Ok(())
            }
        );
        let best = self.best.borrow().clone();
        let goes_all_day = !times_of(&self.studio.work().theme()).is_empty();
        vec![
            self.day(clock),
            ui::text(format!("### {says}")),
            added(|| {
                let says =
                    goes_all_day.then(|| ui::note(t!("The window goes with the day now, by the clock of this PC.")));
                vec![says.into()]
            }),
            self.month(),
            ui::button(t!("Play the day"), does!([me] || { me.goes_by().await }))
                .icon("play")
                .into(),
            added(|| {
                let goes = does!([me] || { me.wears_the_day().await });
                // For translators: a button: the window then has the sky of each hour while it is that hour.
                vec![ui::button(t!("All day long"), goes).icon("clock").into()]
            }),
            ui::button(t!("Now"), goes_now).into(),
            ui::button(t!("Another place"), goes_elsewhere).into(),
            windows_for(
                self.studio.work(),
                "best",
                best,
                does!([me] |best: Best| { me.wears(best.moment, None).await }),
            )
            .into(),
        ]
    }
}

#[cfg(test)]
mod tests;
