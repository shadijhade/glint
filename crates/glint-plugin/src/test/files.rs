//! Files that a test made up, what a plugin may do with them, and the pictures that they are. The rules are those of Glint
//! (`crates/glint-core/src/plugins/files.rs`), but that a link always leads to where the plugin may not look.

#![expect(clippy::must_use_candidate, reason = "a test that asks for something looks at it")]

use crate::wire::Failure;
use serde_json::{Map, Value as Json, json};
use std::collections::{BTreeMap, HashMap};

/// When the files were changed, unless a test says so.
const MODIFIED: u64 = 1_767_225_600_000;

/// How many files are found at once.
const MOST_FOUND: usize = 100;

/// The formats that Glint writes.
const FORMATS: [&str; 6] = ["png", "jpeg", "tiff", "bmp", "gif", "heic"];

/// The most pixels that Glint gives at once.
const MOST_PIXELS: u32 = 16 << 20;

/// What the folders are called here that a place in `plugin.json` begins with.
const PLACES: [(&str, &str); 5] = [
    ("APPDATA", "C:\\Users\\You\\AppData\\Roaming"),
    ("LOCALAPPDATA", "C:\\Users\\You\\AppData\\Local"),
    ("USERPROFILE", "C:\\Users\\You"),
    ("PROGRAMDATA", "C:\\ProgramData"),
    ("PROGRAMFILES", "C:\\Program Files"),
];

/// Some of what no plugin can write, whatever it may do, and some of what runs once somebody opens it.
const PROGRAMS: [&str; 9] = ["exe", "dll", "com", "scr", "cpl", "pif", "lnk", "url", "sys"];
const RUN: [&str; 14] = [
    "bat", "chm", "cmd", "hta", "jar", "js", "msc", "msi", "msix", "ps1", "reg", "vbs", "wsf", "wsh",
];

/// What Windows reads by itself in any folder, or an agent.
const READ: [&str; 9] = [
    "autorun.inf",
    "desktop.ini",
    ".claude",
    ".env",
    ".gemini",
    ".mcp.json",
    ".opencode",
    "opencode.json",
    "opencode.jsonc",
];

/// The pixels of a picture that is so wide and so high: four bytes each.
pub type Pixels = fn(u32, u32) -> Vec<u8>;

/// The same of the picture with a number, for a test that has many.
pub type Paints = fn(i32, u32, u32) -> Vec<u8>;

/// A file on the PC.
#[expect(clippy::struct_excessive_bools, reason = "each is one thing that Windows says of it")]
#[derive(Debug, Clone, Default)]
pub struct File {
    /// What is in it. A folder has nothing.
    pub bytes: Option<Vec<u8>>,
    /// How many bytes Windows says that it has, where that isn't how many there are here.
    pub length: Option<u64>,
    /// How large the picture is that it is, if it is one.
    pub size: Option<(u32, u32)>,
    /// How many pictures there are in it, if that is more than one.
    pub pages: Option<u32>,
    /// The pixels of that picture. Without them it is grey.
    pub pixels: Option<Pixels>,
    /// What gives these for its number, where it has one.
    paints: Option<(Paints, i32)>,
    /// When it was changed, in milliseconds since 1970.
    pub modified: Option<u64>,
    /// Whether it leads elsewhere.
    pub is_link: bool,
    /// Whether Windows hides it.
    pub is_hidden: bool,
    /// Whether what is in it is only online.
    pub is_online: bool,
    /// Why it can't be read, if it can't.
    pub fails: Option<String>,
    /// Whether the plugin has written it as something from a stranger.
    pub is_downloaded: bool,
    /// What tells it from every other. Two names of one file have the same.
    id: u64,
}

impl File {
    /// A picture of this size with these pixels.
    pub fn picture(width: u32, height: u32, pixels: Pixels) -> Self {
        Self {
            bytes: Some(Vec::new()),
            size: Some((width, height)),
            pixels: Some(pixels),
            ..Self::default()
        }
    }

    /// A file with these bytes.
    pub fn of_bytes(bytes: impl Into<Vec<u8>>) -> Self {
        Self {
            bytes: Some(bytes.into()),
            ..Self::default()
        }
    }

    /// The same, and Windows says that it has so many bytes: a test needn't hold those of a film.
    #[must_use]
    pub fn as_large_as(self, length: u64) -> Self {
        Self {
            length: Some(length),
            ..self
        }
    }

    /// The same, changed at this time.
    #[must_use]
    pub fn changed_at(self, modified: u64) -> Self {
        Self {
            modified: Some(modified),
            ..self
        }
    }

    /// The same, and what is in it is only online.
    #[must_use]
    pub fn online(self) -> Self {
        Self {
            is_online: true,
            ..self
        }
    }

    /// A folder.
    pub fn folder() -> Self {
        Self::default()
    }

    /// What looks like a folder and leads to another place.
    pub fn link_to_folder() -> Self {
        Self {
            is_link: true,
            ..Self::default()
        }
    }
}

impl<Text: Into<String>> From<Text> for File {
    fn from(text: Text) -> Self {
        Self::of_bytes(text.into().into_bytes())
    }
}

