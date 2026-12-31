//! What an agent says for what is more than one choice: a material, what falls, the day. It is taken as far as Glint
//! knows it. A number that goes too far is brought back, a word that is nearly right is the right one, and what is wrong
//! is named by where it stands: `emitters[0].from`.

use super::stickers::ink;
use super::told::said_of;
use super::values::{Read, Reading, flag, motif, nearest, one_of, quoted, read_fill, whole};
use crate::making::js;
use crate::making::times::minute_at;
use crate::making::wholes::{Object, Takes, is_known};
use glint_model::style::{Motif, ShaderProgram, Speck};
use serde_json::{Map, Value as Json};

/// What was taken of what an agent said.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Whole {
    /// What is to be there. It is nothing where nothing of it can be taken.
    pub value: Option<Json>,
    /// What is a little otherwise than it was said, by where it stands.
    pub notes: Vec<String>,
    /// What isn't taken, by where it stands, and why.
    pub refused: Vec<String>,
}

/// Goes through what an agent said.
struct Reads<'names> {
    /// The names of the drawings that the theme has.
    drawings: &'names [String],
    notes: Vec<String>,
    refused: Vec<String>,
}

/// The names of which each stands by itself: one can be changed, and the others stay.
const fn apart(takes: &Takes) -> Option<&Object> {
    match takes {
        Takes::Object(object) | Takes::Effect(object) if object.needs.is_empty() => Some(object),
        _ => None,
    }
}

/// Whether `said` has something of what `way` needs, as it has to be there.
fn is_begun(way: &Takes, said: &Json) -> bool {
    let Takes::Object(object) = way else {
        return false;
    };
    let is_right = |needed: &&str| {
        let (takes, said) = (object.at(needed), said.get(needed));
        takes.zip(said).is_some_and(|(takes, said)| takes.knows(said))
    };
    object.needs.iter().any(is_right)
}

/// Whether `said` is of the kind that `way` is written in.
fn is_like(way: &Takes, said: &Json) -> bool {
    match way {
        Takes::Object(_) => said.is_object(),
        Takes::Row(_) => said.is_array(),
        Takes::Word(_) => said.is_string(),
        _ => said.is_number() || said.is_string(),
    }
}

/// An hour of the day, as 6.5 or as "6:30".
fn hour(said: &Json) -> Reading {
    let read = |text: &str| {
        let (hours, minutes) = text.split_once(':').unwrap_or((text, "0"));
        js::number(hours) + js::number(minutes) / 60.0
    };
    let hour = said.as_str().map_or_else(|| said.as_f64().unwrap_or(f64::NAN), read);
    if (0.0..24.0).contains(&hour) {
        Ok(Read::of(js::num(hour)))
    } else if js::same(&js::num(hour), &js::num(24.0)) {
        Ok(Read::of(0))
    } else {
        Err(format!(
            "{} is no hour of a day. 6.5 is half past six in the morning, and midnight is 0",
            quoted(said)
        ))
    }
}

/// The minute of the day that is `said` so.
///
/// # Errors
///
/// What is wrong with it.
pub fn minute_said(said: &Json) -> Result<u16, String> {
    let read = hour(said)?;
    Ok(minute_at(read.value.as_f64().unwrap_or_default()))
}

/// What a speck is.
fn mote(said: &Json, drawings: &[String]) -> Reading {
    let shapes: Vec<&str> = Speck::ALL.iter().map(|speck| speck.slot()).collect();
    let is_shape = said.as_str().is_some_and(|text| shapes.contains(&text));
    if is_shape {
        return Ok(Read::of(said.clone()));
    }
    shown(said, drawings).map_err(|why| format!("{why}. Glint has {} too, in any color", shapes.join(", ")))
}

/// What a sticker shows.
fn shown(said: &Json, drawings: &[String]) -> Reading {
    let read = motif(said, drawings)?;
    let is_drawn = read.value.as_str().and_then(Motif::parse).is_some();
    is_drawn
        .then_some(read)
        .ok_or_else(|| format!("{} is nothing to draw", quoted(said)))
}

