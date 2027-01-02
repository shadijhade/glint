//! What the tags of a file say, and what they tell about the one who made it.

use crate::clip::{Clip, Kind, Stream, tag};
use glint_plugin::page::Cell;
use glint_plugin::{js, say, sentence};

/// What can be told about the one who made a file, in the order in which it is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Tale {
    /// Where it was made.
    Place,
    /// With what.
    Device,
    /// By whom.
    Person,
    /// When.
    Time,
}

/// What a tag says to a person.
#[derive(Debug, Clone, PartialEq)]
pub struct Tag {
    /// What it is called.
    pub name: String,
    /// What it says.
    pub value: Value,
    /// What that tells about the one who made the file.
    pub tells: Option<Tale>,
}

/// What a tag says.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    /// A text, as it stands there.
    Text(String),
    /// A moment, in milliseconds since 1970.
    Moment(f64),
}

impl From<&Value> for Cell {
    fn from(value: &Value) -> Self {
        match value {
            Value::Text(text) => text.into(),
            Value::Moment(moment) => Self::date(*moment),
        }
    }
}

/// What the usual tags are called here, and what they tell.
fn known(name: &str) -> Option<(&'static str, Option<Tale>)> {
    Some(match name {
        "title" => (sentence!("Title"), None),
        "artist" => (sentence!("Artist"), Some(Tale::Person)),
        "album_artist" => (sentence!("Artist of the album"), Some(Tale::Person)),
        "composer" => (sentence!("Composer"), Some(Tale::Person)),
        "author" => (sentence!("Author"), Some(Tale::Person)),
        "copyright" => (sentence!("Copyright"), Some(Tale::Person)),
        "album" => (sentence!("Album"), None),
        "track" => (sentence!("Number on the album"), None),
        "genre" => (sentence!("Genre"), None),
        "comment" => (sentence!("Comment"), None),
        "description" => (sentence!("Description"), None),
        "date" => (sentence!("Date"), Some(Tale::Time)),
        "creation_time" | "creationdate" => (sentence!("Made at"), Some(Tale::Time)),
        "location" | "location.iso6709" | "location.name" => (sentence!("Place"), Some(Tale::Place)),
        "make" | "manufacturer" => (sentence!("Maker of the device"), Some(Tale::Device)),
        "model" => (sentence!("Device"), Some(Tale::Device)),
        "software" | "firmware" | "encoder" => (sentence!("Program"), None),
        "timecode" => (sentence!("Time code"), None),
        _ => return None,
    })
}

