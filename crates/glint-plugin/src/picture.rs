//! Pictures. Glint reads, changes and writes them: here is only what is to be done with one, so that a plugin can go on
//! with a photo of 50 megapixels as with a small one.

use super::fault::{Done, Fault};
use super::now::{ask, begin};
use serde_json::{Map, Value as Json, json};
use std::sync::Arc;

/// A picture: where it comes from, and what is done with it one after another.
#[derive(Debug, Clone, PartialEq)]
pub struct Picture {
    from: From,
    steps: Vec<Step>,
}

/// Where a picture comes from.
#[derive(Debug, Clone, PartialEq)]
enum From {
    /// A file, with when it was changed: what was written anew is another picture. `which` says what is seen of it, where
    /// there is more than one thing.
    File {
        path: String,
        changed: Option<f64>,
        which: Option<Which>,
    },
    /// The bytes of a file, or pixels with a width and a height: four bytes each, red, green, blue and how solid.
    Data { data: Arc<[u8]>, size: Option<(u32, u32)> },
}

/// What is seen of a file that has more than one picture.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Which {
    /// The page of a document with this number, from 1 on.
    Page(u32),
    /// A video after so many seconds.
    Moment(f64),
}

#[derive(Debug, Clone, PartialEq)]
enum Step {
    Plain(Json),
    Put(Box<Picture>, f64, f64, f64),
}

/// The pixels of a picture.
#[derive(Debug, Clone, PartialEq)]
pub struct Pixels {
    /// How many there are in a row.
    pub width: usize,
    /// How many rows there are.
    pub height: usize,
    /// Four bytes each: red, green, blue, and how solid.
    pub data: Arc<[u8]>,
}

impl Picture {
    /// The picture in the file at `path`, which was last changed at `changed` milliseconds since 1970.
    #[must_use]
    pub fn of_file(path: impl Into<String>, changed: Option<f64>) -> Self {
        Self {
            from: From::File {
                path: path.into(),
                changed,
                which: None,
            },
            steps: Vec::new(),
        }
    }

    /// The page with this `number`, from 1 on, of the PDF, the TIFF or the GIF that the file is.
    #[must_use]
    pub fn page(self, number: u32) -> Self {
        self.which(Which::Page(number))
    }

    /// How the video that the file is looks after so many `seconds`.
    #[must_use]
    pub fn moment(self, seconds: f64) -> Self {
        self.which(Which::Moment(seconds))
    }

    fn which(mut self, one: Which) -> Self {
        if let From::File { which, .. } = &mut self.from {
            *which = Some(one);
        }
        self
    }

    /// The picture that `data` is as a file: a PNG, a JPEG, an SVG.
    #[must_use]
    pub fn of_bytes(data: impl Into<Arc<[u8]>>) -> Self {
        Self {
            from: From::Data {
                data: data.into(),
                size: None,
            },
            steps: Vec::new(),
        }
    }

    /// The picture with these pixels.
    ///
    /// # Errors
    ///
    /// When there aren't four bytes for each of `width` × `height` pixels.
    pub fn of_pixels(data: impl Into<Arc<[u8]>>, width: u32, height: u32) -> Done<Self> {
        let data = data.into();
        if data.len() as u64 != u64::from(width) * u64::from(height) * 4 {
            let length = data.len();
            return Err(Fault::broken(format!(
                "{length} bytes for {width} × {height} pixels, which have 4 each"
            )));
        }
        Ok(Self {
            from: From::Data {
                data,
                size: Some((width, height)),
            },
            steps: Vec::new(),
        })
    }

    /// As large as fits into `width` × `height`.
    #[must_use]
    pub fn fit(&self, width: f64, height: f64) -> Self {
        self.and(json!({ "fit": [width, height] }))
    }

    /// Exactly `width` × `height`.
    #[must_use]
    pub fn resize(&self, width: f64, height: f64) -> Self {
        self.and(json!({ "resize": [width, height] }))
    }

    /// The part of it that begins at `x` and `y`.
    #[must_use]
    pub fn crop(&self, x: f64, y: f64, width: f64, height: f64) -> Self {
        self.and(json!({ "crop": [x, y, width, height] }))
    }