/// What the plugin has begun to write.
struct Begun {
    path: String,
    is_over: bool,
    bytes: Vec<u8>,
    modified: Option<u64>,
    is_downloaded: bool,
    /// Where a program writes it meanwhile.
    at: Option<String>,
}

/// Where an item is that the plugin was given. It has the place, though a plan puts the item elsewhere.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Given {
    path: String,
    is_folder: bool,
}

/// What the plugin wants to do with what is at a path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Way {
    Read,
    /// What is only online of it.
    Fetch,
    /// All that is below it.
    Search,
    /// Anew.
    Write,
    /// Something in it.
    Add,
}

/// What an ask is answered with: the answer and its bytes, or why there is none.
pub(super) type Answer = Result<(Json, Vec<u8>), Failure>;

/// What draws a text in as many pixels: four bytes each.
pub type Draws = fn(&str, u32, u32) -> Vec<u8>;

/// What makes the file that is written of a picture, which is said as Glint hears it: with its steps, its size after them, and
/// `as` what it is written. Beside that are the bytes that it is made of.
pub type Encodes = fn(&Json, &[u8]) -> Vec<u8>;

/// All files that there are, by their paths.
pub struct Files {
    /// What the plugin may do, as its `plugin.json` has it.
    may: Vec<Json>,
    /// By their paths in small letters, each with its path as it is written.
    items: BTreeMap<String, (String, File)>,
    /// What was given for each call, and whether that was only shown in a folder.
    given: BTreeMap<u64, (bool, Vec<Given>)>,
    picked: Vec<Given>,
    made: Vec<Given>,
    begun: HashMap<u64, Begun>,
    /// The plugin's temporary folders, each with the call that it is for.
    temporary: Vec<(String, u64)>,
    /// What there is still of what was found, and the folders that were missed.
    finds: HashMap<u64, (Vec<Json>, Vec<Json>)>,
    last: u64,
    /// What a drawing is where it is asked for its pixels. Without this it is grey.
    pub drawn: Option<Draws>,
    /// What the file is that is written of a picture. Without this it is a text that says what it is made of.
    pub encodes: Option<Encodes>,
}

impl Default for Files {
    /// For a plugin that may read what the person chooses and picks, and write where they have picked a folder.
    fn default() -> Self {
        Self::with(&json!([{ "read": "chosen" }, { "read": "picked" }, { "write": "picked" }]))
    }
}

impl Files {
    /// For a plugin that `may` do this, as its `plugin.json` has it.
    pub fn with(may: &Json) -> Self {
        Self {
            may: may.as_array().cloned().unwrap_or_default(),
            items: BTreeMap::new(),
            given: BTreeMap::new(),
            picked: Vec::new(),
            made: Vec::new(),
            begun: HashMap::new(),
            temporary: Vec::new(),
            finds: HashMap::new(),
            last: 0,
            drawn: None,
            encodes: None,
        }
    }

    /// Whether the plugin may have `what` of the right that is called `right`.
    pub(super) fn may(&self, right: &str, what: &str) -> bool {
        self.may.iter().any(|entry| match &entry[right] {
            Json::Array(several) => several.iter().any(|one| one == what),
            one => one == what,
        })
    }

    /// Whether the plugin may do what `right` says: `{ "plan": true }`.
    pub(super) fn may_have(&self, right: &str) -> bool {
        self.may.iter().any(|entry| entry[right] == true)
    }

    /// Puts a `file` at `path`, in a folder that is there then: a new one was changed when the file was.
    pub fn add(&mut self, path: &str, file: impl Into<File>) {
        let mut file = file.into();
        let path = plain(path);
        if let Some(folder) = folder_of(&path).map(str::to_owned)
            && !self.items.contains_key(&folder.to_lowercase())
        {
            let modified = file.modified;
            self.add(
                &folder,
                File {
                    modified,
                    ..File::folder()
                },
            );
        }
        self.last += 1;
        if file.id == 0 {
            file.id = self.last;
        }
        self.items.insert(path.to_lowercase(), (path, file));
    }

    /// The picture at `path` shows from now on what `paints` gives for this `number`.
    pub fn paint(&mut self, path: &str, paints: Paints, number: i32) {
        if let Some((_, file)) = self.items.get_mut(&plain(path).to_lowercase()) {
            file.paints = Some((paints, number));
        }
    }

    /// Another name of the file at `path`.
    pub fn link(&mut self, path: &str, other: &str) {
        let (_, file) = self.at(path).unwrap_or_else(|| panic!("there is no file at {path}"));
        let file = file.clone();
        self.add(other, File { ..file });
    }

    /// Takes away what is at `path`, with all that is in it.
    pub fn remove(&mut self, path: &str) {
        let lower = plain(path).to_lowercase();
        self.items.retain(|own, _| !is_in(own, &lower));
    }

    fn at(&self, path: &str) -> Option<&(String, File)> {
        self.items.get(&plain(path).to_lowercase())
    }

    /// Whether there is something at `path`.
    pub fn has(&self, path: &str) -> bool {
        self.at(path).is_some()
    }

