//! The pictures of a plugin: where one comes from, and what is done with it before anybody sees it.
//!
//! A plugin only says what is to be done, as in `{"file": "C:\\cat.jpg", "changed": 0, "steps": [{"fit": [200, 300]}]}`.
//! Glint does it (`glint_core::plugins::pictures`), so that a photo of fifty megapixels never goes to the plugin and back,
//! and a page of a thousand pictures decodes those that are in sight.

use super::look::{Look, Sign, WrittenDrawn};
use crate::num::{nearest_f32, saturating_i32, saturating_u32};
use serde::Deserialize;
use std::fmt;
use std::ops::Range;
use std::sync::Arc;

/// The most pixels that a picture has, before and after each of its steps: as many as the largest photos of phones.
pub const MOST_PIXELS: u64 = 200 << 20;

/// The most steps of a picture, with those of the pictures that are put over it.
const MOST_STEPS: usize = 200;

/// A picture, and what is to be done with it.
#[derive(Debug, Clone, PartialEq)]
pub struct Picture {
    /// Where it comes from.
    pub from: Source,
    /// What is done with it, one after another.
    pub steps: Vec<Step>,
}

/// Where a picture comes from.
#[derive(Debug, Clone, PartialEq)]
pub enum Source {
    /// What there is to see in a file.
    Item(Seen),
    /// A file's bytes, as they would be on a drive: PNG, JPEG, WebP, GIF, BMP or SVG.
    File(Bytes),
    /// Its pixels, row by row, each its red, green, blue and alpha.
    Pixels {
        /// `width` × `height` × 4 bytes.
        bytes: Bytes,
        /// How large it is.
        size: Size,
    },
    /// Glint's own window in a look. Only the window draws it, and as large as there is room.
    Look(Look),
    /// Something that can be stuck on that. The window draws it too.
    Sign(Sign),
}

/// What there is to see in a file.
#[derive(Debug, Clone, PartialEq)]
pub struct Seen {
    /// Where the file is.
    pub path: String,
    /// When it was changed, in milliseconds since 1970, as far as the plugin knows. What it wrote anew is another picture.
    pub changed: i64,
    /// Which page of a document, counted from 1.
    pub page: Option<u32>,
    /// How many seconds into a video.
    pub second: Option<f64>,
}

/// How large a picture is, in pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Size {
    /// How many there are in a row.
    pub width: u32,
    /// How many rows there are.
    pub height: u32,
}

/// Something that is done with a picture.
#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    /// It gets smaller, so that it is within this size. One that is within it already stays as it is.
    Fit(Size),
    /// It gets this size, whatever that does to its shape.
    Resize(Size),
    /// This part of it is left.
    Crop {
        /// Where it begins from the left.
        x: u32,
        /// Where it begins from the top.
        y: u32,
        /// How large it is.
        size: Size,
    },
    /// It is turned to the right by so many quarters: 1, 2 or 3.
    Turn(u8),
    /// It is mirrored.
    Flip(Flip),
    /// Its light and its colors change, each by a part from -1 to 1.
    Adjust {
        /// How bright it is.
        brightness: f32,
        /// How far bright and dark are from each other.
        contrast: f32,
        /// How strong its colors are.
        saturation: f32,
    },
    /// Its edges get clearer, by a part from 0 to 1.
    Sharpen(f32),
    /// It is in the middle of a ground of this size and color, and what is past that is gone.
    On(Size, [u8; 3]),
    /// Another picture is put over it.
    Put {
        /// The other one.
        picture: Box<Picture>,
        /// Where that begins from the left. It can begin outside.
        x: i32,
        /// Where it begins from the top.
        y: i32,
        /// How solid it is, from 0 to 1.
        solid: f32,
    },
}

/// Which way a picture is mirrored.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum Flip {
    /// Its left is its right.
    #[serde(rename = "sideways")]
    Sideways,
    /// Its top is its bottom.
    #[serde(rename = "upside down")]
    UpsideDown,
}

impl Size {
    /// How many pixels there are.
    #[must_use]
    pub fn pixels(self) -> u64 {
        u64::from(self.width) * u64::from(self.height)
    }

    /// The size of what has this one at the scale 1, at another `scale`. There is always a pixel of it.
    #[must_use]
    pub fn scaled(self, scale: f64) -> Self {
        let side = |side: u32| saturating_u32((f64::from(side) * scale).round()).max(1);
        Self {
            width: side(self.width),
            height: side(self.height),
        }
    }