    /// Turned to the right by so many quarters, or to the left below 0.
    #[must_use]
    pub fn turn(&self, quarters: i32) -> Self {
        self.and(json!({ "turn": quarters.rem_euclid(4) * 90 }))
    }

    /// With its left at the right, or else with its top at the bottom.
    #[must_use]
    pub fn flip(&self, is_across: bool) -> Self {
        self.and(json!({ "flip": if is_across { "sideways" } else { "upside down" } }))
    }

    /// Brighter, with more contrast and with stronger colors by so many of 100, or less so below 0.
    #[must_use]
    pub fn adjust(&self, brightness: f64, contrast: f64, saturation: f64) -> Self {
        self.and(json!({ "adjust": [brightness, contrast, saturation] }))
    }

    /// Sharper by so many of 100.
    #[must_use]
    pub fn sharpen(&self, amount: f64) -> Self {
        self.and(json!({ "sharpen": amount }))
    }

    /// On a ground of `width` × `height` in this `color`, in its middle.
    #[must_use]
    pub fn on(&self, width: f64, height: f64, color: &str) -> Self {
        self.and(json!({ "on": [width, height, color] }))
    }

    /// With `picture` on it at `x` and `y`, `solid` of 100.
    #[must_use]
    pub fn put(&self, picture: &Self, x: f64, y: f64, solid: f64) -> Self {
        let mut with = self.clone();
        with.steps.push(Step::Put(Box::new(picture.clone()), x, y, solid));
        with
    }

    /// How wide and high it is.
    ///
    /// # Errors
    ///
    /// When Glint can't read it.
    pub async fn size(&self) -> Done<(f64, f64)> {
        Ok(self.size_with_pages().await?.0)
    }

    /// The same, and how many pictures its file has: the pages of a TIFF, or what a GIF that moves shows one after another.
    ///
    /// # Errors
    ///
    /// When Glint can't read it.
    pub async fn size_with_pages(&self) -> Done<((f64, f64), f64)> {
        let (picture, bytes) = self.packed();
        let size = begin("picture.size", json!({ "picture": picture }), bytes)
            .await?
            .answer;
        let number = |key: &str| size.get(key).and_then(Json::as_f64);
        let along = |key: &str| number(key).unwrap_or(0.0);
        Ok(((along("width"), along("height")), number("pages").unwrap_or(1.0)))
    }

    /// Its pixels.
    ///
    /// # Errors
    ///
    /// When Glint can't read it.
    pub async fn pixels(&self) -> Done<Pixels> {
        let (picture, bytes) = self.packed();
        let answered = begin("picture.pixels", json!({ "picture": picture }), bytes).await?;
        let side = |key: &str| {
            let side = answered.answer.get(key).and_then(Json::as_u64).unwrap_or(0);
            usize::try_from(side).unwrap_or(0)
        };
        Ok(Pixels {
            width: side("width"),
            height: side("height"),
            data: answered.bytes,
        })
    }

    /// The bytes of the file that it is `as_what`: "png", "jpeg", "webp". `quality` is of 100.
    ///
    /// # Errors
    ///
    /// When Glint can't read or write it.
    pub async fn encode(&self, as_what: &str, quality: f64) -> Done<Vec<u8>> {
        let (picture, bytes) = self.packed();
        let params = json!({ "picture": picture, "as": as_what, "quality": quality });
        let first = begin("picture.encode", params, bytes).await?;
        let size = first.answer.get("size").and_then(Json::as_u64).unwrap_or(0);
        let rest = first.answer.get("rest").cloned().unwrap_or(Json::Null);
        let mut file = first.bytes.to_vec();
        // A large file comes in several messages.
        while (file.len() as u64) < size {
            let more = ask("picture.rest", json!({ "rest": rest })).await?.bytes;
            if more.is_empty() {
                break;
            }
            file.extend_from_slice(&more);
        }
        Ok(file)
    }