    pub(super) fn is_folder(&self, path: &str) -> bool {
        self.at(path).is_some_and(|(_, file)| file.bytes.is_none())
    }

    /// The paths of all files.
    pub fn paths(&self) -> Vec<String> {
        let files = self.items.values().filter(|(_, file)| file.bytes.is_some());
        files.map(|(path, _)| path.clone()).collect()
    }

    /// The paths of those that the plugin has written as something from a stranger.
    pub fn downloads(&self) -> Vec<String> {
        let files = self.items.values().filter(|(_, file)| file.is_downloaded);
        files.map(|(path, _)| path.clone()).collect()
    }

    /// What is in the file at `path`.
    pub fn bytes(&self, path: &str) -> Vec<u8> {
        self.at(path)
            .and_then(|(_, file)| file.bytes.clone())
            .unwrap_or_else(|| panic!("there is no file at {path}"))
    }

    /// The text in the file at `path`.
    pub fn text(&self, path: &str) -> String {
        String::from_utf8(self.bytes(path)).expect("a text")
    }

    /// The items at these `paths`, which the call can have from now on: those that the person chose.
    pub(super) fn give(&mut self, call: u64, paths: &[&str]) -> Vec<Json> {
        self.gives(call, paths, false)
    }

    /// The same for what is only shown in a folder that somebody opened.
    pub(super) fn show(&mut self, call: u64, paths: &[&str]) -> Vec<Json> {
        self.gives(call, paths, true)
    }

    fn gives(&mut self, call: u64, paths: &[&str], is_shown: bool) -> Vec<Json> {
        let given = paths.iter().map(|path| {
            let (path, file) = self
                .at(path)
                .unwrap_or_else(|| panic!("there is nothing at one of {paths:?}"));
            Given {
                path: path.clone(),
                is_folder: file.bytes.is_none(),
            }
        });
        let given: Vec<Given> = given.collect();
        self.given
            .entry(call)
            .or_insert_with(|| (is_shown, Vec::new()))
            .1
            .extend(given);
        let items = paths.iter().map(|path| self.item(path).unwrap_or_default());
        items.collect()
    }

    /// The call is over. After the last one, nothing is the plugin's own any more.
    pub(super) fn takes_back(&mut self, call: u64) {
        self.given.remove(&call);
        let is_last = self.given.is_empty();
        let (over, stay): (Vec<_>, Vec<_>) = std::mem::take(&mut self.temporary)
            .into_iter()
            .partition(|(_, owner)| *owner == call || is_last);
        self.temporary = stay;
        for (path, _) in over {
            self.remove(&path);
        }
        if is_last {
            self.made.clear();
            for (_, begun) in std::mem::take(&mut self.begun) {
                if let Some(at) = begun.at {
                    self.remove(&at);
                }
            }
        }
    }

    /// The person picks what is at `path`.
    pub fn pick(&mut self, path: &str) -> Json {
        let (path, file) = self.at(path).unwrap_or_else(|| panic!("there is nothing at {path}"));
        let given = Given {
            path: path.clone(),
            is_folder: file.bytes.is_none(),
        };
        let item = self.item(&given.path).unwrap_or_default();
        self.unpick(&given.path.clone());
        self.picked.push(given);
        item
    }

    /// The plugin doesn't have it any more.
    pub(super) fn unpick(&mut self, path: &str) {
        let lower = plain(path).to_lowercase();
        self.picked.retain(|given| given.path.to_lowercase() != lower);
    }

    /// What the person has picked of what is still there.
    pub(super) fn picked(&self, is_folder: bool) -> Vec<Json> {
        let picked = self.picked.iter().filter(|given| given.is_folder == is_folder);
        picked.filter_map(|given| self.item(&given.path)).collect()
    }

    /// Looks whether what is at `path` can be shown to the person: also a folder that the plugin may only put something in.
    pub(super) fn to_show(&self, path: &str) -> Result<String, Failure> {
        let is_place = self.is_folder(path) && self.lets(path, Way::Add);
        if !is_place && !self.lets(path, Way::Read) {
            return Err(refused(path, "open it"));
        }
        self.found(path).map(|(path, _)| path.clone())
    }

    /// The same for what is opened for them as Glint does it.
    pub(super) fn to_open(&self, path: &str) -> Result<String, Failure> {
        let path = self.to_show(path)?;
        if !self.is_folder(&path) && (is_of(&path, &PROGRAMS) || is_of(&path, &RUN)) {
            return Err(Failure::Refused(format!("{path}: to open it is to run it")));
        }
        Ok(path)
    }

