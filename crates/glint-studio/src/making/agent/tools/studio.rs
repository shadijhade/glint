//! The tools that have the Studio itself make something: whole looks to begin with, a scene or a pattern, an effect over
//! everything, and the other side of a look.

use super::changing::{says_yes, side_in};
use super::schema::{flag, list, number, one_of, step, takes, text_of};
use crate::does;
use crate::making::agent::bench::{Bench, Sight};
use crate::making::agent::desk::Wanted;
use crate::making::agent::names::GROUNDS;
use crate::making::agent::said::{together, troubles};
use crate::making::agent::window::View;
use crate::making::chance::new_seed;
use crate::making::check::mended;
use crate::making::drawn::dressed::{SIDES, Side, dressed};
use crate::making::drawn::maker::{Maker, Use};
use crate::making::drawn::{MAKERS, usual};
use crate::making::effects::{Chosen, EFFECTS, applied};
use crate::making::js;
use crate::making::modes::other_side;
use crate::making::record::Record;
use crate::making::theme::Theme;
use crate::sdk::agents::{Caller, Told, Tool};
use crate::sdk::fault::Done;
use glint_model::num::saturating_usize;
use serde_json::{Value as Json, json};
use std::cell::RefCell;
use std::rc::Rc;

/// How many looks there are to choose from.
const MANY: usize = 4;

/// Seeds that are thought up here are less than this: an agent has to write them again.
const SHORT: f64 = 10_000.0;

const BEGIN_WITH: &str = "Has Glint itself think up four whole looks to begin with, for a few words or for colors, and \
     gives a picture of them with their numbers. Nothing changes until you call it again with `take`, the number of the \
     one to put on. They are plain and safe: good colors and shapes that go together, no drawings. Use it for a quick \
     start, or for a person who wants something simple, and then make it special. You don't need it when you have an \
     idea of your own, which is better.";

/// `begin_with`.
#[must_use]
pub fn beginning(bench: &Rc<Bench>) -> Tool {
    let ideas: Rc<RefCell<Vec<Theme>>> = Rc::default();
    let words = text_of(
        "What the looks are to be like, in a few words: \"quiet harbor in the morning\".",
        None,
        200,
    );
    let colors = list(
        "Colors that they are to have, such as \"#1b2430\".",
        &json!({ "type": "string" }),
        1,
        6,
    );
    let side = one_of(
        "The side that they are thought up for. Without it, the one that the person sees.",
        &SIDES.map(Side::name),
    );
    let take = number(
        "Puts on the look with this number from your last call. Then nothing else is needed but `step`.",
        1,
        4,
    );
    let takes = takes(
        [
            ("words", words),
            ("colors", colors),
            ("side", side),
            ("take", take),
            ("step", step()),
        ],
        &[],
    );
    let does = does!([bench, ideas] |given: Json, _caller: Caller| {
        if let Some(take) = given.get("take").and_then(Json::as_f64) {
            let idea = ideas.borrow().get(saturating_usize(take).saturating_sub(1)).cloned();
            let step = given.get("step").and_then(Json::as_str).unwrap_or_default();
            return put_on(&bench, idea, step).await;
        }
        let side = side_in(&given, "side").unwrap_or_else(|| bench.side());
        let texts = |all: &Vec<Json>| all.iter().filter_map(Json::as_str).map(str::to_owned).collect();
        let wanted = Wanted {
            count: MANY,
            seed: new_seed(),
            is_dark: side.is_dark(),
            words: given.get("words").and_then(Json::as_str).map(str::to_owned),
            colors: given.get("colors").and_then(Json::as_array).map(texts),
        };
        let mut found = bench.desk.ideas(wanted).await?;
        found.truncate(MANY);
        ideas.borrow_mut().clone_from(&found);
        if found.is_empty() {
            let none = "Glint has no idea for that. Say it with other words, or begin yourself.";
            return Ok(none.to_owned().into());
        }
        let names = found.iter().zip(1..).map(|(idea, nth)| format!("{nth} “{}”", name_of(idea)));
        let names = names.collect::<Vec<_>>().join(", ");
        let text = format!(
            "Four looks for the {}: {names}. Nothing is changed yet: call this again with `take` to put one on, or go on \
             with an idea of your own.",
            side.name()
        );
        bench.compares(text, &found, side.is_dark()).await
    });
    Tool::new("begin_with", BEGIN_WITH, Some(takes), does)
}

fn name_of(theme: &Theme) -> &str {
    theme.get("name").and_then(Json::as_str).unwrap_or_default()
}

