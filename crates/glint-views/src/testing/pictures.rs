//! Pictures made byte by byte, for the tests of what reads them, and a stand-in for stet, which draws EPS files.

use crate::components::preview::sources::Drawable;
use glint_core::postscript;
use glint_core::thumbs::Pixels;
use glint_model::num::saturating_u32;
use image::{DynamicImage, Rgb, RgbImage, Rgba, RgbaImage};
use std::io::Cursor;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

/// An AVIF of 48 x 32 pixels, which the core reads with or without Windows' codec for it.
pub const AVIF: &[u8] = include_bytes!("../../../glint-core/src/avif/fixtures/quarters.avif");

/// A stand-in for stet. Every drawing is 300 x 150 points, and white.
#[derive(Default)]
pub struct Stet {
    installed: AtomicBool,
    fails: Mutex<Option<fn() -> postscript::Error>>,
    small: Mutex<Option<(u32, u32)>>,
    asked: Mutex<Vec<u32>>,
}

impl Stet {
    /// It is installed from now on.
    pub fn install(&self) {
        self.installed.store(true, Ordering::SeqCst);
    }

    /// A drawing, when it is installed.
    #[must_use]
    pub fn open(self: &Arc<Self>) -> Option<Box<dyn Drawable>> {
        self.installed.load(Ordering::SeqCst).then(|| self.drawing())
    }

    #[must_use]
    pub fn drawing(self: &Arc<Self>) -> Box<dyn Drawable> {
        Box::new(Eps(self.clone()))
    }

    /// It can't draw anything from now on, and this is why.
    pub fn fail(&self, why: fn() -> postscript::Error) {
        *self.fails.lock().unwrap_or_else(PoisonError::into_inner) = Some(why);
    }

    /// The files have a small picture of this size saved in them.
    pub fn save_small(&self, size: Option<(u32, u32)>) {
        *self.small.lock().unwrap_or_else(PoisonError::into_inner) = size;
    }