    /// Whether the plugin may do this with what is at `path`. It may do nothing while no call is under way.
    fn lets(&self, path: &str, way: Way) -> bool {
        if path.is_empty() || self.given.is_empty() {
            return false;
        }
        let path = plain(path);
        let is_into = way == Way::Add;
        let is_in = |places: &[Given]| places.iter().any(|place| is_one_of(place, &path, is_into));
        let given = |shown: bool| {
            let all = self.given.values().filter(move |(is_shown, _)| *is_shown == shown);
            all.flat_map(|(_, given)| given.iter())
        };
        let is_given = |shown: bool| given(shown).any(|place| is_one_of(place, &path, is_into));
        let reads = matches!(way, Way::Read | Way::Fetch | Way::Search);
        let right = if reads { "read" } else { "write" };
        if is_in(&self.made)
            || (self.may(right, "chosen") && is_given(false))
            || (self.may(right, "picked") && is_in(&self.picked))
        {
            return true;
        }
        if reads {
            let is_near = |shown: bool| given(shown).any(|place| is_beside(&path, &place.path));
            let is_shown = way != Way::Fetch && self.may("read", "shown") && is_given(true);
            let is_beside_shown = way == Way::Read && self.may("read", "shown") && is_near(true);
            let is_beside_one = (way != Way::Search && is_near(false)) || is_beside_shown;
            let places = self.may.iter().flat_map(|entry| match &entry["read"] {
                Json::Array(several) => several.iter().filter_map(Json::as_str).collect(),
                one => one.as_str().into_iter().collect::<Vec<&str>>(),
            });
            return is_shown
                || (self.may("read", "beside") && is_beside_one)
                || places.into_iter().any(|place| is_at(&path, place));
        }
        let lower = path.to_lowercase();
        let is_around = |place: &Given| folder_of(&place.path).is_some_and(|folder| folder.to_lowercase() == lower);
        is_into && self.may("write", "beside") && (given(false).any(is_around) || is_given(false))
    }

    fn found(&self, path: &str) -> Result<&(String, File), Failure> {
        match self.at(path) {
            None => Err(failed(path, "it isn't there")),
            Some((_, file)) if file.is_link => Err(refused(path, "read it")),
            Some(found) => Ok(found),
        }
    }

    /// What is at `path`, which the plugin may read there, or look through all the way down.
    fn there(&self, path: &str, way: Way) -> Result<&(String, File), Failure> {
        if !self.lets(path, way) {
            let what = if way == Way::Read {
                "read it"
            } else {
                "look through all that is in it"
            };
            return Err(refused(path, what));
        }
        self.found(path)
    }

    /// What is in the file at `path`, for the plugin to have.
    fn contents(&self, path: &str) -> Result<Vec<u8>, Failure> {
        let (_, file) = self.there(path, Way::Read)?;
        let Some(bytes) = &file.bytes else {
            return Err(Failure::Broken(format!("{path}: a folder can't be read")));
        };
        if file.is_online && !self.lets(path, Way::Fetch) {
            return Err(refused(path, "read it, as its contents are only online"));
        }
        match &file.fails {
            Some(why) => Err(failed(path, why)),
            None => Ok(bytes.clone()),
        }
    }

    /// The items in the folder itself.
    fn items_in(&self, folder: &str) -> Vec<(&String, &File)> {
        let lower = plain(folder).to_lowercase();
        let items = self.items.values();
        let is_there = |path: &str| folder_of(path).is_some_and(|folder| folder.to_lowercase() == lower);
        items
            .filter(|(path, _)| is_there(path))
            .map(|(path, file)| (path, file))
            .collect()
    }

    /// What is below the folder at `path`, but for what is in the folders that are called like one of those in `skip`.
    fn below(&self, path: &str, skip: &[&str], missed: &mut Vec<Json>, found: &mut Vec<String>) {
        let Some((_, folder)) = self.at(path) else { return };
        if let Some(why) = &folder.fails {
            missed.push(json!({ "item": self.item(path), "why": format!("{}: {why}", name_of(path)) }));
            return;
        }
        if folder.bytes.is_some() || folder.is_link {
            return;
        }
        for (path, _) in self.items_in(path) {
            found.push(path.clone());
            if !skip.iter().any(|like| is_like(name_of(path), like)) {
                self.below(path, skip, missed, found);
            }
        }
    }

