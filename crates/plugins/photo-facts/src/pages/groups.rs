//! All that a photo says of itself, in groups and with plain names.

use super::settings::setting_facts;
use super::size_text;
use crate::photo::answers::{self, Answers, is_known};
use crate::photo::camera::{camera_of, lens_of};
use crate::photo::changes::is_place;
use crate::photo::directories::{Directory, first_numbers_in, number_in};
use crate::photo::exif::{Exif, LENGTH_OF_SMALL, exif_text, shot};
use crate::photo::found::RAW;
use crate::photo::place::{coordinates, height_in, place_of, tags};
use crate::photo::profile::name_of_profile;
use crate::photo::summary::{taken_of, upright_size};
use crate::photo::when::{clock_time_in, long_text};
use crate::photo::xmp::Property;
use crate::photo::{Photo, look_of};
use glint_num::nearest_f64;
use glint_plugin::fault::Done;
use glint_plugin::format::{self, Clock};
use glint_plugin::letters::{is_capital, is_case_free, is_small, is_word};
use glint_plugin::page::Cell;
use glint_plugin::{js, say};
use std::collections::HashMap;

/// What a fact is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// When it was taken.
    When,
    /// Where.
    Where,
    /// With what.
    Camera,
    /// How.
    Settings,
    /// How it is stored.
    Picture,
    /// What people wrote of it.
    Words,
    /// All else.
    Others,
}

/// What a photo says of one thing.
#[derive(Clone, Debug)]
pub enum Value {
    /// It says nothing, and this isn't shown.
    Nothing,
    /// A text, which can be empty. Then it isn't shown either.
    Text(String),
    /// So many bytes.
    Size(f64),
    /// A number.
    Number(f64),
    /// A moment, in milliseconds since 1970.
    Date(f64),
}

impl Value {
    fn is_nothing(&self) -> bool {
        match self {
            Self::Nothing => true,
            Self::Text(text) => text.is_empty(),
            _ => false,
        }
    }

    /// As it stands on a page.
    #[must_use]
    pub fn cell(&self) -> Cell {
        match self {
            Self::Nothing => Cell::default(),
            Self::Text(text) => text.into(),
            Self::Size(size) => Cell::size(*size),
            Self::Number(number) => Cell::number(*number),
            Self::Date(date) => Cell::date(*date),
        }
    }

    /// As Glint writes it on the page.
    #[must_use]
    pub fn text(&self) -> String {
        match self {
            Self::Nothing => String::new(),
            Self::Text(text) => text.clone(),
            Self::Size(size) => format::size(*size),
            Self::Number(number) => format::number(*number, 3),
            Self::Date(date) => format::date(*date, Clock::Minutes),
        }
    }
}

/// A fact with its name.
#[derive(Clone, Debug)]
pub struct Fact {
    /// What it is called.
    pub name: String,
    /// What the photo says.
    pub value: Value,
}

/// A fact, if the photo says something.
#[must_use]
pub fn fact(name: String, value: Option<Value>) -> Fact {
    let value = value.unwrap_or(Value::Nothing);
    Fact { name, value }
}

/// A text that a photo says.
#[must_use]
pub const fn text(text: String) -> Value {
    Value::Text(text)
}

fn said(name: String, text: String) -> Fact {
    fact(name, Some(Value::Text(text)))
}

/// Facts that belong together.
#[derive(Clone, Debug)]
pub struct Group {
    /// What they are about.
    pub kind: Kind,
    /// What stands above them.
    pub title: String,
    /// They. There is at least one.
    pub facts: Vec<Fact>,
}

/// The longest text that is shown whole. Some programs write pages of it.
const LONGEST: usize = 300;

/// Whether something in XMP is said already: the coordinates, and the copies that Windows keeps of the stars and the keywords.
fn is_copy(name: &str) -> bool {
    let keyword = name.strip_prefix("MicrosoftPhoto:LastKeyword");
    matches!(name, "exif:GPSLatitude" | "exif:GPSLongitude" | "MicrosoftPhoto:Rating")
        || keyword.is_some_and(|rest| !rest.is_empty() && rest.chars().all(is_word))
}

