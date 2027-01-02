//! Pictures as a PDF has them. A JPEG and most PNGs go in as they are, so that nothing of them is lost.

use super::encoded;
use super::jpeg::jpeg_in;
use super::png::{Png, png_in};
use crate::bytes::part;
use crate::pdf::draft::Draft;
use crate::pdf::filters::{deflated, inflated, packed, with_png_filters, without_png_filters};
use crate::pdf::source::Source;
use crate::pdf::stream::{Body, Stream};
use crate::pdf::value::{Dict, Ref, Value, list, name, text};
use glint_num::nearest_f64;
use glint_plugin::fault::{Done, Fault};
use glint_plugin::files::Item;
use glint_plugin::{say, threads};
use std::sync::Arc;

/// A picture that is in a draft.
pub struct Embedded {
    /// Its object.
    pub reference: Ref,
    /// How many pixels it is wide, as they are stored.
    pub width: usize,
    /// How many it is high.
    pub height: usize,
    /// How it has to be turned to be upright: from 1 to 8, as in EXIF.
    pub orientation: u8,
    /// Pixels in an inch, when it says so.
    pub density: Option<f64>,
}

/// The most pixels of a picture that is unpacked here, or written without any loss.
const MOST_EXACT: u64 = 16 << 20;

/// How much larger a picture without loss may be than a JPEG of it. That of a drawing is smaller, and of a photo far larger.
const WORTH: f64 = 1.5;

/// How good a JPEG is that is made of another kind of picture, and a PNG, which loses nothing anyway.
const QUALITY: f64 = 90.0;
const USUAL_QUALITY: f64 = 85.0;

/// What so many values for each pixel are in PDF, and in a profile.
const fn space_of(count: usize) -> (&'static str, &'static [u8]) {
    match count {
        1 => ("DeviceGray", b"GRAY"),
        4 => ("DeviceCMYK", b"CMYK"),
        _ => ("DeviceRGB", b"RGB "),
    }
}

/// Puts the picture in a file into `draft`.
pub fn embed(item: &Item, draft: &Draft) -> Done<Embedded> {
    let source = Source::of(item, 0);
    if let Some(own) = embed_jpeg(&source, draft)? {
        return Ok(own);
    }
    if let Some(own) = embed_png(&source, draft)? {
        return Ok(own);
    }
    let picture = item.picture();
    let (width, height) = threads::here()?.does(move || async move { picture.size().await })?;
    // Where one can see through it, there is the white of the paper.
    let picture = item.picture().on(width, height, "#ffffff");
    let jpeg = encoded(&picture, "jpeg", QUALITY)?;
    let png = if width * height <= nearest_f64(MOST_EXACT) {
        Some(encoded(&picture, "png", USUAL_QUALITY)?)
    } else {
        None
    };
    let is_worth_it = |png: &Vec<u8>| nearest_f64(png.len()) < nearest_f64(jpeg.len()) * WORTH;
    let made = match png.filter(is_worth_it) {
        Some(png) => embed_png(&Source::of_bytes(png), draft)?,
        None => embed_jpeg(&Source::of_bytes(jpeg), draft)?,
    };
    made.ok_or_else(|| Fault::said(say!("“{name}” can't be read", name = &item.name)))
}

/// All bytes of a file.
struct Whole(Arc<Source>);

impl Body for Whole {
    fn size(&self) -> Done<u64> {
        Ok(self.0.size)
    }

    fn parts(&self, each: &mut dyn FnMut(&[u8]) -> Done) -> Done {
        self.0.parts(0, self.0.size, &mut |part| each(part).map(|()| true))
    }
}

fn embed_jpeg(source: &Arc<Source>, draft: &Draft) -> Done<Option<Embedded>> {
    let Some(jpeg) = jpeg_in(source)? else {
        return Ok(None);
    };
    let space = colors_of(usize::from(jpeg.components), jpeg.profile, draft);
    let mut dict = dict_of_image(jpeg.width, jpeg.height, 8, space);
    dict.set("Filter", name("DCTDecode"));
    if jpeg.is_inverted {
        let turned = [1.0, 0.0, 1.0, 0.0, 1.0, 0.0, 1.0, 0.0].map(Value::Number);
        dict.set("Decode", list(turned.to_vec()));
    }
    Ok(Some(Embedded {
        reference: draft.add(Value::Stream(Stream::with(dict, Whole(Arc::clone(source))))),
        width: jpeg.width,
        height: jpeg.height,
        orientation: jpeg.orientation,
        density: jpeg.density,
    }))
}

/// Pieces of a file, one behind the other.
struct Pieces {
    source: Arc<Source>,
    pieces: Vec<(u64, u64)>,
}

impl Body for Pieces {
    fn size(&self) -> Done<u64> {
        Ok(self.pieces.iter().map(|(_, length)| length).sum())
    }