    /// What the plugin asks for with `fs.<what>`.
    pub(super) fn says(&mut self, what: &str, params: &Json, bytes: &[u8]) -> Answer {
        let path = params["path"].as_str().unwrap_or_default();
        let number = params["file"].as_u64().unwrap_or(0);
        let along = |key: &str| params[key].as_u64().and_then(|number| usize::try_from(number).ok());
        let part = |whole: &[u8]| {
            let from = along("at").unwrap_or(0).min(whole.len());
            let to = from
                .saturating_add(along("length").unwrap_or(usize::MAX))
                .min(whole.len());
            whole[from..to].to_vec()
        };
        let plainly = |answer: Json| (answer, Vec::new());
        Ok(match what {
            "stat" => {
                let is_link = self.at(path).is_some_and(|(_, file)| file.is_link);
                if is_link || !self.lets(path, Way::Read) {
                    return Err(refused(path, "read it"));
                }
                plainly(self.item(path).unwrap_or(Json::Null))
            }
            "list" => {
                if let Some(why) = &self.there(path, Way::Read)?.1.fails {
                    return Err(failed(path, why));
                }
                plainly(
                    self.items_in(path)
                        .into_iter()
                        .map(|(path, _)| self.item(path))
                        .collect(),
                )
            }
            "named" => {
                let place = params["place"].as_str().unwrap_or_default();
                if !self.may("read", place) {
                    return Err(refused(place, "read it"));
                }
                let items = self.items.values().filter(|(path, _)| is_at(path, place));
                plainly(items.map(|(path, _)| self.item(path)).collect())
            }
            "read" => {
                let whole = self.contents(path)?;
                (json!({ "size": whole.len() }), part(&whole))
            }
            "total" => {
                if let Some(why) = &self.there(path, Way::Read)?.1.fails {
                    return Err(failed(path, why));
                }
                let mut found = vec![path.to_owned()];
                self.below(path, &[], &mut Vec::new(), &mut found);
                let files = found.iter().filter_map(|path| self.at(path)?.1.bytes.as_ref());
                let sizes: Vec<usize> = files.map(Vec::len).collect();
                plainly(json!({ "size": sizes.iter().sum::<usize>(), "files": sizes.len() }))
            }
            "hash" => {
                // Some text that only the same bytes have, as the one that Glint gives.
                let part = part(&self.contents(path)?);
                let sums = (crate::unpack::crc32(&part), crate::unpack::adler32(&part));
                plainly(json!(format!("{:08x}{:08x}{:x}", sums.0, sums.1, part.len())))
            }
            "identity" => {
                let id = self.there(path, Way::Read)?.1.id;
                let links = self.items.values().filter(|(_, file)| file.id == id).count();
                plainly(json!({ "id": id.to_string(), "links": links }))
            }
            "create" => self.creates(params)?,
            "write" => {
                let begun = self.begun.get_mut(&number);
                begun.expect("a file that was begun").bytes.extend_from_slice(bytes);
                plainly(Json::Null)
            }
            "finish" => plainly(self.finishes(number)),
            "drop" => {
                if let Some(at) = self.begun.remove(&number).and_then(|begun| begun.at) {
                    self.remove(&at);
                }
                plainly(Json::Null)
            }
            "make" => {
                check_name(path)?;
                if !folder_of(path).is_some_and(|folder| self.lets(folder, Way::Add)) {
                    return Err(refused(path, "add anything there"));
                }
                let free = self.free(path, None);
                plainly(self.makes(&free, File::folder()))
            }
            "temporary" => {
                let owner = params["for"].as_u64().unwrap_or(0);
                let path = format!("{}\\Temp\\glint-{}", PLACES[1].1, self.last);
                let made = self.makes(&path, File::folder());
                self.temporary.push((path, owner));
                plainly(made)
            }
            _ => panic!("there is no `fs.{what}`"),
        })
    }

    /// Puts what was written under this `number` in its place. The item that is there now.
    fn finishes(&mut self, number: u64) -> Json {
        let begun = self.begun.remove(&number).expect("a file that was begun");
        let written = begun.at.map(|at| {
            let written = self.bytes(&at);
            self.remove(&at);
            written
        });
        let path = if begun.is_over {
            begun.path
        } else {
            self.free(&begun.path, None)
        };
        let file = File {
            bytes: Some(written.unwrap_or(begun.bytes)),
            modified: begun.modified,
            is_downloaded: begun.is_downloaded,
            ..File::default()
        };
        self.makes(&path, file)
    }

    fn creates(&mut self, params: &Json) -> Answer {
        let path = plain(params["path"].as_str().unwrap_or_default());
        check_name(&path)?;
        let is_over = params["over"] == true && self.has(&path);
        if is_over && (self.is_folder(&path) || !self.lets(&path, Way::Write)) {
            return Err(refused(&path, "write it"));
        }
        if !is_over && !folder_of(&path).is_some_and(|folder| self.lets(folder, Way::Add)) {
            return Err(refused(&path, "add anything there"));
        }
        self.last += 1;
        let number = self.last;
        // Until it is whole, it is beside where it goes.
        let folder = folder_of(&path).unwrap_or_default();
        let at = format!("{folder}\\~{number} {}", name_of(&path));
        let is_by_program = params["byProgram"] == true;
        if is_by_program {
            self.add(&at, File::of_bytes([]));
        }
        let begun = Begun {
            path,
            is_over,
            bytes: Vec::new(),
            modified: params["modified"].as_u64(),
            is_downloaded: params["downloaded"] == true,
            at: is_by_program.then(|| at.clone()),
        };
        self.begun.insert(number, begun);
        Ok((json!({ "file": number, "path": at }), Vec::new()))
    }

    fn makes(&mut self, path: &str, file: File) -> Json {
        let is_folder = file.bytes.is_none();
        self.add(path, file);
        self.made.push(Given {
            path: plain(path),
            is_folder,
        });
        self.item(path).unwrap_or_default()
    }