/// The groups of a photo. One without facts isn't among them.
pub fn groups_of(photo: &Photo, answers: &Answers<'_>) -> Done<Vec<Group>> {
    // What has no place of its own here. Programs write all of EXIF into XMP, too, and that is said already.
    let has_exif = !photo.said.exif.is_empty();
    let is_said = |name: &str| {
        let is_of_exif = ["exif:", "exifEX:", "tiff:"]
            .iter()
            .any(|space| name.starts_with(space));
        is_known(name) || is_copy(name) || (has_exif && is_of_exif)
    };
    let rest = answers.properties.iter().filter(|own| !is_said(&own.name));
    let (places, rest): (Vec<&Property>, Vec<&Property>) = rest.partition(|own| is_place(&own.name));
    let groups = [
        (Kind::When, say!("When"), when_facts(photo, answers)?),
        (Kind::Where, say!("Where"), where_facts(photo, answers, &places)?),
        (Kind::Camera, say!("Camera"), camera_facts(photo, answers)?),
        (Kind::Settings, say!("Settings"), setting_facts(answers)?),
        (Kind::Picture, say!("Picture"), picture_facts(photo, answers)?),
        (Kind::Words, say!("Words and people"), word_facts(photo, answers)?),
        (
            Kind::Others,
            say!("Also in the file"),
            other_facts(photo, answers, &rest)?,
        ),
    ];
    let groups = groups.into_iter().filter_map(|(kind, title, mut facts)| {
        facts.retain(|fact| !fact.value.is_nothing());
        (!facts.is_empty()).then_some(Group { kind, title, facts })
    });
    Ok(groups.collect())
}

fn when_facts(photo: &Photo, answers: &Answers<'_>) -> Done<Vec<Fact>> {
    let (created, taken) = (&answers.created, taken_of(answers)?);
    let zone = answers.text(&answers::ZONE)?;
    let zone = if zone.is_empty() { zone } else { format!(" (UTC{zone})") };
    let other = |text: &str| {
        // Most cameras write the same one three times.
        let time = clock_time_in(text).filter(|time| (time - taken.unwrap_or(0.0)).abs() >= 1000.0);
        time.map(long_text).unwrap_or_default()
    };
    let changed = text(other(&answers.text(&answers::CHANGED)?));
    Ok(vec![
        fact(
            say!("Taken"),
            taken.map(|taken| text(format!("{}{zone}", long_text(taken)))),
        ),
        said(say!("Made digital"), other(&answers.text(&answers::DIGITIZED)?)),
        // Many programs write only a day into a PNG, in the order of their region: "5/3/26".
        said(
            say!("Created"),
            if clock_time_in(created).is_none() {
                short(created)
            } else {
                other(created)
            },
        ),
        fact(
            say!("Changed"),
            if changed.is_nothing() {
                photo.changed.map(Value::Date)
            } else {
                Some(changed)
            },
        ),
        fact(
            say!("Time by GPS"),
            satellite_time(place_in(&photo.said.exif))?.map(Value::Date),
        ),
    ])
}

fn place_in(exif: &[Exif]) -> Option<&Directory> {
    exif.iter().find_map(|exif| exif.place.as_ref())
}

/// The time that came from the satellites. It is the same all over the world, so it is a real moment.
fn satellite_time(place: Option<&Directory>) -> Done<Option<f64>> {
    let parts = first_numbers_in(place, tags::TIME, 3)?;
    let Some(day) = clock_time_in(&exif_text(place, tags::DATE)?) else {
        return Ok(None);
    };
    let [hours, minutes, seconds] = [f64::NAN, 0.0, 0.0].map({
        let mut parts = parts.into_iter();
        move |otherwise| parts.next().unwrap_or(otherwise)
    });
    let time = day + ((hours * 60.0 + minutes) * 60.0 + seconds) * 1000.0;
    Ok(Some(time.trunc()).filter(|time| time.is_finite()))
}