    fn parts(&self, each: &mut dyn FnMut(&[u8]) -> Done) -> Done {
        for (at, length) in &self.pieces {
            self.source.parts(*at, *length, &mut |part| each(part).map(|()| true))?;
        }
        Ok(())
    }
}

fn embed_png(source: &Arc<Source>, draft: &Draft) -> Done<Option<Embedded>> {
    let Some(mut png) = png_in(source)? else {
        return Ok(None);
    };
    if png.is_see_through && png.width as u64 * png.height as u64 > MOST_EXACT {
        return Ok(None);
    }
    let colors = if png.is_see_through {
        png.channels - 1
    } else {
        png.channels
    };
    let space = colors_of(colors, std::mem::take(&mut png.profile), draft);
    let space = png.palette.take().map_or(space, indexed);
    let mut dict = dict_of_image(png.width, png.height, png.bits, space);
    dict.set("Filter", name("FlateDecode"));
    // PDF has the filters of PNG for the rows of a picture.
    dict.set(
        "DecodeParms",
        Value::Dict(Dict::with([
            ("Predictor", Value::Number(15.0)),
            ("Colors", Value::Number(nearest_f64(colors))),
            ("BitsPerComponent", Value::Number(f64::from(png.bits))),
            ("Columns", Value::Number(nearest_f64(png.width))),
        ])),
    );
    let pieces = Pieces {
        source: Arc::clone(source),
        pieces: std::mem::take(&mut png.pieces),
    };
    let image = if png.is_see_through {
        let rows = inflated(&Stream::with(Dict::default(), pieces).bytes()?);
        with_mask(dict, &png, &rows, draft)
    } else {
        Stream::with(dict, pieces)
    };
    Ok(Some(Embedded {
        reference: draft.add(Value::Stream(image)),
        width: png.width,
        height: png.height,
        orientation: 1,
        density: png.density,
    }))
}

/// The image `dict` for the unpacked `rows` of a PNG that has a value for how solid each pixel is. Those are another image.
fn with_mask(mut dict: Dict, png: &Png, rows: &[u8], draft: &Draft) -> Stream {
    let bytes = usize::from(png.bits / 8);
    let (pixel, colors) = (png.channels * bytes, (png.channels - 1) * bytes);
    let count = png.width * png.height;
    let plain = without_png_filters(rows, png.width * pixel, pixel);
    // A picture that is cut off has nothing in its last rows.
    let (mut kept, mut solid) = (vec![0; count * colors], vec![0; count * bytes]);
    let both = kept.chunks_exact_mut(colors).zip(solid.chunks_exact_mut(bytes));
    for (own, (kept, solid)) in plain.chunks(pixel).zip(both) {
        let (color, rest) = own.split_at(colors.min(own.len()));
        kept.iter_mut().zip(color).for_each(|(to, from)| *to = *from);
        solid.iter_mut().zip(rest).for_each(|(to, from)| *to = *from);
    }
    if solid.iter().any(|byte| *byte != 255) {
        let mask = dict_of_image(png.width, png.height, png.bits, name("DeviceGray"));
        dict.set("SMask", draft.added(Value::Stream(packed(mask, solid))));
    }
    // The program that wrote it has chosen the best filter for each row, and that is as good without these values.
    let width = png.width * pixel + 1;
    let filters = (0..png.height).map(|row| part(rows, row * width, row * width + 1).first().copied().unwrap_or(0));
    let filters: Vec<u8> = filters.collect();
    Stream::of(
        dict,
        deflated(&with_png_filters(&kept, png.width * colors, colors, &filters)),
    )
}

fn dict_of_image(width: usize, height: usize, bits: u8, space: Value) -> Dict {
    Dict::with([
        ("Type", name("XObject")),
        ("Subtype", name("Image")),
        ("Width", Value::Number(nearest_f64(width))),
        ("Height", Value::Number(nearest_f64(height))),
        ("BitsPerComponent", Value::Number(f64::from(bits))),
        ("ColorSpace", space),
    ])
}

fn indexed(palette: Vec<u8>) -> Value {
    let last = Value::Number(nearest_f64(palette.len()) / 3.0 - 1.0);
    list(vec![name("Indexed"), name("DeviceRGB"), last, text(palette)])
}

/// What so many values for each pixel mean: exactly what the profile says, or the usual colors when it is for others.
fn colors_of(count: usize, profile: Vec<u8>, draft: &Draft) -> Value {
    let (plain, in_profile) = space_of(count);
    if part(&profile, 16, 20) != in_profile {
        return name(plain);
    }
    let dict = Dict::with([("N", Value::Number(nearest_f64(count))), ("Alternate", name(plain))]);
    let stream = draft.added(Value::Stream(packed(dict, profile)));
    list(vec![name("ICCBased"), stream])
}