    /// What the plugin asks for with `find.<what>`.
    pub(super) fn finds(&mut self, what: &str, params: &Json) -> Answer {
        let find = params["find"].as_u64().unwrap_or(0);
        let texts = |key: &str| {
            let texts = params[key].as_array().into_iter().flatten().filter_map(Json::as_str);
            texts.collect::<Vec<&str>>()
        };
        let answer = match what {
            "start" => {
                let path = params["path"].as_str().unwrap_or_default();
                if let Some(why) = &self.there(path, Way::Search)?.1.fails {
                    return Err(failed(path, why));
                }
                let (names, types) = (texts("names"), texts("types"));
                let (mut missed, mut found) = (Vec::new(), Vec::new());
                self.below(path, &texts("skip"), &mut missed, &mut found);
                let is_it = |path: &String| {
                    let is_named = names.iter().any(|like| is_like(name_of(path), like));
                    let is_typed = !self.is_folder(path) && types.contains(&type_of(path).as_str());
                    (names.is_empty() && types.is_empty()) || is_named || is_typed
                };
                let items = found
                    .iter()
                    .filter(|path| is_it(path))
                    .filter_map(|path| self.item(path));
                let items = items.collect();
                self.last += 1;
                self.finds.insert(self.last, (items, missed));
                json!(self.last)
            }
            "next" => {
                let (items, missed) = self.finds.get_mut(&find).expect("a search that goes on");
                let next: Vec<Json> = items.drain(..items.len().min(MOST_FOUND)).collect();
                let is_done = items.is_empty();
                json!({ "items": next, "missed": std::mem::take(missed), "isDone": is_done })
            }
            "drop" => {
                self.finds.remove(&find);
                Json::Null
            }
            _ => panic!("there is no `find.{what}`"),
        };
        Ok((answer, Vec::new()))
    }

    /// Looks whether the `steps` of a plan can be done, as Glint does before it asks the person.
    pub(super) fn checks_plan(&self, steps: &[Json]) -> Result<(), Failure> {
        for step in steps {
            let (_, path, to) = parts_of(step);
            let (path, file) = self.there(path, Way::Read)?;
            if folder_of(path).is_none() {
                return Err(Failure::Broken(format!(
                    "{path}: a whole drive can't be part of a plan"
                )));
            }
            if step["rename"].is_string() {
                let was = is_of(path, &PROGRAMS) || is_of(path, &RUN);
                let is = is_of(to, &PROGRAMS) || is_of(to, &RUN);
                if !is_name(to) {
                    return Err(Failure::Broken(format!("{to}: nothing can have this name")));
                }
                if file.bytes.is_some() && is && !(was && type_of(path) == type_of(to)) {
                    return Err(Failure::Refused(format!(
                        "{to}: no plugin makes a program of something else"
                    )));
                }
            } else if !step["recycle"].is_string() {
                let mut folder = plain(to);
                while !self.has(&folder) {
                    let above = folder_of(&folder).map(str::to_owned);
                    folder = above.ok_or_else(|| Failure::Broken(format!("{to}: no folder")))?;
                }
                let mut given = Some(folder.as_str());
                while let Some(one) = given
                    && !self.lets(one, Way::Read)
                    && !self.lets(one, Way::Add)
                {
                    given = folder_of(one);
                }
                if given.is_none() {
                    return Err(refused(to, "add anything there"));
                }
            }
        }
        Ok(())
    }

    /// Does the steps with these `numbers`. Each is for the item that was there before any of them.
    pub(super) fn does_plan(&mut self, steps: &[Json], numbers: &[usize]) {
        // Where each of the items is by now.
        let mut places: Vec<String> = steps.iter().map(|step| plain(parts_of(step).1)).collect();
        for number in numbers {
            let (what, _, to) = parts_of(&steps[*number]);
            let from = places[*number].clone();
            if what == "recycle" {
                self.remove(&from);
                continue;
            }
            let goes = match what {
                "rename" => format!("{}\\{to}", folder_of(&from).unwrap_or_default()),
                _ => format!("{}\\{}", plain(to), name_of(&from)),
            };
            let goes = self.free(&goes, (what != "copy").then_some(from.as_str()));
            let lower = from.to_lowercase();
            let all: Vec<(String, File)> = self
                .items
                .iter()
                .filter(|(own, _)| is_in(own, &lower))
                .map(|(_, item)| item.clone())
                .collect();
            if what != "copy" {
                self.remove(&from);
            }
            for (path, file) in all {
                let inside = path.get(from.len()..).unwrap_or_default();
                let id = if what == "copy" { 0 } else { file.id };
                self.add(&format!("{goes}{inside}"), File { id, ..file });
            }
            if what != "copy" {
                for place in &mut places {
                    if is_in(&place.to_lowercase(), &lower) {
                        *place = format!("{goes}{}", place.get(from.len()..).unwrap_or_default());
                    }
                }
            }
        }
    }

    /// What a program writes to the file at `path`.
    pub fn writes(&mut self, path: &str, data: &[u8]) {
        self.add(path, File::of_bytes(data));
    }