/// Puts an idea on.
async fn put_on(bench: &Bench, idea: Option<Theme>, step: &str) -> Done<Told> {
    let Some(idea) = idea else {
        let none = "There is no look with that number. Call this with `words` or `colors` first.";
        return Ok(none.to_owned().into());
    };
    let name = name_of(&idea).to_owned();
    let is_dark = idea.get("mode").map(|mode| mode.as_str() == Some("dark"));
    // It gets a name and a line of its own at the end.
    let mut look = idea;
    look.insert("name".into(), Json::from(""));
    look.shift_remove("about");
    look.shift_remove("tags");
    if !look.contains_key("backdrop")
        && let Some(backdrop) = bench.work().theme().get("backdrop")
    {
        look.insert("backdrop".into(), backdrop.clone());
    }
    let step = if step.is_empty() { &name } else { step };
    bench.change(step, Box::new(move |_| look), is_dark).await?;
    let work = bench.work();
    let next = format!(
        "“{name}” is on. It is a beginning: give it an idea of its own, a head and folders. If it has colors for one \
         side only, `make_other_side` makes the other."
    );
    let text = together(&[&next, &troubles(&work.theme(), &work.sides())]);
    Ok(bench.shows(&text, &[Sight::Window(bench.side(), View::Window)]).await)
}

/// What the Studio says of something, as a part of another sentence.
fn inside(text: &str) -> String {
    let mut letters = text.chars();
    let first = letters.next().map(|letter| letter.to_lowercase().to_string());
    [first.as_deref().unwrap_or_default(), letters.as_str()].concat()
}

/// What a maker's sliders are, and how far each goes.
fn sliders_of(maker: &Maker, values: &Record<f64>) -> String {
    let all = maker.sliders.iter().map(|slider| {
        let now = values.get(slider.id).copied().unwrap_or(f64::NAN);
        let [least, most, now] = [slider.least, slider.most, now].map(js::text);
        format!("{} {least}-{most} ({}, now {now})", slider.id, slider.label)
    });
    all.collect::<Vec<_>>().join(", ")
}

const MAKE_DRAWING: &str = "Has one of the Studio's makers draw a scene behind the window, a pattern all over it or a \
     picture for the header, in the theme's own colors, so that it goes with both sides and with any change of colors. \
     It is quick and always neat: good for a ground on which your own drawings stand. The answer says its `seed` and its \
     sliders: call it again with the same seed and other sliders to change it, or with another seed for another drawing \
     of the same kind.";

/// `make_drawing`.
#[must_use]
pub fn making(bench: &Rc<Bench>) -> Tool {
    let draws = |maker: &&Maker| {
        let not: Vec<&str> = GROUNDS
            .into_iter()
            .filter(|ground| !maker.uses.iter().any(|used| used.name() == *ground))
            .collect();
        let not = if not.is_empty() {
            String::new()
        } else {
            format!("; no {}", not.join(" or "))
        };
        format!("{} ({}{not})", maker.id, inside(maker.detail))
    };
    let what = MAKERS.iter().map(draws).collect::<Vec<_>>().join(", ");
    let ids: Vec<&str> = MAKERS.iter().map(|maker| maker.id).collect();
    let sliders = json!({
        "type": "object",
        "description": "How much there is of something, as the answer names them. What isn't here is as usual.",
        "additionalProperties": { "type": "number" },
    });
    let seed = number(
        "Which one of all that there are. Without it, by chance.",
        0,
        i64::from(u32::MAX),
    );
    let takes = takes(
        [
            ("maker", one_of(&format!("What it draws: {what}."), &ids)),
            ("what", one_of("What it is for. Without it, a scene.", &GROUNDS)),
            ("seed", seed),
            ("sliders", sliders),
            (
                "side",
                one_of("Only for this side. Without it, for both.", &SIDES.map(Side::name)),
            ),
            ("step", step()),
        ],
        &["maker", "step"],
    );
    let does = does!([bench] |given: Json, _caller: Caller| {
        let text_in = |key: &str| given.get(key).and_then(Json::as_str);
        let id = text_in("maker").unwrap_or_default();
        let used = text_in("what").and_then(Use::of).unwrap_or(Use::Scene);
        let maker = MAKERS.iter().find(|one| one.id == id && one.uses.contains(&used));
        let Some(maker) = maker else {
            let all = MAKERS.iter().filter(|one| one.uses.contains(&used)).map(|one| one.id);
            let all = all.collect::<Vec<_>>().join(", ");
            return Ok(format!("“{id}” draws no {}. These do: {all}.", used.name()).into());
        };
        let seed = given.get("seed").and_then(Json::as_f64).unwrap_or_else(|| new_seed() % SHORT);
        let mut values = usual(maker);
        for (key, value) in given.get("sliders").and_then(Json::as_object).into_iter().flatten() {
            values.set(key.as_str(), value.as_f64().unwrap_or(f64::NAN));
        }
        let svg = maker.draw(used, seed, &values);
        let side = side_in(&given, "side");
        let make = move |theme: &Theme| dressed(theme, used, &svg, side);
        bench.change(text_in("step").unwrap_or_default(), Box::new(make), None).await?;
        let plain = if used == Use::Head {
            "always all of it".to_owned()
        } else {
            format!("`{}Strength` in `change_theme`", used.name())
        };
        let text = format!(
            "The {} is drawn, with seed {}. Its sliders: {}. How plain it is: {plain}.",
            used.name(),
            js::text(seed),
            sliders_of(maker, &values)
        );
        let side = side.unwrap_or_else(|| bench.side());
        Ok(bench.shows(&text, &[Sight::Window(side, View::Window)]).await)
    });
    Tool::new("make_drawing", MAKE_DRAWING, Some(takes), does)
}