/// One of the theme's own drawings.
fn drawing(said: &Json, drawings: &[String]) -> Reading {
    let read = motif(said, drawings)?;
    let is_own = read
        .value
        .as_str()
        .is_some_and(|text| text.starts_with(super::values::OWN));
    is_own
        .then_some(read)
        .ok_or_else(|| r#"it is one of the theme's own drawings, such as "own:head-music""#.into())
}

/// The steps that a picture is made in.
fn steps(said: &Json) -> Reading {
    ShaderProgram::read(said).map_err(|wrong| {
        let each = said.as_array().into_iter().flatten();
        let alone = |step: &Json| ShaderProgram::read(&Json::Array(vec![step.clone()]));
        // The first step that is wrong by itself, if one is.
        let first = each
            .enumerate()
            .find_map(|(nth, step)| alone(step).err().map(|why| (nth, why)));
        first.map_or_else(|| wrong.to_string(), |(nth, why)| format!("step {nth}: {why}"))
    })?;
    Ok(Read::of(said.clone()))
}

impl Reads<'_> {
    fn refuse(&mut self, at: &str, why: &str) -> Option<Json> {
        self.refused.push(format!("{at}: {why}"));
        None
    }

    fn reading(&mut self, at: &str, reading: Reading) -> Option<Json> {
        match reading {
            Ok(read) => {
                self.notes.extend(read.note.map(|note| format!("{at}: {note}")));
                Some(read.value)
            }
            Err(why) => self.refuse(at, &why),
        }
    }

    /// What `said` is there for `takes`. What is wrong in something whole costs all of it, and else only itself.
    fn take(&mut self, at: &str, takes: &Takes, said: &Json) -> Option<Json> {
        let reading = match takes {
            Takes::Word(all) => one_of(said, all),
            Takes::Whole(least, most) => whole(said, f64::from(*least), f64::from(*most)),
            Takes::Hour => hour(said),
            Takes::Flag => flag(said),
            Takes::Color => read_fill("text", said),
            Takes::Fill => read_fill("window", said),
            Takes::Ink => ink(said).map(Read::of),
            Takes::Mote => mote(said, self.drawings),
            Takes::Motif => shown(said, self.drawings),
            Takes::Drawing => drawing(said, self.drawings),
            Takes::Steps => steps(said),
            Takes::Row(all) => return self.row(at, all, said),
            Takes::List(of, least, most) => return self.list(at, of, (*least, *most), said),
            Takes::Effect(_) if said.as_bool() == Some(true) => return Some(said.clone()),
            Takes::Object(object) | Takes::Effect(object) => return self.object(at, takes, object, said),
            Takes::Either(ways) => {
                let begun = ways.iter().find(|way| is_begun(way, said));
                let way = begun.or_else(|| ways.iter().find(|way| is_like(way, said)));
                return match way.or_else(|| ways.last()) {
                    Some(way) => self.take(at, way, said),
                    None => self.refuse(at, "there is nothing that it can be"),
                };
            }
        };
        self.reading(at, reading)
    }

    fn row(&mut self, at: &str, all: &[Takes], said: &Json) -> Option<Json> {
        let Some(row) = said.as_array().filter(|row| row.len() == all.len()) else {
            let each: Vec<String> = all.iter().map(said_of).collect();
            return self.refuse(at, &format!("{} isn't [{}]", quoted(said), each.join(", ")));
        };
        let mut made = Vec::new();
        for (nth, (takes, one)) in all.iter().zip(row).enumerate() {
            made.extend(self.take(&format!("{at}[{nth}]"), takes, one));
        }
        (made.len() == all.len()).then_some(Json::Array(made))
    }

    /// A list, which takes the place of all that there were. One in which something is missing isn't taken at all.
    fn list(&mut self, at: &str, of: &Takes, (least, most): (usize, usize), said: &Json) -> Option<Json> {
        let one_alone = [said.clone()];
        let all = match said {
            Json::Array(all) => all.as_slice(),
            // Who writes one thing where there can be some means a list of one.
            _ if is_like(of, said) => &one_alone,
            _ => return self.refuse(at, &format!("{} isn't {}", quoted(said), said_of(of))),
        };
        if all.len() < least {
            return self.refuse(at, &format!("there have to be {least} at the least"));
        }
        if all.len() > most {
            self.notes
                .push(format!("{at}: there can be {most}, and the rest is gone"));
        }
        let mut made = Vec::new();
        for (nth, one) in all.iter().take(most).enumerate() {
            made.extend(self.take(&format!("{at}[{nth}]"), of, one));
        }
        (made.len() == all.len().min(most)).then_some(Json::Array(made))
    }

    fn object(&mut self, at: &str, takes: &Takes, object: &Object, said: &Json) -> Option<Json> {
        // What has one name alone is as well said without it.
        if let ([(name, of)], true) = (object.fields.as_slice(), said.is_array()) {
            let inside = self.take(&format!("{at}.{name}"), of, said)?;
            return Some(Json::Object(Map::from_iter([((*name).to_owned(), inside)])));
        }
        let Some(all) = said.as_object() else {
            return self.refuse(at, &format!("{} isn't {}", quoted(said), said_of(takes)));
        };
        let is_apart = apart(takes).is_some();
        let before = self.refused.len();
        let mut made = Map::new();
        for (key, value) in all {
            if value.is_null() {
                // In something of which each part stands by itself, this takes one away.
                if is_apart && object.at(key).is_some() {
                    made.insert(key.clone(), Json::Null);
                }
                continue;
            }
            let Some(of) = object.at(key) else {
                self.refuse(at, &unknown(key, object));
                continue;
            };
            if let Some(value) = self.take(&format!("{at}.{key}"), of, value) {
                made.insert(key.clone(), value);
            }
        }
        for needed in object.needs {
            if all.get(*needed).is_none_or(Json::is_null) {
                self.refuse(at, &format!("\"{needed}\" is missing"));
            }
        }
        if self.refused.len() > before && (!is_apart || made.is_empty()) {
            return None;
        }
        Some(Json::Object(made))
    }
}