    /// What the plugin asks for with `picture.<what>`.
    pub(super) fn draws(&self, what: &str, params: &Json, bytes: &[u8]) -> Answer {
        let picture = &params["picture"];
        let (width, height) = self.size_of(picture, bytes)?;
        let size = json!({ "width": width, "height": height });
        Ok(match what {
            "size" => {
                let own = picture["file"]
                    .as_str()
                    .and_then(|path| self.items.get(&path.to_lowercase()));
                let pages = own.and_then(|(_, file)| file.pages).unwrap_or(1);
                (json!({ "width": width, "height": height, "pages": pages }), Vec::new())
            }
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
                let written = Json::Object(written);
                let mark: &[u8] = if format == "png" { b"\x89PNG" } else { b"\xff\xd8\xff" };
                let plainly = || [mark, written.to_string().as_bytes()].concat();
                let file = self.encodes.map_or_else(plainly, |encodes| encodes(&written, bytes));
                (json!({ "size": file.len(), "rest": null }), file)
            }
            _ => panic!("there is no `picture.{what}`"),
        })
    }

    /// The item at `path`, as the plugin gets it.
    fn item(&self, path: &str) -> Option<Json> {
        let (path, file) = self.at(path)?;
        // A drive is called as its path is, and that has a backslash.
        let whole = if folder_of(path).is_none() {
            format!("{path}\\")
        } else {
            path.clone()
        };
        let name = if folder_of(path).is_none() {
            whole.as_str()
        } else {
            name_of(path)
        };
        let held = file.bytes.as_ref().map_or(0, Vec::len);
        let size = file.length.map_or_else(|| json!(held), |length| json!(length));
        Some(json!({
            "path": whole, "name": name, "isFolder": file.bytes.is_none(), "isLink": file.is_link,
            "isHidden": file.is_hidden, "isOnline": file.is_online,
            "size": size, "modified": file.modified.unwrap_or(MODIFIED),
        }))
    }

    /// `path`, or the first one that is free with a number before its type. For what is at `own` that is free too.
    fn free(&self, path: &str, own: Option<&str>) -> String {
        let is_file = own.map_or_else(|| name_of(path).contains('.'), |own| !self.is_folder(own));
        let (stem, kind) = match path.rsplit_once('.') {
            // A name that only begins with a dot has no type.
            Some((stem, kind)) if is_file && !kind.contains('\\') && !stem.ends_with('\\') => {
                (stem, format!(".{kind}"))
            }
            _ => (path, String::new()),
        };
        let own = own.map(str::to_lowercase);
        let numbered = (2..).map(|number| format!("{stem} ({number}){kind}"));
        let mut names = std::iter::once(path.to_owned()).chain(numbered);
        let free = names.find(|name| {
            let lower = name.to_lowercase();
            own.as_ref() == Some(&lower) || !self.items.contains_key(&lower)
        });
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
        if let Some((paints, number)) = file.and_then(|(_, file)| file.paints) {
            return paints(number, width, height);
        }
        let own = file.and_then(|(_, file)| file.pixels);
        if let Some(draws) = self.drawn.filter(|_| file.is_none()) {
            let text = String::from_utf8_lossy(part_of(picture, bytes));
            return draws(&text, width, height);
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
    let whole = |number: f64| glint_num::saturating_u32(number.max(1.0).round());
    let (width, height) = (f64::from(size.0), f64::from(size.1));
    if step["fit"].is_array() {
        let part = (number("fit", 0) / width).min(number("fit", 1) / height).min(1.0);
        return (whole(width * part), whole(height * part));
    }
    if step["crop"].is_array() {
        let wide = number("crop", 2).min(width - number("crop", 0));
        return (whole(wide), whole(number("crop", 3).min(height - number("crop", 1))));
    }
    if step["turn"].as_f64().is_some_and(|degrees| degrees % 180.0 != 0.0) {
        return (size.1, size.0);
    }
    for key in ["resize", "on"] {
        if step[key].is_array() {
            return (whole(number(key, 0)), whole(number(key, 1)));
        }
    }
    size
}

/// How wide and high a JPEG is. The part says it that begins with C0 to CF, but for C4, C8 and CC.
fn size_in_jpeg(bytes: &[u8]) -> Option<(u32, u32)> {
    let short = |at: usize| Some(u16::from_be_bytes(bytes.get(at..at + 2)?.try_into().ok()?));
    let mut at = 2;
    while at + 9 < bytes.len() {
        let kind = bytes[at + 1];
        if kind & 0xf0 == 0xc0 && ![0xc4, 0xc8, 0xcc].contains(&kind) {
            return Some((short(at + 7)?.into(), short(at + 5)?.into()));
        }
        at += 2 + usize::from(short(at + 2)?);
    }
    None
}

/// How wide and high the PNG, the JPEG or the SVG is that these `bytes` are. Nothing is said of any other.
fn size_in(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.starts_with(b"\xff\xd8") {
        return size_in_jpeg(bytes);
    }
    if bytes.starts_with(b"\x89PNG") {
        let side = |at: usize| Some(u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?));
        return side(16).zip(side(20));
    }
    // One that the plugin has written, where a test writes them as texts that say what they are made of.
    if let Ok(made) = serde_json::from_slice::<Json>(bytes) {
        let side = |key: &str| made[key].as_u64().and_then(|side| u32::try_from(side).ok());
        return side("width").zip(side("height"));
    }
    let text = std::str::from_utf8(bytes).ok()?;
    let (_, view) = text.split_once("viewBox=\"")?;
    let mut sides = view.split('"').next()?.split_whitespace().skip(2);
    let mut side = || sides.next()?.parse::<f64>().ok().map(glint_num::saturating_u32);
    side().zip(side())
}

