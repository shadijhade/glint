//! Files that a test made up, what the studio may do with them, and the pictures that they are. The rules are those of
//! Glint (`crates/glint-core/src/plugins/files.rs`), as far as the studio has to do with them: it reads what the person
//! has chosen, dropped or picked, and writes into the folders that they have picked.

#![expect(clippy::must_use_candidate, reason = "a test that asks for something looks at it")]

use crate::making::agent::tests::calls::spotted;
use glint_model::plugins::wire::Failure;
use serde_json::{Map, Value as Json, json};
use std::collections::{BTreeMap, HashMap};

/// When the files were changed.
const MODIFIED: u64 = 1_767_225_600_000;

/// The formats that Glint writes.
const FORMATS: [&str; 6] = ["png", "jpeg", "tiff", "bmp", "gif", "heic"];

/// The most pixels that Glint gives at once.
const MOST_PIXELS: u32 = 16 << 20;

/// The pixels of a picture that is so wide and so high: four bytes each.
pub type Pixels = fn(u32, u32) -> Vec<u8>;

/// A file on the PC.
#[derive(Debug, Clone, Default)]
pub struct File {
    /// What is in it. A folder has nothing.
    pub bytes: Option<Vec<u8>>,
    /// How large the picture is that it is, if it is one.
    pub size: Option<(u32, u32)>,
    /// The pixels of that picture. Without them it is grey.
    pub pixels: Option<Pixels>,
}

impl File {
    /// A picture of this size with these pixels.
    pub fn picture(width: u32, height: u32, pixels: Pixels) -> Self {
        Self {
            bytes: Some(Vec::new()),
            size: Some((width, height)),
            pixels: Some(pixels),
        }
    }

    /// A folder.
    pub fn folder() -> Self {
        Self::default()
    }
}

impl<Text: Into<String>> From<Text> for File {
    fn from(text: Text) -> Self {
        Self {
            bytes: Some(text.into().into_bytes()),
            ..Self::default()
        }
    }
}

/// What the studio has begun to write.
struct Begun {
    path: String,
    is_over: bool,
    bytes: Vec<u8>,
}

/// What an ask is answered with: the answer and its bytes, or why there is none.
pub(super) type Answer = Result<(Json, Vec<u8>), Failure>;

/// All files that there are, by their paths.
#[derive(Default)]
pub struct Files {
    /// By their paths in small letters, each with its path as it is written.
    items: BTreeMap<String, (String, File)>,
    /// The paths of what the studio was given, each with the page that it is for.
    given: Vec<(u64, String)>,
    /// The paths of what the person has picked for the studio, and of what it has made.
    picked: Vec<String>,
    made: Vec<String>,
    begun: HashMap<u64, Begun>,
    last: u64,
    /// Whether a drawing has spots by chance where it is asked for its pixels. It is grey else.
    pub(super) has_spots: bool,
}

impl Files {
    /// Puts a `file` at `path`, in a folder that is there then.
    pub fn add(&mut self, path: &str, file: impl Into<File>) {
        let file = file.into();
        if let Some(folder) = folder_of(path)
            && !self.items.contains_key(&folder.to_lowercase())
        {
            self.add(folder, File::folder());
        }
        self.items.insert(path.to_lowercase(), (path.to_owned(), file));
    }

    /// The paths of all files.
    pub fn paths(&self) -> Vec<String> {
        let files = self.items.values().filter(|(_, file)| file.bytes.is_some());
        files.map(|(path, _)| path.clone()).collect()
    }

    /// What is in the file at `path`.
    pub fn bytes(&self, path: &str) -> Vec<u8> {
        let found = self.items.get(&path.to_lowercase());
        found
            .and_then(|(_, file)| file.bytes.clone())
            .unwrap_or_else(|| panic!("there is no file at {path}"))
    }

    /// The text in the file at `path`.
    pub fn text(&self, path: &str) -> String {
        String::from_utf8(self.bytes(path)).expect("a text")
    }

    /// The items at these `paths`, which the `page` can have from now on.
    pub(super) fn give(&mut self, page: u64, paths: &[&str]) -> Vec<Json> {
        self.given.extend(paths.iter().map(|path| (page, (*path).to_owned())));
        let items = paths.iter().map(|path| self.item(path));
        items
            .map(|item| item.unwrap_or_else(|| panic!("there is nothing at one of {paths:?}")))
            .collect()
    }

    /// The `page` is closed. After the last one, nothing is the studio's own any more.
    pub(super) fn takes_back(&mut self, page: u64) {
        self.given.retain(|(of, _)| *of != page);
    }

    /// The person picks what is at `path`.
    pub(super) fn pick(&mut self, path: &str) -> Json {
        self.picked.push(path.to_owned());
        self.item(path).unwrap_or_else(|| panic!("there is nothing at {path}"))
    }