    /// The size of a picture of this one that is made smaller to be within `most`. It keeps its shape, and is never larger
    /// than it was.
    #[must_use]
    pub fn within(self, most: Self) -> Self {
        let [width, height] = [self.width, self.height].map(f64::from);
        let part = (f64::from(most.width) / width).min(f64::from(most.height) / height);
        self.scaled(part.min(1.0))
    }

    /// What is left of a picture of this size of the part that begins at `x` and `y` and is `size`: where it begins, and
    /// how large it is. There is always a pixel of it.
    #[must_use]
    pub fn part(self, x: u32, y: u32, size: Self) -> (u32, u32, Self) {
        let left = |from: u32, wanted: u32, all: u32| {
            let from = from.min(all.saturating_sub(1));
            (from, wanted.clamp(1, (all - from).max(1)))
        };
        let (x, width) = left(x, size.width, self.width);
        let (y, height) = left(y, size.height, self.height);
        (x, y, Self { width, height })
    }
}

impl Step {
    /// How large a picture of this `size` is after it.
    #[must_use]
    pub fn size(&self, size: Size) -> Size {
        match self {
            Self::Fit(most) => size.within(*most),
            Self::Resize(size) | Self::On(size, _) => *size,
            Self::Crop { x, y, size: part } => size.part(*x, *y, *part).2,
            Self::Turn(quarters) if quarters % 2 == 1 => Size {
                width: size.height,
                height: size.width,
            },
            Self::Turn(_) | Self::Flip(_) | Self::Adjust { .. } | Self::Sharpen(_) | Self::Put { .. } => size,
        }
    }
}

impl Source {
    /// Whether Glint's window draws it, and there are no pixels of it.
    #[must_use]
    pub const fn is_drawn(&self) -> bool {
        matches!(self, Self::Look(_) | Self::Sign(_))
    }
}

impl Picture {
    /// How large it is after all its steps, when what it comes from has this `size`.
    #[must_use]
    pub fn size(&self, size: Size) -> Size {
        self.steps.iter().fold(size, |size, step| step.size(size))
    }

    /// The files that there is something to see of in it.
    pub fn files(&self) -> impl Iterator<Item = &str> {
        let mut left = vec![self];
        std::iter::from_fn(move || {
            loop {
                let picture = left.pop()?;
                left.extend(picture.steps.iter().filter_map(|step| match step {
                    Step::Put { picture, .. } => Some(&**picture),
                    _ => None,
                }));
                if let Source::Item(seen) = &picture.from {
                    return Some(seen.path.as_str());
                }
            }
        })
    }
}

/// A part of the bytes that came with a message.
#[derive(Clone, PartialEq, Eq)]
pub struct Bytes {
    all: Arc<[u8]>,
    part: Range<usize>,
}

impl Bytes {
    /// The part of `all` that is as long as `length` and begins at `from`, if there is one.
    fn of(all: &Arc<[u8]>, (from, length): (usize, usize)) -> Option<Self> {
        let part = from..from.checked_add(length)?;
        all.get(part.clone()).filter(|bytes| !bytes.is_empty())?;
        Some(Self { all: all.clone(), part })
    }

    /// The bytes.
    #[must_use]
    pub fn get(&self) -> &[u8] {
        // The part is inside: `of` looked.
        self.all.get(self.part.clone()).unwrap_or_default()
    }
}

impl From<Vec<u8>> for Bytes {
    fn from(bytes: Vec<u8>) -> Self {
        Self {
            part: 0..bytes.len(),
            all: bytes.into(),
        }
    }
}

/// Without the bytes, which may be a whole photo.
impl fmt::Debug for Bytes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Bytes({:?})", self.part)
    }
}

/// A picture as a plugin writes it.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Written {
    /// The file it is of.
    file: Option<String>,
    #[serde(default)]
    changed: i64,
    page: Option<u32>,
    at: Option<f64>,
    /// Or where it begins in the bytes, and how many it has.
    bytes: Option<(usize, usize)>,
    /// Both of them for a picture that comes as pixels.
    width: Option<u32>,
    height: Option<u32>,
    /// Or what Glint's window draws.
    #[serde(flatten)]
    drawn: WrittenDrawn,
    #[serde(default)]
    steps: Vec<WrittenStep>,
}