/// `path` as Windows writes it, and without a backslash at its end.
fn plain(path: &str) -> String {
    path.replace('/', "\\").trim_end_matches('\\').to_owned()
}

/// What is at `path` is called so.
fn name_of(path: &str) -> &str {
    path.rsplit('\\').next().unwrap_or(path)
}

/// What stands behind the last dot of a name, in small letters.
fn type_of(path: &str) -> String {
    match name_of(path).rsplit_once('.') {
        Some((stem, kind)) if !stem.is_empty() => kind.to_lowercase(),
        _ => String::new(),
    }
}

fn is_of(path: &str, types: &[&str]) -> bool {
    types.contains(&type_of(path).as_str())
}

/// The folder that `path` is in. A drive, and a folder that a server shares, are in none.
fn folder_of(path: &str) -> Option<&str> {
    let (folder, _) = path.rsplit_once('\\')?;
    let is_top = path
        .strip_prefix("\\\\")
        .is_some_and(|share| share.matches('\\').count() < 2);
    (!is_top && !folder.is_empty()).then_some(folder)
}

/// Whether `path` is `place`, or in it. Both are in small letters.
fn is_in(path: &str, place: &str) -> bool {
    path.strip_prefix(place)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('\\'))
}

/// Whether `path` is that of the `place`, or in it if that is a folder. Something is put `into` a folder alone.
fn is_one_of(place: &Given, path: &str, into: bool) -> bool {
    let (path, at) = (path.to_lowercase(), plain(&place.path).to_lowercase());
    if place.is_folder {
        is_in(&path, &at)
    } else {
        !into && path == at
    }
}

/// Whether `path` is that of something beside what is at `other`: in the same folder, or in a folder there.
fn is_beside(path: &str, other: &str) -> bool {
    let Some(folder) = folder_of(other).map(str::to_lowercase) else {
        return false;
    };
    let lower = path.to_lowercase();
    let inside = lower.strip_prefix(&folder);
    inside.is_some_and(|inside| inside.is_empty() || (inside.starts_with('\\') && inside.matches('\\').count() <= 2))
}

/// Whether a `name` is like this one, in which a `*` stands for any text.
fn is_like(name: &str, like: &str) -> bool {
    let (name, like) = (name.to_lowercase(), like.to_lowercase());
    let Some((begins, rest)) = like.split_once('*') else {
        return name == like;
    };
    let Some(mut left) = name.strip_prefix(begins) else {
        return false;
    };
    let mut parts: Vec<&str> = rest.split('*').collect();
    let ends = parts.pop().unwrap_or_default();
    for part in parts {
        match left.split_once(part) {
            Some((_, behind)) => left = behind,
            None => return false,
        }
    }
    left.ends_with(ends)
}

/// Whether `path` is one of those at a `place` of `plugin.json`: "%APPDATA%/Code/*.json".
fn is_at(path: &str, place: &str) -> bool {
    let named = place.strip_prefix('%').and_then(|place| place.split_once("%/"));
    let Some((root, rest)) = named else { return false };
    let Some((_, root)) = PLACES.iter().find(|(name, _)| *name == root) else {
        return false;
    };
    let whole = format!("{root}\\{}", plain(rest));
    let (own, whole): (Vec<&str>, Vec<&str>) = (path.split('\\').collect(), whole.split('\\').collect());
    own.len() == whole.len() && own.iter().zip(whole).all(|(own, like)| is_like(own, like))
}

/// Whether something can have this name in Windows.
fn is_name(name: &str) -> bool {
    let is_sign = |sign: char| "<>:\"/\\|?*".contains(sign) || sign.is_control();
    !name.is_empty() && !name.contains(is_sign) && !name.ends_with(['.', ' '])
}

/// What a step does, what for, and where that goes or what it is called then.
fn parts_of(step: &Json) -> (&str, &str, &str) {
    let what = ["recycle", "rename", "move", "copy"]
        .into_iter()
        .find(|what| step[*what].is_string())
        .unwrap_or_else(|| panic!("this is no step of a plan: {step}"));
    let text = |key: &str| step[key].as_str().unwrap_or_default();
    (what, text(what), text("to"))
}

/// Refuses what no plugin can write.
fn check_name(path: &str) -> Result<(), Failure> {
    if is_of(path, &PROGRAMS) {
        return Err(Failure::Refused(format!(
            "{path}: no plugin writes programs or shortcuts"
        )));
    }
    if READ.contains(&name_of(path).to_lowercase().as_str()) {
        return Err(Failure::Refused(format!(
            "{path}: no plugin writes what Windows and agents read by themselves"
        )));
    }
    Ok(())
}

fn refused(path: &str, what: &str) -> Failure {
    Failure::Refused(format!("{path}: nothing in \"may\" lets the plugin {what}"))
}

/// That something went wrong with what is at `path`, for the person to read.
fn failed(path: &str, why: &str) -> Failure {
    Failure::Said(format!("{}: {why}", name_of(&plain(path))))
}