const ADD_EFFECT: &str = "Lays an effect over the whole theme, as a filter does over a photo: it changes the colors of both \
     sides and sometimes fonts, corners and what is behind the window. Good to pull a look together at the end, or to \
     turn it in another direction at once. From `fireflies` on they leave the colors as they are: they have something \
     live on the window, with stickers that move by themselves. Look at both sides afterwards, and take it back with \
     `undo` if it isn't better.";

/// `add_effect`.
#[must_use]
pub fn adding(bench: &Rc<Bench>) -> Tool {
    let effects: Vec<String> = EFFECTS
        .iter()
        .map(|effect| format!("{}: {}", effect.id, inside(effect.detail)))
        .collect();
    let ids: Vec<&str> = EFFECTS.iter().map(|effect| effect.id).collect();
    let takes = takes(
        [
            ("effect", one_of(&format!("{}.", effects.join("; ")), &ids)),
            ("strength", number("How much of it. Without it, 60.", 5, 100)),
            ("step", step()),
        ],
        &["effect", "step"],
    );
    let does = does!([bench] |given: Json, _caller: Caller| {
        let text_in = |key: &str| given.get(key).and_then(Json::as_str).unwrap_or_default();
        let strength = given.get("strength").and_then(Json::as_f64).unwrap_or(60.0);
        let work = bench.work();
        let chosen = [Chosen { id: text_in("effect"), strength }];
        let made = applied(&work.theme(), &chosen, async |theme| bench.desk.sides_of(theme).await).await?;
        let is_other = bench.change(text_in("step"), Box::new(move |_| made), None).await?;
        let is_on = if is_other {
            format!("The effect is on, {} of 100.", js::text(strength))
        } else {
            "That changes nothing here.".to_owned()
        };
        let text = together(&[&is_on, &troubles(&work.theme(), &work.sides())]);
        Ok(bench.shows(&text, &[Sight::Window(bench.side(), View::Window)]).await)
    });
    Tool::new("add_effect", ADD_EFFECT, Some(takes), does)
}

const MAKE_OTHER_SIDE: &str = "Makes the colors of the light side from those of the dark one, or the other way round, so \
     that all can be read and the idea stays the same. A quick start for the second side: look at it afterwards, and \
     give it a character of its own with `change_theme`. The colors that the side had are gone (`undo` brings them back).";

/// `make_other_side`.
#[must_use]
pub fn mirroring(bench: &Rc<Bench>) -> Tool {
    let takes = takes(
        [
            ("from", one_of("The side that is good already.", &SIDES.map(Side::name))),
            ("step", step()),
            (
                "show",
                flag("Whether the person sees the new side from now on. Without it, not."),
            ),
        ],
        &["from", "step"],
    );
    let does = does!([bench] |given: Json, _caller: Caller| {
        let from = side_in(&given, "from").unwrap_or(Side::Light);
        let side = Side::of_dark(!from.is_dark());
        let work = bench.work();
        let made = other_side(&work.theme(), from.is_dark(), work.sides().of(from.is_dark()));
        let seen = bench.desk.sides_of(&made).await?;
        let read = mended(&made, side.is_dark(), seen.of(side.is_dark()));
        let shows = says_yes(&given, "show").then_some(side.is_dark());
        let step = given.get("step").and_then(Json::as_str).unwrap_or_default();
        bench.change(step, Box::new(move |_| read), shows).await?;
        let is_made = format!("The {} side is made from the {} one.", side.name(), from.name());
        let text = together(&[&is_made, &troubles(&work.theme(), &work.sides())]);
        Ok(bench.shows(&text, &[Sight::Window(side, View::Window)]).await)
    });
    Tool::new("make_other_side", MAKE_OTHER_SIDE, Some(takes), does)
}
