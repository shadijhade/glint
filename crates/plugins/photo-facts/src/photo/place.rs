//! Where a photo was taken.

use super::directories::{Directory, first_numbers_in, number_in};
use super::exif::exif_text;
use super::found::Said;
use super::xmp::Property;
use glint_plugin::fault::Done;
use glint_plugin::js;
use glint_plugin::letters::is_space;

/// A place on the earth, in degrees.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    /// To the north.
    pub latitude: f64,
    /// To the east.
    pub longitude: f64,
}

/// The numbers of what EXIF says about it.
pub mod tags {
    /// On which side of the equator it is.
    pub const LATITUDE_SIDE: u16 = 1;
    /// How far from there.
    pub const LATITUDE: u16 = 2;
    /// On which side of Greenwich.
    pub const LONGITUDE_SIDE: u16 = 3;
    /// How far from there.
    pub const LONGITUDE: u16 = 4;
    /// Whether it is above or below the sea.
    pub const HEIGHT_SIDE: u16 = 5;
    /// How far.
    pub const HEIGHT: u16 = 6;
    /// The time of the satellites.
    pub const TIME: u16 = 7;
    /// What the speed is counted in.
    pub const SPEED_UNIT: u16 = 12;
    /// How fast the camera moved.
    pub const SPEED: u16 = 13;
    /// Where it looked.
    pub const DIRECTION: u16 = 17;
    /// The day of the satellites.
    pub const DATE: u16 = 29;
}

/// The place that EXIF names, or else XMP.
pub fn place_of(said: &Said, properties: &[Property]) -> Done<Option<Place>> {
    for exif in &said.exif {
        let own = exif.place.as_ref();
        let latitude = degrees_in(own, tags::LATITUDE, tags::LATITUDE_SIDE)?;
        let found = real(latitude, degrees_in(own, tags::LONGITUDE, tags::LONGITUDE_SIDE)?);
        if found.is_some() {
            return Ok(found);
        }
    }
    let in_xmp = |names: &[&str]| {
        let own = properties.iter().filter(|own| names.contains(&&*own.name));
        degrees_of(own.flat_map(|own| &own.values).next().map_or("", String::as_str))
    };
    // Drones write it into their own part, and the one name with a letter too many is theirs.
    Ok(real(
        in_xmp(&["exif:GPSLatitude", "drone-dji:GpsLatitude"]),
        in_xmp(&["exif:GPSLongitude", "drone-dji:GpsLongitude", "drone-dji:GpsLongtitude"]),
    ))
}

/// A phone that didn't know where it was can write zeros, or numbers that no place has.
fn real(latitude: f64, longitude: f64) -> Option<Place> {
    let is_place = latitude.abs() <= 90.0 && longitude.abs() <= 180.0 && (latitude != 0.0 || longitude != 0.0);
    is_place.then_some(Place { latitude, longitude })
}

/// Degrees, minutes and seconds, together with the side of the earth that another entry names.
fn degrees_in(place: Option<&Directory>, tag: u16, side: u16) -> Done<f64> {
    let parts = first_numbers_in(place, tag, 3)?;
    Ok(on_side(together(&parts), &exif_text(place, side)?))
}

/// The same from a text: "52,30.978N" as XMP has it, or "+52.5163".
fn degrees_of(text: &str) -> f64 {
    let is_side = |sign: char| matches!(sign.to_ascii_uppercase(), 'N' | 'S' | 'E' | 'W');
    let side = text.chars().last();
    let digits = match side.filter(|side| is_side(*side)) {
        Some(side) => text.strip_suffix(side).unwrap_or(text).trim_end_matches(is_space),
        None => text,
    };
    let parts: Vec<f64> = digits.split(',').map(js::number).collect();
    on_side(together(&parts), &side.map(String::from).unwrap_or_default())
}

/// Some cameras write only the degrees, or no seconds, and 0 / 0 for the rest.
fn together(parts: &[f64]) -> f64 {
    let part = |at: usize| parts.get(at).copied().filter(|part| !part.is_nan()).unwrap_or(0.0);
    parts.first().copied().unwrap_or(f64::NAN) + part(1) / 60.0 + part(2) / 3600.0
}

fn on_side(degrees: f64, side: &str) -> f64 {
    if side.starts_with(['S', 's', 'W', 'w']) {
        -degrees.abs()
    } else {
        degrees
    }
}

/// How far above the sea it was, in meters.
pub fn height_in(place: Option<&Directory>) -> Done<Option<f64>> {
    let height = number_in(place, tags::HEIGHT)?;
    let is_below = number_in(place, tags::HEIGHT_SIDE)?.is_some_and(|side| (side - 1.0).abs() < f64::EPSILON);
    Ok(height.map(|height| if is_below && height != 0.0 { -height } else { height }))
}

/// The place as maps and other programs read it, with a point in any region.
#[must_use]
pub fn coordinates(place: &Place, digits: usize) -> String {
    format!(
        "{}, {}",
        js::fixed(place.latitude, digits),
        js::fixed(place.longitude, digits)
    )
}

/// Where OpenStreetMap shows the place, with a sign on it.
#[must_use]
pub fn map_of(place: &Place) -> String {
    let (north, east) = (js::fixed(place.latitude, 6), js::fixed(place.longitude, 6));
    format!("https://www.openstreetmap.org/?mlat={north}&mlon={east}#map=16/{north}/{east}")
}