    /// What the studio asks for with `fs.<what>`.
    pub(super) fn says(&mut self, what: &str, params: &Json, bytes: &[u8]) -> Answer {
        let path = params["path"].as_str().unwrap_or_default();
        let number = params["file"].as_u64().unwrap_or(0);
        Ok(match what {
            "stat" => {
                self.checks(path)?;
                (self.item(path).unwrap_or(Json::Null), Vec::new())
            }
            "list" => {
                self.checks(path)?;
                let items = self
                    .items
                    .values()
                    .filter(|(one, _)| folder_of(one).is_some_and(|folder| folder.eq_ignore_ascii_case(path)));
                (items.filter_map(|(one, _)| self.item(one)).collect(), Vec::new())
            }
            "read" => {
                let whole = self.contents(path)?;
                let along = |key: &str| params[key].as_u64().and_then(|number| usize::try_from(number).ok());
                let from = along("at").unwrap_or(0).min(whole.len());
                let to = from
                    .saturating_add(along("length").unwrap_or(usize::MAX))
                    .min(whole.len());
                (json!({ "size": whole.len() }), whole[from..to].to_vec())
            }
            "create" => {
                let is_over = params["over"] == true && self.item(path).is_some();
                self.checks_place(path)?;
                self.last += 1;
                let begun = Begun {
                    path: path.to_owned(),
                    is_over,
                    bytes: Vec::new(),
                };
                self.begun.insert(self.last, begun);
                (json!({ "file": self.last, "path": path }), Vec::new())
            }
            "write" => {
                let begun = self.begun.get_mut(&number);
                begun.expect("a file that was begun").bytes.extend_from_slice(bytes);
                (Json::Null, Vec::new())
            }
            "finish" => {
                let Begun { path, is_over, bytes } = self.begun.remove(&number).expect("a file that was begun");
                let path = if is_over { path } else { self.free(&path) };
                let file = File {
                    bytes: Some(bytes),
                    ..File::default()
                };
                self.add(&path, file);
                self.made.push(path.clone());
                (self.item(&path).unwrap_or(Json::Null), Vec::new())
            }
            "drop" => {
                self.begun.remove(&number);
                (Json::Null, Vec::new())
            }
            _ => panic!("there is no `fs.{what}`"),
        })
    }

    /// What the studio asks for with `picture.<what>`.
    pub(super) fn draws(&self, what: &str, params: &Json, bytes: &[u8]) -> Answer {
        let picture = &params["picture"];
        let (width, height) = self.size_of(picture, bytes)?;
        let size = json!({ "width": width, "height": height });
        Ok(match what {
            "size" => (size, Vec::new()),
            "pixels" => {
                assert!(width * height <= MOST_PIXELS, "Glint gives no more pixels at once");
                (size, self.pixels_of(picture, bytes, (width, height)))
            }
            "encode" => {
                let format = params["as"].as_str().unwrap_or_default();
                assert!(FORMATS.contains(&format), "Glint writes no \"{format}\"");
                let mut written = Map::new();
                written.insert("as".into(), json!(format));
                written.insert("quality".into(), params["quality"].clone());
                written.extend(picture.as_object().cloned().unwrap_or_default());
                written.extend(size.as_object().cloned().unwrap_or_default());
                let mark: &[u8] = if format == "png" { b"\x89PNG" } else { b"\xff\xd8\xff" };
                let file = [mark, Json::Object(written).to_string().as_bytes()].concat();
                (json!({ "size": file.len(), "rest": null }), file)
            }
            _ => panic!("there is no `picture.{what}`"),
        })
    }

    /// The item at `path`, as the studio gets it.
    fn item(&self, path: &str) -> Option<Json> {
        let (path, file) = self.items.get(&path.to_lowercase())?;
        let name = path.rsplit('\\').next().unwrap_or(path);
        Some(json!({
            "path": path, "name": name, "isFolder": file.bytes.is_none(), "isLink": false, "isHidden": false,
            "isOnline": false, "size": file.bytes.as_ref().map_or(0, Vec::len), "modified": MODIFIED,
        }))
    }

    /// Refuses what the studio may not read.
    fn checks(&self, path: &str) -> Result<(), Failure> {
        let given = self.given.iter().map(|(_, path)| path);
        if given.chain(&self.picked).chain(&self.made).any(|own| is_in(path, own)) {
            return Ok(());
        }
        Err(Failure::Refused(format!(
            "{path}: nothing in \"may\" lets the plugin read it"
        )))
    }

    /// Refuses where the studio may not write.
    fn checks_place(&self, path: &str) -> Result<(), Failure> {
        let is_picked = |own: &&String| is_in(path, own) && !path.eq_ignore_ascii_case(own);
        if self.picked.iter().any(|own| is_picked(&own)) || self.made.iter().any(|own| own == path) {
            return Ok(());
        }
        Err(Failure::Refused(format!(
            "{path}: nothing in \"may\" lets the plugin add anything there"
        )))
    }