fn where_facts(photo: &Photo, answers: &Answers<'_>, rest: &[&Property]) -> Done<Vec<Fact>> {
    let directory = place_in(&photo.said.exif);
    let place = place_of(&photo.said, &answers.properties)?;
    let mut facts = vec![
        fact(say!("Coordinates"), place.map(|place| text(coordinates(&place, 5)))),
        fact(
            say!("Height"),
            height_in(directory)?.map(|height| text(height_text(height))),
        ),
        fact(
            say!("Direction"),
            number_in(directory, tags::DIRECTION)?.map(|degrees| text(direction_text(degrees))),
        ),
        said(say!("Speed"), speed_text(directory)?),
        said(say!("Location"), answers.text(&answers::LOCATION)?),
        said(say!("City"), answers.text(&answers::CITY)?),
        said(say!("Region"), answers.text(&answers::REGION)?),
        said(say!("Country"), answers.text(&answers::COUNTRY)?),
    ];
    facts.extend(merged(rest));
    Ok(facts)
}

fn height_text(height: f64) -> String {
    let n = js::round(height.abs());
    if height < 0.0 {
        say!("{n} m below the sea", n = n)
    } else {
        say!("{n} m above the sea", n = n)
    }
}

fn direction_text(degrees: f64) -> String {
    let (n, side) = (js::round(degrees), js::round(degrees / 45.0) % 8.0);
    match if side >= 0.0 {
        glint_num::saturating_u32(side)
    } else {
        u32::MAX
    } {
        0 => say!("North ({n}°)", n = n),
        1 => say!("Northeast ({n}°)", n = n),
        2 => say!("East ({n}°)", n = n),
        3 => say!("Southeast ({n}°)", n = n),
        4 => say!("South ({n}°)", n = n),
        5 => say!("Southwest ({n}°)", n = n),
        6 => say!("West ({n}°)", n = n),
        7 => say!("Northwest ({n}°)", n = n),
        _ => String::new(),
    }
}

fn speed_text(place: Option<&Directory>) -> Done<String> {
    let Some(speed) = number_in(place, tags::SPEED)?.filter(|speed| *speed != 0.0) else {
        return Ok(String::new());
    };
    let n = js::round(speed);
    Ok(match &*exif_text(place, tags::SPEED_UNIT)? {
        "M" => say!("{n} mph", n = n),
        "N" => say!("{n} knots", n = n),
        _ => say!("{n} km/h", n = n),
    })
}

fn camera_facts(photo: &Photo, answers: &Answers<'_>) -> Done<Vec<Fact>> {
    Ok(vec![
        said(say!("Camera"), camera_of(answers)?),
        said(say!("Serial number"), answers.text(&answers::SERIAL)?),
        said(say!("Owner"), answers.text(&answers::OWNER)?),
        said(say!("Lens"), lens_of(&photo.said, answers)?),
        said(say!("Serial number of the lens"), answers.text(&answers::LENS_SERIAL)?),
        said(say!("Firmware"), answers.text(&answers::FIRMWARE)?),
        said(say!("Software"), answers.text(&answers::SOFTWARE)?),
        said(say!("Developed with"), answers.text(&answers::DEVELOPED_WITH)?),
        said(say!("Edited with"), answers.text(&answers::EDITED_WITH)?),
        said(say!("Computer"), answers.text(&answers::COMPUTER)?),
    ])
}