/// What to say of a name that isn't one of an `object`'s.
fn unknown(key: &str, object: &Object) -> String {
    let names: Vec<&str> = object.fields.iter().map(|(name, _)| *name).collect();
    let near = nearest(key, &names).map(|near| format!(". The nearest is \"{near}\""));
    format!(
        "it has no \"{key}\", but {}{}",
        names.join(", "),
        near.unwrap_or_default()
    )
}

/// Reads what is `said` for `key`, which stands at the place `at` and can be what `takes` says. `drawings` are the names
/// of the drawings that the theme has.
#[must_use]
pub fn read_whole(at: &str, key: &str, takes: &Takes, said: &Json, drawings: &[String]) -> Whole {
    let mut reads = Reads {
        drawings,
        notes: Vec::new(),
        refused: Vec::new(),
    };
    let mut value = reads.take(at, takes, said);
    if key == "cycle"
        && value
            .as_ref()
            .is_some_and(|day| day.get("stops").is_some() && !is_known(key, day))
    {
        value = reads.refuse(at, "two of its times of day are the same");
    }
    Whole {
        value,
        notes: reads.notes,
        refused: reads.refused,
    }
}

/// What is there once `said` was read, where `was` stood before. What each name says by itself is only what is said of
/// it, and all others stay as they were. All else takes the place of what there was.
#[must_use]
pub fn otherwise(was: Option<&Json>, takes: &Takes, said: &Json) -> Option<Json> {
    let (Some(object), Some(said_of_each)) = (apart(takes), said.as_object()) else {
        return Some(said.clone());
    };
    let mut all = was.and_then(Json::as_object).cloned().unwrap_or_default();
    for (key, value) in said_of_each {
        let made = object.at(key).filter(|_| !value.is_null());
        match made.and_then(|takes| otherwise(all.get(key), takes, value)) {
            Some(made) => all.insert(key.clone(), made),
            None => all.shift_remove(key),
        };
    }
    let is_there = !all.is_empty() || matches!(takes, Takes::Effect(_));
    is_there.then_some(Json::Object(all))
}

#[cfg(test)]
mod tests;