    /// As Glint gets it. `adds` is given what bytes there are in it, and says where they went.
    pub fn written(&self, adds: &mut dyn FnMut(&[u8]) -> (usize, usize)) -> Json {
        let mut written = Map::new();
        match &self.from {
            From::File { path, changed, which } => {
                written.insert("file".into(), json!(path));
                if let Some(changed) = changed {
                    written.insert("changed".into(), json!(changed));
                }
                match which {
                    Some(Which::Page(page)) => written.insert("page".into(), json!(page)),
                    Some(Which::Moment(at)) => written.insert("at".into(), json!(at)),
                    None => None,
                };
            }
            From::Data { data, size } => {
                if let Some((width, height)) = size {
                    written.insert("width".into(), json!(width));
                    written.insert("height".into(), json!(height));
                }
                let (at, length) = adds(data);
                written.insert("bytes".into(), json!([at, length]));
            }
        }
        if !self.steps.is_empty() {
            let steps = self.steps.iter().map(|step| match step {
                Step::Plain(step) => step.clone(),
                Step::Put(picture, x, y, solid) => json!({ "put": [picture.written(adds), x, y, solid] }),
            });
            written.insert("steps".into(), steps.collect());
        }
        Json::Object(written)
    }

    /// As Glint gets it alone, with the bytes that go beside it.
    #[must_use]
    pub fn packed(&self) -> (Json, Arc<[u8]>) {
        let mut bytes = Vec::new();
        let picture = self.written(&mut |data| {
            bytes.extend_from_slice(data);
            (bytes.len() - data.len(), data.len())
        });
        (picture, bytes.into())
    }

    fn and(&self, step: Json) -> Self {
        let mut with = self.clone();
        with.steps.push(Step::Plain(step));
        with
    }
}

/// What stands on a page where a picture does: one with bytes, or what only Glint can draw.
#[derive(Debug, Clone, PartialEq)]
pub enum Seen {
    /// A picture.
    Picture(Picture),
    /// What only Glint can draw: a small window in a look, or one of its signs. It is as Glint gets it.
    Drawn(Json),
}

impl std::convert::From<Picture> for Seen {
    fn from(picture: Picture) -> Self {
        Self::Picture(picture)
    }
}

impl Seen {
    /// As Glint gets it: see [`Picture::written`].
    pub fn written(&self, adds: &mut dyn FnMut(&[u8]) -> (usize, usize)) -> Json {
        match self {
            Self::Picture(picture) => picture.written(adds),
            Self::Drawn(drawn) => drawn.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_written_with_its_steps_and_where_its_bytes_are() {
        let logo = Picture::of_bytes(*b"PNG!");
        let photo = Picture::of_file("C:\\a.jpg", Some(5.0))
            .fit(64.0, 48.0)
            .put(&logo.resize(8.0, 8.0), 2.0, 3.0, 50.0)
            .on(100.0, 100.0, "#ffffff");
        let (written, bytes) = photo.packed();
        assert_eq!(
            written,
            json!({
                "file": "C:\\a.jpg",
                "changed": 5.0,
                "steps": [
                    {"fit": [64.0, 48.0]},
                    {"put": [{"bytes": [0, 4], "steps": [{"resize": [8.0, 8.0]}]}, 2.0, 3.0, 50.0]},
                    {"on": [100.0, 100.0, "#ffffff"]},
                ],
            })
        );
        assert_eq!(&*bytes, b"PNG!");
        let page = Picture::of_file("C:\\a.pdf", None)
            .page(3)
            .turn(-1)
            .flip(true)
            .sharpen(20.0);
        assert_eq!(
            page.adjust(1.0, 2.0, 3.0).packed().0,
            json!({
                "file": "C:\\a.pdf",
                "page": 3,
                "steps": [{"turn": 270}, {"flip": "sideways"}, {"sharpen": 20.0}, {"adjust": [1.0, 2.0, 3.0]}],
            })
        );
        let film = Picture::of_file("C:\\a.mp4", Some(1.0)).moment(2.5);
        assert_eq!(film.packed().0, json!({"file": "C:\\a.mp4", "changed": 1.0, "at": 2.5}));
        assert_eq!(photo.crop(0.0, 0.0, 1.0, 1.0).steps.len(), 4);

        let pixels = Picture::of_pixels(vec![0; 16], 2, 2).map(|picture| picture.packed().0);
        assert_eq!(pixels, Ok(json!({"width": 2, "height": 2, "bytes": [0, 16]})));
        assert!(Picture::of_pixels(vec![0; 15], 2, 2).is_err());
        assert_eq!(
            Seen::Drawn(json!({"sign": "sun"})).written(&mut |_| (0, 0)),
            json!({"sign": "sun"})
        );
    }
}