    fn contents(&self, path: &str) -> Result<Vec<u8>, Failure> {
        self.checks(path)?;
        let found = self
            .items
            .get(&path.to_lowercase())
            .and_then(|(_, file)| file.bytes.clone());
        found.ok_or_else(|| Failure::Said(format!("{path}: it isn't there")))
    }

    /// `path`, or the first one that is free with a number before its type.
    fn free(&self, path: &str) -> String {
        let (stem, kind) = path.rsplit_once('.').unwrap_or((path, ""));
        let numbered = (2..).map(|number| format!("{stem} ({number}).{kind}"));
        let mut names = std::iter::once(path.to_owned()).chain(numbered);
        let free = names.find(|name| !self.items.contains_key(&name.to_lowercase()));
        free.expect("one of all numbers is free")
    }

    /// How wide and high the `picture` is after all its steps. It can be in `bytes`.
    fn size_of(&self, picture: &Json, bytes: &[u8]) -> Result<(u32, u32), Failure> {
        let along = |key: &str| picture[key].as_u64().and_then(|along| u32::try_from(along).ok());
        let size = if let Some(path) = picture["file"].as_str() {
            let inside = self.contents(path)?;
            let known = self.items.get(&path.to_lowercase()).and_then(|(_, file)| file.size);
            known.or_else(|| size_in(&inside))
        } else {
            along("width")
                .zip(along("height"))
                .or_else(|| size_in(part_of(picture, bytes)))
        };
        let size = size.ok_or_else(|| Failure::Said("It is no picture".into()))?;
        let steps = picture["steps"].as_array().into_iter().flatten();
        Ok(steps.fold(size, |size, step| after(step, size)))
    }

    /// The pixels of the `picture`, which has this `size` after all its steps.
    fn pixels_of(&self, picture: &Json, bytes: &[u8], (width, height): (u32, u32)) -> Vec<u8> {
        // As it was given, if it is just that.
        if picture["width"].is_u64() && picture["steps"].is_null() {
            return part_of(picture, bytes).to_vec();
        }
        let file = picture["file"]
            .as_str()
            .and_then(|path| self.items.get(&path.to_lowercase()));
        let own = file.and_then(|(_, file)| file.pixels);
        if self.has_spots && file.is_none() {
            let text = String::from_utf8_lossy(part_of(picture, bytes));
            return spotted(&text, width as usize, height as usize).data.to_vec();
        }
        let grey = || vec![128; width as usize * height as usize * 4];
        own.map_or_else(grey, |pixels| pixels(width, height))
    }
}

/// The part of `bytes` that the `picture` is.
fn part_of<'a>(picture: &Json, bytes: &'a [u8]) -> &'a [u8] {
    let along = |at: usize| {
        picture["bytes"][at]
            .as_u64()
            .and_then(|number| usize::try_from(number).ok())
    };
    let (from, length) = (along(0).unwrap_or(0), along(1).unwrap_or(0));
    bytes.get(from..from + length).unwrap_or_default()
}

/// What becomes of a picture's `size` with a `step`.
fn after(step: &Json, size: (u32, u32)) -> (u32, u32) {
    let number = |key: &str, at: usize| step[key][at].as_f64().unwrap_or(0.0);
    let whole = |number: f64| glint_model::num::saturating_u32(number.max(1.0).round());
    let (width, height) = (f64::from(size.0), f64::from(size.1));
    if step["fit"].is_array() {
        let part = (number("fit", 0) / width).min(number("fit", 1) / height).min(1.0);
        return (whole(width * part), whole(height * part));
    }
    if step["crop"].is_array() {
        let wide = number("crop", 2).min(width - number("crop", 0));
        return (whole(wide), whole(number("crop", 3).min(height - number("crop", 1))));
    }
    for key in ["resize", "on"] {
        if step[key].is_array() {
            return (whole(number(key, 0)), whole(number(key, 1)));
        }
    }
    size
}

/// How wide and high the PNG or the SVG is that these `bytes` are. Nothing is said of any other.
fn size_in(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.starts_with(b"\x89PNG") {
        let side = |at: usize| Some(u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?));
        return side(16).zip(side(20));
    }
    let text = std::str::from_utf8(bytes).ok()?;
    let (_, view) = text.split_once("viewBox=\"")?;
    let mut sides = view.split('"').next()?.split_whitespace().skip(2);
    let mut side = || sides.next()?.parse::<f64>().ok().map(glint_model::num::saturating_u32);
    side().zip(side())
}

/// Whether `path` is that of `place`, or in it.
fn is_in(path: &str, place: &str) -> bool {
    let (path, place) = (path.to_lowercase(), place.to_lowercase());
    path.strip_prefix(&place)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('\\'))
}

/// The folder that `path` is in. A drive is in none.
fn folder_of(path: &str) -> Option<&str> {
    path.rsplit_once('\\').map(|(folder, _)| folder)
}