    /// How wide it was asked to draw since the last look, in pixels.
    #[must_use]
    pub fn asked(&self) -> Vec<u32> {
        std::mem::take(&mut *self.asked.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

struct Eps(Arc<Stet>);

impl Eps {
    fn white(width: u32, height: u32) -> Pixels {
        Pixels {
            width,
            height,
            bgra: vec![255; width as usize * height as usize * 4],
        }
    }
}

impl Drawable for Eps {
    fn size(&self) -> (f64, f64) {
        (300., 150.)
    }

    fn drawn(&self, scale: f64, _: &dyn Fn() -> bool) -> Result<Pixels, postscript::Error> {
        let pixels = |points: f64| saturating_u32((points * scale).round());
        let (width, height) = (pixels(self.size().0), pixels(self.size().1));
        self.0.asked.lock().unwrap_or_else(PoisonError::into_inner).push(width);
        match *self.0.fails.lock().unwrap_or_else(PoisonError::into_inner) {
            Some(why) => Err(why()),
            None => Ok(Self::white(width, height)),
        }
    }

    fn small(&self) -> Option<Pixels> {
        let small = *self.0.small.lock().unwrap_or_else(PoisonError::into_inner);
        small.map(|(width, height)| Self::white(width, height))
    }
}

/// A PNG of `width` x `height` whose pixels have the red, green, blue and opacity that `color` gives for their place.
#[must_use]
pub fn png(width: u32, height: u32, color: impl Fn(u32, u32) -> [u8; 4]) -> Vec<u8> {
    let picture = RgbaImage::from_fn(width, height, |x, y| Rgba(color(x, y)));
    let mut bytes = Cursor::new(Vec::new());
    picture
        .write_to(&mut bytes, image::ImageFormat::Png)
        .expect("the picture is encoded");
    bytes.into_inner()
}

/// A picture of `width` x `height` in one color, as a file of each kind that is read here, with the kind's name. A
/// pixmap (PNM) is written here: `image` writes one with a header of another kind (PAM), which no file type here is.
#[must_use]
pub fn of_every_kind(width: u32, height: u32) -> Vec<(&'static str, Vec<u8>)> {
    use image::ImageFormat as Kind;
    let picture = DynamicImage::ImageRgb8(RgbImage::from_pixel(width, height, Rgb([200, 30, 30])));
    let written_of = |picture: &DynamicImage, kind| {
        let mut file = Cursor::new(Vec::new());
        picture
            .write_to(&mut file, kind)
            .expect("a picture of this kind is written");
        file.into_inner()
    };
    let written = |kind| written_of(&picture, kind);
    // An icon's pixels each have an opacity, which a JPEG's can't have.
    let with_opacity = DynamicImage::ImageRgba8(picture.to_rgba8());
    let icon = written_of(&with_opacity, Kind::Ico);
    // A pointer is laid out as an icon is, and says where it points where that says how many colors it has.
    let mut pointer = icon.clone();
    pointer[2] = 2;
    pointer[10..14].copy_from_slice(&[3, 0, 2, 0]);
    let mut pixmap = format!("P6\n{width} {height}\n255\n").into_bytes();
    pixmap.extend_from_slice(picture.as_bytes());
    vec![
        ("png", written(Kind::Png)),
        ("jpg", written(Kind::Jpeg)),
        ("bmp", written(Kind::Bmp)),
        ("tif", written(Kind::Tiff)),
        ("ico", icon),
        ("cur", pointer),
        ("gif", written(Kind::Gif)),
        ("webp", written(Kind::WebP)),
        ("ppm", pixmap),
    ]
}

/// A gzip file that holds `bytes` as they are, none of them packed.
#[must_use]
pub fn gzip(bytes: &[u8]) -> Vec<u8> {
    let mut file = vec![0x1F, 0x8B, 8, 0, 0, 0, 0, 0, 0, 0xFF];
    let blocks = bytes.chunks(usize::from(u16::MAX));
    let last = blocks.len().saturating_sub(1);
    for (n, block) in blocks.enumerate() {
        file.push(u8::from(n == last));
        let len = u16::try_from(block.len()).unwrap();
        file.extend_from_slice(&len.to_le_bytes());
        file.extend_from_slice(&(!len).to_le_bytes());
        file.extend_from_slice(block);
    }
    file.extend_from_slice(&crc32(bytes).to_le_bytes());
    file.extend_from_slice(&u32::try_from(bytes.len()).unwrap().to_le_bytes());
    file
}

/// The checksum that gzip and zip files have of what is in them.
fn crc32(bytes: &[u8]) -> u32 {
    !bytes.iter().fold(u32::MAX, |sum, byte| {
        (0..8).fold(sum ^ u32::from(*byte), |sum, _| {
            (sum >> 1) ^ (0xEDB8_8320 & (sum & 1).wrapping_neg())
        })
    })
}

/// A zip file that holds the one file `name`, none of its `bytes` packed: the pictures of a document are in one.
#[must_use]
pub fn zip(name: &str, bytes: &[u8]) -> Vec<u8> {
    let size = u32::try_from(bytes.len()).unwrap().to_le_bytes();
    let name_size = u16::try_from(name.len()).unwrap().to_le_bytes();
    // What both of its headers say: version 2.0, no flags, nothing packed, 1 January 1980.
    let facts = [
        &[20, 0, 0, 0, 0, 0, 0, 0, 0x21, 0][..],
        &crc32(bytes).to_le_bytes(),
        &size,
        &size,
        &name_size,
        &[0, 0],
    ]
    .concat();
    let local = [&b"PK\x03\x04"[..], &facts, name.as_bytes(), bytes].concat();
    let central = [&b"PK\x01\x02\x14\0"[..], &facts, &[0; 14], name.as_bytes()].concat();
    let end = [
        &b"PK\x05\x06\0\0\0\0\x01\0\x01\0"[..],
        &u32::try_from(central.len()).unwrap().to_le_bytes(),
        &u32::try_from(local.len()).unwrap().to_le_bytes(),
        &[0, 0],
    ]
    .concat();
    [local, central, end].concat()
}

/// A Photoshop document of `width` x `height` in one color. `flattened` is whether it says that it was saved with the
/// picture its layers make.
#[must_use]
pub fn psd(width: u32, height: u32, color: [u8; 3], flattened: bool) -> Vec<u8> {
    let version = [0, 0, 0, 1, u8::from(flattened), 0, 0, 0, 0, 0];
    let resources = [&b"8BIM\x04\x21\0\0\0\0\0\x09"[..], &version].concat();
    let pixels = (width * height) as usize;
    [
        // Version 1 and three channels of 8 bits, which are red, green and blue.
        &b"8BPS\0\x01\0\0\0\0\0\0\0\x03"[..],
        &height.to_be_bytes(),
        &width.to_be_bytes(),
        &[0, 8, 0, 3],
        // No palette, the resources and no layers. Then the rows, not packed.
        &[0; 4],
        &u32::try_from(resources.len()).unwrap().to_be_bytes(),
        &resources,
        &[0; 4],
        &[0, 0],
        &color.map(|channel| vec![channel; pixels]).concat(),
    ]
    .concat()
}

/// A GIF of `frames` black frames, each `frame` pixels wide and high, on a canvas of `canvas`, with `tail` before
/// its end.
#[must_use]
pub fn gif(canvas: (u16, u16), frame: (u16, u16), frames: usize, tail: &[u8]) -> Vec<u8> {
    let mut gif = b"GIF89a".to_vec();
    gif.extend_from_slice(&canvas.0.to_le_bytes());
    gif.extend_from_slice(&canvas.1.to_le_bytes());
    // A global color table of two colors, black and white.
    gif.extend_from_slice(&[0x80, 0, 0, 0, 0, 0, 255, 255, 255]);
    let data = lzw_of_black(usize::from(frame.0) * usize::from(frame.1));
    for _ in 0..frames {
        // A graphic control extension (10 ms), then the image descriptor at the canvas' corner.
        gif.extend_from_slice(&[0x21, 0xF9, 0x04, 0x00, 0x01, 0x00, 0x00, 0x00, 0x2C, 0, 0, 0, 0]);
        gif.extend_from_slice(&frame.0.to_le_bytes());
        gif.extend_from_slice(&frame.1.to_le_bytes());
        // No local color table, then the LZW data's code size and its sub-blocks.
        gif.extend_from_slice(&[0x00, 0x02]);
        for block in data.chunks(255) {
            gif.push(u8::try_from(block.len()).unwrap());
            gif.extend_from_slice(block);
        }
        gif.push(0);
    }
    gif.extend_from_slice(tail);
    gif.push(0x3B);
    gif
}

/// LZW data with a 2-bit code size for `pixels` pixels of color 0. Each code adds one pixel to the last until
/// the table is full, and the longest is then repeated, so a frame of millions of pixels is a few kilobytes.
fn lzw_of_black(pixels: usize) -> Vec<u8> {
    let (mut out, mut held, mut count) = (Vec::new(), 0u64, 0u32);
    let mut put = |code: usize, width: u32| {
        held |= u64::try_from(code).unwrap() << count;
        count += width;
        while count >= 8 {
            out.push(held.to_le_bytes()[0]);
            held >>= 8;
            count -= 8;
        }
    };
    // Clear (4), then one pixel. From then on code `c` (6 and up) is `c - 4` pixels, and each code read adds the
    // next to the table.
    let (mut width, mut next, mut left) = (3, 6, pixels - 1);
    put(4, width);
    put(0, width);
    while left > 0 {
        let longest = if next < 4096 { next } else { 4095 };
        let (code, run) = match left {
            _ if left >= longest - 4 => (longest, longest - 4),
            1 => (0, 1),
            _ => (left + 4, left),
        };
        put(code, width);
        left -= run;
        if next < 4096 {
            next += 1;
            if next == 1 << width && width < 12 {
                width += 1;
            }
        }
    }
    // End (5), and the last bits.
    put(5, width);
    put(0, 7);
    out
}

/// An animated WebP of `frames` frames of one lossless pixel each, on a canvas of `canvas`.
#[must_use]
pub fn webp(canvas: (u32, u32), frames: usize) -> Vec<u8> {
    fn chunk(out: &mut Vec<u8>, fourcc: [u8; 4], payload: &[u8]) {
        out.extend_from_slice(&fourcc);
        out.extend_from_slice(&u32::try_from(payload.len()).unwrap().to_le_bytes());
        out.extend_from_slice(payload);
        if payload.len() % 2 == 1 {
            out.push(0);
        }
    }
    let three = |n: u32| n.to_le_bytes()[..3].to_vec();
    let mut body = b"WEBP".to_vec();
    // The animation flag, then the canvas' width and height less one.
    let mut header = vec![0x02, 0, 0, 0];
    header.extend(three(canvas.0 - 1));
    header.extend(three(canvas.1 - 1));
    chunk(&mut body, *b"VP8X", &header);
    chunk(&mut body, *b"ANIM", &[0; 6]);
    // A 1 x 1 lossless image with no transform, no color cache and five codes of one symbol each.
    let mut pixel = Vec::new();
    chunk(&mut pixel, *b"VP8L", &[0x2F, 0, 0, 0, 0, 0x88, 0x88, 0x08]);
    for _ in 0..frames {
        // At the canvas' corner, 1 x 1, for 100 ms.
        let mut frame = vec![0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 100, 0, 0, 0];
        frame.extend_from_slice(&pixel);
        chunk(&mut body, *b"ANMF", &frame);
    }
    let mut webp = b"RIFF".to_vec();
    webp.extend_from_slice(&u32::try_from(body.len()).unwrap().to_le_bytes());
    webp.extend_from_slice(&body);
    webp
}