fn picture_facts(photo: &Photo, answers: &Answers<'_>) -> Done<Vec<Fact>> {
    let (size, look) = (upright_size(photo)?, look_of(photo)?);
    let millions = size.map_or(0.0, |size| size.width * size.height) / 1e6;
    let dots = js::round(answers.number(&answers::DENSITY)?.unwrap_or(0.0));
    let is_per_centimeter = answers
        .number(&answers::DENSITY_UNIT)?
        .is_some_and(|unit| (unit - 3.0).abs() < f64::EPSILON);
    let density = (dots != 0.0).then(|| {
        text(if is_per_centimeter {
            say!("{n} dots per cm", n = dots)
        } else {
            say!("{n} dots per inch", n = dots)
        })
    });
    let colors = if !photo.profile.is_empty() {
        name_of_profile(&photo.profile)
    } else if look.is_adobe_rgb {
        "Adobe RGB".to_owned()
    } else {
        String::new()
    };
    let format = if photo.format == RAW {
        say!("Raw ({type})", r#type = photo.item.kind().to_uppercase())
    } else {
        photo.format.to_owned()
    };
    Ok(vec![
        said(say!("Format"), format),
        fact(say!("Pixels"), size.as_ref().map(size_text).map(text)),
        fact(
            say!("Megapixels"),
            (millions >= 0.1).then(|| Value::Number(js::round(millions * 10.0) / 10.0)),
        ),
        said(say!("Stored"), stored_text(look.orientation)),
        said(say!("Colors"), colors),
        fact(say!("Density"), density),
    ])
}

/// How the picture lies in the file when it isn't upright there. It is turned by this number of EXIF when it is shown.
fn stored_text(orientation: f64) -> String {
    if orientation.fract() != 0.0 {
        return String::new();
    }
    match glint_num::saturating_u32(orientation) {
        2 => say!("Mirrored"),
        3 => say!("Upside down"),
        4 => say!("Upside down and mirrored"),
        5 | 7 => say!("On its side and mirrored"),
        6 | 8 => say!("On its side"),
        _ => String::new(),
    }
}

fn word_facts(photo: &Photo, answers: &Answers<'_>) -> Done<Vec<Fact>> {
    let brief = |places| answers.text(places).map(|text| short(&text));
    let rating = answers.number(&answers::RATING)?.filter(|rating| *rating > 0.0);
    let mut author = answers.text(&answers::AUTHOR)?;
    if author.is_empty() {
        author = answers.text(&answers::AUTHOR_OF_WINDOWS)?;
    }
    let mut facts = vec![
        said(say!("Title"), brief(&answers::TITLE)?),
        said(say!("Subject"), brief(&answers::SUBJECT)?),
        said(say!("Description"), brief(&answers::DESCRIPTION)?),
        said(say!("Comment"), brief(&answers::COMMENT)?),
        said(
            say!("Keywords"),
            short(&with_commas(&answers.text(&answers::KEYWORDS)?)),
        ),
        said(say!("People"), brief(&answers::PEOPLE)?),
        said(say!("Author"), author),
        said(say!("Copyright"), brief(&answers::COPYRIGHT)?),
        said(say!("Edited by"), answers.text(&answers::EDITOR)?),
        said(say!("Document"), brief(&answers::DOCUMENT)?),
        fact(
            say!("Rating"),
            rating.map(|rating| text(say!("{n} of 5 stars", n = rating))),
        ),
    ];
    let own = photo.texts.iter().map(|(name, text)| said(name.clone(), short(text)));
    facts.extend(own);
    Ok(facts)
}

/// Windows writes keywords into EXIF with semicolons.
fn with_commas(keywords: &str) -> String {
    let mut words = keywords.split(';');
    let first = words.next().unwrap_or_default().to_owned();
    words.fold(first, |all, word| {
        format!("{all}, {}", word.trim_start_matches(glint_plugin::letters::is_space))
    })
}

fn other_facts(photo: &Photo, answers: &Answers<'_>, rest: &[&Property]) -> Done<Vec<Fact>> {
    let exif = &photo.said.exif;
    let small = exif.first().and_then(|exif| exif.small.as_ref());
    let notes = exif
        .iter()
        .find_map(|exif| exif.shot.as_ref()?.entries.get(&shot::NOTES));
    let sized = |size: f64| (size != 0.0).then_some(Value::Size(size));
    let mut facts = vec![
        fact(
            say!("Small picture"),
            number_in(small, LENGTH_OF_SMALL)?.and_then(sized),
        ),
        fact(
            say!("Notes of the camera"),
            notes.and_then(|notes| sized(nearest_f64(notes.length))),
        ),
        said(say!("Number of the photo"), answers.text(&answers::ID)?),
        said(say!("Name of the raw file"), answers.text(&answers::RAW_NAME)?),
    ];
    facts.extend(merged(rest));
    facts.push(fact(
        say!("Parts that can't be read here"),
        sized(nearest_f64(photo.unread)),
    ));
    Ok(facts)
}

/// Properties with names that a person can read. Those with the same name are one, as the steps of a history.
fn merged(properties: &[&Property]) -> Vec<Fact> {
    let (mut names, mut values): (Vec<&str>, HashMap<&str, Vec<&str>>) = (Vec::new(), HashMap::new());
    for own in properties {
        let all = values.entry(&own.name).or_insert_with(|| {
            names.push(&own.name);
            Vec::new()
        });
        all.extend(own.values.iter().map(String::as_str));
    }
    let facts = names.into_iter().map(|name| {
        let values = values.get(name).map(|values| values.join(", "));
        said(plain_name(name), short(&values.unwrap_or_default()))
    });
    facts.collect()
}

/// `xmpMM:History/stEvt:softwareAgent` as "History, software agent".
fn plain_name(name: &str) -> String {
    let parts = name.split('/').map(|part| {
        // What stands behind the last `:` of a line.
        let line = part
            .split(['\n', '\r', '\u{2028}', '\u{2029}'])
            .next()
            .unwrap_or_default();
        let own = line.rfind(':').and_then(|at| part.get(at + 1..)).unwrap_or(part);
        let mut words = words_in(own);
        if words.is_empty() {
            words.push(part);
        }
        let words = words.into_iter().map(|word| {
            let mut letters = word.chars();
            let is_named = letters.next().is_some_and(is_capital) && letters.next().is_some_and(is_small);
            if is_named { word.to_lowercase() } else { word.to_owned() }
        });
        words.collect::<Vec<String>>().join(" ")
    });
    let plain = parts.collect::<Vec<String>>().join(", ");
    let mut letters = plain.chars();
    match letters.next() {
        Some(first) if first.len_utf16() == 1 => first.to_uppercase().chain(letters).collect(),
        _ => plain,
    }
}

/// The words in a name that is written as one: `GPSLatitudeRef2` has "GPS", "Latitude", "Ref" and "2".
fn words_in(name: &str) -> Vec<&str> {
    let letters: Vec<(usize, char)> = name.char_indices().collect();
    let run = |from: usize, is_in: fn(char) -> bool| {
        let rest = letters.get(from..).unwrap_or_default();
        from + rest.iter().take_while(|(_, letter)| is_in(*letter)).count()
    };
    let is_digit = |letter: char| letter.is_ascii_digit();
    let (mut words, mut at) = (Vec::new(), 0);
    while at < letters.len() {
        let capitals = run(at, is_capital);
        let small = run(capitals, is_small);
        // The last capital before small letters begins the next word.
        let end = match (capitals - at, small - capitals) {
            (0, 0) => run(at, is_case_free).max(run(at, is_digit)),
            (0 | 1, 1..) => small,
            (_, 0) => capitals,
            _ => capitals - 1,
        };
        if end > at {
            let place = |number: usize| letters.get(number).map_or(name.len(), |(place, _)| *place);
            words.extend(name.get(place(at)..place(end)));
        }
        at = end.max(at + 1);
    }
    words
}

fn short(text: &str) -> String {
    if js::length(text) > LONGEST {
        format!("{}…", js::first(text, LONGEST))
    } else {
        text.to_owned()
    }
}