/// A step as a plugin writes it.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum WrittenStep {
    Fit(f64, f64),
    Resize(f64, f64),
    Crop(f64, f64, f64, f64),
    Turn(u32),
    Flip(Flip),
    Adjust(f64, f64, f64),
    Sharpen(f64),
    On(f64, f64, String),
    Put(Box<Written>, f64, f64, f64),
}

impl Written {
    /// The picture it is. `bytes` came with it.
    ///
    /// # Errors
    ///
    /// What isn't as a picture has it, for who wrote the plugin.
    pub fn read(self, bytes: &Arc<[u8]>) -> Result<Picture, String> {
        self.read_with(bytes, &mut { MOST_STEPS })
    }

    /// [`Self::read`] when there can be `left` more steps.
    ///
    /// # Errors
    ///
    /// As [`Self::read`].
    fn read_with(self, bytes: &Arc<[u8]>, left: &mut usize) -> Result<Picture, String> {
        if let Some(from) = self.drawn.read()? {
            let is_alone = self.file.is_none() && self.bytes.is_none() && self.steps.is_empty();
            let alone = is_alone.then(|| Picture { from, steps: vec![] });
            return alone.ok_or_else(|| "what `looks` draws can only be shown".into());
        }
        let from = match (self.file, self.bytes) {
            (Some(path), None) => Source::Item(Seen {
                path,
                changed: self.changed,
                page: self.page,
                second: self.at,
            }),
            (None, Some(part)) => {
                let (from, length) = part;
                let all = bytes.len();
                let bytes = Bytes::of(bytes, part)
                    .ok_or_else(|| format!("{length} bytes from {from} on, and {all} came with the page"))?;
                match (self.width, self.height) {
                    (Some(width), Some(height)) => {
                        let size = Size { width, height };
                        if size.pixels().checked_mul(4) != u64::try_from(length).ok() {
                            return Err(format!("{length} bytes for {width} × {height} pixels of 4 bytes"));
                        }
                        Source::Pixels { bytes, size }
                    }
                    (None, None) => Source::File(bytes),
                    _ => return Err("`width` and `height` go together".into()),
                }
            }
            _ => return Err("a picture has either a `file` or `bytes`".into()),
        };
        let mut steps = Vec::with_capacity(self.steps.len().min(MOST_STEPS));
        for step in self.steps {
            *left = left.checked_sub(1).ok_or_else(|| format!("over {MOST_STEPS} steps"))?;
            steps.push(step.read(bytes, left)?);
        }
        Ok(Picture { from, steps })
    }
}

impl WrittenStep {
    /// The step it is, when there can be `left` more. `bytes` came with the picture.
    ///
    /// # Errors
    ///
    /// What isn't as a step has it.
    fn read(self, bytes: &Arc<[u8]>, left: &mut usize) -> Result<Step, String> {
        // What is given from -100 to 100, or from 0.
        let part = |percent: f64| nearest_f32((percent / 100.0).clamp(-1.0, 1.0));
        Ok(match self {
            Self::Fit(width, height) => Step::Fit(Size {
                width: side(width)?,
                height: side(height)?,
            }),
            Self::Resize(width, height) => Step::Resize(whole(width, height)?),
            Self::Crop(x, y, width, height) => Step::Crop {
                x: saturating_u32(x.round()),
                y: saturating_u32(y.round()),
                size: Size {
                    width: side(width)?,
                    height: side(height)?,
                },
            },
            Self::Turn(degrees) => match degrees {
                0 | 90 | 180 | 270 => Step::Turn(u8::try_from(degrees / 90).unwrap_or_default()),
                _ => {
                    return Err(format!(
                        "it can be turned by 90, 180 or 270 degrees, and not by {degrees}"
                    ));
                }
            },
            Self::Flip(way) => Step::Flip(way),
            Self::Adjust(brightness, contrast, saturation) => Step::Adjust {
                brightness: part(brightness),
                contrast: part(contrast),
                saturation: part(saturation),
            },
            Self::Sharpen(amount) => Step::Sharpen(part(amount).max(0.0)),
            Self::On(width, height, color) => {
                let color = read_color(&color).ok_or_else(|| format!("“{color}” is no color such as #1d4ed8"))?;
                Step::On(whole(width, height)?, color)
            }
            Self::Put(picture, x, y, solid) => Step::Put {
                picture: Box::new(picture.read_with(bytes, left)?),
                x: saturating_i32(x.round()),
                y: saturating_i32(y.round()),
                solid: part(solid).max(0.0),
            },
        })
    }
}

