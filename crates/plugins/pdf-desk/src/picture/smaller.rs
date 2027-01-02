//! Pictures of a PDF with fewer pixels, and packed more tightly.

use super::encoded;
use super::jpeg::{bare_jpeg, jpeg_in};
use crate::bytes::part;
use crate::pdf::drawn::Drawn;
use crate::pdf::filters::unpack;
use crate::pdf::objects::place_in;
use crate::pdf::source::Source;
use crate::pdf::stream::Stream;
use crate::pdf::value::{Dict, Name, Value, name, number_in, numbers_in, stream_in, value_in};
use glint_num::nearest_f64;
use glint_plugin::fault::{Done, Fault};
use glint_plugin::js;
use glint_plugin::picture::Picture;

/// How the pictures are to be.
#[derive(Clone, Copy, Debug)]
pub struct Wishes {
    /// How many pixels are to be left for each inch on the page.
    pub density: f64,
    /// How good the pictures are to be, from 0 to 100.
    pub quality: f64,
}

/// A picture of a PDF as Glint can take it.
pub struct Plain {
    /// The picture.
    pub picture: Picture,
    width: usize,
    height: usize,
    /// How many values each pixel has: 1 for grey, 3 for a color.
    colors: u8,
}

/// The most bytes that Glint takes of a picture.
const MOST_BYTES: u64 = 64 << 20;

/// With more of its pixels left than this part, a picture stays as large as it is. It would get blurred for little.
const WORTH_SCALING: f64 = 0.8;

/// A picture is only taken if it has this part of its bytes at most. Each time that it is packed anew, it loses something.
const WORTH_TAKING: f64 = 0.9;

/// The picture in `stream` as `wishes` say, where it is `drawn` as large as this. There is nothing if it isn't worth it.
pub fn smaller_picture(stream: &Stream, drawn: Option<&Drawn>, wishes: Wishes) -> Done<Option<Stream>> {
    let Some(plain) = plain_in(stream)? else {
        return Ok(None);
    };
    let needed = drawn.map_or(1.0, |drawn| {
        let (across, up) = (
            drawn.width / nearest_f64(plain.width),
            drawn.height / nearest_f64(plain.height),
        );
        across.max(up) * wishes.density / 72.0
    });
    let size = |pixels: usize| js::round(nearest_f64(pixels) * needed).max(1.0);
    let scaled = if needed < WORTH_SCALING {
        plain.picture.resize(size(plain.width), size(plain.height))
    } else {
        plain.picture
    };
    let bytes = match encoded(&scaled, "jpeg", wishes.quality) {
        Ok(bytes) => bytes,
        Err(Fault::Stopped) => return Err(Fault::Stopped),
        // One that Glint can't read stays as it is.
        Err(_) => return Ok(None),
    };
    let Some(jpeg) = jpeg_in(&Source::of_bytes(&*bytes))? else {
        return Ok(None);
    };
    if nearest_f64(bytes.len()) > nearest_f64(stream.size()?) * WORTH_TAKING {
        return Ok(None);
    }
    let space = if jpeg.components == plain.colors {
        stream.dict.value("ColorSpace")
    } else {
        name(if jpeg.components == 1 {
            "DeviceGray"
        } else {
            "DeviceRGB"
        })
    };
    let changes = Dict::with([
        ("Width", Value::Number(nearest_f64(jpeg.width))),
        ("Height", Value::Number(nearest_f64(jpeg.height))),
        ("ColorSpace", space),
        ("BitsPerComponent", Value::Number(8.0)),
        ("Filter", name("DCTDecode")),
        ("DecodeParms", Value::Null),
        ("Decode", Value::Null),
    ]);
    Ok(Some(Stream::of(stream.dict.and(&changes), bytes)))
}

