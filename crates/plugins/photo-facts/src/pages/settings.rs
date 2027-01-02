//! How a photo was taken, in the words of photographers.

use super::groups::{Fact, fact, text};
use crate::photo::answers::{self, Answers, Places};
use crate::photo::camera::{aperture_of, aperture_text, iso_of, time_of, time_text};
use glint_plugin::fault::Done;
use glint_plugin::{format, js, say};

/// What stands for a distance that has no end.
const ENDLESS: f64 = 4_294_967_295.0;

/// What is usual has no word, and isn't shown.
fn program(number: u32) -> String {
    match number {
        1 => say!("Manual"),
        2 => say!("Program automatic"),
        3 => say!("Aperture priority"),
        4 => say!("Shutter priority"),
        5 => say!("Creative"),
        6 => say!("Action"),
        7 => say!("Portrait"),
        8 => say!("Landscape"),
        _ => String::new(),
    }
}

fn mode(number: u32) -> String {
    match number {
        1 => say!("Set by hand"),
        2 => say!("One of a series"),
        _ => String::new(),
    }
}

fn metering(number: u32) -> String {
    match number {
        1 => say!("Average"),
        2 => say!("Center-weighted"),
        3 => say!("Spot"),
        4 => say!("Several spots"),
        5 => say!("Matrix"),
        6 => say!("Part of the picture"),
        _ => String::new(),
    }
}

fn scene(number: u32) -> String {
    match number {
        1 => say!("Landscape"),
        2 => say!("Portrait"),
        3 => say!("Night"),
        _ => String::new(),
    }
}

fn light(number: u32) -> String {
    match number {
        1 => say!("Daylight"),
        2 => say!("Fluorescent lamp"),
        3 => say!("Light bulb"),
        4 => say!("Flash"),
        9 => say!("Fine weather"),
        10 => say!("Cloudy"),
        11 => say!("Shade"),
        _ => String::new(),
    }
}

fn white_balance(number: u32) -> String {
    if number == 1 {
        say!("Set by hand")
    } else {
        String::new()
    }
}

fn strength(number: u32) -> String {
    match number {
        1 => say!("Low"),
        2 => say!("High"),
        _ => String::new(),
    }
}

/// All of them that a photo says.
pub fn setting_facts(answers: &Answers<'_>) -> Done<Vec<Fact>> {
    // The word for the number that EXIF has for a choice of the camera.
    let chosen = |places: &Places, word: fn(u32) -> String| -> Done<String> {
        let number = answers
            .number(places)?
            .filter(|number| number.fract() == 0.0 && (0.0..100.0).contains(number));
        Ok(word(number.map_or(0, glint_num::saturating_u32)))
    };
    let correction = answers
        .number(&answers::CORRECTION)?
        .filter(|correction| *correction != 0.0);
    let correction = correction.map(|correction| {
        let sign = if correction > 0.0 { "+" } else { "" };
        format!("{sign}{} EV", format::number(correction, 1))
    });
    let zoom = answers.number(&answers::ZOOM)?.filter(|zoom| *zoom > 1.0);
    Ok(vec![
        fact(say!("Exposure time"), time_of(answers)?.map(time_text).map(text)),
        fact(say!("Aperture"), aperture_of(answers)?.map(aperture_text).map(text)),
        fact(say!("ISO"), iso_of(answers)?.map(js::text).map(text)),
        fact(say!("Focal length"), Some(text(focal_text(answers)?))),
        fact(say!("Exposure correction"), correction.map(text)),
        fact(say!("Program"), Some(text(chosen(&answers::PROGRAM, program)?))),
        fact(say!("Exposure"), Some(text(chosen(&answers::MODE, mode)?))),
        fact(say!("Metering"), Some(text(chosen(&answers::METERING, metering)?))),
        fact(say!("Flash"), Some(text(flash_text(answers.number(&answers::FLASH)?)))),
        fact(say!("Light"), Some(text(chosen(&answers::LIGHT, light)?))),
        fact(
            say!("White balance"),
            Some(text(chosen(&answers::WHITE_BALANCE, white_balance)?)),
        ),
        fact(say!("Scene"), Some(text(chosen(&answers::SCENE, scene)?))),
        fact(say!("Contrast"), Some(text(chosen(&answers::CONTRAST, strength)?))),
        fact(say!("Saturation"), Some(text(chosen(&answers::SATURATION, strength)?))),
        fact(say!("Sharpness"), Some(text(chosen(&answers::SHARPNESS, strength)?))),
        fact(
            say!("Distance"),
            distance_text(answers.number(&answers::DISTANCE)?).map(text),
        ),
        fact(
            say!("Digital zoom"),
            zoom.map(|zoom| text(format!("{}×", format::number(zoom, 1)))),
        ),
        fact(
            say!("Temperature"),
            answers
                .number(&answers::TEMPERATURE)?
                .map(|number| text(with_unit(number, "°C"))),
        ),
        fact(
            say!("Water depth"),
            answers
                .number(&answers::WATER_DEPTH)?
                .map(|number| text(with_unit(number, "m"))),
        ),
    ])
}

/// Each bit of the number says something. The first is whether it fired, and the sixth that there is none.
fn flash_text(flash: Option<f64>) -> String {
    let Some(flash) = flash.map(js::to_uint32).filter(|flash| flash & 32 == 0) else {
        return String::new();
    };
    if flash & 1 == 1 {
        say!("Fired")
    } else {
        say!("Did not fire")
    }
}

/// The focal length, and the one that shows as much on a camera with a sensor as large as film was.
fn focal_text(answers: &Answers<'_>) -> Done<String> {
    let Some(length) = answers.number(&answers::FOCAL_LENGTH)?.filter(|length| *length != 0.0) else {
        return Ok(String::new());
    };
    let own = format::number(length, 1);
    let full = answers.number(&answers::FOCAL_LENGTH_FULL)?.filter(|full| *full != 0.0);
    Ok(match full.filter(|full| (js::round(length) - full).abs() > 0.0) {
        Some(full) => say!("{n} mm (as {m} mm in full frame)", n = own, m = format::number(full, 0)),
        None => format!("{own} mm"),
    })
}

fn distance_text(distance: Option<f64>) -> Option<String> {
    let distance = distance.filter(|distance| *distance != 0.0)?;
    Some(if distance.to_bits() == ENDLESS.to_bits() {
        say!("Endless")
    } else {
        with_unit(distance, "m")
    })
}

fn with_unit(number: f64, unit: &str) -> String {
    format!("{} {unit}", format::number(number, 1))
}