/// Whether what is called `name` is written for programs.
fn is_technical(name: &str) -> bool {
    let counts = name
        .strip_prefix("number_of_")
        .or_else(|| name.strip_prefix("_statistics_"));
    let is_count = counts
        .is_some_and(|rest| !rest.is_empty() && rest.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_'));
    is_count
        || matches!(
            name,
            "major_brand"
                | "minor_version"
                | "compatible_brands"
                | "handler_name"
                | "vendor_id"
                | "language"
                | "filename"
                | "mimetype"
                | "duration"
                | "bps"
        )
}

/// What the tags of a clip and of its streams say to a person. The name of a stream isn't among them.
#[must_use]
pub fn tags_of(clip: &Clip) -> Vec<Tag> {
    let of_streams = clip.streams.iter().filter(|stream| stream.kind() != Kind::Cover);
    let of_streams = of_streams
        .flat_map(|stream| &stream.of().tags)
        .filter(|(name, _)| !name.eq_ignore_ascii_case("title") && !name.eq_ignore_ascii_case("encoder"));
    let mut found: Vec<Tag> = Vec::new();
    for (long, text) in clip.tags.iter().chain(of_streams) {
        let name = short_name(long);
        if is_technical(&name) || text.is_empty() {
            continue;
        }
        let tag = tag_of(name, text);
        // Many are there more than once: in English besides, or for each stream.
        match found
            .iter_mut()
            .find(|had| had.name == tag.name && had.value == tag.value)
        {
            Some(had) => *had = tag,
            None => found.push(tag),
        }
    }
    found
}

/// What a tag is called without the maker of the phone and the language: `com.apple.quicktime.model`, `location-eng`.
fn short_name(name: &str) -> String {
    let name = name.to_lowercase();
    let short = ["com.apple.quicktime.", "com.android."]
        .iter()
        .find_map(|maker| name.strip_prefix(maker));
    let short = short.unwrap_or(&name);
    let without = short
        .rsplit_once('-')
        .filter(|(_, language)| language.len() == 3 && language.bytes().all(|letter| letter.is_ascii_lowercase()));
    without.map_or(short, |(short, _)| short).to_owned()
}

fn tag_of(name: String, text: &str) -> Tag {
    let (known, tells) = known(&name).unzip();
    let tells = tells.flatten();
    Tag {
        name: known.map_or(name, |known| say!(known)),
        value: value_of(text, tells),
        tells,
    }
}

/// A place as maps take it, "52.5163, 13.3777", and a moment as the person's region writes it. All else stays as it is.
fn value_of(text: &str, tells: Option<Tale>) -> Value {
    match tells {
        Some(Tale::Place) => place_in(text).map_or_else(|| Value::Text(text.to_owned()), Value::Text),
        // A day alone is no moment.
        Some(Tale::Time) if text.contains('T') => {
            js::date(text).map_or_else(|| Value::Text(text.to_owned()), Value::Moment)
        }
        _ => Value::Text(text.to_owned()),
    }
}

/// The place in a text that begins like "+52.5163+013.3777".
fn place_in(text: &str) -> Option<String> {
    /// So many digits behind a sign and some after a point, and the rest.
    fn degrees(text: &str, digits: usize) -> Option<(f64, &str)> {
        let count = |text: &str| text.bytes().take_while(u8::is_ascii_digit).count();
        let unsigned = text.strip_prefix(['+', '-'])?;
        let whole = unsigned.get(..digits).filter(|whole| count(whole) == digits)?;
        let rest = unsigned.get(digits..)?;
        let part = rest.strip_prefix('.').map_or(0, count);
        let length = 1 + whole.len() + if part > 0 { 1 + part } else { 0 };
        let (number, rest) = text.split_at_checked(length)?;
        Some((js::number(number), rest))
    }
    let (latitude, rest) = degrees(text, 2)?;
    let (longitude, _) = degrees(rest, 3)?;
    Some(format!("{}, {}", js::text(latitude), js::text(longitude)))
}

/// Whether a stream is what a camera writes all along: where it is, how it moves. DJI's stands among the subtitles.
#[must_use]
pub fn is_of_camera(stream: &Stream) -> bool {
    match stream {
        Stream::Other(Kind::Subtitle, of) => tag(&of.tags, "handler_name").is_some_and(|name| name.contains("DJI")),
        Stream::Other(Kind::Data, of) => {
            matches!(&*of.codec, "gpmd" | "mebx" | "camm" | "rtmd" | "djmd" | "dbgi")
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_is_written_as_maps_take_it() {
        for (text, place) in [
            ("+52.5163+013.3777/", Some("52.5163, 13.3777")),
            ("-33.8568+151.2153+004.000/", Some("-33.8568, 151.2153")),
            ("+00-000", Some("0, 0")),
            ("+5+013", None),
            ("+52.5163", None),
            ("Berlin", None),
            ("+4852.50+00217.40/", None),
        ] {
            assert_eq!(place_in(text).as_deref(), place, "{text}");
        }
    }

    #[test]
    fn a_name_goes_without_the_maker_and_the_language() {
        for (long, short) in [
            ("com.apple.quicktime.location.ISO6709", "location.iso6709"),
            ("com.android.Manufacturer", "manufacturer"),
            ("location-eng", "location"),
            ("ARTIST", "artist"),
            ("x-abcd", "x-abcd"),
        ] {
            assert_eq!(short_name(long), short);
        }
        assert!(is_technical("number_of_bytes") && is_technical("_statistics_tags") && !is_technical("number_of_"));
    }
}
