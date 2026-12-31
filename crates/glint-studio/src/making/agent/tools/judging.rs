//! The tool that says what is wrong with a theme for those who look at it, and mends what can be mended by itself.

use super::changing::says_yes;
use super::schema::{flag, takes};
use crate::does;
use crate::making::agent::bench::Bench;
use crate::making::agent::names::{Use, named_by};
use crate::making::agent::reading::lost;
use crate::making::agent::said::{hard, listed, moved, together};
use crate::making::agent::values::OWN;
use crate::making::check::{mended, ready};
use crate::making::drawn::dressed::SIDES;
use crate::making::eyes::{EYES, alike};
use crate::making::theme::{Sides, Theme, drawings_of, style_of};
use crate::sdk::agents::{Caller, Tool};
use serde_json::Value as Json;
use std::rc::Rc;

/// What an agent can do about a point of [`ready`] that isn't there, where it can do something.
fn to_do(id: &str) -> Option<&'static str> {
    match id {
        "look" => Some("it looks as Glint does without a theme: give it a look of its own"),
        "sides" => Some(
            "only one side has colors of its own. That is right for a theme made for one side; else make the other",
        ),
        "folders" => Some("the folders hardly stand out from what they lie on: another `folder` color"),
        "known" => Some("there is a color or an option in it that Glint doesn't know: `get_theme` shows it"),
        "shapes" => Some("there is a drawing in it with more than shapes"),
        "size" => Some("its file is over 512 KB: simplify the largest drawings"),
        _ => None,
    }
}

/// The own drawings of a theme that nothing shows.
fn unused(theme: &Theme) -> Vec<&str> {
    let style = style_of(theme);
    let marks = ["emblem", "folderSign"].into_iter().filter_map(|key| style.get(key));
    let stickers = style.get("stickers").and_then(Json::as_array).into_iter().flatten();
    let shown: Vec<&str> = marks
        .chain(stickers.filter_map(|sticker| sticker.get("draw")))
        .filter_map(|draw| draw.as_str()?.strip_prefix(OWN))
        .collect();
    let is_unused = |name: &&str| {
        let named = named_by(name);
        named.used == Use::Sticker && !shown.contains(name) && !shown.contains(&named.base.as_str())
    };
    drawings_of(theme)
        .keys()
        .map(String::as_str)
        .filter(is_unused)
        .collect()
}

/// What there is to do about a theme beside what is hard to read.
fn missing(theme: &Theme, sides: &Sides) -> Vec<String> {
    let points = ready(theme, &sides.light, &sides.dark, &[]);
    let lacks = points.iter().filter(|point| !point.is_done);
    let mut all: Vec<String> = lacks.filter_map(|point| to_do(point.id)).map(str::to_owned).collect();
    let idle = unused(theme);
    if !idle.is_empty() {
        all.push(format!(
            "nothing shows {}: use them, or take them away",
            idle.join(", ")
        ));
    }
    all
}

/// Those who see fewer colors than others.
const FEWER: [&str; 3] = ["no-red", "no-green", "no-blue"];

/// Which colors of a theme look the same to some people, though they tell things apart.
fn mixed_up(sides: &Sides) -> Vec<String> {
    let mut all = Vec::new();
    for side in SIDES {
        for eye in EYES.iter().filter(|eye| FEWER.contains(&eye.id)) {
            let pairs = alike(sides.of(side.is_dark()), eye.id);
            let pairs: Vec<String> = pairs
                .iter()
                .take(3)
                .map(|(one, other)| format!("{one} and {other}"))
                .collect();
            if !pairs.is_empty() {
                let label = eye.label.to_lowercase();
                all.push(format!("{}, {label}: {}", side.name(), pairs.join(", ")));
            }
        }
    }
    all
}

const CHECK_THEME: &str = "Says what in the theme is hard to read, on both sides, with the colors and their contrast; which \
     words have something of your drawings behind them that they are lost in, and where; which colors Glint shows \
     otherwise than you wrote them; which signs some people can't tell apart; and what the theme still lacks. With \
     `mend` it makes colors that are hard to read as light or as dark as they have to be, as one step, and leaves \
     everything else: drawings you mend yourself. Call it before you finish, and after a change of colors or of what is \
     behind words.";

/// `check_theme`.
#[must_use]
pub fn judging(bench: &Rc<Bench>) -> Tool {
    let mend = "Whether what is hard to read is to be mended. Without it, you only hear of it and mend it yourself.";
    let does = does!([bench] |given: Json, _caller: Caller| {
        let work = bench.work();
        let before = hard(&work.theme(), &work.sides()).len();
        let mends = says_yes(&given, "mend") && before > 0;
        if mends {
            let sides = work.sides();
            let make = move |theme: &Theme| {
                SIDES.into_iter().fold(theme.clone(), |theme, side| {
                    mended(&theme, side.is_dark(), sides.of(side.is_dark()))
                })
            };
            bench.change(&bench.desk.say("Readable"), Box::new(make), None).await?;
        }
        let (theme, sides) = (work.theme(), work.sides());
        let weak = hard(&theme, &sides);
        let covered = lost(&*bench.desk).await;
        let is_mended = if mends && before > weak.len() {
            format!("Mended: {} of {before}. Look at it again with `see_theme`.", before - weak.len())
        } else {
            String::new()
        };
        let is_well = if weak.is_empty() && covered.is_empty() {
            "All words, icons and folders can be seen well, in the light and in the dark.".to_owned()
        } else {
            listed("Hard to read:", &weak)
        };
        let behind = "Hard to read where something is drawn behind it, as measured in the picture. Move that, make it \
             paler, or lay a soft shade of the ground over it there:";
        let shown = "Glint shows these colors otherwise than you wrote them, as nothing could be read there:";
        let known = "Good to know, and no fault: some people can hardly tell these colors apart, so they shouldn't be \
             all that tells two things apart:";
        let text = together(&[
            &is_mended,
            &is_well,
            &listed(behind, &covered),
            &listed(shown, &moved(&theme, &sides)),
            &listed("To do:", &missing(&theme, &sides)),
            &listed(known, &mixed_up(&sides)),
        ]);
        Ok(text.into())
    });
    Tool::new(
        "check_theme",
        CHECK_THEME,
        Some(takes([("mend", flag(mend))], &[])),
        does,
    )
}