/// The picture in `stream`, if it is one that nothing is lost of when its values are taken as grey, or as red, green and blue.
pub fn plain_in(stream: &Stream) -> Done<Option<Plain>> {
    let dict = &stream.dict;
    let colors = match colors_in(dict)? {
        Some(1.0) => 1,
        Some(3.0) => 3,
        _ => return Ok(None),
    };
    if !has_plain_values(dict)? || stream.size()? > MOST_BYTES {
        return Ok(None);
    }
    let (bytes, left) = unpack(stream, None)?;
    if let Some(first) = left.first() {
        let jpeg = if first.is("DCTDecode") {
            jpeg_in(&Source::of_bytes(&*bytes))?
        } else {
            None
        };
        let is_mixed = number_in(first.options.as_ref(), "ColorTransform")? != Some(0.0);
        let own = jpeg.filter(|jpeg| jpeg.components == colors && is_mixed);
        return Ok(own.map(|jpeg| Plain {
            picture: Picture::of_bytes(bare_jpeg(&bytes)),
            width: jpeg.width,
            height: jpeg.height,
            colors,
        }));
    }
    let side = |key: &str| number_in(Some(dict), key).map(|side| side.and_then(place_in).unwrap_or(0));
    let (width, height) = (side("Width")?, side("Height")?);
    let count = width.saturating_mul(height);
    let is_whole = number_in(Some(dict), "BitsPerComponent")? == Some(8.0)
        && bytes.len() >= count.saturating_mul(usize::from(colors));
    if count == 0 || !is_whole || count as u64 > MOST_BYTES / 4 {
        return Ok(None);
    }
    let (Ok(across), Ok(down)) = (u32::try_from(width), u32::try_from(height)) else {
        return Ok(None);
    };
    Ok(Some(Plain {
        picture: Picture::of_pixels(four_each(&bytes, count, usize::from(colors)), across, down)?,
        width,
        height,
        colors,
    }))
}

/// How many values a pixel has, for a kind of color that JPEG and the pixels of a screen know.
fn colors_in(dict: &Dict) -> Done<Option<f64>> {
    let space = value_in(Some(dict), "ColorSpace")?;
    let (kind, about) = match &space {
        Value::List(all) => {
            let own = |at: usize| all.get(at).map_or(Ok(Value::Null), Value::resolved);
            (own(0)?, own(1)?)
        }
        one => (one.clone(), Value::Null),
    };
    let Value::Name(kind) = kind else { return Ok(None) };
    // This one is described in a profile.
    if *kind == *b"ICCBased" {
        return match about {
            Value::Stream(about) => number_in(Some(&about.dict), "N"),
            _ => Ok(None),
        };
    }
    Ok(count_of(&kind))
}

/// How many values a pixel has in the kinds of color that a picture can go through JPEG with.
fn count_of(kind: &Name) -> Option<f64> {
    match &**kind {
        b"DeviceGray" | b"G" | b"CalGray" => Some(1.0),
        b"DeviceRGB" | b"RGB" | b"CalRGB" => Some(3.0),
        _ => None,
    }
}

/// Whether the values of a picture are its colors and nothing else, so that a small change to them does no harm.
fn has_plain_values(dict: &Dict) -> Done<bool> {
    // With a list as its mask, pixels of a certain color are left out. Next to those of a JPEG there would be a rim.
    if matches!(value_in(Some(dict), "Mask")?, Value::List(_)) {
        return Ok(false);
    }
    // Here the colors are mixed already with those of the ground.
    if stream_in(Some(dict), "SMask")?.is_some_and(|mask| mask.dict.has("Matte")) {
        return Ok(false);
    }
    let decode = numbers_in(Some(dict), "Decode")?;
    let usual = [0.0_f64, 1.0].iter().cycle();
    Ok(decode.iter().zip(usual).all(|(own, usual)| (own - usual) == 0.0))
}

/// The pixels as Glint has them: red, green, blue, and how solid each is.
fn four_each(bytes: &[u8], count: usize, colors: usize) -> Vec<u8> {
    let mut four = Vec::with_capacity(count * 4);
    for pixel in part(bytes, 0, count * colors).chunks_exact(colors) {
        match pixel {
            [red, green, blue] => four.extend([*red, *green, *blue, 255]),
            [grey, ..] => four.extend([*grey, *grey, *grey, 255]),
            [] => {}
        }
    }
    four
}
