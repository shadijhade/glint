//! Whole talks, call by call, with what the person does meanwhile: an agent hears and sees what it did of the script, and
//! the same comes of the look.

use super::{Agent, Hands, Table};
use crate::making::agent::desk::{Reply, Shown};
use crate::making::chance::{dice, hash_of};
use crate::making::history::here_in;
use crate::making::js::{length, stringify};
use crate::making::options::before;
use crate::making::photo::Main;
use crate::making::poster::tests::{THEMES, compare};
use crate::making::theme::{Theme, plain, with_colors};
use crate::sdk::agents::Told;
use crate::sdk::picture::Pixels;
use glint_model::num::{nearest_f64, saturating_u8, saturating_usize};
use serde_json::{Map, Value as Json, json};
use std::cell::RefCell;

const GOLD: &str = include_str!("../../gold/agent_calls.txt");

const MOON: &str = "<svg viewBox='0 0 48 48'><circle cx='24' cy='24' r='20' fill='@accent'/></svg>";

/// `input` as the tools get it: what is too long for the list has only a name there.
pub(crate) fn filled(input: &Json) -> Json {
    let large = "<path d='M1 1h40v40z' fill='#102030'/>".repeat(1_500);
    let large = format!("<svg viewBox='0 0 48 48'>{large}</svg>");
    let many: Map<String, Json> = (0..70).map(|nth| (format!("d{nth}"), json!(MOON))).collect();
    let many = stringify(&Json::Object(many));
    let text = stringify(input).replace("LARGE", &large).replace("\"MANY\"", &many);
    serde_json::from_str(&text).expect("JSON")
}

/// A picture of nothing but stripes and spots by chance, the same for the same drawing.
pub(crate) fn spotted(svg: &str, width: usize, height: usize) -> Pixels {
    let (across, down) = (nearest_f64(width), nearest_f64(height));
    let mut data = vec![0; width * height * 4];
    let mut throws = dice(f64::from(hash_of(svg)));
    let mut whole = |least: f64, most: f64| throws.whole(least, most);
    let color = |whole: &mut dyn FnMut(f64, f64) -> f64| {
        let [red, green, blue] = [(); 3].map(|()| saturating_u8(whole(0.0, 255.0)));
        [red, green, blue, 255]
    };
    let mut paint = |left: usize, top: usize, right: usize, foot: usize, color: [u8; 4]| {
        for y in top..foot.min(height) {
            for x in left..right.min(width) {
                let at = (y * width + x) * 4;
                data[at..at + 4].copy_from_slice(&color);
            }
        }
    };
    paint(0, 0, width, height, color(&mut whole));
    for _ in 0..60 {
        let (x, y) = (saturating_usize(whole(0.0, across)), saturating_usize(whole(0.0, down)));
        let right = x + saturating_usize(whole(4.0, 90.0));
        let foot = y + saturating_usize(whole(4.0, 40.0));
        paint(x, y, right, foot, color(&mut whole));
    }
    Pixels {
        width,
        height,
        data: data.into(),
    }
}

/// A look as one number.
fn hash_of_theme(theme: &Theme) -> u32 {
    hash_of(&stringify(&Json::Object(theme.clone())))
}

/// The theme at a place, and what the person has beside it.
fn begins(at: Option<usize>, is_dark: bool, thought: Vec<usize>) -> Agent {
    let theme = at.map_or_else(|| plain(""), |at| THEMES[at].clone());
    let mut table = Table::new(&theme, is_dark);
    if at.is_some_and(|at| at % 2 == 1) {
        let color = |color: &str, share: f64| Main {
            color: color.into(),
            share,
        };
        let shown = |name: &str, data: u8, colors: Vec<Main>| Shown {
            name: name.into(),
            data: vec![data],
            colors,
        };
        let colors = vec![color("#264653", 0.634), color("#aabbcc", 0.005)];
        *table.pictures.borrow_mut() = vec![shown("bay.jpg", 1, colors), shown("wall.png", 2, Vec::new())];
    }
    table.ideas = Box::new(move |wanted| {
        let words = wanted.words.unwrap_or_else(|| "undefined".into());
        let colors = wanted
            .colors
            .map_or_else(|| "undefined".into(), |colors| colors.join(","));
        let name = format!("{} {} {words} {colors}", wanted.count, wanted.is_dark);
        let ideas = thought.iter().map(|nth| THEMES[*nth].clone());
        let named = ideas.map(|mut idea| {
            idea.insert("name".into(), json!(name));
            idea
        });
        named.collect()
    });
    table.png = Box::new(|svg| Ok(format!("{} {}", length(svg), hash_of(svg)).into_bytes()));
    *table.pixels.borrow_mut() = Box::new(|svg| spotted(svg, 520, 330));
    Agent::at(table)
}

/// What an agent is told, as the list has it.
fn print_of(Told { text, pictures }: Told) -> Json {
    let text = if length(&text) < 200 {
        json!(text)
    } else {
        json!([length(&text), hash_of(&text)])
    };
    let picture = |picture: Vec<u8>| {
        if picture.len() < 3 {
            json!(picture)
        } else {
            json!(String::from_utf8(picture).expect("a text"))
        }
    };
    json!([text, pictures.into_iter().map(picture).collect::<Vec<Json>>()])
}

#[test]
fn an_agent_hears_and_sees_what_the_script_told_and_showed_it() {
    let _before = before::go_back();
    let talk: RefCell<Option<Agent>> = RefCell::default();
    compare(GOLD, |tag, asked| {
        if tag == "begin" {
            let place = |at: &Json| at.as_u64().and_then(|at| usize::try_from(at).ok());
            let thought = asked[2].as_array().into_iter().flatten().filter_map(place).collect();
            let agent = begins(place(&asked[0]), asked[1] == true, thought);
            let hash = hash_of_theme(&agent.table.work.theme());
            *talk.borrow_mut() = Some(agent);
            return json!(hash);
        }
        let talk = talk.borrow();
        let agent = talk.as_ref().expect("a talk");
        let table = &agent.table;
        let work = &table.work;
        let text_in = |value: &Json| value.as_str().map(str::to_owned);
        *table.reply.borrow_mut() = Some(Reply {
            look: text_in(&asked[2]["look"]),
            words: text_in(&asked[2]["words"]),
        });
        table.asked.borrow_mut().clear();
        table.is_done.set(false);
        let told = match asked[0].as_str().expect("a name") {
            "I turn" => {
                work.turn(!work.is_dark());
                Json::Null
            }
            "I paint" => {
                let (is_dark, folder) = (work.is_dark(), text_in(&asked[1]["folder"]));
                let paints = move |theme: &Theme| with_colors(theme, is_dark, [("folder", folder)]);
                drop(work.change("My folders", Box::new(paints), None));
                Json::Null
            }
            "I go back" => {
                let first = work.history().moments[0].id;
                drop(work.go_to(first));
                Json::Null
            }
            name => print_of(agent.uses(name, filled(&asked[1]))),
        };
        let history = work.history();
        let looks = table.asked.borrow();
        let looks: Vec<Json> = looks
            .iter()
            .flat_map(|asked| &asked.looks)
            .map(|look| json!([look.name, hash_of_theme(&look.theme), look.is_dark]))
            .collect();
        json!([
            told,
            hash_of_theme(&work.theme()),
            work.is_dark(),
            [
                json!(history.here),
                json!(history.moments.len()),
                json!(here_in(&history).expect("a moment").label)
            ],
            looks,
            table.is_done.get(),
        ])
    });
}