/// `length` as one side of a picture.
///
/// # Errors
///
/// When there is no such picture.
fn side(length: f64) -> Result<u32, String> {
    if length > 0.0 {
        Ok(saturating_u32(length.round()).max(1))
    } else {
        Err(format!("no picture has a side of {length} pixels"))
    }
}

/// The size of a picture that is `width` and `height`.
///
/// # Errors
///
/// When there is none, or it is too large.
fn whole(width: f64, height: f64) -> Result<Size, String> {
    let size = Size {
        width: side(width)?,
        height: side(height)?,
    };
    if size.pixels() > MOST_PIXELS {
        return Err(format!("{width} × {height} pixels are over {MOST_PIXELS}"));
    }
    Ok(size)
}

/// The red, green and blue of a color such as `#1d4ed8`.
fn read_color(color: &str) -> Option<[u8; 3]> {
    let digits = color.strip_prefix('#').filter(|digits| digits.len() == 6)?;
    let number = u32::from_str_radix(digits, 16).ok()?;
    // `from_str_radix` takes a sign too.
    let is_color = digits.bytes().all(|b| b.is_ascii_hexdigit());
    let [_, red, green, blue] = number.to_be_bytes();
    is_color.then_some([red, green, blue])
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value as Json, json};

    /// The picture that `json` is, where the bytes are 0 to 39.
    ///
    /// # Errors
    ///
    /// As [`Written::read`], and when it isn't even written as one.
    fn read(json: Json) -> Result<Picture, String> {
        let written: Written = serde_json::from_value(json).map_err(|error| error.to_string())?;
        written.read(&(0..40).collect())
    }

    fn size(width: u32, height: u32) -> Size {
        Size { width, height }
    }

    /// The steps of a picture that is written with `steps`.
    fn steps(steps: &Json) -> Vec<Step> {
        read(json!({"file": "a.png", "steps": steps})).expect("a picture").steps
    }

    #[test]
    fn a_picture_is_of_a_file_or_a_part_of_the_bytes_that_came_with_it() {
        let of_file = read(json!({"file": "C:\\a.pdf", "changed": 5, "page": 2})).expect("a picture");
        assert_eq!(
            of_file.from,
            Source::Item(Seen {
                path: "C:\\a.pdf".into(),
                changed: 5,
                page: Some(2),
                second: None
            })
        );
        let Source::File(part) = read(json!({"bytes": [4, 3]})).expect("a picture").from else {
            panic!("it is a file's bytes")
        };
        assert_eq!(part.get(), &[4, 5, 6]);
        let pixels = read(json!({"bytes": [8, 32], "width": 4, "height": 2})).expect("a picture");
        assert!(
            matches!(&pixels.from, Source::Pixels { bytes, size } if bytes.get().len() == 32 && size.pixels() == 8)
        );
        for (wrong, said) in [
            (
                json!({"bytes": [4, 37]}),
                "37 bytes from 4 on, and 40 came with the page",
            ),
            (json!({"bytes": [4, 0]}), "0 bytes from 4 on, and 40 came with the page"),
            (
                json!({"bytes": [usize::MAX, 5]}),
                "5 bytes from 18446744073709551615 on, and 40 came with the page",
            ),
            (
                json!({"bytes": [0, 40], "width": 4, "height": 2}),
                "40 bytes for 4 × 2 pixels of 4 bytes",
            ),
            (
                json!({"bytes": [0, 40], "width": u32::MAX, "height": u32::MAX}),
                "40 bytes for 4294967295 × 4294967295 pixels of 4 bytes",
            ),
            (
                json!({"bytes": [0, 40], "width": 10}),
                "`width` and `height` go together",
            ),
            (json!({}), "a picture has either a `file` or `bytes`"),
            (
                json!({"file": "a.png", "bytes": [0, 4]}),
                "a picture has either a `file` or `bytes`",
            ),
        ] {
            assert_eq!(read(wrong.clone()), Err(said.to_owned()), "{wrong}");
        }
    }

    #[test]
    fn each_step_is_read_as_it_was_meant() {
        let read = steps(&json!([
            {"fit": [200.4, 300]},
            {"resize": [0.2, 10]},
            {"crop": [1, 2, 3, 4]},
            {"turn": 270},
            {"flip": "upside down"},
            {"adjust": [50, -100, 900]},
            {"sharpen": 20},
            {"on": [100, 50, "#1D4ed8"]},
            {"put": [{"file": "b.png", "steps": [{"turn": 90}]}, -5.4, 7, 50]},
        ]));
        let expected = [
            Step::Fit(size(200, 300)),
            Step::Resize(size(1, 10)),
            Step::Crop {
                x: 1,
                y: 2,
                size: size(3, 4),
            },
            Step::Turn(3),
            Step::Flip(Flip::UpsideDown),
            Step::Adjust {
                brightness: 0.5,
                contrast: -1.0,
                saturation: 1.0,
            },
            Step::Sharpen(0.2),
            Step::On(size(100, 50), [0x1d, 0x4e, 0xd8]),
            Step::Put {
                picture: Box::new(Picture {
                    from: Source::Item(Seen {
                        path: "b.png".into(),
                        changed: 0,
                        page: None,
                        second: None,
                    }),
                    steps: vec![Step::Turn(1)],
                }),
                x: -5,
                y: 7,
                solid: 0.5,
            },
        ];
        assert_eq!(read, expected);
    }

    #[test]
    fn a_step_that_cannot_be_done_is_refused() {
        for (step, said) in [
            (json!({"fit": [0, 5]}), "no picture has a side of 0 pixels"),
            (json!({"resize": [-5, 5]}), "no picture has a side of -5 pixels"),
            (
                json!({"on": [100_000, 100_000, "#ffffff"]}),
                "100000 × 100000 pixels are over 209715200",
            ),
            (json!({"on": [1, 1, "white"]}), "“white” is no color such as #1d4ed8"),
            (
                json!({"on": [1, 1, "#+12345"]}),
                "“#+12345” is no color such as #1d4ed8",
            ),
            (
                json!({"turn": 45}),
                "it can be turned by 90, 180 or 270 degrees, and not by 45",
            ),
        ] {
            assert_eq!(
                read(json!({"file": "a.png", "steps": [step]})),
                Err(said.to_owned()),
                "{step}"
            );
        }
        assert!(read(json!({"file": "a.png", "steps": [{"blur": 5}]})).is_err());
        // Those of the pictures that are put over it count as well.
        let many = |count: usize| json!(vec![json!({"turn": 90}); count]);
        let put = |count: usize| json!([{"put": [{"file": "b.png", "steps": many(count)}, 0, 0, 100]}]);
        assert!(read(json!({"file": "a.png", "steps": put(MOST_STEPS - 1)})).is_ok());
        assert_eq!(
            read(json!({"file": "a.png", "steps": put(MOST_STEPS)})),
            Err("over 200 steps".to_owned())
        );
    }

    #[test]
    fn a_picture_has_the_size_that_its_steps_give_it() {
        let after = |of: Json| {
            let picture = read(json!({"file": "a.png", "steps": of})).expect("a picture");
            let Size { width, height } = picture.size(size(4000, 3000));
            (width, height)
        };
        assert_eq!(after(json!([])), (4000, 3000));
        assert_eq!(after(json!([{"fit": [200, 300]}])), (200, 150));
        assert_eq!(
            after(json!([{"fit": [9000, 9000]}])),
            (4000, 3000),
            "it never gets larger"
        );
        assert_eq!(after(json!([{"fit": [9000, 1]}])), (1, 1), "nor is it ever nothing");
        assert_eq!(after(json!([{"resize": [10, 9000]}])), (10, 9000));
        assert_eq!(after(json!([{"turn": 90}, {"flip": "sideways"}])), (3000, 4000));
        assert_eq!(after(json!([{"turn": 180}])), (4000, 3000));
        assert_eq!(
            after(json!([{"crop": [3900, 0, 500, 500]}])),
            (100, 500),
            "what is past it isn't there"
        );
        assert_eq!(after(json!([{"crop": [5000, 5000, 5, 5]}])), (1, 1));
        assert_eq!(after(json!([{"on": [50, 60, "#000000"]}])), (50, 60));
    }

    #[test]
    fn a_picture_names_each_file_that_is_in_it() {
        let picture = read(json!({"file": "a.png", "steps": [
            {"put": [{"file": "b.png", "steps": [{"put": [{"file": "c.png"}, 0, 0, 100]}]}, 0, 0, 100]},
            {"put": [{"bytes": [0, 4]}, 0, 0, 100]},
            {"put": [{"file": "d.png"}, 0, 0, 100]},
        ]}))
        .expect("a picture");
        let mut files: Vec<_> = picture.files().collect();
        files.sort_unstable();
        assert_eq!(files, ["a.png", "b.png", "c.png", "d.png"]);
    }
}
